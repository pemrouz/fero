#!/bin/sh
# The other ways out of probe P4, each read against P4's same two lines.
#
#   ./run.sh build      P4's addon, built from probes/p4 (unchanged), and a
#                       copy of data with the split key index (split-keys.patch)
#   ./run.sh check      the split copy passes data's own tests and reads and
#                       iterates as data 4 does; the worker form's rows equal
#                       a plain model at both sizes; planted mistakes are seen
#   ./run.sh batch      way 1: P4's whole path at 32, 64, 128 and 256 writes
#                       a batch (results/batch.jsonl)
#   ./run.sh lane       ways 2 and 3: data's lane alone, four stores
#                       (results/lane.jsonl)
#   ./run.sh profile    way 2: Node's two profilers on the lane alone and on
#                       P4's whole path, at a million rows (results/profile-*.txt)
#   ./run.sh profile-read   the profile tables again, from the kept profiles
#   ./run.sh worker     way 4: the judge and the hand-off, the fold on a
#                       worker thread (results/worker.jsonl)
#   ./run.sh judge      the tables, from the results (results/readings.txt)
#
# It needs Rust (the pinned toolchain), Node 22.18 or later, a checkout of
# data at 63fea66 (DATA_DIR, or `data` next to this repo), and for the lane's
# fourth store a checkout of data's data-5 branch at 065c441 (DATA5_DIR, or
# `data5` next to this repo).
#
# WORK is where builds and copies go (default: target/p4-ways in the repo).
# On a shared machine, HEAVY and TIMING may name a wrapper that takes a lock:
# HEAVY around builds and long runs, TIMING around each timed run.
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
WORK=${WORK:-$ROOT/target/p4-ways}
DATA_DIR=${DATA_DIR:-$(cd "$ROOT/.." && pwd)/data}
DATA5_DIR=${DATA5_DIR:-$(cd "$ROOT/.." && pwd)/data5}
ADDON="$WORK/p4.node"
SPLIT_DIR="$WORK/data-split"
NODE="node --no-warnings"
export DATA_DIR DATA5_DIR SPLIT_DIR
mkdir -p "$WORK" "$HERE/results"

build() {
  WORK="$WORK" HEAVY="$HEAVY" sh "$HERE/../p4/run.sh" build
  rm -rf "$SPLIT_DIR"
  mkdir -p "$SPLIT_DIR"
  (cd "$DATA_DIR" && git archive HEAD) | tar -x -C "$SPLIT_DIR"
  (cd "$SPLIT_DIR" && patch -s -p1 < "$HERE/split-keys.patch")
  echo "built: data with the split key index in $SPLIT_DIR"
}

check() {
  : > "$WORK/check.txt"
  (cd "$SPLIT_DIR" && $HEAVY npm test --silent > "$WORK/data-split-test.txt" 2>&1) || { tail -30 "$WORK/data-split-test.txt"; echo "FAILED: data's tests on the split copy"; exit 1; }
  grep -E '^# (tests|pass|fail)' "$WORK/data-split-test.txt" | sed 's/^# /data with the split key index, data'"'"'s own tests: /' >> "$WORK/check.txt"
  $HEAVY $NODE "$HERE/split-check.mjs" "$DATA_DIR" "$SPLIT_DIR" >> "$WORK/check.txt"
  $HEAVY $NODE "$HERE/worker.mjs" "$ADDON" check 10000 2000 >> "$WORK/check.txt"
  $HEAVY $NODE "$HERE/worker.mjs" "$ADDON" check 1000000 1000 >> "$WORK/check.txt"
  P4_HAND=post $HEAVY $NODE "$HERE/worker.mjs" "$ADDON" check 10000 2000 >> "$WORK/check.txt"
  for plant in drop version; do
    if P4_PLANT=$plant $HEAVY $NODE "$HERE/worker.mjs" "$ADDON" check 10000 2000 >> "$WORK/check.txt"; then
      echo "FAILED: the planted mistake '$plant' was not seen"; exit 1
    fi
  done
  cp "$WORK/check.txt" "$HERE/results/check.txt"
  grep -E '^(ok|FAILED|data)' "$HERE/results/check.txt"
  echo "ok p4-ways check: the split store keeps data's behaviour; the worker's rows equal the model at both sizes; 2 of 2 planted mistakes seen"
}

# One timed run: a load-average line (the run named without its folders),
# then the run's one JSON line.
one() {
  what=""
  for a in "$@"; do what="$what ${a##*/}"; done
  printf '{"loadavg":"%s","mode":"load","what":"%s"}\n' "$(cat /proc/loadavg 2> /dev/null || echo unknown)" "${what# }"
  $NODE "$@"
}

# Way 1. Each batch size gets P4's reading: five rate runs and three paced
# runs, at each size. The sizes and the batch sizes take turns.
batch() {
  out="$WORK/batch.jsonl"
  : > "$out"
  for run in 1 2 3 4 5; do
    for b in 256 128 64 32; do
      for rows in 10000 1000000; do $TIMING sh "$HERE/run.sh" one "$HERE/batch.mjs" "$ADDON" rate $rows $b $run >> "$out"; done
    done
  done
  for run in 1 2 3; do
    for b in 256 128 64 32; do
      for rows in 10000 1000000; do $TIMING sh "$HERE/run.sh" one "$HERE/batch.mjs" "$ADDON" paced $rows $b $run >> "$out"; done
    done
  done
  cp "$out" "$HERE/results/batch.jsonl"
}

# Ways 2 and 3. The lane alone, batches of 256, four stores: data 4 as P4
# ran it (the row table adopted from one object), data 4 with its key index in
# one Map, the split copy (64 Maps), and data 5 as it stands (one Map and the
# version column).
lane() {
  out="$WORK/lane.jsonl"
  : > "$out"
  for run in 1 2 3 4 5; do
    for store in adopted map split data5; do
      for rows in 10000 1000000; do $TIMING sh "$HERE/run.sh" one "$HERE/lane.mjs" $store rate $rows $run >> "$out"; done
    done
  done
  for run in 1 2 3; do
    for store in adopted map split data5; do
      for rows in 10000 1000000; do $TIMING sh "$HERE/run.sh" one "$HERE/lane.mjs" $store paced $rows $run >> "$out"; done
    done
  done
  cp "$out" "$HERE/results/lane.jsonl"
}

# Way 2. Node's two profilers, at a million rows, flat out, each read over
# the counted 10 s only (prof.mjs; not part of any reading): the CPU
# profiler, then the tick profiler in a run of its own, on the lane alone for
# each store and on P4's whole path (batch.mjs at 256 runs P4's own code).
profile() {
  for what in adopted map split data5 p4; do
    dir="$WORK/prof-$what"
    rm -rf "$dir" && mkdir -p "$dir"
    if [ "$what" = p4 ]; then run="$HERE/batch.mjs $ADDON profile 1000000 256"; title="P4's whole path (probes/p4/p4.mjs's code, batches of 256), 1,000,000 rows"
    else run="$HERE/lane.mjs $what profile 1000000"; title="the lane alone, store $what, 1,000,000 rows"; fi
    (cd "$dir" && $TIMING $NODE --cpu-prof --cpu-prof-dir="$dir" --cpu-prof-name=cpu.cpuprofile $run > cpu-run.json)
    (cd "$dir" && $TIMING $NODE --prof $run > tick-run.json)
    echo "$title" > "$dir/title.txt"
  done
  readprofiles
}

# The tables, read again from the profiles kept in WORK.
readprofiles() {
  for what in adopted map split data5 p4; do
    dir="$WORK/prof-$what"
    { cat "$dir/title.txt"; cat "$dir/cpu-run.json"; echo
      $NODE "$HERE/ticks.mjs" cpu "$dir/cpu.cpuprofile" "$dir/cpu-run.json"; echo
      $NODE "$HERE/ticks.mjs" cxx "$dir"/isolate*.log; } > "$HERE/results/profile-$what.txt"
  done
  head -14 "$HERE"/results/profile-*.txt
}

# Way 4. The judge and the hand-off on the main thread, the fold on a worker.
worker() {
  out="$WORK/worker.jsonl"
  : > "$out"
  for run in 1 2 3 4 5; do
    for rows in 10000 1000000; do $TIMING sh "$HERE/run.sh" one "$HERE/worker.mjs" "$ADDON" rate $rows $run >> "$out"; done
  done
  for run in 1 2 3; do
    for hand in ring post; do
      for rows in 10000 1000000; do P4_HAND=$hand $TIMING sh "$HERE/run.sh" one "$HERE/worker.mjs" "$ADDON" paced $rows $run >> "$out"; done
    done
  done
  cp "$out" "$HERE/results/worker.jsonl"
}

case "${1:-}" in
  build) build ;;
  check) check ;;
  one) shift; one "$@" ;;
  batch) batch ;;
  lane) lane ;;
  profile) profile ;;
  profile-read) readprofiles ;;
  worker) worker ;;
  judge) $NODE "$HERE/judge.mjs" "$HERE/results" > "$WORK/readings.txt" || { cat "$WORK/readings.txt"; exit 1; }
    cp "$WORK/readings.txt" "$HERE/results/readings.txt"; cat "$HERE/results/readings.txt" ;;
  *) echo "usage: ./run.sh build|check|batch|lane|profile|worker|judge"; exit 2 ;;
esac

#!/bin/sh
# P4's whole path with rows named by a small number id, read as P4 was read.
#
#   ./run.sh build     P4's addon, built from probes/p4 (unchanged)
#   ./run.sh check     rows equal a plain model in forms a, b, b-map and
#                      a-lazy at 10,000 and 1,000,000 rows; four planted mistakes each
#                      make the check fail in forms a and b
#   ./run.sh timing    the measures (results/timing.jsonl): five rate runs and
#                      three paced runs of each form at each size, each run
#                      its own process; the forms and sizes take turns
#   ./run.sh parts     where the time goes, three runs of each form at each
#                      size, each pause filed under its part; not part of the
#                      reading (results/parts.jsonl)
#   ./run.sh live      the heap each form keeps once collected, one run of
#                      each form at each size (results/live.jsonl)
#   ./run.sh lazy      form a with the id table empty at the start (a-lazy),
#                      so ids are given on the clock; two rate runs and one
#                      paced run of a and a-lazy at 1,000,000 rows, in turn;
#                      not part of the reading (results/lazy.jsonl)
#   ./run.sh reads     what a read by key costs in each store, three runs of
#                      each way at each size; not part of the reading
#                      (results/reads.jsonl)
#   ./run.sh judge     the readings, from the results (results/readings.txt)
#
# The forms: p4 (P4's path unchanged), a (the same key strings), b (number
# keys, by index), b-map (number keys in data 4's key Map), and a-lazy (a,
# with each id given at the row's first write in the run). See ids.mjs.
#
# It needs Rust (the pinned toolchain), Node 22.18 or later, and a checkout of
# data at 63fea66: DATA_DIR, or `data` next to this repo.
#
# WORK is where builds go (default: target/p4-ids in the repo). On a shared
# machine, HEAVY and TIMING may name a wrapper that takes a lock: HEAVY around
# builds and long runs, TIMING around each timed run.
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
WORK=${WORK:-$ROOT/target/p4-ids}
DATA_DIR=${DATA_DIR:-$(cd "$ROOT/.." && pwd)/data}
ADDON="$WORK/p4.node"
NODE="node --no-warnings"
export DATA_DIR
mkdir -p "$WORK" "$HERE/results"

build() {
  WORK="$WORK" HEAVY="$HEAVY" sh "$HERE/../p4/run.sh" build
}

check() {
  : > "$WORK/check.txt"
  for form in a b b-map a-lazy; do
    $HEAVY $NODE "$HERE/ids.mjs" "$ADDON" $form check 10000 2000 >> "$WORK/check.txt"
    $HEAVY $NODE "$HERE/ids.mjs" "$ADDON" $form check 1000000 1000 >> "$WORK/check.txt"
  done
  for form in a b; do
    for plant in overlay version fold name; do
      if P4_PLANT=$plant $HEAVY $NODE "$HERE/ids.mjs" "$ADDON" $form check 10000 2000 >> "$WORK/check.txt"; then
        echo "FAILED p4-ids check: the planted mistake '$plant' was not seen in form $form"; exit 1
      fi
    done
  done
  cp "$WORK/check.txt" "$HERE/results/check.txt"
  grep -E '^(ok|FAILED)' "$HERE/results/check.txt"
  echo "ok p4-ids check: rows equal the model in 4 forms at both sizes; 8 of 8 planted mistakes seen"
}

# One timed run: a load-average line, then the run's one JSON line.
one() {
  printf '{"loadavg":"%s","mode":"load","what":"%s %s %s %s"}\n' "$(cat /proc/loadavg 2> /dev/null || echo unknown)" "$1" "$2" "$3" "$4"
  $NODE "$HERE/ids.mjs" "$ADDON" "$1" "$2" "$3" "$4"
}

FORMS="p4 a b b-map"

# The runs land in results/ only when all are done.
timing() {
  out="$WORK/timing.jsonl"
  : > "$out"
  for run in 1 2 3 4 5; do
    for form in $FORMS; do
      for rows in 10000 1000000; do $TIMING sh "$HERE/run.sh" one $form rate $rows $run >> "$out"; done
    done
  done
  for run in 1 2 3; do
    for form in $FORMS; do
      for rows in 10000 1000000; do $TIMING sh "$HERE/run.sh" one $form paced $rows $run >> "$out"; done
    done
  done
  cp "$out" "$HERE/results/timing.jsonl"
}

parts() {
  out="$WORK/parts.jsonl"
  : > "$out"
  for run in 1 2 3; do
    for form in $FORMS; do
      for rows in 10000 1000000; do $TIMING sh "$HERE/run.sh" one $form parts $rows $run >> "$out"; done
    done
  done
  cp "$out" "$HERE/results/parts.jsonl"
}

live() {
  out="$WORK/live.jsonl"
  : > "$out"
  for form in $FORMS; do
    for rows in 10000 1000000; do $HEAVY node --no-warnings --expose-gc "$HERE/ids.mjs" "$ADDON" $form live $rows >> "$out"; done
  done
  cp "$out" "$HERE/results/live.jsonl"
}

lazy() {
  out="$WORK/lazy.jsonl"
  : > "$out"
  for run in 1 2; do
    for form in a a-lazy; do $TIMING sh "$HERE/run.sh" one $form rate 1000000 $run >> "$out"; done
  done
  for form in a a-lazy; do $TIMING sh "$HERE/run.sh" one $form paced 1000000 1 >> "$out"; done
  cp "$out" "$HERE/results/lazy.jsonl"
}

reads() {
  out="$WORK/reads.jsonl"
  : > "$out"
  for run in 1 2 3; do
    for way in key key-new id-key id-new id; do
      for rows in 10000 1000000; do $TIMING $NODE "$HERE/reads.mjs" $way $rows $run >> "$out"; done
    done
  done
  cp "$out" "$HERE/results/reads.jsonl"
}

case "${1:-}" in
  build) build ;;
  check) check ;;
  one) one "$2" "$3" "$4" "$5" ;;
  timing) timing ;;
  parts) parts ;;
  live) live ;;
  lazy) lazy ;;
  reads) reads ;;
  judge) $NODE "$HERE/judge.mjs" "$HERE/results" > "$WORK/readings.txt" || { cat "$WORK/readings.txt"; exit 1; }
    cp "$WORK/readings.txt" "$HERE/results/readings.txt"; cat "$HERE/results/readings.txt" ;;
  *) echo "usage: ./run.sh build|check|timing|parts|live|lazy|reads|judge"; exit 2 ;;
esac

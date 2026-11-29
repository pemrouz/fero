#!/bin/sh
# Probe P4-perf, the stacked form: the ways that helped, together, read P4's
# way against the baseline (probes/p4-rust-judge, form B-R), in turn.
#
#   ./run.sh build     the baseline's addon (from probes/p4-rust-judge,
#                      unchanged), this folder's addon and its tests
#   ./run.sh check     lockstep, view and threaded checks of the stacked form;
#                      planted mistakes each make a check fail
#   ./run.sh lines     P4's two lines for the stacked form and the baseline,
#                      plain and with method calls, and with served views, in
#                      turn (results/timing.jsonl), about 90 minutes
#   ./run.sh reads     a first read by key, three runs each (results/reads.jsonl)
#   ./run.sh memory    memory after setup and 3 s flat out (results/memory.jsonl)
#   ./run.sh judge     the readings and tables (results/verdict.txt)
#   ./run.sh           build, check
#
# It needs Rust (the pinned toolchain), Node 22.18 or later, and a checkout of
# data at 63fea66: DATA_DIR, or `data` next to this repo.
#
# WORK is where builds go (default: target/p4-perf-best in the repo). On a
# shared machine, HEAVY and TIMING may name a wrapper that takes a lock:
# HEAVY around builds and checks, TIMING around each timed run. Each timed run
# first waits, at most ten minutes, until the box is quiet (under 0.3 cores
# busy for two seconds), and records how busy the box was while it ran.
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../.." && pwd)
WORK=${WORK:-$ROOT/target/p4-perf-best}
DATA_DIR=${DATA_DIR:-$(cd "$ROOT/.." && pwd)/data}
BASE="$WORK/base.node"
BEST="$WORK/best.node"
NODE="node --no-warnings"
export DATA_DIR
mkdir -p "$WORK" "$HERE/results"

build() {
  $HEAVY cargo build -q --release --manifest-path "$HERE/../../p4-rust-judge/Cargo.toml" --target-dir "$WORK/base-target"
  cp "$WORK/base-target/release/libp4_rust_judge_addon.so" "$BASE"
  $HEAVY cargo test -q --release --manifest-path "$HERE/Cargo.toml" --target-dir "$WORK/target"
  $HEAVY cargo build -q --release --manifest-path "$HERE/Cargo.toml" --target-dir "$WORK/target"
  cp "$WORK/target/release/libp4_perf_best_addon.so" "$BEST"
  echo "built: the baseline's addon, and $(wc -c < "$BEST") bytes of the stacked form's"
}

addon() {
  case $1 in base:*) echo "$BASE" ;; *) echo "$BEST" ;; esac
}

check() {
  out="$WORK/check.txt"
  : > "$out"
  for form in best:B best:B-mix; do
    for rows in 10000 500; do $HEAVY $NODE "$HERE/bm.mjs" "$BEST" $form check $rows 2000 >> "$out"; done
    $HEAVY $NODE "$HERE/bm.mjs" "$BEST" $form check 1000000 500 >> "$out"
  done
  # Holds that end by the clock: after one step, and after two.
  RJ_HOLD_STEPS=1 $HEAVY $NODE "$HERE/bm.mjs" "$BEST" best:B-mix check 500 2000 >> "$out"
  RJ_HOLD_STEPS=2 $HEAVY $NODE "$HERE/bm.mjs" "$BEST" best:B-mix check 500 2000 >> "$out"
  # The served views, and the harness's own path for the baseline's view.
  for form in best:B+sumd best:B+filterk best:B+topi best:B+sum; do
    for rows in 10000 500; do $HEAVY $NODE "$HERE/bm.mjs" "$BEST" $form vcheck $rows 1000 >> "$out"; done
  done
  $HEAVY $NODE "$HERE/bm.mjs" "$BEST" best:B+sumd vcheck 1000000 200 >> "$out"
  $HEAVY $NODE "$HERE/bm.mjs" "$BASE" base:B+sumd vcheck 10000 1000 >> "$out"
  # The kernel on its own thread, flat out, the main thread waiting for its wake.
  for form in best:B best:B-mix best:B+sumd best:B+cw best:B-mix+cw; do
    for rows in 500 10000; do $HEAVY $NODE "$HERE/bm.mjs" "$BEST" $form audit $rows 4000 >> "$out"; done
  done
  if grep -q '^FAILED' "$out"; then grep '^FAILED' "$out"; echo "FAILED p4-perf-best check"; exit 1; fi
  # Each planted mistake must make its check fail.
  n=0
  for p in applied:best:B:check:64 applied:best:B:audit:64 trust:best:B-mix:check:1 trust:best:B-mix:audit:1 \
    fold:best:B:check:64 nohold:best:B-mix:check:64 shadow:best:B:check:64 skip:best:B+sumd:vcheck:64 skip:best:B+filterk:vcheck:64; do
    plant=${p%%:*}
    rest=${p#*:}
    hs=${rest##*:}
    rest=${rest%:*}
    mode=${rest##*:}
    form=${rest%:*}
    if RJ_PLANT=$plant RJ_HOLD_STEPS=$hs $HEAVY $NODE "$HERE/bm.mjs" "$BEST" $form $mode 500 2000 > "$WORK/plant.txt" 2>&1; then
      cat "$WORK/plant.txt"
      echo "FAILED p4-perf-best check: the planted mistake '$plant' ($form, $mode) was not seen"; exit 1
    fi
    if grep -q '^FAILED' "$WORK/plant.txt"; then grep '^FAILED' "$WORK/plant.txt" >> "$out"; else echo "FAILED p4-perf-best $mode: $form at 500 rows (planted: $plant; it threw)" >> "$out"; fi
    n=$((n + 1))
  done
  cp "$out" "$HERE/results/check.txt"
  echo "ok p4-perf-best check: $(grep -c '^ok' "$out") checks pass; $n of $n planted mistakes seen"
}

# Waits until the box is quiet: under 0.3 cores busy over two seconds.
quiet() {
  i=0
  while [ $i -lt 300 ]; do
    a=$(awk '/^cpu /{print $2+$3+$4+$7+$8+$9}' /proc/stat)
    sleep 2
    b=$(awk '/^cpu /{print $2+$3+$4+$7+$8+$9}' /proc/stat)
    # jiffies are 1/100 s: under 0.3 cores over 2 s is under 60
    [ $((b - a)) -lt 60 ] && return 0
    i=$((i + 1))
  done
}

# One timed run: a load line, then the run's one JSON line.
one() {
  form=$1 mode=$2 rows=$3 run=$4
  quiet
  printf '{"loadavg":"%s","mode":"load","what":"%s"}\n' "$(cat /proc/loadavg 2> /dev/null || echo unknown)" "$form $mode $rows $run"
  $NODE "$HERE/bm.mjs" "$(addon $form)" $form $mode $rows $run
}

# The forms read at both sizes, and those at a million rows only. In each
# round every form runs once, the baseline first. The dial +cw changes only a
# busy kernel's wakes, so it has rate runs alone: paced, the kernel is idle
# between steps and wakes the main thread at once, as without it.
BOTH="base:B best:B base:B-mix best:B-mix base:B+sumd best:B+sumd"
RATE_ONLY="best:B+cw best:B-mix+cw"
BIG="best:B+filterk best:B+topi best:B+sum"

lines() {
  out="$WORK/timing.jsonl"
  : > "$out"
  for run in 1 2 3 4 5; do
    for rows in 1000000 10000; do
      for form in $BOTH $RATE_ONLY; do $TIMING sh "$HERE/run.sh" one $form rate $rows $run >> "$out"; done
      if [ $rows = 1000000 ]; then for form in $BIG; do $TIMING sh "$HERE/run.sh" one $form rate $rows $run >> "$out"; done; fi
    done
  done
  for run in 1 2 3; do
    for rows in 1000000 10000; do
      for form in $BOTH; do $TIMING sh "$HERE/run.sh" one $form paced $rows $run >> "$out"; done
      if [ $rows = 1000000 ]; then for form in $BIG; do $TIMING sh "$HERE/run.sh" one $form paced $rows $run >> "$out"; done; fi
    done
  done
  cp "$out" "$HERE/results/timing.jsonl"
}

reads() {
  out="$WORK/reads.jsonl"
  : > "$out"
  for run in 1 2 3; do
    for rows in 10000 1000000; do
      for form in obj base best best-slot; do
        a=$BEST
        [ $form = base ] && a=$BASE
        $TIMING $NODE "$HERE/reads.mjs" "$a" $rows $form $run >> "$out"
      done
    done
  done
  cp "$out" "$HERE/results/reads.jsonl"
}

memory() {
  out="$WORK/memory.jsonl"
  : > "$out"
  for form in base:B best:B base:B-mix best:B-mix base:B+sumd best:B+sumd; do
    $TIMING $NODE --expose-gc "$HERE/bm.mjs" "$(addon $form)" $form memory 1000000 >> "$out"
  done
  cp "$out" "$HERE/results/memory.jsonl"
}

case "${1:-all}" in
  build) build ;;
  check) check ;;
  one) shift; one "$@" ;;
  lines) lines ;;
  reads) reads ;;
  memory) memory ;;
  judge) $NODE "$HERE/judge.mjs" "$HERE/results" > "$WORK/verdict.txt" || { cat "$WORK/verdict.txt"; exit 1; }
    cp "$WORK/verdict.txt" "$HERE/results/verdict.txt"; cat "$HERE/results/verdict.txt" ;;
  all) build; check; echo "ok p4-perf-best" ;;
  *) echo "usage: ./run.sh [build|check|lines|reads|memory|judge]"; exit 2 ;;
esac

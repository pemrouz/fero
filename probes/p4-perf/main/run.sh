#!/bin/sh
# Probe P4-perf, the main thread: P4-rust-judge's form B-R with the main
# thread's cost per batch pushed down. See README.md and pm.mjs.
#
#   ./run.sh build      the addon (a small crate of its own) and its tests
#   ./run.sh check      lockstep and threaded checks of every switch, and
#                       the planted mistakes, each of which must be seen
#   ./run.sh lines      P4's two lines, read P4's way, for the baseline (its
#                       own code, from probes/p4-rust-judge) and each switch,
#                       taking turns (results/timing.jsonl), then the side
#                       ways at a million rows (results/side.jsonl)
#   ./run.sh judge      the readings (results/verdict.txt)
#   ./run.sh measures   where the time goes, paced, and the ladder of what
#                       telling data costs (results/measures.jsonl)
#   ./run.sh stress     the fairness reading: the 500-row stress, flat out,
#                       with and without the rule (results/stress.jsonl)
#   ./run.sh            build, check
#
# It needs Rust (the pinned toolchain), Node 22.18 or later, and a checkout of
# data at 63fea66: DATA_DIR, or `data` next to this repo.
#
# WORK is where builds go (default: target/p4-perf-main in the repo). On a
# shared machine, HEAVY and TIMING may name a wrapper that takes a lock:
# HEAVY around builds and checks, TIMING around each timed run.
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../.." && pwd)
WORK=${WORK:-$ROOT/target/p4-perf-main}
DATA_DIR=${DATA_DIR:-$(cd "$ROOT/.." && pwd)/data}
ADDON="$WORK/pm.node"
BASE="$WORK/rj.node"
NODE="node --no-warnings"
export DATA_DIR
mkdir -p "$WORK" "$HERE/results"

build() {
  $HEAVY cargo test -q --release --manifest-path "$HERE/Cargo.toml" --target-dir "$WORK/target"
  $HEAVY cargo build -q --release --manifest-path "$HERE/Cargo.toml" --target-dir "$WORK/target"
  cp "$WORK/target/release/libp4_perf_main_addon.so" "$ADDON"
  # The baseline, built from its own folder, unchanged.
  $HEAVY cargo build -q --release --manifest-path "$ROOT/probes/p4-rust-judge/Cargo.toml" --target-dir "$WORK/base"
  cp "$WORK/base/release/libp4_rust_judge_addon.so" "$BASE"
  echo "built: $(wc -c < "$ADDON") bytes of addon, $(wc -c < "$BASE") of the baseline's"
}

check() {
  out="$WORK/check.txt"
  : > "$out"
  for form in B B-mix B+lean B+lean+view B+lean+fetch+view B-mix+rows B-mix+hold B-mix+rows+hold B-mix+rows+hold+lean+fetch+view; do
    $HEAVY $NODE "$HERE/pm.mjs" "$ADDON" $form check 10000 2000 >> "$out"
    $HEAVY $NODE "$HERE/pm.mjs" "$ADDON" $form check 500 2000 >> "$out"
  done
  for form in B B-mix+rows+hold+lean; do
    $HEAVY $NODE "$HERE/pm.mjs" "$ADDON" $form check 1000000 1000 >> "$out"
  done
  # Holds that end by the clock: one step, and two.
  RJ_HOLD_STEPS=1 $HEAVY $NODE "$HERE/pm.mjs" "$ADDON" B-mix+rows+hold check 500 2000 >> "$out"
  RJ_HOLD_STEPS=2 $HEAVY $NODE "$HERE/pm.mjs" "$ADDON" B-mix+hold check 500 2000 >> "$out"
  # The kernel on its own thread, polling and waiting for the wake.
  for form in B B+wait B+lean+wait B+lean+fetch+view B+lean+fetch+view+wait+uv B-mix B-mix+rows B-mix+hold B-mix+rows+hold B-mix+rows+hold+lean+wait; do
    $HEAVY $NODE "$HERE/pm.mjs" "$ADDON" $form audit 500 4000 >> "$out"
    $HEAVY $NODE "$HERE/pm.mjs" "$ADDON" $form audit 10000 4000 >> "$out"
  done
  # Each planted mistake must make its check fail.
  for p in applied:B+lean:check:64 trust:B-mix+rows:check:64 trust:B-mix+rows+hold:check:1 stale-app:B-mix+hold:check:64 fold:B+lean+view:check:64 nohold:B-mix+hold:check:64 nohold:B-mix+rows+hold:check:64 fetch-live:B+lean+fetch+view:audit:64 trust:B-mix+rows+hold:audit:1; do
    plant=${p%%:*}
    rest=${p#*:}
    form=${rest%%:*}
    rest=${rest#*:}
    mode=${rest%%:*}
    hs=${rest#*:}
    if RJ_PLANT=$plant RJ_HOLD_STEPS=$hs $HEAVY $NODE "$HERE/pm.mjs" "$ADDON" $form $mode 500 4000 >> "$out"; then
      echo "FAILED p4-perf-main check: the planted mistake '$plant' ($form, $mode) was not seen"; exit 1
    fi
  done
  cp "$out" "$HERE/results/check.txt"
  grep -E '^(ok|FAILED)' "$HERE/results/check.txt"
  echo "ok p4-perf-main check: every switch, lockstep and on threads; 9 of 9 planted mistakes seen"
}

# One timed run: a load-average line, then the run's one JSON line. A form
# named orig:<form> is the baseline's own code (probes/p4-rust-judge).
one() {
  form=$1
  shift
  printf '{"loadavg":"%s","mode":"load","what":"%s %s"}\n' "$(cat /proc/loadavg 2> /dev/null || echo unknown)" "$form" "$*"
  case "$form" in
    orig:*) $NODE "$ROOT/probes/p4-rust-judge/rj.mjs" "$BASE" "${form#orig:}" "$@" ;;
    *) $NODE "$HERE/pm.mjs" "$ADDON" "$form" "$@" ;;
  esac
}

# Read at both sizes, rate and paced. The stack's +wait changes only its rate runs.
BOTH="orig:B orig:B-mix B B-mix B+lean B-mix+rows B-mix+hold B-mix+rows+hold+lean+wait"
# Read at both sizes, rate only: +wait changes only the flat-out runs.
RATE="B+wait B+lean+wait"
# The side ways, paced at a million rows only.
SIDE_PACED="B+e2 B+e4 B+view B+lean+fetch+view B+uv B-mix+rows+hold+lean+e2"

lines() {
  out="$WORK/timing.jsonl"
  : > "$out"
  for run in 1 2 3 4 5; do
    for form in $BOTH $RATE; do
      for rows in 10000 1000000; do $TIMING sh "$HERE/run.sh" one $form rate $rows $run >> "$out"; done
    done
  done
  for run in 1 2 3; do
    for form in $BOTH; do
      for rows in 10000 1000000; do $TIMING sh "$HERE/run.sh" one $form paced $rows $run >> "$out"; done
    done
  done
  cp "$out" "$HERE/results/timing.jsonl"
  side
}

side() {
  out="$WORK/side.jsonl"
  : > "$out"
  for run in 1 2 3; do
    for form in $SIDE_PACED; do $TIMING sh "$HERE/run.sh" one $form paced 1000000 $run >> "$out"; done
  done
  cp "$out" "$HERE/results/side.jsonl"
}

measures() {
  out="$WORK/measures.jsonl"
  : > "$out"
  for run in 1 2 3; do
    for form in B B-mix B+lean B-mix+rows B-mix+rows+hold+lean; do
      for rows in 10000 1000000; do $TIMING sh "$HERE/run.sh" one $form parts $rows $run >> "$out"; done
    done
  done
  for rows in 10000 1000000; do $TIMING $NODE "$HERE/tellparts.mjs" "$ADDON" $rows 2000 >> "$out"; done
  cp "$out" "$HERE/results/measures.jsonl"
}

stress() {
  out="$WORK/stress.jsonl"
  : > "$out"
  for run in 1 2 3; do
    for form in B-mix B-mix+rows B-mix+hold B-mix+rows+hold B-mix+rows+hold+lean+wait; do
      $TIMING sh "$HERE/run.sh" one $form audit 500 4000 | grep -v '^ok' >> "$out"
    done
  done
  cp "$out" "$HERE/results/stress.jsonl"
}

case "${1:-all}" in
  build) build ;;
  check) check ;;
  one) shift; one "$@" ;;
  lines) lines ;;
  side) side ;;
  measures) measures ;;
  stress) stress ;;
  judge) $NODE "$HERE/judge.mjs" "$HERE/results" > "$WORK/verdict.txt" || { cat "$WORK/verdict.txt"; exit 1; }
    cp "$WORK/verdict.txt" "$HERE/results/verdict.txt"; cat "$HERE/results/verdict.txt" ;;
  all) build; check; echo "ok p4-perf-main" ;;
  *) echo "usage: ./run.sh [build|check|lines|side|judge|measures|stress]"; exit 2 ;;
esac

#!/bin/sh
# Probe P4: judge, cross and fold on one thread.
#
#   ./run.sh build     the addon (a small crate of its own) and its tests
#   ./run.sh check     rows equal a plain model at 10,000 and 1,000,000 rows,
#                      and three planted mistakes each make the check fail
#   ./run.sh timing    the measures (results/timing.jsonl): five rate runs and
#                      three paced runs at each size, each run its own process
#   ./run.sh judge     the verdict by the reading fixed before the run
#   ./run.sh parts     where the time goes, one run at each size; not part of
#                      the reading (results/parts.jsonl)
#   ./run.sh           build, check
#
# It needs Rust (the pinned toolchain), Node 22.18 or later, and a checkout of
# data: DATA_DIR, or `data` next to this repo.
#
# WORK is where builds go (default: target/p4 in the repo). On a shared
# machine, HEAVY and TIMING may name a wrapper that takes a lock: HEAVY around
# builds and long runs, TIMING around each timed run.
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
WORK=${WORK:-$ROOT/target/p4}
ADDON="$WORK/p4.node"
NODE="node --no-warnings"
mkdir -p "$WORK" "$HERE/results"

build() {
  $HEAVY cargo test -q --release --manifest-path "$HERE/Cargo.toml" --target-dir "$WORK/target"
  $HEAVY cargo build -q --release --manifest-path "$HERE/Cargo.toml" --target-dir "$WORK/target"
  cp "$WORK/target/release/libp4_addon.so" "$ADDON"
  echo "built: $(wc -c < "$ADDON") bytes of addon"
}

check() {
  : > "$WORK/check.txt"
  $HEAVY $NODE "$HERE/p4.mjs" "$ADDON" check 10000 2000 >> "$WORK/check.txt"
  $HEAVY $NODE "$HERE/p4.mjs" "$ADDON" check 1000000 1000 >> "$WORK/check.txt"
  for plant in overlay version fold; do
    if P4_PLANT=$plant $HEAVY $NODE "$HERE/p4.mjs" "$ADDON" check 10000 2000 >> "$WORK/check.txt"; then
      echo "FAILED p4 check: the planted mistake '$plant' was not seen"; exit 1
    fi
  done
  cp "$WORK/check.txt" "$HERE/results/check.txt"
  grep -E '^(ok|FAILED)' "$HERE/results/check.txt"
  echo "ok p4 check: rows equal the model at both sizes; 3 of 3 planted mistakes seen"
}

# One timed run: a load-average line, then the run's one JSON line.
one() {
  printf '{"loadavg":"%s","mode":"load","what":"%s %s %s"}\n' "$(cat /proc/loadavg 2> /dev/null || echo unknown)" "$1" "$2" "$3"
  $NODE "$HERE/p4.mjs" "$ADDON" "$1" "$2" "$3"
}

# The runs land in results/ only when all are done. The two sizes take turns.
timing() {
  : > "$WORK/timing.jsonl"
  for run in 1 2 3 4 5; do
    for rows in 10000 1000000; do $TIMING sh "$HERE/run.sh" one rate $rows $run >> "$WORK/timing.jsonl"; done
  done
  for run in 1 2 3; do
    for rows in 10000 1000000; do $TIMING sh "$HERE/run.sh" one paced $rows $run >> "$WORK/timing.jsonl"; done
  done
  cp "$WORK/timing.jsonl" "$HERE/results/timing.jsonl"
}

parts() {
  : > "$WORK/parts.jsonl"
  for rows in 10000 1000000; do $TIMING sh "$HERE/run.sh" one parts $rows 0 >> "$WORK/parts.jsonl"; done
  cp "$WORK/parts.jsonl" "$HERE/results/parts.jsonl"
}

case "${1:-all}" in
  build) build ;;
  check) check ;;
  one) one "$2" "$3" "$4" ;;
  timing) timing ;;
  parts) parts ;;
  # The verdict lands in results/ only when the runs are complete; else it fails.
  judge) $NODE "$HERE/judge.mjs" "$HERE/results/timing.jsonl" > "$WORK/verdict.txt" || { cat "$WORK/verdict.txt"; exit 1; }
    cp "$WORK/verdict.txt" "$HERE/results/verdict.txt"; cat "$HERE/results/verdict.txt" ;;
  all) build; check; echo "ok p4" ;;
  *) echo "usage: ./run.sh [build|check|timing|judge|parts]"; exit 2 ;;
esac

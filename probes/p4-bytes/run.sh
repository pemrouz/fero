#!/bin/sh
# Probe P4-bytes (READY 3.6): rows held as bytes in Rust.
#
#   ./run.sh build     the addon (a small crate of its own) and its tests
#   ./run.sh check     at 10,000 and 1,000,000 rows, with Rust applying on its
#                      own thread and on the main thread: rows, versions,
#                      change records and a view equal data's own rows and a
#                      plain model; and eight planted mistakes each fail it
#   ./run.sh lines     P4's two lines in this form (results/timing.jsonl):
#                      five rate runs and three paced runs at each size
#   ./run.sh judge     the verdict against P4's two lines, read P4's way
#   ./run.sh measures  READY 3.6's other measures (results/measures.jsonl):
#                      reads by key, the copy at two rates, Rust alone, where
#                      the main thread's time goes, and memory
#   ./run.sh           build, check
#
# It needs Rust (the pinned toolchain), Node 22.18 or later, and a checkout of
# data at 63fea66: DATA_DIR, or `data` next to this repo.
#
# WORK is where builds go (default: target/p4-bytes in the repo). On a shared
# machine, HEAVY and TIMING may name a wrapper that takes a lock: HEAVY around
# builds and checks, TIMING around each timed run.
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
WORK=${WORK:-$ROOT/target/p4-bytes}
ADDON="$WORK/p4-bytes.node"
NODE="node --no-warnings"
mkdir -p "$WORK" "$HERE/results"

build() {
  $HEAVY cargo test -q --release --manifest-path "$HERE/Cargo.toml" --target-dir "$WORK/target"
  $HEAVY cargo build -q --release --manifest-path "$HERE/Cargo.toml" --target-dir "$WORK/target"
  cp "$WORK/target/release/libp4_bytes_addon.so" "$ADDON"
  echo "built: $(wc -c < "$ADDON") bytes of addon"
}

check() {
  : > "$WORK/check.txt"
  for apply in thread main; do
    $HEAVY $NODE "$HERE/bytes.mjs" "$ADDON" check 10000 $apply 2000 >> "$WORK/check.txt"
    $HEAVY $NODE "$HERE/bytes.mjs" "$ADDON" check 1000000 $apply 1000 >> "$WORK/check.txt"
  done
  # Each planted mistake must make the check fail. 'carry' and 'shadow' need
  # Rust applying on its own thread; the others are tried both ways.
  for plant in overlay:thread overlay:main carry:thread fold:thread fold:main tell:thread tell:main shadow:thread; do
    name=${plant%%:*}
    apply=${plant##*:}
    if P4B_PLANT=$name $HEAVY $NODE "$HERE/bytes.mjs" "$ADDON" check 10000 "$apply" 400 >> "$WORK/check.txt"; then
      echo "FAILED p4-bytes check: the planted mistake '$name' ($apply) was not seen"; exit 1
    fi
  done
  cp "$WORK/check.txt" "$HERE/results/check.txt"
  grep -E '^(ok|FAILED)' "$HERE/results/check.txt"
  echo "ok p4-bytes check: both sizes, both ways to apply; 8 of 8 planted mistakes seen"
}

# One timed run: a load-average line, then the run's one JSON line.
one() {
  printf '{"loadavg":"%s","mode":"load","what":"%s"}\n' "$(cat /proc/loadavg 2> /dev/null || echo unknown)" "$*"
  $NODE "$HERE/bytes.mjs" "$ADDON" "$@"
}

# The runs land in results/ only when all are done. The two sizes take turns.
lines() {
  : > "$WORK/timing.jsonl"
  for run in 1 2 3 4 5; do
    for rows in 10000 1000000; do $TIMING sh "$HERE/run.sh" one rate $rows $run >> "$WORK/timing.jsonl"; done
  done
  for run in 1 2 3; do
    for rows in 10000 1000000; do $TIMING sh "$HERE/run.sh" one paced $rows $run >> "$WORK/timing.jsonl"; done
  done
  cp "$WORK/timing.jsonl" "$HERE/results/timing.jsonl"
}

measures() {
  : > "$WORK/measures.jsonl"
  for run in 1 2 3; do
    for rows in 10000 1000000; do $TIMING sh "$HERE/run.sh" one reads $rows $run >> "$WORK/measures.jsonl"; done
  done
  for rows in 10000 1000000; do
    $TIMING sh "$HERE/run.sh" one apply $rows >> "$WORK/measures.jsonl"
    for kind in rust bytes bytes-view objects objects-view; do
      for rps in 50000 500000; do $TIMING sh "$HERE/run.sh" one copy $rows $kind $rps 1 >> "$WORK/measures.jsonl"; done
    done
    for apply in thread main; do
      for versions in rust js; do $TIMING sh "$HERE/run.sh" one parts $rows $apply $versions >> "$WORK/measures.jsonl"; done
    done
    # P4's batch line with Rust applying inside the take crossing, on the
    # main thread: a side measure, one run, not the reading.
    P4B_APPLY=main $TIMING sh "$HERE/run.sh" one paced $rows 1 >> "$WORK/measures.jsonl"
    # What the main thread does per batch, paced as in the reading, each part
    # timed (the timers add a little): 20 s, not the reading.
    P4B_PARTS=1 P4B_SECONDS=20 $TIMING sh "$HERE/run.sh" one paced $rows 1 >> "$WORK/measures.jsonl"
    for form in bytes bytes-view objects objects-versions objects-view; do
      $TIMING node --no-warnings --expose-gc "$HERE/bytes.mjs" "$ADDON" memory $rows $form >> "$WORK/measures.jsonl"
    done
  done
  cp "$WORK/measures.jsonl" "$HERE/results/measures.jsonl"
}

case "${1:-all}" in
  build) build ;;
  check) check ;;
  one) shift; one "$@" ;;
  lines) lines ;;
  measures) measures ;;
  # The verdict lands in results/ only when the runs are complete; else it fails.
  judge) $NODE "$HERE/judge.mjs" "$HERE/results/timing.jsonl" > "$WORK/verdict.txt" || { cat "$WORK/verdict.txt"; exit 1; }
    cp "$WORK/verdict.txt" "$HERE/results/verdict.txt"; cat "$HERE/results/verdict.txt" ;;
  all) build; check; echo "ok p4-bytes" ;;
  *) echo "usage: ./run.sh [build|check|lines|judge|measures]"; exit 2 ;;
esac

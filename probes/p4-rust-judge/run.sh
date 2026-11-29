#!/bin/sh
# Probe P4-rust-judge: the leader's built-in check judged in Rust.
#
#   ./run.sh build     the addon (a small crate of its own) and its tests
#   ./run.sh check     lockstep, at 10,000 and 1,000,000 rows and at 500 rows
#                      (hot), in each form: rows, versions and counts equal a
#                      plain model; then the kernel on its own thread at 500
#                      and 10,000 rows: the judge's order holds; the two
#                      extras at 10,000 and 500 rows; and nine planted
#                      mistakes each make a check fail
#   ./run.sh lines     P4's two lines in each form (results/timing.jsonl):
#                      five rate runs and three paced runs at each size; the
#                      forms and sizes take turns
#   ./run.sh judge     the readings against P4's two lines, read P4's way
#   ./run.sh measures  where the time goes, paced and flat out, and memory
#                      (results/measures.jsonl); not part of the readings
#   ./run.sh extras    two ways not asked (results/extras.jsonl): B-R with the
#                      apply on a second thread, and calls that bring their
#                      row up with them
#   ./run.sh           build, check
#
# The forms: A (rows as data's objects, by id), B (rows as bytes in Rust),
# B-mix (B with 100 in 1,000 writes a method call judged in JavaScript). See
# rj.mjs.
#
# It needs Rust (the pinned toolchain), Node 22.18 or later, and a checkout of
# data at 63fea66: DATA_DIR, or `data` next to this repo.
#
# WORK is where builds go (default: target/p4-rust-judge in the repo). On a
# shared machine, HEAVY and TIMING may name a wrapper that takes a lock:
# HEAVY around builds and checks, TIMING around each timed run.
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
WORK=${WORK:-$ROOT/target/p4-rust-judge}
DATA_DIR=${DATA_DIR:-$(cd "$ROOT/.." && pwd)/data}
ADDON="$WORK/rj.node"
NODE="node --no-warnings"
export DATA_DIR
mkdir -p "$WORK" "$HERE/results"

build() {
  $HEAVY cargo test -q --release --manifest-path "$HERE/Cargo.toml" --target-dir "$WORK/target"
  $HEAVY cargo build -q --release --manifest-path "$HERE/Cargo.toml" --target-dir "$WORK/target"
  cp "$WORK/target/release/libp4_rust_judge_addon.so" "$ADDON"
  echo "built: $(wc -c < "$ADDON") bytes of addon"
}

check() {
  out="$WORK/check.txt"
  : > "$out"
  for form in A B A-mix B-mix; do
    $HEAVY $NODE "$HERE/rj.mjs" "$ADDON" $form check 10000 2000 >> "$out"
    $HEAVY $NODE "$HERE/rj.mjs" "$ADDON" $form check 1000000 1000 >> "$out"
    $HEAVY $NODE "$HERE/rj.mjs" "$ADDON" $form check 500 2000 >> "$out"
    $HEAVY $NODE "$HERE/rj.mjs" "$ADDON" $form audit 500 4000 >> "$out"
    $HEAVY $NODE "$HERE/rj.mjs" "$ADDON" $form audit 10000 4000 >> "$out"
  done
  # The two ways not asked (extras), at 10,000 and 500 rows.
  for form in B-two B-mix-rows; do
    $HEAVY $NODE "$HERE/rj.mjs" "$ADDON" $form check 10000 2000 >> "$out"
    $HEAVY $NODE "$HERE/rj.mjs" "$ADDON" $form check 500 2000 >> "$out"
    $HEAVY $NODE "$HERE/rj.mjs" "$ADDON" $form audit 500 4000 >> "$out"
  done
  # Each planted mistake must make its check fail.
  for p in applied:A:check applied:B:check trust:A-mix:check trust:B-mix:check stale-app:A-mix:check stale-app:B-mix:check fold:A:check fold:B:check trust:B-mix:audit; do
    plant=${p%%:*}
    rest=${p#*:}
    form=${rest%%:*}
    mode=${rest#*:}
    if RJ_PLANT=$plant $HEAVY $NODE "$HERE/rj.mjs" "$ADDON" $form $mode 500 2000 >> "$out"; then
      echo "FAILED p4-rust-judge check: the planted mistake '$plant' ($form, $mode) was not seen"; exit 1
    fi
  done
  cp "$out" "$HERE/results/check.txt"
  grep -E '^(ok|FAILED)' "$HERE/results/check.txt"
  echo "ok p4-rust-judge check: 4 forms and 2 extras, lockstep and on threads; 9 of 9 planted mistakes seen"
}

# One timed run: a load-average line, then the run's one JSON line.
one() {
  printf '{"loadavg":"%s","mode":"load","what":"%s"}\n' "$(cat /proc/loadavg 2> /dev/null || echo unknown)" "$*"
  $NODE "$HERE/rj.mjs" "$ADDON" "$@"
}

FORMS="A B B-mix"

# The runs land in results/ only when all are done.
lines() {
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

measures() {
  out="$WORK/measures.jsonl"
  : > "$out"
  for run in 1 2 3; do
    for form in $FORMS; do
      for rows in 10000 1000000; do
        $TIMING sh "$HERE/run.sh" one $form parts $rows $run >> "$out"
        $TIMING sh "$HERE/run.sh" one $form flat $rows $run >> "$out"
      done
    done
  done
  for form in $FORMS; do
    for rows in 10000 1000000; do
      $TIMING node --no-warnings --expose-gc "$HERE/rj.mjs" "$ADDON" $form memory $rows >> "$out"
    done
  done
  cp "$out" "$HERE/results/measures.jsonl"
}

extras() {
  out="$WORK/extras.jsonl"
  : > "$out"
  for run in 1 2 3 4 5; do
    for form in B-two B-mix-rows; do $TIMING sh "$HERE/run.sh" one $form rate 1000000 $run >> "$out"; done
  done
  for run in 1 2 3; do
    for form in B-two B-mix-rows; do $TIMING sh "$HERE/run.sh" one $form paced 1000000 $run >> "$out"; done
  done
  cp "$out" "$HERE/results/extras.jsonl"
}

case "${1:-all}" in
  build) build ;;
  check) check ;;
  one) shift; one "$@" ;;
  lines) lines ;;
  measures) measures ;;
  extras) extras ;;
  # The readings land in results/ only when the runs are complete; else it fails.
  judge) $NODE "$HERE/judge.mjs" "$HERE/results/timing.jsonl" > "$WORK/verdict.txt" || { cat "$WORK/verdict.txt"; exit 1; }
    cp "$WORK/verdict.txt" "$HERE/results/verdict.txt"; cat "$HERE/results/verdict.txt" ;;
  all) build; check; echo "ok p4-rust-judge" ;;
  *) echo "usage: ./run.sh [build|check|lines|judge|measures|extras]"; exit 2 ;;
esac

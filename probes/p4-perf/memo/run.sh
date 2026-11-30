#!/bin/sh
# Probe P4-perf, the memo of rows handed out: the stacked form
# (probes/p4-perf/best) with a memo that keeps each row a read by key hands
# out until its row changes, read against the stacked form run in turn.
#
#   ./run.sh build     the stacked form's addon (from probes/p4-perf/best,
#                      unchanged), this folder's addon and its tests
#   ./run.sh check     the memo's lockstep check, its planted mistakes, and the
#                      stacked form's checks on the memo's forms
#   ./run.sh lines     the batches of the reading, in turn (results/timing.jsonl),
#                      about 25 minutes
#   ./run.sh reads     a read by key, five runs each, each after the box is
#                      quiet (results/reads.jsonl)
#   ./run.sh judge     the readings against the reading fixed in README.md
#                      (results/verdict.txt)
#   ./run.sh           build, check
#
# It needs Rust (the pinned toolchain), Node 22.18 or later, and a checkout of
# data at 63fea66: DATA_DIR, or `data` next to this repo.
#
# WORK is where builds go (default: target/p4-perf-memo in the repo). On a
# shared machine, HEAVY and TIMING may name a wrapper that takes a lock:
# HEAVY around builds and checks, TIMING around each timed run. Each timed run
# first waits, at most ten minutes, until the box is quiet (under 0.3 cores
# busy for two seconds), and records how busy the box was while it ran.
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../.." && pwd)
BESTDIR="$HERE/../best"
WORK=${WORK:-$ROOT/target/p4-perf-memo}
DATA_DIR=${DATA_DIR:-$(cd "$ROOT/.." && pwd)/data}
BEST="$WORK/best.node"
MEMO="$WORK/memo.node"
NODE="node --no-warnings"
export DATA_DIR
mkdir -p "$WORK" "$HERE/results"

build() {
  $HEAVY cargo build -q --release --manifest-path "$BESTDIR/Cargo.toml" --target-dir "$WORK/best-target"
  cp "$WORK/best-target/release/libp4_perf_best_addon.so" "$BEST"
  $HEAVY cargo test -q --release --manifest-path "$HERE/Cargo.toml" --target-dir "$WORK/target"
  $HEAVY cargo build -q --release --manifest-path "$HERE/Cargo.toml" --target-dir "$WORK/target"
  cp "$WORK/target/release/libp4_perf_best_addon.so" "$MEMO"
  echo "built: the stacked form's addon, and $(wc -c < "$MEMO") bytes of the memo's"
}

check() {
  out="$WORK/check.txt"
  : > "$out"
  # The memo's own check, plain and with the filter.
  for form in best:B+memo best:B+memo0 best:B+filterk+memo; do
    for rows in 10000 500; do $HEAVY $NODE "$HERE/bm.mjs" "$MEMO" $form mcheck $rows 1000 >> "$out"; done
  done
  for form in best:B+memo best:B+filterk+memo; do
    $HEAVY $NODE "$HERE/bm.mjs" "$MEMO" $form mcheck 1000000 200 >> "$out"
  done
  # The stacked form's checks, on the memo's forms.
  for rows in 10000 500; do
    $HEAVY $NODE "$HERE/bm.mjs" "$MEMO" best:B+memo check $rows 2000 >> "$out"
    $HEAVY $NODE "$HERE/bm.mjs" "$MEMO" best:B+filterk+memo vcheck $rows 1000 >> "$out"
    $HEAVY $NODE "$HERE/bm.mjs" "$MEMO" best:B+memo audit $rows 4000 >> "$out"
  done
  $HEAVY $NODE "$HERE/bm.mjs" "$MEMO" best:B+memo check 1000000 500 >> "$out"
  if grep -q '^FAILED' "$out"; then grep '^FAILED' "$out"; echo "FAILED p4-perf-memo check"; exit 1; fi
  # Each planted mistake must make the memo's check fail, plain and with the filter.
  n=0
  for p in nodrop:best:B+memo nokeep:best:B+memo nodrop:best:B+filterk+memo nokeep:best:B+filterk+memo; do
    plant=${p%%:*}
    form=${p#*:}
    if RJ_PLANT=$plant $HEAVY $NODE "$HERE/bm.mjs" "$MEMO" $form mcheck 500 1000 > "$WORK/plant.txt" 2>&1; then
      cat "$WORK/plant.txt"
      echo "FAILED p4-perf-memo check: the planted mistake '$plant' ($form) was not seen"; exit 1
    fi
    if grep -q '^FAILED' "$WORK/plant.txt"; then grep '^FAILED' "$WORK/plant.txt" >> "$out"; else echo "FAILED p4-perf-memo mcheck: $form at 500 rows (planted: $plant; it threw)" >> "$out"; fi
    n=$((n + 1))
  done
  cp "$out" "$HERE/results/check.txt"
  echo "ok p4-perf-memo check: $(grep -c '^ok' "$out") checks pass; $n of $n planted mistakes seen"
}

# The reading's checksum: the README's section "The reading, fixed before any
# run", up to the next section, without the blank lines at its end (the
# section was last on the page when the runs began). Kept before each set of
# timed runs, so the judge can show the reading did not change after them.
reading() {
  awk '/^## /{on = ($0 == "## The reading, fixed before any run")} on {l[++n] = $0} END {while (n > 0 && l[n] == "") n--; for (i = 1; i <= n; i++) print l[i]}' "$HERE/README.md" | sha256sum | cut -d' ' -f1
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

# One timed run: a load line, then the run's one JSON line. The stacked
# form's own forms run from its own folder, unchanged; the memo's from here.
one() {
  form=$1 mode=$2 rows=$3 run=$4
  quiet
  printf '{"loadavg":"%s","mode":"load","what":"%s"}\n' "$(cat /proc/loadavg 2> /dev/null || echo unknown)" "$form $mode $rows $run"
  case $form in
    *memo*) $NODE "$HERE/bm.mjs" "$MEMO" $form $mode $rows $run ;;
    *) $NODE "$BESTDIR/bm.mjs" "$BEST" $form $mode $rows $run ;;
  esac
}

FORMS="best:B best:B+memo0 best:B+memo best:B+filterk best:B+filterk+memo"

lines() {
  out="$WORK/timing.jsonl"
  : > "$out"
  printf '{"mode":"reading","sha256":"%s","at":"%s","before":"lines"}\n' "$(reading)" "$(date -u +%Y-%m-%dT%H:%M:%SZ)" >> "$out"
  for run in 1 2 3; do
    for form in $FORMS; do $TIMING sh "$HERE/run.sh" one $form paced 1000000 $run >> "$out"; done
  done
  cp "$out" "$HERE/results/timing.jsonl"
}

reads() {
  out="$WORK/reads.jsonl"
  : > "$out"
  printf '{"mode":"reading","sha256":"%s","at":"%s","before":"reads"}\n' "$(reading)" "$(date -u +%Y-%m-%dT%H:%M:%SZ)" >> "$out"
  for run in 1 2 3 4 5; do
    for rows in 10000 1000000; do
      for form in obj best memo memow; do
        $TIMING sh "$HERE/run.sh" readone $rows $form $run >> "$out"
      done
    done
  done
  cp "$out" "$HERE/results/reads.jsonl"
}

# One timed read run, after the box is quiet.
readone() {
  quiet
  $NODE --expose-gc "$HERE/reads.mjs" "$MEMO" "$@"
}

case "${1:-all}" in
  build) build ;;
  check) check ;;
  one) shift; one "$@" ;;
  readone) shift; readone "$@" ;;
  lines) lines ;;
  reads) reads ;;
  reading) reading ;;
  judge) $NODE "$HERE/judge.mjs" "$HERE/results" "$(reading)" > "$WORK/verdict.txt" || { cat "$WORK/verdict.txt"; exit 1; }
    cp "$WORK/verdict.txt" "$HERE/results/verdict.txt"; cat "$HERE/results/verdict.txt" ;;
  all) build; check; echo "ok p4-perf-memo" ;;
  *) echo "usage: ./run.sh [build|check|lines|reads|judge]"; exit 2 ;;
esac

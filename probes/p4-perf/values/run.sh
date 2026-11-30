#!/bin/sh
# Probe P4-perf, values: the four forms of SHAPES question 2 (key order K1 or
# K2, `undefined` U1 or U2), checked, then timed in turn, then read against
# the reading fixed in README.md before the run.
#
#   ./run.sh build    the addon (the stacked form's crate with src/vals.rs) and its tests
#   ./run.sh check    round trips, Rust's `equals`, the same row on server and
#                     client (NOTES 50), and three planted mistakes that must
#                     each make a check fail (results/check.txt)
#   ./run.sh time     5 rounds; in each, every group once, form A then form B
#                     (results/timing.jsonl), about an hour
#   ./run.sh more     5 more rounds of the groups the judge names (a side
#                     spread over 20 %) (results/timing-more.jsonl)
#   ./run.sh judge    the verdict, read mechanically (results/verdict.txt)
#   ./run.sh          build, check
#
# It needs Rust (the pinned toolchain), Node 22.18 or later, and a checkout
# of data 5 (branch data-5): DATA_DIR, or `data5` next to this repo.
#
# WORK is where builds go (default: target/p4-perf-values in the repo). On a
# shared machine, HEAVY and TIMING may name a wrapper that takes a lock:
# HEAVY around builds and checks, TIMING around each timed run. Each timed
# run first waits, at most ten minutes, until the box is quiet (under 0.3
# cores busy for two seconds), and records how busy the box was.
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../.." && pwd)
WORK=${WORK:-$ROOT/target/p4-perf-values}
DATA_DIR=${DATA_DIR:-$(cd "$ROOT/.." && pwd)/data5}
ADDON="$WORK/values.node"
NODE="node --no-warnings --expose-gc"
export DATA_DIR
mkdir -p "$WORK" "$HERE/results"

build() {
  $HEAVY cargo test -q --release --manifest-path "$HERE/Cargo.toml" --target-dir "$WORK/target"
  $HEAVY cargo build -q --release --manifest-path "$HERE/Cargo.toml" --target-dir "$WORK/target"
  cp "$WORK/target/release/libp4_perf_best_addon.so" "$ADDON"
  echo "built: $(wc -c < "$ADDON") bytes of the addon"
}

check() {
  out="$WORK/check.txt"
  $HEAVY $NODE "$HERE/values.mjs" "$ADDON" check > "$out" || { cat "$out"; echo "FAILED p4-perf-values check"; exit 1; }
  n=0
  for plant in k2append nolaw k2flat; do
    if $HEAVY $NODE "$HERE/values.mjs" "$ADDON" check $plant > "$WORK/plant.txt" 2>&1; then
      cat "$WORK/plant.txt"; echo "FAILED p4-perf-values check: the planted mistake '$plant' was not seen"; exit 1
    fi
    grep '^FAILED' "$WORK/plant.txt" | sed "s/^/planted $plant: /" >> "$out"
    n=$((n + 1))
  done
  cp "$out" "$HERE/results/check.txt"
  echo "ok p4-perf-values check: $(grep -c '^ok' "$out") checks pass; $n of $n planted mistakes seen"
}

# The code that runs, by checksum, kept before the first timed run.
sums() {
  (cd "$HERE" && sha256sum Cargo.toml Cargo.lock src/*.rs codec.mjs make.mjs forms.mjs values.mjs judge.mjs run.sh)
  echo "data 5 at $(git -C "$DATA_DIR" rev-parse HEAD)"
}

# Waits until the box is quiet: under 0.3 cores busy over two seconds.
quiet() {
  i=0
  while [ $i -lt 300 ]; do
    a=$(awk '/^cpu /{print $2+$3+$4+$7+$8+$9}' /proc/stat)
    sleep 2
    b=$(awk '/^cpu /{print $2+$3+$4+$7+$8+$9}' /proc/stat)
    [ $((b - a)) -lt 60 ] && return 0
    i=$((i + 1))
  done
}

# One timed run: a load line, then the run's one JSON line.
one() {
  path=$1 form=$2 shape=$3 rows=$4 run=$5
  quiet
  printf '{"loadavg":"%s","mode":"load","what":"%s"}\n' "$(cat /proc/loadavg 2> /dev/null || echo unknown)" "$path $form $shape $rows $run"
  $NODE "$HERE/values.mjs" "$ADDON" time $path $form $shape $rows $run
}

# The groups: path, shape, rows. K compares K1U1 with K2U1; U compares K1U1 with K1U2.
GROUPS_K="rust:K:10000 rust:K:1000000 p3:R:10000 p3:F:10000 p3:N:10000 p3:R:1000000 p3:F:1000000 p3:N:1000000
p4:R:10000 p4:F:10000 p4:N:10000 p4:R:1000000 p4:F:1000000 p4:N:1000000
p5:R:10000 p5:F:10000 p5:N:10000 p5:R:1000000 p5:F:1000000 p5:N:1000000 p6:R:0 p6:F:0 p6:N:0"
GROUPS_U="rust:U:10000 rust:U:1000000 p3:Fu:10000 p3:Fu:1000000 p4:Fu:10000 p4:Fu:1000000 p5:Fu:10000 p5:Fu:1000000 p6:Fu:0"

# One round over the groups given: each group's form A, then its form B.
round() {
  run=$1 out=$2
  shift 2
  for g in "$@"; do
    path=${g%%:*} rest=${g#*:}
    shape=${rest%%:*} rows=${rest#*:}
    case $shape in R | F | N | K) a=K1U1 b=K2U1 ;; *) a=K1U1 b=K1U2 ;; esac
    for form in $a $b; do $TIMING sh "$HERE/run.sh" one $path $form $shape $rows $run >> "$out"; done
  done
}

time_all() {
  [ -f "$HERE/results/code-before-run.txt" ] || sums > "$HERE/results/code-before-run.txt"
  out="$WORK/timing.jsonl"
  : > "$out"
  for run in 1 2 3 4 5; do
    # shellcheck disable=SC2086
    round $run "$out" $GROUPS_K $GROUPS_U
    cp "$out" "$HERE/results/timing.jsonl"
  done
}

more() {
  groups=$(cat "$HERE/results/more.txt")
  [ -n "$groups" ] || { echo "no group needs more runs"; return 0; }
  out="$WORK/timing-more.jsonl"
  : > "$out"
  for run in 6 7 8 9 10; do
    # shellcheck disable=SC2086
    round $run "$out" $groups
    cp "$out" "$HERE/results/timing-more.jsonl"
  done
}

case "${1:-all}" in
  build) build ;;
  check) check ;;
  one) shift; one "$@" ;;
  time) time_all ;;
  more) more ;;
  sums) sums ;;
  judge) $NODE "$HERE/judge.mjs" "$HERE/results" > "$WORK/verdict.txt" || { cat "$WORK/verdict.txt"; exit 1; }
    cp "$WORK/verdict.txt" "$HERE/results/verdict.txt"; cat "$HERE/results/verdict.txt" ;;
  all) build; check; echo "ok p4-perf-values" ;;
  *) echo "usage: ./run.sh [build|check|time|more|judge]"; exit 2 ;;
esac

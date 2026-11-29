#!/bin/sh
# Probe P4-perf, the Rust side: ways to make form B-R's Rust side faster,
# each read against the baseline (probes/p4-rust-judge, form B-R), in turn.
#
#   ./run.sh build     the baseline's addon (from probes/p4-rust-judge, unchanged),
#                      this probe's addon and its tests, and the native bench
#   ./run.sh check     lockstep and threaded checks for the ways, in each form;
#                      planted mistakes each make a check fail
#   ./run.sh bench     the native bench of each way (no Node; not the reading)
#   ./run.sh lines     P4's two lines for every variant below, in turn with the
#                      baseline (results/timing.jsonl)
#   ./run.sh extras    the stack with no link thread, alone and as two and
#                      three groups, in turn with the baseline (results/extras.jsonl)
#   ./run.sh measures  where the main thread's time goes, and memory
#                      (results/measures.jsonl); not part of the readings
#   ./run.sh summary   the tables, from the kept runs
#   ./run.sh           build, check
#
# It needs Rust (the pinned toolchain), Node 22.18 or later, and a checkout of
# data at 63fea66: DATA_DIR, or `data` next to this repo.
#
# WORK is where builds go (default: target/p4-perf-rust in the repo). On a
# shared machine, HEAVY and TIMING may name a wrapper that takes a lock:
# HEAVY around builds and checks, TIMING around each timed run. Each timed run
# first waits, at most ten minutes, until the box is quiet (under 0.3 cores
# busy for two seconds), and records how busy the box was while it ran.
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../.." && pwd)
WORK=${WORK:-$ROOT/target/p4-perf-rust}
DATA_DIR=${DATA_DIR:-$(cd "$ROOT/.." && pwd)/data}
BASE="$WORK/base.node"
PERF="$WORK/perf.node"
BENCH="$WORK/target/release/bench"
NODE="node --no-warnings"
export DATA_DIR
mkdir -p "$WORK" "$HERE/results"

# The variants: label, addon, form, option bits (src/engine.rs, O_*), groups,
# and which sizes get paced runs: both, big (a million rows only) or none
# (rate runs: both sizes, always). A way that leaves the main thread's work as
# it was gets no paced runs of its own; the stacks carry it.
#   1 the apply on a second thread      4 way 1, in place       8 way 2, slots
#  16 way 5b, the gate                 32 way 5c, link thread  64 the check's table
# 128 way 5a, huge pages              256 way 5d, hash first  512 way 5e, prefetch
# 1024 way 5f, the link reads the asks
VARIANTS="
base       base B     0    1 both
base-two   base B-two 0    1 both
t          perf B     0    1 none
v1         perf B     4    1 big
v2         perf B     8    1 big
v5a        perf B     128  1 none
v5b        perf B     16   1 none
v5c        perf B     32   1 none
v5f        perf B     1056 1 none
v5d        perf B     264  1 none
v5e        perf B     520  1 none
stack      perf B     1468 1 both
stack-pf   perf B     1724 1 big
g2-t       perf B     0    2 big
g3-t       perf B     0    3 big
g2-stack   perf B     1468 2 big
g3-stack   perf B     1468 3 big
mix-base   base B-mix 0    1 both
mix-stack  perf B-mix 1468 1 both
"

build() {
  $HEAVY cargo build -q --release --manifest-path "$HERE/../../p4-rust-judge/Cargo.toml" --target-dir "$WORK/base-target"
  cp "$WORK/base-target/release/libp4_rust_judge_addon.so" "$BASE"
  $HEAVY cargo test -q --release --manifest-path "$HERE/Cargo.toml" --target-dir "$WORK/target"
  $HEAVY cargo build -q --release --manifest-path "$HERE/Cargo.toml" --target-dir "$WORK/target"
  cp "$WORK/target/release/libp4_perf_rust_addon.so" "$PERF"
  $HEAVY cargo build -q --release --manifest-path "$HERE/Cargo.toml" --target-dir "$WORK/target" --no-default-features --features bench --bin bench
  echo "built: the baseline's addon, $(wc -c < "$PERF") bytes of this probe's addon, and the bench"
}

check() {
  out="$WORK/check.txt"
  : > "$out"
  for opts in 0 4 8 12 1468 1724; do
    for form in B B-mix B-two B-mix-rows; do
      for rows in 10000 500; do
        RJ_OPTS=$opts $HEAVY $NODE "$HERE/rj.mjs" "$PERF" $form check $rows 2000 | sed "s/^/opts $opts: /" >> "$out"
      done
      RJ_OPTS=$opts $HEAVY $NODE "$HERE/rj.mjs" "$PERF" $form audit 500 4000 | sed "s/^/opts $opts: /" >> "$out"
    done
    RJ_OPTS=$opts $HEAVY $NODE "$HERE/rj.mjs" "$PERF" B check 1000000 500 | sed "s/^/opts $opts: /" >> "$out"
    RJ_OPTS=$opts $HEAVY $NODE "$HERE/rj.mjs" "$PERF" B-mix audit 10000 4000 | sed "s/^/opts $opts: /" >> "$out"
  done
  # Several groups: each group's rows and versions, threaded, at 500 rows a group.
  for opts in 0 1468; do
    RJ_GROUPS=3 RJ_OPTS=$opts $HEAVY $NODE "$HERE/rj.mjs" "$PERF" B audit 1500 4000 | sed "s/^/opts $opts, 3 groups: /" >> "$out"
  done
  if grep -q FAILED "$out"; then grep FAILED "$out"; echo "FAILED p4-perf-rust check"; exit 1; fi
  # Each planted mistake must make its check fail, with no way on and with the stack.
  n=0
  for opts in 0 1468; do
    for p in applied:B:check trust:B-mix:check stale-app:B-mix:check fold:B:check trust:B-mix:audit applied:B:audit; do
      plant=${p%%:*}
      rest=${p#*:}
      form=${rest%%:*}
      mode=${rest#*:}
      if RJ_OPTS=$opts RJ_PLANT=$plant $HEAVY $NODE "$HERE/rj.mjs" "$PERF" $form $mode 500 2000 > "$WORK/plant.txt"; then
        cat "$WORK/plant.txt"
        echo "FAILED p4-perf-rust check: the planted mistake '$plant' ($form, $mode, opts $opts) was not seen"; exit 1
      fi
      sed "s/^/opts $opts: /" "$WORK/plant.txt" >> "$out"
      n=$((n + 1))
    done
  done
  cp "$out" "$HERE/results/check.txt"
  echo "ok p4-perf-rust check: $(grep -c '^opts.*: ok' "$out") checks pass; $n of $n planted mistakes seen"
}

# Every bench run, under one hold of the timing lock (about 10 minutes).
bench() {
  out="$WORK/bench.jsonl"
  : > "$out"
  $TIMING sh "$HERE/run.sh" bench-all "$out"
  cp "$out" "$HERE/results/bench.jsonl"
}

bench_all() {
  quiet
  for run in 1 2 3; do
    for rows in 10000 1000000; do
      for opts in 64 0 1 4 8 12 140 268 524 13 172 1196 1468 1724 1469; do
        "$BENCH" $rows $opts 5 1 >> "$1"
      done
    done
  done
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
  label=$1 addon=$2 form=$3 opts=$4 groups=$5 mode=$6 rows=$7 run=$8
  quiet
  printf '{"loadavg":"%s","mode":"load","what":"%s"}\n' "$(cat /proc/loadavg 2> /dev/null || echo unknown)" "$label $mode $rows $run"
  case $addon in base) a=$BASE ;; *) a=$PERF ;; esac
  RJ_WHAT=$label RJ_OPTS=$opts RJ_GROUPS=$groups $NODE "$HERE/rj.mjs" "$a" $form $mode $rows $run
}

# Every variant, for one mode, size and run, in turn.
round() {
  round_of "$VARIANTS" "$@"
}

round_of() {
  list=$1 mode=$2 rows=$3 run=$4 out=$5
  echo "$list" | while read -r label addon form opts groups paced; do
    [ -z "$label" ] && continue
    if [ "$mode" = paced ] && [ "$paced" = none ]; then continue; fi
    if [ "$mode" = paced ] && [ "$paced" = big ] && [ "$rows" != 1000000 ]; then continue; fi
    $TIMING sh "$HERE/run.sh" one $label $addon $form $opts $groups $mode $rows $run >> "$out"
  done
}

# The paced runs alone (a second pass), into their own file.
lines_paced() {
  out="$WORK/paced.jsonl"
  : > "$out"
  for run in 1 2 3; do
    for rows in 1000000 10000; do round paced $rows $run "$out"; done
  done
}

# The runs land in results/ only when all are done.
lines() {
  out="$WORK/timing.jsonl"
  : > "$out"
  for run in 1 2 3 4 5; do
    for rows in 1000000 10000; do round rate $rows $run "$out"; done
  done
  for run in 1 2 3; do
    for rows in 1000000 10000; do round paced $rows $run "$out"; done
  done
  cp "$out" "$HERE/results/timing.jsonl"
}

# The stack with no link thread (ways 0, 1, 2, 5a, 5b, 5d: the kernel's
# thread does all the Rust side's work, the stand-in network included), alone
# and as two and three groups, in turn with the baseline.
EXTRAS="
base       base B     0    1 big
stack-1t   perf B     412  1 big
g2-1t      perf B     412  2 big
g3-1t      perf B     412  3 big
"

extras() {
  out="$WORK/extras.jsonl"
  : > "$out"
  for run in 1 2 3 4 5; do
    for rows in 1000000 10000; do round_of "$EXTRAS" rate $rows $run "$out"; done
  done
  for run in 1 2 3; do round_of "$EXTRAS" paced 1000000 $run "$out"; done
  cp "$out" "$HERE/results/extras.jsonl"
}

measures() {
  out="$WORK/measures.jsonl"
  : > "$out"
  for label in base stack; do
    case $label in base) a=base o=0 ;; *) a=perf o=1468 ;; esac
    for rows in 10000 1000000; do
      $TIMING sh "$HERE/run.sh" one $label $a B $o 1 parts $rows 1 >> "$out"
      $TIMING sh "$HERE/run.sh" one $label $a B $o 1 flat $rows 1 >> "$out"
    done
  done
  for v in "base base 0" "t perf 0" "v2 perf 8" "stack perf 1468"; do
    set -- $v
    for rows in 10000 1000000; do
      case $2 in base) a=$BASE ;; *) a=$PERF ;; esac
      RJ_WHAT=$1 RJ_OPTS=$3 $TIMING $NODE --expose-gc "$HERE/rj.mjs" "$a" B memory $rows >> "$out"
    done
  done
  cp "$out" "$HERE/results/measures.jsonl"
}

case "${1:-all}" in
  build) build ;;
  check) check ;;
  bench) bench ;;
  bench-all) bench_all "$2" ;;
  one) shift; one "$@" ;;
  lines) lines ;;
  lines-paced) lines_paced ;;
  extras) extras ;;
  measures) measures ;;
  summary) $NODE "$HERE/summary.mjs" ;;
  all) build; check; echo "ok p4-perf-rust" ;;
  *) echo "usage: ./run.sh [build|check|bench|lines|measures|summary]"; exit 2 ;;
esac

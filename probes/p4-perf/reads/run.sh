#!/bin/sh
# Probe P4-perf, reads and served views: P4-rust-judge's form B-R with the
# ways to make a server's reads and served views cheaper. See README.md,
# rd.mjs (the served views) and reads.mjs (reads by key, making rows).
#
#   ./run.sh build     the addon (a small crate of its own) and its tests
#   ./run.sh check     lockstep checks of every form, and the planted
#                      mistakes, each of which must be seen
#   ./run.sh reads     reads by key, making rows, the heap a kept row costs,
#                      and Rust's side of the two encodings
#                      (results/reads.jsonl), three runs each
#   ./run.sh lines     P4's two lines, read P4's way, for the baseline and
#                      each form, taking turns (results/timing.jsonl)
#   ./run.sh ways      each way alone on each view, one 10 s paced run each
#                      (results/ways.jsonl); a survey, not P4's reading
#   ./run.sh side      data 4's ordered view at a million rows, one short
#                      run each (results/side.jsonl)
#   ./run.sh memory    the heap and the process with each view built
#                      (results/memory.jsonl)
#   ./run.sh judge     the readings and the tables (results/verdict.txt)
#   ./run.sh           build, check
#
# It needs Rust (the pinned toolchain), Node 22.18 or later, and a checkout of
# data at 63fea66: DATA_DIR, or `data` next to this repo.
#
# WORK is where builds go (default: target/p4-perf-reads in the repo). On a
# shared machine, HEAVY and TIMING may name a wrapper that takes a lock:
# HEAVY around builds and checks, TIMING around each timed run.
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../.." && pwd)
WORK=${WORK:-$ROOT/target/p4-perf-reads}
DATA_DIR=${DATA_DIR:-$(cd "$ROOT/.." && pwd)/data}
ADDON="$WORK/rd.node"
NODE="node --no-warnings"
export DATA_DIR
mkdir -p "$WORK" "$HERE/results"

build() {
  $HEAVY cargo test -q --release --manifest-path "$HERE/Cargo.toml" --target-dir "$WORK/target"
  $HEAVY cargo build -q --release --manifest-path "$HERE/Cargo.toml" --target-dir "$WORK/target"
  cp "$WORK/target/release/libp4_perf_reads_addon.so" "$ADDON"
  echo "built: $(wc -c < "$ADDON") bytes of addon"
}

CHECKED="B B+key B+id B+keys B+bound B+shape B+lazy B+proj B+id+keys+shape"
for v in sum sumd top topi filter filterk; do CHECKED="$CHECKED A+$v B+$v B+id+$v B+keys+$v B+shape+$v B+lazy+$v"; done
for v in sum sumd top topi filterk; do CHECKED="$CHECKED B+proj+$v B+id+keys+proj+$v"; done
CHECKED="$CHECKED B+key+filter B+id+keys+shape+filter B+id+keys+lazy+filter B+ids B+ids+sum B+ids+proj+sum B+ids+filter B+ids+id+shape+filter B+ids+top B+ids+id+proj+top B+ids+proj+sumd B+ids+proj+filterk B+ids+proj+topi"

check() {
  out="$WORK/check.txt"
  : > "$out"
  for form in $CHECKED; do
    $HEAVY $NODE "$HERE/rd.mjs" "$ADDON" $form check 10000 1000 >> "$out"
    $HEAVY $NODE "$HERE/rd.mjs" "$ADDON" $form check 500 1000 >> "$out"
  done
  for form in B+sum B+id+keys+proj+sumd B+keys+filter B+id+keys+shape+filter B+id+keys+lazy+filter B+proj+topi B+ids+id+shape+filter B+ids+proj+topi; do
    $HEAVY $NODE "$HERE/rd.mjs" "$ADDON" $form check 1000000 400 >> "$out"
  done
  # Each planted mistake must make its check fail.
  for p in stale:B+id nodrop:B+key skip:B+sum skip:B+ids+proj+sumd skip:B+filterk; do
    plant=${p%%:*}
    form=${p#*:}
    if RJ_PLANT=$plant $HEAVY $NODE "$HERE/rd.mjs" "$ADDON" $form check 10000 1000 >> "$out"; then
      echo "FAILED p4-perf-reads check: the planted mistake '$plant' ($form) was not seen"; exit 1
    fi
  done
  cp "$out" "$HERE/results/check.txt"
  n=$(grep -c '^ok' "$HERE/results/check.txt")
  if grep -q '^FAILED p4-perf-reads check: [^(]*$' "$HERE/results/check.txt"; then echo "FAILED p4-perf-reads check"; exit 1; fi
  echo "ok p4-perf-reads check: $n checks pass; 5 of 5 planted mistakes seen"
}

# One timed run: a load-average line, then the run's one JSON line.
one() {
  printf '{"loadavg":"%s","mode":"load","what":"%s"}\n' "$(cat /proc/loadavg 2> /dev/null || echo unknown)" "$*"
  $NODE "$HERE/rd.mjs" "$ADDON" "$@"
}

MAKERS="full shape keeptext proj lazy proxy json"
READS="obj objid none bound key id shape proj rustproj lazy proxy id+shape id+proj id+lazy slot slot+id slot+id+proj"

reads() {
  out="$WORK/reads.jsonl"
  : > "$out"
  for run in 1 2 3; do
    for shape in row strings big; do
      for rows in 10000 1000000; do
        r=$rows
        [ "$shape" = big ] && [ "$rows" = 1000000 ] && r=250000
        for m in $MAKERS; do $TIMING $NODE --expose-gc "$HERE/reads.mjs" make "$ADDON" $shape $r $m $run >> "$out"; done
      done
    done
    for rows in 10000 1000000; do
      for f in $READS; do $TIMING $NODE "$HERE/reads.mjs" read "$ADDON" $rows $f $run >> "$out"; done
    done
    # Rust's side of the two encodings (stderr carries the line).
    $TIMING cargo test -q --release --manifest-path "$HERE/Cargo.toml" --target-dir "$WORK/target" -- --ignored --nocapture encodings 2>&1 | grep '^{' >> "$out"
  done
  for rows in 10000 1000000; do
    for f in obj objid none key id id+proj id+lazy; do $TIMING $NODE --expose-gc "$HERE/reads.mjs" mem "$ADDON" $rows $f >> "$out"; done
  done
  cp "$out" "$HERE/results/reads.jsonl"
}

# The forms read P4's way, in turn: the baselines first in each round.
FORMS=${FORMS:-"B A A+sum B+sum B+proj+sum B+ids+proj+sum A+filter B+filter B+id+filter B+ids+id+shape+filter A+top B+top B+ids+id+proj+top A+sumd B+sumd B+ids+proj+sumd A+filterk B+filterk B+ids+proj+filterk A+topi B+topi B+ids+proj+topi"}

# The sizes each form is read at. data 4's ordered view does a pass over
# every row each commit: at a million rows it does not keep up (a side run
# shows it), so it is read at 10,000. A way alone is read at a million rows
# (its 10 s survey runs cover 10,000).
sizes() {
  case "$1" in
    *+top | *+top+*) echo 10000 ;;
    B+proj+sum | B+id+filter) echo 1000000 ;;
    *) echo 10000 1000000 ;;
  esac
}

lines() {
  out="$WORK/timing.jsonl"
  : > "$out"
  for run in 1 2 3 4 5; do
    for form in $FORMS; do
      for rows in $(sizes $form); do $TIMING sh "$HERE/run.sh" one $form rate $rows $run >> "$out"; done
    done
  done
  for run in 1 2 3; do
    for form in $FORMS; do
      for rows in $(sizes $form); do $TIMING sh "$HERE/run.sh" one $form paced $rows $run >> "$out"; done
    done
  done
  cp "$out" "$HERE/results/timing.jsonl"
}

# Each way alone, on each view: one paced run of 10 s each, at both sizes
# (results/ways.jsonl). Not P4's reading: a survey beside it.
ways() {
  out="$WORK/ways.jsonl"
  : > "$out"
  for rows in 10000 1000000; do
    for form in B B+keys B+id B+ids; do RJ_SECONDS=10 $TIMING sh "$HERE/run.sh" one $form paced $rows 1 >> "$out"; done
    for v in sum sumd topi filterk filter; do
      for w in "" proj shape lazy id keys ids; do
        [ "$v" = filter ] && [ "$w" = proj ] && continue
        form=B${w:++$w}+$v
        RJ_SECONDS=10 $TIMING sh "$HERE/run.sh" one $form paced $rows 1 >> "$out"
      done
      RJ_SECONDS=10 $TIMING sh "$HERE/run.sh" one A+$v paced $rows 1 >> "$out"
    done
  done
  cp "$out" "$HERE/results/ways.jsonl"
}

# One short paced run of data 4's ordered view at a million rows, each form
# (results/side.jsonl): it shows how far it falls behind.
side() {
  out="$WORK/side.jsonl"
  : > "$out"
  for form in A+top B+ids+id+proj+top; do
    RJ_SECONDS=10 $TIMING timeout 900 sh "$HERE/run.sh" one $form paced 1000000 1 >> "$out" || echo "{\"probe\":\"p4-perf-reads\",\"form\":\"$form\",\"rows\":1000000,\"mode\":\"paced\",\"timedOut\":true}" >> "$out"
  done
  cp "$out" "$HERE/results/side.jsonl"
}

memory() {
  out="$WORK/memory.jsonl"
  : > "$out"
  for form in $FORMS; do
    for rows in $(sizes $form); do $TIMING $NODE --expose-gc "$HERE/rd.mjs" "$ADDON" $form memory $rows >> "$out"; done
  done
  cp "$out" "$HERE/results/memory.jsonl"
}

case "${1:-all}" in
  build) build ;;
  check) check ;;
  one) shift; one "$@" ;;
  reads) reads ;;
  lines) lines ;;
  memory) memory ;;
  side) side ;;
  ways) ways ;;
  judge) $NODE "$HERE/judge.mjs" "$HERE/results" > "$WORK/verdict.txt" || { cat "$WORK/verdict.txt"; exit 1; }
    cp "$WORK/verdict.txt" "$HERE/results/verdict.txt"; cat "$HERE/results/verdict.txt" ;;
  all) build; check; echo "ok p4-perf-reads" ;;
  *) echo "usage: ./run.sh [build|check|reads|lines|memory|judge]"; exit 2 ;;
esac

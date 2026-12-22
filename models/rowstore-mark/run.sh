#!/bin/sh
# The row store's window mark: RowMark.tla.  Rerun every check.  See
# README.md.
#
#   TLA_JAR  the TLA+ tools jar (tla2tools.jar)             required
#   WORK     a scratch folder for TLC's files               default ./target/work
#   WORKERS  TLC worker threads                             default 1
#   LIMIT    seconds one run may take                       default 1800
#   JAVA_MEM the JVM's memory flags                         default -Xmx2g
#
#   ./run.sh              the small bounds, the variants, the plants, the reach checks
#   ./run.sh big          also the big bounds (each under ten minutes)
#   ./run.sh NAME...      only the named checks, for example: ./run.sh main asis-long
#   ./run.sh mutants      the mutant tool (README, "The mutants")
#
# Each line names a bound and what the run must end as:
#   pass      no property fails
#   violated  a property fails: a reach check ("the goal is never reached"),
#             so the goal is reached; or a planted mistake, or the design as
#             written, or a fix left out, as the README says
# The trace of each failing run goes to results/traces/NAME.txt, and one
# line a run to results/runs.txt (with "big", else results/runs-small.txt).
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
: "${TLA_JAR:?set TLA_JAR to the path of tla2tools.jar}"
WORK=${WORK:-$HERE/target/work}
mkdir -p "$WORK"; WORK=$(cd "$WORK" && pwd)
WORKERS=${WORKERS:-1}
LIMIT=${LIMIT:-1800}
JAVA_MEM=${JAVA_MEM:--Xmx2g}

if [ "${1:-}" = "mutants" ]; then
  export TLA_JAR JAVA_MEM
  python3 "$HERE/../tools/mutants.py" run "$HERE/RowMark.tla" \
    --cfg "$HERE/main.cfg" --cfg "$HERE/cut.cfg" --cfg "$HERE/long-main.cfg" \
    --cfg "$HERE/long-cut.cfg" --cfg "$HERE/long.cfg" \
    --out "$HERE/results/mutants" --work "$WORK/mutants" --limit 300 --workers 1
  st=$?
  rm -rf "$WORK/mutants"
  exit $st
fi

SMALL="main:pass cut:pass long-main:pass long-cut:pass long:pass both:pass
asis-long:violated hold:violated ptrfirst:violated
plant-markafter:violated plant-nolook:violated plant-freeearly:violated
plant-bitafter:violated plant-cutnolook:violated
reach-closed:violated reach-open:violated reach-torn:violated reach-two:violated
reach-walk:violated reach-freed:violated reach-cutedit:violated
reach-longfreed:violated reach-held:violated"
BIG="big-main:pass big:pass big-cut:pass"

LIST="$SMALL"; OUT=runs-small.txt
if [ "${1:-}" = "big" ]; then LIST="$SMALL $BIG"; OUT=runs.txt; shift; fi
if [ $# -gt 0 ]; then
  PICK=""
  for item in $SMALL $BIG; do
    for name in "$@"; do [ "$name" = "${item%%:*}" ] && PICK="$PICK $item"; done
  done
  LIST=$PICK; OUT=runs-picked.txt
fi

mkdir -p "$HERE/results/traces"
: > "$HERE/results/$OUT"
bad=0
for item in $LIST; do
  cfg=${item%%:*}; want=${item#*:}
  dir="$WORK/$cfg"
  rm -rf "$dir"; mkdir -p "$dir"
  cp "$HERE/RowMark.tla" "$HERE/$cfg.cfg" "$dir/"
  t0=$(date +%s)
  (cd "$dir" && timeout -k 10 "$LIMIT" java $JAVA_MEM -XX:+UseParallelGC \
      -cp "$TLA_JAR" tlc2.TLC -noGenerateSpecTE -workers "$WORKERS" -metadir "$dir/meta" \
      -config "$cfg.cfg" RowMark.tla) > "$dir/out.txt" 2>&1
  t1=$(date +%s)
  if grep -q "No error has been found" "$dir/out.txt"; then got=pass
  elif grep -q -E "(is|was) violated" "$dir/out.txt"; then got=violated
  else got=error; fi
  what=$(grep -m 1 -E "(Invariant|Action property|Temporal propert(y|ies)) .* (is|was) violated" "$dir/out.txt" |
         sed -E 's/^Error: //; s/ (is|was) violated\.?//')
  note=""; [ -n "$what" ] && note="; fails: $what"
  steps=$(grep -cE "^State [0-9]+:" "$dir/out.txt")
  [ "$got" = violated ] && note="$note, $steps states in the trace"
  states=$(grep -E "states generated, .* distinct" "$dir/out.txt" | tail -n 1 |
           sed -E 's/ states generated, / generated, /; s/ distinct states found.*/ distinct/')
  depth=$(grep -E "^The depth" "$dir/out.txt" | sed -E 's/[^0-9]//g')
  mark=ok; [ "$got" = "$want" ] || { mark=WRONG; bad=1; }
  echo "$mark $cfg: $got (want $want); $states; depth $depth; $((t1 - t0)) s$note" |
    tee -a "$HERE/results/$OUT"
  if [ "$got" = violated ]; then
    sed -n -E '/(is|was) violated/,$p' "$dir/out.txt" | grep -v -E "^(Progress|Finished|The depth|[0-9]+ states generated|Picked up JAVA_TOOL)" \
      > "$HERE/results/traces/$cfg.txt"
  fi
  rm -rf "$dir"
done
[ $bad = 0 ] && echo "ok rowstore-mark" || { echo "FAILED rowstore-mark"; exit 1; }

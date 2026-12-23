#!/bin/sh
# The recover command's log order, with terms: RecoverTerms.tla.  Rerun
# every check.  See README.md.
#
#   TLA_JAR  the TLA+ tools jar (tla2tools.jar)             required
#   WORK     a scratch folder for TLC's files               default ./target/work
#   WORKERS  TLC worker threads                             default 1
#   LIMIT    seconds one run may take                       default 3600
#   JAVA_MEM the JVM's memory flags                         default -Xmx2g
#
#   ./run.sh              the small bounds, the variants, the reach checks
#   ./run.sh big          also the five-voter bounds (each under ten minutes)
#   ./run.sh NAME...      only the named checks, for example: ./run.sh four long-ack
#   ./run.sh mutants      the mutant tool (README, "The mutants")
#
# Each line names a bound and what the run must end as:
#   pass      no property fails
#   violated  a property fails: a reach check ("the goal is never reached"),
#             so the goal is reached; or an order that loses what the
#             README says it loses
# The trace of each failing run goes to results/traces/NAME.txt, and one
# line a run to results/runs.txt (with "big", else results/runs-small.txt).
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
M=RecoverTerms
: "${TLA_JAR:?set TLA_JAR to the path of tla2tools.jar}"
WORK=${WORK:-$HERE/target/work}
mkdir -p "$WORK"; WORK=$(cd "$WORK" && pwd)
WORKERS=${WORKERS:-1}
LIMIT=${LIMIT:-3600}
JAVA_MEM=${JAVA_MEM:--Xmx2g}

if [ "${1:-}" = "mutants" ]; then
  export TLA_JAR JAVA_MEM
  python3 "$HERE/../tools/mutants.py" run "$HERE/$M.tla" \
    --cfg "$HERE/four.cfg" --cfg "$HERE/four-cut.cfg" --cfg "$HERE/five-small.cfg" \
    --out "$HERE/results/mutants" --work "$WORK/mutants" --limit 1500 --workers 1
  exit $?
fi

SMALL="three:pass four:pass four-cut:pass four-two:pass five-small:pass raft-small:violated
long-ack:violated long-known:violated long-list:pass three-long:pass raft-four:pass
reach-recover:violated reach-one:violated reach-differ:violated reach-new:violated
reach-back:violated reach-unheld:violated"
BIG="five:pass five-ack:violated raft-five:pass raft-five-ack:violated
raft-five-known:violated reach-known:violated reach-sight-one:violated
reach-sight-two:violated"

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
  cp "$HERE/$M.tla" "$HERE/$cfg.cfg" "$dir/"
  t0=$(date +%s)
  (cd "$dir" && timeout -k 10 "$LIMIT" java $JAVA_MEM -XX:+UseParallelGC \
      -cp "$TLA_JAR" tlc2.TLC -noGenerateSpecTE -workers "$WORKERS" -metadir "$dir/meta" \
      -config "$cfg.cfg" $M.tla) > "$dir/out.txt" 2>&1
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
    sed -n -E '/(is|was) violated/,$p' "$dir/out.txt" | grep -v -E "^(Progress|Finished|The depth|[0-9]+ states generated)" \
      > "$HERE/results/traces/$cfg.txt"
  fi
  rm -rf "$dir/meta"
done
[ $bad = 0 ] && echo "ok heal-recover-terms" || { echo "FAILED heal-recover-terms"; exit 1; }

#!/bin/sh
# A bad batch, and repair from a peer: Repair.tla.  Rerun every check.  See
# README.md.
#
#   TLA_JAR  the TLA+ tools jar (tla2tools.jar)             required
#   WORK     a scratch folder for TLC's files               default ./target/work
#   WORKERS  TLC worker threads                             default 1
#   LIMIT    seconds one run may take                       default 3600
#   JAVA_MEM the JVM's memory flags                         default -Xmx2g
#
#   ./run.sh              the small bounds, the variants, the reach checks
#   ./run.sh big          also the big bounds (each under one hour)
#   ./run.sh NAME...      only the named checks, for example: ./run.sh calm asis
#   ./run.sh mutants      the mutant tool (README, "The mutants"); RESUME=--resume
#                         keeps the runs a stopped run had made
#
# Each line names a bound and what the run must end as:
#   pass      no property fails
#   violated  a property fails: a reach check ("the goal is never reached"),
#             so the goal is reached; or the design as written, or with a
#             fix left out, as the README says
# The trace of each failing run goes to results/traces/NAME.txt, and one
# line a run to results/runs.txt (with "big", else results/runs-small.txt).
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
: "${TLA_JAR:?set TLA_JAR to the path of tla2tools.jar}"
WORK=${WORK:-$HERE/target/work}
mkdir -p "$WORK"; WORK=$(cd "$WORK" && pwd)
WORKERS=${WORKERS:-1}
LIMIT=${LIMIT:-3600}
JAVA_MEM=${JAVA_MEM:--Xmx2g}

if [ "${1:-}" = "mutants" ]; then
  export TLA_JAR JAVA_MEM
  python3 "$HERE/../tools/mutants.py" run "$HERE/Repair.tla" \
    --cfg "$HERE/calm.cfg" --cfg "$HERE/small.cfg" --cfg "$HERE/wire.cfg" \
    --out "$HERE/results/mutants" --work "$WORK/mutants" --limit 1800 --workers 1 ${RESUME:-}
  exit $?
fi

SMALL="calm:pass small:pass wire:pass voter:pass
asis:violated no-end:violated no-term:violated no-step:violated no-known:violated
reach-repair:violated reach-across:violated reach-outside:violated reach-checksum:violated reach-ignored:violated
reach-crashkept:violated reach-taint:violated reach-cut:violated reach-edge:violated
power:violated power-safe:pass power-head:violated power-swap:violated
power-flushed:pass power-flushed-head:pass power-flushed-swap:pass
rot:violated rot-safe:pass rot-head:violated rot-swap:violated
rot-flushed:pass rot-flushed-head:pass rot-flushed-swap:pass
reach-torn:violated reach-power:violated
power-head-body:violated"
BIG="edge:pass boot:pass loss:pass"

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
  cp "$HERE/Repair.tla" "$HERE/$cfg.cfg" "$dir/"
  t0=$(date +%s)
  (cd "$dir" && timeout -k 10 "$LIMIT" java $JAVA_MEM -XX:+UseParallelGC \
      -cp "$TLA_JAR" tlc2.TLC -noGenerateSpecTE -workers "$WORKERS" -metadir "$dir/meta" \
      -config "$cfg.cfg" Repair.tla) > "$dir/out.txt" 2>&1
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
[ $bad = 0 ] && echo "ok heal-repair" || { echo "FAILED heal-repair"; exit 1; }

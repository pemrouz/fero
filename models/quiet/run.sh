#!/bin/sh
# Quiet groups with failure detection: rerun every check.
#
#   TLA_JAR  the TLA+ tools jar (tla2tools.jar)             required
#   WORK     a scratch folder for TLC's files               default ./target/work
#   WORKERS  TLC worker threads                             default 1
#   LIMIT    seconds one run may take                       default 3600
#   JAVA_MEM the JVM's memory flags                         default -Xmx3g
#
#   ./run.sh              the small bounds, the design as written, each fix
#                         left out, the tight bounds, the plant, the reach checks
#   ./run.sh big          also the big bounds (each under one hour)
#   ./run.sh NAME...      only the named checks, for example: ./run.sh cut asis-cut
#   ./run.sh mutants      the mutant tool on the small bounds (README, the mutants)
#
# Each line names a bound and what the run must end as:
#   pass      no property fails
#   violated  a property fails: a reach check ("the goal is never reached"),
#             so the goal is reached; or a probe, as the README says
# The trace of each failing run goes to results/traces/NAME.txt.
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
: "${TLA_JAR:?set TLA_JAR to the path of tla2tools.jar}"
WORK=${WORK:-$HERE/target/work}
mkdir -p "$WORK"; WORK=$(cd "$WORK" && pwd)
WORKERS=${WORKERS:-1}
LIMIT=${LIMIT:-3600}
JAVA_MEM=${JAVA_MEM:--Xmx3g}

if [ "${1:-}" = "mutants" ]; then
  export TLA_JAR JAVA_MEM
  exec python3 "$HERE/../tools/mutants.py" run "$HERE/Quiet.tla" \
    --cfg "$HERE/w.cfg" --cfg "$HERE/cut.cfg" --cfg "$HERE/crash.cfg" --cfg "$HERE/iso.cfg" \
    --out "$HERE/results/mutants" --work "$WORK/mutants" --limit 900 --workers 1
fi

SMALL="w:pass cut:pass crash:pass iso:pass
asis-cut:violated asis-crash:violated asis-iso:violated
no-votewake:violated no-wakeholds:violated no-leaderwake:violated no-quietzero:violated
tight-stand:violated tight-calm:violated tight-deaf:violated tight-head:violated
plant:violated
reach-quiet:violated reach-wrote:violated reach-detect:violated reach-catchup:violated reach-asked:violated"
BIG="big-cutw:pass big-crashw:pass big-late:pass big-two:pass big-isow:pass no-sendwakes:violated"

LIST="$SMALL"
if [ "${1:-}" = "big" ]; then LIST="$SMALL $BIG"; shift; fi
if [ $# -gt 0 ]; then
  PICK=""
  for item in $SMALL $BIG; do
    for name in "$@"; do [ "$name" = "${item%%:*}" ] && PICK="$PICK $item"; done
  done
  LIST=$PICK
fi

mkdir -p "$HERE/results/traces"
bad=0
for item in $LIST; do
  cfg=${item%%:*}; want=${item#*:}
  dir="$WORK/$cfg"
  rm -rf "$dir"; mkdir -p "$dir"
  t0=$(date +%s)
  (cd "$HERE" && timeout -k 10 "$LIMIT" java $JAVA_MEM -XX:+UseParallelGC \
      -cp "$TLA_JAR" tlc2.TLC -noGenerateSpecTE -workers "$WORKERS" -metadir "$dir/meta" \
      -config "$cfg.cfg" Quiet.tla) > "$dir/out.txt" 2>&1
  t1=$(date +%s)
  if grep -q "No error has been found" "$dir/out.txt"; then got=pass
  elif grep -q "is violated" "$dir/out.txt"; then got=violated
  else got=error; fi
  what=$(grep -m 1 -E "(Invariant|Action property|Temporal properties) .* violated" "$dir/out.txt" |
         sed -E 's/^Error: //; s/ is violated\.?//')
  note=""; [ -n "$what" ] && note="; fails: $what"
  states=$(grep -E "states generated, .* distinct" "$dir/out.txt" | tail -n 1 |
           sed -E 's/ states generated, / generated, /; s/ distinct states found.*/ distinct/')
  depth=$(grep -E "^The depth" "$dir/out.txt" | sed -E 's/[^0-9]//g')
  mark=ok; [ "$got" = "$want" ] || { mark=WRONG; bad=1; }
  echo "$mark $cfg: $got (want $want); $states; depth $depth; $((t1 - t0)) s$note"
  if [ "$got" = violated ]; then
    sed -n '/is violated/,$p' "$dir/out.txt" | grep -v -E "^(Progress|Finished|The depth|[0-9]+ states generated)" \
      > "$HERE/results/traces/$cfg.txt"
  fi
  [ "$got" = "$want" ] && rm -rf "$dir/meta"
done
[ $bad = 0 ] && echo "ok quiet" || { echo "FAILED quiet"; exit 1; }

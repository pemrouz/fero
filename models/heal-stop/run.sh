#!/bin/sh
# A clean stop behind a partition: Leave.tla (the leave) and Drain.tla (the
# drain, the calls through a stopping server, a whole project stopped at
# once), and Steady.tla (the third reading: a leave under steady writes,
# and what a group is left with).  Rerun every check.  See README.md.
#
#   TLA_JAR  the TLA+ tools jar (tla2tools.jar)             required
#   WORK     a scratch folder for TLC's files               default ./target/work
#   WORKERS  TLC worker threads                             default 1
#   LIMIT    seconds one run may take                       default 3600
#   JAVA_MEM the JVM's memory flags                         default -Xmx2g
#
#   ./run.sh              the small bounds, the variants, the reach checks
#   ./run.sh big          also the big bounds (each under one hour)
#   ./run.sh NAME...      only the named checks, for example: ./run.sh absent lv-asis
#   ./run.sh mutants      the mutant tool on all three specs (README, "The mutants",
#                         and "The third reading")
#   ./run.sh steady       the third reading's bounds, variants and reach checks
#   ./run.sh mutants-steady  the mutant tool on Steady.tla alone
#
# Each line names a bound, its spec (L: Leave, D: Drain, S: Steady) and what
# the run must end as:
#   pass      no property fails
#   violated  a property fails: a reach check ("the goal is never reached"),
#             so the goal is reached; or the design as written, or with a
#             fix left out, as the README says
# The trace of each failing run goes to results/traces/NAME.txt, and one
# line a run to results/runs.txt (with "big", else results/runs-small.txt;
# with "steady", results/runs-steady.txt).
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
: "${TLA_JAR:?set TLA_JAR to the path of tla2tools.jar}"
WORK=${WORK:-$HERE/target/work}
mkdir -p "$WORK"; WORK=$(cd "$WORK" && pwd)
WORKERS=${WORKERS:-1}
LIMIT=${LIMIT:-3600}
JAVA_MEM=${JAVA_MEM:--Xmx2g}

steady_mutants() {
  python3 "$HERE/../tools/mutants.py" run "$HERE/Steady.tla" \
    --cfg "$HERE/s-learner.cfg" --cfg "$HERE/s-solo.cfg" --cfg "$HERE/s-solo0.cfg" \
    --cfg "$HERE/s-spare0.cfg" --cfg "$HERE/s-m-dead.cfg" \
    --out "$HERE/results/mutants-steady" --work "$WORK/mutants-steady" --limit 3600 --workers 1
}
if [ "${1:-}" = "mutants-steady" ]; then
  export TLA_JAR JAVA_MEM
  steady_mutants
  exit $?
fi
if [ "${1:-}" = "mutants" ]; then
  export TLA_JAR JAVA_MEM
  bad=0
  python3 "$HERE/../tools/mutants.py" run "$HERE/Drain.tla" \
    --cfg "$HERE/d-m1.cfg" --cfg "$HERE/d-m2.cfg" \
    --out "$HERE/results/mutants-drain" --work "$WORK/mutants-drain" --limit 600 --workers 1 || bad=1
  python3 "$HERE/../tools/mutants.py" run "$HERE/Leave.tla" \
    --cfg "$HERE/solo.cfg" --cfg "$HERE/dead.cfg" --cfg "$HERE/absent.cfg" --cfg "$HERE/spare.cfg" \
    --out "$HERE/results/mutants-leave" --work "$WORK/mutants-leave" --limit 600 --workers 1 || bad=1
  steady_mutants || bad=1
  exit $bad
fi

SMALL="solo:L:pass dead:L:pass absent:L:pass lead:L:pass spare:L:pass spare-crash:L:pass
lv-asis:L:violated lv-nogoindex:L:violated lv-nodeadask:L:violated lv-nomajhold:L:violated
reach-left:L:violated reach-absent:L:violated reach-swap:L:violated reach-late:L:violated
reach-dead:L:violated reach-behind:L:violated reach-part:L:violated
d-m1:D:pass d-m2:D:pass d-roll:D:pass d-rollf:D:pass d-pair:D:pass d-pairtog:D:pass
d-cut:D:pass d-whole:D:pass
d-asis-roll:D:pass d-asis-rollf:D:pass d-asis-pair:D:violated d-asis-pairtog:D:violated
d-asis-whole:D:violated d-asis-cross:D:violated
d-reach-drained:D:violated d-reach-allgone:D:violated d-reach-allgone3:D:violated
d-reach-fwd:D:violated"
BIG="swap:L:pass late:L:pass crash:L:pass d-cross:D:pass d-tog:D:pass two:L:pass"
STEADY="s-three:S:pass s-learner:S:pass s-solo:S:pass s-solo0:S:pass s-spare0:S:pass
s-m-dead:S:pass s-m-absent:S:pass s-dead:S:pass s-absent:S:pass s-lead:S:pass
s-pair:S:pass s-lrn3:S:pass s-spare:S:pass s-crash:S:pass
s-u-absent:S:pass s-u-dead:S:pass s-u-crash:S:pass s-u-spare:S:pass
s-asis:S:violated s-asis-learner:S:violated s-noagain:S:violated s-liftyes:S:violated
s-lrn3-weak:S:violated s-lrn3-nohold:S:pass s-crash-stay:S:violated
s-reach-left:S:violated s-reach-heldleft:S:violated s-reach-stall:S:violated
s-reach-helddone:S:violated s-reach-swap:S:violated"

LIST="$SMALL"; OUT=runs-small.txt
if [ "${1:-}" = "big" ]; then LIST="$SMALL $BIG"; OUT=runs.txt; shift
elif [ "${1:-}" = "steady" ]; then LIST="$STEADY"; OUT=runs-steady.txt; shift; fi
if [ $# -gt 0 ]; then
  PICK=""
  for item in $SMALL $BIG $STEADY; do
    for name in "$@"; do [ "$name" = "${item%%:*}" ] && PICK="$PICK $item"; done
  done
  LIST=$PICK; OUT=runs-picked.txt
fi

mkdir -p "$HERE/results/traces"
: > "$HERE/results/$OUT"
bad=0
for item in $LIST; do
  cfg=${item%%:*}; rest=${item#*:}; mod=${rest%%:*}; want=${rest#*:}
  case $mod in L) spec=Leave ;; D) spec=Drain ;; S) spec=Steady ;; esac
  dir="$WORK/$cfg"
  rm -rf "$dir"; mkdir -p "$dir"
  cp "$HERE/$spec.tla" "$HERE/$cfg.cfg" "$dir/"
  t0=$(date +%s)
  (cd "$dir" && timeout -k 10 "$LIMIT" java $JAVA_MEM -XX:+UseParallelGC \
      -cp "$TLA_JAR" tlc2.TLC -noGenerateSpecTE -workers "$WORKERS" -metadir "$dir/meta" \
      -config "$cfg.cfg" "$spec.tla") > "$dir/out.txt" 2>&1
  t1=$(date +%s)
  if grep -q "No error has been found" "$dir/out.txt"; then got=pass
  elif grep -q -E "(is|was) violated" "$dir/out.txt"; then got=violated
  else got=error; fi
  what=$(grep -m 1 -E "(Invariant|Action property|Temporal propert(y|ies)) .* violated" "$dir/out.txt" |
         sed -E 's/^Error: //; s/ (is|was) violated\.?//')
  note=""; [ -n "$what" ] && note="; fails: $what"
  steps=$(grep -cE "^State [0-9]+:" "$dir/out.txt")
  [ "$got" = violated ] && note="$note, $steps states in the trace"
  states=$(grep -E "states generated, .* distinct" "$dir/out.txt" | tail -n 1 |
           sed -E 's/ states generated, / generated, /; s/ distinct states found.*/ distinct/')
  depth=$(grep -E "^The depth" "$dir/out.txt" | sed -E 's/[^0-9]//g')
  mark=ok; [ "$got" = "$want" ] || { mark=WRONG; bad=1; }
  echo "$mark $spec $cfg: $got (want $want); $states; depth $depth; $((t1 - t0)) s$note" |
    tee -a "$HERE/results/$OUT"
  if [ "$got" = violated ]; then
    sed -n -E '/(is|was) violated/,$p' "$dir/out.txt" | grep -v -E "^(Progress|Finished|The depth|[0-9]+ states generated)" \
      > "$HERE/results/traces/$cfg.txt"
  fi
  rm -rf "$dir/meta"
done
[ $bad = 0 ] && echo "ok heal-stop" || { echo "FAILED heal-stop"; exit 1; }

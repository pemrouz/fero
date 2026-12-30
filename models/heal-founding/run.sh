#!/bin/sh
# Slice 2's founding models: HealFound.tla (founding through the store,
# growth from one voter, the preferred member, the directory's machine
# listing and the dials) and HealFind.tla (finding a resource through the
# soft directory).  See README.md.
#
#   TLA_JAR  the TLA+ tools jar (tla2tools.jar)             required
#   WORK     a scratch folder for TLC's files               default ./target/work
#   WORKERS  TLC worker threads                             default 1
#   LIMIT    seconds one run may take                       default 3600
#   JAVA_MEM the JVM's memory flags                         default -Xmx3g
#
#   ./run.sh              every bound, variant, probe and reach check
#   ./run.sh NAME...      only the named ones, for example: small find-small
#   ./run.sh mutants      the mutant tool on both models (see README, "The mutants")
#   ./run.sh mutants-home the mutant tool on the home form (the fourth reading)
#
# Each name has the answer it must give: "pass" (every property holds),
# "violated" (a reach check, which says a goal is never reached, so a
# failure shows the goal is; or a finding on the design as written, or a
# probe).  Each run's output goes to results/runs/<name>.txt, and one line a
# run to results/runs.txt.
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
: "${TLA_JAR:?set TLA_JAR to the path of tla2tools.jar}"
WORK=${WORK:-$HERE/target/work}
mkdir -p "$WORK"; WORK=$(cd "$WORK" && pwd)
WORKERS=${WORKERS:-1}
LIMIT=${LIMIT:-3600}
MEM=${JAVA_MEM:--Xmx3g}

if [ "${1:-}" = "mutants" ]; then
  export TLA_JAR JAVA_MEM="$MEM"
  python3 "$HERE/../tools/mutants.py" run "$HERE/HealFound.tla" \
    --cfg "$HERE/small.cfg" --cfg "$HERE/join.cfg" --cfg "$HERE/grow-crash.cfg" \
    --out "$HERE/results/third-reading/mutants-found" --limit 600 || bad=1
  python3 "$HERE/../tools/mutants.py" run "$HERE/HealFind.tla" \
    --cfg "$HERE/find-small.cfg" --cfg "$HERE/find-steal.cfg" \
    --out "$HERE/results/mutants-find" --limit 300 || bad=1
  exit ${bad:-0}
fi

if [ "${1:-}" = "mutants-home" ]; then
  export TLA_JAR JAVA_MEM="${JAVA_MEM:--Xmx2g}"
  python3 "$HERE/../tools/mutants.py" run "$HERE/HealFound.tla" --name HealFound-home \
    --cfg "$HERE/home-hint1.cfg" --cfg "$HERE/home-crash.cfg" --cfg "$HERE/home-small.cfg" \
    --cfg "$HERE/home-join.cfg" --cfg "$HERE/home-picks.cfg" \
    --out "$HERE/results/fourth-reading/mutants-home" --limit 1800 ${RESUME:+--resume}
  exit $?
fi

# name:module:want
LIST="small:F:pass join:F:pass grow-crash:F:pass spread:F:pass big:F:pass big2:F:pass
slot22-on-props:F:pass
reach-done:F:violated reach-three:F:violated reach-joined:F:violated
reach-spread:F:violated reach-relisted:F:violated reach-stepback:F:violated
reach-dropped:F:violated reach-done-big:F:violated
aswritten-small:F:any aswritten-spread:F:any aswritten-pick:F:any
aswritten-count:F:any aswritten-grow:F:any aswritten-big:F:any
slot22-off:F:any slot22-on:F:any
home-picks:F:any home-hint1:F:any home-crash:F:any home-small:F:any home-join:F:any
home-hint:F:any home-spread:F:any home-big:F:any home-big2:F:any
fold-small:F:pass fold-home-small:F:pass fold-home-crash:F:pass fold-big:F:pass
fold-root:F:any fold-root-home:F:any
reach-home-done:F:violated reach-home-done-big:F:violated reach-home-spread:F:violated
reach-home-picked:F:violated reach-home-window:F:violated reach-home-retaken:F:violated
reach-home-hint:F:violated reach-home-kept:F:violated reach-home-after:F:violated
find-small:D:pass find-steal:D:pass find-big:D:pass find-move:D:pass
find-reach-found:D:violated find-reach-refound:D:violated find-reach-conn:D:violated
find-reach-foreign:D:violated find-reach-13:D:violated find-reach-big:D:violated
find-reach-relearn:D:violated
find-first13:D:any"
if [ $# -gt 0 ]; then
  PICK=""
  for item in $LIST; do
    for name in "$@"; do [ "$name" = "${item%%:*}" ] && PICK="$PICK $item"; done
  done
  LIST=$PICK
fi

mkdir -p "$HERE/results/runs"
[ $# -eq 0 ] && : > "$HERE/results/runs.txt"
bad=0
for item in $LIST; do
  cfg=${item%%:*}; rest=${item#*:}; mod=${rest%%:*}; want=${rest#*:}
  case $mod in F) spec=HealFound ;; D) spec=HealFind ;; esac
  dir="$WORK/$cfg"
  rm -rf "$dir"; mkdir -p "$dir"
  cp "$HERE/$spec.tla" "$HERE/$cfg.cfg" "$dir/"
  t0=$(date +%s)
  (cd "$dir" && timeout -k 10 "$LIMIT" java $MEM -XX:+UseParallelGC \
      -cp "$TLA_JAR" tlc2.TLC -noGenerateSpecTE -workers "$WORKERS" -metadir "$dir/meta" \
      -config "$cfg.cfg" "$spec.tla") > "$dir/out.txt" 2>&1
  t1=$(date +%s)
  if grep -q "No error has been found" "$dir/out.txt"; then got=pass
  elif grep -q "is violated" "$dir/out.txt"; then got=violated
  else got=error; fi
  what=$(grep -m 1 -E "(Invariant|Action property|Temporal property|property) [A-Za-z0-9]+ is violated" "$dir/out.txt" |
         sed -E 's/.* ([A-Za-z0-9]+) is violated.*/\1/')
  steps=$(grep -cE "^State [0-9]+:" "$dir/out.txt")
  states=$(grep -E "states generated, .* distinct" "$dir/out.txt" | tail -n 1 |
           sed -E 's/ states generated, / generated, /; s/ distinct states found.*/ distinct/')
  # Keep TLC's output without the machine's own lines (paths, the JVM's flags).
  grep -v -F "$WORK" "$dir/out.txt" |
    grep -v -E "^Picked up|^Running |^Starting\.\.\.|Parsing file|Semantic processing|^SANY|^Linting" \
    > "$HERE/results/runs/$cfg.txt"
  note="$spec $cfg: $got"
  [ -n "$what" ] && note="$note ($what, $steps states in the trace)"
  note="$note; $states; $((t1 - t0)) s"
  if [ "$want" != any ] && [ "$got" != "$want" ]; then note="FAIL $note, want $want"; bad=1; fi
  echo "$note" | tee -a "$HERE/results/runs.txt"
done
exit $bad

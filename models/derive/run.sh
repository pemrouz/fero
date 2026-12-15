#!/bin/sh
# The deriver's model (server/derive/DESIGN.md 5.5): run every bound.
#
#   TLA_JAR  the TLA+ tools jar (tla2tools.jar)             required
#   WORK     a scratch folder for TLC's files               default ./target/work
#   WORKERS  TLC worker threads                             default 2
#   LIMIT    seconds one run may take                       default 3600
#   JAVA_MEM the JVM's memory flags                         default -Xmx3g
#   TRACES   traces of each seeded run                      default 20000
#
#   ./run.sh              every bound, reach check and variant
#   ./run.sh NAME...      only the named ones, for example: d-short v-cursor-r
#   ./run.sh mutants      plant every mistake of mutants.txt (mutate.py)
#
# A safety bound must end "pass". A reach check must end "violated": it
# says the goal never comes, so a failure shows that it does. A variant
# must end "violated" too: the design with one of its parts changed must
# break. DONE is TLC's deadlock check, so a run that ends "deadlock"
# fails DONE. w-derive, w-derive-cut, d-twice-tail and d-tail-gc3 are TLC's
# random simulation, at fixed seeds (1 to 4), TRACES traces of at most 120
# steps each, one worker: the last two are bounds whose exhaustive search
# did not end in an hour on a 4-core box (README, "Results").
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
: "${TLA_JAR:?set TLA_JAR to the path of tla2tools.jar}"
WORK=${WORK:-./target/work}
mkdir -p "$WORK"; WORK=$(cd "$WORK" && pwd)
WORKERS=${WORKERS:-2}
LIMIT=${LIMIT:-3600}
TRACES=${TRACES:-20000}
export TLA_JAR WORK WORKERS LIMIT

if [ "${1:-}" = "mutants" ]; then
  shift; exec python3 "$HERE/mutate.py" "$@"
fi

LIST="d-short:pass d-two:pass d-bare:pass d-refuse:pass d-tail:pass d-drop:pass
d-cut:pass d-tail-gc:pass d-tail-gc3:pass d-twice:pass d-twice-tail:pass d-lag:pass d-lag-two:pass
d-full:pass d-home:pass
reach-jump:violated reach-stop:violated reach-fail:violated reach-drop:violated
reach-both:violated reach-goal:violated
v-joins-first:violated v-no-barrier:violated v-cursor-r:violated
v-refuse-unlogged:violated v-lag-stale:violated v-cut-back:violated v-home:violated
w-derive:pass w-derive-cut:pass"
if [ $# -gt 0 ]; then
  PICK=""
  for item in $LIST; do
    for name in "$@"; do [ "$name" = "${item%%:*}" ] && PICK="$PICK $item"; done
  done
  LIST=$PICK
fi

bad=0
for item in $LIST; do
  cfg=${item%%:*}; want=${item#*:}
  dir="$WORK/$cfg"
  rm -rf "$dir"; mkdir -p "$dir"
  # A seeded run uses one worker, so its traces are the same each time.
  case $cfg in
    w-derive) mode="-simulate num=$TRACES -depth 120 -seed 1"; workers=1 ;;
    w-derive-cut) mode="-simulate num=$TRACES -depth 120 -seed 2"; workers=1 ;;
    d-twice-tail) mode="-simulate num=$TRACES -depth 120 -seed 3"; workers=1 ;;
    d-tail-gc3) mode="-simulate num=$TRACES -depth 120 -seed 4"; workers=1 ;;
    *) mode=""; workers=$WORKERS ;;
  esac
  t0=$(date +%s)
  (cd "$HERE" && timeout -k 10 "$LIMIT" java ${JAVA_MEM:--Xmx3g} -XX:+UseParallelGC \
      -cp "$TLA_JAR" tlc2.TLC -noGenerateSpecTE -workers "$workers" $mode \
      -metadir "$dir/meta" -config "$cfg.cfg" Derive.tla) > "$dir/out.txt" 2>&1
  t1=$(date +%s)
  if grep -q "is violated" "$dir/out.txt"; then got=violated
  elif grep -q "Deadlock reached" "$dir/out.txt"; then got=deadlock
  elif grep -q "No error has been found" "$dir/out.txt"; then got=pass
  # A seeded run that ends with no error says no more than its count.
  elif [ -n "$mode" ] && grep -q "^Finished in" "$dir/out.txt" &&
       ! grep -q -i "error" "$dir/out.txt"; then got=pass
  else got=error; fi
  note=""
  inv=$(grep -m 1 -E "Invariant [A-Za-z]+ is violated" "$dir/out.txt" | sed -E 's/.*Invariant ([A-Za-z]+) is violated.*/\1/')
  [ -n "$inv" ] && note="; $inv fails"
  states=$(grep -E "states generated" "$dir/out.txt" | tail -n 1 |
           sed -E 's/ states generated, / generated, /; s/ distinct states found.*/ distinct/; s/ states left on queue.*//')
  depth=$(grep -E "^The depth" "$dir/out.txt" | sed -E 's/[^0-9]//g')
  mark=ok; [ "$got" = "$want" ] || { mark=WRONG; bad=1; }
  echo "$mark Derive $cfg: $got (want $want); $states; depth ${depth:--}; $((t1 - t0)) s$note"
  [ "$got" = "$want" ] && rm -rf "$dir/meta"
done
[ $bad = 0 ] && echo "ok derive model" || { echo "FAILED derive model"; exit 1; }

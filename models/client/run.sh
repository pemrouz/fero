#!/bin/sh
# The client model: its two resources on one link (OneLink.tla), and its lapse
# part (Lapse.tla), as V5-54 chose it.
#
#   TLA_JAR  the TLA+ tools jar (tla2tools.jar)             required
#   WORK     a scratch folder for TLC's files               default ./target/work
#   WORKERS  TLC worker threads                             default 2
#   LIMIT    seconds one run may take                       default 3600
#   JAVA_MEM the JVM's memory flags                         default -Xmx3g
#
#   ./run.sh              every bound and reach check of OneLink
#   ./run.sh lapse        every bound and reach check of the lapse part, on "group"
#   ./run.sh NAME...      only the named bounds, for example: small reach-both
#   ./run.sh mutants      plant every mistake of mutants.txt (mutate.py)
#   ./run.sh lapse-mutants  plant every mistake of lapse-mutants.txt
#
# A safety bound must end "pass". A reach bound must end "violated": its
# check says "the goal is never reached", so a failure shows the goal is.
# lapse-may-group must end "violated": its two properties fail on "group", as
# they may (README). The lapse part's reach checks run with Fence "group".
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
: "${TLA_JAR:?set TLA_JAR to the path of tla2tools.jar}"
WORK=${WORK:-./target/work}
mkdir -p "$WORK"; WORK=$(cd "$WORK" && pwd)
WORKERS=${WORKERS:-2}
LIMIT=${LIMIT:-3600}
export TLA_JAR WORK WORKERS LIMIT

if [ "${1:-}" = "mutants" ]; then
  shift; exec python3 "$HERE/mutate.py" "$@"
fi
if [ "${1:-}" = "lapse-mutants" ]; then
  shift; exec python3 "$HERE/mutate.py" --lapse "$@"
fi

LIST="small:pass deep:pass mid:pass main:pass reach-both:violated reach-relayed:violated
reach-writecheck:violated reach-onefails:violated reach-writeknown:violated"
LAPSE="lapse-small-group:pass lapse-may-group:violated lapse-reach-lapselost:violated
lapse-reach-newlife:violated lapse-reach-fedunknown:violated lapse-reach-replay:violated
lapse-reach-renewunknown:violated lapse-reach-refused:violated lapse-reach-nomajority:violated
lapse-main-group:pass"
if [ "${1:-}" = "lapse" ]; then
  shift; LIST=$LAPSE
elif [ $# -gt 0 ]; then
  LIST="$LIST $LAPSE"
fi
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
  # The #sessions majority goal's module extends the lapse part's.
  case $cfg in lapse-reach-nomajority) spec=LapseMajority ;; lapse-*) spec=Lapse ;; *) spec=OneLink ;; esac
  cp "$HERE/$spec.tla" "$dir/"
  [ "$spec" = LapseMajority ] && cp "$HERE/Lapse.tla" "$dir/"
  # The lapse part's reach checks were written for the design as it was; they run on "group".
  sed 's/Fence = "none"/Fence = "group"/' "$HERE/$cfg.cfg" > "$dir/$cfg.cfg"
  t0=$(date +%s)
  (cd "$dir" && timeout -k 10 "$LIMIT" java ${JAVA_MEM:--Xmx3g} -XX:+UseParallelGC \
      -cp "$TLA_JAR" tlc2.TLC -noGenerateSpecTE -workers "$WORKERS" -metadir "$dir/meta" \
      -config "$cfg.cfg" "$spec.tla") > "$dir/out.txt" 2>&1
  t1=$(date +%s)
  if grep -q "No error has been found" "$dir/out.txt"; then got=pass
  elif grep -q "is violated" "$dir/out.txt"; then got=violated
  else got=error; fi
  note=""
  inv=$(grep -m 1 -E "Invariant [A-Za-z]+ is violated" "$dir/out.txt" | sed -E 's/.*Invariant ([A-Za-z]+) is violated.*/\1/')
  [ -n "$inv" ] && note="; $inv fails"
  states=$(grep -E "states generated, .* distinct" "$dir/out.txt" | tail -n 1 |
           sed -E 's/ states generated, / generated, /; s/ distinct states found.*/ distinct/')
  depth=$(grep -E "^The depth" "$dir/out.txt" | sed -E 's/[^0-9]//g')
  mark=ok; [ "$got" = "$want" ] || { mark=WRONG; bad=1; }
  echo "$mark $spec $cfg: $got (want $want); $states; depth $depth; $((t1 - t0)) s$note"
  [ "$got" = "$want" ] && rm -rf "$dir/meta"
done
[ $bad = 0 ] && echo "ok client model" || { echo "FAILED client model"; exit 1; }

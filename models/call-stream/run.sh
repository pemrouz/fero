#!/bin/sh
# The stream behind a call: rerun the model (README.md, "How to run it again").
#
#   TLA_JAR  the TLA+ tools jar (tla2tools.jar)             required
#   WORK     a scratch folder for TLC's files               default ./target/work
#   HEAVY    an optional wrapper command (a CPU lock)       default none
#   JOBS     runs side by side                              default 2
#   WORKERS  TLC worker threads of each run                 default 2
#   LIMIT    seconds one run may take                       default 900
#   HEAP     the Java heap of each run                      default 3g
#   CKPT     minutes between a big bound's checkpoints      default 10
#   PICK     stage 4 only: the pick and the runner-up       for example "kbg-c0 kag-c0"
#   RESUME   stage 4 only: the WORK folder of a stage 4 that stopped; the runs
#            it made are read back from there (mutate.py says when)
#
#   ./run.sh                 stages 1 to 3 for every candidate: the worlds,
#                            then for survivors the order, resend, live and
#                            reach runs, then the plants
#   ./run.sh big             also the big bounds
#   ./run.sh ka-c1           one candidate, every stage
#   ./run.sh kag-c0b         the owed run (README, "The owed run"), stages 1
#                            to 3: kag-c0 as built (the judged frame)
#   ./run.sh kag-c0r         the same, kag-c0 as run (the record frame)
#   ./run.sh only NAME...    only the named runs, for example: only ka-c0-core ka-c0-r-ok
#   ./run.sh resend CAND     every world of one candidate with resend (the pick's step 2)
#   ./run.sh mutants         stage 4: the one-line mistakes on the pick and the
#                            runner-up (PICK); or: ./run.sh mutants s03 s08
#
# Stage 3 and stage 4 run mutate.py, which reads mutants.txt and writes
# results/mutants.json, from which `mutate.py --report` writes results/mutants.md once
# it holds every stage's rows (and results/base.json: what
# holds on the unplanted model where a stage 2 run stopped at its first
# failing property).  A named plant not caught prints a WRONG line.
#   ./run.sh resume NAME     go on with a big bound from its last checkpoint
#   ./run.sh trace NAME...   run each named run again with one worker, so a
#                            failure's trace is a shortest one, and save it as
#                            results/traces/NAME.txt (not added to runs.txt)
#
# configs.py, run first each time, writes each run's .cfg and runs.list (neither is
# in git). runs.list names each run, its module and what it must
# end as:
#   pass      the safety properties.  A property that fails is a result for
#             the candidate, not a failure of the runner: the line says which.
#   record    an order run (O1Def, O1All, O1Await) or OtherOnce: either
#             answer is a result.
#   violated  a reach check ("the premise is never reached") fails, so the
#             premise is reached.
#   unreached a reach check whose premise the frame rules out; it must pass
#             (the owed run as built: README, "The owed run").
#   live      the "always can finish" check holds (TLC, then agef.py).
# Each run appends one line to results/runs.txt.  The runner ends
# "ok call-stream" when every run completed, and "FAILED call-stream" when a
# run stopped with an error or past LIMIT, or a reach or live run did not
# reach its goal.
#
# Every run passes the same fingerprint function (-fp 31), so a resumed run
# counts states as one run would.  A big bound writes a checkpoint every CKPT
# minutes under WORK/<name>/meta; "resume NAME" goes on from the last one.
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
: "${TLA_JAR:?set TLA_JAR to the path of tla2tools.jar}"
WORK=${WORK:-./target/work}
mkdir -p "$WORK"; WORK=$(cd "$WORK" && pwd)
JOBS=${JOBS:-2}
WORKERS=${WORKERS:-2}
LIMIT=${LIMIT:-900}
HEAP=${HEAP:-3g}
CKPT=${CKPT:-10}
export TLA_JAR WORK JOBS WORKERS LIMIT HEAP CKPT
RESULTS="$HERE/results"
mkdir -p "$RESULTS"

# run one command with a time limit that kills its whole process group
limited() {
  if command -v setsid >/dev/null 2>&1; then setsid timeout --kill-after=10 "$LIMIT" "$@"
  else timeout --kill-after=10 "$LIMIT" "$@"; fi
}

# save_trace OUT DEST TITLE: keep TLC's error trace in a short form.  The
# first state is whole; each later state lists only the variables that
# changed, so nothing is lost.
save_trace() {
  python3 - "$1" "$2" "$3" <<'EOF'
import re, sys
out, dest, title = sys.argv[1], sys.argv[2], sys.argv[3]
lines = open(out, errors="replace").read().split("\n")
if "Error: The behavior up to this point is:" not in lines:
    sys.exit(0)
start = lines.index("Error: The behavior up to this point is:")
why = [l for l in lines[:start] if l.startswith("Error:")]
states, cur, var = [], None, None
for l in lines[start + 1:]:
    if re.match(r"State \d+: ", l):
        cur = {"head": l, "vars": {}}
        states.append(cur)
        var = None
    elif cur is not None and l.startswith("/\\ "):
        var = l[3:].split(" = ", 1)[0]
        cur["vars"][var] = l
    elif cur is not None and var and l.startswith(" "):
        cur["vars"][var] += "\n" + l
    elif l == "":
        var = None
    else:
        break
with open(dest, "w") as f:
    f.write(title + "\n" + "\n".join(why) + "\n")
    f.write("One worker, so this is a shortest trace.  After State 1, each state\n"
            "lists only the variables that changed.\n")
    last = {}
    for s in states:
        f.write("\n" + s["head"] + "\n")
        for k, v in s["vars"].items():
            if last.get(k) != v:
                f.write(v + "\n")
        last = s["vars"]
EOF
}

# One run: _one MODULE CFG WANT [resume|trace].  Prints one result line.
if [ "${1:-}" = "_one" ]; then
  mod=$2; cfg=$3; want=$4; how=${5:-}
  dir="$WORK/$cfg"
  more="-fp 31"
  case $cfg in *-big-*) more="$more -checkpoint $CKPT";; esac
  [ "$how" = trace ] && WORKERS=1
  if [ "$how" = resume ]; then
    last=$(ls -d "$dir"/meta/*/ 2>/dev/null | tail -n 1)
    [ -n "$last" ] || { echo "WRONG $mod $cfg: no checkpoint under $dir/meta"; exit 0; }
    more="$more -recover ${last%/}"
    echo "resuming $cfg from $last" >> "$dir/out.txt"
  else
    rm -rf "$dir"; mkdir -p "$dir"
  fi
  [ "$want" = live ] && more="$more -dump dot $dir/graph.dot"
  t0=$(date +%s)
  (cd "$HERE" && limited ${HEAVY:-} java -Xmx"$HEAP" -XX:+UseParallelGC \
      -cp "$TLA_JAR" tlc2.TLC -noGenerateSpecTE -workers "$WORKERS" -metadir "$dir/meta" \
      $more -config "$cfg.cfg" "$mod.tla") >> "$dir/out.txt" 2>&1
  t1=$(date +%s)
  if grep -q "No error has been found" "$dir/out.txt"; then got=pass
  elif grep -q "is violated" "$dir/out.txt"; then got=violated
  else got=error; fi
  note=""
  if [ "$want" = live ] && [ "$got" = pass ]; then
    if note=$(python3 "$HERE/agef.py" "$dir/graph.dot" | head -n 1); then got=live; else got=stuck; fi
    note="; $note"
  fi
  rm -f "$dir/graph.dot"
  inv=$(grep -m 1 -E "Invariant [A-Za-z0-9]+ is violated" "$dir/out.txt" |
        sed -E 's/.*Invariant ([A-Za-z0-9]+) is violated.*/\1/')
  [ -n "$inv" ] && note="$note; $inv fails"
  states=$(grep -E "states generated, .* distinct" "$dir/out.txt" | tail -n 1 |
           sed -E 's/ states generated, / generated, /; s/ distinct states found.*/ distinct/')
  depth=$(grep -E "^The depth" "$dir/out.txt" | tail -n 1 | sed -E 's/[^0-9]//g')
  case $want:$got in
    pass:pass|pass:violated|record:pass|record:violated|violated:violated|live:live|unreached:pass) mark=ok;;
    *) mark=WRONG;;
  esac
  line="$mark $mod $cfg: $got (want $want); $states; depth $depth; $((t1 - t0)) s$note"
  if [ "$how" = trace ]; then
    mkdir -p "$RESULTS/traces"
    [ "$got" = violated ] && save_trace "$dir/out.txt" "$RESULTS/traces/$cfg.txt" \
      "Run $cfg ($mod.tla, $cfg.cfg), made by: ./run.sh trace $cfg"
    echo "trace $line"
  else
    echo "$line"
    echo "$line" >> "$RESULTS/runs.txt"
  fi
  # a finished run needs no checkpoint; an unfinished big one keeps it for "resume"
  [ "$got" = error ] || rm -rf "$dir/meta"
  exit 0
fi

python3 "$HERE/configs.py" >/dev/null || { echo "configs.py failed"; exit 1; }
if [ "${1:-}" = "mutants" ]; then
  shift; exec python3 "$HERE/mutate.py" stage4 "$@"
fi

CANDS="ka-c0 ka-c1 kag-c0 kah-c0 kbg-c0 kbh-c0 kbg-c1 kbh-c1"

# pick STAGE CANDS: the runs.list lines of those stages and candidates
pick() {
  stages=$1; shift
  for c in "$@"; do
    awk -v c="$c" -v s=" $stages " '$1 != "#" && $2 == c && index(s, " " $1 " ") { print $3, $4, $5 }' "$HERE/runs.list"
  done
}

# go LIST-FILE: run each line (module cfg want), JOBS at a time; print the lines
go() {
  [ -s "$1" ] || return 0
  xargs -P "$JOBS" -L 1 sh "$HERE/run.sh" _one < "$1"
}

LOG="$WORK/lines.$$"
: > "$LOG"
BIG=""; MODE=all
case "${1:-}" in
  big) BIG=yes; shift;;
esac
case "${1:-}" in
  resume)
    shift
    for name in "$@"; do
      awk -v n="$name" '$4 == n { print $3, $4, $5, "resume" }' "$HERE/runs.list"
    done > "$WORK/list.$$"
    go "$WORK/list.$$" | tee -a "$LOG"; MODE=named;;
  only)
    shift
    for name in "$@"; do
      awk -v n="$name" '$4 == n { print $3, $4, $5 }' "$HERE/runs.list"
    done > "$WORK/list.$$"
    go "$WORK/list.$$" | tee -a "$LOG"; MODE=named;;
  trace)
    shift
    for name in "$@"; do
      awk -v n="$name" '$4 == n { print $3, $4, $5, "trace" }' "$HERE/runs.list"
    done > "$WORK/list.$$"
    go "$WORK/list.$$" | tee -a "$LOG"; MODE=named;;
  resend)
    shift
    pick rsw "$@" > "$WORK/list.$$"
    go "$WORK/list.$$" | tee -a "$LOG"; MODE=named;;
  "") ;;
  *) CANDS="$*";;
esac

if [ "$MODE" = all ]; then
  echo "stage 1: the safety runs, every world, rechain ($CANDS)"
  pick 1 $CANDS > "$WORK/list.$$"
  go "$WORK/list.$$" | tee -a "$LOG"
  # A candidate survives stage 1 when no safety run of it failed or stopped.
  SURV=""
  for c in $CANDS; do
    bad=$(grep -E "^(ok|WRONG) CallStream $c-[a-z0-9-]+: " "$LOG" | grep -v ": pass (want pass)" | head -n 1)
    if [ -z "$bad" ]; then SURV="$SURV $c"
    else
      grep -E "^ok CallStream $c-[a-z0-9-]+: violated" "$LOG" |
        sed -E "s/^ok CallStream $c-([a-z0-9-]+): .*; ([A-Za-z0-9]+) fails$/cand $c fails \2 on \1/"
    fi
  done
  echo "survivors of stage 1:${SURV:- none}"
  if [ -n "$SURV" ]; then
    echo "stage 2: order, resend, live and reach runs ($SURV)"
    stages=2; [ -n "$BIG" ] && stages="2 big"
    pick "$stages" $SURV > "$WORK/list.$$"
    go "$WORK/list.$$" | tee -a "$LOG"
    echo "stage 3: the named stream plants and the need probes ($SURV)"
    if [ -f "$HERE/mutate.py" ]; then
      python3 "$HERE/mutate.py" stage3 $SURV | tee -a "$LOG"
    else
      echo "WRONG stage 3: mutate.py is not there" | tee -a "$LOG"
    fi
  fi
fi

rm -f "$WORK/list.$$"
if grep -q "^WRONG" "$LOG"; then rm -f "$LOG"; echo "FAILED call-stream"; exit 1; fi
rm -f "$LOG"
echo "ok call-stream"

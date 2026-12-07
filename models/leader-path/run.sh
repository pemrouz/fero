#!/bin/sh
# Runs the leader-path model (README.md, "How to run it"). For each stream
# option: the scripted scenarios, 1,000 seeds of each of the 8
# configurations, the coverage minima, the planted mistakes that apply and
# the call-behind path. Then the pick's deep sweep: seeds 1,001 to 11,000 of
# tail and of links. Writes results/ (runs.txt, plants.txt, cover.txt,
# path.txt) and ends "ok leader-path".
#   OPTIONS  the stream options, the pick first, then the runner-up and the
#            control ka-c0. Required: there is no default.
#   PATHS    more options to run the call-behind path for. Default none.
#   DEEP     1 runs the pick's deep sweep. Default 1.
#   JOBS     sweep processes at once, each a shard of the seeds. Default 4.
#   HEAL     the end-of-seed heal of the sweeps and the plants: at most this
#            many calm ticks. Default the page's 200. Any other value is a
#            recorded dial, written to results/heal-<HEAL>/, never results/.
#            The scripted scenarios and the call-behind path keep their own.
#   WRITES_ONLY  1 runs the writes-only reading of README.md ("The kernel's
#            readings", Stage B) on the model's path: for each option the 10
#            scripts with no call, the sweep, the cover and the stage-B
#            plants, all with --writes-only; no call-behind path, no deep
#            sweep, no control. Written to results/writes-only-model/, never
#            results/, with scripts.txt, every line of the scripts' run.
#            Default 0.
#   CORE     model or kernel: the path each copy runs. Default model. With
#            kernel, every mode runs with --path kernel, and the record never
#            goes to the model's files. With WRITES_ONLY=1 it runs only
#            OPTIONS=kag-c0, into results/writes-only-kernel/. With calls it
#            runs only kag-c0 and its control ka-c0 (README.md, "The frame
#            of the kernel's record with calls"), into results/kernel/, with
#            scripts.txt, every line of the scripts' runs: there the scripts
#            read 20 of 21, since remove-add-write needs the free list, and
#            lead-scripts-read judges those lines.
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
[ -n "${OPTIONS:-}" ] || { echo "FAILED leader-path: set OPTIONS, the pick first; there is no default"; exit 1; }
PATHS=${PATHS:-}
DEEP=${DEEP:-1}
JOBS=${JOBS:-4}
HEAL=${HEAL:-200}
WRITES_ONLY=${WRITES_ONLY:-0}
CORE=${CORE:-model}
case "$HEAL" in ''|*[!0-9]*|0) echo "FAILED leader-path: HEAL is a number of calm ticks above 0"; exit 1 ;; esac
case "$WRITES_ONLY" in 0|1) ;; *) echo "FAILED leader-path: WRITES_ONLY is 0 or 1"; exit 1 ;; esac
case "$CORE" in model|kernel) ;; *) echo "FAILED leader-path: CORE is model or kernel"; exit 1 ;; esac
P=""
# KC: the kernel's record with calls.
KC=0
if [ "$CORE" = kernel ]; then
  P="--path kernel"
  if [ "$WRITES_ONLY" = 1 ]; then
    [ "$OPTIONS" = kag-c0 ] || { echo "FAILED leader-path: CORE=kernel WRITES_ONLY=1 runs only OPTIONS=kag-c0, the one option the kernel builds"; exit 1; }
  else
    KC=1
    for o in $OPTIONS $PATHS; do
      case "$o" in kag-c0|ka-c0) ;; *) echo "FAILED leader-path: CORE=kernel runs only kag-c0 and its control ka-c0, not $o"; exit 1 ;; esac
    done
  fi
fi
WO=""
if [ "$WRITES_ONLY" = 1 ]; then
  WO="--writes-only"
  DEEP=0
  PATHS=""
  case " $OPTIONS " in *" ka-c0 "*) echo "FAILED leader-path: WRITES_ONLY runs no control: ka-c0 is read only with calls"; exit 1 ;; esac
fi
cargo build -q --release -p sim-run --manifest-path "$ROOT/Cargo.toml" || exit 1
BIN="${CARGO_TARGET_DIR:-$ROOT/target}/release/sim-run"
R="$HERE/results"
[ "$WRITES_ONLY" = 1 ] && R="$R/writes-only-$CORE"
[ "$KC" = 1 ] && R="$R/kernel"
[ "$HEAL" = 200 ] || R="$R/heal-$HEAL"
W=$(mktemp -d)
mkdir -p "$R"
: > "$R/runs.txt"
: > "$R/plants.txt"
: > "$R/cover.txt"
OUT="$R/runs.txt $R/plants.txt $R/cover.txt"
if [ "$WRITES_ONLY" = 0 ]; then
  : > "$R/path.txt"
  OUT="$OUT $R/path.txt"
fi
[ "$KC" = 1 ] && : > "$R/scripts.txt"
# The lines of a cover that go to runs.txt; the rest go to cover.txt. The
# repeats lines come on the kernel's path with calls only.
RUNS='^sweep \|^order \|^repeats \|^ok lead sweep\|^FAIL lead sweep\|^ok lead repeats\|^FAIL lead repeats'
bad=0

# sweep <option> <label> <args...>: JOBS shards at once, into $W/<label>-<i>.txt.
sweep() {
  o=$1
  label=$2
  shift 2
  i=0
  while [ "$i" -lt "$JOBS" ]; do
    "$BIN" lead-sweep --option "$o" --shard "$i/$JOBS" --heal "$HEAL" $WO $P "$@" > "$W/$label-$i.txt" &
    i=$((i + 1))
  done
  wait
}

for o in $OPTIONS; do
  ctl=""
  [ "$o" = ka-c0 ] && ctl="--control"
  if [ "$KC" = 1 ]; then
    # On the kernel's path with calls the scripts read 20 of 21 and
    # lead-scripts exits 1. Every line is kept, and lead-scripts-read
    # judges them: good only when remove-add-write alone fails.
    "$BIN" lead-scripts --option "$o" $P > "$W/scripts-$o.txt"
    cat "$W/scripts-$o.txt" >> "$R/scripts.txt"
    grep -h '^FAIL ' "$W/scripts-$o.txt" >> "$R/runs.txt"
    tail -n 1 "$W/scripts-$o.txt" >> "$R/runs.txt"
    "$BIN" lead-scripts-read --option "$o" "$W/scripts-$o.txt" >> "$R/runs.txt" || bad=1
  else
    "$BIN" lead-scripts --option "$o" $WO $P > "$W/scripts-$o.txt" || bad=1
    grep -h '^FAIL' "$W/scripts-$o.txt" >> "$R/runs.txt"
    tail -n 1 "$W/scripts-$o.txt" >> "$R/runs.txt"
    # The writes-only reading keeps every line of its scripts' run.
    [ "$WRITES_ONLY" = 1 ] && cp "$W/scripts-$o.txt" "$R/scripts.txt"
  fi
  sweep "$o" "sweep-$o" $ctl
  grep -h '^FAIL lead sweep .* seed ' "$W"/sweep-"$o"-*.txt >> "$R/runs.txt"
  "$BIN" lead-cover --option "$o" $ctl $WO $P "$W"/sweep-"$o"-*.txt > "$W/cover-$o.txt" || bad=1
  grep -h "$RUNS" "$W/cover-$o.txt" >> "$R/runs.txt"
  grep -hv "$RUNS" "$W/cover-$o.txt" >> "$R/cover.txt"
  "$BIN" lead-plants --option "$o" --heal "$HEAL" $WO $P >> "$R/plants.txt" || bad=1
  [ "$WRITES_ONLY" = 1 ] || "$BIN" lead-path --option "$o" $P >> "$R/path.txt" || bad=1
done
for o in $PATHS; do
  "$BIN" lead-path --option "$o" $P >> "$R/path.txt" || bad=1
done
if [ "$DEEP" = 1 ]; then
  pick=${OPTIONS%% *}
  ctl=""
  [ "$pick" = ka-c0 ] && ctl="--control"
  sweep "$pick" deep --configs tail,links --from 1001 --count 10000 $ctl
  grep -h '^FAIL lead sweep .* seed ' "$W"/deep-*.txt | sed 's/^/deep: /' >> "$R/runs.txt"
  "$BIN" lead-cover --option "$pick" $ctl $P --sweep-only --configs tail,links --count 10000 "$W"/deep-*.txt > "$W/deep.txt" || bad=1
  sed 's/^/deep: /' "$W/deep.txt" >> "$R/runs.txt"
fi
rm -rf "$W"
grep -h '^ok lead\|^FAIL\|^FAILED\|^deep: ok\|^deep: FAIL' $OUT
[ "$bad" = 0 ] || { echo "FAILED leader-path"; exit 1; }
echo "ok leader-path"

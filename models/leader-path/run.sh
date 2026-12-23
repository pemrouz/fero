#!/bin/sh
# Runs the leader-path world's whole record (README.md, "Stage D"): the
# scripted scenarios, 1,000 seeds of each of the 8 configurations, the
# coverage minima, the planted mistakes and the cost behind a call, for the
# pick kag-c0 and for its control ka-c0. Then the pick's deep sweep: seeds
# 1,001 to 11,000 of tail and of links. Writes results/kernel/ (runs.txt,
# scripts.txt, plants.txt, cover.txt, path.txt) and ends "ok leader-path".
#   WRITES_ONLY  1 runs the writes-only reading ("Stage B") of the pick in
#                its place: no control, no cost behind a call, no deep sweep.
#                Written to results/writes-only-kernel/. Default 0.
#   DEEP         0 leaves the deep sweep out. Default 1.
#   JOBS         sweep processes at once, each a shard of the seeds. Default 4.
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
PICK=kag-c0
JOBS=${JOBS:-4}
case "${WRITES_ONLY:-0}" in
  0) OPTIONS="$PICK ka-c0" WO="" DEEP=${DEEP:-1} R="$HERE/results/kernel" ;;
  1) OPTIONS=$PICK WO="--writes-only" DEEP=0 R="$HERE/results/writes-only-kernel" ;;
  *) echo "FAILED leader-path: WRITES_ONLY is 0 or 1"; exit 1 ;;
esac
cargo build -q --release -p sim-run --manifest-path "$ROOT/Cargo.toml" || exit 1
BIN="${CARGO_TARGET_DIR:-$ROOT/target}/release/sim-run"
W=$(mktemp -d)
mkdir -p "$R"
OUT="$R/runs.txt $R/scripts.txt $R/plants.txt $R/cover.txt"
[ -z "$WO" ] && OUT="$OUT $R/path.txt"
for f in $OUT; do : > "$f"; done
# The lines of a cover that go to runs.txt; the rest go to cover.txt.
RUNS='^sweep \|^order \|^repeats \|^ok lead sweep\|^FAIL lead sweep\|^ok lead repeats\|^FAIL lead repeats'
bad=0

# sweep <option> <label> <args...>: JOBS shards at once, into $W/<label>-<i>.txt.
sweep() {
  o=$1
  label=$2
  shift 2
  i=0
  while [ "$i" -lt "$JOBS" ]; do
    "$BIN" lead-sweep --option "$o" --shard "$i/$JOBS" $WO "$@" > "$W/$label-$i.txt" &
    i=$((i + 1))
  done
  wait
}

for o in $OPTIONS; do
  ctl=""
  [ "$o" = "$PICK" ] || ctl="--control"
  "$BIN" lead-scripts --option "$o" $WO > "$W/scripts.txt" || bad=1
  cat "$W/scripts.txt" >> "$R/scripts.txt"
  grep '^FAIL ' "$W/scripts.txt" >> "$R/runs.txt"
  tail -n 1 "$W/scripts.txt" >> "$R/runs.txt"
  sweep "$o" "sweep-$o" $ctl
  grep -h '^FAIL lead sweep .* seed ' "$W"/sweep-"$o"-*.txt >> "$R/runs.txt"
  "$BIN" lead-cover --option "$o" $ctl $WO "$W"/sweep-"$o"-*.txt > "$W/cover.txt" || bad=1
  grep "$RUNS" "$W/cover.txt" >> "$R/runs.txt"
  grep -v "$RUNS" "$W/cover.txt" >> "$R/cover.txt"
  "$BIN" lead-plants --option "$o" $WO >> "$R/plants.txt" || bad=1
  [ -n "$WO" ] || "$BIN" lead-path --option "$o" >> "$R/path.txt" || bad=1
done
if [ "$DEEP" = 1 ]; then
  sweep "$PICK" deep --configs tail,links --from 1001 --count 10000
  grep -h '^FAIL lead sweep .* seed ' "$W"/deep-*.txt | sed 's/^/deep: /' >> "$R/runs.txt"
  "$BIN" lead-cover --option "$PICK" --sweep-only --configs tail,links --count 10000 "$W"/deep-*.txt > "$W/deep.txt" || bad=1
  sed 's/^/deep: /' "$W/deep.txt" >> "$R/runs.txt"
fi
rm -rf "$W"
grep -h '^ok lead\|^FAIL\|^FAILED\|^deep: ok\|^deep: FAIL' $OUT
[ "$bad" = 0 ] || { echo "FAILED leader-path"; exit 1; }
echo "ok leader-path"

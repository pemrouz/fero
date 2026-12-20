#!/bin/sh
# The dials' runs (spec/SHELL.md 5.5, "The dials: the picks"), on whatever box this is: one dial's
# values in turn, three rounds, each run a server pin on fresh servers by perf/pins/run.sh, then
# judge.py's readings and verdict by the rule the page fixed before any run.
#
#   sh perf/dials/run.sh threads   the link threads, the code's value then 1 and 4, on PERF-09 and PERF-11
#   sh perf/dials/run.sh ready     Raft's most bytes of committed entries a Ready hands out, the code's
#                                  value then 16 KiB and 1 MiB, on PERF-09
#
# DIALS_OUT is the folder each run's output goes to (by default a new one under the temporary folder,
# named at the end); a run whose file is there and ended is not run again, so a stopped series goes
# on where it stopped. DIALS_TIMING, if set, is a command each run goes after (a wait for a quiet
# box); on the cloud box run the whole series under the box's timing lock instead. PINS_SHORT=1 and
# the other PINS_ settings pass through to each run (PINS_SHORT=1 is a check of the runner, not a
# reading). The laptop runs the same plan through its own step `dials`, each run after its full idle
# check.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
cd "$root"
dial=${1:-}
case $dial in
threads | ready) ;;
*)
  echo "usage: sh perf/dials/run.sh threads|ready" >&2
  exit 2
  ;;
esac
out=${DIALS_OUT:-}
[ -n "$out" ] || out=$(mktemp -d "${TMPDIR:-/tmp}/dials.XXXXXX")
mkdir -p "$out"
echo "dials $dial; runs in $out"
cargo build -q --release -p io --bins
plan=$(python3 -I "$here/judge.py" plan "$dial")
set -- $plan
while [ $# -ge 3 ]; do
  round=$1 value=$2 pin=$3
  shift 3
  f=$out/$dial-$value-$pin-$round.txt
  if [ -f "$f" ] && tail -n 1 "$f" | grep -q '^ended '; then continue; fi
  if [ "$value" = code ]; then d=; else d="$dial=$value"; fi
  echo "round $round: $dial ${value} on $pin, from $(date -u +%H:%M:%SZ)"
  rc=0
  # shellcheck disable=SC2086
  ${DIALS_TIMING:-} env PINS_DIALS="$d" sh "$root/perf/pins/run.sh" "$pin" >"$f" 2>&1 || rc=$?
  [ $rc = 0 ] || echo "  the run ended with exit $rc: $f"
done
python3 -I "$here/judge.py" judge "$dial" "$out"

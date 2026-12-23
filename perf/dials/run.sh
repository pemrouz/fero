#!/bin/sh
# The dials' runs (spec/SHELL.md 5.5, "The dials"), on whatever box this is: one dial's values in
# turn, three rounds, each run a server pin on fresh servers by perf/pins/run.sh, or P4's plain case
# once by perf/addon/run.sh, then judge.py's readings and verdict by the rule the page fixed before
# any run.
#
#   sh perf/dials/run.sh threads   the link threads, the code's value then 1 and 4, on PERF-09 and PERF-11
#   sh perf/dials/run.sh ready     Raft's most bytes of committed entries a Ready hands out, the code's
#                                  value then 16 KiB and 1 MiB, on PERF-09
#   sh perf/dials/run.sh spin      the kernel thread's spin and the wake's window, the code's then none
#                                  and 500 us each, on P4's plain case, PERF-08 and PERF-11
#
# DIALS_OUT is the folder each run's output goes to (by default a new one under the temporary folder,
# named at the end); a run whose file is there and ended is not run again, so a stopped series goes
# on where it stopped. DIALS_TIMING, if set, is a command each run goes after (a wait for a quiet
# box); on the cloud box run the whole series under the box's timing lock instead. PINS_SHORT=1,
# ADDON_SHORT=1 and the other PINS_ and ADDON_ settings pass through to each run (a short run is a
# check of the runner, not a reading). The laptop runs the same plan through its own step `dials`, each run after its full idle
# check.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
cd "$root"
dial=${1:-}
case $dial in
threads | ready | spin) ;;
*)
  echo "usage: sh perf/dials/run.sh threads|ready|spin" >&2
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
while [ $# -ge 4 ]; do
  round=$1 value=$2 pin=$3 d=$4
  shift 4
  f=$out/$dial-$value-$pin-$round.txt
  if [ -f "$f" ] && tail -n 1 "$f" | grep -q '^ended '; then continue; fi
  [ "$d" != - ] || d=
  echo "round $round: $dial ${value} on $pin, from $(date -u +%H:%M:%SZ)"
  rc=0
  if [ "$pin" = p4-real ]; then
    # shellcheck disable=SC2086
    ${DIALS_TIMING:-} env ADDON_DIALS="$d" ADDON_CASES=plain ADDON_RUNS=1 sh "$root/perf/addon/run.sh" p4-real >"$f" 2>&1 || rc=$?
  else
    # shellcheck disable=SC2086
    ${DIALS_TIMING:-} env PINS_DIALS="$d" sh "$root/perf/pins/run.sh" "$pin" >"$f" 2>&1 || rc=$?
  fi
  [ $rc = 0 ] || echo "  the run ended with exit $rc: $f"
done
python3 -I "$here/judge.py" judge "$dial" "$out"

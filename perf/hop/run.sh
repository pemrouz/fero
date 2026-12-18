#!/bin/sh
# The thread hop (spec/SHELL.md 2.8), timed in the frame the page fixed
# before any run. A `bare` server of one on loopback, whose stand-in main
# thread makes a turn's line calls after each wake (the take, then a
# hand-in of one write for each call taken) and times each from its post
# to its answer in 0.5 us buckets; `load` makes the writes. Four cases,
# each run three times for 60 s: idle (one write a second); P4's pace,
# 50,000 writes a second over a million rows; the same with 10 % of the
# asks calls; the same with the listen call on, whole rows. Each row is in
# a partition of its own, over both groups. A case's p99 is over its runs'
# buckets pooled, read against the room the running sum leaves, 0.012 ms.
# Each run also shows the hand-ins alone, and each case their pooled
# quantiles, to say which call a time was. Its numbers are provisional
# (V5-41) and no bar. Run it alone on the box, from anywhere:
#
#   sh perf/hop/run.sh > perf/hop/results/run-1.txt
#
# HOP_SECS and HOP_RUNS change a run's length and count, HOP_PORT the first
# loopback port (one more for each run), HOP_CASES the cases run (names
# with spaces between: idle pace calls listen). HOP_SPLIT=1 is the split's
# run (SHELL 2.8, "The hop's cuts, before H8"): each call's time split
# into its parts and each step timed by its input, printed after each
# run's lines. It reads the clock more, so its times are not the hop's
# reading; its frame is one run a case, HOP_RUNS=1.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
cd "$root"
if commit=$(git rev-parse --short HEAD 2>/dev/null); then
  if dirty=$(git status --porcelain --untracked-files=all -- crates perf/hop Cargo.toml) && [ -z "$dirty" ]; then
    echo "commit $commit"
  else
    echo "commit $commit, with changes not committed"
  fi
fi
echo "toolchain $(rustc --version)"
cargo build -q --release -p io --bins
bin=${CARGO_TARGET_DIR:-$root/target}/release
secs=${HOP_SECS:-60}
runs=${HOP_RUNS:-3}
port=${HOP_PORT:-47311}
cases=${HOP_CASES:-idle pace calls listen}
split=
[ "${HOP_SPLIT:-}" = 1 ] && split=1 && echo "the split's run: each call's parts and each step's length (not the hop's reading)"
echo "started $(date -u +%Y-%m-%dT%H:%M:%SZ), $(nproc) processors, load $(cut -d' ' -f1-3 /proc/loadavg)"
echo "each case: $runs runs of $secs s"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# Waits up to 60 s for a line of `out` that starts with $2.
wait_for() {
  i=0
  until grep -q "^$2" "$1"; do
    i=$((i + 1))
    if [ $i -gt 600 ]; then
      echo "no '$2' from bare:"
      cat "$1" "$3"
      exit 1
    fi
    sleep 0.1
  done
}

# One run: case name, run number, window, rows, calls of each 100, rate,
# listen (1 or 0). Rows are spread, each in a partition of its own, so a
# live call holds back only its own row's writes.
one() {
  d=$work/$1-$2
  mkdir -p "$d/srv"
  mkfifo "$d/in"
  host=127.0.0.1:$port
  port=$((port + 1))
  listen=
  [ "$7" = 1 ] && listen=1
  FERO_BARE_HOP=1 FERO_BARE_SPLIT=$split FERO_BARE_LISTEN=$listen "$bin/bare" "$d/srv" "$host" 0 <"$d/in" >"$d/out" 2>"$d/err" &
  pid=$!
  exec 3>"$d/in"
  wait_for "$d/out" "up " "$d/err"
  wait_for "$d/out" "lead 0 " "$d/err"
  wait_for "$d/out" "lead 1 " "$d/err"
  "$bin/load" "$host" "$secs" "$3" "$4" "$5" "$6" 1 >"$d/load"
  exec 3>&-
  wait $pid
  answered=$(sed -n 's/^answered \([0-9]*\).*/\1/p' "$d/load")
  echo "  run $2: $(cat "$d/load"); $((answered / secs)) answered a second"
  echo "    $(grep '^hop ' "$d/out") (count, p50, p99, max in ns)"
  echo "    of them $(grep '^hands ' "$d/out")"
  echo "    $(grep '^stopped ' "$d/out")"
  if [ -n "$split" ]; then
    grep '^split \|^slow \|^steps ' "$d/out" | sed 's/^/    /'
  fi
  grep '^buckets' "$d/out" >>"$work/$1.buckets"
  grep '^hand-buckets' "$d/out" >>"$work/$1.hands"
}

# A case's buckets pooled: its quantiles, each the top of its bucket. The
# second argument names what was pooled; only the first, all the calls, is
# read against the room.
pooled() {
  awk -v w=500 -v what="$2" '
    { for (i = 2; i <= NF; i++) { split($i, a, ":"); c[a[1]] += a[2]; n += a[2] } }
    END {
      if (n == 0) { printf "  pooled %s: none timed\n", what; exit }
      split("500000 990000 999000 1000000", per, " ")
      for (q = 1; q <= 4; q++) {
        want = int((n * per[q] + 999999) / 1000000); if (want < 1) want = 1
        seen = 0
        for (i = 0; i <= 20000; i++) { seen += c[i]; if (seen >= want) { v[q] = (i + 1) * w; break } }
      }
      printf "  pooled %s: %d; p50 %.1f us, p99 %.1f us, p99.9 %.1f us, max %.1f us\n", what, n, v[1] / 1000, v[2] / 1000, v[3] / 1000, v[4] / 1000
      if (what == "calls") printf "  p99 against the room, 12.0 us: %s\n", (v[2] <= 12000 ? "within" : "over")
    }' "$1"
}

for c in $cases; do
  case $c in
  idle) echo "idle: one write a second" ;;
  pace) echo "pace: 50,000 writes a second over 1,000,000 rows" ;;
  calls) echo "calls: the same, 10 % of the asks calls" ;;
  listen) echo "listen: the same, the listen call on, whole rows" ;;
  *) echo "no case $c" && exit 1 ;;
  esac
  : >"$work/$c.buckets"
  : >"$work/$c.hands"
  n=1
  while [ $n -le "$runs" ]; do
    case $c in
    idle) one idle $n 1 0 0 1 0 ;;
    pace) one pace $n 1024 1000000 0 50000 0 ;;
    calls) one calls $n 1024 1000000 10 50000 0 ;;
    listen) one listen $n 1024 1000000 0 50000 1 ;;
    esac
    rm -rf "$work/$c-$n"
    n=$((n + 1))
  done
  pooled "$work/$c.buckets" calls
  pooled "$work/$c.hands" hand-ins
done
echo "ended $(date -u +%Y-%m-%dT%H:%M:%SZ), load $(cut -d' ' -f1-3 /proc/loadavg)"

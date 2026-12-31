#!/bin/sh
# The rows on the addon (spec/SHELL.md 5.5, "The rows on the addon"), on
# whatever box this is: three real servers through the package's entry
# (perf/addon/server.ts), each on the addon's test build (the cargo
# feature `pins`, built into target/pins, never over the plain addon),
# both groups' leaders handed to server 1 (FERO_PINS_LEAD=1), each kernel
# step timed (FERO_PINS_STEPS=1) and the addon's report read at each stop
# (FERO_PINS_REPORT=1). One row a run:
#
#   sh perf/addon/run.sh <row> > out.txt
#
#   p4-real      P4's batch line in V5-42's form: three cases, plain, 1 in
#                10 writes a call (V5-113: 8 sessions of plain writes to
#                `orders` at 5,625 a second each, and a ninth that calls
#                method `m` on a second resource, `calls`, at 5,000 a
#                second, its million rows filled by calls first; a resource
#                with methods takes no plain write) and a running sum
#                listening (`data`'s own `sum` over `orders`, connected
#                before the timed part), each three runs on fresh servers.
#                A run: a million rows, each written once first (`load --fill
#                --one --number`, a window of 256), then 60 s at 50,000
#                writes a second from 8 `load` sessions of 6,250 a second,
#                a window of 256, rows drawn (`--draw <i>`), to server 1.
#                The reading: the p99 of the three runs' windows pooled,
#                with the wake counted, against 0.3 ms, judged; the
#                window's p99 and the kernel step's p99 beside it.
#   kernel-step  the kernel step's p50, p99 and max from server 1's report,
#                in two runs of the plain case's load: while server 1's
#                main thread passes over every row (call 6's form 3, 64 KiB
#                buffers, the backing's pass, again and again), and while
#                pictures of every row go to `load --watch 1` on server 1,
#                one after another. Recorded.
#   line         the line, counted, over the plain case's three runs: the
#                steps that turn, a write; the kernel's wakes against its
#                steps; takes after a take that left nothing behind, in a
#                turn (0); and each kind 7 notice lean while nothing
#                listens (flags, place and version only). Counted.
#   reads        in server 1's process after the fill, nothing else
#                running: a first read by key (the backing's `find`, form
#                1) of 100,000 drawn rows, against `data`'s own read of the
#                same rows held as objects in a plain source (`rowOf`); a
#                read by number (`read`, form 2) of the same rows; and the
#                same rows read through `data` over the backing (`rowOf`).
#                Recorded. (The window's time a changed row is p4-real's,
#                from its running sum's runs.)
#
# The fill is made in a first life, which then stops; each timed part runs
# in a second life on the same dirs, so the addon's report, which covers a
# life, holds its restore, its wait for its leaders and the timed part, and
# not the fill. Every stop is read: a server that does not say `stopped`,
# or whose report is missing or says its lock was not released, makes its
# run no pass; so does a tape that lost bytes, and, stricter than the
# frame, a run whose sessions answered under 95 % of 50,000 a second.
#
# ADDON_DIR is where the servers' dirs go (a folder made under it, removed
# at the end; by default the temporary folder), ADDON_PORT the first of
# three loopback ports (47511), and ADDON_SHORT=1 makes a short check of the
# runner, not a reading: 100,000 rows, 10 s at 5,000 a second, one run a
# case. It needs `data` linked (node tools/data.mjs) and Node 22.18 or later.
#
# For a kernel thread a group (spec/SHELL.md 5.5):
# ADDON_THREADS=one|group|shared goes to each server as FERO_PINS_THREADS,
# and each stop checks that every `node-<E>-<k>` file in the servers' dirs
# names it (perf/pins/ran.sh), or the run ends FAIL; with none given it says
# what the files name. ADDON_BUILD names a folder `perf/pins/keep.sh` made:
# its addon runs in place of the tree's, with the tree's TypeScript and
# `load`.
#
# For the turns and the dials (spec/SHELL.md 5.5): ADDON_RUNS=<n> runs
# each case n times (3; 1 when short), each run also printing its windows'
# buckets with the wake counted, so a reader may pool runs made apart;
# ADDON_CASES picks p4-real's cases (plain calls sum); ADDON_DIALS goes to
# each server as FERO_PINS_DIALS (io::dials), and each run says each
# server's dials; ADDON_OWN=1 gives server 1 the first half of the
# processors alone and every other process the rest (`taskset`); and the
# line row times each take in server 1's main thread (`--takes`).
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
cd "$root"
row=${1:-}
case $row in
p4-real | kernel-step | line | reads) ;;
*)
  echo "usage: sh perf/addon/run.sh p4-real|kernel-step|line|reads" >&2
  exit 2
  ;;
esac
echo "row $row"
short=${ADDON_SHORT:-}
[ -n "$short" ] && echo "short: a check of the runner, not a reading"
if commit=$(git rev-parse --short HEAD 2>/dev/null); then
  if dirty=$(git status --porcelain --untracked-files=all -- crates server client perf/addon Cargo.toml) && [ -z "$dirty" ]; then
    echo "commit $commit"
  else
    echo "commit $commit, with changes not committed"
  fi
fi
echo "toolchain $(rustc --version); node $(node --version)"
if [ ! -e node_modules/data ]; then
  echo "FAIL addon: no data at node_modules/data: run node tools/data.mjs first"
  exit 1
fi
cargo build -q --release -p io --bins
bin=${CARGO_TARGET_DIR:-$root/target}/release
abuild=${ADDON_BUILD:-}
if [ -n "$abuild" ]; then
  if ! [ -f "$abuild/libfero_node.so" ] || ! [ -f "$abuild/build.txt" ]; then
    echo "FAIL addon: ADDON_BUILD names no folder perf/pins/keep.sh made (libfero_node.so and build.txt)" && exit 2
  fi
  abuild=$(cd "$abuild" && pwd)
  addon=$abuild/libfero_node.so
  echo "build: kept, $(head -1 "$abuild/build.txt"), profile $(sed -n 's/^profile //p' "$abuild/build.txt" | grep . || echo release); load and the TypeScript the tree's"
  # A kept build may be older than the step-time switch's name, FERO_PINS_STEPS; it reads FERO_PINS_SPLIT.
  export FERO_PINS_SPLIT=1
else
  # The test build, in a target of its own: the plain addon is never built over.
  CARGO_TARGET_DIR="$root/target/pins" cargo build -q --release -p node --features pins
  addon=$root/target/pins/release/libfero_node.so
  echo "build: the tree's, profile release"
fi
dials=${ADDON_DIALS:-}
if [ -n "$dials" ]; then export FERO_PINS_DIALS="$dials" && echo "dials: $dials"; else unset FERO_PINS_DIALS; fi
kthreads=${ADDON_THREADS:-}
case $kthreads in
'') unset FERO_PINS_THREADS ;;
one | group | shared) export FERO_PINS_THREADS="$kthreads" && echo "kernel threads: $kthreads, asked" ;;
*) echo "FAIL addon: ADDON_THREADS is one, group or shared" && exit 2 ;;
esac
base=${ADDON_DIR:-${TMPDIR:-/tmp}}
mkdir -p "$base"
work=$(mktemp -d "$base/addon.XXXXXX")
pids=""
cleanup() {
  for p in $pids; do kill "$p" 2>/dev/null || true; done
  rm -rf "$work"
}
trap cleanup EXIT
trap 'exit 130' INT TERM
port=${ADDON_PORT:-47511}
h0=127.0.0.1:$port
h1=127.0.0.1:$((port + 1))
h2=127.0.0.1:$((port + 2))
hosts="$h0,$h1,$h2"
# `load` talks to the first host it is given: server 1.
to1="$h1,$h0,$h2"
echo "started $(date -u +%Y-%m-%dT%H:%M:%SZ), $(nproc) processors, load $(cut -d' ' -f1-3 /proc/loadavg)"
echo "servers: three on the addon's test build on $hosts, dirs under $base, leaders on server 1"
# Server 1 alone on the first half of the processors, all else on the
# rest: this shell first, so whatever it starts takes the rest.
alone=
if [ -n "${ADDON_OWN:-}" ]; then
  n=$(nproc)
  half=$((n / 2))
  [ "$half" -ge 1 ] || { echo "FAIL addon: ADDON_OWN needs two processors" && exit 2; }
  alone=0-$((half - 1))
  taskset -pc "$half-$((n - 1))" $$ >/dev/null
  echo "processors: server 1 alone on $alone, every other process on $half-$((n - 1))"
fi

rows=1000000
secs=60
sessions=8
each=6250
runs=3
if [ -n "$short" ]; then
  rows=100000
  secs=10
  each=625
  runs=1
fi
case ${ADDON_RUNS:-$runs} in
[1-9]) runs=${ADDON_RUNS:-$runs} ;;
*) echo "FAIL addon: ADDON_RUNS is 1 to 9" && exit 2 ;;
esac
cases=${ADDON_CASES:-plain calls sum}
for c in $cases; do
  case $c in plain | calls | sum) ;; *) echo "FAIL addon: ADDON_CASES names plain, calls or sum, not $c" && exit 2 ;; esac
done
[ "$runs" = 3 ] || echo "runs: $runs a case"
[ "$cases" = "plain calls sum" ] || echo "cases: $cases"
want=$((sessions * each))
# The sum of the fill's values: write n's is n mod 1,000,000.
fillsum=$(awk -v r=$rows 'BEGIN { s = r * (r + 1) / 2; if (r >= 1000000) s -= 1000000 * int(r / 1000000); printf "%.0f\n", s }')

# Waits up to $3 s for a line of file $1 that starts with $2; $4 names who,
# and $5, if given, is its process, which must stay alive meanwhile.
wait_for() {
  wi=0
  until grep -q "^$2" "$1" 2>/dev/null; do
    wi=$((wi + 1))
    gone=
    if [ -n "${5:-}" ] && ! kill -0 "$5" 2>/dev/null; then gone=1; fi
    if [ $wi -gt $(($3 * 10)) ] || [ -n "$gone" ]; then
      if [ -n "$gone" ]; then echo "FAIL addon: $4 ended before '$2'"; else echo "FAIL addon: no '$2' from $4 in $3 s"; fi
      for f in "$work"/out* "$work"/err* "$work"/fill "$work"/l*; do
        [ -f "$f" ] && echo "--- $f" && tail -5 "$f"
      done
      exit 1
    fi
    sleep 0.1
  done
}

# The three servers on dirs s0 to s2 (kept between lives), each with the
# flags in $every, server 1 also with the flags given; each reads its input
# from a pipe the runner holds open (3, 4 and 5). Waits until each is open
# and server 1 leads both groups of each resource and holds the rows it
# should ($1, in each).
every=""
start() {
  have=$1
  shift
  given="$*"
  for i in 0 1 2; do
    rm -f "$work/in$i" "$work/out$i" "$work/err$i"
    mkdir -p "$work/s$i"
    mkfifo "$work/in$i"
    sf="$every"
    [ $i = 1 ] && sf="$every $given"
    set -- node
    if [ -n "$alone" ] && [ $i = 1 ]; then set -- taskset -c "$alone" node; fi
    # shellcheck disable=SC2086
    FERO_ADDON=$addon FERO_PINS_LEAD=1 FERO_PINS_STEPS=1 FERO_PINS_REPORT=1 \
      "$@" --experimental-strip-types --no-warnings perf/addon/server.ts $i "$work/s$i" "$hosts" $sf \
      <"$work/in$i" >"$work/out$i" 2>"$work/err$i" &
    eval "srv$i=\$!"
    pids="$pids $!"
  done
  exec 3>"$work/in0" 4>"$work/in1" 5>"$work/in2"
  # shellcheck disable=SC2154
  for i in 0 1 2; do eval "wait_for \"\$work/out$i\" open 120 \"server $i\" \$srv$i"; done
  wait_for "$work/out1" "leads orders/0" 60 "server 1" "$srv1"
  wait_for "$work/out1" "leads orders/1" 60 "server 1" "$srv1"
  wait_for "$work/out1" "rows $have\$" 600 "server 1" "$srv1"
  if [ "$every" = --calls ]; then
    wait_for "$work/out1" "leads calls/0" 60 "server 1" "$srv1"
    wait_for "$work/out1" "leads calls/1" 60 "server 1" "$srv1"
    wait_for "$work/out1" "calls rows $have\$" 600 "server 1" "$srv1"
  fi
  if [ -n "$alone" ]; then sed -n 's/^Cpus_allowed_list:[[:space:]]*//p' "/proc/$srv1/status" >"$work/cpus1"; fi
}

# Stops the three by closing their inputs; reads each `stopped` line and
# each report's. Sets `clean` to yes or to why not.
said_ran=
stop() {
  exec 3>&- 4>&- 5>&-
  # shellcheck disable=SC2154
  for p in $srv0 $srv1 $srv2; do wait "$p" || true; done
  pids=""
  clean=yes
  for i in 0 1 2; do
    grep -q '^stopped$' "$work/out$i" || clean="server $i did not say stopped"
    line=$(grep '^stopped ' "$work/err$i" || true)
    if [ -z "$line" ]; then
      clean="server $i's report is missing"
      continue
    fi
    set -- $line
    [ "$2" = true ] || clean="server $i's lock was not released"
    [ "$4" = 0 ] || clean="server $i blocked $4 times"
    [ "$8" = 0 ] || clean="server $i's tape lost $8 bytes"
  done
  # What the servers ran, said at the first stop; a server that ran
  # anything but the setting asked ends the run at any stop.
  if sh "$root/perf/pins/ran.sh" "${kthreads:--}" "$work/s0" "$work/s1" "$work/s2" >"$work/ran"; then
    if [ -z "$said_ran" ]; then
      cat "$work/ran"
      said_ran=yes
    fi
  else
    cat "$work/ran"
    exit 1
  fi
}

# A fresh run's first life: new dirs and a new store (the `objects` folder
# beside them, where a resource's id is kept), the fill, the stop.
fill() {
  rm -rf "$work/s0" "$work/s1" "$work/s2" "$work/objects"
  start 0
  t0=$(date +%s)
  "$bin/load" "$to1" 0 256 $rows 0 0 1 --fill --one --number >"$work/fill" 2>&1 || {
    echo "FAIL addon: the fill ended badly"
    tail -5 "$work/fill"
    exit 1
  }
  wait_for "$work/out1" "rows $rows\$" 60 "server 1" "$srv1"
  if [ "$every" = --calls ]; then
    "$bin/load" "$to1" 0 256 $rows 100 0 1 --fill --one --number --resource calls >"$work/fill-calls" 2>&1 || {
      echo "FAIL addon: the fill of calls ended badly"
      tail -5 "$work/fill-calls"
      exit 1
    }
    wait_for "$work/out1" "calls rows $rows\$" 60 "server 1" "$srv1"
    echo "fill of calls: $(grep '^answered' "$work/fill-calls")"
  fi
  stop
  echo "fill: $rows rows in $(($(date +%s) - t0)) s; $(grep '^answered' "$work/fill"); stop: $clean"
  [ "$clean" = yes ] || { echo "FAIL addon: the fill's life did not stop cleanly: $clean"; exit 1; }
}

# The timed part on server 1: `time`, the loads, then `report`. With
# $1 = pictures, `load --watch 1` on server 1, one after another,
# meanwhile: a watcher whose picture an `END` cuts says `cut` and ends, and
# the next starts; the last is stopped when the writers end.
timed() {
  side=${1:-}
  echo time >&4
  wait_for "$work/out1" "timing" 30 "server 1" "$srv1"
  rm -f "$work"/l* "$work/pics" "$work/done"
  if [ "$side" = pictures ]; then
    (while [ ! -f "$work/done" ]; do "$bin/load" "$to1" 1 --watch 1 >>"$work/pics" 2>&1 || true; done) &
    pp=$!
    pids="$pids $pp"
  fi
  i=1
  lps=""
  plain=$each
  if [ "$every" = --calls ]; then
    plain=$((each * 9 / 10))
    "$bin/load" "$to1" $secs 256 $rows 100 $((want / 10)) 1 --one --number --draw 99 --resource calls >"$work/lcalls" 2>&1 &
    lps="$lps $!"
    pids="$pids $!"
  fi
  while [ $i -le $sessions ]; do
    "$bin/load" "$to1" $secs 256 $rows 0 $plain 1 --one --number --draw $i >"$work/l$i" 2>&1 &
    lps="$lps $!"
    pids="$pids $!"
    i=$((i + 1))
  done
  bad=0
  for p in $lps; do wait "$p" || bad=$((bad + 1)); done
  if [ "$side" = pictures ]; then
    touch "$work/done"
    # The last watcher may wait for a `DELTA` that no write will bring now:
    # stop it (a few times, in case the loop started one just before).
    for _ in 1 2 3 4 5; do pkill -P "$pp" 2>/dev/null || true; sleep 0.2; done
    wait "$pp" || true
  fi
  echo report >&4
  wait_for "$work/out1" "line " 30 "server 1" "$srv1"
  answered=$(awk '$1 == "answered" { n += $2 } END { printf "%d\n", n }' "$work"/l*)
  rate=$((answered / secs))
  held=yes
  [ $rate -ge $((want * 95 / 100)) ] || held="no, $rate a second, under $((want * 95 / 100))"
  [ $bad = 0 ] || held="no, $bad sessions ended badly"
}

# p50, p99 and max (ms) of the 0.5 us buckets in the lines of file $2 that
# start with $1, pooled.
pooled() {
  awk -v name="$1" '
    $1 == name { for (i = 2; i <= NF; i++) { split($i, kv, ":"); c[kv[1]] += kv[2]; n += kv[2] } }
    END {
      if (n == 0) { print "- - - 0"; exit }
      want50 = int((n * 500000 + 999999) / 1000000); if (want50 < 1) want50 = 1
      want99 = int((n * 990000 + 999999) / 1000000); if (want99 < 1) want99 = 1
      seen = 0; p50 = ""; p99 = ""; top = 0
      for (i = 0; i <= 20000; i++) if (i in c) {
        seen += c[i]; top = i
        if (p50 == "" && seen >= want50) p50 = i
        if (p99 == "" && seen >= want99) p99 = i
      }
      printf "%.4f %.4f %.4f %d\n", (p50 + 1) * 0.0005, (p99 + 1) * 0.0005, (top + 1) * 0.0005, n
    }' "$2"
}

# One run of a case: fill, the second life, the timed part, the stop; its
# lines, and its buckets appended to $work/pool.<case>.
run() {
  case_=$1
  k=$2
  flags=""
  side=""
  every=""
  case $case_ in
  calls) every="--calls" ;;
  sum) flags="--sum" ;;
  pass) flags="--pass" ;;
  pictures) side=pictures ;;
  esac
  [ "$row" = line ] && flags="$flags --takes"
  fill
  start $rows $flags
  if [ "$case_" = sum ]; then wait_for "$work/out1" "sum $fillsum\$" 120 "server 1" "$srv1"; fi
  timed $side
  stop
  w=$(grep '^window ' "$work/out1" || echo "window - 0 - - -")
  wk=$(grep '^wake ' "$work/out1" || echo "wake 0 - - -")
  ln=$(grep '^line ' "$work/out1" || echo "line takes - after-empty - notices - lean-bad - again - window-ns -")
  st=$(grep '^steps all ' "$work/err1" || echo "steps all - - - -")
  wa=$(grep '^wakes ' "$work/err1" || echo "wakes - steps -")
  set -- $w
  windows=$3
  say "$row $case_ run $k: windows $3 of $2 steps; window p50 $(ms "$4") p99 $(ms "$5") max $(ms "$6") ms"
  set -- $wk
  say "$row $case_ run $k: with the wake counted p50 $(ms "$3") p99 $(ms "$4") max $(ms "$5") ms"
  set -- $st
  say "$row $case_ run $k: kernel step (server 1, its life) $3 steps, p50 $(ms "$4") p99 $(ms "$5") max $(ms "$6") ms"
  say "$row $case_ run $k: answered $answered in $secs s, $rate a second; held its rate: $held"
  say "$row $case_ run $k: $ln"
  say "$row $case_ run $k: $wa (kernel); $(grep '^flow ' "$work/err1" || echo 'flow none')"
  for i in 0 1 2; do say "server $i: $(grep '^dials ' "$work/err$i" || echo 'dials ?')"; done
  if [ -n "$alone" ]; then say "$row $case_ run $k: server 1's processors $(cat "$work/cpus1" 2>/dev/null || echo '?')"; fi
  say "$row $case_ run $k: $(grep '^wake-buckets' "$work/out1" || echo 'wake-buckets')"
  if [ "$row" = line ]; then
    tk=$(grep '^takes ' "$work/out1" || echo "takes - ns - p50 - p99 - bytes -")
    # shellcheck disable=SC2086
    set -- $tk $ln
    say "$(awk -v n="$2" -v t="$4" -v p50="$6" -v p99="$8" -v b="${10}" -v w="${23}" -v r="$row" -v c="$case_" -v k="$k" 'BEGIN {
      if (t !~ /^[0-9]+$/ || w !~ /^[0-9]+$/ || w == 0) { printf "%s %s run %d: takes not read", r, c, k; exit }
      printf "%s %s run %d: takes %d, %.3f ms inside them, %.1f %% of the windows; a take p50 %.1f us p99 %.1f us; %d bytes taken", r, c, k, n, t / 1e6, 100 * t / w, p50 / 1000, p99 / 1000, b }')"
  fi
  if [ "$case_" = pass ]; then say "$row $case_ run $k: $(grep '^pass ' "$work/out1" || echo 'pass none')"; fi
  if [ "$case_" = pictures ]; then say "$row $case_ run $k: pictures whole $(grep -c '^pictured' "$work/pics" 2>/dev/null || true), cut $(grep -c '^cut' "$work/pics" 2>/dev/null || true)"; fi
  if [ "$case_" = sum ] || [ "$case_" = plain ]; then
    set -- $ln
    say "$(awk -v t="${13}" -v a="$answered" -v c="$case_" -v r="$row" -v k="$k" 'BEGIN { if (a > 0 && t ~ /^[0-9]+$/) printf "%s %s run %d: the window a changed row %.0f ns", r, c, k, t / a; else printf "%s %s run %d: the window a changed row not read", r, c, k }')"
  fi
  say "$row $case_ run $k: stop: $clean"
  grep '^window-buckets' "$work/out1" >>"$work/pool.$case_.window" || true
  grep '^wake-buckets' "$work/out1" >>"$work/pool.$case_.wake" || true
  grep '^step-buckets' "$work/err1" >>"$work/pool.$case_.step" || true
  ok=yes
  [ "$clean" = yes ] || ok="no: $clean"
  [ "$held" = yes ] || ok="no: the load held no rate, $held"
  case $windows in '' | - | 0) ok="no: no window" ;; esac
  echo "$ok" >>"$work/pool.$case_.ok"
}

say() {
  echo "$*"
  echo "$*" >>"$work/log"
}

ms() { awk -v ns="$1" 'BEGIN { if (ns ~ /^[0-9]+$/) printf "%.4f", ns / 1e6; else printf "-" }'; }

# A case's reading over its runs, pooled.
reading() {
  case_=$1
  set -- $(pooled window-buckets "$work/pool.$case_.window")
  echo "$row $case_: the window, pooled over its runs: p50 $1 p99 $2 max $3 ms, $4 windows"
  set -- $(pooled wake-buckets "$work/pool.$case_.wake")
  echo "$row $case_: with the wake counted, pooled: p50 $1 p99 $2 max $3 ms"
  wake99=$2
  windows=$4
  set -- $(pooled step-buckets "$work/pool.$case_.step")
  echo "$row $case_: the kernel step, pooled: p50 $1 p99 $2 max $3 ms, $4 steps"
  why=$(grep -v '^yes$' "$work/pool.$case_.ok" | head -1 | sed 's/^no: //' || true)
  if [ "$row" != p4-real ]; then return; fi
  if [ "$windows" = 0 ] || [ "$wake99" = - ]; then
    echo "$row $case_: no window, so no reading; not a pass"
  elif awk -v p="$wake99" 'BEGIN { exit !(p <= 0.3) }'; then
    if [ -n "$why" ]; then echo "$row $case_: p99 with the wake $wake99 ms, within 0.3 ms, but not a pass: $why (judged)"
    else echo "$row $case_: p99 with the wake $wake99 ms, within 0.3 ms (judged)"; fi
  else
    echo "$row $case_: p99 with the wake $wake99 ms, over 0.3 ms, a miss${why:+; $why} (judged)"
  fi
}

case $row in
p4-real)
  for c in $cases; do
    k=1
    while [ $k -le $runs ]; do
      run $c $k
      k=$((k + 1))
    done
    reading $c
  done
  ;;
line)
  k=1
  while [ $k -le $runs ]; do
    run plain $k
    k=$((k + 1))
  done
  reading plain
  awk '
    $3 == "run" && $5 == "line" { takes += $7; empty += $9; notices += $11; bad += $13 }
    $3 == "run" && $5 == "windows" { turned += $6 }
    $3 == "run" && $5 == "answered" { writes += $6 }
    $3 == "run" && $5 == "wakes" { wakes += $6; ksteps += $8 }
    END {
      printf "line: steps that turn %d over %d writes, %.4f a write\n", turned, writes, (writes ? turned / writes : 0)
      printf "line: kernel wakes %d against kernel steps %d\n", wakes, ksteps
      printf "line: takes %d, after a take that left nothing behind %d (want 0)\n", takes, empty
      printf "line: kind 7 notices %d, not lean %d (want 0)\n", notices, bad
    }' "$work/log"
  ;;
kernel-step)
  run pass 1
  reading pass
  run pictures 1
  reading pictures
  ;;
reads)
  fill
  start $rows --reads $rows
  echo reads >&4
  wait_for "$work/out1" "reads " 600 "server 1" "$srv1"
  stop
  set -- $(grep '^reads ' "$work/out1")
  echo "reads: $2 drawn rows of $rows, each read once, ns a read: find (form 1) $4, by number (form 2) $6, through data over the backing $8, data's own read of a plain source ${10}; missing ${12}"
  echo "reads: stop: $clean"
  ;;
esac
echo "ended $(date -u +%Y-%m-%dT%H:%M:%SZ), load $(cut -d' ' -f1-3 /proc/loadavg)"

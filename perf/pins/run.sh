#!/bin/sh
# The server pins (spec/SHELL.md 5.5), on whatever box this is: three
# `bare` servers on loopback, each with a dir of its own, both groups'
# leaders handed to server 1 (`FERO_BARE_LEAD=1`), and `load` clients that
# talk to server 1. One pin a run:
#
#   sh perf/pins/run.sh <pin> > out.txt
#
#   perf08         one session, one write in flight, each after the next
#                  1 ms mark, 100-byte values over 100,000 rows drawn at
#                  random, all written once first; 5 s of warm-up, then 60 s
#                  timed inside server 1 (`FERO_BARE_ASKS=1`, from the link
#                  thread reading the ask to its writing the answer); p99
#                  against C + 0.5 ms.
#   perf08-load    the commit latency under load: the same rows, the fill
#                  made once first, then 64 sessions, each at 782 writes a
#                  second with up to 256 in flight; p50 and p99 recorded.
#   perf09         64 sessions, each with 256 in flight, frames of at most
#                  64 asks, 100-byte values over 1,000,000 rows (a seed a
#                  session), the fill made once first; 15 s, the answered
#                  writes of seconds 3 to 13 a second, against 500,000.
#   perf09-writer  one session with 4,096 in flight, the same rows; against
#                  2M, recorded.
#   rt1            RT1 (spec/SHELL.md 5.5): PERF-08's run four
#                  times on fresh servers, the recorder on, off, on, off
#                  (`FERO_BARE_TAPE=off`); each run's p50 and p99, and the
#                  mean of the on runs less the mean of the off runs;
#                  recorded, never judged.
#   perf11         PERF-11 (spec/SHELL.md 5.5): one `load --watch 64` to
#   server 2, the
#                  follower, each link a state-mode SUB of each group, then
#                  one writer to server 1 at 20,000 a second of 100-byte
#                  values over 100,000 rows, no fill, 17 s; the watcher's
#                  deliveries of seconds 3 to 13 over server 2's CPU seconds
#                  between them, against 3,000,000 a core-second. Not a pass
#                  if the writer answered under 19,000 a second, an END came,
#                  a link broke, or server 2's `flow` line says more parts
#                  than batches or is missing. The deliveries' ages from
#                  second 3 on (`load --late`) are recorded.
#   tls            TLS both ways (spec/SHELL.md 2.11): PERF-08's and
#   PERF-11's runs as above on the
#                  plain build, then on a build with `io`'s feature
#                  `tls-timing` (in target/tls), every link under TLS 1.3
#                  with a test authority and key that `openssl` makes in
#                  the run's folder; each reading recorded beside the
#                  other, as advice, never judged.
#
# Every run also reads each server's `stopped` line: no lock, no wait, its
# `blocks` at 0 on all three, its pauses recorded, and its `tape-lost`
# summed: a run whose tape lost bytes did not time the recorder as it
# ships, so a reading within its bar is not a pass there.
#
# The recorder runs in the shell and a reading is judged; a run made before
# it said so on its first lines, and was recorded only. PINS_C_MS gives C
# (the floors' C on this machine) for PERF-08's bar. PINS_DIR is where the
# servers' dirs go (a folder made under it, removed at the end; by default
# the temporary folder), PINS_PORT the first of three loopback ports
# (47411), and PINS_SHORT=1 makes a short check of the runner, not a
# reading: a tenth of the rows, 8 sessions, 10 s timed; for perf11, 8
# links, 2,000 writes a second, read over seconds 2 to 6 of 7. PINS_DIALS,
# if set, goes to each server as FERO_BARE_DIALS (spec/SHELL.md 5.5), so
# `perf/dials/run.sh` can read a dial's values in turn.
#
# PINS_OWN=1 gives the measured server (perf11's server 2, the other pins'
# server 1) the first half of the box's processors alone, and every other
# process the runner starts the rest (`taskset`), for the laptop's
# question of free processors (spec/SHELL.md 5.5, "The laptop's next
# sitting"); each server says the processors it may use.
#
# PINS_METER=1 reads PERF-09's look (spec/SHELL.md 5.5), on `perf09` and
# `perf09-writer`, and PERF-11's on `perf11`: each server runs with its
# meter on (`FERO_BARE_METER=1`); at the moments session 1 (for perf11,
# the watcher) prints its seconds 3 and 13 the runner writes `meter` to
# each server and reads every thread of the three servers, and the `load`
# processes, from /proc (`perf/pins/look.py snap`); after the stop it
# prints each server's two `meter` lines, its split of the window, its
# work a write answered (for perf11, a delivery), and each thread's share. PINS_KEEP, if set, names a
# folder where each server's output and error, session 1's lines and the
# thread readings are copied at each stop, before the run's folder is
# removed (with a number before each name after a pin's first start).
#
# For a kernel thread a group (spec/SHELL.md 2.15, and 5.5, "The look at a
# thread a group: what `perf/` reads, the picks"): PINS_THREADS=one|group
# goes to each server as FERO_BARE_THREADS, and each run checks, at each
# stop, that every `node-<E>-<k>` file in its servers' dirs names that
# setting, or ends FAIL; with no setting given it says what the files name
# (a build whose files name none ran one kernel thread). PINS_THREADS=shared
# runs a fixed set of threads the groups share (spec/SHELL.md 2.15), as
# many as the server picks, or FERO_BARE_CORES when it is set. PINS_BUILD
# names a folder `perf/pins/keep.sh` made: its `bare` runs in place of the
# tree's, with the tree's `load` (not with `tls`). With the meter on, a
# server whose kernel threads print a line each is read thread by thread,
# and the window's writes answered go into the kept folder as `writes`, for
# `look.py split`.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
cd "$root"
pin=${1:-}
case $pin in
perf08 | perf08-load | perf09 | perf09-writer | rt1 | perf11 | tls) ;;
*)
  echo "usage: sh perf/pins/run.sh perf08|perf08-load|perf09|perf09-writer|rt1|perf11|tls" >&2
  exit 2
  ;;
esac
# The recorder runs in the shell (spec/SHELL.md 2.9).
recorder=yes
echo "pin $pin"
judged="judged"
if [ "$recorder" = no ]; then
  echo "before the recorder: recorded, never judged"
  judged="not judged: before the recorder"
fi
short=${PINS_SHORT:-}
[ -n "$short" ] && echo "short: a check of the runner, not a reading"
if commit=$(git rev-parse --short HEAD 2>/dev/null); then
  if dirty=$(git status --porcelain --untracked-files=all -- crates perf/pins Cargo.toml) && [ -z "$dirty" ]; then
    echo "commit $commit"
  else
    echo "commit $commit, with changes not committed"
  fi
fi
echo "toolchain $(rustc --version)"
cargo build -q --release -p io --bins
bin=${CARGO_TARGET_DIR:-$root/target}/release
sbin=$bin/bare
build=${PINS_BUILD:-}
if [ -n "$build" ]; then
  if [ "$pin" = tls ]; then
    echo "FAIL pins: PINS_BUILD does not run tls, whose second half is a build of its own" && exit 2
  fi
  if ! [ -x "$build/bare" ] || ! [ -f "$build/build.txt" ]; then
    echo "FAIL pins: PINS_BUILD names no folder perf/pins/keep.sh made (bare and build.txt)" && exit 2
  fi
  build=$(cd "$build" && pwd)
  sbin=$build/bare
  echo "build: kept, $(head -1 "$build/build.txt"), profile $(sed -n 's/^profile //p' "$build/build.txt" | grep . || echo release); load the tree's"
else
  echo "build: the tree's, profile release"
fi
kthreads=${PINS_THREADS:-}
case $kthreads in
'') unset FERO_BARE_THREADS ;;
one | group | shared) export FERO_BARE_THREADS="$kthreads" && echo "kernel threads: $kthreads, asked" ;;
*) echo "FAIL pins: PINS_THREADS is one, group or shared" && exit 2 ;;
esac
base=${PINS_DIR:-${TMPDIR:-/tmp}}
mkdir -p "$base"
work=$(mktemp -d "$base/pins.XXXXXX")
pids=""
cleanup() {
  for p in $pids; do kill "$p" 2>/dev/null || true; done
  rm -rf "$work"
}
trap cleanup EXIT
trap 'exit 130' INT TERM
port=${PINS_PORT:-47411}
h0=127.0.0.1:$port
h1=127.0.0.1:$((port + 1))
h2=127.0.0.1:$((port + 2))
hosts="$h0,$h1,$h2"
# `load` talks to the first host it is given: server 1.
to1="$h1,$h0,$h2"
echo "started $(date -u +%Y-%m-%dT%H:%M:%SZ), $(nproc) processors, load $(cut -d' ' -f1-3 /proc/loadavg)"
echo "servers: three bare on $hosts, dirs under $base, leaders on server 1"
dials=${PINS_DIALS:-}
[ -n "$dials" ] && echo "dials: $dials"
# The measured server alone on the first half of the processors, all else
# on the rest: this shell first, so whatever it starts takes the rest.
own=${PINS_OWN:-}
measured=1
[ "$pin" = perf11 ] && measured=2
alone=
if [ -n "$own" ]; then
  case $pin in
  rt1 | tls) echo "FAIL pins: PINS_OWN reads perf08, perf08-load, perf09, perf09-writer and perf11" && exit 2 ;;
  esac
  n=$(nproc)
  half=$((n / 2))
  [ "$half" -ge 1 ] || { echo "FAIL pins: PINS_OWN needs two processors" && exit 2; }
  alone=0-$((half - 1))
  taskset -pc "$half-$((n - 1))" $$ >/dev/null
  echo "processors: server $measured alone on $alone, every other process on $half-$((n - 1))"
fi
meter=${PINS_METER:-}
if [ -n "$meter" ]; then
  case $pin in
  perf09 | perf09-writer) meter=1 && echo "meter: on, read at session 1's seconds 3 and 13" ;;
  perf11) meter=1 && echo "meter: on, read at the watcher's seconds 3 and 13" ;;
  *) echo "FAIL pins: PINS_METER reads perf09, perf09-writer and perf11 only" && exit 2 ;;
  esac
fi
keep=${PINS_KEEP:-}
if [ -n "$keep" ]; then
  mkdir -p "$keep"
  keep=$(cd "$keep" && pwd)
fi
stops=0

# Waits up to $3 s for a line of file $1 that starts with $2; $4 names who,
# and $5, if given, is its process, which must stay alive meanwhile.
wait_for() {
  i=0
  until grep -q "^$2" "$1"; do
    i=$((i + 1))
    gone=
    if [ -n "${5:-}" ] && ! kill -0 "$5" 2>/dev/null; then gone=1; fi
    if [ $i -gt $(($3 * 10)) ] || [ -n "$gone" ]; then
      if [ -n "$gone" ]; then echo "FAIL pins: $4 ended before '$2'"; else echo "FAIL pins: no '$2' from $4 in $3 s"; fi
      [ -f "$1" ] && echo "--- $1" && tail -5 "$1"
      for f in "$work"/out* "$work"/err*; do
        [ -f "$f" ] && echo "--- $f" && tail -5 "$f"
      done
      exit 1
    fi
    sleep 0.1
  done
}

# Under TLS ($tlsdir set, the tls pin), the servers read their keys there
# and every `load` dials with `--tls` ($tlsarg).
tlsdir=
tlsarg=

# The three servers, up, both leaders on server 1; each reads its input
# from a pipe the runner holds open (3, 4 and 5). Each start is fresh: new
# dirs, a new store (the `objects` folder beside them, where a resource's id
# is kept), pipes and outputs. With $tape set to `off`, the recorder is off.
tape=
start() {
  rm -rf "$work/objects"
  for i in 0 1 2; do
    rm -rf "$work/s$i" "$work/in$i" "$work/out$i" "$work/err$i"
    mkdir -p "$work/s$i"
    mkfifo "$work/in$i"
    set -- "$sbin"
    if [ -n "$alone" ] && [ $i = $measured ]; then set -- taskset -c "$alone" "$sbin"; fi
    d=$dials
    [ $i = $measured ] && [ -n "${PINS_DIALS_MEASURED:-}" ] && d=$PINS_DIALS_MEASURED
    FERO_BARE_METER=$meter FERO_BARE_DIALS=$d FERO_BARE_TLS=$tlsdir FERO_BARE_TAPE=$tape FERO_BARE_LEAD=1 FERO_BARE_ASKS=1 "$@" "$work/s$i" "$hosts" $i <"$work/in$i" >"$work/out$i" 2>"$work/err$i" &
    eval "bare$i=\$!"
    pids="$pids $!"
  done
  exec 3>"$work/in0" 4>"$work/in1" 5>"$work/in2"
  for i in 0 1 2; do wait_for "$work/out$i" "up " 60 "server $i"; done
  if [ -n "$alone" ]; then
    for i in 0 1 2; do
      eval "p=\$bare$i"
      echo "server $i: processors $(sed -n 's/^Cpus_allowed_list:[[:space:]]*//p' "/proc/$p/status")"
    done
  fi
  wait_for "$work/out1" "lead 0 " 60 "server 1"
  wait_for "$work/out1" "lead 1 " 60 "server 1"
}

# What each server ran (perf/pins/ran.sh); with PINS_THREADS set, a server
# that ran anything else ends the run.
ran_threads() {
  sh "$here/ran.sh" "${kthreads:--}" "$work/s0" "$work/s1" "$work/s2" || exit 1
}

# Stops the three by closing their inputs, and reads each `stopped` line:
# no lock, no wait, and the tape's bytes let go.
stop() {
  exec 3>&- 4>&- 5>&-
  # shellcheck disable=SC2154
  for p in $bare0 $bare1 $bare2; do wait "$p" || true; done
  pids=""
  blocks=0
  lost=0
  for i in 0 1 2; do
    echo "server $i: $(grep '^dials ' "$work/out$i" || echo "dials ?")"
    line=$(grep '^stopped ' "$work/out$i" || echo "stopped ? blocks ? pauses ? tape-lost ?")
    echo "server $i: $line"
    b=$(echo "$line" | sed -n 's/^stopped [a-z?]* blocks \([0-9]*\) .*/\1/p')
    if [ -z "$b" ]; then
      blocks=unread
    elif [ "$blocks" != unread ]; then
      blocks=$((blocks + b))
    fi
    t=$(echo "$line" | sed -n 's/.* tape-lost \([0-9]*\)$/\1/p')
    if [ -z "$t" ]; then
      lost=unread
    elif [ "$lost" != unread ]; then
      lost=$((lost + t))
    fi
  done
  ran_threads
  stops=$((stops + 1))
  if [ -n "$keep" ]; then
    pre=
    if [ $stops -gt 1 ]; then pre="$stops-"; fi
    for f in "$work"/out? "$work"/err? "$work"/l1 "$work"/threads-*; do
      if [ -f "$f" ]; then cp "$f" "$keep/$pre$(basename "$f")"; fi
    done
    echo "kept: each server's output and error, session 1's lines and the thread readings, in $keep"
  fi
  if [ "$lost" = 0 ]; then
    echo "the recorder: tape lost 0 bytes on all three"
  else
    if [ "$lost" = unread ]; then
      echo "the recorder: a server did not say what its tape lost, so a reading within its bar is not a pass"
    else
      echo "the recorder: tape lost $lost bytes, so a reading within its bar is not a pass"
    fi
    [ "$recorder" = yes ] && judged="judged; the tape lost bytes, so within its bar is not a pass"
  fi
  if [ "$blocks" = 0 ]; then
    echo "no lock, no wait: blocks 0 on all three ($judged)"
  else
    echo "no lock, no wait: blocks $blocks ($judged)"
  fi
}

# The fill: one session writes each of $1 rows once, at a window of 256,
# and stops; its time.
fill() {
  t0=$(date +%s)
  "$bin/load" "$to1" 0 256 "$1" 0 0 1 --fill --bytes 100 >"$work/fill" 2>&1
  echo "fill: $1 rows in $(($(date +%s) - t0)) s; $(grep '^answered' "$work/fill")"
}

# Starts the asks' timing on server 1, and waits until it says the count
# has started (spec/SHELL.md 5.5).
time_on() {
  echo time >&4
  wait_for "$work/out1" "timing" 30 "server 1"
}

# Server 1's asks, from its `asks` line: p50, p99 and the longest, in us;
# then the asks refused, which are not timed (their writes go again).
asks() {
  line=$(grep '^asks ' "$work/out1" || true)
  refused=$(sed -n 's/^ask-refused \([0-9]*\)$/\1/p' "$work/out1")
  echo "$line" | awk -v pin="$1" -v refused="${refused:-?}" '
    NF == 5 { printf "%s: %d writes timed at server 1; p50 %.0f us, p99 %.0f us, max %.0f us; %s asks refused, not timed\n", pin, $2, $3 / 1000, $4 / 1000, $5 / 1000, refused; next }
    { printf "%s: no asks line from server 1\n", pin }'
}

# The answered writes a second over seconds $1 to $2, summed over the
# sessions' files $4...: `at <s> answered <n> most <k>` lines. With $3 above
# 0, also says whether a session was held below $3 in flight in any of
# those seconds.
rate() {
  from=$1
  to=$2
  want=$3
  shift 3
  awk -v from="$from" -v to="$to" -v want="$want" '
    FNR == 1 { files++ }
    $1 == "at" && $2 == from { a[FILENAME] = $4 }
    $1 == "at" && $2 == to { b[FILENAME] = $4 }
    want > 0 && $1 == "at" && $2 > from && $2 <= to && $6 < want { held[FILENAME] = 1 }
    END {
      n = 0; read = 0
      for (f in b) if (f in a) { n += b[f] - a[f]; read++ }
      h = 0; for (f in held) h++
      printf "answered %d over seconds %d to %d, %d a second, from %d of %d sessions\n", n, from, to, n / (to - from), read, files
      if (want == 0) exit
      if (h > 0) printf "held: %d sessions below %d in flight in some second; the growth rule applies before a reading is kept\n", h, want
      else printf "held: none; each session reached %d in flight each second\n", want
    }' "$@"
}

# The look's moment $1 (3 or 13): once session 1 (or the file $4, named
# $5) has printed its second $1, `meter` to each server, then every thread
# read. $2 is that file's process, $3 the `load` processes. Never ends the
# run: a moment missed is said, and the split after the stop then says it
# has no split.
look_at() {
  [ -n "$meter" ] || return 0
  i=0
  until grep -q "^at $1 " "${4:-$work/l1}" 2>/dev/null; do
    i=$((i + 1))
    if [ $i -gt 600 ] || ! kill -0 "$2" 2>/dev/null; then
      echo "meter: ${5:-session 1} printed no second $1, so nothing was read there"
      return 0
    fi
    sleep 0.05
  done
  echo meter >&3
  echo meter >&4
  echo meter >&5
  # shellcheck disable=SC2154
  python3 -I "$here/look.py" snap "$work/threads-$1" 0="$bare0" 1="$bare1" 2="$bare2" loads="$3" ||
    echo "meter: the threads were not read at second $1"
}

# The answered writes over seconds $1 to $2, summed over the sessions'
# files $3...
answered() {
  from=$1
  to=$2
  shift 2
  awk -v from="$from" -v to="$to" '
    $1 == "at" && $2 == from { a[FILENAME] = $4 }
    $1 == "at" && $2 == to { b[FILENAME] = $4 }
    END { n = 0; for (f in b) if (f in a) n += b[f] - a[f]; print n }' "$@"
}

# After the stop, with the meter on: each server's two `meter` lines, its
# split of the window (with the busy time a write answered, $1 writes, or
# $1 as `<n>:delivery` for PERF-11's deliveries), and each thread's share.
meter_report() {
  [ -n "$meter" ] || return 0
  if [ -n "$keep" ]; then echo "${1%%:*}" >"$keep/writes"; fi
  for i in 0 1 2; do
    grep '^meter ' "$work/out$i" | sed "s/^/server $i: /" || true
  done
  for i in 0 1 2; do
    if [ -f "$work/threads-3" ] && [ -f "$work/threads-13" ]; then
      python3 -I "$here/look.py" meter "$work/out$i" $i "$1" "$work/threads-3" "$work/threads-13" || echo "meter server $i: not read"
    else
      python3 -I "$here/look.py" meter "$work/out$i" $i "$1" || echo "meter server $i: not read"
    fi
  done
  if [ -f "$work/threads-3" ] && [ -f "$work/threads-13" ]; then
    python3 -I "$here/look.py" threads "$work/threads-3" "$work/threads-13" || echo "threads: not read"
  else
    echo "threads: not read at both moments, so no shares"
  fi
}

rows8=100000
rows9=1000000
sessions=64
secs8=60
links11=64
rate11=20000
secs11=15
from11=3
to11=13
if [ -n "$short" ]; then
  rows8=10000
  rows9=100000
  sessions=8
  secs8=10
  links11=8
  rate11=2000
  secs11=7
  from11=2
  to11=6
fi
# PINS_CREDIT=1 has perf11's watcher pace its links as a client does
# (`load --credit`; spec/SURFACE.md 5.19's lines), and PINS_CREDIT=log has
# each link read the log, paced too (`load --log`; spec/LOG.md's lines);
# both judged as without.
credit11=
case ${PINS_CREDIT:-} in
1) credit11=--credit ;;
log) credit11=--log ;;
esac
# PINS_LINKS and PINS_RATE, if set, replace perf11's links and writes a
# second, and PINS_DIALS_MEASURED the measured server's dials alone, for
# delivery's look (spec/SHELL.md 5.5, PERF-11's round): such a reading is
# recorded, never judged.
if [ -n "${PINS_LINKS:-}${PINS_RATE:-}${PINS_DIALS_MEASURED:-}" ]; then
  links11=${PINS_LINKS:-$links11}
  rate11=${PINS_RATE:-$rate11}
  judged="recorded: $links11 links, $rate11 writes a second"
fi

# PERF-08's frame, once: fresh servers, the fill, 5 s of warm-up, then
# $secs8 s timed; its lines named $1.
perf08_run() {
  start
  t0=$(date +%s)
  "$bin/load" "$to1" $((secs8 + 5)) 1 $rows8 0 0 1 --fill --marks --bytes 100 --draw 1 --every $tlsarg >"$work/load" 2>&1 &
  lp=$!
  pids="$pids $lp"
  wait_for "$work/load" "filled" 600 "load's fill" $lp
  echo "fill: $rows8 rows in $(($(date +%s) - t0)) s, one session at a window of 256"
  sleep 5
  time_on
  echo "timing from $(date -u +%H:%M:%SZ) for $secs8 s"
  wait $lp || echo "the load ended badly"
  echo "load: $(tail -1 "$work/load")"
  stop
  asks "$1"
}

# PERF-11's frame, once: fresh servers, the watcher, then the writer; its
# lines named $1.
perf11_run() {
  name=$1
  start
  hz=$(getconf CLK_TCK)
  # The subscribers first, so their pictures are taken before any write:
  # empty, and every row comes to be in a DELTA.
  # shellcheck disable=SC2154
  "$bin/load" "$h2" $secs11 --watch $links11 --every --cpu "$bare2" --late $from11 $credit11 $tlsarg >"$work/watch" 2>"$work/watch-err" &
  wp=$!
  pids="$pids $wp"
  wait_for "$work/watch" "pictured" 60 "the watcher" $wp
  echo "$links11 links to server 2 pictured; the writer to server 1 at $rate11 a second, $((secs11 + 2)) s"
  "$bin/load" "$to1" $((secs11 + 2)) 256 $rows8 0 $rate11 1 --bytes 100 --draw 1 --every $tlsarg >"$work/l1" 2>&1 &
  lp=$!
  pids="$pids $lp"
  look_at $from11 $wp "$wp,$lp" "$work/watch" "the watcher"
  look_at $to11 $wp "$wp,$lp" "$work/watch" "the watcher"
  broke=0
  wait $wp || broke=1
  wait $lp || echo "the load ended badly"
  echo "watcher: $(tail -1 "$work/watch")"
  [ -s "$work/watch-err" ] && sed 's/^/watcher: /' "$work/watch-err" | head -5
  stop
  flow=$(grep '^flow ' "$work/out2" || true)
  # Recorded beside the ratio, which rises with the writes a batch
  # (spec/SHELL.md 5.5, "The dials").
  answered=$(sed -n 's/^answered \([0-9]*\) .*/\1/p' "$work/l1" | tail -1)
  batches=$(echo "$flow" | awk '{ print $2 }')
  if [ -n "$answered" ] && [ -n "$batches" ] && [ "$batches" -gt 0 ]; then
    echo "$name batches: server 2 built $batches batches for $answered writes answered, $(awk -v w="$answered" -v b="$batches" 'BEGIN { printf "%.2f", w / b }') writes a batch (recorded)"
  else
    echo "$name batches: not read (recorded)"
  fi
  delivered=$(awk -v from=$from11 -v to=$to11 -v hz="$hz" '
    $1 == "at" && $2 == from { d0 = $4; c0 = $8 }
    $1 == "at" && $2 == to { d1 = $4; c1 = $8 }
    END {
      if (d1 == "" || d0 == "" || c1 !~ /^[0-9]+$/ || c0 !~ /^[0-9]+$/ || c1 <= c0) { print "-"; exit }
      printf "%d %d %.3f %d\n", d1 - d0, (d1 - d0) / (to - from), (c1 - c0) / hz, (d1 - d0) / ((c1 - c0) / hz)
    }' "$work/watch")
  wrote=$(awk -v from=$from11 -v to=$to11 '
    $1 == "at" && $2 == from { a = $4 } $1 == "at" && $2 == to { b = $4 }
    END { if (a == "" || b == "") print "-"; else printf "%d\n", (b - a) / (to - from) }' "$work/l1")
  ended=$(sed -n 's/^delivered [0-9]* ended \([0-9]*\) rows [0-9]*$/\1/p' "$work/watch")
  set -- $delivered
  if [ "$1" = - ]; then
    echo "$name: no reading: the watcher's lines at seconds $from11 and $to11 did not read"
  else
    echo "$name: delivered $1 over seconds $from11 to $to11, $2 a second; server 2's CPU $3 s over them; $4 a core-second against 3000000"
  fi
  ratio=${4:-}
  [ "$1" = - ] || meter_report "$1:delivery"
  echo "$name writer: $wrote a second over seconds $from11 to $to11, at most $rate11"
  # How old a delivery is as read, from second $from11 on: what a wait
  # before a frame costs (client DESIGN 2.10, "The wait before a frame").
  age=$(sed -n 's/^age from [0-9]*: //p' "$work/watch" | tail -1)
  echo "$name age: ${age:-unread} (recorded)"
  echo "$name ends: ${ended:-unread}; links broken: $broke"
  echo "$name ${flow:-flow: none from server 2}"
  # Stricter than the frame, never looser: these make a ratio within the
  # bar not a pass (spec/SHELL.md 5.5).
  why=""
  [ "$wrote" = - ] || [ "$wrote" -lt $((rate11 * 95 / 100)) ] && why="$why; the writer under $((rate11 * 95 / 100)) a second"
  [ "${ended:-x}" = 0 ] || why="$why; an END came, or the watcher did not say"
  [ $broke = 0 ] || why="$why; a link broke"
  if [ -z "$flow" ]; then
    why="$why; no flow line from server 2"
  else
    set -- $flow
    [ "$3" -le "$2" ] || why="$why; server 2 built more parts than batches"
  fi
  if [ -z "$ratio" ]; then
    echo "$name: not read$why ($judged)"
  elif [ "$ratio" -lt 3000000 ]; then
    echo "$name: under its bar, a miss$why ($judged)"
  elif [ -n "$why" ]; then
    echo "$name: within its bar, but not a pass$why ($judged)"
  else
    echo "$name: within its bar ($judged)"
  fi
}

case $pin in
perf08)
  perf08_run perf08
  if [ -n "${PINS_C_MS:-}" ]; then
    awk -v c="$PINS_C_MS" -v j="$judged" '
      $1 == "asks" { p99 = $4 / 1e6; bar = c + 0.5
        printf "bar: C %.3f ms + 0.5 ms = %.3f ms; p99 %.3f ms: %s (%s)\n", c, bar, p99, (p99 <= bar ? "within" : "over"), j }' "$work/out1"
  else
    echo "bar: C + 0.5 ms; C not given (PINS_C_MS)"
  fi
  ;;
perf08-load)
  start
  fill $rows8
  i=1
  lps=""
  while [ $i -le $sessions ]; do
    "$bin/load" "$to1" $((secs8 + 5)) 256 $rows8 0 782 1 --bytes 100 --draw $i --every >"$work/l$i" 2>&1 &
    lps="$lps $!"
    pids="$pids $!"
    i=$((i + 1))
  done
  sleep 5
  time_on
  echo "timing from $(date -u +%H:%M:%SZ) for about $secs8 s: $sessions sessions at 782 writes a second each"
  for p in $lps; do wait "$p" || echo "a load ended badly: $p"; done
  stop
  asks perf08-load
  printf 'perf08-load: '
  rate 5 $((secs8 + 5)) 0 "$work"/l*
  ;;
perf09)
  start
  fill $rows9
  i=1
  lps=""
  while [ $i -le $sessions ]; do
    "$bin/load" "$to1" 15 256 $rows9 0 0 1 --bytes 100 --frame 64 --draw $i --every >"$work/l$i" 2>&1 &
    lps="$lps $!"
    pids="$pids $!"
    i=$((i + 1))
  done
  echo "$sessions sessions, 256 in flight each, frames of 64 asks, 15 s"
  # shellcheck disable=SC2086
  first=$(echo $lps | cut -d' ' -f1)
  all=$(echo $lps | tr ' ' ',')
  look_at 3 "$first" "$all"
  look_at 13 "$first" "$all"
  for p in $lps; do wait "$p" || echo "a load ended badly: $p"; done
  stop
  printf 'perf09: '
  rate 3 13 256 "$work"/l*
  awk '$1 == "answered" { n++ } END { printf "sessions ended: %d\n", n }' "$work"/l*
  meter_report "$(answered 3 13 "$work"/l*)"
  ;;
perf09-writer)
  start
  fill $rows9
  "$bin/load" "$to1" 15 4096 $rows9 0 0 1 --bytes 100 --frame 64 --draw 1 --every >"$work/l1" 2>&1 &
  lp=$!
  pids="$pids $lp"
  echo "one session, 4,096 in flight, frames of 64 asks, 15 s"
  look_at 3 $lp $lp
  look_at 13 $lp $lp
  wait $lp || echo "the load ended badly"
  stop
  printf 'perf09-writer: '
  rate 3 13 4096 "$work/l1"
  meter_report "$(answered 3 13 "$work/l1")"
  ;;
rt1)
  # A B A B: the recorder on, off, on, off, each on fresh servers.
  n=0
  for mode in on off on off; do
    n=$((n + 1))
    echo "rt1 run $n: the recorder $mode"
    if [ $mode = off ]; then tape=off; else tape=; fi
    perf08_run "rt1 $mode"
    grep '^asks ' "$work/out1" | sed "s/^/rt1 $mode /" >>"$work/rt1"
  done
  tape=
  awk '
    { n[$2]++; p50[$2] += $5; p99[$2] += $6 }
    END {
      if (n["on"] != 2 || n["off"] != 2) { printf "rt1: %d runs on and %d off read, not 2 each\n", n["on"], n["off"]; exit }
      printf "rt1: the recorder on less off, the mean of two runs each: p50 %+.0f us, p99 %+.0f us (recorded)\n",
        (p50["on"] - p50["off"]) / 2000, (p99["on"] - p99["off"]) / 2000
    }' "$work/rt1"
  ;;
perf11)
  perf11_run perf11
  ;;
tls)
  # The test authority and the servers' one key, for 127.0.0.1, made here
  # and removed with the run's folder; never kept.
  mkdir -p "$work/tls"
  (
    cd "$work/tls"
    openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes -days 2 \
      -subj "/CN=fero test authority" -keyout ca.key -out ca.pem >/dev/null 2>&1
    openssl req -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes \
      -subj "/CN=127.0.0.1" -keyout server.key -out server.csr >/dev/null 2>&1
    printf 'subjectAltName=IP:127.0.0.1\nbasicConstraints=CA:FALSE\n' >ext.txt
    openssl x509 -req -in server.csr -CA ca.pem -CAkey ca.key -CAcreateserial -days 2 \
      -extfile ext.txt -out server.pem >/dev/null 2>&1
  ) || { echo "FAIL pins: openssl could not make the test keys"; exit 1; }
  echo "tls: the plain build first, then the build with tls-timing (target/tls)"
  judged="recorded, advice"
  perf08_run perf08-plain
  perf11_run perf11-plain
  cargo build -q --release -p io --bins --features tls-timing --target-dir "$root/target/tls"
  bin=$root/target/tls/release
  sbin=$bin/bare
  tlsdir=$work/tls
  tlsarg="--tls $work/tls"
  perf08_run perf08-tls
  perf11_run perf11-tls
  echo "tls: recorded, advice (BUILD 3.4); never judged"
  ;;
esac
echo "ended $(date -u +%Y-%m-%dT%H:%M:%SZ), load $(cut -d' ' -f1-3 /proc/loadavg)"

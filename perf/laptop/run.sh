#!/bin/sh
# The laptop's script (spec/SHELL.md 5.5). The owner runs it inside WSL2 (Ubuntu 24.04) on the
# laptop, from a clone of fero on WSL2's own disk; README.md beside it says how, in plain words.
#
#   sh perf/laptop/run.sh setup     the tools, once: one sudo apt-get line, the rest into $SP
#   sh perf/laptop/run.sh part1     the floors, the rivals, then the sheet; a second start goes on
#                                   from the step that stopped
#   sh perf/laptop/run.sh <step>    one step of part 1: env floors redis nats kafka etcd sheet
#   sh perf/laptop/run.sh part2     once part 1 has ended: TEST-01, E-62, PK1 to PK6, the server
#                                   pins, RT1, PERF-11, the rows on the addon, TLS both ways, then
#                                   the sheet; a second start goes on as part1's does
#   sh perf/laptop/run.sh <step>    one step of part 2: test01 e62 pk perf08 perf08-load perf09
#                                   perf09-writer rt1 perf11 p4-real kernel-step line reads tls
#                                   (no-lock is read from the server pins' runs)
#   sh perf/laptop/run.sh disk      a recorded look, alone, after part 2: the floors' three-writer
#                                   flush ten times back to back, ten minutes' rest, once more
#   sh perf/laptop/run.sh dials     the dials' runs, alone, after part 2: the link threads and Raft's
#                                   most bytes a Ready hands out, each value in turn, three rounds
#   sh perf/laptop/run.sh cut       the cut round's sitting, alone, after part 2: the pins against
#                                   the commit before the round
#   sh perf/laptop/run.sh designs   the disk round's sitting, alone, after part 2: the designs'
#                                   builds and dials side by side against the base, then the stand-in
#   sh perf/laptop/run.sh meter     PERF-09's look, alone, after part 2: PERF-09 plain and metered in
#                                   turn, its per-writer half metered, then the kernel step again
#   sh perf/laptop/run.sh status    the steps done so far
#
# SP (default ~/fero-laptop) holds the tools, the scratch files and the sheet ($SP/sheet).
# CLOUD=1 names a dry run on a Linux box that is not the laptop: the Windows half of the idle check
# is skipped, and the sheet says on every page that its numbers are not the laptop's.
# SHEET_TO names a folder (a Windows one under /mnt/c is fine) that the packed sheet is copied to.
set -eu
LAP=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$LAP/../.." && pwd)
cd "$ROOT"     # cargo finds the repo's pinned toolchain from here
SP=${SP:-$HOME/fero-laptop}
OUT=$SP/sheet
CLOUD=${CLOUD:-0}
NODE_V=22.24.0
NODE_SHA=d97f6cf3dcda8aac8401ffc168b0e6b6debb387a10816752e40e4bc88de33fa2
RUSTUP_V=1.29.4
RUSTUP_SHA=dd881cd289f588cae10e098b675fe77e2dc66cba7246a2ef2381f33a0f363c13
GO_V=go1.24.7
# data at the pin fero's TypeScript is tested against, for the world (part 2): read from tools/data.mjs.
DATA_PIN=$(sed -n "s/^export const PIN = '\([0-9a-f]\{40\}\)'.*/\1/p" "$ROOT/tools/data.mjs")
MEMTIER_SHA=d8d87a6d0d7ba70b81aa2adc549d2af63f315be46ac71853dcb72818c7e94262
RTT_PORT=27411
LAP_OUT=$OUT
export SP CLOUD LAP_OUT

say() { printf '== %s\n' "$*" >&2; }
die() { printf 'stop: %s\n' "$*" >&2; exit 1; }

# The place and the system: WSL2's own disk, Ubuntu 24.04, Windows reachable (5.5, "Where").
where_ok() {
  case "$SP$ROOT" in *[[:space:]]*) die "a folder name with a space ($SP, $ROOT): use one without" ;; esac
  case "$SP" in /mnt/*) die "SP is under /mnt ($SP): it must sit on WSL2's own disk, such as ~/fero-laptop" ;; esac
  case "$ROOT" in /mnt/*) die "this clone is under /mnt ($ROOT): clone fero inside WSL2's own disk (README.md)" ;; esac
  mkdir -p "$SP"
  [ "$CLOUD" = 1 ] && return 0
  grep -qiE 'microsoft-standard|wsl2' /proc/sys/kernel/osrelease 2> /dev/null ||
    die "this is not WSL2 (WSL1 or plain Linux): run it inside WSL2 on the laptop, or with CLOUD=1 for a dry run elsewhere"
  os=$(. /etc/os-release && echo "$ID $VERSION_ID")
  [ "$os" = "ubuntu 24.04" ] || die "WSL2 runs $os here; part 1 needs Ubuntu 24.04, whose Redis is the rivals' 7.0.15"
  [ "$(findmnt -no FSTYPE --target "$SP")" = ext4 ] || die "SP ($SP) is not on WSL2's own ext4 disk"
}

# Windows reached from WSL2, once paths() has added Windows's own folders.
windows_ok() {
  [ "$CLOUD" = 1 ] && return 0
  command -v typeperf.exe > /dev/null && command -v powershell.exe > /dev/null ||
    die "typeperf.exe or powershell.exe cannot be found: WSL2's Windows interop is off (README.md)"
}

# The tools setup put in $SP come first on the path; Windows's own folder last.
paths() {
  RUSTUP_HOME=$SP/opt/rustup CARGO_HOME=$SP/opt/cargo GOPATH=$SP/opt/gopath GOTOOLCHAIN=$GO_V+auto GOFLAGS=-modcacherw
  PATH=$SP/opt/node/bin:$CARGO_HOME/bin:$PATH:/mnt/c/Windows/System32:/mnt/c/Windows/System32/WindowsPowerShell/v1.0
  if [ -f "$SP/opt/goroot" ]; then PATH=$(cat "$SP/opt/goroot")/bin:$PATH; fi
  export RUSTUP_HOME CARGO_HOME GOPATH GOTOOLCHAIN GOFLAGS PATH
}

setup() {
  where_ok
  mkdir -p "$SP/opt" "$SP/dl"
  paths
  windows_ok
  SUDO=sudo
  [ "$(id -u)" = 0 ] && SUDO=
  say "Ubuntu's own packages (sudo may ask for your password, once)"
  $SUDO apt-get update -qq
  $SUDO env DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends \
    fio redis-server redis-tools openjdk-21-jdk-headless golang-go python3 build-essential \
    libevent-dev libssl-dev zlib1g git curl ca-certificates xz-utils procps > /dev/null
  say "the Redis service the package started: stopped and turned off, so no Redis runs outside a run"
  $SUDO systemctl disable --now redis-server > /dev/null 2>&1 || $SUDO service redis-server stop > /dev/null 2>&1 || true
  pkill -x redis-server 2> /dev/null || true

  say "Node.js $NODE_V into $SP/opt/node"
  if [ ! -x "$SP/opt/node/bin/node" ]; then
    f=node-v$NODE_V-linux-x64.tar.xz
    curl -sSfL --retry 3 -o "$SP/dl/$f" "https://nodejs.org/dist/v$NODE_V/$f"
    echo "$NODE_SHA  $SP/dl/$f" | sha256sum -c --quiet -
    mkdir -p "$SP/opt/node" && tar -xJf "$SP/dl/$f" -C "$SP/opt/node" --strip-components=1
  fi

  say "Rust: rustup $RUSTUP_V into $SP/opt, then the repo's pinned toolchain"
  if [ ! -x "$CARGO_HOME/bin/rustup" ]; then
    curl -sSfL --retry 3 -o "$SP/dl/rustup-init" \
      "https://static.rust-lang.org/rustup/archive/$RUSTUP_V/x86_64-unknown-linux-gnu/rustup-init"
    echo "$RUSTUP_SHA  $SP/dl/rustup-init" | sha256sum -c --quiet -
    chmod +x "$SP/dl/rustup-init"
    "$SP/dl/rustup-init" -y -q --no-modify-path --default-toolchain none --profile minimal > /dev/null
  fi
  (cd "$ROOT" && rustup -q toolchain install > /dev/null && rustc --version)

  say "Go $GO_V, by Go's own toolchain download (checked by its checksum database)"
  go version
  go env GOROOT > "$SP/opt/goroot"
  paths
  [ "$(go env GOVERSION)" = "$GO_V" ] || die "Go is $(go env GOVERSION), not $GO_V"

  say "the rivals' tools, by the design branch's tools-fetch.sh (each download checked)"
  bash "$LAP/rivals/tools-fetch.sh" etcd nats natscli kafka etcdbench memtier-layer
  mkdir -p "$SP/opt/memtier/bin"
  cp "$SP/dl/memtier-image/root/usr/local/bin/memtier_benchmark" "$SP/opt/memtier/bin/memtier_benchmark"
  echo "$MEMTIER_SHA  $SP/opt/memtier/bin/memtier_benchmark" | sha256sum -c --quiet -
  "$SP/opt/memtier/bin/memtier_benchmark" --version > /dev/null 2>&1 ||
    die "memtier does not start: $(ldd "$SP/opt/memtier/bin/memtier_benchmark" | grep 'not found' | tr '\n' ' ')"

  say "data at tools/data.mjs's pin, for the world and the addon rows"
  data_pin
  date -Is > "$SP/opt/setup-done"
  echo "ok setup: the tools are in $SP/opt; next, sh perf/laptop/run.sh part1"
}

# data at tools/data.mjs's pin, linked for the world and the addon rows (part 2).
data_pin() {
  [ -n "$DATA_PIN" ] || die "no pin in tools/data.mjs"
  # Its own name: a step's folder is in `d`, which this must not move.
  dp=$SP/data-pin
  [ -d "$dp" ] || git clone -q https://github.com/pemrouz/data "$dp"
  if [ "$(git -C "$dp" rev-parse HEAD)" != "$DATA_PIN" ]; then
    git -C "$dp" cat-file -e "$DATA_PIN^{commit}" 2> /dev/null || git -C "$dp" fetch -q origin
    git -C "$dp" checkout -q --detach "$DATA_PIN"
  fi
  DATA_DIR=$SP/data-pin node "$ROOT/tools/data.mjs" >&2
}

ready() {
  where_ok
  [ -f "$SP/opt/setup-done" ] || die "the tools are not set up: run sh perf/laptop/run.sh setup first"
  paths
  windows_ok
  mkdir -p "$OUT/done"
  trap cleanup EXIT
  trap 'exit 130' INT TERM
}

marked() { [ -f "$OUT/done/$1" ]; }
mark() { date -Is > "$OUT/done/$1"; }
# The last run's writes and cleared files go to the disk first, or the next run meets them (5.5).
idle() { sync && LAP_STEP=$1 python3 -I "$LAP/idle.py" full; }
log_start() { LAP_STEP=$1 python3 -I "$LAP/idle.py" log-start "$1"; }
log_stop() { LAP_STEP=$1 python3 -I "$LAP/idle.py" log-stop "$1"; }
stopped() { if [ -f "$OUT/stopped" ]; then cat "$OUT/stopped" >&2; exit 75; fi; }
# A logger or a round-trip server left running by a stop or a Ctrl-C is stopped on the way out.
RTT_SRV=
cleanup() {
  [ -z "$RTT_SRV" ] || kill "$RTT_SRV" 2> /dev/null || true
  for f in "$OUT"/wincpu/*.pid; do
    [ -f "$f" ] || continue
    s=${f##*/}
    log_stop "${s%.pid}"
  done
}

# Each start of a part, and of a timed step alone, records where it ran (5.5: CPU, Windows and WSL2 builds, Node.js, Rust, commit).
env_txt() {
  {
    echo "=== $(date -Is)"
    if [ "$CLOUD" = 1 ]; then echo "CLOUD=1: a dry run, not the laptop"; fi
    dirty=clean
    [ -z "$(git -C "$ROOT" status --porcelain --untracked-files=no)" ] || dirty="with changes not committed"
    echo "fero: $(git -C "$ROOT" rev-parse --short HEAD), $dirty"
    echo "data for the world: $(git -C "$SP/data-pin" rev-parse --short HEAD 2> /dev/null || echo none)"
    echo "linux: $(uname -sr); $(. /etc/os-release && echo "$PRETTY_NAME")"
    lscpu | grep -E '^(Model name|CPU\(s\)|Thread\(s\) per core|Core\(s\) per socket)' || true
    free -m | head -2
    if [ "$CLOUD" != 1 ]; then
      (cd /mnt/c && echo "windows: $(cmd.exe /c ver | tr -d '\r' | grep .)")
      echo "windows cpu: $(powershell.exe -NoProfile -Command '(Get-CimInstance Win32_Processor).Name' | tr -d '\r')"
      echo "wsl: $(wsl.exe --version 2> /dev/null | tr -d '\0\r' | grep . | tr '\n' ';')"
      echo "power plan: $(powercfg.exe /getactivescheme | tr -d '\r' | grep .)"
    fi
    echo "node: $(node --version)"
    echo "rust: $(cd "$ROOT" && rustc --version)"
    echo "go: $(go version)"
    echo "java: $(java -version 2>&1 | grep -v '^Picked up' | head -1)"
    echo "fio: $(fio --version)"
    echo "redis: $(redis-server --version)"
    echo "python: $(python3 --version)"
    # Where the scratch folder sits, not its path: the sheet may be kept in the repo.
    case $SP in "$HOME"/*) sp_at="under the Linux home" ;; *) sp_at="not under the Linux home" ;; esac
    echo "SP: $sp_at, on $(findmnt -no SOURCE,FSTYPE --target "$SP")"
    # The clock (5.5, the clock): its source, and whether the distribution's own time service runs.
    echo "clock: $(cat /sys/devices/system/clocksource/clocksource0/current_clocksource 2> /dev/null || echo unknown);" \
      "systemd-timesyncd $(systemctl is-active systemd-timesyncd 2> /dev/null || true)"
  } >> "$OUT/env.txt" 2>&1
  tail -n 26 "$OUT/env.txt" >&2
}

# The floors (5.5 part 1 item 1): all nine runs in one sitting, so a stop starts them over.
floors() {
  marked floors && return 0
  d=$OUT/floors
  rm -rf "$d" "$SP/floors-work"
  mkdir -p "$d/raw" "$SP/floors-work"
  cargo build -q --release --manifest-path "$LAP/floors/rtt/Cargo.toml" --target-dir "$SP/target-rtt"
  rtt=$SP/target-rtt/release/rtt
  log_start floors
  for i in 1 2 3; do
    for job in "fsync-1w-4k --numjobs=1" "fsync-3w-4k --numjobs=3 --group_reporting"; do
      name=${job%% *}
      idle floors
      load=$(cat /proc/loadavg)
      say "floors round $i: $name, 60 s"
      # shellcheck disable=SC2086
      fio --name="$name" --directory="$SP/floors-work" --rw=write --ioengine=sync --size=4G --time_based \
        --output-format=json --percentile_list=50:90:99:99.9:99.99 --runtime=60 --bs=4k --fdatasync=1 \
        ${job#* } > "$d/raw/fio-$name.$i.json"
      rm -f "$SP/floors-work/$name".*
      python3 -I "$LAP/floors/floors.py" fio "$name" "$i" "$d/raw/fio-$name.$i.json" "$load" >> "$d/fio.jsonl"
    done
    idle floors
    say "floors round $i: the loopback round trip, 1 KiB, 10 s"
    "$rtt" server $RTT_PORT &
    RTT_SRV=$!
    python3 -I -c 'import socket,sys,time
for _ in range(100):
    try: socket.create_connection(("127.0.0.1", int(sys.argv[1])), 0.1).close(); break
    except OSError: time.sleep(0.05)' $RTT_PORT
    sleep 0.2
    load=$(cat /proc/loadavg)
    "$rtt" client $RTT_PORT 1024 10 | python3 -I "$LAP/floors/floors.py" rtt "$i" "$load" >> "$d/rtt.jsonl"
    kill "$RTT_SRV" 2> /dev/null || true
    wait "$RTT_SRV" 2> /dev/null || true
    RTT_SRV=
  done
  log_stop floors
  python3 -I "$LAP/floors/floors.py" c "$d" >&2
  rm -rf "$SP/floors-work"
  mark floors
}

# A disk under steady flushing (5.5, "Part 1 as built"): recorded, never a bar; C stays the floors'.
# The floors' fsync-3w-4k ten times back to back with no check between, ten minutes with nothing run,
# then once more after the idle check. Each run's line goes to disk/fio.jsonl, numbered in order.
disk() {
  marked disk && return 0
  d=$OUT/disk
  rm -rf "$d" "$SP/disk-work"
  mkdir -p "$d/raw" "$SP/disk-work"
  idle disk
  stopped
  log_start disk
  for i in 1 2 3 4 5 6 7 8 9 10 11; do
    if [ $i = 11 ]; then
      say "disk: ten minutes with nothing run"
      sleep 600
      idle disk
    fi
    load=$(cat /proc/loadavg)
    say "disk run $i of 11: fsync-3w-4k, 60 s"
    fio --name=fsync-3w-4k --directory="$SP/disk-work" --rw=write --ioengine=sync --size=4G --time_based \
      --output-format=json --percentile_list=50:90:99:99.9:99.99 --runtime=60 --bs=4k --fdatasync=1 \
      --numjobs=3 --group_reporting > "$d/raw/fio-$i.json"
    rm -f "$SP/disk-work"/fsync-3w-4k.*
    python3 -I "$LAP/floors/floors.py" fio fsync-3w-4k "$i" "$d/raw/fio-$i.json" "$load" >> "$d/fio.jsonl"
  done
  log_stop disk
  rm -rf "$SP/disk-work"
  mark disk
}

# The dials' runs (5.5, "The dials"): perf/dials/judge.py's plan, each run a server pin, or P4's
# plain case once on the addon, with its dial's value after the idle check; then the judge's
# readings and verdict a dial. dials <folder> <mark> <dial>...
dials() {
  dd=$1 dm=$2
  shift 2
  mkdir -p "$dd"
  data_pin
  say "the dials: io's binaries and the addon's test build first, untimed"
  cargo build -q --release -p io --bins
  CARGO_TARGET_DIR="$ROOT/target/pins" cargo build -q --release -p node --features pins
  for dial in "$@"; do
    # shellcheck disable=SC2046
    set -- $(python3 -I "$ROOT/perf/dials/judge.py" plan "$dial")
    while [ $# -ge 4 ]; do
      round=$1 value=$2 pin=$3 sw=$4
      shift 4
      run=$dial-$value-$pin-$round
      marked "$dm.$run" && continue
      [ "$sw" != - ] || sw=
      rm -rf "$SP/pins-work" "$SP/addon-work"
      if [ "$pin" = p4-real ]; then
        timed "$dm-$run" "$dd/$run.txt" env ADDON_DIR="$SP/addon-work" ADDON_DIALS="$sw" ADDON_CASES=plain ADDON_RUNS=1 sh "$ROOT/perf/addon/run.sh" p4-real
      else
        timed "$dm-$run" "$dd/$run.txt" env PINS_DIR="$SP/pins-work" PINS_DIALS="$sw" sh "$ROOT/perf/pins/run.sh" "$pin"
      fi
      rm -rf "$SP/pins-work" "$SP/addon-work"
      tail -n 1 "$dd/$run.txt.part" | grep -q '^ended ' || die "the dials' run $run did not end (exit $rc): see $dd/$run.txt.part"
      mv "$dd/$run.txt.part" "$dd/$run.txt"
      mark "$dm.$run"
    done
    python3 -I "$ROOT/perf/dials/judge.py" judge "$dial" "$dd" > "$dd/$dial.txt"
    tail -n 1 "$dd/$dial.txt" >&2
  done
}

# The cut round's sitting (5.5, "What is owed"): the base, the commit before the round's first cut
# that goes to the laptop, and each of the round's steps but the last (STEPS, in order), each built
# once; each series by perf/pins/turns.sh, each run after `run.sh before`, the checks a timed run
# makes. P4's batch line, PERF-08, PERF-09 and PERF-11: the base, each step, then shared threads at
# the tip, the last step, each judged against the one before it (TURNS_CHAIN). Its runs and marks
# are named by the base (cut-<base>/), so an earlier round's do not hold it back.
BASE_AT=5c6475fb
STEPS="8bad00de 2bfafbb6"
sitting() {
  round=cut-$BASE_AT
  sd=$OUT/$round
  mkdir -p "$sd"
  data_pin
  say "the sitting: io's binaries and the addon's test build first, untimed; the base at $BASE_AT once"
  cargo build -q --release -p io --bins
  CARGO_TARGET_DIR="$ROOT/target/pins" cargo build -q --release -p node --features pins
  if ! marked "$round.base"; then
    rm -rf "$SP/base-$BASE_AT"
    sh "$ROOT/perf/pins/keep.sh" "$SP/base-$BASE_AT" "$BASE_AT" >&2 || die "the base at $BASE_AT did not build"
    mark "$round.base"
  fi
  builds=base
  for c in $STEPS; do
    if ! marked "$round.kept-$c"; then
      rm -rf "$SP/kept-$c"
      sh "$ROOT/perf/pins/keep.sh" "$SP/kept-$c" "$c" >&2 || die "the step at $c did not build"
      mark "$round.kept-$c"
    fi
    builds="$builds kept-$c"
  done
  c_ms=$(floor_c)
  SERIES_BASE=$SP/base-$BASE_AT SERIES_KEPT=$SP SERIES_CHAIN=1
  # shellcheck disable=SC2086
  for s in p4-real perf08 perf09 perf11; do series "$s" $builds shared; done
}

# PERF-08's own bar, C + 0.5 ms, from the floors' C.
floor_c() { python3 -I -c 'import json, sys; print(json.load(open(sys.argv[1]))["C_us"] / 1000)' "$OUT/floors/C.json" 2> /dev/null || true; }

# The disk round's sitting (probes/disk/README.md, "The pins"): X, the base, with design C built in
# but off, and Y, X with design A, each built once at its commit; C and C with its refill are X
# with dials, A and C is Y with C's dials (a build's `dials` file, perf/pins/turns.sh). Each series
# by perf/pins/turns.sh, each run after `run.sh before`, each form against the base, side by side:
# PERF-09 with all five forms, then PERF-08, PERF-11 and P4's batch line with the base, C and A.
# Then the stand-in's reading (probes/disk/stand-in), after the same checks. Its runs and marks are
# named by X (designs-<X>/). For a dry run the environment may name other commits and dials. The
# sitting runs from a tree whose stand-in has its `on-top` form (Y's, or v5 once Y is in it).
DESIGNS_X=${DESIGNS_X:-42460e72}
DESIGNS_Y=${DESIGNS_Y:-8f555bb8}
DIALS_C=${DIALS_C:-first=24}
DIALS_REFILL=${DIALS_REFILL:-written=4,first=4}
designs() {
  [ -n "$DESIGNS_X" ] && [ -n "$DESIGNS_Y" ] || die "the designs' commits are not named: DESIGNS_X and DESIGNS_Y in run.sh"
  round=designs-$DESIGNS_X
  sd=$OUT/$round
  bd=$SP/$round
  mkdir -p "$sd" "$bd"
  # With C's dials each server writes 1.5 GiB of segments before it is up, three on one disk: 15 GB,
  # and the stand-in wants 40 GB more at its turn, so a short disk stops the sitting here.
  want=14648437
  if ! marked "$round.stand-in"; then
    want=$((want + 39062500))
    grep -q on-top "$ROOT/probes/disk/stand-in/run.sh" || die "this tree's stand-in has no on-top form: run the sitting from Y's tree"
  fi
  free=$(df -Pk "$SP" | awk 'NR == 2 { print $4 }')
  [ "$free" -ge "$want" ] || die "$SP has $((free / 976562)) GB free, and the designs' runs want $((want / 976562))"
  data_pin
  say "the disk round's sitting: io's binaries and the addon's test build first, untimed; X at $DESIGNS_X and Y at $DESIGNS_Y once"
  cargo build -q --release -p io --bins
  CARGO_TARGET_DIR="$ROOT/target/pins" cargo build -q --release -p node --features pins
  for b in base:$DESIGNS_X kept-a:$DESIGNS_Y; do
    marked "$round.${b%%:*}" && continue
    rm -rf "${bd:?}/${b%%:*}"
    sh "$ROOT/perf/pins/keep.sh" "$bd/${b%%:*}" "${b#*:}" >&2 || die "the build at ${b#*:} did not build"
    mark "$round.${b%%:*}"
  done
  # A build with dials: the build's files linked, and the dials beside them.
  for d in kept-c:base:$DIALS_C kept-refill:base:$DIALS_REFILL kept-ac:kept-a:$DIALS_C; do
    to=$bd/${d%%:*} from=${d#*:}
    rm -rf "$to"
    cp -al "$bd/${from%%:*}" "$to"
    echo "${from#*:}" > "$to/dials"
  done
  c_ms=$(floor_c)
  SERIES_BASE=$bd/base SERIES_KEPT=$bd SERIES_CHAIN=
  series perf09 base kept-c kept-refill kept-a kept-ac
  for s in perf08 perf11 p4-real; do series "$s" base kept-c kept-a; done
  marked "$round.stand-in" && return 0
  rm -rf "$sd/stand-in"
  timed "$round-stand-in" "$sd/stand-in.txt" sh "$ROOT/probes/disk/stand-in/run.sh" "$SP" "$sd/stand-in" on-top
  [ $rc = 0 ] || die "the stand-in stopped (exit $rc): see $sd/stand-in.txt.part"
  mv "$sd/stand-in.txt.part" "$sd/stand-in.txt"
  mark "$round.stand-in"
  tail -n 6 "$sd/stand-in/table.md" >&2
}

# The runs a series made since it started, moved to <folder>.void when the clock stopped it: a step
# on a clock that was off has nothing it wrote read (5.5, "The clock"), and turns.sh would keep a
# run whose file ends with its status. Runs from an earlier start, stopped otherwise, stay.
void_since() {
  find "$1" -maxdepth 1 -name '*.txt' -newer "$2" | while read -r f; do
    mkdir -p "$1.void"
    mv -f "$f" "$1.void/"
    [ ! -d "${f%.txt}" ] || { rm -rf "$1.void/$(basename "${f%.txt}")"; mv "${f%.txt}" "$1.void/"; }
  done
}

# One series of a sitting: series <name> <setting>..., the name a pin or a row on the addon, with
# -meter for a metered form; the turns' reading in <name>/turns.txt. SERIES_BASE names the base's
# build, SERIES_KEPT the folder of the kept ones, SERIES_CHAIN 1 to judge each form against the one
# before it.
series() {
  name=$1
  shift
  marked "$round.$name" && return 0
  pin=${name%-meter}
  kind=
  case $name in *-meter) kind=+meter ;; esac
  forms=
  for f in "$@"; do forms="$forms $f$kind"; done
  case $pin in p4-real) pin=addon:$pin ;; esac
  so=$sd/$name
  # A series stopped after its last run, but before its mark, reads its runs again.
  rm -f "$so/turns.txt"
  mkdir -p "$so"
  touch "$so.from"
  log_start "$round-$name"
  rc=0
  # shellcheck disable=SC2086
  env TURNS_BASE="$SERIES_BASE" TURNS_KEPT="$SERIES_KEPT" TURNS_CHAIN="$SERIES_CHAIN" TURNS_TIMING="sh $LAP/run.sh before $round-$name" PINS_DIR="$SP/pins-work" \
    ADDON_DIR="$SP/addon-work" ADDON_RUNS=1 PINS_C_MS="$c_ms" sh "$ROOT/perf/pins/turns.sh" "$so" "$pin" $forms >> "$so.log" 2>&1 || rc=$?
  log_stop "$round-$name" || rc=$?
  if grep -q '^the clock is off' "$OUT/stopped" 2> /dev/null; then void_since "$so" "$so.from"; fi
  stopped
  [ $rc = 0 ] || die "the series $name stopped (exit $rc): see $so.log"
  mark "$round.$name"
  tail -n 3 "$so/turns.txt" >&2
}

# PERF-09's look on the laptop (5.5, "PERF-09's look on the laptop"): PERF-09 six times, plain and
# with the meter on in turn, plain first; PERF-09's per-writer half three times with the meter on;
# then the rows on the addon's kernel step again, since a picture is built across steps. Each run
# after the idle check; a metered run's servers' output and thread readings kept in its folder.
look() {
  d=$OUT/meter
  mkdir -p "$d"
  say "PERF-09's look: io's binaries built first, untimed"
  cargo build -q --release -p io --bins
  for run in perf09-plain-1 perf09-meter-1 perf09-plain-2 perf09-meter-2 perf09-plain-3 perf09-meter-3 \
    perf09-writer-meter-1 perf09-writer-meter-2 perf09-writer-meter-3; do
    marked "meter.$run" && continue
    case $run in perf09-writer-*) pin=perf09-writer ;; *) pin=perf09 ;; esac
    case $run in *-meter-*) m=1 k=$d/$run ;; *) m= k= ;; esac
    rm -rf "$SP/pins-work" "$d/$run"
    timed "meter-$run" "$d/$run.txt" env PINS_DIR="$SP/pins-work" PINS_METER="$m" PINS_KEEP="$k" sh "$ROOT/perf/pins/run.sh" "$pin"
    rm -rf "$SP/pins-work"
    tail -n 1 "$d/$run.txt.part" | grep -q '^ended ' || die "PERF-09's look's run $run did not end (exit $rc): see $d/$run.txt.part"
    mv "$d/$run.txt.part" "$d/$run.txt"
    mark "meter.$run"
  done
  marked meter.kernel-step && return 0
  data_pin
  say "the kernel step again: the addon's test build first, untimed"
  CARGO_TARGET_DIR="$ROOT/target/pins" cargo build -q --release -p node --features pins
  rm -rf "$SP/addon-work"
  timed "meter-kernel-step" "$d/kernel-step.txt" env ADDON_DIR="$SP/addon-work" sh "$ROOT/perf/addon/run.sh" kernel-step
  rm -rf "$SP/addon-work"
  tail -n 1 "$d/kernel-step.txt.part" | grep -q '^ended ' || die "the kernel step again did not end (exit $rc): see $d/kernel-step.txt.part"
  mv "$d/kernel-step.txt.part" "$d/kernel-step.txt"
  mark meter.kernel-step
}

# Each rival runs alone: no other server of the rivals, and no fero server.
alone() {
  others=$(pgrep -a -x 'redis-server|nats-server|etcd' || true)
  others="$others$(pgrep -a -f 'kafka\.Kafka|server/main\.ts|/bare( |$)|/release/load( |$)|perf/pins/run\.sh|node .*world/run\.ts|kernel-vs-best/run\.sh|release/kernel-vs-best( |$)' || true)"
  [ -z "$others" ] || die "another server or bench is running; stop it and start again:
$others"
}

# The rivals (5.5 part 1 item 3): each experiment's own holds, through its copied run.sh.
rival() {
  name=$1
  shift
  RES=$OUT/rivals/$name
  export RES
  mkdir -p "$RES"
  for h in "$@" table; do
    marked "$name.$h" && continue
    stopped
    [ "$h" = table ] || alone
    log_start "$name-$h"
    say "$name: $h"
    rc=0
    # bash with pipefail: a copied run.sh pipes a hold through grep and tee, which would hide its failure.
    LAP_STEP=$name-$h bash -o pipefail "$LAP/rivals/$name/run.sh" "$h" >> "$RES/run.log" 2>&1 || rc=$?
    log_stop "$name-$h"
    stopped
    [ $rc = 0 ] || die "$name's $h failed (exit $rc): see $RES/run.log"
    mark "$name.$h"
  done
}

# Part 2 (5.5, "Part 2's first pins"): only once part 1 has ended, since part 1 comes first.
part1_ended() {
  for s in floors redis.table nats.table kafka.table etcd.table; do
    marked "$s" || die "part 1 has not ended ($s is not done): run sh perf/laptop/run.sh part1 first"
  done
}

# One timed run: the idle check, alone, the logger, the command; its output kept only whole.
# timed <name> <out file> <command...>; leaves rc set.
timed() {
  name=$1 file=$2
  shift 2
  alone
  idle "$name"
  stopped
  log_start "$name"
  say "$name"
  rc=0
  LAP_STEP=$name "$@" > "$file.part" 2>&1 || rc=$?
  log_stop "$name"
  stopped
}

# TEST-01: solo then base, three runs each with the tapes' digests on and three with --every off,
# then three first worlds each (one seed, a fresh process). Each run is a step of its own mark.
test01() {
  d=$OUT/test01
  mkdir -p "$d"
  data_pin
  if ! marked test01.built; then
    for c in solo base; do
      say "TEST-01: $c's runner built and loaded once, untimed"
      node world/run.ts --config $c --seeds 1..1 > "$d/built-$c.txt" 2>&1 || die "the world's $c runner failed: see $d/built-$c.txt"
    done
    mark test01.built
  fi
  for c in solo base; do
    for form in on off; do
      for n in 1 2 3; do
        r=$c-$form-$n
        marked "test01.$r" && continue
        if [ $form = on ]; then timed "test01-$r" "$d/$r.txt" node world/run.ts --config $c --seeds 1..200
        else timed "test01-$r" "$d/$r.txt" node world/run.ts --config $c --seeds 1..200 --every off; fi
        [ $rc = 0 ] || die "TEST-01's $r run failed (exit $rc): see $d/$r.txt.part"
        mv "$d/$r.txt.part" "$d/$r.txt"
        mark "test01.$r"
      done
    done
    for n in 1 2 3; do
      r=first-$c-$n
      marked "test01.$r" && continue
      timed "test01-$r" "$d/$r.txt" node world/run.ts --config $c --seeds 1..1
      [ $rc = 0 ] || die "TEST-01's $r run failed (exit $rc): see $d/$r.txt.part"
      mv "$d/$r.txt.part" "$d/$r.txt"
      mark "test01.$r"
    done
  done
}

# E-62: one run of the client's bench, whose lines are each the middle round of nine.
e62() {
  marked e62 && return 0
  d=$OUT/e62
  mkdir -p "$d"
  timed e62 "$d/out.txt" node --experimental-strip-types client/bench/version-text.ts
  # FAIL version-text is a reading for the sheet; a run with no verdict is not.
  tail -n 1 "$d/out.txt.part" | grep -qE '^(ok|FAIL) version-text' || die "E-62's bench gave no verdict (exit $rc): see $d/out.txt.part"
  mv "$d/out.txt.part" "$d/out.txt"
  mark e62
}

# PK1 to PK6: six kept runs of perf/kernel-vs-best/run.sh, as built and with link-time
# optimisation in turn, each way in a target folder of its own, built before the idle check.
pk() {
  d=$OUT/pk
  mkdir -p "$d"
  bench=$ROOT/perf/kernel-vs-best
  # Both ways built first, untimed; each run's own build below is then a no-op, there only in case
  # the tree changed between two sittings, and it too runs before the idle check.
  say "PK: both ways built first, untimed"
  (unset CARGO_PROFILE_RELEASE_LTO; CARGO_TARGET_DIR=$SP/target-pk cargo build -q --release --manifest-path "$bench/Cargo.toml")
  (CARGO_TARGET_DIR=$SP/target-pk-lto CARGO_PROFILE_RELEASE_LTO=fat cargo build -q --release --manifest-path "$bench/Cargo.toml")
  for r in built-1 lto-1 built-2 lto-2 built-3 lto-3; do
    marked "pk.$r" && continue
    # As built is the bench's own profile, so no LTO setting at all; the other way is fat LTO.
    unset CARGO_PROFILE_RELEASE_LTO
    case $r in
      built-*) CARGO_TARGET_DIR=$SP/target-pk ;;
      lto-*) CARGO_TARGET_DIR=$SP/target-pk-lto CARGO_PROFILE_RELEASE_LTO=fat && export CARGO_PROFILE_RELEASE_LTO ;;
    esac
    export CARGO_TARGET_DIR
    cargo build -q --release --manifest-path "$bench/Cargo.toml"
    timed "pk-$r" "$d/$r.txt" sh "$bench/run.sh"
    unset CARGO_TARGET_DIR CARGO_PROFILE_RELEASE_LTO
    # A line over its bar is a reading for the sheet; a run that never reached its verdict is not.
    tail -n 1 "$d/$r.txt.part" | grep -qE '^(ok|FAIL) kernel-vs-best' || die "PK's $r run gave no verdict (exit $rc): see $d/$r.txt.part"
    mv "$d/$r.txt.part" "$d/$r.txt"
    mark "pk.$r"
  done
}

# The server pins (5.5, "The server pins"): perf/pins/run.sh, three runs a pin, each after the full
# idle check; io's binaries built first, untimed, so each run's own build is a no-op.
pins() {
  pin=$1
  d=$OUT/pins
  mkdir -p "$d"
  say "the server pins: io's binaries built first, untimed"
  cargo build -q --release -p io --bins
  # TLS both ways also runs a build with the test feature tls-timing, in its own target folder.
  if [ "$pin" = tls ]; then cargo build -q --release -p io --bins --features tls-timing --target-dir "$ROOT/target/tls"; fi
  # Three runs a pin; RT1's one run is A B A B, its own repeat.
  for n in $(seq 1 "${2:-3}"); do
    marked "pins.$pin-$n" && continue
    rm -rf "$SP/pins-work"
    timed "pins-$pin-$n" "$d/$pin-$n.txt" env PINS_DIR="$SP/pins-work" sh "$ROOT/perf/pins/run.sh" "$pin"
    rm -rf "$SP/pins-work"
    tail -n 1 "$d/$pin-$n.txt.part" | grep -q '^ended ' || die "$pin's run $n did not end (exit $rc): see $d/$pin-$n.txt.part"
    mv "$d/$pin-$n.txt.part" "$d/$pin-$n.txt"
    mark "pins.$pin-$n"
  done
}

# The rows on the addon (5.5, "The rows on the addon"): perf/addon/run.sh, one run a row (p4-real
# makes its three runs a case itself), after the idle check; io's binaries and the addon's
# test build (target/pins) first, untimed, so the run's own builds are no-ops.
addon() {
  row=$1
  d=$OUT/addon
  mkdir -p "$d"
  marked "addon.$row" && return 0
  data_pin
  say "the rows on the addon: io's binaries and the addon's test build first, untimed"
  cargo build -q --release -p io --bins
  CARGO_TARGET_DIR="$ROOT/target/pins" cargo build -q --release -p node --features pins
  rm -rf "$SP/addon-work"
  timed "addon-$row" "$d/$row.txt" env ADDON_DIR="$SP/addon-work" sh "$ROOT/perf/addon/run.sh" "$row"
  rm -rf "$SP/addon-work"
  tail -n 1 "$d/$row.txt.part" | grep -q '^ended ' || die "the row $row did not end (exit $rc): see $d/$row.txt.part"
  mv "$d/$row.txt.part" "$d/$row.txt"
  mark "addon.$row"
}

# The table's other rows: each waits on a step of 1b (spec/SHELL.md 6).
waits() { die "$1 is not built yet: it waits on $2 (spec/SHELL.md 5.5, part 2's table; 6)"; }

sheet() {
  python3 -I "$LAP/sheet.py" "$OUT" > "$OUT/sheet.md"
  pack=$SP/sheet-$(date +%Y-%m-%d).tar.gz
  tar -czf "$pack" -C "$SP" sheet
  if [ -n "${SHEET_TO:-}" ]; then mkdir -p "$SHEET_TO" && cp "$pack" "$SHEET_TO/"; fi
  echo "ok sheet: $OUT/sheet.md, packed as $pack${SHEET_TO:+, copied to $SHEET_TO}"
}

step() {
  case $1 in
    env) env_txt ;;
    floors) floors ;;
    redis) rival redis default aof r3 ;;
    nats) rival nats core always default ;;
    kafka) rival kafka build default flush1 ;;
    etcd) rival etcd build put range ops ;;
    sheet) sheet ;;
    test01) test01 ;;
    e62) e62 ;;
    pk) pk ;;
    perf08 | perf08-load | perf09 | perf09-writer) pins "$1" ;;
    perf11) pins perf11 ;;
    p4-real | kernel-step | line | reads) addon "$1" ;;
    no-lock) say "no lock, no wait is read from the server pins' runs (perf08, perf08-load, perf09, perf09-writer): no run of its own" ;;
    rt1) pins rt1 1 ;;
    tls) pins tls ;;
    disk) disk ;;
    dials) dials "$OUT/dials" dials threads ready ;;
    meter) look ;;
    cut) sitting ;;
    designs) designs ;;
    *) die "no step $1" ;;
  esac
}

case "${1:-}" in
  setup) setup ;;
  part1)
    ready
    rm -f "$OUT/stopped"
    for s in env floors redis nats kafka etcd sheet; do step $s; done ;;
  env | floors | redis | nats | kafka | etcd | sheet)
    ready
    rm -f "$OUT/stopped"
    # A timed step started alone records where it ran too, its commit among it.
    case $1 in env | sheet) ;; *) step env ;; esac
    step "$1" ;;
  part2)
    ready
    part1_ended
    rm -f "$OUT/stopped"
    for s in env test01 e62 pk perf08 perf08-load perf09 perf09-writer rt1 perf11 p4-real kernel-step line reads tls sheet; do step $s; done ;;
  test01 | e62 | pk | perf08 | perf08-load | perf09 | perf09-writer | rt1 | perf11 | p4-real | kernel-step | line | reads | tls)
    ready
    part1_ended
    rm -f "$OUT/stopped"
    step env
    step "$1" ;;
  no-lock)
    step "$1" ;;
  disk | dials | meter | cut | designs)
    ready
    rm -f "$OUT/stopped"
    step env
    step "$1" ;;
  before)
    # Before each run of a series (turns.sh's TURNS_TIMING): the work folders cleared, then the
    # checks `timed` makes.
    rm -rf "$SP/pins-work" "$SP/addon-work"
    alone
    idle "$2"
    stopped ;;
  status)
    ls "$OUT/done" 2> /dev/null || echo "nothing done yet" ;;
  *) sed -n '2,25p' "$0"; exit 2 ;;
esac

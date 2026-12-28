#!/bin/sh
# The laptop script's own check (spec/SHELL.md 5.5). Plain sh and Python 3; it runs nothing timed
# and needs no tools from setup. It ends `ok laptop-check`.
#
#   sh perf/laptop/check.sh            check, and fail on any difference
#   sh perf/laptop/check.sh --write    write the design.diff files again (after a deliberate change
#                                      to the rules below, never to hide another change)
#
# 1. Each copied file is its design-branch source (at commit DESIGN_AT) with the allowed changes and
#    no other: the study box's timing lock becomes idle.sh, its build lock nothing, the results folder
#    RES, Kafka's download a second address; E-01's round trip gains its own [workspace] table.
#    The copy must equal the source with those changes made, byte for byte.
# 2. Each design.diff beside the copies is that difference, made again here, and no other file
#    sits beside the copies.
# 3. The idle check's and the floors' self tests, and every shell script parses.
set -eu
LAP=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$LAP/../.." && pwd)
DESIGN_AT=49b5cbfef06c
if ! git -C "$ROOT" cat-file -e "$DESIGN_AT^{commit}" 2> /dev/null; then
  git -C "$ROOT" fetch -q origin design
fi
WRITE=${1:-}
python3 -I - "$ROOT" "$LAP" "$DESIGN_AT" "$WRITE" << 'PY'
import difflib, subprocess, sys
root, lap, at, write = sys.argv[1:5]
E = 'docs/v5-space/experiments/'

def lock(s):
    return s.replace('"$SP/bin/timing"', 'sh "$HERE/../../idle.sh"').replace('"$SP/bin/heavy" ', '')

def res_py(s):
    return s.replace("\nRES = HERE + '/results'\n", "\nRES = os.environ.get('RES', HERE + '/results')\n")

def kafka_py(s):
    s = s.replace("\n    results = HERE + '/results'\n", "\n    results = os.environ.get('RES', HERE + '/results')\n")
    # The timed command's limit, made longer after the laptop's first sitting (5.5, "Part 1 as built").
    return s.replace('bg_ready=None, timeout=300):', 'bg_ready=None, timeout=1200):')

def nats_py(s):
    # As res_py, and the timed command's limit made longer after the laptop's first sitting.
    return res_py(s).replace('text=True, timeout=240)', 'text=True, timeout=1200)')

def kafka_sh(s):
    return lock(s).replace('"$HERE/results', '"${RES:-$HERE/results}')

def fetch(s):
    a = 'https://downloads.apache.org/kafka/4.4.0/kafka_2.13-4.4.0.tgz\n'
    b = ('https://downloads.apache.org/kafka/4.4.0/kafka_2.13-4.4.0.tgz ||\n'
         '      curl -sSfL --retry 3 --max-time 900 -o "$DL/kafka/kafka.tgz" https://archive.apache.org/dist/kafka/4.4.0/kafka_2.13-4.4.0.tgz\n')
    i = s.index('step_kafka()')
    return s[:i] + s[i:].replace(a, b, 1)

def rtt_toml(s):
    return s + ('\n# Not a member of the repo\'s workspace: E-01\'s round trip, copied from the design\n'
                '# branch (docs/v5-space/experiments/E01-floors/rtt/rs/) with only this table added.\n[workspace]\n')

same = lambda s: s
groups = {
    'rivals/redis/design.diff': [('E09a2-redis-memtier/run.sh', 'rivals/redis/run.sh', lock),
                                 ('E09a2-redis-memtier/bench.py', 'rivals/redis/bench.py', res_py),
                                 ('E09a2-redis-memtier/nreq.json', 'rivals/redis/nreq.json', same)],
    'rivals/nats/design.diff': [('E09b-nats/run.sh', 'rivals/nats/run.sh', lock),
                                ('E09b-nats/bench.py', 'rivals/nats/bench.py', nats_py),
                                ('E09b-nats/msgs.json', 'rivals/nats/msgs.json', same)],
    'rivals/kafka/design.diff': [('E09c-kafka/run.sh', 'rivals/kafka/run.sh', kafka_sh),
                                 ('E09c-kafka/kbench.py', 'rivals/kafka/kbench.py', kafka_py),
                                 ('E09c-kafka/counts.json', 'rivals/kafka/counts.json', same),
                                 ('E09c-kafka/e2e/AckProbe.java', 'rivals/kafka/e2e/AckProbe.java', same),
                                 ('E09c-kafka/e2e/E2eConsumer.java', 'rivals/kafka/e2e/E2eConsumer.java', same)],
    'rivals/etcd/design.diff': [('E09e-etcd/run.sh', 'rivals/etcd/run.sh', lock),
                                ('E09e-etcd/bench.py', 'rivals/etcd/bench.py', res_py),
                                ('E09e-etcd/totals.json', 'rivals/etcd/totals.json', same),
                                ('E09e-etcd/lockbench/go.mod', 'rivals/etcd/lockbench/go.mod', same),
                                ('E09e-etcd/lockbench/go.sum', 'rivals/etcd/lockbench/go.sum', same),
                                ('E09e-etcd/lockbench/main.go', 'rivals/etcd/lockbench/main.go', same)],
    'rivals/tools.diff': [('tools-fetch.sh', 'rivals/tools-fetch.sh', fetch),
                          ('tools/src/etcd-benchmark/go.mod', 'rivals/tools/src/etcd-benchmark/go.mod', same),
                          ('tools/src/etcd-benchmark/go.sum', 'rivals/tools/src/etcd-benchmark/go.sum', same),
                          ('tools/src/etcd-benchmark/tools.go', 'rivals/tools/src/etcd-benchmark/tools.go', same)],
    'floors/rtt/design.diff': [('E01-floors/rtt/rs/src/main.rs', 'floors/rtt/src/main.rs', same),
                               ('E01-floors/rtt/rs/Cargo.lock', 'floors/rtt/Cargo.lock', same),
                               ('E01-floors/rtt/rs/Cargo.toml', 'floors/rtt/Cargo.toml', rtt_toml)],
}
bad = []
for dfile, files in groups.items():
    diff = []
    for src, dst, change in files:
        a = subprocess.run(['git', '-C', root, 'show', '%s:%s%s' % (at, E, src)], capture_output=True, text=True, check=True).stdout
        b = open('%s/%s' % (lap, dst)).read()
        if change(a) != b:
            bad.append('%s is not %s%s at %s with only the allowed changes' % (dst, E, src, at))
        diff += difflib.unified_diff(a.splitlines(True), b.splitlines(True), 'design/' + E + src, 'perf/laptop/' + dst)
    text = ''.join(diff)
    path = '%s/%s' % (lap, dfile)
    if write == '--write':
        open(path, 'w').write(text)
    elif open(path).read() != text:
        bad.append('%s is not the difference made again (sh perf/laptop/check.sh --write)' % dfile)
# No file beside the copies but the copies and their diffs (a stray module could change a run).
import os
want = {dst for files in groups.values() for _, dst, _ in files} | set(groups)
for top in ('rivals', 'floors/rtt'):
    for d, dirs, fs in os.walk('%s/%s' % (lap, top)):
        dirs[:] = [x for x in dirs if x not in ('__pycache__', 'target')]
        for f in fs:
            rel = os.path.relpath(os.path.join(d, f), lap)
            if rel not in want:
                bad.append('%s is not one of the copies or their diffs' % rel)
if bad:
    print('\n'.join(bad)); print('FAIL laptop-check'); sys.exit(1)
PY
python3 -I "$LAP/idle.py" selftest
# The idle check's Windows half against stand-ins for typeperf.exe and powershell.exe: samples let
# out in a burst, and none at all, must each stop the check at once (exit 75), never pass it.
fake=$(mktemp -d)
mkdir -p "$fake/burst" "$fake/silent"
for d in burst silent; do printf '#!/bin/sh\necho "Online 1"\n' > "$fake/$d/powershell.exe"; done
printf '#!/bin/sh\nsleep 1\nfor i in 1 2 3 4 5 6 7 8 9 10 11 12 13; do printf "\\"12/17/2026 17:00:05\\",\\"2.0\\"\\r\\n"; done\nsleep 30\n' > "$fake/burst/typeperf.exe"
printf '#!/bin/sh\necho "\\"(PDH-CSV 4.0)\\",\\"x\\""\nsleep 40\n' > "$fake/silent/typeperf.exe"
chmod +x "$fake"/*/*
for d in burst silent; do
  rc=0
  PATH=$fake/$d:$PATH LAP_OUT=$fake/out-$d LAP_STEP=check python3 -I "$LAP/idle.py" full 2> "$fake/$d.err" || rc=$?
  [ $rc = 75 ] && [ -f "$fake/out-$d/stopped" ] || { cat "$fake/$d.err"; echo "FAIL laptop-check: the idle check did not stop on samples that came $d (exit $rc)"; exit 1; }
done
# A step whose clocks went back 3.3 s against the raw counter since its last check, 300 s before,
# as Windows steps them: the next check stops at once with the clock off.
mkdir -p "$fake/out-step/wincpu"
python3 -I - "$fake/out-step/wincpu" << 'PY'
import json, sys, time
c = [time.clock_gettime(k) for k in (time.CLOCK_MONOTONIC_RAW, time.CLOCK_MONOTONIC, time.CLOCK_REALTIME)]
json.dump(c, open(sys.argv[1] + '/check.clock', 'w'))
json.dump([c[0] - 300, c[1] - 296.7, c[2] - 296.7], open(sys.argv[1] + '/check.last', 'w'))
PY
rc=0
CLOUD=1 LAP_OUT=$fake/out-step LAP_STEP=check timeout 20 python3 -I "$LAP/idle.py" full 2> "$fake/step.err" || rc=$?
[ $rc = 75 ] && grep -q '^the clock is off' "$fake/out-step/stopped" || { cat "$fake/step.err"; echo "FAIL laptop-check: a clock stepped back between two checks of a step did not stop the next (exit $rc)"; exit 1; }
rm -rf "$fake"
python3 -I "$LAP/floors/floors.py" selftest
# The sheet's part 2 on a folder made from the bench's kept runs and drain lines written here: the
# PK lines read in their bar's unit, the middle of three, and TEST-01's judged line.
fake=$(mktemp -d)
mkdir -p "$fake/test01" "$fake/pk"
for n in 1 2 3; do
  echo "drain solo: 200 seeds in $((900 + n * 100)) ms, 5.$n ms a seed, p99 4.$n ms, largest 9.$n ms (provisional); a seed: x" > "$fake/test01/solo-on-$n.txt"
  cp "$LAP/../kernel-vs-best/results/b11-$n.txt" "$fake/pk/built-$n.txt"
  cp "$LAP/../kernel-vs-best/results/b11-lto-$n.txt" "$fake/pk/lto-$n.txt"
done
# The server pins: three runs of each in the runner's own lines, and C from part 1's floors.
mkdir -p "$fake/pins" "$fake/floors"
echo '{"C_us": 739.6, "C_plus_half_ms": 1.24}' > "$fake/floors/C.json"
for n in 1 2 3; do
  for pin in perf08 perf08-load perf09 perf09-writer; do
    {
      echo "pin $pin"
      echo "server 0: stopped true blocks 0 pauses 0/0/0/0 tape-lost 0"
      echo "server 1: stopped true blocks $((n - 1)) pauses 0/$n/0/0 tape-lost 0"
      echo "server 2: stopped true blocks 0 pauses 0/0/0/0 tape-lost 0"
      case $pin in
        perf08*) echo "$pin: 5540 writes timed at server 1; p50 59$n us, p99 ${n}128 us, max 1209$n us" ;;
      esac
      case $pin in
        perf08-load) echo "perf08-load: answered 62580 over seconds 5 to 65, 625$n a second, from 64 of 64 sessions" ;;
        perf09) echo "perf09: answered 1933184 over seconds 3 to 13, 19331$n a second, from 64 of 64 sessions"
          echo "held: none; each session reached 256 in flight each second" ;;
        perf09-writer) echo "perf09-writer: answered 1428608 over seconds 3 to 13, 14286$n a second, from 1 of 1 sessions"
          echo "held: 1 sessions below 4096 in flight in some second; the growth rule applies before a reading is kept" ;;
      esac
      echo "ended 2026-12-17T21:00:16Z, load 1.73 0.81 0.67"
    } > "$fake/pins/$pin-$n.txt"
  done
done
python3 -I "$LAP/sheet.py" "$fake" > "$fake/sheet.md"
for want in '| 2 (middle) | 1100 ms | 5.2 ms | 4.2 ms | 9.2 ms |' \
  '| 2 (middle) | 5540 | 0.592 ms | 2.128 ms | 12.092 ms |' \
  'The middle p99 is 2.128 ms against C + 0.5 ms = 1.240 ms: over. **Judged**.' \
  '| 2 (middle) | 5540 | 0.592 ms | 2.128 ms | 12.092 ms | 6252 |' \
  'The middle is 193312 a second against 500000: misses. **Judged**.' \
  'The middle is 142862 a second against 2000000: misses. A session was held below its window' \
  '36 lines, blocks 12 in all. Pauses (journal/links/reader, and the tape writer) recorded: 0/0/0/0, 0/1/0/0, 0/2/0/0, 0/3/0/0. Tape lost: 0 bytes in all. **Judged**.' \
  '200 seeds in 1100 ms against 1,000 ms, misses; p99 4.2 ms against 5 ms, holds' \
  '| PK1 at 1 writer | 2.361 (over), 2.253 (over), 2.252 (over) | 2.253 over |' '| PK8 words minus bytes | 25.5, 21.8, 22.8 | 22.8 holds |' \
  "Part 2's rows that wait"; do
  grep -qF "$want" "$fake/sheet.md" || { echo "FAIL laptop-check: the sheet's part 2 lacks: $want"; exit 1; }
done
# RT1: four runs read in order, and the difference.
{
  echo "pin rt1"
  for m in on off on off; do
    echo "server 1: stopped true blocks 0 pauses 0/0/0/0 tape-lost 0"
    echo "rt1 $m: 5000 writes timed at server 1; p50 6$([ $m = on ] && echo 5 || echo 0)0 us, p99 2000 us, max 9000 us; 0 asks refused, not timed"
  done
  echo "rt1: the recorder on less off, the mean of two runs each: p50 +50 us, p99 +0 us (recorded)"
  echo "ended 2026-12-18T01:00:00Z, load 1.00 1.00 1.00"
} > "$fake/pins/rt1-1.txt"
python3 -I "$LAP/sheet.py" "$fake" > "$fake/sheet.md"
for want in '| 2 | off | 5000 | 0.600 ms | 2.000 ms | 9.000 ms |' \
  'The recorder on less off, the mean of two runs each: p50 +50 us, p99 +0 us. Recorded.' \
  '4 `stopped` lines: blocks 0 in all, tape lost 0 bytes in all.'; do
  grep -qF "$want" "$fake/sheet.md" || { echo "FAIL laptop-check: the sheet's RT1 lacks: $want"; exit 1; }
done
grep -q '^| RT1 |' "$fake/sheet.md" && { echo "FAIL laptop-check: RT1 is still among the rows that wait"; exit 1; }
# PERF-11: three runs in the runner's own lines, the middle by the ratio; a run that is not a pass
# says why, and a middle within its bar whose run is not a pass does not hold.
for n in 1 2 3; do
  {
    echo "pin perf11"
    echo "server 2: stopped true blocks 0 pauses 0/0/0/0 tape-lost 0"
    echo "perf11: delivered 1280083$n over seconds 3 to 13, 128008$n a second; server 2's CPU 0.4${n}0 s over them; 320${n}000 a core-second against 3000000"
    echo "perf11 writer: 1999$n a second over seconds 3 to 13, at most 20000"
    echo "perf11 ends: 0; links broken: 0"
    if [ $n = 2 ]; then echo "perf11 flow: none from server 2"; else echo "perf11 flow 4000$n 4000$n 0"; fi
    if [ $n = 2 ]; then echo "perf11: within its bar, but not a pass; no flow line from server 2 (judged)"; else echo "perf11: within its bar (judged)"; fi
    echo "ended 2026-12-18T19:00:00Z, load 1.00 1.00 1.00"
  } > "$fake/pins/perf11-$n.txt"
done
python3 -I "$LAP/sheet.py" "$fake" > "$fake/sheet.md"
for want in '| 2 (middle) | 1280082 | 0.420 s | 3202000 | 19992 | 0 | 0 | - | - | within its bar, but not a pass; no flow line from server 2 (judged) |' \
  '| 3 | 1280083 | 0.430 s | 3203000 | 19993 | 0 | 0 | 40003 | 40003 | within its bar (judged) |' \
  'The middle is 3202000 a core-second against 3,000,000, within its bar, but its run is not a pass: within its bar, but not a pass; no flow line from server 2 (judged). **Judged**.'; do
  grep -qF "$want" "$fake/sheet.md" || { echo "FAIL laptop-check: the sheet's PERF-11 lacks: $want"; exit 1; }
done
grep -q '^| PERF-11 |' "$fake/sheet.md" && { echo "FAIL laptop-check: PERF-11 is still among the rows that wait"; exit 1; }
sed 's/^perf11: within its bar, but not a pass; no flow line from server 2 (judged)$/perf11: within its bar (judged)/' "$fake/pins/perf11-2.txt" > "$fake/x" && mv "$fake/x" "$fake/pins/perf11-2.txt"
python3 -I "$LAP/sheet.py" "$fake" > "$fake/sheet.md"
grep -qF 'The middle is 3202000 a core-second against 3,000,000: holds. **Judged**.' "$fake/sheet.md" || { echo "FAIL laptop-check: the sheet's PERF-11 middle does not hold"; exit 1; }
# The rows on the addon: each row's reading lines reach the sheet, and none is among the rows
# that wait.
mkdir -p "$fake/addon"
{
  echo "row p4-real"
  echo "p4-real plain run 1: the window a changed row 15757 ns"
  echo "p4-real plain run 1: windows 8176 of 8176 steps; window p50 0.0425 p99 0.9765 max 3.7915 ms"
  echo "p4-real plain: p99 with the wake 0.2570 ms, within 0.3 ms (judged)"
  echo "ended 2026-12-18T19:00:00Z, load 1.00 1.00 1.00"
} > "$fake/addon/p4-real.txt"
{
  echo "row reads"
  echo "reads: 100000 drawn rows of 1000000, each read once, ns a read: find (form 1) 6051, by number (form 2) 4460, through data over the backing 5201, data's own read of a plain source 120; missing 0"
  echo "ended 2026-12-18T19:00:00Z, load 1.00 1.00 1.00"
} > "$fake/addon/reads.txt"
python3 -I "$LAP/sheet.py" "$fake" > "$fake/sheet.md"
for want in 'p4-real plain: p99 with the wake 0.2570 ms, within 0.3 ms (judged)' \
  'p4-real plain run 1: the window a changed row 15757 ns' \
  "reads: 100000 drawn rows of 1000000, each read once, ns a read: find (form 1) 6051" \
  '### The line, counted'; do
  grep -qF "$want" "$fake/sheet.md" || { echo "FAIL laptop-check: the sheet's rows on the addon lack: $want"; exit 1; }
done
grep -qF 'p4-real plain run 1: windows 8176' "$fake/sheet.md" && { echo "FAIL laptop-check: the sheet shows a run's window line, which the pooled lines read"; exit 1; }
for w in "P4's batch line" 'The kernel step at p99' 'The line, counted' 'Reads'; do
  grep -q "^| $w" "$fake/sheet.md" && { echo "FAIL laptop-check: $w is still among the rows that wait"; exit 1; }
done
# TLS both ways: each run's plain and TLS readings side by side, and no longer among the rows
# that wait.
for n in 1 2 3; do
  {
    echo "pin tls"
    echo "perf08-plain: 6000$n writes timed at server 1; p50 41$n us, p99 98$n us, max 2000 us; 0 asks refused, not timed"
    echo "perf11-plain: delivered 1280083$n over seconds 3 to 13, 128008$n a second; server 2's CPU 0.4${n}0 s over them; 320${n}000 a core-second against 3000000"
    echo "perf11-plain: within its bar (recorded, advice)"
    echo "perf08-tls: 6000$n writes timed at server 1; p50 45$n us, p99 99$n us, max 2100 us; 0 asks refused, not timed"
    echo "perf11-tls: delivered 1280083$n over seconds 3 to 13, 128008$n a second; server 2's CPU 0.5${n}0 s over them; 250${n}000 a core-second against 3000000"
    echo "perf11-tls: under its bar, a miss (recorded, advice)"
    echo "tls: recorded, advice (BUILD 3.4); never judged"
    echo "ended 2026-12-18T19:00:00Z, load 1.00 1.00 1.00"
  } > "$fake/pins/tls-$n.txt"
done
python3 -I "$LAP/sheet.py" "$fake" > "$fake/sheet.md"
for want in '## TLS both ways (part 2)' '| 2 | 0.412 ms | 0.452 ms | 0.982 ms | 0.992 ms | 3202000 | 2502000 |' \
  '- run 3, perf11-tls: under its bar, a miss (recorded, advice)'; do
  grep -qF -- "$want" "$fake/sheet.md" || { echo "FAIL laptop-check: the sheet's TLS both ways lacks: $want"; exit 1; }
done
grep -q '^| TLS both ways |' "$fake/sheet.md" && { echo "FAIL laptop-check: TLS both ways is still among the rows that wait"; exit 1; }
# A run whose tape lost bytes passes nothing; a run before the recorder judges nothing.
sed 's/^server 1: \(.*\) tape-lost 0$/server 1: \1 tape-lost 4096/' "$fake/pins/perf09-3.txt" > "$fake/x" && mv "$fake/x" "$fake/pins/perf09-3.txt"
python3 -I "$LAP/sheet.py" "$fake" > "$fake/sheet.md"
for want in 'misses. **Judged**; but the tape lost bytes, or a server did not say, in 1 run, so a reading within its bar is not a pass.' \
  'Tape lost: 4096 bytes in all.'; do
  grep -qF "$want" "$fake/sheet.md" || { echo "FAIL laptop-check: the sheet with tape lost lacks: $want"; exit 1; }
done
sed '1a before the recorder: recorded, never judged' "$fake/pins/perf08-1.txt" > "$fake/x" && mv "$fake/x" "$fake/pins/perf08-1.txt"
python3 -I "$LAP/sheet.py" "$fake" > "$fake/sheet.md"
grep -qF 'over. Not judged: before the recorder (H7).' "$fake/sheet.md" || { echo "FAIL laptop-check: the sheet judged a run before the recorder"; exit 1; }
# The dials: the judge reads each run of its plan, and the sheet prints its verdict; one value
# above the code's in every run moves it, and a run with a block voids the reading.
mkdir -p "$fake/dials"
python3 -I "$ROOT/perf/dials/judge.py" plan ready > "$fake/plan"
while read -r r v p _; do
  case $v in code) t=65536 rate=2001$r ;; 16384) t=$v rate=2000$r ;; *) t=$v rate=3000$r ;; esac
  {
    echo "pin $p"
    for i in 0 1 2; do
      echo "server $i: dials threads 2 ready $t"
      echo "server $i: stopped true blocks 0 pauses 0/0/0/0 tape-lost 0"
    done
    echo "$p: answered 9 over seconds 3 to 13, $rate a second, from 64 of 64 sessions"
    echo "held: none; each session reached 256 in flight each second"
    echo "sessions ended: 64"
    echo "ended 2026-12-20T19:00:00Z, load 1.00 1.00 1.00"
  } > "$fake/dials/ready-$v-$p-$r.txt"
done < "$fake/plan"
python3 -I "$ROOT/perf/dials/judge.py" judge ready "$fake/dials" > "$fake/dials/ready.txt"
python3 -I "$LAP/sheet.py" "$fake" > "$fake/sheet.md"
for want in '## The dials, in turn (after part 2)' '  65536 (the code'"'"'s): 20011 20012 20013; median 20012' \
  "ready=16384 does not pass: on no row does each run beat each of the code's" 'verdict: ready moves from 65536 to 1048576'; do
  grep -qF -- "$want" "$fake/sheet.md" || { echo "FAIL laptop-check: the sheet's dials lack: $want"; exit 1; }
done
sed -i 's/^server 2: stopped true blocks 0 /server 2: stopped true blocks 1 /' "$fake/dials/ready-1048576-perf09-2.txt"
python3 -I "$ROOT/perf/dials/judge.py" judge ready "$fake/dials" | grep -qxF 'verdict: ready stays 65536: a void run voids the reading, and no run is made again' ||
  { echo "FAIL laptop-check: the dials' judge took a run with a block"; exit 1; }
# The spin: P4 and PERF-08 lower is better, with the p50 guarded. `none` beats the code on P4 and is
# no worse elsewhere; `long` beats it too, but its P4 p50 is above the code's highest. A server that
# also says its hold and its wait says them at the line's end.
python3 -I "$ROOT/perf/dials/judge.py" plan spin > "$fake/plan"
while read -r r v p _; do
  case $v in code) sw="50 wake 500" q=0.4$r h=0.15 ;; none) sw="0 wake 0" q=0.3$r h=0.15 ;; *) sw="500 wake 500" q=0.2$r h=0.45 ;; esac
  {
    for i in 0 1 2; do
      echo "server $i: dials threads 2 ready 65536 spin $sw hold 16 wait 5000"
      [ "$p" = p4-real ] || echo "server $i: stopped true blocks 0 pauses 0/0/0/0 tape-lost 0"
    done
    case $p in
    p4-real)
      echo "p4-real plain run 1: with the wake counted p50 $h p99 $q max 0.9 ms"
      echo "p4-real plain run 1: stop: yes"
      echo "p4-real plain: p99 with the wake $q ms, over 0.3 ms, a miss (judged)" ;;
    perf08) echo "perf08: 30000 writes timed at server 1; p50 300 us, p99 $((2800 + ${#v} * 10 + r)) us, max 9000 us; 0 asks refused, not timed" ;;
    *)
      echo "perf11: delivered 9 over seconds 3 to 13, 9 a second; server 2's CPU 1.0 s over them; $((1000000 + r + ${#v})) a core-second against 3000000"
      echo "perf11 batches: server 2 built 9000 batches for 140000 writes answered, 15.56 writes a batch (recorded)"
      echo "perf11: under its bar, a miss (judged)" ;;
    esac
    echo "ended 2026-12-23T19:00:00Z, load 1.00 1.00 1.00"
  } > "$fake/dials/spin-$v-$p-$r.txt"
done < "$fake/plan"
python3 -I "$ROOT/perf/dials/judge.py" judge spin "$fake/dials" > "$fake/dials/spin.txt"
for want in 'spin=none passes: each run beats each of the code'"'"'s on p4-real, no worse elsewhere' \
  'spin=long does not pass: its median p50 is above the code'"'"'s highest on p4-real' \
  'verdict: spin moves from spin 50 wake 500 to none (spin 0 wake 0)' \
  '  spin 50 wake 500 (the code'"'"'s): 1000005 1000006 1000007; median 1000006; writes a batch 15.56 15.56 15.56 (recorded)'; do
  grep -qxF -- "$want" "$fake/dials/spin.txt" || { cat "$fake/dials/spin.txt"; echo "FAIL laptop-check: the spin's judge lacks: $want"; exit 1; }
done
# A value that beats the code on one row but is worse on another says which.
for r in 1 2 3; do sed -i 's/ [0-9]* a core-second against / 999990 a core-second against /' "$fake/dials/spin-long-perf11-$r.txt"; done
python3 -I "$ROOT/perf/dials/judge.py" judge spin "$fake/dials" | grep -qxF "spin=long does not pass: each run beats each of the code's on p4-real, but its median is worse than the code's worst on perf11" ||
  { echo "FAIL laptop-check: the spin's judge did not say why long does not pass"; exit 1; }
# The sitting's section: each series' turns as they were written, a series not run said so.
mkdir -p "$fake/cut-0123abcd/perf11"
echo "turns shared against base: middle 1 against the base's worst 2 a core-second, higher is better: worse" > "$fake/cut-0123abcd/perf11/turns.txt"
python3 -I "$LAP/sheet.py" "$fake" > "$fake/sheet.md"
for want in '## The cut round against 0123abcd, the commit before it (after part 2)' '### PERF-11' \
  "turns shared against base: middle 1 against the base's worst 2 a core-second, higher is better: worse" \
  '### PERF-09' '(not run)'; do
  grep -qxF -- "$want" "$fake/sheet.md" || { echo "FAIL laptop-check: the sitting's section lacks: $want"; exit 1; }
done
# The disk round's section: each series' turns, then the stand-in's table, one not run said so.
mkdir -p "$fake/designs-4567cdef/perf09"
echo "turns kept-c against base: middle 3 against the base's worst 2 writes a second, higher is better: not worse" > "$fake/designs-4567cdef/perf09/turns.txt"
python3 -I "$LAP/sheet.py" "$fake" > "$fake/sheet.md"
for want in '## The disk round against 4567cdef, its base (after part 2)' '### PERF-09' \
  "turns kept-c against base: middle 3 against the base's worst 2 writes a second, higher is better: not worse" \
  '### The stand-in' '(not run)'; do
  grep -qxF -- "$want" "$fake/sheet.md" || { echo "FAIL laptop-check: the disk round's section lacks: $want"; exit 1; }
done
# A function named twice in run.sh: the later one wins, silently.
twice=$(sed -n 's/^\([a-z_0-9]*\)() .*/\1/p' "$LAP/run.sh" | sort | uniq -d)
[ -z "$twice" ] || { echo "FAIL laptop-check: run.sh names a function twice: $twice"; exit 1; }
# data_pin runs inside steps that keep their folder in `d`; it must not set it.
sed -n '/^data_pin() {/,/^}/p' "$LAP/run.sh" | grep -qE '^[[:space:]]*d=' &&
  { echo "FAIL laptop-check: data_pin sets d, a step's folder"; exit 1; }
# A series the clock stopped sets aside the runs of that start, a metered run's folder with its
# file, and keeps those of an earlier start; series does so before `stopped` ends the step.
v=$fake/void-series
mkdir -p "$v/s/one-meter-1"
touch -d @1000 "$v/s/base-1.txt"
touch -d @2000 "$v/s.from"
touch -d @3000 "$v/s/one-1.txt" "$v/s/one-meter-1.txt"
eval "$(sed -n '/^void_since() {/,/^}/p' "$LAP/run.sh")"
void_since "$v/s" "$v/s.from"
{ [ -f "$v/s/base-1.txt" ] && [ ! -e "$v/s/one-1.txt" ] && [ ! -e "$v/s/one-meter-1.txt" ] && [ ! -e "$v/s/one-meter-1" ] &&
  [ -f "$v/s.void/one-1.txt" ] && [ -d "$v/s.void/one-meter-1" ]; } ||
  { echo "FAIL laptop-check: a series the clock stopped kept a run of that start, or lost an earlier one"; exit 1; }
sed -n '/^series() {/,/^}/p' "$LAP/run.sh" | sed -n '/log_stop/,/^  stopped$/p' | grep -q "the clock is off.*void_since" ||
  { echo "FAIL laptop-check: series does not set aside its runs when the clock stops it"; exit 1; }
# PERF-09's look: look.py reads two `meter` lines and two thread readings as shares of their
# window, and the sheet shows each run's reading and its split.
mkdir -p "$fake/meter"
python3 -I - "$fake" << 'PY'
import json, sys
f = sys.argv[1]
names = ['mark', 'read', 'sent', 'member', 'client', 'tick', 'line']
rest = ['passes', 'spin_ns', 'parks', 'park_ns', 'frames', 'asks', 'rows', 'entries', 'entry_bytes', 'buffers', 'flush_asks',
        'sent', 'sent_bytes', 'tape', 'applied', 'applying', 'rounds', 'flushes', 'jrows', 'jbytes', 'write_ns', 'flush_ns']
def line(at, v):
    kv = ['%s.%s=%d' % (k, n, v.get('%s.%s' % (k, n), 0)) for k in ('steps', 'step_ns', 'effect_ns') for n in names]
    kv += ['%s=%d' % (k, v.get(k, 0)) for k in rest] + ['applied0=0', 'commit0=0', 'applied1=0', 'commit1=0']
    return 'meter at=%d %s' % (at, ' '.join(kv))
after = {'step_ns.client': 4e9, 'effect_ns.client': 1e9, 'step_ns.mark': 2e9, 'step_ns.member': 1e9, 'spin_ns': 1e8,
         'parks': 100, 'frames': 30000, 'asks': 1920000, 'entries': 60000, 'entry_bytes': 240000000, 'applied': 60000,
         'applying': 15000, 'rounds': 20000, 'flushes': 10000, 'flush_ns': 2e9, 'write_ns': 1e9, 'jbytes': 3e8, 'tape': 5e7}
open(f + '/out1', 'w').write('up\n' + line(10**9, {}) + '\n' + line(11 * 10**9, after) + '\nstopped true\n')
open(f + '/out0', 'w').write('up\n' + line(10**9, {}) + '\nstopped true\n')
snap = lambda at, cpu, k, r, w, l: {'at': at, 'cpu': cpu, 'cpus': 4, 'procs': {
    '1': [{'tid': 7, 'comm': 'fero-kernel', 'cpu_ns': k, 'run_ns': r, 'wait_ns': w}],
    'loads': [{'tid': 9, 'comm': 'load', 'cpu_ns': l, 'run_ns': l, 'wait_ns': 0}]}}
json.dump(snap(0, [100, 0, 100, 800, 0, 0, 0, 0], 0, 0, 0, 0), open(f + '/t3', 'w'))
json.dump(snap(10**10, [400, 0, 200, 1400, 0, 0, 0, 0], 8 * 10**9, 85 * 10**8, 2 * 10**9, 3 * 10**9), open(f + '/t13', 'w'))
PY
python3 -I "$ROOT/perf/pins/look.py" meter "$fake/out1" 1 2000000 "$fake/t3" "$fake/t13" > "$fake/look.txt"
python3 -I "$ROOT/perf/pins/look.py" threads "$fake/t3" "$fake/t13" >> "$fake/look.txt"
python3 -I "$ROOT/perf/pins/look.py" meter "$fake/out0" 0 >> "$fake/look.txt"
for want in 'meter server 1: window 10.00 s; the kernel thread busy 80.0 % (steps 70.0 %, effects 10.0 %), spin 1.0 %, 10 parks a second' \
  'meter server 1: by input, client frames 50.0 %, marks 20.0 %, member frames 10.0 %, the rest 0.0 %' \
  'meter server 1: 192000 asks a second in 3000 client frames; 6000 entries applied a second, 32.0 asks and 4000 bytes an entry; 4.0 entries an applying step' \
  'meter server 1: the journal 2000 rounds and 1000 flushes a second, 200 us a flush, its writes and flushes 30.0 % of the window' \
  'meter server 1: the journal wrote 30.00 MB a second, 29.3 KiB a flush' 'meter server 1: the tape took 5.00 MB a second' \
  "meter server 1: 4.00 us of the kernel thread's busy time a write answered (2000000 answered)" \
  'meter server 1: 4.20 us on a processor less the spin a write answered' \
  'threads: window 10.00 s; the box 40.0 % busy, 4 processors' \
  'threads 1 fero-kernel: a core 80.0 %, on a processor 85.0 %, waiting 20.0 %' 'threads loads: 0.30 cores' \
  'meter server 0: 1 meter lines, not 2: no split'; do
  grep -qxF -- "$want" "$fake/look.txt" || { cat "$fake/look.txt"; echo "FAIL laptop-check: PERF-09's look lacks: $want"; exit 1; }
done
for r in perf09-plain-1 perf09-meter-1; do
  {
    echo "pin perf09"
    for i in 0 1 2; do echo "server $i: stopped true blocks 0 pauses 0/0/0/0 tape-lost 0"; done
    echo "perf09: answered 1900010 over seconds 3 to 13, 19000$((${#r} % 10)) a second, from 64 of 64 sessions"
    echo "held: none; each session reached 256 in flight each second"
    echo "sessions ended: 64"
    [ $r = perf09-meter-1 ] && cat "$fake/look.txt"
    echo "ended 2026-12-21T05:00:00Z, load 1.00 1.00 1.00"
  } > "$fake/meter/$r.txt"
done
python3 -I "$LAP/sheet.py" "$fake" > "$fake/sheet.md"
for want in "## PERF-09's look, on the laptop (after part 2)" \
  '| perf09-plain-1 | off | 190004 | 64 of 64 | none; each session reached 256 in flight each second | 0 | 0 |' \
  '| perf09-meter-1 | on | 190004 | 64 of 64 | none; each session reached 256 in flight each second | 0 | 0 |' \
  '| perf09-plain-2 | | (not run) | | | | |' '### perf09-meter-1' 'threads 1 fero-kernel: a core 80.0 %, on a processor 85.0 %, waiting 20.0 %' \
  '### The kernel step again'; do
  grep -qF -- "$want" "$fake/sheet.md" || { echo "FAIL laptop-check: the sheet's PERF-09 look lacks: $want"; exit 1; }
done
rm -rf "$fake"
# perf/pins's readers of the work split, and its turns.
sh "$ROOT/perf/pins/selftest.sh" | tail -1 | grep -qx 'ok pins selftest' || { echo "FAIL laptop-check: perf/pins/selftest.sh"; exit 1; }
for f in "$LAP"/*.sh "$LAP"/rivals/*/run.sh "$LAP"/rivals/tools-fetch.sh; do
  case $f in *tools-fetch.sh) bash -n "$f" ;; *) sh -n "$f" ;; esac
done
echo "ok laptop-check: the copies are their sources with the allowed changes, the diffs are current, the self tests pass, the sheet reads part 2, the server pins, PERF-11, the rows on the addon, TLS both ways, the dials, PERF-09's look, the cut round's sitting, the disk round's and perf/pins's readers"

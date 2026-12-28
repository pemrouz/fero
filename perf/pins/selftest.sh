#!/bin/sh
# The self-test of perf/pins's readers (spec/SHELL.md 5.5, "Turns of
# builds and thread settings"), on made-up
# readings: a server's `meter` lines and snaps under one kernel thread,
# under a thread a group and under shared threads, `look.py split`'s (a)
# to (c) with each bar met and each missed, `ran.sh`'s check of the
# setting, and `turns.py`'s readings: each form against the base of its
# kind with a void run, P4's buckets pooled, and what is recorded beside.
# Plain sh and python3, nothing built. It ends `ok pins selftest`.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
fake=$(mktemp -d "${TMPDIR:-/tmp}/pins-self.XXXXXX")
trap '[ -n "${KEEP_FAKE:-}" ] || rm -rf "$fake"' EXIT
python3 -I - "$fake" <<'PY'
import json, os, sys
f = sys.argv[1]
names = ['mark', 'read', 'sent', 'member', 'client', 'tick', 'line']
rest = ['passes', 'spin_ns', 'parks', 'park_ns', 'frames', 'asks', 'rows', 'entries', 'entry_bytes', 'buffers', 'flush_asks',
        'sent', 'sent_bytes', 'tape', 'applied', 'applying', 'rounds', 'flushes', 'jrows', 'jbytes', 'write_ns', 'flush_ns']
def line(at, v, head=''):
    kv = ['%s.%s=%d' % (k, n, v.get('%s.%s' % (k, n), 0)) for k in ('steps', 'step_ns', 'effect_ns') for n in names]
    kv += ['%s=%d' % (k, v.get(k, 0)) for k in rest]
    if 'records' in v:
        kv.append('records=%d' % v['records'])
    return 'meter %sat=%d %s' % (head, at, ' '.join(kv))
W = 2000000
def run(folder, threads, records, run_ns, spin=10**8, seats=None):
    """threads: [(k, group)]; one line pair and one snap thread each, on every server."""
    os.makedirs(folder)
    open(folder + '/writes', 'w').write('%d\n' % W)
    for s in '012':
        out = ['up'] + (['seats 1 %d %d' % seats] if seats else [])
        for (k, g), rec in zip(threads, records):
            head = '' if g == 'all' else 'thread=%d group=%s ' % (k, g)
            a = {'records': 0} if rec is not None else {}
            b = {'spin_ns': spin, 'step_ns.client': 2 * 10**9, 'entries': 100, 'asks': 6400, 'tape': 10**7}
            if rec is not None:
                b['records'] = rec
            out += [line(10**9, a, head), line(11 * 10**9, b, head)]
        open('%s/out%s' % (folder, s), 'w').write('\n'.join(out + ['stopped true']) + '\n')
    def snap(at, scale):
        procs = {}
        for s in '012':
            rows = []
            for i, ((k, g), r) in enumerate(zip(threads, run_ns)):
                comm = 'fero-kernel' if g == 'all' else 'fero-kernel-%d' % k
                rows.append({'tid': 100 + i, 'comm': comm, 'cpu_ns': int(r * scale), 'run_ns': int(r * scale), 'wait_ns': 0})
            rows.append({'tid': 90, 'comm': 'fero-link', 'cpu_ns': int(2 * 10**9 * scale), 'run_ns': int(2 * 10**9 * scale), 'wait_ns': int(10**8 * scale)})
            procs[s] = rows
        return {'at': at, 'cpu': [int(100 + 300 * scale), 0, 0, int(800 + 600 * scale), 0, 0, 0, 0], 'cpus': 4, 'procs': procs}
    json.dump(snap(0, 0), open(folder + '/threads-3', 'w'))
    json.dump(snap(10**10, 1), open(folder + '/threads-13', 'w'))
one = [(0, 'all')]
grp = [(0, 'none'), (1, 'ab12:0'), (2, 'ab12:1')]
# one: 8.5 s on a processor less 0.1 s spin = 8.4 s, 4.2 us a write; runs at 4.0 and 4.4 beside it.
for i, r in enumerate([8.1e9, 8.5e9, 8.9e9]):
    run('%s/one-meter-%d' % (f, i + 1), one, [None], [r])
# group, its bars met: the front 0.4 s, the groups 3.0 and 2.8 s of work; 52 % and 48 %.
for i, scale in enumerate([1.0, 1.1, 0.9]):
    run('%s/group-meter-%d' % (f, i + 1), grp, [0, 1040000, 960000], [0.5e9 * scale, 3.1e9 * scale, 2.9e9 * scale])
# group, each bar missed: 70 % and 30 %, the busiest 5.5 s of work (65.5 %), the sum 11.0 s (1.31 times).
for i in range(3):
    run('%s/bad-meter-%d' % (f, i + 1), grp, [0, 1400000, 600000], [3.1e9, 5.6e9, 2.6e9])
# shared: every thread holding a group is `opened`; the seats line names the pin's two, 1 and 2, and
# thread 3 holds none of its records. The work sums 6.3 s with the empty thread's 0.1 s.
shr = [(0, 'none'), (1, 'opened'), (2, 'opened'), (3, 'opened')]
for i in range(3):
    run('%s/shared-meter-%d' % (f, i + 1), shr, [0, 1040000, 960000, 0], [0.5e9, 3.1e9, 2.9e9, 0.2e9], seats=(1, 2))
    run('%s/seatless-meter-%d' % (f, i + 1), shr, [0, 1040000, 960000, 0], [0.5e9, 3.1e9, 2.9e9, 0.2e9])
PY
look=$here/look.py
python3 -I "$look" meter "$fake/group-meter-1/out1" 1 2000000 "$fake/group-meter-1/threads-3" "$fake/group-meter-1/threads-13" >"$fake/m.txt"
python3 -I "$look" meter "$fake/one-meter-2/out1" 1 2000000 "$fake/one-meter-2/threads-3" "$fake/one-meter-2/threads-13" >>"$fake/m.txt"
want() {
  grep -qxF -- "$2" "$fake/$1" || { cat "$fake/$1"; echo "FAIL pins selftest: $1 lacks: $2"; exit 1; }
}
want m.txt 'meter server 1 thread 1 (group ab12:0): window 10.00 s; the kernel thread busy 20.0 % (steps 20.0 %, effects 0.0 %), spin 1.0 %, 0 parks a second'
want m.txt 'meter server 1 thread 1 (group ab12:0): 104000 records applied a second'
want m.txt 'meter server 1 thread 1 (group ab12:0): 1.50 us on a processor less the spin a write answered'
want m.txt 'meter server 1 thread 0 (group none): 0.20 us on a processor less the spin a write answered'
want m.txt "meter server 1: the 3 kernel threads' work summed 3.10 us a write answered; the busiest 1.50 us"
want m.txt 'meter server 1: the tape took 3.00 MB a second'
want m.txt 'meter server 1: 4.20 us on a processor less the spin a write answered'
# PERF-11's look counts deliveries in place of writes answered.
python3 -I "$look" meter "$fake/one-meter-2/out1" 1 2000000:delivery "$fake/one-meter-2/threads-3" "$fake/one-meter-2/threads-13" >"$fake/d.txt"
want d.txt 'meter server 1: 4.20 us on a processor less the spin a delivery'
want d.txt "meter server 1: 1.00 us of the kernel thread's busy time a delivery (2000000 delivered)"
python3 -I "$look" split "$fake"/one-meter-? -- "$fake"/group-meter-? >"$fake/s.txt"
want s.txt "split server 1: one's kernel thread 4.20 us a write (middle of 4.00, 4.20, 4.40)"
want s.txt 'split server 1: (a) holds: group ab12:0 answers 52.0 % (middle of 52.0, 52.0, 52.0); group ab12:1 answers 48.0 % (middle of 48.0, 48.0, 48.0), within 35 to 65 %'
want s.txt "split server 1: (b) holds: the busiest kernel thread 1.50 us a write, 35.7 % of one's, at most 60 % (middle of 1.50, 1.66, 1.34)"
want s.txt "split server 1: (c) holds: the kernel threads summed 3.10 us a write, 0.74 times one's, at most 1.3 (middle of 3.10, 3.42, 2.77)"
want s.txt 'split beside, group: server 1 fero-link: a core 20.0 %, on a processor 20.0 %, waiting 1.0 % (middle of 3)'
want s.txt 'split beside, one: the box 33.3 % busy (middle of 3)'
python3 -I "$look" split "$fake"/one-meter-? -- "$fake"/bad-meter-? >"$fake/b.txt"
want b.txt 'split server 0: (a) misses: group ab12:0 answers 70.0 % (middle of 70.0, 70.0, 70.0); group ab12:1 answers 30.0 % (middle of 30.0, 30.0, 30.0), within 35 to 65 %'
want b.txt "split server 0: (b) misses: the busiest kernel thread 2.75 us a write, 65.5 % of one's, at most 60 % (middle of 2.75, 2.75, 2.75)"
want b.txt "split server 0: (c) misses: the kernel threads summed 5.50 us a write, 1.31 times one's, at most 1.3 (middle of 5.50, 5.50, 5.50)"
python3 -I "$look" split "$fake"/one-meter-1 "$fake"/one-meter-2 -- "$fake"/group-meter-? >"$fake/n.txt"
want n.txt 'split server 2: not judged: 2 of 3 runs of one and 3 of 3 of group read'
python3 -I "$look" split "$fake"/group-meter-? -- "$fake"/group-meter-? >"$fake/w.txt"
want w.txt 'split server 1: left out, group-meter-1: 3 kernel threads in a run of one'
python3 -I "$look" split-shared "$fake"/one-meter-? -- "$fake"/shared-meter-? >"$fake/sh.txt"
want sh.txt 'split: 3 runs of one, 3 of shared'
want sh.txt 'split server 1: (a) holds: thread 1 answers 52.0 % (middle of 52.0, 52.0, 52.0); thread 2 answers 48.0 % (middle of 48.0, 48.0, 48.0), within 35 to 65 %'
want sh.txt "split server 1: (b) holds: the busiest kernel thread 1.50 us a write, 35.7 % of one's, at most 60 % (middle of 1.50, 1.50, 1.50)"
want sh.txt "split server 1: (c) holds: the kernel threads summed 3.15 us a write, 0.75 times one's, at most 1.3 (middle of 3.15, 3.15, 3.15)"
python3 -I "$look" split-shared "$fake"/one-meter-? -- "$fake"/seatless-meter-? >"$fake/sl.txt"
want sl.txt 'split server 1: left out, seatless-meter-1: not two group threads with records'
# ran.sh: what each server ran, from its node files.
mkdir -p "$fake/r/a" "$fake/r/b/life" "$fake/r/c"
echo 'fero-node 2 seed=1 first=1' >"$fake/r/a/node-1"
echo 'fero-node 3 seed=1 first=1 held=0 thread=1 group=ab12:0 threads=group' >"$fake/r/b/life/node-1-1"
echo 'fero-node 3 seed=1 first=1 held=0 thread=0 group=none threads=group' >"$fake/r/c/node-1-0"
sh "$here/ran.sh" - "$fake/r/a" "$fake/r/b" "$fake/r/c" >"$fake/ran.txt"
want ran.txt 'server 0: kernel threads: one (its node files name none)'
want ran.txt 'server 1: kernel threads: group'
sh "$here/ran.sh" group "$fake/r/b" "$fake/r/c" >"$fake/ran2.txt"
want ran2.txt 'server 1: kernel threads: group'
if sh "$here/ran.sh" group "$fake/r/b" "$fake/r/a" >"$fake/ran3.txt"; then
  echo "FAIL pins selftest: ran.sh passed a server that ran no setting"
  exit 1
fi
want ran3.txt "FAIL pins: server 1's node files name 'unnamed', not group, so this is no reading"
# The shared setting (spec/SHARED.md): its files name it, and a run that
# asked for a thread a group does not pass on them.
mkdir -p "$fake/r/d"
echo 'fero-node 3 seed=1 first=1 held=0 thread=1 group=opened threads=shared cores=4' >"$fake/r/d/node-1-1"
sh "$here/ran.sh" shared "$fake/r/d" >"$fake/ran4.txt"
want ran4.txt 'server 0: kernel threads: shared'
if sh "$here/ran.sh" group "$fake/r/d" >"$fake/ran5.txt"; then
  echo "FAIL pins selftest: ran.sh passed a shared server as one of a thread a group"
  exit 1
fi
want ran5.txt "FAIL pins: server 0's node files name 'shared', not group, so this is no reading"
# turns.py: each form against the base, a void run leaving its form not judged.
mkdir -p "$fake/t"
for form in base one group tree; do
  for r in 1 2 3; do
    case $form:$r in
    base:1) v=250000 ;; base:2) v=260000 ;; base:3) v=255000 ;;
    one:1) v=250000 ;; one:2) v=245000 ;; one:3) v=270000 ;;
    tree:*) v=200000 ;;
    *) v=300000 ;;
    esac
    held='held: none; each session reached 256 in flight each second'
    if [ $form:$r = group:2 ]; then held='held: 3 sessions below 256 in flight in some second; the growth rule applies before a reading is kept'; fi
    printf 'pin perf09\nbuild: the tree%ss\nserver 0: kernel threads: %s\nthe recorder: tape lost 0 bytes on all three\nno lock, no wait: blocks 0 on all three (judged)\nperf09: answered %d over seconds 3 to 13, %d a second, from 64 of 64 sessions\n%s\nstatus 0\n' \
      "'" "$form" $((v * 10)) $v "$held" >"$fake/t/$form-$r.txt"
  done
done
python3 -I "$here/turns.py" "$fake/t" perf09 3 base one group tree >"$fake/turns.txt"
want turns.txt 'turns one: middle 250000 writes a second, of 250000, 245000, 270000'
want turns.txt "turns one against base: middle 250000 against the base's worst 250000 writes a second, higher is better: not worse"
want turns.txt "turns tree against base: middle 200000 against the base's worst 250000 writes a second, higher is better: worse"
want turns.txt 'turns group against base: not judged, a void run (group round 2: a session held)'
want turns.txt "turns group round 2: 300000; build: the tree's; kernel threads group; void: a session held"
# turns.py: a form's dials, as its run said them, in its round's line.
mkdir -p "$fake/d"
for form in base kept-c; do
  for r in 1 2 3; do
    d=
    if [ $form = kept-c ]; then d='dials: first=24
'; fi
    printf 'pin perf09\nbuild: the tree%ss\n%sthe recorder: tape lost 0 bytes on all three\nno lock, no wait: blocks 0 on all three (judged)\nperf09: answered 2500000 over seconds 3 to 13, 250000 a second, from 64 of 64 sessions\nheld: none; each session reached 256 in flight each second\nstatus 0\n' \
      "'" "$d" >"$fake/d/$form-$r.txt"
  done
done
python3 -I "$here/turns.py" "$fake/d" perf09 3 base kept-c >"$fake/dials.txt"
want dials.txt "turns kept-c round 1: 250000; build: the tree's; dials first=24; kernel threads unsaid"
want dials.txt "turns base round 1: 250000; build: the tree's; kernel threads unsaid"
# turns.sh: a build's dials file of more than one line is refused before any run.
mkdir -p "$fake/b"
printf 'first=24\nwritten=4\n' >"$fake/b/dials"
if TURNS_BASE="$fake/b" sh "$here/turns.sh" "$fake/bo" perf09 base >"$fake/badd.txt" 2>&1; then
  echo "FAIL pins selftest: turns.sh ran a build whose dials file has two lines"
  exit 1
fi
want badd.txt "FAIL turns: base's dials file holds one line of dials, name=value,... with no space"
# turns.sh: each round starts one form later than the last, so no form always runs after the same one.
mkdir -p "$fake/o"
for name in one-1 group-1 shared-1 one-2 group-2 shared-2; do
  printf 'pin perf09\nperf09: answered 2500000 over seconds 3 to 13, 250000 a second, from 64 of 64 sessions\nstatus 0\n' >"$fake/o/$name.txt"
done
TURNS_ROUNDS=2 sh "$here/turns.sh" "$fake/o" perf09 one group shared >"$fake/order.txt" 2>&1 || true
got=$(sed -n 's/^turns: \(.*\) ran already$/\1/p' "$fake/order.txt" | tr '\n' ' ')
if [ "$got" != "one-1 group-1 shared-1 group-2 shared-2 one-2 " ]; then
  cat "$fake/order.txt"
  echo "FAIL pins selftest: turns.sh ran its rounds as $got"
  exit 1
fi
# turns.py: a form on half the processors against the base so placed, with the writes a batch beside.
mkdir -p "$fake/o"
for form in base shared base-own shared-own; do
  for r in 1 2 3; do
    case $form in base) v=1100000 ;; shared) v=1000000 ;; base-own) v=1200000 ;; *) v=$((1190000 + r * 10000)) ;; esac
    { printf 'pin perf11\nbuild: the tree%ss\nthe recorder: tape lost 0 bytes on all three\n' "'"
      case $form in *-own) printf 'server 2: processors 0-5\n' ;; esac
      printf 'perf11: delivered %d deliveries over seconds 3 to 13; %d a core-second against 3000000\n' $((v * 10)) $v
      printf 'perf11 batches: server 2 built 9000 batches for 140000 writes answered, 15.56 writes a batch (recorded)\nstatus 0\n'
    } >"$fake/o/$form-$r.txt"
  done
done
python3 -I "$here/turns.py" "$fake/o" perf11 3 base shared base+own shared+own >"$fake/own.txt"
want own.txt "turns shared against base: middle 1000000 against the base's worst 1100000 a core-second, higher is better: worse"
want own.txt "turns shared+own against base+own: middle 1210000 against the base's worst 1200000 a core-second, higher is better: not worse"
want own.txt "turns shared+own round 1: 1200000 (beside: 15.56); build: the tree's; kernel threads unsaid; processors server 2 0-5"
# turns.py: P4's buckets pooled over a form's runs, against its bar.
mkdir -p "$fake/p"
for form in base shared; do
  for r in 1 2 3; do
    case $form in base) b='100:99 700:1' ;; *) b='100:98 700:2' ;; esac
    case $form in base) p50=0.04$r ;; *) p50=0.0505 ;; esac
    printf 'row p4-real\np4-real plain run 1: with the wake counted p50 %s p99 0.0505 max 0.3505 ms\np4-real plain run 1: wake-buckets %s\np4-real plain run 1: stop: yes\nstatus 0\n' "$p50" "$b" >"$fake/p/$form-$r.txt"
  done
done
python3 -I "$here/turns.py" "$fake/p" addon:p4-real 3 base shared >"$fake/p4.txt"
want p4.txt 'turns base plain: the wake counted, pooled over 3 runs: p99 0.0505 ms, within 0.3 ms'
want p4.txt 'turns shared plain: the wake counted, pooled over 3 runs: p99 0.3505 ms, over 0.3 ms, a miss'
want p4.txt "turns shared plain against base: middle 0.0505 against the base's worst 0.0505 ms, p99 with the wake, lower is better: not worse"
want p4.txt "turns shared plain against base, p50: middle 0.0505 against the base's highest 0.043 ms with the wake: higher"
# turns.py: PERF-08's p50 against the base's highest, beside its p99.
mkdir -p "$fake/e"
for r in 1 2 3; do
  printf 'perf08: 9000 writes timed at server 1; p50 90%s us, p99 2000 us\nstatus 0\n' "$r" >"$fake/e/base-$r.txt"
  printf 'perf08: 9000 writes timed at server 1; p50 8%s0 us, p99 1900 us\nstatus 0\n' "$r" >"$fake/e/shared-$r.txt"
done
python3 -I "$here/turns.py" "$fake/e" perf08 3 base shared >"$fake/p8.txt"
want p8.txt "turns shared against base: middle 1900 against the base's worst 2000 us, p99, lower is better: not worse"
want p8.txt "turns shared against base, p50: middle 820 against the base's highest 903 us: no higher"
want p8.txt "turns shared against base: each run beats each of the base's: yes"
want turns.txt "turns one against base: each run beats each of the base's: no"
# turns.py: the time inside takes, with a take's p50 and p99 beside.
mkdir -p "$fake/l"
for form in base shared; do
  for r in 1 2 3; do
    case $form in base) v=2.5 ;; *) v=3.$r ;; esac
    printf 'row line\nline plain run 1: takes 500, 1.250 ms inside them, %s %% of the windows; a take p50 2.0 us p99 6.0 us; 123456 bytes taken\nstatus 0\n' $v >"$fake/l/$form-$r.txt"
  done
done
python3 -I "$here/turns.py" "$fake/l" addon:line 3 base shared >"$fake/line.txt"
want line.txt "turns shared plain against base: middle 3.2 against the base's worst 2.5 % of the windows inside takes, lower is better: worse"
want line.txt "turns base round 1: plain 2.5 (beside: p50 2.0 us p99 6.0 us); build: unsaid; kernel threads unsaid"
echo "ok pins selftest"

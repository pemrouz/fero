"""PERF-09's look, read on any box (spec/SHELL.md 5.5, "PERF-09's look" and "PERF-09's look on the
laptop"): the readings `perf/pins/run.sh` takes when PINS_METER=1.

  python3 -I perf/pins/look.py snap <file> <label>=<pid>[,<pid>]...
      each thread's times now, and the box's
  python3 -I perf/pins/look.py threads <before> <after>
      each thread's share of the window between two snaps
  python3 -I perf/pins/look.py meter <out> <server> [<writes> [<before> <after>]]
      a server's two `meter` lines, as shares of the window between them;
      with the writes answered in the window, its kernel thread's busy
      time a write, and with two snaps, its time on a processor less the
      spin a write (the look's rule 3)

A thread's share of a core is its user and system time over the window;
on a processor and waiting are its `schedstat` times over the window. A
label that is a number is a server, each of its threads named; any other
label (the `load` processes) is given as one sum. The meter's window is
the time between its two lines; the kernel thread's busy time is its
steps' time and their effects', its spin and parks left out.
"""
import json
import os
import sys
import time

INPUTS = ['mark', 'read', 'sent', 'member', 'client', 'tick', 'line']


def snap(path, pairs):
    tick = os.sysconf('SC_CLK_TCK')
    with open('/proc/stat') as f:
        cpu = [int(x) for x in f.readline().split()[1:]]
    procs = {}
    for pair in pairs:
        label, pids = pair.split('=', 1)
        rows = []
        tasks = []
        for pid in (x for x in pids.split(',') if x):
            try:
                tasks += [(pid, t) for t in sorted(os.listdir('/proc/%s/task' % pid), key=int)]
            except OSError:
                pass
        for pid, tid in tasks:
            base = '/proc/%s/task/%s/' % (pid, tid)
            try:
                with open(base + 'stat') as f:
                    stat = f.read()
                with open(base + 'comm') as f:
                    comm = f.read().strip()
                try:
                    with open(base + 'schedstat') as f:
                        run_ns, wait_ns = (int(x) for x in f.read().split()[:2])
                except OSError:
                    run_ns = wait_ns = None
            except OSError:
                continue
            # The name in stat may hold spaces: the fields after it start past its last ')'.
            rest = stat[stat.rindex(')') + 2:].split()
            utime, stime = int(rest[11]), int(rest[12])
            rows.append({'tid': int(tid), 'comm': comm, 'cpu_ns': (utime + stime) * 1_000_000_000 // tick,
                         'run_ns': run_ns, 'wait_ns': wait_ns})
        procs[label] = rows
    with open(path, 'w') as f:
        json.dump({'at': time.monotonic_ns(), 'cpu': cpu, 'cpus': os.cpu_count(), 'procs': procs}, f)


def pct(x, w):
    return '-' if x is None else '%.1f %%' % (100.0 * x / w)


def threads(before, after):
    a = json.load(open(before))
    b = json.load(open(after))
    w = b['at'] - a['at']
    out = []
    if w <= 0:
        return ['threads: no window']
    busy = lambda c: sum(c) - c[3] - (c[4] if len(c) > 4 else 0)
    total = sum(b['cpu']) - sum(a['cpu'])
    box = 100.0 * (busy(b['cpu']) - busy(a['cpu'])) / total if total > 0 else 0.0
    out.append('threads: window %.2f s; the box %.1f %% busy, %d processors' % (w / 1e9, box, b['cpus']))
    for label in sorted(b['procs']):
        before_rows = {r['tid']: r for r in a['procs'].get(label, [])}
        rows = []
        for r in b['procs'][label]:
            p = before_rows.get(r['tid'])
            if p is None:
                continue
            core = r['cpu_ns'] - p['cpu_ns']
            on = None if r['run_ns'] is None or p['run_ns'] is None else r['run_ns'] - p['run_ns']
            wait = None if r['wait_ns'] is None or p['wait_ns'] is None else r['wait_ns'] - p['wait_ns']
            rows.append((core, r['comm'], on, wait))
        rows.sort(key=lambda x: -x[0])
        whole = sum(x[0] for x in rows)
        if not label.isdigit():
            out.append('threads %s: %.2f cores' % (label, whole / w))
            continue
        out.append('threads %s: the process %.2f cores' % (label, whole / w))
        for core, comm, on, wait in rows:
            if core * 100 < w and (wait or 0) * 100 < w:
                continue
            out.append('threads %s %s: a core %s, on a processor %s, waiting %s' % (label, comm, pct(core, w), pct(on, w), pct(wait, w)))
    return out


def kernel_on_ns(before, after, server):
    a = json.load(open(before))
    b = json.load(open(after))
    pick = lambda snap: [r for r in snap['procs'].get(server, []) if r['comm'] == 'fero-kernel']
    ka, kb = pick(a), pick(b)
    if len(ka) != 1 or len(kb) != 1 or ka[0]['run_ns'] is None or kb[0]['run_ns'] is None:
        return None
    return kb[0]['run_ns'] - ka[0]['run_ns'], b['at'] - a['at']


def meter(path, server, writes, snaps=None):
    label = 'server %s' % server
    lines = [ln for ln in open(path, errors='replace').read().split('\n') if ln.startswith('meter at=')]
    if len(lines) != 2:
        return ['meter %s: %d meter lines, not 2: no split' % (label, len(lines))]
    a, b = ({k: int(v) for k, v in (x.split('=', 1) for x in ln.split()[1:])} for ln in lines)
    d = {k: b[k] - a[k] for k in b if k in a}
    w = d['at']
    if w <= 0:
        return ['meter %s: no window' % label]
    steps = sum(d['step_ns.' + i] for i in INPUTS)
    effects = sum(d['effect_ns.' + i] for i in INPUTS)
    by = lambda i: d['step_ns.' + i] + d['effect_ns.' + i]
    rest = sum(by(i) for i in INPUTS if i not in ('client', 'mark', 'member'))
    s = w / 1e9
    out = ['meter %s: window %.2f s; the kernel thread busy %s (steps %s, effects %s), spin %s, %.0f parks a second' % (
        label, s, pct(steps + effects, w), pct(steps, w), pct(effects, w), pct(d['spin_ns'], w), d['parks'] / s)]
    out.append('meter %s: by input, client frames %s, marks %s, member frames %s, the rest %s' % (
        label, pct(by('client'), w), pct(by('mark'), w), pct(by('member'), w), pct(rest, w)))
    entry = '%.1f asks and %.0f bytes an entry' % (d['asks'] / d['entries'], d['entry_bytes'] / d['entries']) if d['entries'] and d['asks'] else 'no asks or no entry'
    applying = '%.1f entries an applying step' % (d['applied'] / d['applying']) if d['applying'] else 'no step applied'
    out.append('meter %s: %.0f asks a second in %.0f client frames; %.0f entries applied a second, %s; %s' % (
        label, d['asks'] / s, d['frames'] / s, d['applied'] / s, entry, applying))
    flush = '%.0f us a flush' % (d['flush_ns'] / d['flushes'] / 1000) if d['flushes'] else 'no flush'
    out.append('meter %s: the journal %.0f rounds and %.0f flushes a second, %s, its writes and flushes %s of the window' % (
        label, d['rounds'] / s, d['flushes'] / s, flush, pct(d['write_ns'] + d['flush_ns'], w)))
    if writes:
        out.append('meter %s: %.2f us of the kernel thread\'s busy time a write answered (%d answered)' % (
            label, (steps + effects) / writes / 1000, writes))
        on = kernel_on_ns(snaps[0], snaps[1], server) if snaps else None
        if on is not None:
            # The spin over the snaps' window, scaled from the meter's.
            spin = d['spin_ns'] * on[1] / w
            out.append('meter %s: %.2f us on a processor less the spin a write answered' % (
                label, (on[0] - spin) / writes / 1000))
    return out


def main(argv):
    if len(argv) >= 2 and argv[0] == 'snap':
        snap(argv[1], argv[2:])
        return 0
    if len(argv) == 3 and argv[0] == 'threads':
        print('\n'.join(threads(argv[1], argv[2])))
        return 0
    if len(argv) in (3, 4, 6) and argv[0] == 'meter':
        writes = int(argv[3]) if len(argv) >= 4 and argv[3].isdigit() else 0
        print('\n'.join(meter(argv[1], argv[2], writes, argv[4:6] if len(argv) == 6 else None)))
        return 0
    sys.stderr.write(__doc__)
    return 2


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))

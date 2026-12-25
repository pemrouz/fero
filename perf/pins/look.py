"""PERF-09's look, read on any box (spec/SHELL.md 5.5, "PERF-09's look" and "PERF-09's look on the
laptop"): the readings `perf/pins/run.sh` takes when PINS_METER=1.

  python3 -I perf/pins/look.py snap <file> <label>=<pid>[,<pid>]...
      each thread's times now, and the box's
  python3 -I perf/pins/look.py threads <before> <after>
      each thread's share of the window between two snaps
  python3 -I perf/pins/look.py meter <out> <server> [<writes>[:<unit>] [<before> <after>]]
      a server's two `meter` lines, as shares of the window between them;
      with the writes answered in the window, its kernel thread's busy
      time a write, and with two snaps, its time on a processor less the
      spin a write (the look's rule 3); `:delivery` counts PERF-11's
      deliveries in place of writes answered

  python3 -I perf/pins/look.py split|split-shared <one dir>... -- <dir>...
      (a) to (c) of spec/SHELL.md 2.15's work split, from the folders
      PINS_KEEP kept for the metered runs of `one` and of `group`, or of
      `shared` with `split-shared`

A thread's share of a core is its user and system time over the window;
on a processor and waiting are its `schedstat` times over the window. A
label that is a number is a server, each of its threads named; any other
label (the `load` processes) is given as one sum. The meter's window is
the time between its two lines; the kernel thread's busy time is its
steps' time and their effects', its spin and parks left out.

Under a thread a group (spec/SHELL.md 5.5) each kernel thread prints its own
`meter thread=<k> group=<g> ...` line and is named `fero-kernel-<k>`; a
line with no `thread=` is thread 0 of group `all`, and `fero-kernel` is
thread 0. A kernel thread's work is its time on a processor between the
two snaps less its own spin, scaled from its meter's window to the
snaps'.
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


def kernel_comm(k):
    """The names thread k of a server may have: `fero-kernel` is thread 0."""
    return ('fero-kernel', 'fero-kernel-0') if k == 0 else ('fero-kernel-%d' % k,)


def kernel_on_ns(before, after, server, k=0):
    a = json.load(open(before))
    b = json.load(open(after))
    names = kernel_comm(k)
    pick = lambda snap: [r for r in snap['procs'].get(server, []) if r['comm'] in names]
    ka, kb = pick(a), pick(b)
    if len(ka) != 1 or len(kb) != 1 or ka[0]['run_ns'] is None or kb[0]['run_ns'] is None:
        return None
    return kb[0]['run_ns'] - ka[0]['run_ns'], b['at'] - a['at']


def meter_lines(path):
    """Each kernel thread's `meter` lines, in order: {k: (group, [counts...])}."""
    threads = {}
    for ln in open(path, errors='replace').read().split('\n'):
        if not ln.startswith('meter '):
            continue
        counts = {}
        group = 'all'
        k = 0
        ok = True
        for x in ln.split()[1:]:
            key, _, v = x.partition('=')
            if key == 'group':
                group = v
            elif key == 'thread' and v.isdigit():
                k = int(v)
            elif v.isdigit():
                counts[key] = int(v)
            else:
                ok = False
        if not ok or 'at' not in counts:
            continue
        threads.setdefault(k, [group, []])[1].append(counts)
    return {k: (g, ls) for k, (g, ls) in threads.items()}


def window(ls):
    a, b = ls
    return {k: b[k] - a[k] for k in b if k in a}


def meter_thread(label, d, journal):
    w = d['at']
    steps = sum(d.get('step_ns.' + i, 0) for i in INPUTS)
    effects = sum(d.get('effect_ns.' + i, 0) for i in INPUTS)
    by = lambda i: d.get('step_ns.' + i, 0) + d.get('effect_ns.' + i, 0)
    rest = sum(by(i) for i in INPUTS if i not in ('client', 'mark', 'member'))
    s = w / 1e9
    out = ['meter %s: window %.2f s; the kernel thread busy %s (steps %s, effects %s), spin %s, %.0f parks a second' % (
        label, s, pct(steps + effects, w), pct(steps, w), pct(effects, w), pct(d.get('spin_ns', 0), w), d.get('parks', 0) / s)]
    out.append('meter %s: by input, client frames %s, marks %s, member frames %s, the rest %s' % (
        label, pct(by('client'), w), pct(by('mark'), w), pct(by('member'), w), pct(rest, w)))
    asks, entries = d.get('asks', 0), d.get('entries', 0)
    entry = '%.1f asks and %.0f bytes an entry' % (asks / entries, d.get('entry_bytes', 0) / entries) if entries and asks else 'no asks or no entry'
    applying = '%.1f entries an applying step' % (d.get('applied', 0) / d['applying']) if d.get('applying') else 'no step applied'
    out.append('meter %s: %.0f asks a second in %.0f client frames; %.0f entries applied a second, %s; %s' % (
        label, asks / s, d.get('frames', 0) / s, d.get('applied', 0) / s, entry, applying))
    if 'records' in d:
        out.append('meter %s: %.0f records applied a second' % (label, d['records'] / s))
    if journal:
        flushes = d.get('flushes', 0)
        flush = '%.0f us a flush' % (d.get('flush_ns', 0) / flushes / 1000) if flushes else 'no flush'
        out.append('meter %s: the journal %.0f rounds and %.0f flushes a second, %s, its writes and flushes %s of the window' % (
            label, d.get('rounds', 0) / s, flushes / s, flush, pct(d.get('write_ns', 0) + d.get('flush_ns', 0), w)))
        # Beside the disk's two speeds (spec/SHELL.md 5.5): the bytes each flush carries.
        each = '%.1f KiB a flush' % (d.get('jbytes', 0) / flushes / 1024) if flushes else 'no flush'
        out.append('meter %s: the journal wrote %.2f MB a second, %s' % (label, d.get('jbytes', 0) / s / 1e6, each))
    return out, steps + effects


def meter(path, server, writes, snaps=None, unit=('write answered', 'answered')):
    label = 'server %s' % server
    threads = meter_lines(path)
    if not threads:
        return ['meter %s: 0 meter lines, not 2: no split' % label]
    # Under one kernel thread (and on a build before a thread a group), the
    # lines read as they always have.
    alone = len(threads) == 1 and 0 in threads and threads[0][0] == 'all'
    out = []
    works = []
    tapes = []
    for k in sorted(threads):
        group, ls = threads[k]
        name = label if alone else '%s thread %d (group %s)' % (label, k, group)
        if len(ls) != 2:
            out.append('meter %s: %d meter lines, not 2: no split' % (name, len(ls)))
            works.append(None)
            continue
        d = window(ls)
        if d['at'] <= 0:
            out.append('meter %s: no window' % name)
            works.append(None)
            continue
        lines, busy = meter_thread(name, d, k == 0)
        out += lines
        tapes.append(d.get('tape', 0) / (d['at'] / 1e9))
        if writes:
            out.append('meter %s: %.2f us of the kernel thread\'s busy time a %s (%d %s)' % (
                name, busy / writes / 1000, unit[0], writes, unit[1]))
            on = kernel_on_ns(snaps[0], snaps[1], server, k) if snaps else None
            if on is not None:
                # The spin over the snaps' window, scaled from the meter's.
                work = on[0] - d.get('spin_ns', 0) * on[1] / d['at']
                works.append(work)
                out.append('meter %s: %.2f us on a processor less the spin a %s' % (name, work / writes / 1000, unit[0]))
            else:
                works.append(None)
    if tapes:
        # The tape is written and never flushed, but it goes to the journal's disk.
        out.append('meter %s: the tape took %.2f MB a second' % (label, sum(tapes) / 1e6))
    if not alone and writes and snaps:
        if any(x is None for x in works):
            out.append('meter %s: a kernel thread was not read, so no sum' % label)
        else:
            out.append('meter %s: the %d kernel threads\' work summed %.2f us a %s; the busiest %.2f us' % (
                label, len(works), sum(works) / writes / 1000, unit[0], max(works) / writes / 1000))
    return out


def run_work(folder, server):
    """One kept run's kernel threads on one server: (writes, {k: (group, work_ns, records)}) or a reason."""
    try:
        writes = int(open(os.path.join(folder, 'writes')).read().split()[0])
    except (OSError, ValueError, IndexError):
        return 'no writes count'
    if writes <= 0:
        return 'no write answered'
    before, after = os.path.join(folder, 'threads-3'), os.path.join(folder, 'threads-13')
    if not (os.path.exists(before) and os.path.exists(after)):
        return 'no snaps'
    try:
        threads = meter_lines(os.path.join(folder, 'out%s' % server))
    except OSError:
        return 'no output'
    if not threads:
        return 'no meter lines'
    got = {}
    seats = None
    try:
        for ln in open(os.path.join(folder, 'out%s' % server)):
            w = ln.split()
            if len(w) == 4 and w[0] == 'seats' and all(x.isdigit() for x in w[1:]):
                seats = (int(w[2]), int(w[3]))
                break
    except OSError:
        pass
    for k, (group, ls) in threads.items():
        if len(ls) != 2:
            return 'thread %d: %d meter lines, not 2' % (k, len(ls))
        d = window(ls)
        on = kernel_on_ns(before, after, server, k)
        if d['at'] <= 0 or on is None:
            return 'thread %d: not read' % k
        got[k] = (group, on[0] - d.get('spin_ns', 0) * on[1] / d['at'], d.get('records'))
    return writes, got, seats


def pair_of(got, seats):
    """The pin's resource's two group threads' records, by a name each: the two threads `bare`'s
    first `seats` line names when it said one (every shared thread holding a group is `opened`),
    else the two threads named by a group, the front's `none` and one's `all` left out."""
    if seats is not None:
        if seats[0] == seats[1] or any(k not in got for k in seats):
            return None
        return {'thread %d' % k: got[k][2] for k in seats}
    return {'group %s' % g: rec for g, _, rec in got.values() if g not in ('none', 'all')}


def shares(folder, server):
    """Each thread's share of a core, on a processor and waiting, by name; and the box's busy share."""
    a = json.load(open(os.path.join(folder, 'threads-3')))
    b = json.load(open(os.path.join(folder, 'threads-13')))
    w = b['at'] - a['at']
    busy = lambda c: sum(c) - c[3] - (c[4] if len(c) > 4 else 0)
    total = sum(b['cpu']) - sum(a['cpu'])
    box = 100.0 * (busy(b['cpu']) - busy(a['cpu'])) / total if total > 0 else None
    before = {r['tid']: r for r in a['procs'].get(server, [])}
    by = {}
    for r in b['procs'].get(server, []):
        p = before.get(r['tid'])
        if p is None or w <= 0:
            continue
        x = by.setdefault(r['comm'], [0, 0, 0])
        x[0] += r['cpu_ns'] - p['cpu_ns']
        if r['run_ns'] is not None and p['run_ns'] is not None:
            x[1] += r['run_ns'] - p['run_ns']
        if r['wait_ns'] is not None and p['wait_ns'] is not None:
            x[2] += r['wait_ns'] - p['wait_ns']
    return {c: [100.0 * v / w for v in x] for c, x in by.items()}, box


def middle(xs):
    xs = sorted(xs)
    n = len(xs)
    return xs[n // 2] if n % 2 else (xs[n // 2 - 1] + xs[n // 2]) / 2


def split(ones, groups, other='group'):
    """(a) to (c) of spec/SHELL.md 2.15's work split, for each server."""
    out = ['split: %d runs of one, %d of %s' % (len(ones), len(groups), other)]
    for server in ('0', '1', '2'):
        label = 'split server %s' % server
        one_w = []
        bad = []
        for f in ones:
            r = run_work(f, server)
            if isinstance(r, str):
                bad.append('%s: %s' % (os.path.basename(f.rstrip('/')), r))
                continue
            writes, got, _ = r
            if len(got) != 1:
                bad.append('%s: %d kernel threads in a run of one' % (os.path.basename(f.rstrip('/')), len(got)))
                continue
            one_w.append(next(iter(got.values()))[1] / writes)
        a_by = {}
        b_w = []
        c_w = []
        for f in groups:
            r = run_work(f, server)
            if isinstance(r, str):
                bad.append('%s: %s' % (os.path.basename(f.rstrip('/')), r))
                continue
            writes, got, seats = r
            pair = pair_of(got, seats)
            if pair is None or len(pair) != 2 or any(v is None for v in pair.values()):
                bad.append('%s: not two group threads with records' % os.path.basename(f.rstrip('/')))
                continue
            whole = sum(pair.values())
            for g, rec in pair.items():
                a_by.setdefault(g, []).append(100.0 * rec / whole if whole else 0.0)
            works = [w for _, w, _ in got.values()]
            b_w.append(max(works) / writes)
            c_w.append(sum(works) / writes)
        for why in bad:
            out.append('%s: left out, %s' % (label, why))
        if len(one_w) != 3 or len(b_w) != 3:
            out.append('%s: not judged: %d of 3 runs of one and %d of 3 of %s read' % (label, len(one_w), len(b_w), other))
            continue
        one = middle(one_w)
        out.append('%s: one\'s kernel thread %.2f us a write (middle of %s)' % (
            label, one / 1000, ', '.join('%.2f' % (x / 1000) for x in one_w)))
        a_mid = {g: middle(v) for g, v in a_by.items()}
        ok_a = len(a_mid) == 2 and all(35.0 <= v <= 65.0 for v in a_mid.values()) and all(len(v) == 3 for v in a_by.values())
        out.append('%s: (a) %s: %s' % (label, 'holds' if ok_a else 'misses', '; '.join(
            '%s answers %.1f %% (middle of %s)' % (g, a_mid[g], ', '.join('%.1f' % x for x in a_by[g])) for g in sorted(a_by))
            + ', within 35 to 65 %'))
        b = middle(b_w)
        out.append('%s: (b) %s: the busiest kernel thread %.2f us a write, %.1f %% of one\'s, at most 60 %% (middle of %s)' % (
            label, 'holds' if b <= 0.6 * one else 'misses', b / 1000, 100.0 * b / one, ', '.join('%.2f' % (x / 1000) for x in b_w)))
        c = middle(c_w)
        out.append('%s: (c) %s: the kernel threads summed %.2f us a write, %.2f times one\'s, at most 1.3 (middle of %s)' % (
            label, 'holds' if c <= 1.3 * one else 'misses', c / 1000, c / one, ', '.join('%.2f' % (x / 1000) for x in c_w)))
    for name, folders in (('one', ones), (other, groups)):
        per = {}
        boxes = []
        for f in folders:
            try:
                for server in ('0', '1', '2'):
                    by, box = shares(f, server)
                    for comm, v in by.items():
                        per.setdefault((server, comm), []).append(v)
                boxes.append(box)
            except (OSError, ValueError, KeyError):
                continue
        boxes = [x for x in boxes if x is not None]
        if boxes:
            out.append('split beside, %s: the box %.1f %% busy (middle of %d)' % (name, middle(boxes), len(boxes)))
        for (server, comm), vs in sorted(per.items()):
            m = [middle([v[i] for v in vs]) for i in range(3)]
            if m[0] < 1.0 and m[2] < 1.0:
                continue
            out.append('split beside, %s: server %s %s: a core %.1f %%, on a processor %.1f %%, waiting %.1f %% (middle of %d)' % (
                name, server, comm, m[0], m[1], m[2], len(vs)))
    return out


def main(argv):
    if len(argv) >= 2 and argv[0] == 'snap':
        snap(argv[1], argv[2:])
        return 0
    if len(argv) == 3 and argv[0] == 'threads':
        print('\n'.join(threads(argv[1], argv[2])))
        return 0
    if len(argv) >= 2 and argv[0] in ('split', 'split-shared') and '--' in argv:
        i = argv.index('--')
        print('\n'.join(split(argv[1:i], argv[i + 1:], 'shared' if argv[0] == 'split-shared' else 'group')))
        return 0
    if len(argv) in (3, 4, 6) and argv[0] == 'meter':
        count, _, unit = (argv[3] if len(argv) >= 4 else '').partition(':')
        writes = int(count) if count.isdigit() else 0
        unit = ('delivery', 'delivered') if unit == 'delivery' else ('write answered', 'answered')
        print('\n'.join(meter(argv[1], argv[2], writes, argv[4:6] if len(argv) == 6 else None, unit)))
        return 0
    sys.stderr.write(__doc__)
    return 2


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))

#!/usr/bin/env python3
"""The laptop's sheet (spec/SHELL.md 5.5, "Part 1 as built" and "Part 2's first pins"): one page
from the results folder.

  sheet.py <results folder>      prints sheet.md: where it ran, the idle checks, the floors and C,
                                 P4's verdict, each rival's own tables; part 2's pins once it has
                                 run; and Windows's load a step

It gathers what the steps wrote. Part 1 is recorded, not judged. Part 2's judged rows are read
against the bars the table fixed before any run; the bench's own verdict where it prints one.
A dry run on the cloud box (CLOUD=1) says so at the top and under every heading.
"""
import json, os, re, sys


def read(p):
    return open(p, errors='replace').read() if os.path.exists(p) else None


def jsonl(p):
    return [json.loads(l) for l in open(p) if l.strip()] if os.path.exists(p) else []


def wincpu(d):
    """Each step's Windows processor time from the logger's CSV files: samples, mean, largest."""
    rows = []
    folder = os.path.join(d, 'wincpu')
    if not os.path.isdir(folder):
        return rows
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    from idle import win_value
    for f in sorted(os.listdir(folder)):
        if not f.endswith('.csv'):
            continue
        vals = [v for v in (win_value(l) for l in open(os.path.join(folder, f), errors='replace')) if v is not None]
        if vals:
            rows.append((f[:-4], len(vals), sum(vals) / len(vals), max(vals)))
    return rows


DRAIN = re.compile(r'drain (\S+): (\d+) seeds in (\d+) ms, ([\d.]+) ms a seed, p99 ([\d.]+) ms')
LARGEST = re.compile(r'largest ([\d.]+) ms')
VERDICT = re.compile(r'^(ok|FAIL) (.+?): .*?\bmedian ([\d.]+)')
BAR = re.compile(r'\bbar (?:under )?([\d.]+)( ns)?')
TIMES = re.compile(r'([\d.]+) times')
NS = re.compile(r'median ([\d.]+) ns')


def reading(line, bar_ns):
    """The number a PK line's bar is read against: its ns median when the bar is in ns, else its ratio."""
    m = (NS if bar_ns else TIMES).search(line) or VERDICT.match(line)
    return m.group(3) if m.re is VERDICT else m.group(1)

# The table's rows that wait on a step of 1b, as run.sh names them.
WAITING = [
    ('PERF-08', 'the bare server and load (H6), the recorder in the shell (H7)'),
    ('Commit latency under load', 'the bare server and load (H6), the recorder in the shell (H7)'),
    ('PERF-09', 'the bare server and load (H6), the recorder in the shell (H7)'),
    ('PERF-11', 'the bare server and load (H6), the recorder in the shell (H7)'),
    ("P4's batch line in the real server", 'the addon (H8) and the example (H9)'),
    ('The kernel step at p99', "the addon (H8): the main thread's reads"),
    ('No lock, no wait', 'the threads wired (H6)'),
    ('The line, counted', 'the addon (H8)'),
    ('Reads', 'the addon (H8)'),
    ('RT1', 'the bare server and load (H6), the recorder in the shell (H7)'),
    ('TLS both ways', "tls-timing (H11) on PERF-08's and PERF-11's frames (H6, H7)"),
    ('RT2, the thread hop', 'not in the laptop\'s list: RT2 runs 24 hours, the hop is read on the cloud box at H6'),
]


def drain(p):
    """A world run's drain line: the 200 seeds' time, the time a seed, the p99, the largest if printed."""
    t = read(p)
    m = DRAIN.search(t or '')
    if not m:
        return None
    line = t[m.start():].split('\n')[0]
    lg = LARGEST.search(line)
    return {'ms': int(m.group(3)), 'per': float(m.group(4)), 'p99': float(m.group(5)),
            'largest': float(lg.group(1)) if lg else None}


def middle(xs):
    s = sorted(xs)
    return s[len(s) // 2] if s else None


def test01(d):
    out = []
    for c in ('solo', 'base'):
        for form, how in (('on', 'the tapes\' digests as shipped'), ('off', '`--every off`')):
            runs = [(n, drain(os.path.join(d, '%s-%s-%d.txt' % (c, form, n)))) for n in (1, 2, 3)]
            runs = [(n, r) for n, r in runs if r]
            if not runs:
                continue
            mid = sorted(runs, key=lambda x: x[1]['ms'])[len(runs) // 2][0] if len(runs) == 3 else None
            out += ['### `%s`, %s' % (c, how), '', '| Run | 200 seeds | A seed | p99 a seed | Largest |', '|---|---|---|---|---|']
            for n, r in runs:
                out.append('| %d%s | %d ms | %.1f ms | %.1f ms | %s |' % (
                    n, ' (middle)' if n == mid else '', r['ms'], r['per'], r['p99'],
                    '%.1f ms' % r['largest'] if r['largest'] is not None else 'not printed'))
            out.append('')
            if mid is None:
                out += ['%d of 3 runs so far.' % len(runs), '']
            elif c == 'solo' and form == 'on':
                r = dict(runs)[mid]
                out += ['**Judged** (V5-31): 200 seeds in %d ms against 1,000 ms, %s; p99 %.1f ms against 5 ms, %s.' % (
                    r['ms'], 'holds' if r['ms'] <= 1000 else 'misses', r['p99'], 'holds' if r['p99'] <= 5 else 'misses'), '']
            else:
                out += ['Recorded.', '']
        firsts = [drain(os.path.join(d, 'first-%s-%d.txt' % (c, n))) for n in (1, 2, 3)]
        firsts = [f['ms'] for f in firsts if f]
        if firsts:
            out += ['The first world on `%s` (one seed, a fresh process): %s ms; the middle %s ms. Recorded.' % (
                c, ', '.join(str(x) for x in firsts), middle(firsts)), '']
    return out or ['(not run)']


def pk(d):
    ways = [('built', 'As built'), ('lto', 'With link-time optimisation')]
    lines, order, ends = {}, [], {}
    for way, _ in ways:
        for n in (1, 2, 3):
            t = read(os.path.join(d, '%s-%d.txt' % (way, n)))
            if t is None:
                continue
            ends['%s-%d' % (way, n)] = t.strip().split('\n')[-1]
            for l in t.split('\n'):
                m = VERDICT.match(l)
                if not m:
                    continue
                key = re.sub(r'\s+', ' ', m.group(2)).strip()
                if key not in lines:
                    lines[key] = {}
                    order.append(key)
                b = BAR.search(l)
                bar = (b.group(1) + (b.group(2) or '')) if b else ''
                lines[key]['%s-%d' % (way, n)] = (m.group(1), reading(l, bool(b and b.group(2))), bar)
    if not lines:
        return ['(not run)']

    def row(key):
        cells, bar = [], ''
        for way, _ in ways:
            got = [lines[key].get('%s-%d' % (way, n)) for n in (1, 2, 3)]
            got = [g for g in got if g]
            bar = bar or next((g[2] for g in got if g[2]), '')
            cells.append(', '.join(g[1] + ('' if g[0] == 'ok' else ' (over)') for g in got) or '-')
            if not got:
                cells.append('-')
                continue
            mid = sorted((g[1] for g in got), key=float)[len(got) // 2]
            num = re.match(r'[\d.]+', bar)
            said = ('holds' if float(mid) <= float(num.group(0)) else 'over') if num else ''
            cells.append(mid + (' ' + said if said else '') + ('' if len(got) == 3 else ' (%d of 3 runs)' % len(got)))
        return '| %s | %s | %s | %s | %s | %s |' % (key, cells[0], cells[1], cells[2], cells[3], bar)

    head = ['| Line | As built, three runs | Middle | With LTO, three runs | Middle | Bar |', '|---|---|---|---|---|---|']
    pks = sorted((k for k in order if re.match(r'PK[1-6] ', k)), key=lambda k: (k[:3], order.index(k)))
    rest = [k for k in order if k not in pks]
    out = head + [row(k) for k in pks]
    if rest:
        out += ['', 'The bench\'s other lines, recorded:', ''] + head + [row(k) for k in rest]
    out += ['', 'Each run\'s last line: ' + '; '.join('%s: `%s`' % (k, v) for k, v in sorted(ends.items())), '']
    return out


def main(d):
    env = read(os.path.join(d, 'env.txt')) or ''
    cloud = 'CLOUD=1' in env
    warn = '\n> **A dry run on the cloud box, not the laptop.** Nothing here is a laptop reading (V5-41).\n' if cloud else ''
    out = ['# The laptop\'s sheet', '', 'spec/SHELL.md 5.5. Made by `perf/laptop/run.sh`. Part 1 is recorded, not judged; part 2\'s judged rows are read against the bars its table fixed before any run.', warn]

    out += ['## Where it ran', warn, '```', env.strip(), '```', '']

    idle = jsonl(os.path.join(d, 'idle.jsonl'))
    full = [r for r in idle if r.get('check') == 'full']
    quick = [r for r in idle if r.get('check') == 'quick']
    notidle = [r for r in idle if not r.get('idle')]
    waits = sorted(r.get('waited_s', 0) for r in full)
    out += ['## The idle checks', warn,
            '%d full checks and %d quick ones; %d not idle. A full check waited %s s at the median and %s s at most.' % (
                len(full), len(quick), len(notidle),
                waits[len(waits) // 2] if waits else '-', waits[-1] if waits else '-'), '']
    for r in notidle:
        out.append('- not idle at `%s` (%s): %s' % (r.get('step'), r.get('at'), r.get('why')))
    out.append('')

    out += ['## The floors and C', warn, read(os.path.join(d, 'floors', 'floors.md')) or '(not run)', '']

    out += ['## P4 again', warn, 'The probe\'s own verdict (`probes/p4-perf/best/judge.mjs`), as its sheet wrote it before its runs.', '',
            '```', (read(os.path.join(d, 'p4', 'results', 'verdict.txt')) or '(not run)').strip(), '```', '']

    for name, title in (('redis', 'Redis 7.0.15, memtier 2.5.2 (E-09a2)'), ('nats', 'NATS 2.10.22 (E-09b)'),
                        ('kafka', 'Kafka 4.4.0 (E-09c)'), ('etcd', 'etcd 3.5.17 (E-09e)')):
        res = os.path.join(d, 'rivals', name)
        out += ['## ' + title, warn, 'Recorded, not judged; the experiment\'s own table.', '',
                (read(os.path.join(res, 'tables.md')) or '(not run)').strip(), '']
        tails = read(os.path.join(res, 'tails.md'))
        if tails:
            out += ['### Where the tails sit', '', tails.strip(), '']

    if not any(os.path.isdir(os.path.join(d, x)) for x in ('test01', 'e62', 'pk', 'change')):
        out += ['## Part 2', warn, 'Part 2 has not run.', '']
    else:
        out += ['## TEST-01, a fresh world (part 2)', warn,
                '`node world/run.ts --config <c> --seeds 1..200`, three runs each, each after the full idle check. The middle run is the one whose 200 seeds\' time is the median of its three.', '']
        out += test01(os.path.join(d, 'test01'))
        e62 = read(os.path.join(d, 'e62', 'out.txt'))
        out += ['## E-62, a version\'s text (part 2)', warn, 'The bench\'s own lines, each the middle round of nine; judged by its last line.', '',
                '```', (e62 or '(not run)').strip(), '```', '']
        out += ['## PK1 to PK6, the kernel against best (part 2)', warn,
                'Six runs of `perf/kernel-vs-best/run.sh`, as built and with link-time optimisation in turn. Each number is the line\'s median, in the unit of its bar (ns, or the kernel over best); "(over)" marks a run where it went over its bar, and each middle says whether it holds its bar. PK1 and PK2 are read before the kernel\'s cuts, so recorded (owed by 1b\'s end); PK3 to PK6 judged on the middle of three.', '']
        out += pk(os.path.join(d, 'pk'))
        out += ['## The time to change (part 2)', warn, 'Probe P3\'s own verdict. Recorded (DEV-03 a reading).', '',
                re.sub(r'^(#+) ', lambda m: '#' * (len(m.group(1)) + 2) + ' ',
                       (read(os.path.join(d, 'change', 'verdict.md')) or '(not run)').strip(), flags=re.M), '']
        out += ['## Part 2\'s rows that wait', warn, '| Row | Waits on |', '|---|---|'] + ['| %s | %s |' % w for w in WAITING] + ['']

    rows = wincpu(d)
    out += ['## Windows\'s processor time a step', warn, 'From the logger, a sample each 5 s. Recorded, never a gate.', '',
            '| Step | Samples | Mean | Largest |', '|---|---|---|---|']
    out += ['| %s | %d | %.1f %% | %.1f %% |' % r for r in rows] or ['| (none) | | | |']
    print('\n'.join(out))


if __name__ == '__main__':
    if len(sys.argv) != 2:
        print(__doc__); sys.exit(2)
    main(sys.argv[1])

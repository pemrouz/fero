#!/usr/bin/env python3
"""The laptop's sheet (spec/SHELL.md 5.5): one page
from the results folder.

  sheet.py <results folder>      prints sheet.md: where it ran, the idle checks, the floors and C,
                                 each rival's own tables; part 2's pins once it has run; and
                                 Windows's load a step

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
    ('RT2', 'not in the laptop\'s list: it runs 24 hours'),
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


ASKS = re.compile(r'^(perf08(?:-load)?): (\d+) writes timed at server 1; p50 (\d+) us, p99 (\d+) us, max (\d+) us', re.M)
RATE = re.compile(r'^(perf08-load|perf09|perf09-writer): answered (\d+) over seconds (\d+) to (\d+), (\d+) a second, from (\d+) of (\d+) sessions', re.M)
HELD = re.compile(r'^held: (.*)$', re.M)
RT1_RUN = re.compile(r'^rt1 (on|off): (\d+) writes timed at server 1; p50 (\d+) us, p99 (\d+) us, max (\d+) us', re.M)
RT1_LESS = re.compile(r'^rt1: the recorder on less off, the mean of two runs each: p50 (\S+) us, p99 (\S+) us', re.M)
STOPPED = re.compile(r'^server (\d): stopped (\S+) blocks (\S+) pauses (\S+)(?: tape-lost (\S+))?', re.M)


def pin_runs(d, pin):
    """A server pin's kept runs: (run, its text), in run order."""
    runs = [(n, read(os.path.join(d, '%s-%d.txt' % (pin, n)))) for n in (1, 2, 3)]
    return [(n, t) for n, t in runs if t]


def mid_of(runs, key):
    """The middle run of three by `key`, or None with fewer than three."""
    return sorted(runs, key=key)[1][0] if len(runs) == 3 else None


def pins(d):
    """The server pins (5.5, "The server pins"): each pin's three runs, its middle, the bars."""
    out = []
    every = [t for pin in ('perf08', 'perf08-load', 'perf09', 'perf09-writer') for _, t in pin_runs(d, pin)]
    if not every:
        return ['(not run)', '']
    before = any('before the recorder' in t for t in every)
    # A run whose tape lost bytes did not time the recorder as it ships: a
    # reading within its bar is not a pass (5.5, "The server pins").
    lost = sum(1 for t in every if any(x not in ('', '0') for *_, x in STOPPED.findall(t)))
    if before:
        say = 'Not judged: before the recorder (H7).'
    elif lost:
        say = '**Judged**; but the tape lost bytes, or a server did not say, in %d run%s, so a reading within its bar is not a pass.' % (lost, '' if lost == 1 else 's')
    else:
        say = '**Judged**.'
    if before:
        out += ['Every run here came before the recorder runs in the shell (H7): each reading is recorded, never judged.', '']
    c = None
    try:
        c = json.load(open(os.path.join(os.path.dirname(d), 'floors', 'C.json')))['C_us'] / 1000
    except (OSError, ValueError, KeyError):
        pass
    for pin, title, what in (('perf08', 'PERF-08, a write\'s time inside server 1', 'one session, one write a 1 ms mark'),
                             ('perf08-load', 'The commit latency under load', '64 sessions at 782 writes a second each')):
        runs = []
        for n, t in pin_runs(d, pin):
            m = ASKS.search(t)
            r = RATE.search(t)
            if m:
                runs.append((n, [int(m.group(i)) for i in (2, 3, 4, 5)], int(r.group(5)) if r else None))
        out += ['### ' + title, '', 'Server 1\'s time from its link thread reading the ask to its writing the answer (%s).' % what, '',
                '| Run | Timed | p50 | p99 | Longest |' + (' Answered a second |' if pin == 'perf08-load' else ''),
                '|---|---|---|---|---|' + ('---|' if pin == 'perf08-load' else '')]
        mid = mid_of(runs, lambda x: x[1][2])
        for n, v, rate in runs:
            out.append('| %d%s | %d | %.3f ms | %.3f ms | %.3f ms |%s' % (
                n, ' (middle)' if n == mid else '', v[0], v[1] / 1000, v[2] / 1000, v[3] / 1000,
                (' %d |' % rate if rate is not None else ' - |') if pin == 'perf08-load' else ''))
        out.append('')
        if mid is None:
            out += ['%d of 3 runs so far.' % len(runs), '']
        elif pin == 'perf08':
            p99 = dict((n, v) for n, v, _ in runs)[mid][2] / 1000
            if c is None:
                out += ['The middle p99 is %.3f ms; C was not found (part 1\'s floors), so its bar is not read. %s' % (p99, say), '']
            else:
                out += ['The middle p99 is %.3f ms against C + 0.5 ms = %.3f ms: %s. %s' % (
                    p99, c + 0.5, 'within' if p99 <= c + 0.5 else 'over', say), '']
        else:
            out += ['Recorded.', '']
    for pin, title, bar, judged in (('perf09', 'PERF-09, committed writes a second at server 1', 500000, True),
                                     ('perf09-writer', 'PERF-09\'s per-writer half, one session', 2000000, False)):
        runs = []
        for n, t in pin_runs(d, pin):
            r = RATE.search(t)
            h = HELD.search(t)
            if r:
                runs.append((n, int(r.group(5)), '%s of %s' % (r.group(6), r.group(7)), h.group(1) if h else '-'))
        out += ['### ' + title, '', 'The answered writes of seconds 3 to 13 a second, summed over the sessions.', '',
                '| Run | A second | Sessions read | Held below the window |', '|---|---|---|---|']
        mid = mid_of(runs, lambda x: x[1])
        for n, rate, read_, held in runs:
            out.append('| %d%s | %d | %s | %s |' % (n, ' (middle)' if n == mid else '', rate, read_, held))
        out.append('')
        if mid is None:
            out += ['%d of 3 runs so far.' % len(runs), '']
        else:
            rate = dict((x[0], x[1]) for x in runs)[mid]
            line = 'The middle is %d a second against %d: %s.' % (rate, bar, 'holds' if rate >= bar else 'misses')
            if any(x[3] == '-' for x in runs):
                line += ' A run did not say whether a session was held below its window.'
            elif any(not x[3].startswith('none') for x in runs):
                line += ' A session was held below its window: the growth rule applies before a reading is kept.'
            out += [line + ' ' + (say if judged else 'Recorded.'), '']
    stops = [m for t in every for m in STOPPED.findall(t)]
    blocks = [b for _, _, b, _, _ in stops]
    unread = sum(1 for b in blocks if not b.isdigit())
    total = sum(int(b) for b in blocks if b.isdigit())
    tapes = [x for *_, x in stops if x]
    tape = ' Tape lost: %d bytes in all%s.' % (
        sum(int(x) for x in tapes if x.isdigit()),
        ', %d unread' % sum(1 for x in tapes if not x.isdigit()) if any(not x.isdigit() for x in tapes) else '') if tapes else ''
    out += ['### No lock, no wait', '', 'Each server\'s `stopped` line in every run above: %d lines, blocks %d in all%s. Pauses (journal/links/reader, and the tape writer) recorded: %s.%s %s' % (
        len(stops), total, ', %d unread' % unread if unread else '',
        ', '.join(sorted(set(p for _, _, _, p, _ in stops))) or '-', tape, say), '']
    return out


P11 = re.compile(r"^perf11: delivered (\d+) over seconds (\d+) to (\d+), (\d+) a second; server 2's CPU (\S+) s over them; (\d+) a core-second against 3000000", re.M)
P11_WRITER = re.compile(r'^perf11 writer: (\S+) a second', re.M)
P11_ENDS = re.compile(r'^perf11 ends: (\S+); links broken: (\S+)', re.M)
P11_FLOW = re.compile(r'^perf11 flow (\d+) (\d+) (\d+)$', re.M)
P11_SAYS = re.compile(r'^perf11: (within its bar|under its bar|not read)(.*)$', re.M)


TLS_P08 = re.compile(r'^perf08-(plain|tls): (\d+) writes timed at server 1; p50 (\d+) us, p99 (\d+) us, max (\d+) us', re.M)
TLS_P11 = re.compile(r"^perf11-(plain|tls): delivered \d+ over seconds \d+ to \d+, \d+ a second; server 2's CPU \S+ s over them; (\d+) a core-second", re.M)
TLS_SAYS = re.compile(r'^perf11-(?:plain|tls): (?:within its bar|under its bar|not read).*$', re.M)


def tls(d):
    """TLS both ways (2.11, "`tls-timing`: the picks"): each run's PERF-08 and PERF-11, plain and under TLS, side by side."""
    runs = pin_runs(d, 'tls')
    if not runs:
        return ['(not run)', '']
    out = ['`perf/pins/run.sh tls`: PERF-08 and PERF-11 as their own rows run them, on the plain build and then on the build with `io`\'s test feature `tls-timing`, every link under TLS 1.3 (`TLS13_AES_128_GCM_SHA256`). Recorded beside each other as advice, never judged (BUILD 3.4); PERF-11\'s two readings answer SHAPES question 28.', '',
           '| Run | PERF-08 p50, plain | under TLS | PERF-08 p99, plain | under TLS | PERF-11 a core-second, plain | under TLS |',
           '|---|---|---|---|---|---|---|']
    says = []
    for n, t in runs:
        p8 = dict((m.group(1), m) for m in TLS_P08.finditer(t))
        p11 = dict((m.group(1), m.group(2)) for m in TLS_P11.finditer(t))
        ms = lambda way, g: '%.3f ms' % (int(p8[way].group(g)) / 1000) if way in p8 else '-'
        out.append('| %d | %s | %s | %s | %s | %s | %s |' % (
            n, ms('plain', 3), ms('tls', 3), ms('plain', 4), ms('tls', 4), p11.get('plain', '-'), p11.get('tls', '-')))
        says += ['run %d, %s' % (n, s) for s in TLS_SAYS.findall(t)]
    out += ['', 'Each PERF-11 reading\'s own line, with why a reading within its bar would not be a pass:', '']
    out += ['- ' + s for s in says] or ['- (none)']
    return out + ['']


def perf11(d):
    """PERF-11 (5.5, "PERF-11 on `bare` and `load`"): three runs, the middle by the ratio, judged."""
    runs = []
    for n, t in pin_runs(d, 'perf11'):
        m = P11.search(t)
        w = P11_WRITER.search(t)
        e = P11_ENDS.search(t)
        f = P11_FLOW.search(t)
        v = P11_SAYS.search(t)
        runs.append((n, m, w.group(1) if w else '-', e.groups() if e else ('-', '-'), f.groups() if f else None,
                     v.group(1) + v.group(2) if v else 'no verdict line'))
    if not runs:
        return ['(not run)', '']
    out = ['64 state-mode subscriber links to server 2, the follower; one writer to server 1 at 20,000 a second. Deliveries of the watcher\'s seconds 3 to 13 over server 2\'s CPU seconds between them, against 3,000,000 a core-second. A run whose writer answered under 19,000 a second, that saw an `END` or a broken link, whose server 2 built more parts than batches or said no `flow` line, or whose tape lost bytes, is not a pass.', '',
           '| Run | Delivered a second | Server 2\'s CPU | A core-second | Writer a second | ENDs | Broken | Batches | Parts | The run says |',
           '|---|---|---|---|---|---|---|---|---|---|']
    read_ = [(n, int(m.group(6))) for n, m, *_ in runs if m]
    mid = mid_of(read_, lambda x: x[1])
    for n, m, w, (ends, broken), f, says in runs:
        out.append('| %d%s | %s | %s | %s | %s | %s | %s | %s | %s | %s |' % (
            n, ' (middle)' if n == mid else '', m.group(4) if m else '-', (m.group(5) + ' s') if m else '-',
            m.group(6) if m else '-', w, ends, broken, f[0] if f else '-', f[1] if f else '-', says))
    out.append('')
    if mid is None:
        out += ['%d of 3 runs read so far.' % len(read_), '']
        return out
    ratio = dict(read_)[mid]
    says = dict((x[0], x[5]) for x in runs)[mid]
    if ratio < 3000000:
        line = 'The middle is %d a core-second against 3,000,000: misses. **Judged**.' % ratio
    elif says == 'within its bar (judged)':
        line = 'The middle is %d a core-second against 3,000,000: holds. **Judged**.' % ratio
    else:
        line = 'The middle is %d a core-second against 3,000,000, within its bar, but its run is not a pass: %s. **Judged**.' % (ratio, says)
    return out + [line, '']


ADDON_ROWS = (
    ('p4-real', "P4's batch line in the real server",
     'Three servers on the addon\'s test build, both leaders on server 1; per case three runs, each a million rows filled in a first life, then 60 s at 50,000 writes a second from 8 sessions in a second life. The reading is the p99 of the three runs\' windows pooled, with the wake counted, against 0.3 ms: **judged**. The window\'s p99 and the kernel step\'s are recorded beside it.'),
    ('kernel-step', 'The kernel step at p99',
     'The plain case\'s load twice: while server 1\'s main thread passes over every row (call 6\'s form 3), and while pictures of every row go to one watcher, one after another. The kernel step\'s p50, p99 and max from server 1\'s report (its second life). Recorded.'),
    ('line', 'The line, counted',
     'Over the plain case\'s three runs: the steps that turn, a write; the kernel\'s wakes against its steps; takes after a take that left nothing behind (want 0); kind 7 notices that are not lean while nothing listens (want 0). Counted.'),
    ('reads', 'Reads',
     'In server 1\'s process after the fill, nothing else running: 100,000 drawn rows, each read once, ns a read. Recorded. (The window\'s time a changed row is in P4\'s batch line\'s runs.)'),
)
ADDON_KEEP = re.compile(r'^(p4-real [a-z]+:|kernel-step [a-z]+:|line [a-z]+:|line:|reads:|fill:|FAIL|short:|commit |toolchain |p4-real [a-z]+ run \d+: (the window a changed row|answered|stop)|kernel-step [a-z]+ run \d+: (pass |pictures|answered|stop))', re.M)


def dials(d, warn):
    """The dials' runs (5.5, "The dials"): each dial's judge, as it wrote it; nothing if the step has not run."""
    got = [(x, read(os.path.join(d, x + '.txt'))) for x in ('threads', 'ready')]
    if not any(t for _, t in got):
        return []
    out = ['## The dials, in turn (after part 2)', warn,
           '`perf/dials/judge.py`\'s plan: each value of a dial in turn, three rounds, each run a server pin on fresh servers after the idle check; a value replaces the code\'s only by the page\'s rule, judged here.', '']
    for x, t in got:
        out += ['### ' + ('The link threads' if x == 'threads' else 'The most bytes a Ready hands out'), '',
                '```', (t or '(not run)').strip(), '```', '']
    return out


LOOK_RUNS = ('perf09-plain-1', 'perf09-meter-1', 'perf09-plain-2', 'perf09-meter-2', 'perf09-plain-3', 'perf09-meter-3',
             'perf09-writer-meter-1', 'perf09-writer-meter-2', 'perf09-writer-meter-3')
LOOK_KEEP = re.compile(r'^(meter server \d|threads|meter: |FAIL)', re.M)


def look(d, warn):
    """PERF-09's look on the laptop (5.5, "PERF-09's look on the laptop"): recorded, never judged; nothing if the step has not run."""
    got = [(r, read(os.path.join(d, r + '.txt'))) for r in LOOK_RUNS]
    ks = read(os.path.join(d, 'kernel-step.txt'))
    if not any(t for _, t in got) and not ks:
        return []
    out = ['## PERF-09\'s look, on the laptop (after part 2)', warn,
           'PERF-09 six times, plain and with the meter on in turn, plain first; then PERF-09\'s per-writer half three times with the meter on; each run after the idle check. Read as the look reads (rule 1: a thread of server 1 with work for at least 90 % of the window; rule 2 if none). Recorded beside the cloud box\'s reading, never judged. Each run\'s file holds every server\'s two `meter` lines; its folder beside it holds each server\'s output and the thread readings.', '',
           '| Run | Meter | Answered a second | Sessions | Held | Blocks | Tape lost |', '|---|---|---|---|---|---|---|']
    plain, metered = [], []
    for r, t in got:
        if not t:
            out.append('| %s | | (not run) | | | | |' % r)
            continue
        m = RATE.search(t)
        h = HELD.search(t)
        stops = STOPPED.findall(t)
        blocks = sum(int(b) for _, _, b, _, _ in stops if b.isdigit())
        lost = sum(int(x) for *_, x in stops if x.isdigit())
        on = '-meter-' in r
        if m and r.startswith('perf09-plain'):
            plain.append(int(m.group(5)))
        if m and r.startswith('perf09-meter'):
            metered.append(int(m.group(5)))
        out.append('| %s | %s | %s | %s | %s | %d | %d |' % (
            r, 'on' if on else 'off', m.group(5) if m else '-', ('%s of %s' % (m.group(6), m.group(7))) if m else '-',
            h.group(1) if h else '-', blocks, lost))
    out.append('')
    if len(plain) == 3 and len(metered) == 3:
        out += ['PERF-09\'s middle: %d a second plain, %d with the meter on.' % (sorted(plain)[1], sorted(metered)[1]), '']
    for r, t in got:
        if t and '-meter-' in r:
            out += ['### ' + r, '', '```'] + [ln for ln in t.split('\n') if LOOK_KEEP.match(ln)] + ['```', '']
    out += ['### The kernel step again', '',
            'The rows on the addon\'s `kernel-step` again, since a picture is built across steps: the pictures that came whole, and the kernel step\'s p99 while they go. Recorded.', '']
    if ks:
        out += ['```'] + [ln for ln in ks.split('\n') if ADDON_KEEP.match(ln)] + ['```', '']
    else:
        out += ['(not run)', '']
    return out


P11_AGE = re.compile(r'^perf11 age: p50 (\d+) p99 (\d+) most (\d+) of (\d+) deliveries', re.M)
P11_BATCHES = re.compile(r'^perf11 batches: .* (\S+) writes a batch', re.M)
WAIT_SAID = re.compile(r'^server 2: dials .* wait (\d+)$', re.M)
WAITS = (0, 2000, 5000)


def wait(d, warn):
    """The wait before a delivery (client DESIGN 2.10, "The wait before a frame"): PERF-11 at each wait, side by side; nothing if the step has not run."""
    if not os.path.isdir(d):
        return []
    out = ['## The wait before a delivery (after part 2)', warn,
           'PERF-11 with server 2\'s link threads holding a client link\'s deliveries up to a wait after its last write (`wait=` in µs), each wait in turn, three rounds, each run after the idle check. '
           'A delivery\'s age is the watcher\'s clock less its writer time, from second 3 on, so up to a tick (5 ms) over the real one at every wait. Recorded for the owner\'s pick of a default, never judged.', '',
           '| Run | Wait | A core-second | Writes a batch | Age p50 | p99 | most | Says |', '|---|---|---|---|---|---|---|---|']
    mids = {}
    for w in WAITS:
        for r in (1, 2, 3):
            t = read(os.path.join(d, 'perf11-wait%d-%d.txt' % (w, r)))
            if not t:
                out.append('| %d | %d µs | (not run) | | | | | |' % (r, w))
                continue
            m, a, b, said = P11.search(t), P11_AGE.search(t), P11_BATCHES.search(t), WAIT_SAID.search(t)
            void = 'server 2 ran with no wait said' if not said else ('server 2 ran with %s µs' % said.group(1) if int(said.group(1)) != w else '')
            says = P11_SAYS.search(t)
            out.append('| %d | %d µs | %s | %s | %s | %s | %s | %s |' % (
                r, w, m.group(6) if m else '-', b.group(1) if b else '-', a.group(1) if a else '-', a.group(2) if a else '-',
                a.group(3) if a else '-', void or (says.group(1) if says else '-')))
            if m and a and not void:
                mids.setdefault(w, []).append((int(m.group(6)), int(a.group(1)), int(a.group(2))))
    out.append('')
    for w in WAITS:
        got = mids.get(w, [])
        if len(got) == 3:
            mid = lambda k: sorted(x[k] for x in got)[1]
            out.append('- %d µs: middle %d a core-second; age p50 %d ms, p99 %d ms (each the middle of three)' % (w, mid(0), mid(1), mid(2)))
        else:
            out.append('- %d µs: %d of 3 runs read' % (w, len(got)))
    return out + ['']


SERIES = (('p4-real', 'P4\'s batch line'), ('perf08', 'PERF-08'), ('perf09', 'PERF-09'), ('perf11', 'PERF-11'))


def sitting(d, warn):
    """A cut round's sitting (5.5, "What is owed"), a section for each folder `cut-<base>`: each series as `turns.py` read it."""
    out = []
    for f in sorted(os.listdir(d)):
        if not (f.startswith('cut-') and os.path.isdir(os.path.join(d, f))):
            continue
        out += ['## The cut round against %s, the commit before it (after part 2)' % f[4:], warn,
                'Each series by `perf/pins/turns.sh`: three rounds of `base`, each step kept (`kept-<commit>`) and `shared` (the tip) in turn, '
                'each run after the idle check, each against the one before it as `turns.py` reads it. A step is kept by the page\'s rule. '
                'Recorded beside each pin\'s own bar.', '']
        for name, title in SERIES:
            t = read(os.path.join(d, f, name, 'turns.txt'))
            out += ['### ' + title, '', '```', (t or '(not run)').strip(), '```', '']
    return out


def addon(d):
    """The rows on the addon (5.5, "The rows on the addon"): each row's reading lines, as its run wrote them."""
    out = []
    for row, title, what in ADDON_ROWS:
        t = read(os.path.join(d, row + '.txt'))
        out += ['### ' + title, '', what, '']
        if not t:
            out += ['(not run)', '']
            continue
        lines = [ln for ln in t.split('\n') if ADDON_KEEP.match(ln)]
        out += ['```'] + lines + ['```', '']
    return out


def rt1(d):
    """RT1 (5.5, "RT1"): PERF-08's frame with the recorder on, off, on, off; recorded."""
    t = read(os.path.join(d, 'rt1-1.txt'))
    if not t:
        return ['(not run)', '']
    out = ['PERF-08\'s run four times on fresh servers, the recorder on, off, on, off; server 1\'s time for each write, as PERF-08\'s. Recorded, not judged (its bar is RECORDER 7.3\'s owner point).', '',
           '| Run | Recorder | Timed | p50 | p99 | Longest |', '|---|---|---|---|---|---|']
    for n, m in enumerate(RT1_RUN.findall(t), 1):
        out.append('| %d | %s | %s | %.3f ms | %.3f ms | %.3f ms |' % (n, m[0], m[1], int(m[2]) / 1000, int(m[3]) / 1000, int(m[4]) / 1000))
    less = RT1_LESS.search(t)
    stops = STOPPED.findall(t)
    blocks = sum(int(b) for _, _, b, _, _ in stops if b.isdigit())
    lost = sum(int(x) for *_, x in stops if x.isdigit())
    out += ['', ('The recorder on less off, the mean of two runs each: p50 %s us, p99 %s us. Recorded.' % less.groups()) if less else 'The run did not end with its difference.',
            '%d `stopped` lines: blocks %d in all, tape lost %d bytes in all.' % (len(stops), blocks, lost), '']
    return out


def main(d):
    env = read(os.path.join(d, 'env.txt')) or ''
    cloud = 'CLOUD=1' in env
    warn = '\n> **A dry run on the cloud box, not the laptop.** Nothing here is a laptop reading (V5-41).\n' if cloud else ''
    out = ['# The laptop\'s sheet', '', 'spec/SHELL.md 5.5. Made by `perf/laptop/run.sh`. Part 1 is recorded, not judged; part 2\'s judged rows are read against the bars its table fixed before any run.', warn]

    out += ['## Where it ran', warn, '```', env.strip(), '```', '']

    idle = jsonl(os.path.join(d, 'idle.jsonl'))
    full = [r for r in idle if r.get('check') == 'full']
    notidle = [r for r in idle if not r.get('idle')]
    waits = sorted(r.get('waited_s', 0) for r in full)
    out += ['## The idle checks', warn,
            '%d checks; %d not idle. A check waited %s s at the median and %s s at most.' % (
                len(full), len(notidle),
                waits[len(waits) // 2] if waits else '-', waits[-1] if waits else '-'), '']
    for r in notidle:
        out.append('- not idle at `%s` (%s): %s' % (r.get('step'), r.get('at'), r.get('why')))
    out.append('')
    # The clock (5.5, "Part 1 as built", the clock): each check and each step's span.
    clk = [r['clock'] for r in idle if isinstance(r.get('clock'), dict) and r['clock'].get('span_s', 0) > 0]
    if clk:
        worst = lambda k: max(abs(c[k]) / c['span_s'] * 100 for c in clk)
        out += ['The clock, read %d times against the raw counter: the steady clock at most %.3f %% off its span, the wall clock %.3f %% (a step stops past 0.1 %%, or 0.1 s).' % (
            len(clk), worst('steady_off_s'), worst('wall_off_s')), '']
    else:
        out += ['The clock: not read (a sitting before its check).', '']

    out += ['## The floors and C', warn, read(os.path.join(d, 'floors', 'floors.md')) or '(not run)', '']

    # A disk under steady flushing (5.5, "Part 1 as built"): recorded beside C, never a bar.
    soak = jsonl(os.path.join(d, 'disk', 'fio.jsonl'))
    if soak:
        cj = os.path.join(d, 'floors', 'C.json')
        cruns = json.load(open(cj))['fsync_3w_p99_us']['runs'] if os.path.exists(cj) else []
        out += ['## A disk under steady flushing (recorded)', warn,
                'The floors\' `fsync-3w-4k`, 60 s a run: runs 1 to 10 back to back, run 11 after ten minutes with nothing run. '
                'C\'s own three runs read p99 %s µs. Recorded, never a bar: C stays the floors\' median.' % (', '.join(str(x) for x in cruns) or '-'), '',
                '| Run | fdatasync p50 | p99 | p99.9 | writes a second (all three) |', '|---|---|---|---|---|']
        for r in soak:
            sl = r.get('sync_lat', {})
            out.append('| %s | %s µs | %s µs | %s µs | %s |' % (r.get('run'), sl.get('p50_us', '-'), sl.get('p99_us', '-'), sl.get('p999_us', '-'), r.get('iops', '-')))
        out.append('')

    for name, title in (('redis', 'Redis 7.0.15, memtier 2.5.2 (E-09a2)'), ('nats', 'NATS 2.10.22 (E-09b)'),
                        ('kafka', 'Kafka 4.4.0 (E-09c)'), ('etcd', 'etcd 3.5.17 (E-09e)')):
        res = os.path.join(d, 'rivals', name)
        out += ['## ' + title, warn, 'Recorded, not judged; the experiment\'s own table.', '',
                (read(os.path.join(res, 'tables.md')) or '(not run)').strip(), '']
        tails = read(os.path.join(res, 'tails.md'))
        if tails:
            out += ['### Where the tails sit', '', tails.strip(), '']

    if not any(os.path.isdir(os.path.join(d, x)) for x in ('test01', 'e62', 'pk', 'pins', 'addon')):
        out += ['## Part 2', warn, 'Part 2 has not run.', '']
    else:
        out += ['## TEST-01, a fresh world (part 2)', warn,
                '`node world/run.ts --config <c> --seeds 1..200`, three runs each, each after the idle check. The middle run is the one whose 200 seeds\' time is the median of its three.', '']
        out += test01(os.path.join(d, 'test01'))
        e62 = read(os.path.join(d, 'e62', 'out.txt'))
        out += ['## E-62, a version\'s text (part 2)', warn, 'The bench\'s own lines, each the middle round of nine; judged by its last line.', '',
                '```', (e62 or '(not run)').strip(), '```', '']
        out += ['## PK1 to PK6, the kernel against best (part 2)', warn,
                'Six runs of `perf/kernel-vs-best/run.sh`, as built and with link-time optimisation in turn. Each number is the line\'s median, in the unit of its bar (ns, or the kernel over best); "(over)" marks a run where it went over its bar, and each middle says whether it holds its bar. PK1 and PK2 are read before the kernel\'s cuts, so recorded (owed by 1b\'s end); PK3 to PK6 judged on the middle of three.', '']
        out += pk(os.path.join(d, 'pk'))
        out += ['## The server pins (part 2)', warn,
                '`perf/pins/run.sh <pin>`: three `bare` servers on loopback, both leaders on server 1, `load` clients; three runs a pin, each after the idle check. The middle run is the median of three by the pin\'s reading.', '']
        out += pins(os.path.join(d, 'pins'))
        out += ['## PERF-11, deliveries a core-second at a follower (part 2)', warn]
        out += perf11(os.path.join(d, 'pins'))
        out += ['## RT1, the recorder on against off (part 2)', warn]
        out += rt1(os.path.join(d, 'pins'))
        out += ['## The rows on the addon (part 2)', warn,
                '`perf/addon/run.sh <row>`, each after the idle check: three real servers through the package\'s entry, on the addon built with the test feature `pins`.', '']
        out += addon(os.path.join(d, 'addon'))
        out += ['## TLS both ways (part 2)', warn]
        out += tls(os.path.join(d, 'pins'))
        out += dials(os.path.join(d, 'dials'), warn)
        out += look(os.path.join(d, 'meter'), warn)
        out += sitting(d, warn)
        out += wait(os.path.join(d, 'wait'), warn)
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

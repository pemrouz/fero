"""The dials' runs and their rule (spec/SHELL.md 5.5, "The dials").

  python3 -I perf/dials/judge.py plan <dial>            the runs, one a line: <round> <value> <row> <switch>
  python3 -I perf/dials/judge.py judge <dial> <folder>  each run's reading, then the verdict

<dial> is `threads` (the link threads, on PERF-09 and PERF-11), `ready` (the most bytes of
committed entries one Raft `Ready` hands out, on PERF-09) or `spin` (the kernel thread's idle spin
and the wake's window, on P4's plain case, PERF-08 and PERF-11). A value `code` is the code's own
value, run with no switch (`-`); each other runs with its switch, `PINS_DIALS` for a server pin and
`ADDON_DIALS` for P4. A run's output is `<folder>/<dial>-<value>-<row>-<round>.txt`, as
`perf/pins/run.sh <row>` or, for `p4-real`, `perf/addon/run.sh p4-real` (its plain case, one run)
printed it.

The rule, fixed before any run: a value replaces the code's value only if, on one of its dial's
rows, each of its three runs beats each of the code's value's three, and on each other row of the
dial its median is no worse than the code's value's worst run. Higher is better on PERF-09 and
PERF-11; lower on PERF-08's p99 and P4's p99 with the wake, and there a value's median p50 must also
be no higher than the code's value's highest. If two values pass, the one with the higher PERF-09
median is taken, or for `spin` the one with the lower P4 median. A run that is not a pass by its
row's own stricter reading voids the dial's reading, and the code's value stands.
"""
import os
import re
import sys

ROUNDS = 3
# The code's value first, then the others in the page's order; then the dial's rows.
DIALS = {
    'threads': (['code', '1', '4'], ['perf09', 'perf11']),
    'ready': (['code', '16384', '1048576'], ['perf09']),
    'spin': (['code', 'none', 'long'], ['p4-real', 'perf08', 'perf11']),
}
# The spin's values: spin and wake in us.
SPIN = {'none': (0, 0), 'long': (500, 500)}
# A row's unit, and whether lower is better (then its p50 is guarded too).
ROWS = {
    'perf09': ('writes a second at server 1', False),
    'perf11': ('deliveries a core-second at server 2', False),
    'perf08': ('us, the p99 of a write at server 1', True),
    'p4-real': ('ms, the p99 of a window with the wake at server 1', True),
}

DIALS_LINE = re.compile(r'^server (\d): dials threads (\d+) ready (\d+)(?: spin (\d+) wake (\d+))?(?: hold (\d+))?(?: wait (\d+))?(?: written (\d+) first (\d+))?$', re.M)
STOPPED = re.compile(r'^server (\d): stopped (\S+) blocks (\S+) pauses (\S+) tape-lost (\S+)$', re.M)
P08 = re.compile(r'^perf08: \d+ writes timed at server 1; p50 (\d+) us, p99 (\d+) us, max \d+ us;', re.M)
P09 = re.compile(r'^perf09: answered \d+ over seconds 3 to 13, (\d+) a second, from (\d+) of (\d+) sessions$', re.M)
P09_HELD = re.compile(r'^held: (.*)$', re.M)
P09_ENDED = re.compile(r'^sessions ended: (\d+)$', re.M)
P11 = re.compile(r"^perf11: delivered \d+ over seconds \d+ to \d+, \d+ a second; server 2's CPU \S+ s over them; (\d+) a core-second against 3000000$", re.M)
P11_SAYS = re.compile(r'^perf11: (within its bar|under its bar, a miss|within its bar, but not a pass|not read)(.*) \((.*)\)$', re.M)
P11_BATCH = re.compile(r'^perf11 batches: .*, ([\d.]+) writes a batch \(recorded\)$', re.M)
P4 = re.compile(r'^p4-real plain run 1: with the wake counted p50 ([\d.]+) p99 ([\d.]+) max [\d.]+ ms$', re.M)
P4_SAYS = re.compile(r'^p4-real plain: (p99 with the wake [\d.]+ ms, (within|over) 0.3 ms(.*)|no window.*)$', re.M)
P4_STOP = re.compile(r'^p4-real plain run 1: stop: (.*)$', re.M)


def switch(dial, value):
    if value == 'code':
        return '-'
    if dial == 'spin':
        return 'spin=%d,wake=%d' % SPIN[value]
    return '%s=%s' % (dial, value)


def plan(dial):
    values, rows = DIALS[dial]
    return [(r, v, p, switch(dial, v)) for r in range(1, ROUNDS + 1) for v in values for p in rows]


def said(dial, d):
    """What a server's dials line says of this dial."""
    _, threads, ready, spin, wake = d[:5]
    if dial == 'spin':
        return 'spin %s wake %s' % (spin, wake) if spin else 'unsaid'
    return {'threads': threads, 'ready': ready}[dial]


def want(dial, value):
    return 'spin %d wake %d' % SPIN[value] if dial == 'spin' else value


def read(dial, value, row, text):
    """A run's reading: (number, its p50 or None, what is recorded beside or None, None), or
    (None, None, None, why it is void)."""
    lines = text.rstrip().splitlines()
    if not lines or not lines[-1].startswith('ended '):
        return None, None, None, 'the run did not end'
    if re.search(r'^FAIL', text, re.M):
        return None, None, None, 'a FAIL'
    dials = DIALS_LINE.findall(text)
    if len(dials) != 3:
        return None, None, None, 'not every server said its dials'
    if len(set(d[1:] for d in dials)) != 1:
        return None, None, None, 'the servers ran with different dials'
    ran = said(dial, dials[0])
    if ran == 'unsaid':
        return None, None, None, 'the servers did not say their spin'
    if value != 'code' and ran != want(dial, value):
        return None, None, None, 'the servers ran with %s, not %s' % (ran, want(dial, value))
    if row == 'p4-real':
        stop = P4_STOP.search(text)
        says = P4_SAYS.search(text)
        m = P4.search(text)
        if not stop or stop.group(1) != 'yes':
            return None, None, None, 'a stop not clean'
        if not m or not says or not says.group(2):
            return None, None, None, 'no reading'
        rest = says.group(3)
        if 'but not a pass' in rest or 'a miss;' in rest:
            return None, None, None, 'not a pass: ' + re.sub(r'^.*(but not a pass: |a miss; )', '', rest).replace(' (judged)', '')
        return float(m.group(2)), float(m.group(1)), None, None
    stops = STOPPED.findall(text)
    if len(stops) != 3:
        return None, None, None, 'not every server said its stop'
    if any(b != '0' for _, _, b, _, _ in stops):
        return None, None, None, 'a block'
    if any(t != '0' for *_, t in stops):
        return None, None, None, 'tape bytes lost'
    if row == 'perf08':
        m = P08.search(text)
        if re.search(r'^the load ended badly$', text, re.M):
            return None, None, None, 'the load ended badly'
        if not m:
            return None, None, None, 'no reading'
        return int(m.group(2)), int(m.group(1)), None, None
    if row == 'perf09':
        m = P09.search(text)
        held = P09_HELD.search(text)
        ended = P09_ENDED.search(text)
        if not m or not held or not ended:
            return None, None, None, 'no reading'
        if m.group(2) != m.group(3) or ended.group(1) != m.group(3):
            return None, None, None, 'not every session read or ended'
        if not held.group(1).startswith('none'):
            return None, None, None, 'a session held below its window'
        return int(m.group(1)), None, None, None
    m = P11.search(text)
    says = P11_SAYS.search(text)
    batch = P11_BATCH.search(text)
    if not m or not says:
        return None, None, None, 'no reading'
    if says.group(1) in ('not read', 'within its bar, but not a pass') or says.group(2):
        return None, None, None, 'not a pass' + (': ' + says.group(2).lstrip('; ').replace('; ', ', ') if says.group(2) else '')
    return int(m.group(1)), None, batch.group(1) if batch else '-', None


def median(xs):
    return sorted(xs)[len(xs) // 2]


def judge(dial, folder):
    values, rows = DIALS[dial]
    out = []
    got = {}
    p50 = {}
    beside = {}
    void = []
    short = False
    code = set()
    for r, v, p, _ in plan(dial):
        f = os.path.join(folder, '%s-%s-%s-%d.txt' % (dial, v, p, r))
        try:
            text = open(f, encoding='utf-8', errors='replace').read()
        except OSError:
            text = ''
        if 'short: a check of the runner' in text or 'short: a check of the addon' in text:
            short = True
        if v == 'code':
            code.update(said(dial, d) for d in DIALS_LINE.findall(text))
        n, half, by, why = read(dial, v, p, text) if text else (None, None, None, 'no run')
        if why:
            void.append('%s=%s %s round %d: %s' % (dial, v, p, r, why))
        got.setdefault((v, p), []).append(n)
        p50.setdefault((v, p), []).append(half)
        beside.setdefault((v, p), []).append(by)
    code = code.pop() if len(code) == 1 else '?'
    name = lambda v: '%s (the code\'s)' % code if v == 'code' else ('%s (%s)' % (v, want(dial, v)) if dial == 'spin' else v)
    show = lambda xs: ' '.join('-' if x is None else str(x) for x in xs)
    out.append('dial %s; the code\'s value %s; %d rounds; rows %s' % (dial, code, ROUNDS, ' '.join(rows)))
    if short:
        out.append('short: a check of the runner, not a reading')
    for p in rows:
        unit, lower = ROWS[p]
        out.append('%s, %s, %s is better:' % (p, unit, 'lower' if lower else 'higher'))
        for v in values:
            xs = got[(v, p)]
            med = median(xs) if None not in xs else '-'
            extra = ''
            if lower:
                hs = p50[(v, p)]
                extra = '; p50 %s, median %s' % (show(hs), median(hs) if None not in hs else '-')
            if p == 'perf11':
                extra = '; writes a batch %s (recorded)' % show(beside[(v, p)])
            out.append('  %s: %s; median %s%s' % (name(v), show(xs), med, extra))
    if void:
        out.append('void runs:')
        out += ['  ' + w for w in void]
        out.append('verdict: %s stays %s: a void run voids the reading, and no run is made again' % (dial, code))
        return out, None

    def beats(v, p):
        if ROWS[p][1]:
            return max(got[(v, p)]) < min(got[('code', p)])
        return min(got[(v, p)]) > max(got[('code', p)])

    def no_worse(v, p):
        if ROWS[p][1]:
            return median(got[(v, p)]) <= max(got[('code', p)])
        return median(got[(v, p)]) >= min(got[('code', p)])

    passed = []
    for v in values[1:]:
        guard = [p for p in rows if ROWS[p][1] and median(p50[(v, p)]) > max(p50[('code', p)])]
        wins = [p for p in rows if beats(v, p) and all(no_worse(v, o) for o in rows if o != p)]
        if wins and not guard:
            out.append('%s=%s passes: each run beats each of the code\'s on %s, no worse elsewhere' % (dial, v, ' and '.join(wins)))
            passed.append(v)
        elif wins:
            out.append('%s=%s does not pass: its median p50 is above the code\'s highest on %s' % (dial, v, ' and '.join(guard)))
        elif not any(beats(v, p) for p in rows):
            out.append('%s=%s does not pass: on no row does each run beat each of the code\'s' % (dial, v))
        else:
            worse = [p for p in rows if not no_worse(v, p)]
            out.append('%s=%s does not pass: each run beats each of the code\'s on %s, but its median is worse '
                       'than the code\'s worst on %s' % (dial, v, ' and '.join(p for p in rows if beats(v, p)),
                                                         ' and '.join(worse)))
    if not passed:
        out.append('verdict: %s stays %s' % (dial, code))
        return out, None
    if dial == 'spin':
        best = min(passed, key=lambda v: median(got[(v, 'p4-real')]))
    else:
        best = max(passed, key=lambda v: median(got[(v, 'perf09')]))
    out.append('verdict: %s moves from %s to %s' % (dial, code, name(best)))
    return out, best


def main(argv):
    if len(argv) == 2 and argv[0] == 'plan' and argv[1] in DIALS:
        for r, v, p, s in plan(argv[1]):
            print(r, v, p, s)
        return 0
    if len(argv) == 3 and argv[0] == 'judge' and argv[1] in DIALS:
        lines, _ = judge(argv[1], argv[2])
        print('\n'.join(lines))
        return 0
    sys.stderr.write(__doc__)
    return 2


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))

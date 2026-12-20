"""The dials' runs and their rule (spec/SHELL.md 5.5, "The dials: the picks").

  python3 -I perf/dials/judge.py plan <dial>            the runs, one a line: <round> <value> <pin>
  python3 -I perf/dials/judge.py judge <dial> <folder>  each run's reading, then the verdict

<dial> is `threads` (the link threads, on PERF-09 and PERF-11) or `ready` (the most bytes of
committed entries one Raft `Ready` hands out, on PERF-09). A value `code` is the code's own value,
run with no switch; each other value runs with `PINS_DIALS=<dial>=<value>`. A run's output is
`<folder>/<dial>-<value>-<pin>-<round>.txt`, as `perf/pins/run.sh <pin>` printed it.

The rule, fixed before any run: a value replaces the code's value only if, on one of its dial's
rows, each of its three runs reads above each of the code's value's three, and on each other row
of the dial its median is no lower than the code's value's lowest run. If two values pass, the one
with the higher PERF-09 median is taken. A run that is not a pass by its pin's own stricter reading
voids the dial's reading, and the code's value stands. Higher is better on both rows.
"""
import os
import re
import sys

ROUNDS = 3
# The code's value first, then the others in the page's order.
DIALS = {
    'threads': (['code', '1', '4'], ['perf09', 'perf11']),
    'ready': (['code', '16384', '1048576'], ['perf09']),
}

DIALS_LINE = re.compile(r'^server (\d): dials threads (\d+) ready (\d+)$', re.M)
STOPPED = re.compile(r'^server (\d): stopped (\S+) blocks (\S+) pauses (\S+) tape-lost (\S+)$', re.M)
P09 = re.compile(r'^perf09: answered \d+ over seconds 3 to 13, (\d+) a second, from (\d+) of (\d+) sessions$', re.M)
P09_HELD = re.compile(r'^held: (.*)$', re.M)
P09_ENDED = re.compile(r'^sessions ended: (\d+)$', re.M)
P11 = re.compile(r"^perf11: delivered \d+ over seconds \d+ to \d+, \d+ a second; server 2's CPU \S+ s over them; (\d+) a core-second against 3000000$", re.M)
P11_SAYS = re.compile(r'^perf11: (within its bar|under its bar, a miss|within its bar, but not a pass|not read)(.*) \((.*)\)$', re.M)


def plan(dial):
    values, pins = DIALS[dial]
    return [(r, v, p) for r in range(1, ROUNDS + 1) for v in values for p in pins]


def read(dial, value, pin, text):
    """A run's reading, or why it is void: (number, None) or (None, why)."""
    if not text.rstrip().splitlines() or not text.rstrip().splitlines()[-1].startswith('ended '):
        return None, 'the run did not end'
    dials = DIALS_LINE.findall(text)
    if len(dials) != 3:
        return None, 'not every server said its dials'
    if len(set((t, r) for _, t, r in dials)) != 1:
        return None, 'the servers ran with different dials'
    threads, ready = dials[0][1], dials[0][2]
    if value != 'code' and {'threads': threads, 'ready': ready}[dial] != value:
        return None, 'the servers ran with %s=%s, not %s' % (dial, {'threads': threads, 'ready': ready}[dial], value)
    stops = STOPPED.findall(text)
    if len(stops) != 3:
        return None, 'not every server said its stop'
    if any(b != '0' for _, _, b, _, _ in stops):
        return None, 'a block'
    if any(t != '0' for *_, t in stops):
        return None, 'tape bytes lost'
    if pin == 'perf09':
        m = P09.search(text)
        held = P09_HELD.search(text)
        ended = P09_ENDED.search(text)
        if not m or not held or not ended:
            return None, 'no reading'
        if m.group(2) != m.group(3) or ended.group(1) != m.group(3):
            return None, 'not every session read or ended'
        if not held.group(1).startswith('none'):
            return None, 'a session held below its window'
        return int(m.group(1)), None
    m = P11.search(text)
    says = P11_SAYS.search(text)
    if not m or not says:
        return None, 'no reading'
    if says.group(1) in ('not read', 'within its bar, but not a pass') or says.group(2):
        return None, 'not a pass' + (': ' + says.group(2).lstrip('; ').replace('; ', ', ') if says.group(2) else '')
    return int(m.group(1)), None


def code_value(dial, texts):
    seen = set()
    for t in texts:
        for _, threads, ready in DIALS_LINE.findall(t):
            seen.add({'threads': threads, 'ready': ready}[dial])
    return seen.pop() if len(seen) == 1 else '?'


def median(xs):
    return sorted(xs)[len(xs) // 2]


def judge(dial, folder):
    values, pins = DIALS[dial]
    out = []
    got = {}
    void = []
    short = False
    code_texts = []
    for r, v, p in plan(dial):
        f = os.path.join(folder, '%s-%s-%s-%d.txt' % (dial, v, p, r))
        try:
            text = open(f, encoding='utf-8', errors='replace').read()
        except OSError:
            text = ''
        if 'short: a check of the runner' in text:
            short = True
        if v == 'code':
            code_texts.append(text)
        n, why = read(dial, v, p, text) if text else (None, 'no run')
        if why:
            void.append('%s=%s %s round %d: %s' % (dial, v, p, r, why))
        got.setdefault((v, p), []).append(n)
    code = code_value(dial, code_texts)
    name = lambda v: '%s (the code\'s)' % code if v == 'code' else v
    out.append('dial %s; the code\'s value %s; %d rounds; rows %s' % (dial, code, ROUNDS, ' '.join(pins)))
    if short:
        out.append('short: a check of the runner, not a reading')
    for p in pins:
        unit = 'writes a second at server 1' if p == 'perf09' else 'deliveries a core-second at server 2'
        out.append('%s, %s:' % (p, unit))
        for v in values:
            xs = got[(v, p)]
            shown = ' '.join('-' if x is None else str(x) for x in xs)
            med = median(xs) if None not in xs else None
            out.append('  %s: %s; median %s' % (name(v), shown, '-' if med is None else med))
    if void:
        out.append('void runs:')
        out += ['  ' + w for w in void]
        out.append('verdict: %s stays %s: a void run voids the reading, and no run is made again' % (dial, code))
        return out, None
    passed = []
    for v in values[1:]:
        wins = []
        for p in pins:
            if min(got[(v, p)]) > max(got[('code', p)]):
                others = [o for o in pins if o != p]
                if all(median(got[(v, o)]) >= min(got[('code', o)]) for o in others):
                    wins.append(p)
        if wins:
            out.append('%s=%s passes: each run above each of the code\'s on %s, no lower elsewhere' % (dial, v, ' and '.join(wins)))
            passed.append(v)
        else:
            out.append('%s=%s does not pass' % (dial, v))
    if not passed:
        out.append('verdict: %s stays %s' % (dial, code))
        return out, None
    best = max(passed, key=lambda v: median(got[(v, 'perf09')]))
    out.append('verdict: %s moves from %s to %s' % (dial, code, best))
    return out, best


def main(argv):
    if len(argv) >= 2 and argv[0] == 'plan' and argv[1] in DIALS and len(argv) == 2:
        for r, v, p in plan(argv[1]):
            print(r, v, p)
        return 0
    if len(argv) == 3 and argv[0] == 'judge' and argv[1] in DIALS:
        lines, _ = judge(argv[1], argv[2])
        print('\n'.join(lines))
        return 0
    sys.stderr.write(__doc__)
    return 2


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))

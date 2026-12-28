"""Reads the runs perf/pins/turns.sh made (spec/SHELL.md 5.5, "Turns of builds and thread
settings").

  python3 -I perf/pins/turns.py <out> <pin> <rounds> <form>...

Each form's readings, round by round, with what voids a run beside it; each form against the base
of its own kind (`base` for a plain form, `base+meter` for a metered one, `base+own` for one whose
measured server had half the processors alone), when it ran: the form's middle not worse than the
worst of the base's runs (PERF-08's p99, P4's p99 with the wake, the kernel step's p99 and the
time inside takes, lower is better; PERF-09's writes a second and PERF-11's deliveries a
core-second, higher is better), and whether each of the form's runs beats each of the base's
(the dials' rule's one row, 5.5's "The dials"). On PERF-08 and P4's plain case, also the form's
middle p50 against the highest of the base's (a cut round's guard, 5.5's "What is owed"). A void
run in either form leaves that comparison not judged. With TURNS_CHAIN=1, each form is held
against the form of its kind before it in the list instead: a round's steps, each against the one
before. For P4's batch line, each form's runs of a
case pooled, as one runner pools its three, against its bar of 0.3 ms. With `one+meter` and `group+meter` or `shared+meter`, (a) to (c) by `look.py split`.
"""
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.dont_write_bytecode = True
sys.path.insert(0, HERE)
import look  # noqa: E402

# A pin's reading: (pattern, its unit, whether lower is better). A pattern with two groups reads a
# case and its value.
READ = {
    'perf08': (r'^perf08: \d+ writes timed at server 1; p50 \d+ us, p99 (\d+) us', 'us, p99', True),
    'perf08-load': (r'^perf08-load: \d+ writes timed at server 1; p50 \d+ us, p99 (\d+) us', 'us, p99', True),
    'perf09': (r'^perf09: answered \d+ over seconds \d+ to \d+, (\d+) a second', 'writes a second', False),
    'perf09-writer': (r'^perf09-writer: answered \d+ over seconds \d+ to \d+, (\d+) a second', 'writes a second', False),
    'perf11': (r'^perf11: delivered \d+ .*; (\d+) a core-second against', 'a core-second', False),
    'addon:p4-real': (r'^p4-real (\w+) run \d+: with the wake counted p50 [\d.]+ p99 ([\d.]+) max', 'ms, p99 with the wake', True),
    'addon:kernel-step': (r'^kernel-step (\w+) run \d+: kernel step \(server 1, its life\) \d+ steps, p50 [\d.]+ p99 ([\d.]+) max', 'ms, the kernel step\'s p99', True),
    'addon:line': (r'^line (\w+) run \d+: takes \d+, [\d.]+ ms inside them, ([\d.]+) % of the windows', '% of the windows inside takes', True),
}
# The p50 a cut round guards: (pattern, its unit), each pattern reading a case and its value.
P50 = {
    'perf08': (r'^perf08: \d+ writes timed at server 1; ()p50 (\d+) us', 'us'),
    'addon:p4-real': (r'^p4-real (plain) run \d+: with the wake counted p50 ([\d.]+) p99', 'ms with the wake'),
}
# Recorded beside a run's reading.
BESIDE = {
    'perf11': r'^perf11 batches: .* ([\d.]+) writes a batch',
    'addon:line': r'^line \w+ run \d+: takes .*; a take (p50 [\d.]+ us p99 [\d.]+ us)',
}
P4_BAR = 0.3
BUCKETS = re.compile(r'^p4-real (\w+) run \d+: wake-buckets((?: \d+:\d+)*)$', re.M)


def voids(text):
    """What makes a run no reading: its status, a short check, a FAIL, a block, tape lost, a session held, a run that is no pass."""
    why = []
    m = re.search(r'^status (\d+)$', text, re.M)
    if m and m.group(1) != '0':
        why.append('status %s' % m.group(1))
    if re.search(r'^short: a check of the runner', text, re.M):
        why.append('a short check, not a reading')
    if re.search(r'^FAIL', text, re.M):
        why.append('FAIL')
    if re.search(r'^no lock, no wait: blocks (?!0 )', text, re.M):
        why.append('a block')
    if re.search(r'^the recorder: (tape lost \d+ bytes, so|a server did not say)', text, re.M):
        why.append('tape lost')
    if re.search(r'^held: \d+ sessions below', text, re.M):
        why.append('a session held')
    if re.search(r'(but not a pass|no reading|not a pass:|a miss; )', text):
        why.append('not a pass by its own reading')
    if re.search(r'run \d+: stop: (?!yes$)', text, re.M):
        why.append('a stop not clean')
    return why


def middle(xs):
    return look.middle(xs)


def num(v):
    """A reading as it was printed, without an exponent: 1100000, 0.0505."""
    return '%.10g' % v


def parts(form):
    """A form's setting and its kind: ('one', '+meter')."""
    for kind in ('+meter', '+own'):
        if form.endswith(kind):
            return form[:-len(kind)], kind
    return form, ''


def pooled_p99(counts):
    """The p99 (ms) of 0.5 us buckets pooled, as perf/addon/run.sh's `pooled` reads them."""
    n = sum(counts.values())
    if n == 0:
        return None
    want = max(1, -(-n * 990000 // 1000000))
    seen = 0
    for i in sorted(counts):
        seen += counts[i]
        if seen >= want:
            return (i + 1) * 0.0005
    return None


def main(argv):
    if len(argv) < 4:
        sys.stderr.write(__doc__)
        return 2
    out, pin, rounds, forms = argv[0], argv[1], int(argv[2]), argv[3:]
    print('turns: %s, %d rounds of: %s' % (pin, rounds, ' '.join(forms)))
    rule = READ.get(pin)
    got = {}
    void = {}
    pools = {}
    p50s = {}
    for form in forms:
        f, kind = parts(form)
        name = f + kind.replace('+', '-')
        for r in range(1, rounds + 1):
            path = os.path.join(out, '%s-%d.txt' % (name, r))
            try:
                text = open(path, errors='replace').read()
            except OSError:
                print('turns %s round %d: no output' % (form, r))
                void.setdefault(form, []).append('round %d not run' % r)
                continue
            why = voids(text)
            if why:
                void.setdefault(form, []).append('round %d: %s' % (r, ', '.join(why)))
            built = re.search(r'^build: (.*)$', text, re.M)
            dials = re.search(r'^dials: (.*)$', text, re.M)
            ran = sorted(set(re.findall(r'^server \d: kernel threads: (.*)$', text, re.M)))
            cpus = sorted(set(re.findall(r'^server (\d): processors (\S+)$', text, re.M) or re.findall(r'^\S+ \w+ run \d+: server (1)\'s processors (\S+)$', text, re.M)))
            values = []
            if rule:
                for m in re.finditer(rule[0], text, re.M):
                    case = m.group(1) if m.re.groups == 2 else ''
                    v = float(m.group(m.re.groups))
                    values.append((case, v))
                    got.setdefault((form, case), []).append(v)
            if pin in P50:
                for m in re.finditer(P50[pin][0], text, re.M):
                    p50s.setdefault((form, m.group(1)), []).append(float(m.group(2)))
            beside = re.findall(BESIDE[pin], text, re.M) if pin in BESIDE else []
            for case, b in BUCKETS.findall(text):
                c = pools.setdefault((form, case), [{}, 0])
                c[1] += 1
                for kv in b.split():
                    i, n = kv.split(':')
                    c[0][int(i)] = c[0].get(int(i), 0) + int(n)
            print('turns %s round %d: %s%s; build: %s%s; kernel threads %s%s%s' % (
                form, r, ', '.join('%s%s' % (c + ' ' if c else '', num(v)) for c, v in values) or 'no reading',
                ' (beside: %s)' % ', '.join(beside) if beside else '',
                built.group(1) if built else 'unsaid', '; dials ' + dials.group(1) if dials else '', ' and '.join(ran) or 'unsaid',
                '; processors ' + ', '.join('server %s %s' % c for c in cpus) if cpus else '',
                '; void: ' + ', '.join(why) if why else ''))
    if rule:
        unit, lower = rule[1], rule[2]
        for (form, case), vs in sorted(got.items()):
            print('turns %s%s: middle %s %s, of %s' % (form, ' ' + case if case else '', num(middle(vs)), unit, ', '.join(num(v) for v in vs)))
        chain = os.environ.get('TURNS_CHAIN') == '1'
        for i, form in enumerate(forms):
            f, kind = parts(form)
            base = 'base' + kind
            if chain:
                before = [g for g in forms[:i] if parts(g)[1] == kind]
                base = before[-1] if before else form
            if f == 'base' or base == form or base not in forms:
                continue
            for (f2, case), vs in sorted(got.items()):
                if f2 != form:
                    continue
                bs = got.get((base, case))
                label = 'turns %s%s against %s' % (form, ' ' + case if case else '', base)
                if not bs:
                    print('%s: not judged, no base reading' % label)
                    continue
                if void.get(form) or void.get(base):
                    print('%s: not judged, a void run (%s)' % (label, '; '.join('%s %s' % (g, w) for g in (form, base) for w in void.get(g, []))))
                    continue
                m, worst = middle(vs), (max(bs) if lower else min(bs))
                ok = m <= worst if lower else m >= worst
                print('%s: middle %s against the base\'s worst %s %s, %s is better: %s' % (
                    label, num(m), num(worst), unit, 'lower' if lower else 'higher', 'not worse' if ok else 'worse'))
                # The dials' rule's one row (5.5, "The dials"), which a cut round's row is held to.
                beats = max(vs) < min(bs) if lower else min(vs) > max(bs)
                print('%s: each run beats each of the base\'s: %s' % (label, 'yes' if beats else 'no'))
                ps, bp = p50s.get((form, case)), p50s.get((base, case))
                if ps and bp:
                    print('%s, p50: middle %s against the base\'s highest %s %s: %s' % (
                        label, num(middle(ps)), num(max(bp)), P50[pin][1], 'no higher' if middle(ps) <= max(bp) else 'higher'))
    for (form, case), (counts, runs) in sorted(pools.items()):
        p99 = pooled_p99(counts)
        label = 'turns %s %s: the wake counted, pooled over %d runs' % (form, case, runs)
        if p99 is None:
            print('%s: no window' % label)
        elif void.get(form):
            print('%s: p99 %.4f ms; not judged, a void run' % (label, p99))
        else:
            print('%s: p99 %.4f ms, %s' % (label, p99, 'within %g ms' % P4_BAR if p99 <= P4_BAR else 'over %g ms, a miss' % P4_BAR))
    dirs = lambda f: [os.path.join(out, '%s-meter-%d' % (f, r)) for r in range(1, rounds + 1)]
    for other in ('group', 'shared'):
        if 'one+meter' in forms and other + '+meter' in forms:
            for ln in look.split(dirs('one'), dirs(other), other):
                print(ln)
    for form, why in void.items():
        print('turns %s: void runs: %s' % (form, '; '.join(why)))
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))

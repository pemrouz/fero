"""Reads the runs perf/pins/turns.sh made (spec/SHELL.md 2.15 item 8, and 5.5, "The look at a thread
a group: what `perf/` reads, the picks").

  python3 -I perf/pins/turns.py <out> <pin> <rounds> <form>...

Each form's readings, round by round, with what voids a run beside it; each form against `base`,
when it ran, by item 8's reading: the form's middle not worse than the worst of the base's runs
(PERF-08's p99 and P4's p99 with the wake, lower is better; PERF-09's writes a second and PERF-11's
deliveries a core-second, higher is better). A void run in either form leaves that comparison not
judged. With `one+meter` and `group+meter`, (a) to (c) by `look.py split`.
"""
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.dont_write_bytecode = True
sys.path.insert(0, HERE)
import look  # noqa: E402

# A pin's reading: (pattern, the group that holds it, its unit, whether lower is better).
READ = {
    'perf08': (r'^perf08: \d+ writes timed at server 1; p50 \d+ us, p99 (\d+) us', 'us, p99', True),
    'perf08-load': (r'^perf08-load: \d+ writes timed at server 1; p50 \d+ us, p99 (\d+) us', 'us, p99', True),
    'perf09': (r'^perf09: answered \d+ over seconds \d+ to \d+, (\d+) a second', 'writes a second', False),
    'perf09-writer': (r'^perf09-writer: answered \d+ over seconds \d+ to \d+, (\d+) a second', 'writes a second', False),
    'perf11': (r'^perf11: delivered \d+ .*; (\d+) a core-second against', 'a core-second', False),
    'addon:p4-real': (r'^p4-real (\w+) run \d+: with the wake counted p50 [\d.]+ p99 ([\d.]+) max', 'ms, p99 with the wake', True),
    'addon:kernel-step': (r'^kernel-step (\w+) run \d+: kernel step \(server 1, its life\) \d+ steps, p50 [\d.]+ p99 ([\d.]+) max', 'ms, the kernel step\'s p99', True),
}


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


def main(argv):
    if len(argv) < 4:
        sys.stderr.write(__doc__)
        return 2
    out, pin, rounds, forms = argv[0], argv[1], int(argv[2]), argv[3:]
    print('turns: %s, %d rounds of: %s' % (pin, rounds, ' '.join(forms)))
    rule = READ.get(pin)
    got = {}
    void = {}
    for form in forms:
        f = form.replace('+meter', '')
        name = f + ('-meter' if '+meter' in form else '')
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
            ran = sorted(set(re.findall(r'^server \d: kernel threads: (.*)$', text, re.M)))
            values = []
            if rule:
                for m in re.finditer(rule[0], text, re.M):
                    case = m.group(1) if m.re.groups == 2 else ''
                    v = float(m.group(m.re.groups))
                    values.append((case, v))
                    got.setdefault((form, case), []).append(v)
            print('turns %s round %d: %s; build: %s; kernel threads %s%s' % (
                form, r, ', '.join('%s%g' % (c + ' ' if c else '', v) for c, v in values) or 'no reading',
                built.group(1) if built else 'unsaid', ' and '.join(ran) or 'unsaid',
                '; void: ' + ', '.join(why) if why else ''))
    if rule:
        unit, lower = rule[1], rule[2]
        for (form, case), vs in sorted(got.items()):
            print('turns %s%s: middle %g %s, of %s' % (form, ' ' + case if case else '', middle(vs), unit, ', '.join('%g' % v for v in vs)))
        if 'base' in forms:
            for form in forms:
                if form == 'base':
                    continue
                for (f2, case), vs in sorted(got.items()):
                    if f2 != form:
                        continue
                    bs = got.get(('base', case))
                    label = 'turns %s%s against base' % (form, ' ' + case if case else '')
                    if not bs:
                        print('%s: not judged, no base reading' % label)
                        continue
                    if void.get(form) or void.get('base'):
                        print('%s: not judged, a void run (%s)' % (label, '; '.join(void.get(form, []) + void.get('base', []))))
                        continue
                    m, worst = middle(vs), (max(bs) if lower else min(bs))
                    ok = m <= worst if lower else m >= worst
                    print('%s: middle %g against the base\'s worst %g %s, %s is better: %s' % (
                        label, m, worst, unit, 'lower' if lower else 'higher', 'not worse' if ok else 'worse'))
    if 'one+meter' in forms and 'group+meter' in forms:
        dirs = lambda f: [os.path.join(out, '%s-meter-%d' % (f, r)) for r in range(1, rounds + 1)]
        for ln in look.split(dirs('one'), dirs('group')):
            print(ln)
    for form, why in void.items():
        print('turns %s: void runs: %s' % (form, '; '.join(why)))
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))

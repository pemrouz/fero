#!/usr/bin/env python3
"""The laptop's idle check and its Windows logger (spec/SHELL.md 5.5, "Part 1 as built").

  idle.py full                 wait until the laptop is idle: twelve samples 5 s apart, each with
                               WSL2's 1-minute load under 0.5 and Windows's processor time over
                               those 5 s under 10 %, on mains power; at most ten minutes
  idle.py quick                wait until the logger's last two Windows samples are under 10 %;
                               at most ten minutes
  idle.py log-start <step>     start the logger: Windows's processor time each 5 s, to
                               $LAP_OUT/wincpu/<step>.csv
  idle.py log-stop <step>      stop it
  idle.py selftest             the parsing and the rules, on made-up samples

The clock is checked too: WSL2's steady and wall clocks against its raw counter, which no time
service adjusts, over each full check and over each step's whole span (log-start to log-stop).
Either off by more than 0.1 % of the span, or 0.1 s when that is more, stops the step at once
with "the clock is off", exit 75: a time service that speeds or steps the clock makes every time
a run takes wrong (spec/SHELL.md 5.5, "Part 1 as built", the clock).

Exit 0 when idle. When the wait runs out it writes $LAP_OUT/stopped (why, and the samples) and
exits 75, so the step stops and part 1 can be started again. Every check adds one line to
$LAP_OUT/idle.jsonl. Nothing goes to stdout: P4's runs write their readings there.

CLOUD=1 names a dry run on a Linux box with no Windows: the Windows half and the power check
are skipped, and the line says so. WIN_COUNTER names the counter on a Windows whose counters are
not in English.
"""
import json, os, re, select, subprocess, sys, time

LOAD_MAX = 0.5          # WSL2's 1-minute load, each sample
WIN_MAX = 10.0          # Windows's processor time, % over each 5 s sample
SAMPLES = 12            # 12 x 5 s = 60 s
EVERY = 5               # seconds between samples
WAIT = 600              # at most ten minutes
CLOCK_MAX = 0.001       # the steady and wall clocks against the raw counter: 0.1 % of the span,
CLOCK_FLOOR = 0.1       # or 0.1 s when that is more
COUNTER = os.environ.get('WIN_COUNTER', r'\Processor(_Total)\% Processor Time')
CLOUD = os.environ.get('CLOUD') == '1'
OUT = os.environ.get('LAP_OUT', '')
STEP = os.environ.get('LAP_STEP', '')


def err(*a):
    print(*a, file=sys.stderr, flush=True)


def loadavg():
    return float(open('/proc/loadavg').read().split()[0])


def win_value(line):
    """One typeperf CSV line, '"12/17/2026 17:00:05.123","3.456"', to its number, or None for a
    header or a message line. A comma as the decimal mark is read too."""
    m = re.match(r'^"([^"]*)","([^"]*)"\s*$', line.strip())
    if not m:
        return None
    try:
        return float(m.group(2).replace(',', '.'))
    except ValueError:
        return None


def typeperf(count):
    return subprocess.Popen(['typeperf.exe', COUNTER, '-si', str(EVERY), '-sc', str(count)],
                            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors='replace')


def power():
    """Windows's power line ('Online', 'Offline' or 'Unknown') and how many batteries it has."""
    r = subprocess.run(['powershell.exe', '-NoProfile', '-NonInteractive', '-Command',
                        'Add-Type -AssemblyName System.Windows.Forms; '
                        '$s = [System.Windows.Forms.SystemInformation]::PowerStatus.PowerLineStatus; '
                        '$b = @(Get-CimInstance Win32_Battery).Count; "$s $b"'],
                       capture_output=True, text=True, errors='replace', timeout=60)
    out = r.stdout.split()
    return (out[0] if out else ''), (int(out[1]) if len(out) > 1 and out[1].isdigit() else -1)


def power_ok(status, batteries):
    """On mains: Windows says so, or the machine has no battery and does not say it is off mains."""
    return status == 'Online' or (batteries == 0 and status != 'Offline')


def record(line):
    if OUT:
        os.makedirs(OUT, exist_ok=True)
        with open(os.path.join(OUT, 'idle.jsonl'), 'a') as f:
            f.write(json.dumps(line) + '\n')


def stop(line, why, head='not idle'):
    line['idle'] = False
    line['why'] = why
    record(line)
    if OUT:
        # A second stop on the way out (a logger stopped by the cleanup) adds to the first's reason.
        with open(os.path.join(OUT, 'stopped'), 'a') as f:
            f.write('%s at step %s: %s\n%s\n' % (head, line.get('step', STEP), why, json.dumps(line)))
    err('stopped: %s (waited %d s); start part 1 again once that is put right' % (why, line.get('waited_s', 0)))
    sys.exit(75)


def clocks():
    """The raw counter, the steady clock and the wall clock, read together, in seconds."""
    return [time.clock_gettime(time.CLOCK_MONOTONIC_RAW), time.clock_gettime(time.CLOCK_MONOTONIC),
            time.clock_gettime(time.CLOCK_REALTIME)]


def clock_off(a, b):
    """Between two readings: the raw counter's span, and how far the steady and the wall clocks
    moved past it (negative: behind it), in seconds."""
    span = b[0] - a[0]
    return {'span_s': round(span, 3), 'steady_off_s': round((b[1] - a[1]) - span, 4),
            'wall_off_s': round((b[2] - a[2]) - span, 4)}


def clock_bad(off):
    room = max(CLOCK_MAX * off['span_s'], CLOCK_FLOOR)
    return abs(off['steady_off_s']) > room or abs(off['wall_off_s']) > room


def clock_check(line, a):
    """Record the clock since reading a in the line, and stop if it is off."""
    off = clock_off(a, clocks())
    line['clock'] = off
    if clock_bad(off):
        stop(line, 'over %.1f s the steady clock moved %+.3f s and the wall clock %+.3f s '
             'past the raw counter, against at most %.1f s; nothing this step timed can be read, so put the '
             'clock right (a time service in the distribution?) and start the part again'
             % (off['span_s'], off['steady_off_s'], off['wall_off_s'], max(CLOCK_MAX * off['span_s'], CLOCK_FLOOR)),
             head='the clock is off')


def judge_full(samples):
    """How many samples at the end of the list are all good: (load, win) pairs, win None on the cloud."""
    run = 0
    for load, win in samples:
        good = load < LOAD_MAX and (win is None or win < WIN_MAX)
        run = run + 1 if good else 0
    return run


def bursty(arrivals):
    """Samples that came closer together than 0.8 of their spacing: typeperf's output was held back
    and let out in a burst, so their times are not when they were taken."""
    return any(b - a < 0.8 * EVERY for a, b in zip(arrivals, arrivals[1:]))


def timed_lines(p, timeout):
    """typeperf's lines as they come, and None after each `timeout` seconds with no line."""
    fd, buf = p.stdout.fileno(), b''
    while True:
        r, _, _ = select.select([fd], [], [], timeout)
        if not r:
            yield None
            continue
        chunk = os.read(fd, 4096)
        if not chunk:
            return
        buf += chunk
        while b'\n' in buf:
            l, buf = buf.split(b'\n', 1)
            yield l.decode(errors='replace')


def window(deadline, line):
    """WSL2's load and Windows's processor time, a sample each 5 s as typeperf gives Windows's,
    until the last twelve are all good or the deadline passes."""
    samples, arrivals = [], []
    p = typeperf(max(1, int(deadline - time.time()) // EVERY + 2))
    t0 = time.monotonic()
    try:
        for raw in timed_lines(p, 3 * EVERY):
            if raw is None:
                stop(line, 'typeperf.exe gave no sample for 15 s (%s): its output is held back, so the '
                     'idle check cannot be read here; on a Windows not in English set WIN_COUNTER'
                     % line.get('typeperf', '%d samples so far' % len(samples)))
            v = win_value(raw)
            if v is None:
                if 'rror' in raw:
                    line['typeperf'] = raw.strip()
                continue
            arrivals.append(time.monotonic() - t0)
            samples.append((loadavg(), round(v, 2)))
            if bursty(arrivals):
                stop(line, 'typeperf.exe\'s samples came in a burst (at %s s): its output is held back, so '
                     'the 60 s window cannot be read here' % [round(a, 1) for a in arrivals[-3:]])
            if judge_full(samples) >= SAMPLES or time.time() >= deadline:
                break
    finally:
        if p.poll() is None:
            p.terminate()
        p.wait()
    return samples


def full():
    c0 = clocks()
    t0 = time.time()
    deadline = t0 + WAIT
    line = {'check': 'full', 'step': STEP, 'at': time.strftime('%Y-%m-%dT%H:%M:%S'), 'cloud': CLOUD}
    samples = []
    if CLOUD:
        while time.time() < deadline:
            time.sleep(EVERY)
            samples.append((loadavg(), None))
            if judge_full(samples) >= SAMPLES:
                break
    else:
        while True:
            # On mains before the window and again after it; off mains, wait within the ten minutes.
            status, batteries = power()
            line['power'] = [status, batteries]
            if power_ok(status, batteries) and judge_full(samples) >= SAMPLES:
                break
            line['waited_s'] = round(time.time() - t0)
            if time.time() >= deadline:
                if not power_ok(status, batteries):
                    stop(line, 'not on mains power for ten minutes (Windows says %s, %d batteries)' % (status, batteries))
                break
            if not power_ok(status, batteries):
                samples = []
                time.sleep(30)
                continue
            samples = window(deadline, line)
    line['waited_s'] = round(time.time() - t0)
    line['samples'] = samples[-SAMPLES:]
    clock_check(line, c0)
    if judge_full(samples) < SAMPLES:
        stop(line, 'ten minutes without 60 s of WSL2 load under %.1f and Windows under %d %%' % (LOAD_MAX, WIN_MAX))
    line['idle'] = True
    record(line)


def log_path(step):
    return os.path.join(OUT, 'wincpu', step + '.csv')


def logged(step):
    """The logger's samples so far, and how old its file is."""
    p = log_path(step)
    if not os.path.exists(p):
        return [], None
    vals = [v for v in (win_value(l) for l in open(p, errors='replace')) if v is not None]
    return vals, time.time() - os.path.getmtime(p)


def quick_ok(vals, age):
    return age is not None and age < 3 * EVERY and len(vals) >= 2 and all(v < WIN_MAX for v in vals[-2:])


def quick():
    t0 = time.time()
    line = {'check': 'quick', 'step': STEP, 'at': time.strftime('%Y-%m-%dT%H:%M:%S'), 'cloud': CLOUD}
    if CLOUD:
        line['idle'] = True
        record(line)
        return
    while True:
        vals, age = logged(STEP)
        if quick_ok(vals, age):
            break
        if time.time() - t0 >= WAIT:
            line['waited_s'] = round(time.time() - t0)
            line['last'] = vals[-2:]
            stop(line, 'ten minutes without two Windows samples under %d %% (logger age %s s)' % (WIN_MAX, age and round(age)))
        time.sleep(1)
    line['waited_s'] = round(time.time() - t0)
    line['last'] = vals[-2:]
    line['idle'] = True
    record(line)


def clock_path(step):
    return os.path.join(OUT, 'wincpu', step + '.clock')


def log_start(step):
    os.makedirs(os.path.join(OUT, 'wincpu'), exist_ok=True)
    with open(clock_path(step), 'w') as f:   # the step's span starts here, on the cloud too
        json.dump(clocks(), f)
    if CLOUD:
        return
    f = open(log_path(step), 'w')     # a step started again logs afresh
    # Bounded, so a logger the stop cannot reach ends by itself: six hours at 5 s.
    p = subprocess.Popen(['typeperf.exe', COUNTER, '-si', str(EVERY), '-sc', '4320'],
                         stdout=f, stderr=subprocess.STDOUT, start_new_session=True)
    open(log_path(step)[:-4] + '.pid', 'w').write(str(p.pid))
    # Its first two samples must reach the file as they are taken, or the quick check could never pass.
    t0 = time.time()
    while len(logged(step)[0]) < 2:
        if time.time() - t0 > 6 * EVERY:
            log_stop(step)
            stop({'check': 'logger', 'step': step, 'at': time.strftime('%Y-%m-%dT%H:%M:%S'), 'waited_s': round(time.time() - t0)},
                 'the logger\'s samples did not reach %s within 30 s: typeperf.exe\'s output is held back' % log_path(step))
        time.sleep(1)


def log_stop(step):
    pidf = log_path(step)[:-4] + '.pid'
    if not CLOUD and os.path.exists(pidf):
        try:
            os.kill(int(open(pidf).read()), 15)
        except (ProcessLookupError, ValueError):
            pass
        os.remove(pidf)
    # The step's whole span, read against the raw counter: a step on a clock that was off is not done.
    cf = clock_path(step)
    if os.path.exists(cf):
        try:
            a = json.load(open(cf))
        except ValueError:
            a = None
        os.remove(cf)
        if a:
            line = {'check': 'clock', 'step': step, 'at': time.strftime('%Y-%m-%dT%H:%M:%S'), 'cloud': CLOUD}
            clock_check(line, a)
            line['idle'] = True
            record(line)


def selftest():
    assert win_value('"(PDH-CSV 4.0)","\\\\HOST\\Processor(_Total)\\% Processor Time"') is None
    assert win_value('"12/17/2026 17:00:05.123","3.456"\r\n') == 3.456
    assert win_value('"17.12.2026 17:00:05.123","3,456"') == 3.456
    assert win_value('The command completed successfully.') is None
    assert win_value('"12/17/2026 17:00:05.123"," "') is None
    ok = [(0.1, 2.0)] * 12
    assert judge_full(ok) == 12
    assert judge_full([(0.1, 2.0)] * 11) == 11
    assert judge_full([(0.1, 2.0)] * 6 + [(0.6, 2.0)] + [(0.1, 2.0)] * 11) == 11, 'a load over 0.5 starts the 60 s again'
    assert judge_full([(0.1, 2.0)] * 6 + [(0.1, 10.0)] + [(0.1, 2.0)] * 12) == 12, 'a Windows sample at 10 % starts again'
    assert judge_full([(0.49, 9.99)] * 12) == 12
    assert judge_full([(0.5, None)] * 12) == 0, 'the cloud reads the load alone, and 0.5 is not under 0.5'
    assert quick_ok([1.0, 2.0], 4) and not quick_ok([1.0, 12.0], 4) and not quick_ok([2.0], 4)
    assert not quick_ok([1.0, 2.0], 30), 'a logger that stopped writing is not read as idle'
    assert not quick_ok([], None)
    assert power_ok('Online', 1) and power_ok('Online', 0) and power_ok('Unknown', 0)
    assert not power_ok('Offline', 1) and not power_ok('Unknown', 1) and not power_ok('Offline', 0) and not power_ok('', -1)
    assert not bursty([5.0, 10.1, 15.0, 20.2]) and not bursty([5.0])
    assert bursty([5.0, 10.0, 10.1]), 'two samples 0.1 s apart were held back'
    z = [0.0, 100.0, 1000.0]
    at = lambda raw, steady, wall: [raw, 100.0 + steady, 1000.0 + wall]
    assert clock_off(z, at(60, 60, 60)) == {'span_s': 60, 'steady_off_s': 0, 'wall_off_s': 0}
    assert not clock_bad(clock_off(z, at(60, 60.03, 60.03))), 'a time service\'s own slew, 0.05 %, is not off'
    assert clock_bad(clock_off(z, at(60, 66, 66))), 'the first sitting\'s clock, 10 % fast'
    assert clock_bad(clock_off(z, at(60, 60.01, 57.5))), 'a wall clock stepped back 2.5 s'
    assert clock_bad(clock_off(z, at(60, 59.8, 60))), 'a steady clock 0.2 s slow'
    assert not clock_bad(clock_off(z, at(2, 2.08, 1.95))), 'under 0.1 s on a short span'
    assert clock_bad(clock_off(z, at(1000, 1001.2, 1000))) and not clock_bad(clock_off(z, at(1000, 1000.9, 999.1)))
    a = clocks()
    time.sleep(0.2)
    assert not clock_bad(clock_off(a, clocks())), 'this box\'s own clock, read twice'
    print('ok idle selftest')


if __name__ == '__main__':
    a = sys.argv[1:]
    if not a:
        print(__doc__); sys.exit(2)
    {'full': full, 'quick': quick, 'selftest': selftest}.get(a[0], lambda: None)()
    if a[0] == 'log-start':
        log_start(a[1])
    elif a[0] == 'log-stop':
        log_stop(a[1])
    elif a[0] not in ('full', 'quick', 'selftest'):
        print(__doc__); sys.exit(2)

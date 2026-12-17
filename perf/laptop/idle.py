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


def stop(line, why):
    line['idle'] = False
    line['why'] = why
    record(line)
    if OUT:
        with open(os.path.join(OUT, 'stopped'), 'w') as f:
            f.write('not idle at step %s: %s\n%s\n' % (STEP, why, json.dumps(line)))
    err('stopped: %s (waited %d s); start part 1 again once that is put right' % (why, line.get('waited_s', 0)))
    sys.exit(75)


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


def log_start(step):
    if CLOUD:
        return
    os.makedirs(os.path.join(OUT, 'wincpu'), exist_ok=True)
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
    if CLOUD:
        return
    pidf = log_path(step)[:-4] + '.pid'
    if os.path.exists(pidf):
        try:
            os.kill(int(open(pidf).read()), 15)
        except (ProcessLookupError, ValueError):
            pass
        os.remove(pidf)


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

#!/usr/bin/env python3
"""The laptop's floors (spec/SHELL.md 5.5, part 1 item 1; "Part 1 as built").

  floors.py fio <name> <run> <json> <loadavg>   one fio run -> one JSON line (as E-01's summarize.py reads it)
  floors.py rtt <run> <loadavg>                 the round trip's JSON line on stdin -> one JSON line
  floors.py c <dir>                             <dir>/fio.jsonl and rtt.jsonl -> <dir>/C.json, and a table
  floors.py selftest

C = the median of the three fsync-3w-4k runs' fdatasync p99 (fio's `sync` latency) plus the median of
the three round trips' p99 (Rust, 1 KiB), as E-01 made its 0.73 ms. Plain Python 3: no numpy.
"""
import json, os, statistics, sys


def pct(d):
    p = d.get('percentile', {})
    return {k: round(p[v] / 1e3, 1) for k, v in
            (('p50_us', '50.000000'), ('p90_us', '90.000000'), ('p99_us', '99.000000'),
             ('p999_us', '99.900000'), ('p9999_us', '99.990000')) if v in p}


def fio(name, run, path, load):
    """E-01's summarize.py `fio`, line for line, but the load is passed in."""
    text = open(path).read()
    j = json.loads(text[text.index('{'):])
    job = j['jobs'][0]
    w = job['write']
    out = {'name': name, 'run': int(run), 'loadavg': load, 'fio': j.get('fio version'),
           'iops': round(w['iops'], 1), 'bw_MBps': round(w['bw_bytes'] / 1e6, 2)}
    out['write_clat'] = pct(w['clat_ns'])
    out['write_clat']['mean_us'] = round(w['clat_ns']['mean'] / 1e3, 1)
    s = job.get('sync', {})
    if s.get('total_ios', 0) or s.get('lat_ns', {}).get('N', 0):
        out['sync_lat'] = pct(s['lat_ns'])
        out['sync_lat']['mean_us'] = round(s['lat_ns']['mean'] / 1e3, 1)
        out['sync_lat']['max_us'] = round(s['lat_ns']['max'] / 1e3, 1)
    return out


def rtt(run, load, text):
    d = json.loads(text)
    d['run'] = int(run)
    d['loadavg'] = load
    return d


def c(fio_rows, rtt_rows):
    """C and its parts from the runs' lines. Each part needs its three runs."""
    f3 = sorted((r for r in fio_rows if r['name'] == 'fsync-3w-4k'), key=lambda r: r['run'])
    f1 = sorted((r for r in fio_rows if r['name'] == 'fsync-1w-4k'), key=lambda r: r['run'])
    rt = sorted((r for r in rtt_rows if r.get('bytes') == 1024), key=lambda r: r['run'])
    if len(f3) != 3 or len(rt) != 3:
        raise SystemExit('C needs three fsync-3w-4k runs and three round trips; have %d and %d' % (len(f3), len(rt)))
    p3 = [r['sync_lat']['p99_us'] for r in f3]
    pr = [r['p99_us'] for r in rt]
    out = {
        'fsync_3w_p99_us': {'median': statistics.median(p3), 'runs': p3},
        'rtt_1k_p99_us': {'median': statistics.median(pr), 'runs': pr},
        'fsync_1w_p99_us': {'median': statistics.median([r['sync_lat']['p99_us'] for r in f1]) if f1 else None,
                            'runs': [r['sync_lat']['p99_us'] for r in f1]},
    }
    out['C_us'] = round(out['fsync_3w_p99_us']['median'] + out['rtt_1k_p99_us']['median'], 1)
    out['C_plus_half_ms'] = round(out['C_us'] / 1e3 + 0.5, 3)
    return out


def table(cc):
    rng = lambda xs: '%s to %s' % (min(xs), max(xs))
    lines = ['| Floor | Median | Runs |', '|---|---|---|',
             '| fdatasync p99, 3 writers, 4 KiB (fio `fsync-3w-4k`) | %s µs | %s |' % (cc['fsync_3w_p99_us']['median'], rng(cc['fsync_3w_p99_us']['runs'])),
             '| Loopback round trip p99, Rust, 1 KiB | %s µs | %s |' % (cc['rtt_1k_p99_us']['median'], rng(cc['rtt_1k_p99_us']['runs']))]
    if cc['fsync_1w_p99_us']['runs']:
        lines.append('| fdatasync p99, 1 writer (recorded) | %s µs | %s |' % (cc['fsync_1w_p99_us']['median'], rng(cc['fsync_1w_p99_us']['runs'])))
    lines += ['', '**C = %s µs**; PERF-08\'s bar, C + 0.5 ms = **%s ms**.' % (cc['C_us'], cc['C_plus_half_ms'])]
    return '\n'.join(lines)


def read(path):
    return [json.loads(l) for l in open(path)] if os.path.exists(path) else []


def selftest():
    fio_json = {'fio version': 'fio-3.36', 'jobs': [{'write': {
        'iops': 1500.04, 'bw_bytes': 6144000, 'clat_ns': {'mean': 20000, 'percentile': {'50.000000': 15000, '99.000000': 40200}}},
        'sync': {'total_ios': 9000, 'lat_ns': {'N': 9000, 'mean': 500000, 'max': 9000000,
                 'percentile': {'50.000000': 480000, '99.000000': 675800, '99.900000': 900000}}}}]}
    import tempfile
    d = tempfile.mkdtemp()
    p = os.path.join(d, 'f.json')
    open(p, 'w').write('fio: some note\n' + json.dumps(fio_json))
    r = fio('fsync-3w-4k', 2, p, '0.10 0.20 0.30 1/200 7')
    assert r['sync_lat']['p99_us'] == 675.8 and r['write_clat']['p99_us'] == 40.2 and r['run'] == 2
    rows = [dict(r, run=k, sync_lat=dict(r['sync_lat'], p99_us=v)) for k, v in ((1, 700.4), (2, 602.1), (3, 675.8))]
    rt = [{'impl': 'rust', 'bytes': 1024, 'p99_us': v, 'run': k} for k, v in ((1, 57.0), (2, 58.0), (3, 59.0))]
    cc = c(rows, rt)
    assert cc['fsync_3w_p99_us']['median'] == 675.8 and cc['rtt_1k_p99_us']['median'] == 58.0
    assert cc['C_us'] == 733.8 and cc['C_plus_half_ms'] == 1.234, cc
    try:
        c(rows[:2], rt)
        raise AssertionError('C read from two runs')
    except SystemExit:
        pass
    assert rtt(3, 'x', '{"impl":"rust","bytes":1024,"p99_us":58.0}')['run'] == 3
    print('ok floors selftest')


if __name__ == '__main__':
    a = sys.argv[1:]
    if a[:1] == ['fio']:
        print(json.dumps(fio(a[1], a[2], a[3], a[4])))
    elif a[:1] == ['rtt']:
        print(json.dumps(rtt(a[1], a[2], sys.stdin.read())))
    elif a[:1] == ['c']:
        cc = c(read(a[1] + '/fio.jsonl'), read(a[1] + '/rtt.jsonl'))
        json.dump(cc, open(a[1] + '/C.json', 'w'), indent=1)
        open(a[1] + '/floors.md', 'w').write(table(cc) + '\n')
        print(table(cc))
    elif a[:1] == ['selftest']:
        selftest()
    else:
        print(__doc__); sys.exit(2)

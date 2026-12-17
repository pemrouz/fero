#!/usr/bin/env python3
"""The laptop's sheet (spec/SHELL.md 5.5, "Part 1 as built"): one page from a part's results folder.

  sheet.py <results folder>      prints sheet.md: where it ran, the idle checks, the floors and C,
                                 P4's verdict, each rival's own tables, and Windows's load a step

It only gathers what the steps wrote; it judges nothing. A dry run on the cloud box (CLOUD=1)
says so at the top and under every heading.
"""
import json, os, sys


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


def main(d):
    env = read(os.path.join(d, 'env.txt')) or ''
    cloud = 'CLOUD=1' in env
    warn = '\n> **A dry run on the cloud box, not the laptop.** Nothing here is a laptop reading (V5-41).\n' if cloud else ''
    out = ['# The laptop\'s sheet, part 1', '', 'spec/SHELL.md 5.5. Recorded by `perf/laptop/run.sh`; nothing here is judged by the script.', warn]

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

    rows = wincpu(d)
    out += ['## Windows\'s processor time a step', warn, 'From the logger, a sample each 5 s. Recorded, never a gate.', '',
            '| Step | Samples | Mean | Largest |', '|---|---|---|---|']
    out += ['| %s | %d | %.1f %% | %.1f %% |' % r for r in rows] or ['| (none) | | | |']
    print('\n'.join(out))


if __name__ == '__main__':
    if len(sys.argv) != 2:
        print(__doc__); sys.exit(2)
    main(sys.argv[1])

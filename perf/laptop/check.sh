#!/bin/sh
# The laptop script's own check (spec/SHELL.md 5.5, "Part 1 as built"). Plain sh and Python 3; it runs
# nothing timed and needs no tools from setup. It ends `ok laptop-check`.
#
#   sh perf/laptop/check.sh            check, and fail on any difference
#   sh perf/laptop/check.sh --write    write the design.diff files again (after a deliberate change
#                                      to the rules below, never to hide another change)
#
# 1. Each copied file is its design-branch source (at commit DESIGN_AT) with the allowed changes and
#    no other: the study box's timing lock becomes idle.sh, its build lock nothing, the results folder
#    RES, Kafka's download a second address; E-01's round trip gains its own [workspace] table.
#    The copy must equal the source with those changes made, byte for byte.
# 2. Each design.diff beside the copies is that difference, made again here.
# 3. The idle check's and the floors' self tests, and every shell script parses.
set -eu
LAP=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$LAP/../.." && pwd)
DESIGN_AT=49b5cbfef06c
if ! git -C "$ROOT" cat-file -e "$DESIGN_AT^{commit}" 2> /dev/null; then
  git -C "$ROOT" fetch -q origin design
fi
WRITE=${1:-}
python3 -I - "$ROOT" "$LAP" "$DESIGN_AT" "$WRITE" << 'PY'
import difflib, subprocess, sys
root, lap, at, write = sys.argv[1:5]
E = 'docs/v5-space/experiments/'

def lock(s):
    return s.replace('"$SP/bin/timing"', 'sh "$HERE/../../idle.sh"').replace('"$SP/bin/heavy" ', '')

def res_py(s):
    return s.replace("\nRES = HERE + '/results'\n", "\nRES = os.environ.get('RES', HERE + '/results')\n")

def kafka_py(s):
    return s.replace("\n    results = HERE + '/results'\n", "\n    results = os.environ.get('RES', HERE + '/results')\n")

def kafka_sh(s):
    return lock(s).replace('"$HERE/results', '"${RES:-$HERE/results}')

def fetch(s):
    a = 'https://downloads.apache.org/kafka/4.4.0/kafka_2.13-4.4.0.tgz\n'
    b = ('https://downloads.apache.org/kafka/4.4.0/kafka_2.13-4.4.0.tgz ||\n'
         '      curl -sSfL --retry 3 --max-time 900 -o "$DL/kafka/kafka.tgz" https://archive.apache.org/dist/kafka/4.4.0/kafka_2.13-4.4.0.tgz\n')
    i = s.index('step_kafka()')
    return s[:i] + s[i:].replace(a, b, 1)

def rtt_toml(s):
    return s + ('\n# Not a member of the repo\'s workspace: E-01\'s round trip, copied from the design\n'
                '# branch (docs/v5-space/experiments/E01-floors/rtt/rs/) with only this table added.\n[workspace]\n')

same = lambda s: s
groups = {
    'rivals/redis/design.diff': [('E09a2-redis-memtier/run.sh', 'rivals/redis/run.sh', lock),
                                 ('E09a2-redis-memtier/bench.py', 'rivals/redis/bench.py', res_py),
                                 ('E09a2-redis-memtier/nreq.json', 'rivals/redis/nreq.json', same)],
    'rivals/nats/design.diff': [('E09b-nats/run.sh', 'rivals/nats/run.sh', lock),
                                ('E09b-nats/bench.py', 'rivals/nats/bench.py', res_py),
                                ('E09b-nats/msgs.json', 'rivals/nats/msgs.json', same)],
    'rivals/kafka/design.diff': [('E09c-kafka/run.sh', 'rivals/kafka/run.sh', kafka_sh),
                                 ('E09c-kafka/kbench.py', 'rivals/kafka/kbench.py', kafka_py),
                                 ('E09c-kafka/counts.json', 'rivals/kafka/counts.json', same),
                                 ('E09c-kafka/e2e/AckProbe.java', 'rivals/kafka/e2e/AckProbe.java', same),
                                 ('E09c-kafka/e2e/E2eConsumer.java', 'rivals/kafka/e2e/E2eConsumer.java', same)],
    'rivals/etcd/design.diff': [('E09e-etcd/run.sh', 'rivals/etcd/run.sh', lock),
                                ('E09e-etcd/bench.py', 'rivals/etcd/bench.py', res_py),
                                ('E09e-etcd/totals.json', 'rivals/etcd/totals.json', same),
                                ('E09e-etcd/lockbench/go.mod', 'rivals/etcd/lockbench/go.mod', same),
                                ('E09e-etcd/lockbench/go.sum', 'rivals/etcd/lockbench/go.sum', same),
                                ('E09e-etcd/lockbench/main.go', 'rivals/etcd/lockbench/main.go', same)],
    'rivals/tools.diff': [('tools-fetch.sh', 'rivals/tools-fetch.sh', fetch),
                          ('tools/src/etcd-benchmark/go.mod', 'rivals/tools/src/etcd-benchmark/go.mod', same),
                          ('tools/src/etcd-benchmark/go.sum', 'rivals/tools/src/etcd-benchmark/go.sum', same),
                          ('tools/src/etcd-benchmark/tools.go', 'rivals/tools/src/etcd-benchmark/tools.go', same)],
    'floors/rtt/design.diff': [('E01-floors/rtt/rs/src/main.rs', 'floors/rtt/src/main.rs', same),
                               ('E01-floors/rtt/rs/Cargo.lock', 'floors/rtt/Cargo.lock', same),
                               ('E01-floors/rtt/rs/Cargo.toml', 'floors/rtt/Cargo.toml', rtt_toml)],
}
bad = []
for dfile, files in groups.items():
    diff = []
    for src, dst, change in files:
        a = subprocess.run(['git', '-C', root, 'show', '%s:%s%s' % (at, E, src)], capture_output=True, text=True, check=True).stdout
        b = open('%s/%s' % (lap, dst)).read()
        if change(a) != b:
            bad.append('%s is not %s%s at %s with only the allowed changes' % (dst, E, src, at))
        diff += difflib.unified_diff(a.splitlines(True), b.splitlines(True), 'design/' + E + src, 'perf/laptop/' + dst)
    text = ''.join(diff)
    path = '%s/%s' % (lap, dfile)
    if write == '--write':
        open(path, 'w').write(text)
    elif open(path).read() != text:
        bad.append('%s is not the difference made again (sh perf/laptop/check.sh --write)' % dfile)
if bad:
    print('\n'.join(bad)); print('FAIL laptop-check'); sys.exit(1)
PY
python3 -I "$LAP/idle.py" selftest
python3 -I "$LAP/floors/floors.py" selftest
for f in "$LAP"/*.sh "$LAP"/rivals/*/run.sh "$LAP"/rivals/tools-fetch.sh; do
  case $f in *tools-fetch.sh) bash -n "$f" ;; *) sh -n "$f" ;; esac
done
echo "ok laptop-check: the copies are their sources with the allowed changes, the diffs are current, the self tests pass"

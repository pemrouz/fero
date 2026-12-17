#!/bin/sh
# E-09b: NATS 2.10.22 measured with the nats CLI 0.5.1 (nats bench, nats latency).
#   sh run.sh all          the timing holds below (3 runs per setup, each on fresh servers), then the table
#   sh run.sh core|always|default   one timing hold
#   sh run.sh table        results/runs.jsonl -> results/tables.md
set -eu
SP=${SP:-/tmp/fero-sp}
HERE=$(cd "$(dirname "$0")" && pwd)
cd "$HERE"
B="python3 -I $HERE/bench.py"
case "${1:-all}" in
  core)    sh "$HERE/../../idle.sh" $B run core core-route ;;
  always)  sh "$HERE/../../idle.sh" $B run js-always ;;
  default) sh "$HERE/../../idle.sh" $B run js-default ;;
  table)   $B table ;;
  all)     sh "$0" core; sh "$0" always; sh "$0" default; $B table ;;
  *) echo "unknown block $1"; exit 1 ;;
esac

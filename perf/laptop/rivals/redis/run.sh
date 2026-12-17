#!/bin/sh
# E-09a2: Redis 7.0.15 driven by memtier_benchmark 2.5.2, on E-09a's three setups, with same-hold
# redis-benchmark controls, and memtier against E-45's RESP gateway over the E-22 prototype (a simulator).
#   sh run.sh all            every timing hold below, in order (each well under 30 minutes), then the table
#   sh run.sh default|aof|r3|b2|proto|proto8g  one timing hold (3 runs per config, round-robin, resumable); b2 repeats
#                            aof's matched rows and aof-r3's memtier rows on one boot, because the VM rebooted
#                            between aof and r3, and again before b2
#   sh run.sh default2       the default setup's GET and INCR redis-benchmark controls (added after the
#                            default hold had run with SET controls only), then probe 1
#   sh run.sh probe2         probe 2: pipeline-16 rows once more with run-queue waits, and memtier GET on
#                            2 threads x 100 and 1 thread x 200 connections (results/probe.jsonl, not timed rows)
#   sh run.sh smoke          a short unrecorded run of six configs (plumbing check; heavy lock, not timing)
#   sh run.sh table          results/runs.jsonl -> results/tables.md (with the row-by-row comparison to E-09a),
#                            and the kept memtier JSON ($SP/e09a2/keep) -> results/tails.md
# The timed holds resume (a run already in results/runs.jsonl is skipped); the probes do not (they append to
# results/probe.jsonl), so `all` is for an empty results/ folder.
# Needs: memtier at $SP/opt/memtier/bin/memtier_benchmark (fetch.sh), redis-server and redis-benchmark 7.0.15
# (Ubuntu), Node 22 for the prototype host (../E45-drivers/host.ts, which loads ../E22-api-prototype and data).
set -eu
SP=${SP:-/tmp/fero-sp}
HERE=$(cd "$(dirname "$0")" && pwd)
cd "$HERE"
B="python3 -I $HERE/bench.py"
P1="default-set-p1 default-set-p1-rb default-set-p16 default-set-p16-rb default-get-p16 default-get-p16-rb default-incr-p16 default-incr-p16-rb"
P2="default-get-p16 default-get-p16-rb probe-default-get-p16-t2 probe-default-get-p16-t1 default-set-p16 default-set-p16-rb default-incr-p16 default-incr-p16-rb"
case "${1:-all}" in
  default)  sh "$HERE/../../idle.sh" $B run default-set default-get default-incr default-mix ;;  # 8 memtier configs + controls, x3
  aof)      sh "$HERE/../../idle.sh" $B run aof-set aof-get aof-incr aof-mix ;;      # same on appendfsync always
  r3)       sh "$HERE/../../idle.sh" $B run aof-r3- ;;                              # 6 memtier configs + 4 controls, x3
  b2)       sh "$HERE/../../idle.sh" $B run b2- ;;      # aof matched rows + aof-r3 memtier rows again, on one boot (the VM rebooted twice)
  proto)    sh "$HERE/../../idle.sh" $B run proto- ;;                               # the E-22 simulator behind E-45's RESP gateway
  proto8g)  sh "$HERE/../../idle.sh" $B run proto8g- ;;     # the same with an 8 GB Node heap (proto's GET p16 ran out of the default heap)
  default2) sh "$HERE/../../idle.sh" sh -c "$B run default-get default-incr && $B probe $P1" ;;
  probe2)   sh "$HERE/../../idle.sh" $B probe $P2 ;;
  smoke)    $B smoke default-get-p16 default-incr-p1 aof-r3-mix-p16 default-set-p1-rb proto-incr-p16 proto-set-p1-rb ;;
  table)    $B table && $B tails ;;
  all)      for b in default aof default2 r3 b2 proto probe2 proto8g; do sh "$0" $b; done; $B table && $B tails ;;
  *) echo "unknown block $1"; exit 1 ;;
esac

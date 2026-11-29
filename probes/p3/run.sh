#!/bin/sh
# Probe P3: the time to change.
#
#   ./run.sh           prepare, the timed series and the verdict
#   ./run.sh prepare   a fresh copy of the crates, both builds, the seed check
#   ./run.sh series    one warm-up run and the counted runs (results/<profile>.jsonl)
#   ./run.sh judge     the verdict, from results/ (results/verdict.md)
#
# It needs Rust (the pinned toolchain with the wasm32-unknown-unknown target),
# Node 22.18 or later, and a checkout of data: DATA_DIR, or `data` next to
# this repo, as for P2.
#
# PROFILE is the cargo profile the builds use (default: release, the repo's
# own). WORK is where the copy and the builds go (default: target/p3).
# On a shared machine, HEAVY and TIMING may name a wrapper that takes a lock:
# HEAVY around the preparing builds, TIMING around the timed series. The
# series holds TIMING from start to end, so nothing else runs beside it.
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
PROFILE=${PROFILE:-release}

prepare() { $HEAVY node "$HERE/run.mjs" prepare "$PROFILE"; }
series() { $TIMING node "$HERE/run.mjs" series "$PROFILE"; }
judge() {
  node "$HERE/judge.mjs" > "$HERE/results/verdict.md" || { cat "$HERE/results/verdict.md"; exit 1; }
  cat "$HERE/results/verdict.md"
}

case "${1:-all}" in
  prepare) prepare ;;
  series) series ;;
  judge) judge ;;
  all) prepare; series; judge; echo "ok p3" ;;
  *) echo "usage: ./run.sh [prepare|series|judge]"; exit 2 ;;
esac

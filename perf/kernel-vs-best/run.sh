#!/bin/sh
# One run of the bench, stamped, so a result file says what made it: the
# commit and whether the tree had changes not committed, the toolchain,
# link-time optimisation, and when the run started. Then the bench's own
# output, which gives the box's load. From anywhere:
#
#   sh perf/kernel-vs-best/run.sh > perf/kernel-vs-best/results/run-1.txt
#
# CARGO_PROFILE_RELEASE_LTO=fat in the environment gives the look with
# link-time optimisation, which is not how the pins are read.
set -e
here=$(cd "$(dirname "$0")" && pwd)
cd "$here"
if commit=$(git rev-parse --short HEAD 2>/dev/null); then
  if git diff --quiet HEAD -- . ../../crates ../../probes/p4-perf/best 2>/dev/null; then
    echo "commit $commit"
  else
    echo "commit $commit, with changes not committed"
  fi
else
  echo "commit none: not a git checkout"
fi
echo "toolchain $(rustc --version)"
echo "link-time optimisation ${CARGO_PROFILE_RELEASE_LTO:-off}"
cargo build -q --release --manifest-path "$here/Cargo.toml"
echo "start $(date -u '+%Y-%m-%d %H:%M:%S UTC')"
cargo run -q --release --manifest-path "$here/Cargo.toml"

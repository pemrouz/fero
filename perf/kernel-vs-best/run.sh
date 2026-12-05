#!/bin/sh
# One run of the bench, stamped, so a result file says what made it: the
# commit and whether what the bench builds from had changes or new files
# the commit does not hold, the toolchain, link-time optimisation, the
# check that the two place forms are called alike (calls.mjs), when the
# run started, and how many cargo, rustc and valgrind processes were
# running on the box then, whoever started them, which can slow a run.
# Then the bench's own output, which gives the box's load. If the forms
# are not called alike, PK8 would not compare like for like, so the run
# stops there, before the bench starts, and exits 1. From anywhere:
#
#   sh perf/kernel-vs-best/run.sh > perf/kernel-vs-best/results/run-1.txt
#
# CARGO_PROFILE_RELEASE_LTO=fat in the environment builds with link-time
# optimisation, the second way PK1 is read since step B9a's review: a kept
# series is runs as built and as many with it, in turn, and PK1 holds only
# when it holds both ways. PK8 is read as built (the README).
set -e
here=$(cd "$(dirname "$0")" && pwd)
cd "$here"
if commit=$(git rev-parse --short HEAD 2>/dev/null); then
  # Anything the bench builds from, changed or new since the commit: this
  # folder but its results, the crates, best, the root manifest (the kernel
  # takes its edition and lints from it) and the toolchain file.
  if dirty=$(git status --porcelain --untracked-files=all -- . ':(exclude)results' \
    ../../crates ../../probes/p4-perf/best ../../Cargo.toml ../../rust-toolchain.toml) &&
    [ -z "$dirty" ]; then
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
if ! calls=$(node "$here/calls.mjs"); then
  printf '%s\n' "$calls"
  exit 1
fi
printf '%s\n' "$calls"
echo "start $(date -u '+%Y-%m-%d %H:%M:%S UTC')"
busy=$(ps -eo comm= | grep -cE '^(cargo|rustc|valgrind|cachegrind|callgrind|memcheck)' || true)
echo "builds at start: $busy cargo, rustc or valgrind processes on the box"
cargo run -q --release --manifest-path "$here/Cargo.toml"

#!/bin/sh
# Keeps a build for later turns (spec/SHELL.md 2.15 item 8's base, and 5.5,
# "The look at a thread a group: what `perf/` reads, the picks"): `bare`,
# `load` and the addon with the test feature `pins`, built at this tree's
# commit, which must be clean, into a new folder, with `build.txt`:
# `commit <hash>`, the toolchain and when it was made. It never writes into
# a folder that holds a build.
#
#   sh perf/pins/keep.sh <dir>
#
# PINS_BUILD=<dir> then runs its `bare` in perf/pins/run.sh, ADDON_BUILD=<dir>
# its addon in perf/addon/run.sh, and TURNS_BASE=<dir> both in
# perf/pins/turns.sh's `base`. It ends `ok keep: <commit>`.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
cd "$root"
dir=${1:-}
if [ -z "$dir" ]; then
  echo "usage: sh perf/pins/keep.sh <dir>" >&2
  exit 2
fi
if [ -e "$dir/build.txt" ] || [ -e "$dir/bare" ] || [ -e "$dir/libfero_node.so" ]; then
  echo "FAIL keep: the folder holds a build already, which is never written over"
  exit 1
fi
commit=$(git rev-parse HEAD)
if [ -n "$(git status --porcelain --untracked-files=all -- crates Cargo.toml Cargo.lock rust-toolchain.toml)" ]; then
  echo "FAIL keep: crates/ has changes not committed, so the build would name no commit"
  exit 1
fi
cargo build -q --release -p io --bins
CARGO_TARGET_DIR="$root/target/pins" cargo build -q --release -p node --features pins
mkdir -p "$dir"
bin=${CARGO_TARGET_DIR:-$root/target}/release
cp "$bin/bare" "$bin/load" "$dir/"
cp "$root/target/pins/release/libfero_node.so" "$dir/"
{
  echo "commit $commit"
  echo "toolchain $(rustc --version)"
  echo "made $(date -u +%Y-%m-%dT%H:%M:%SZ)"
} >"$dir/build.txt"
echo "ok keep: $(git rev-parse --short HEAD)"

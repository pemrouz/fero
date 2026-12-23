#!/bin/sh
# Keeps a build for later turns (spec/SHELL.md 5.5, "Turns of builds and
# thread settings"): `bare`, `load` and the addon with the test feature
# `pins`, built at this tree's commit, which must be clean, or at <commit>
# in a worktree of its own, into a new folder, with `build.txt`: `commit
# <hash>`, the cargo profile (release, as every timed run's; not the ship
# profile's link-time optimisation), the toolchain and when it was made. It never writes into a folder
# that holds a build.
#
#   sh perf/pins/keep.sh <dir> [<commit>]
#
# PINS_BUILD=<dir> then runs its `bare` in perf/pins/run.sh, ADDON_BUILD=<dir>
# its addon in perf/addon/run.sh, and TURNS_BASE=<dir> both in
# perf/pins/turns.sh's `base`. It ends `ok keep: <commit>`.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
cd "$root"
dir=${1:-}
at=${2:-}
if [ -z "$dir" ]; then
  echo "usage: sh perf/pins/keep.sh <dir> [<commit>]" >&2
  exit 2
fi
if [ -e "$dir/build.txt" ] || [ -e "$dir/bare" ] || [ -e "$dir/libfero_node.so" ]; then
  echo "FAIL keep: the folder holds a build already, which is never written over"
  exit 1
fi
mkdir -p "$dir"
dir=$(cd "$dir" && pwd)
src=$root
target=${CARGO_TARGET_DIR:-$root/target}
if [ -n "$at" ]; then
  # A worktree of the commit, its target beside it so a stopped build goes on;
  # both go once the build is kept.
  src=$dir/tree
  target=$dir/target
  git worktree remove --force "$src" 2>/dev/null || rm -rf "$src"
  git worktree prune
  git worktree add -q --detach "$src" "$at"
fi
cd "$src"
commit=$(git rev-parse HEAD)
if [ -n "$(git status --porcelain --untracked-files=all -- crates Cargo.toml Cargo.lock rust-toolchain.toml)" ]; then
  echo "FAIL keep: crates/ has changes not committed, so the build would name no commit"
  exit 1
fi
CARGO_TARGET_DIR=$target cargo build -q --release -p io --bins
CARGO_TARGET_DIR=$target/pins cargo build -q --release -p node --features pins
cp "$target/release/bare" "$target/release/load" "$dir/"
cp "$target/pins/release/libfero_node.so" "$dir/"
{
  echo "commit $commit"
  echo "profile release"
  echo "toolchain $(rustc --version)"
  echo "made $(date -u +%Y-%m-%dT%H:%M:%SZ)"
} >"$dir/build.txt"
if [ -n "$at" ]; then
  cd "$root"
  git worktree remove --force "$src"
  rm -rf "$target"
fi
echo "ok keep: $(echo "$commit" | cut -c1-8)"

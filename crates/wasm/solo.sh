#!/bin/sh
# Builds the module an app's test world runs (this crate's feature `solo`; spec/WORLD.md 5), and
# prints its path. A profile of its own keeps its file apart from the simulator's.
set -eu
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
TARGET=${CARGO_TARGET_DIR:-$ROOT/target}
W32=wasm32-unknown-unknown
cargo build -q --profile solo --manifest-path "$ROOT/Cargo.toml" --target-dir "$TARGET" \
  -p wasm --no-default-features --features solo --target $W32 >&2
echo "$TARGET/$W32/solo/fero_sim.wasm"

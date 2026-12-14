#!/bin/sh
# The native and WASM compare of the full-stack world (server/DESIGN.md 2.1,
# as built at S4a and S4b): seeds 1 to COUNT of `base` and of `solo`, run by
# the native runner (`sim-run full`), by the WASM build with the Rust driver
# inside (`full.mjs ... seed`), by the WASM build driven one outside step at
# a time from JavaScript (`full.mjs ... steps`) and by the world's runner
# with the Rust stand-in clients (`world/run.ts --clients rust`), whose
# servers' main threads make their calls through the line over WASM. Every
# seed line must be the same four times, and no seed red. With readers on
# (`--readers`), the native runner's lines and the world runner's must be
# the same too. The steps run must also print `ok client calls`: the client
# exports, checked on a `solo` seed of their own (full.mjs's
# `clientCheck`), and `ok exports`: S4b's exports, each on a seed of its own
# (full.mjs's `exportCheck`). Since the recorder's step R4 the steps run
# also reads each server's tapes and journal through `full_trace` on every
# seed, and holds the trap table's fourth word to the journal's bytes.
#
#   sh crates/wasm/full-compare.sh     builds both, compares; ends "ok wasm full compare"
#
#   COUNT  seeds a configuration. Default 100.
#   WORK   where the seed lines go. Default a fresh temporary folder,
#          removed at the end; a folder given is kept.
#
# It needs Rust with the wasm32-unknown-unknown target and Node 22. Builds go
# to CARGO_TARGET_DIR, or target/ at the root.
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
COUNT=${COUNT:-100}
case "$COUNT" in *[!0-9]*|'') echo "FAILED wasm full compare: COUNT is a number"; exit 1 ;; esac
TARGET=${CARGO_TARGET_DIR:-$ROOT/target}
if [ -z "${WORK:-}" ]; then
  WORK=$(mktemp -d)
  trap 'rm -rf "$WORK"' EXIT
  trap 'exit 1' INT TERM
fi
mkdir -p "$WORK"
W32=wasm32-unknown-unknown

cargo build -q --release --manifest-path "$ROOT/Cargo.toml" --target-dir "$TARGET" -p sim-run || { echo "FAILED wasm full compare: the native build"; exit 1; }
cargo build -q --release --manifest-path "$ROOT/Cargo.toml" --target-dir "$TARGET" -p wasm --target $W32 || { echo "FAILED wasm full compare: the WASM build"; exit 1; }
WASM="$TARGET/$W32/release/fero_sim.wasm"

fail=0
: > "$WORK/native.txt"
for c in base solo; do
  "$TARGET/release/sim-run" full $c 1 "$COUNT" 2> /dev/null > "$WORK/native-$c.txt" || fail=1
  grep -E "^$c [0-9]+ " "$WORK/native-$c.txt" >> "$WORK/native.txt"
  grep -h '^FAIL' "$WORK/native-$c.txt"
done
for m in seed steps; do
  node "$HERE/full.mjs" "$WASM" base,solo 1 "$COUNT" $m > "$WORK/wasm-$m-all.txt" || fail=1
  grep -E '^(base|solo) [0-9]+ ' "$WORK/wasm-$m-all.txt" > "$WORK/wasm-$m.txt"
  grep -h '^FAIL' "$WORK/wasm-$m-all.txt"
done
# The world's runner, with the Rust stand-in clients: no `data` needed.
FERO_WASM="$WASM" node "$ROOT/world/run.ts" --clients rust --config base,solo --seeds "1..$COUNT" 2> /dev/null > "$WORK/runner-all.txt" || fail=1
grep -E '^(base|solo) [0-9]+ ' "$WORK/runner-all.txt" > "$WORK/runner.txt"
grep -h '^FAIL' "$WORK/runner-all.txt"
: > "$WORK/native-readers.txt"
for c in base solo; do
  "$TARGET/release/sim-run" full $c 1 "$COUNT" --readers 2> /dev/null > "$WORK/native-readers-$c.txt" || fail=1
  grep -E "^$c [0-9]+ " "$WORK/native-readers-$c.txt" >> "$WORK/native-readers.txt"
  grep -h '^FAIL' "$WORK/native-readers-$c.txt"
done
FERO_WASM="$WASM" node "$ROOT/world/run.ts" --clients rust --readers --config base,solo --seeds "1..$COUNT" 2> /dev/null > "$WORK/runner-readers-all.txt" || fail=1
grep -E '^(base|solo) [0-9]+ ' "$WORK/runner-readers-all.txt" > "$WORK/runner-readers.txt"
grep -h '^FAIL' "$WORK/runner-readers-all.txt"
want=$((2 * COUNT))
got=$(wc -l < "$WORK/native.txt" | tr -d ' ')
if [ "$fail" -ne 0 ] || [ "$got" -ne "$want" ]; then
  echo "FAILED wasm full compare: a side was red or short ($got of $want native lines)"
  exit 1
fi
if ! grep -q '^ok client calls' "$WORK/wasm-steps-all.txt"; then
  echo "FAILED wasm full compare: the client calls were not checked"
  exit 1
fi
if ! grep -q '^ok exports' "$WORK/wasm-steps-all.txt"; then
  echo "FAILED wasm full compare: S4b's exports were not checked"
  exit 1
fi
for m in wasm-seed wasm-steps runner; do
  if ! cmp -s "$WORK/native.txt" "$WORK/$m.txt"; then
    echo "FAILED wasm full compare: native and $m lines differ"
    diff "$WORK/native.txt" "$WORK/$m.txt" | head -20
    exit 1
  fi
done
got=$(wc -l < "$WORK/native-readers.txt" | tr -d ' ')
if [ "$got" -ne "$want" ] || ! cmp -s "$WORK/native-readers.txt" "$WORK/runner-readers.txt"; then
  echo "FAILED wasm full compare: with readers, native and runner lines differ ($got of $want native lines)"
  diff "$WORK/native-readers.txt" "$WORK/runner-readers.txt" | head -20
  exit 1
fi
echo "ok wasm full compare: $want seeds, base and solo 1 to $COUNT, native, WASM, WASM by steps and the world's runner lines equal, and with readers native and runner; $(grep -h '^ok client calls' "$WORK/wasm-steps-all.txt")"

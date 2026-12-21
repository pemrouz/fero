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
# Since the shell's step HT3 (spec/SHELL.md 2.15) all of it runs twice, with
# a kernel thread a group of a server (`--threads group`) and with one
# (`--threads one`).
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

# One setting of a server's kernel threads (spec/SHELL.md 2.15, as built at HT3): every side under it.
want=$((2 * COUNT))
side() {
  T=$1
  D="$WORK/$T"
  mkdir -p "$D"
  fail=0
  : > "$D/native.txt"
  for c in base solo; do
    "$TARGET/release/sim-run" full $c 1 "$COUNT" --threads "$T" 2> /dev/null > "$D/native-$c.txt" || fail=1
    grep -E "^$c [0-9]+ " "$D/native-$c.txt" >> "$D/native.txt"
    grep -h '^FAIL' "$D/native-$c.txt"
  done
  for m in seed steps; do
    node "$HERE/full.mjs" "$WASM" base,solo 1 "$COUNT" $m "$T" > "$D/wasm-$m-all.txt" || fail=1
    grep -E '^(base|solo) [0-9]+ ' "$D/wasm-$m-all.txt" > "$D/wasm-$m.txt"
    grep -h '^FAIL' "$D/wasm-$m-all.txt"
  done
  # The world's runner, with the Rust stand-in clients: no `data` needed.
  FERO_WASM="$WASM" node "$ROOT/world/run.ts" --clients rust --threads "$T" --config base,solo --seeds "1..$COUNT" 2> /dev/null > "$D/runner-all.txt" || fail=1
  grep -E '^(base|solo) [0-9]+ ' "$D/runner-all.txt" > "$D/runner.txt"
  grep -h '^FAIL' "$D/runner-all.txt"
  : > "$D/native-readers.txt"
  for c in base solo; do
    "$TARGET/release/sim-run" full $c 1 "$COUNT" --readers --threads "$T" 2> /dev/null > "$D/native-readers-$c.txt" || fail=1
    grep -E "^$c [0-9]+ " "$D/native-readers-$c.txt" >> "$D/native-readers.txt"
    grep -h '^FAIL' "$D/native-readers-$c.txt"
  done
  FERO_WASM="$WASM" node "$ROOT/world/run.ts" --clients rust --readers --threads "$T" --config base,solo --seeds "1..$COUNT" 2> /dev/null > "$D/runner-readers-all.txt" || fail=1
  grep -E '^(base|solo) [0-9]+ ' "$D/runner-readers-all.txt" > "$D/runner-readers.txt"
  grep -h '^FAIL' "$D/runner-readers-all.txt"
  got=$(wc -l < "$D/native.txt" | tr -d ' ')
  if [ "$fail" -ne 0 ] || [ "$got" -ne "$want" ]; then
    echo "FAILED wasm full compare: under $T, a side was red or short ($got of $want native lines)"
    exit 1
  fi
  if ! grep -q '^ok client calls' "$D/wasm-steps-all.txt"; then
    echo "FAILED wasm full compare: under $T, the client calls were not checked"
    exit 1
  fi
  if ! grep -q '^ok exports' "$D/wasm-steps-all.txt"; then
    echo "FAILED wasm full compare: under $T, S4b's exports were not checked"
    exit 1
  fi
  for m in wasm-seed wasm-steps runner; do
    if ! cmp -s "$D/native.txt" "$D/$m.txt"; then
      echo "FAILED wasm full compare: under $T, native and $m lines differ"
      diff "$D/native.txt" "$D/$m.txt" | head -20
      exit 1
    fi
  done
  got=$(wc -l < "$D/native-readers.txt" | tr -d ' ')
  if [ "$got" -ne "$want" ] || ! cmp -s "$D/native-readers.txt" "$D/runner-readers.txt"; then
    echo "FAILED wasm full compare: under $T, with readers, native and runner lines differ ($got of $want native lines)"
    diff "$D/native-readers.txt" "$D/runner-readers.txt" | head -20
    exit 1
  fi
}

side group &
group=$!
side one &
one=$!
red=0
wait $group || red=1
wait $one || red=1
[ "$red" -eq 0 ] || exit 1
# The two settings are two runs: lines the same under both would mean the setting reached no side.
if cmp -s "$WORK/group/native.txt" "$WORK/one/native.txt"; then
  echo "FAILED wasm full compare: a kernel thread a group and one kernel thread gave the same lines"
  exit 1
fi
echo "ok wasm full compare: $want seeds, base and solo 1 to $COUNT, a kernel thread a group and one kernel thread each: native, WASM, WASM by steps and the world's runner lines equal, and with readers native and runner; $(grep -h '^ok client calls' "$WORK/group/wasm-steps-all.txt")"

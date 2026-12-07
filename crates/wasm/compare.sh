#!/bin/sh
# The native and WASM compare with the kernel inside (the kernel's design,
# 5.4 gate 4 and 7.1 risk 10). A writes-only shard of each of the 8
# configurations of the leader-path world, on the kernel's path, run by the
# native runner and by the WASM build under Node; every seed line must be
# the same, and no seed red on either side.
#
#   sh crates/wasm/compare.sh          builds both, compares; ends "ok wasm compare"
#   sh crates/wasm/compare.sh trap     builds both with a planted trap (a
#                                      machine-sized length hashed into the
#                                      trace); the compare must fail
#
#   SHARD  the shard of each configuration's seeds 1 to 1,000, as
#          lead-sweep's --shard takes it. Default 0/10: 100 seeds a
#          configuration, 800 in all.
#   WORK   where the seed lines go. Default a fresh temporary folder.
#
# It needs Rust with the wasm32-unknown-unknown target and Node 22. Builds go
# to CARGO_TARGET_DIR, or target/ at the root (the trap's to trap/ inside
# it, so it goes with the target folder and never sits in the tree).
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
SHARD=${SHARD:-0/10}
case "$SHARD" in *[!0-9/]*|/*|*/|*/*/*|'') echo "FAILED wasm compare: SHARD is i/n"; exit 1 ;; esac
TARGET=${CARGO_TARGET_DIR:-$ROOT/target}
WORK=${WORK:-$(mktemp -d)}
mkdir -p "$WORK"
W32=wasm32-unknown-unknown

# lines <target dir> <prefix> [features]: the two lists of seed lines.
lines() {
  t=$1
  p=$2
  shift 2
  cargo build -q --release --manifest-path "$ROOT/Cargo.toml" --target-dir "$t" -p sim-run "$@" || return 2
  cargo build -q --release --manifest-path "$ROOT/Cargo.toml" --target-dir "$t" -p wasm --target $W32 "$@" || return 2
  nb=0
  "$t/release/sim-run" lead-sweep --option kag-c0 --path kernel --writes-only --shard "$SHARD" > "$WORK/$p-native-all.txt" || nb=1
  grep -E '^(base|lag|tail|cut|links|calls|free|listen) [0-9]+ ' "$WORK/$p-native-all.txt" > "$WORK/$p-native.txt"
  grep -h '^FAIL lead sweep .* seed ' "$WORK/$p-native-all.txt" > "$WORK/$p-red.txt"
  wb=0
  node "$HERE/lead.mjs" "$t/$W32/release/fero_sim.wasm" 1 1000 "$SHARD" > "$WORK/$p-wasm-all.txt" || wb=1
  grep -E '^(base|lag|tail|cut|links|calls|free|listen) [0-9]+ ' "$WORK/$p-wasm-all.txt" > "$WORK/$p-wasm.txt"
  grep -h '^FAIL' "$WORK/$p-wasm-all.txt" >> "$WORK/$p-red.txt"
  return $((nb + wb))
}

case "${1:-check}" in
  check)
    lines "$TARGET" check
    case $? in 2) echo "FAILED wasm compare: a build failed"; exit 1 ;; esac
    n=$(wc -l < "$WORK/check-native.txt")
    m=$(wc -l < "$WORK/check-wasm.txt")
    red=$(wc -l < "$WORK/check-red.txt")
    cat "$WORK/check-red.txt"
    if [ "$red" != 0 ]; then echo "FAILED wasm compare: $red red seeds, native or WASM"; exit 1; fi
    if ! cmp -s "$WORK/check-native.txt" "$WORK/check-wasm.txt"; then
      diff "$WORK/check-native.txt" "$WORK/check-wasm.txt" | head -n 5
      echo "FAILED wasm compare: the native and WASM seed lines differ ($n native, $m WASM)"
      exit 1
    fi
    [ "$n" -gt 0 ] || { echo "FAILED wasm compare: no seed ran"; exit 1; }
    echo "sha256 of the lines: $(sha256sum < "$WORK/check-native.txt" | cut -d' ' -f1)"
    echo "ok wasm compare: $n seeds, shard $SHARD of each of 8 configurations, native and WASM lines equal, writes-only, kernel path"
    ;;
  trap)
    lines "$TARGET/trap" trap --features sim/trap-width
    case $? in 2) echo "FAILED wasm compare trap: a build failed"; exit 1 ;; esac
    d=$(paste -d' ' "$WORK/trap-native.txt" "$WORK/trap-wasm.txt" | awk '$1 != $6 || $2 != $7 || $3 != $8 || $4 != $9 || $5 != $10 { d++ } END { print d + 0 }')
    n=$(wc -l < "$WORK/trap-native.txt")
    if [ "$d" = 0 ]; then echo "FAILED wasm compare trap: the compare did not see the trap"; exit 1; fi
    echo "ok wasm compare trap: with the trap planted, $d of $n seed lines differ"
    ;;
  *) echo "usage: sh crates/wasm/compare.sh [check|trap]"; exit 2 ;;
esac

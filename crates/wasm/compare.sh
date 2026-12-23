#!/bin/sh
# The native and WASM compare with the kernel inside (the kernel's design,
# 5.4 gate 4 and 7.1 risk 10). A writes-only shard of each of the 8
# configurations of the leader-path world, run by the native runner and by
# the WASM build under Node; every seed line must be the same, and no seed
# red on either side.
#
#   sh crates/wasm/compare.sh          builds both, compares; ends "ok wasm compare"
#   sh crates/wasm/compare.sh trap     builds both with a planted trap (a
#                                      machine-sized length hashed into the
#                                      trace); the compare must fail
#   sh crates/wasm/compare.sh selftest the verdict alone, on lines and exits
#                                      made up for it, no build; ends "ok
#                                      wasm compare selftest"
#
#   SHARD  the shard of each configuration's seeds 1 to 1,000, as
#          lead-sweep's --shard takes it. Default 0/10: 100 seeds a
#          configuration, 800 in all. The trap shows in every seed, so its
#          default is 0/100, 80 in all.
#   WORK   where the seed lines go. Default a fresh temporary folder,
#          removed at the end; a folder given is kept.
#
# It needs Rust with the wasm32-unknown-unknown target and Node 22. Builds go
# to CARGO_TARGET_DIR, or target/ at the root (the trap's to trap/ inside
# it, so it goes with the target folder and never sits in the tree).
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
case "${1:-check}" in trap) few=0/100 ;; *) few=0/10 ;; esac
SHARD=${SHARD:-$few}
case "$SHARD" in *[!0-9/]*|/*|*/|*/*/*|'') echo "FAILED wasm compare: SHARD is i/n"; exit 1 ;; esac
TARGET=${CARGO_TARGET_DIR:-$ROOT/target}
if [ -z "${WORK:-}" ]; then
  WORK=$(mktemp -d)
  trap 'rm -rf "$WORK"' EXIT
  trap 'exit 1' INT TERM
fi
mkdir -p "$WORK"
W32=wasm32-unknown-unknown

# lines <target dir> <prefix> [features]: builds both and runs the shard
# native and as WASM. Each side's seed lines go to <prefix>-native.txt and
# <prefix>-wasm.txt, its red seeds' lines to <prefix>-native-red.txt and
# <prefix>-wasm-red.txt, and its exit status to NATIVE_EXIT and WASM_EXIT.
# Returns 2 if a build failed, else 0.
lines() {
  t=$1
  p=$2
  shift 2
  cargo build -q --release --manifest-path "$ROOT/Cargo.toml" --target-dir "$t" -p sim-run "$@" || return 2
  cargo build -q --release --manifest-path "$ROOT/Cargo.toml" --target-dir "$t" -p wasm --target $W32 "$@" || return 2
  "$t/release/sim-run" lead-sweep --option kag-c0 --writes-only --shard "$SHARD" > "$WORK/$p-native-all.txt"
  NATIVE_EXIT=$?
  grep -E '^(base|lag|tail|cut|links|calls|free|listen) [0-9]+ ' "$WORK/$p-native-all.txt" > "$WORK/$p-native.txt"
  grep -h '^FAIL lead sweep .* seed ' "$WORK/$p-native-all.txt" > "$WORK/$p-native-red.txt"
  node "$HERE/lead.mjs" "$t/$W32/release/fero_sim.wasm" 1 1000 "$SHARD" > "$WORK/$p-wasm-all.txt"
  WASM_EXIT=$?
  grep -E '^(base|lag|tail|cut|links|calls|free|listen) [0-9]+ ' "$WORK/$p-wasm-all.txt" > "$WORK/$p-wasm.txt"
  grep -h '^FAIL' "$WORK/$p-wasm-all.txt" > "$WORK/$p-wasm-red.txt"
  return 0
}

# judge <prefix>: the compare's verdict on what lines wrote. Any red seed
# fails it, each side's counted and every red line printed; so does a side
# that exits other than 0 with no red line, and lines that differ, or none.
judge() {
  p=$1
  n=$(wc -l < "$WORK/$p-native.txt")
  m=$(wc -l < "$WORK/$p-wasm.txt")
  nr=$(wc -l < "$WORK/$p-native-red.txt")
  wr=$(wc -l < "$WORK/$p-wasm-red.txt")
  if [ "$nr" != 0 ] || [ "$wr" != 0 ]; then
    cat "$WORK/$p-native-red.txt" "$WORK/$p-wasm-red.txt"
    echo "FAILED wasm compare: $((nr + wr)) red seeds, $nr native and $wr WASM"
    return 1
  fi
  if [ "$NATIVE_EXIT" != 0 ] || [ "$WASM_EXIT" != 0 ]; then
    echo "FAILED wasm compare: the native side exited $NATIVE_EXIT and the WASM side $WASM_EXIT, with no red seed line"
    return 1
  fi
  if ! cmp -s "$WORK/$p-native.txt" "$WORK/$p-wasm.txt"; then
    diff "$WORK/$p-native.txt" "$WORK/$p-wasm.txt" | head -n 5
    echo "FAILED wasm compare: the native and WASM seed lines differ ($n native, $m WASM)"
    return 1
  fi
  [ "$n" -gt 0 ] || { echo "FAILED wasm compare: no seed ran"; return 1; }
  echo "sha256 of the lines: $(sha256sum < "$WORK/$p-native.txt" | cut -d' ' -f1)"
  echo "ok wasm compare: $n seeds, shard $SHARD of each of 8 configurations, native and WASM lines equal, writes-only"
}

# case <name> <native exit> <WASM exit> <native lines> <WASM lines> <native
# red> <WASM red> <judge's exit> <words its output must hold>: one made-up
# case for selftest.
case_() {
  printf '%b' "$4" > "$WORK/s-native.txt"
  printf '%b' "$5" > "$WORK/s-wasm.txt"
  printf '%b' "$6" > "$WORK/s-native-red.txt"
  printf '%b' "$7" > "$WORK/s-wasm-red.txt"
  NATIVE_EXIT=$2
  WASM_EXIT=$3
  out=$(judge s)
  got=$?
  if [ "$got" = "$8" ] && printf '%s\n' "$out" | grep -qF -- "$9"; then
    echo "ok case $1"
  else
    echo "FAIL case $1: the judge exited $got, wanted $8, and said: $out"
    bad=$((bad + 1))
  fi
}

case "${1:-check}" in
  check)
    lines "$TARGET" check
    case $? in 2) echo "FAILED wasm compare: a build failed"; exit 1 ;; esac
    judge check || exit 1
    ;;
  trap)
    lines "$TARGET/trap" trap --features sim/trap-width
    case $? in 2) echo "FAILED wasm compare trap: a build failed"; exit 1 ;; esac
    n=$(wc -l < "$WORK/trap-native.txt")
    m=$(wc -l < "$WORK/trap-wasm.txt")
    if [ "$NATIVE_EXIT" != 0 ] || [ "$WASM_EXIT" != 0 ] || [ "$n" != "$m" ] || [ "$n" = 0 ]; then
      cat "$WORK/trap-native-red.txt" "$WORK/trap-wasm-red.txt"
      echo "FAILED wasm compare trap: each side must run every seed (native exited $NATIVE_EXIT with $n lines, WASM $WASM_EXIT with $m)"
      exit 1
    fi
    d=$(paste -d' ' "$WORK/trap-native.txt" "$WORK/trap-wasm.txt" | awk '$1 != $6 || $2 != $7 || $3 != $8 || $4 != $9 || $5 != $10 { d++ } END { print d + 0 }')
    if [ "$d" = 0 ]; then echo "FAILED wasm compare trap: the compare did not see the trap"; exit 1; fi
    echo "ok wasm compare trap: with the trap planted, $d of $n seed lines differ"
    ;;
  selftest)
    bad=0
    L='base 1 10 00000000000000aa 3\nbase 2 11 00000000000000bb 3\n'
    R1='FAIL lead sweep kag-c0 base seed 2: a monitor\n'
    R2='FAIL lead wasm kag-c0 base seed 1: a monitor\n'
    case_ 'equal lines, both exit 0' 0 0 "$L" "$L" '' '' 0 'ok wasm compare: 2 seeds'
    case_ 'the native side exits 1 with no red line' 1 0 "$L" "$L" '' '' 1 'the native side exited 1'
    case_ 'the WASM side exits 1 with no red line' 0 1 "$L" "$L" '' '' 1 'the WASM side 1'
    case_ 'both sides red' 1 1 "$L" "$L" "$R1" "$R2" 1 '2 red seeds, 1 native and 1 WASM'
    case_ 'both sides red, each line shown' 1 1 "$L" "$L" "$R1" "$R2" 1 'lead wasm kag-c0 base seed 1'
    case_ 'one side red' 0 1 "$L" "$L" '' "$R2" 1 '1 red seeds, 0 native and 1 WASM'
    case_ 'the lines differ' 0 0 "$L" 'base 1 10 00000000000000aa 3\n' '' '' 1 'lines differ'
    case_ 'no seed ran' 0 0 '' '' '' '' 1 'no seed ran'
    # A run given no WORK leaves no folder behind, even when it fails.
    t=$(mktemp -d)
    TMPDIR=$t WORK='' sh "$0" none > /dev/null 2>&1
    if [ -z "$(ls -A "$t")" ]; then
      echo "ok case its own temporary folder is removed at the end"
    else
      echo "FAIL case its own temporary folder is left behind: $(ls -A "$t")"
      bad=$((bad + 1))
    fi
    rm -rf "$t"
    if [ "$bad" != 0 ]; then echo "FAILED wasm compare selftest: $bad cases"; exit 1; fi
    echo "ok wasm compare selftest: 9 cases"
    ;;
  *) echo "usage: sh crates/wasm/compare.sh [check|trap|selftest]"; exit 2 ;;
esac

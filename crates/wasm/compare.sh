#!/bin/sh
# The native and WASM compare with the kernel inside (the kernel's design,
# 5.4 gate 4 and 7.1 risk 10). Seeds of each kind of run that holds the kernel
# to the plain model (`sim::beside`), run by the native runner and by the WASM
# build under Node: every seed line must be the same, and no seed red on
# either side.
#
#   sh crates/wasm/compare.sh          builds both, compares; ends "ok wasm compare"
#   sh crates/wasm/compare.sh trap     builds both with a planted trap (a
#                                      machine-sized length hashed into the
#                                      trace): every line must then differ
#   sh crates/wasm/compare.sh selftest the verdict alone, on lines and exits
#                                      made up for it, no build; ends "ok
#                                      wasm compare selftest"
#
#   SEEDS  how many seeds of each kind, a twentieth of them of `many`, whose
#          steps are longer. Default 200, and 20 for the trap.
#   WORK   where the seed lines go. Default a fresh temporary folder,
#          removed at the end; a folder given is kept.
#
# It needs Rust with the wasm32-unknown-unknown target and Node 22. Builds go
# to CARGO_TARGET_DIR, or target/ at the root (the trap's to trap/ inside
# it, so it goes with the target folder and never sits in the tree).
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
case "${1:-check}" in trap) few=20 ;; *) few=200 ;; esac
SEEDS=${SEEDS:-$few}
TARGET=${CARGO_TARGET_DIR:-$ROOT/target}
if [ -z "${WORK:-}" ]; then
  WORK=$(mktemp -d)
  trap 'rm -rf "$WORK"' EXIT
  trap 'exit 1' INT TERM
fi
mkdir -p "$WORK"
W32=wasm32-unknown-unknown

# seeds <command...>: the seed lines of every kind from one side, by the
# command that takes a kind, a first seed and a count. Exits 1 if a kind did.
seeds() {
  red=0
  for kind in writes calls hands; do "$@" $kind 1 "$SEEDS" || red=1; done
  "$@" many 1 $(((SEEDS + 19) / 20)) || red=1
  return $red
}

# sides <target dir> [features]: builds both and runs the seeds native and as
# WASM. Each side's lines go to native.txt and wasm.txt in WORK, and its exit
# to NATIVE_EXIT and WASM_EXIT. Returns 1 if a build failed, else 0.
sides() {
  t=$1
  shift
  cargo build -q --release --manifest-path "$ROOT/Cargo.toml" --target-dir "$t" -p sim-run "$@" || return 1
  cargo build -q --release --manifest-path "$ROOT/Cargo.toml" --target-dir "$t" -p wasm --target $W32 "$@" || return 1
  seeds "$t/release/sim-run" beside > "$WORK/native.txt"
  NATIVE_EXIT=$?
  seeds node "$HERE/beside.mjs" "$t/$W32/release/fero_sim.wasm" > "$WORK/wasm.txt"
  WASM_EXIT=$?
  return 0
}

# judge: the compare's verdict on what sides wrote. A side that exits other
# than 0 fails it, its red lines printed; so do lines that differ, or none.
judge() {
  if [ "$NATIVE_EXIT" != 0 ] || [ "$WASM_EXIT" != 0 ]; then
    grep -h '^FAIL' "$WORK/native.txt" "$WORK/wasm.txt"
    echo "FAILED wasm compare: the native side exited $NATIVE_EXIT and the WASM side $WASM_EXIT"
    return 1
  fi
  if ! cmp -s "$WORK/native.txt" "$WORK/wasm.txt"; then
    diff "$WORK/native.txt" "$WORK/wasm.txt" | head -n 5
    echo "FAILED wasm compare: the native and WASM lines differ"
    return 1
  fi
  n=$(grep -cv '^ok' "$WORK/native.txt")
  [ "$n" -gt 0 ] || { echo "FAILED wasm compare: no seed ran"; return 1; }
  echo "sha256 of the lines: $(sha256sum < "$WORK/native.txt" | cut -d' ' -f1)"
  echo "ok wasm compare: $n seeds, native and WASM lines equal"
}

# case_ <name> <native exit> <WASM exit> <native lines> <WASM lines> <judge's
# exit> <words its output must hold>: one made-up case for selftest.
case_() {
  NATIVE_EXIT=$2
  WASM_EXIT=$3
  printf '%b' "$4" > "$WORK/native.txt"
  printf '%b' "$5" > "$WORK/wasm.txt"
  out=$(judge)
  got=$?
  if [ "$got" = "$6" ] && printf '%s\n' "$out" | grep -qF -- "$7"; then
    echo "ok case $1"
  else
    echo "FAIL case $1: the judge exited $got, wanted $6, and said: $out"
    bad=$((bad + 1))
  fi
}

case "${1:-check}" in
  check)
    sides "$TARGET" || { echo "FAILED wasm compare: a build failed"; exit 1; }
    judge || exit 1
    ;;
  trap)
    sides "$TARGET/trap" --features sim/trap-width || { echo "FAILED wasm compare trap: a build failed"; exit 1; }
    n=$(grep -cv '^ok' "$WORK/native.txt")
    m=$(grep -cv '^ok' "$WORK/wasm.txt")
    same=$(grep -v '^ok' "$WORK/native.txt" | grep -cxFf "$WORK/wasm.txt")
    if [ "$NATIVE_EXIT" != 0 ] || [ "$WASM_EXIT" != 0 ] || [ "$n" = 0 ] || [ "$n" != "$m" ]; then
      grep -h '^FAIL' "$WORK/native.txt" "$WORK/wasm.txt"
      echo "FAILED wasm compare trap: each side must run every seed (native exited $NATIVE_EXIT with $n lines, WASM $WASM_EXIT with $m)"
      exit 1
    fi
    if [ "$same" != 0 ]; then echo "FAILED wasm compare trap: $same of $n seed lines are the same with the trap planted"; exit 1; fi
    echo "ok wasm compare trap: with the trap planted, all $n seed lines differ"
    ;;
  selftest)
    bad=0
    L='writes 1 160 00000000000000aa\nwrites 2 160 00000000000000bb\nok beside writes: 2 seeds\n'
    R='writes 1 160 00000000000000aa\nFAIL beside writes seed 2: the rows\n'
    case_ 'equal lines, both exit 0' 0 0 "$L" "$L" 0 'ok wasm compare: 2 seeds'
    case_ 'the native side exits 1 with no red line' 1 0 "$L" "$L" 1 'the native side exited 1'
    case_ 'the WASM side exits 1 with no red line' 0 1 "$L" "$L" 1 'the WASM side 1'
    case_ 'both sides red alike, the line shown' 1 1 "$R" "$R" 1 'FAIL beside writes seed 2'
    case_ 'one side red' 0 1 "$L" "$R" 1 'FAIL beside writes seed 2'
    case_ 'the lines differ' 0 0 "$L" 'writes 1 160 00000000000000aa\n' 1 'lines differ'
    case_ 'no seed ran' 0 0 '' '' 1 'no seed ran'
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
    echo "ok wasm compare selftest: 8 cases"
    ;;
  *) echo "usage: sh crates/wasm/compare.sh [check|trap|selftest]"; exit 2 ;;
esac

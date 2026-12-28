#!/bin/sh
# The disk round's stand-in (../README.md): every form at every tape rate, in
# turn, three rounds, one line a reading, then the table and the verdicts.
#
#   sh probes/disk/stand-in/run.sh <folder on the disk> <out folder> [on-top]
#
#   on-top    the second sitting: D on top of C, against C alone
#   SHORT=1   readings of 2 s, to check this runner; its numbers say nothing
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
FORMS="base early written direct"; TAPES="0 70 140"
if [ "${3:-}" = on-top ]; then FORMS="written both through"; TAPES="70 140"; fi
if [ $# -lt 2 ] || [ $# -gt 3 ] || [ ! -d "$1" ] || [ "${3:-on-top}" != on-top ]; then
  echo "usage: [SHORT=1] sh run.sh <folder on the disk> <out folder> [on-top]" >&2; exit 2
fi
DISK=$(cd "$1" && pwd)
mkdir -p "$2"; OUT=$(cd "$2" && pwd)
WORK=$DISK/fero-disk-stand-in
WARM=5; READ=20
if [ "${SHORT:-}" = 1 ]; then WARM=1; READ=2; fi

FREE=$(df -Pk "$DISK" | awk 'NR == 2 { print $4 }')
if [ "$FREE" -lt 39062500 ]; then # 40 GB in KiB
  echo "run.sh: $DISK has $((FREE * 1024 / 1000000000)) GB free, and the stand-in wants 40" >&2; exit 1
fi
if [ -e "$WORK" ]; then
  echo "run.sh: $WORK is there already: another run has it, or a run was killed. Remove it if none runs" >&2; exit 1
fi

# From here, so that the repo's pinned Rust builds it wherever it is called.
(cd "$HERE" && cargo build --release --locked --quiet --target-dir "$HERE/target")
BIN=$HERE/target/release/stand-in

mkdir "$WORK"
trap 'rm -rf "$WORK"' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM HUP

{
  echo "kernel: $(uname -r)"
  echo "file system: $(df -PT "$DISK" | awk 'NR == 2 { print $2 " on " $1 }'), $((FREE * 1024 / 1000000000)) GB free"
  if command -v findmnt > /dev/null; then echo "mounted: $(findmnt -no OPTIONS -T "$DISK")"; fi
  echo "a flush within a write (fua): $(cat "/sys/class/block/$(basename "$(readlink -f "$(df -P "$DISK" | awk 'NR == 2 { print $1 }')")")/queue/fua" 2> /dev/null || echo "not known")"
  echo "a reading: $READ s after $WARM s of warm-up"
} | tee "$OUT/box.txt"

: > "$OUT/readings.txt"
for round in 1 2 3; do
  for tape in $TAPES; do
    for form in $FORMS; do
      # What the reading before left to write must not land in this one.
      sync
      mkdir "$WORK/reading"
      line=$("$BIN" read $form $tape $WARM $READ "$WORK/reading")
      rm -rf "$WORK/reading"
      echo "round $round $line" | tee -a "$OUT/readings.txt"
    done
  done
done

"$BIN" table "$OUT/readings.txt" > "$OUT/table.md"
if [ "${SHORT:-}" = 1 ]; then
  echo "A SHORT run: it checks the runner and is no reading." >> "$OUT/table.md"
fi
echo
cat "$OUT/table.md"

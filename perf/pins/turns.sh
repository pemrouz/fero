#!/bin/sh
# Runs a pin in turns of forms (spec/SHELL.md 2.15 item 8, and 5.5, "The look
# at a thread a group: what `perf/` reads, the picks"):
#
#   sh perf/pins/turns.sh <out> <pin> <form>...
#
# <pin> is one of perf/pins/run.sh's pins, or `addon:<row>` for one of
# perf/addon/run.sh's rows. Each <form> is `base` (the kept build
# TURNS_BASE names, made by perf/pins/keep.sh), `one`, `group` or `shared`
# (the kernel threads asked: PINS_THREADS, or ADDON_THREADS for the addon) or
# `tree` (the tree's own, nothing asked), each with `+meter` for a run with
# the meter on (perf09 and perf09-writer only), its kept files in a folder.
# It runs TURNS_ROUNDS rounds (3), the forms in the order given in each,
# one run at a time: each run's output in <out>/<form>-<round>.txt
# (<form>-meter-<round>.txt when metered, and its kept files in
# <out>/<form>-meter-<round>/). Then perf/pins/turns.py reads them: each
# form's readings side by side, each against `base` when it ran, and, with
# `one+meter` and `group+meter`, (a) to (c) by `look.py split`; that goes
# to the standard output and to <out>/turns.txt. It never runs into a
# folder that holds a turns.txt.
#
# HT4's check: sh perf/pins/turns.sh <out> perf09 one+meter group+meter one group
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
cd "$root"
if [ $# -lt 3 ]; then
  echo "usage: sh perf/pins/turns.sh <out> <pin> <form>..." >&2
  exit 2
fi
out=$1
pin=$2
shift 2
forms="$*"
case $pin in
addon:p4-real | addon:kernel-step | addon:line | addon:reads) runner=addon ;;
perf08 | perf08-load | perf09 | perf09-writer | rt1 | perf11) runner=pins ;;
*) echo "FAIL turns: no pin $pin" && exit 2 ;;
esac
base=${TURNS_BASE:-}
for form in $forms; do
  f=${form%+meter}
  case $f in
  base)
    if [ -z "$base" ]; then echo "FAIL turns: base needs TURNS_BASE, a folder perf/pins/keep.sh made" && exit 2; fi
    ;;
  one | group | shared | tree) ;;
  *) echo "FAIL turns: no form $form" && exit 2 ;;
  esac
  if [ "$f" != "$form" ]; then
    case $pin in
    perf09 | perf09-writer) ;;
    *) echo "FAIL turns: +meter reads perf09 and perf09-writer only" && exit 2 ;;
    esac
  fi
done
if [ -e "$out/turns.txt" ]; then
  echo "FAIL turns: the folder holds a turns.txt already, which is never run over"
  exit 1
fi
mkdir -p "$out"
out=$(cd "$out" && pwd)
if [ -n "$base" ]; then base=$(cd "$base" && pwd); fi
# Only each run's own form sets these.
unset PINS_THREADS PINS_BUILD PINS_METER PINS_KEEP ADDON_THREADS ADDON_BUILD
rounds=${TURNS_ROUNDS:-3}
echo "turns: $pin, $rounds rounds of: $forms; started $(date -u +%Y-%m-%dT%H:%M:%SZ)"
r=1
while [ "$r" -le "$rounds" ]; do
  for form in $forms; do
    f=${form%+meter}
    name=$f-$r
    set --
    if [ "$f" != "$form" ]; then
      name=$f-meter-$r
      set -- PINS_METER=1 PINS_KEEP="$out/$name"
    fi
    case $runner:$f in
    pins:base) set -- "$@" PINS_BUILD="$base" ;;
    pins:one | pins:group | pins:shared) set -- "$@" PINS_THREADS="$f" ;;
    addon:base) set -- "$@" ADDON_BUILD="$base" ;;
    addon:one | addon:group | addon:shared) set -- "$@" ADDON_THREADS="$f" ;;
    esac
    if [ $runner = pins ]; then
      set -- "$@" sh perf/pins/run.sh "$pin"
    else
      set -- "$@" sh perf/addon/run.sh "${pin#addon:}"
    fi
    status=0
    env "$@" >"$out/$name.txt" 2>&1 || status=$?
    echo "status $status" >>"$out/$name.txt"
    echo "turns: $name ended $(date -u +%H:%M:%SZ), status $status"
  done
  r=$((r + 1))
done
python3 -I "$here/turns.py" "$out" "$pin" "$rounds" $forms | tee "$out/turns.txt"

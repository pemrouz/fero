#!/bin/sh
# Runs a pin in turns of forms (spec/SHELL.md 5.5, "Turns of builds and
# thread settings"):
#
#   sh perf/pins/turns.sh <out> <pin> <form>...
#
# <pin> is one of perf/pins/run.sh's pins, or `addon:<row>` for one of
# perf/addon/run.sh's rows. Each <form> is `base` (the kept build
# TURNS_BASE names, made by perf/pins/keep.sh), `kept-<c>` (the kept build
# in the folder of that name in TURNS_KEPT), `one`, `group` or `shared`
# (the kernel threads asked: PINS_THREADS, or ADDON_THREADS for the addon) or
# `tree` (the tree's own, nothing asked), with at most one of `+meter`, a
# run with the meter on (perf09 and perf09-writer only), its kept files in a
# folder, and `+own`, the measured server alone on half the processors
# (PINS_OWN or ADDON_OWN). A build's folder, `base`'s or a `kept-<c>`, may
# hold a file `dials`: its one line goes to that form's runs as PINS_DIALS
# (ADDON_DIALS for the addon), so one build runs under several dials, a
# folder each (a copy of the build, its files linked). It runs TURNS_ROUNDS rounds (3), the forms in the
# order given, each round starting one form later than the last (the second round at the second
# form), so no form always runs after the same one; one run at a time: each run's output in
# <out>/<form>-<round>.txt (<form>-meter-<round>.txt or
# <form>-own-<round>.txt, and a metered run's kept files in
# <out>/<form>-meter-<round>/). Then perf/pins/turns.py reads them: each
# form's readings side by side, each against the base of its own kind
# (`base`, `base+meter`, `base+own`) when it ran, and, with `one+meter` and
# `group+meter` or `shared+meter`, (a) to (c) by `look.py split`; that goes
# to the standard output and to <out>/turns.txt. With TURNS_CHAIN=1 each
# form is judged against the form before it instead, so the forms in order
# are a round's steps. It never runs into a folder that holds a turns.txt.
#
# A run whose file ends with its `status` line is done and is not run
# again, so a series that stopped goes on where it stopped. TURNS_TIMING,
# if set, is a command each run goes after (the laptop's idle check); when
# it fails, the series stops with its status and no run is made.
#
# For example: sh perf/pins/turns.sh <out> perf09 one+meter shared+meter one shared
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
  f=${f%+own}
  case $f in
  base)
    if [ -z "$base" ]; then echo "FAIL turns: base needs TURNS_BASE, a folder perf/pins/keep.sh made" && exit 2; fi
    built=$base
    ;;
  kept-*)
    if [ ! -d "${TURNS_KEPT:-}/$f" ]; then echo "FAIL turns: $f needs TURNS_KEPT, a folder holding $f" && exit 2; fi
    built=$TURNS_KEPT/$f
    ;;
  one | group | shared | tree) built= ;;
  *) echo "FAIL turns: no form $form" && exit 2 ;;
  esac
  if [ -n "$built" ] && [ -e "$built/dials" ] && ! awk 'END { exit !(NR == 1 && $0 != "" && $0 !~ /[[:space:]]/) }' "$built/dials"; then
    echo "FAIL turns: $f's dials file holds one line of dials, name=value,... with no space" && exit 2
  fi
  case $form in
  "$f" | "$f+own") ;;
  "$f+meter")
    case $pin in
    perf09 | perf09-writer) ;;
    *) echo "FAIL turns: +meter reads perf09 and perf09-writer only" && exit 2 ;;
    esac
    ;;
  *) echo "FAIL turns: no form $form" && exit 2 ;;
  esac
  if [ "$form" = "$f+own" ]; then
    case $pin in
    rt1 | addon:kernel-step | addon:reads) echo "FAIL turns: +own does not read $pin" && exit 2 ;;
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
unset PINS_THREADS PINS_BUILD PINS_METER PINS_KEEP PINS_OWN PINS_DIALS ADDON_THREADS ADDON_BUILD ADDON_OWN ADDON_DIALS
rounds=${TURNS_ROUNDS:-3}
echo "turns: $pin, $rounds rounds of: $forms; started $(date -u +%Y-%m-%dT%H:%M:%SZ)"
r=1
while [ "$r" -le "$rounds" ]; do
  # A form after one that left the disk busy meets it every round unless the order turns (5.5).
  # shellcheck disable=SC2086
  order=$(echo $forms | awk -v k="$r" '{ for (i = 0; i < NF; i++) printf "%s ", $((i + k - 1) % NF + 1) }')
  for form in $order; do
    f=${form%+meter}
    f=${f%+own}
    name=$f-$r
    set --
    case $form in
    *+meter)
      name=$f-meter-$r
      set -- PINS_METER=1 PINS_KEEP="$out/$name"
      ;;
    *+own)
      name=$f-own-$r
      if [ $runner = pins ]; then set -- PINS_OWN=1; else set -- ADDON_OWN=1; fi
      ;;
    esac
    if [ -f "$out/$name.txt" ] && tail -n 1 "$out/$name.txt" | grep -q '^status '; then
      echo "turns: $name ran already"
      continue
    fi
    built=
    case $runner:$f in
    pins:base) built=$base && set -- "$@" PINS_BUILD="$built" ;;
    pins:kept-*) built=$(cd "$TURNS_KEPT/$f" && pwd) && set -- "$@" PINS_BUILD="$built" ;;
    addon:kept-*) built=$(cd "$TURNS_KEPT/$f" && pwd) && set -- "$@" ADDON_BUILD="$built" ;;
    pins:one | pins:group | pins:shared) set -- "$@" PINS_THREADS="$f" ;;
    addon:base) built=$base && set -- "$@" ADDON_BUILD="$built" ;;
    addon:one | addon:group | addon:shared) set -- "$@" ADDON_THREADS="$f" ;;
    esac
    if [ -n "$built" ] && [ -e "$built/dials" ]; then
      if [ $runner = pins ]; then set -- "$@" PINS_DIALS="$(cat "$built/dials")"; else set -- "$@" ADDON_DIALS="$(cat "$built/dials")"; fi
    fi
    if [ $runner = pins ]; then
      set -- "$@" sh perf/pins/run.sh "$pin"
    else
      set -- "$@" sh perf/addon/run.sh "${pin#addon:}"
    fi
    if [ -n "${TURNS_TIMING:-}" ]; then
      rc=0
      ${TURNS_TIMING} || rc=$?
      if [ $rc != 0 ]; then
        echo "turns: stopped before $name: the timing command ended with status $rc"
        exit $rc
      fi
    fi
    rm -f "$out/$name.txt"
    # A metered run stopped part way leaves kept files that are not its own.
    case $form in *+meter) rm -rf "${out:?}/$name" ;; esac
    status=0
    env "$@" >"$out/$name.txt" 2>&1 || status=$?
    echo "status $status" >>"$out/$name.txt"
    echo "turns: $name ended $(date -u +%H:%M:%SZ), status $status"
  done
  r=$((r + 1))
done
python3 -I "$here/turns.py" "$out" "$pin" "$rounds" $forms | tee "$out/turns.txt"

#!/bin/sh
# What kernel threads each server of a run ran (spec/SHELL.md 5.5, "The look
# at a thread a group: what `perf/` reads, the picks"), from the `threads`
# field of the `node-<E>-<k>` files in its dir; a file with none is a build
# from before the setting, which ran one kernel thread.
#
#   sh perf/pins/ran.sh <want> <dir 0> <dir 1> <dir 2>
#
# <want> is `one`, `group` or `shared`, the setting the run asked for, or `-` when it
# asked for none. A line a server; with a setting asked, a server whose
# files do not all name it gives a FAIL line and the exit status 1.
set -eu
want=$1
shift
i=0
for d in "$@"; do
  ran=$(find "$d" -type f -name 'node-*' | while read -r f; do
    v=$(sed -n '1s/.* threads=\([a-z]*\).*/\1/p' "$f")
    echo "${v:-unnamed}"
  done | sort -u | tr '\n' ' ' | sed 's/ $//')
  if [ "$want" = - ]; then
    case $ran in
    '') echo "server $i: kernel threads: no node file" ;;
    unnamed) echo "server $i: kernel threads: one (its node files name none)" ;;
    *) echo "server $i: kernel threads: $ran" ;;
    esac
  elif [ "$ran" = "$want" ]; then
    echo "server $i: kernel threads: $ran"
  else
    echo "FAIL pins: server $i's node files name '${ran:-nothing}', not $want, so this is no reading"
    exit 1
  fi
  i=$((i + 1))
done

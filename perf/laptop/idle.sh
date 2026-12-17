#!/bin/sh
# idle.sh [--quick] <command> [args...]: wait until the laptop is idle, then run the command
# (spec/SHELL.md 5.5, "Part 1 as built"; the rules are in idle.py). It takes the place of the
# study box's timing lock in the rivals' copies, and is P4's TIMING with --quick. It writes
# nothing to stdout before the command: P4's runs write their readings there.
set -e
here=$(cd "$(dirname "$0")" && pwd)
mode=full
if [ "${1:-}" = --quick ]; then mode=quick; shift; fi
python3 -I "$here/idle.py" $mode
exec "$@"

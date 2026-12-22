#!/usr/bin/env python3
"""Rows 1 and 2 of the comparison (FRAME.md): `perf/pins/run.sh` in turns,
each run's output kept as `<out>/<pin>/<form>-<round>.txt`, where `judge.py`
reads it.

    python3 pins.py <out> --build <form>=<folder of perf/pins/keep.sh>...
                    [--rounds 1-5] [--pins perf09,perf08,perf08-load] [--forms one,group,shared]

The servers are the kept builds' `bare`; the client is this tree's `load`
for all. A void run is kept as `<form>-<round>-void.txt` and made once more.
A form may carry a name of its own, `<name>:<setting>=<folder>`, to run one
setting of two builds side by side.
"""

import argparse
import importlib.util
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
PINS = os.path.join(HERE, "..", "pins")


def main():
    p = argparse.ArgumentParser()
    p.add_argument("out")
    p.add_argument("--build", action="append", required=True)
    p.add_argument("--rounds", default="1-5")
    p.add_argument("--pins", default="perf09,perf08,perf08-load")
    p.add_argument("--forms", default="one,group,shared")
    a = p.parse_args()
    spec = importlib.util.spec_from_file_location("turns", os.path.join(PINS, "turns.py"))
    turns = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(turns)
    builds = {}
    for b in a.build:
        name, folder = b.split("=", 1)
        name, _, setting = name.partition(":")
        builds[name] = (setting or name, os.path.abspath(folder))
    forms = a.forms.split(",")
    lo, _, hi = a.rounds.partition("-")
    for k in range(int(lo), int(hi or lo) + 1):
        for pin in a.pins.split(","):
            os.makedirs(os.path.join(a.out, pin), exist_ok=True)
            for form in forms if k % 2 else reversed(forms):
                setting, folder = builds[form]
                env = dict(os.environ, PINS_THREADS=setting, PINS_BUILD=folder)
                for name in (f"{form}-{k}-void.txt", f"{form}-{k}.txt"):
                    out = subprocess.run(["sh", os.path.join(PINS, "run.sh"), pin], env=env, text=True,
                                         stdout=subprocess.PIPE, stderr=subprocess.STDOUT).stdout
                    m = re.search(turns.READ[pin][0], out, re.M)
                    why = [w for w in turns.voids(out) if w != "not a pass by its own reading"]
                    if m and not why:
                        name = f"{form}-{k}.txt"
                    with open(os.path.join(a.out, pin, name), "w") as f:
                        f.write(out)
                    print(f"{pin} {form} {k}: {m.group(1) if m else 'no reading'}{' void: ' + str(why) if why else ''}",
                          flush=True)
                    if m and not why:
                        break


if __name__ == "__main__":
    sys.exit(main())

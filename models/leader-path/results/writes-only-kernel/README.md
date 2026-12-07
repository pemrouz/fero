# The kernel's writes-only record

The kernel's path, KernelPath, run by the page's writes-only reading ([the page](../../README.md), "The kernel's readings", Stage B), for the pick `kag-c0`, as step B10 of the kernel's build ([crates/kernel/DESIGN.md](../../../../crates/kernel/DESIGN.md) 5.3 and 6). The dial and this folder were named on the page before the run, in commit `0d93f17`, and the dial built in `b3cfd41`. This folder is not the page's record: that is `results/`'s own files, run with calls, and stage D's. This run never stands for it.

**When.** 2026-12-07, from 01:08:06 to 01:20:15 UTC: 729 seconds, at commit `b3cfd41`. One box with 4 cores, shared with other work, builds among it; the load average was 2.00 at the start and 4.10 at the end. Rust 1.97.0, x86_64. 2 sweep processes.

**The command.**

```sh
CORE=kernel WRITES_ONLY=1 OPTIONS=kag-c0 JOBS=2 sh models/leader-path/run.sh
```

It ran, in this order:

```sh
sim-run lead-scripts --option kag-c0 --writes-only --path kernel
sim-run lead-sweep --option kag-c0 --shard 0/2 --heal 200 --writes-only --path kernel   # and --shard 1/2, at the same time
sim-run lead-cover --option kag-c0 --writes-only --path kernel <the two shard files>
sim-run lead-plants --option kag-c0 --heal 200 --writes-only --path kernel
```

It ended `ok leader-path`, exit 0.

**The files.**

| File | What it holds |
|---|---|
| [runs.txt](runs.txt) | the scripts' last line, then per configuration its `sweep` and `order` lines, then the sweep's `ok` line |
| [cover.txt](cover.txt) | the 19 minima of the reading, the monitors' line and the cover's `ok` line |
| [plants.txt](plants.txt) | one line per rule id the kernel switches off (28), each part of its row, then the stage-B count, T4 and the plants' `ok` line |
| [scripts.txt](scripts.txt) | every line of the scripts' run, each script with no plant |

**What it gave, by the reading's gate** (items 1 to 5, items 3 and 4 as the page reads them on the kernel's path since step B9, and the plants by the design's 5.4 gate 10):

1. The sweep: all 8,000 seeds green, 1,000 of each configuration. The longest heal took 56 of the 200 calm ticks, in `tail` *(measured: runs.txt)*.
2. The cover: the seeds add up, all 19 minima met, and every monitor compared where the reading says *(measured: cover.txt)*.
3. The scripts: the 10 scripts green with no plant (on the kernel's path a script's plants run in `lead-plants`, one part a process) *(measured: scripts.txt)*.
4. The plants: `stage B: 17 of 17 ids with page plants caught`, so the 21 stage-B plants they carry are caught; s10 (`stream-numbers.8`) reached and caught by `answers` at seed 1 of `tail` *(measured: plants.txt)*.
5. T4: 28 of 28 switchable ids caught, 26 of them by a monitor in every part, against a bar of 24; every id read by the normal rule, every part reached *(measured: plants.txt)*.

So the kernel meets the writes-only reading's gate.

**Against the model's baseline** ([writes-only-model/](../writes-only-model/README.md)), line by line, as the page fixed before the run. Every line of `runs.txt` and `cover.txt` is the baseline's but for the four things the page named: each configuration's digest, the words `, kernel path` that end the run's last lines, the scripts' line (10 of 10 here, where the baseline ran 28 with its plants), and `plants.txt`, whose lines here are a rule id each. So each configuration's seed count, longest heal, seeds over 200, `order` counts and pairs checked, and each of the 19 minima's counts, are the model's exactly. No other line differs, and no seed is red *(checked: a diff of both files with the digests and those words taken out)*.

**And as WASM.** The same reading's seed lines for a shard of each configuration, 800 seeds in all, are the same native and in the WASM build ([crates/wasm/compare.sh](../../../../crates/wasm/README.md), the design's 5.4 gate 4), run at commit `b6aa197`, whose kernel and simulator are this run's.

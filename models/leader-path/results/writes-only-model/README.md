# The model's writes-only baseline

The model's path, ModelPath, run by the page's writes-only reading ([the page](../../README.md), "The kernel's readings", Stage B), for the pick `kag-c0`. The reading was fixed in git before this run, in commit `004e095`. This folder is not the page's record: that is `results/`'s own files, run with calls. This run never stands for it.

**When.** 2026-12-03, from 17:02:18 to 17:11:03 UTC: 525 seconds, at commit `72b700c`. One box with 4 cores, shared with other work; the load average was 2.06 at the start and 1.81 at the end. Rust 1.97.0, x86_64. 2 sweep processes.

**The command.**

```sh
WRITES_ONLY=1 OPTIONS=kag-c0 JOBS=2 sh models/leader-path/run.sh
```

It runs, in this order:

```sh
sim-run lead-scripts --option kag-c0 --writes-only
sim-run lead-sweep --option kag-c0 --shard 0/2 --heal 200 --writes-only   # and --shard 1/2, at the same time
sim-run lead-cover --option kag-c0 --writes-only <the two shard files>
sim-run lead-plants --option kag-c0 --heal 200 --writes-only
```

**The files.**

| File | What it holds |
|---|---|
| [runs.txt](runs.txt) | the scripts' last line, then per configuration its `sweep` and `order` lines, then the sweep's `ok` line |
| [cover.txt](cover.txt) | the 19 minima of the reading, the monitors' line and the cover's `ok` line |
| [plants.txt](plants.txt) | one line per stage-B plant, then the plants' `ok` line |
| [scripts.txt](scripts.txt) | every line of the scripts' run: each script with no plant, then with each stage-B plant that names it (a later run, below) |

**What it gave, by the reading's gate** (items 1 to 4; item 5, T4, is the kernel's alone):

1. The sweep: all 8,000 seeds green, 1,000 of each configuration. The longest heal took 56 of the 200 calm ticks, in `tail` *(measured: runs.txt)*.
2. The cover: the seeds add up, all 19 minima met, and every monitor compared where the reading says *(measured: cover.txt)*.
3. The scripts: 28 of 28, the 10 scripts green and each of their 18 stage-B plant runs caught by a monitor of its row *(measured: runs.txt holds the last line, 28 of 28; the split into 10 and 18 is in scripts.txt)*.
4. The plants: 21 of 21 caught by a monitor of their row. s10 was reached: caught by `answers` at seed 1 of `tail` *(measured: plants.txt)*.

So the baseline meets its gate.

**Read with it.** No seed broke a writer's order. The pairs the `order` monitor checked are the same, 28,076,835, in each of the six configurations that share `base`'s mix and length: a client's draws do not depend on the world, and with no call every write ends with a definite answer, so each of those configurations checks the same pairs. `calls` and `free` have mixes of their own *(measured: runs.txt; reasoned)*.

**After the review (2026-12-03).** The review of step 0.5 found that the page let s10 count only if a seed both reached and caught it, so s10 could never fail. The page now reads s10 as the kernel's design does: it counts only if reached, and reached but not caught is a FAIL ("s10's reading, changed", on the page). The runner now measures reach on the model's path. The stage-B plants ran again by that reading at commit `69270a6`, from 17:39:22 to 17:39:25 UTC (`sim-run lead-plants --option kag-c0 --heal 200 --writes-only`), and gave plants.txt byte for byte: s10 reached and caught by `answers` at seed 1 of `tail`. The same review found that runs.txt keeps only the scripts' last line, so the split of 28 into 10 scripts and 18 plant runs was in no file. scripts.txt holds every line of `sim-run lead-scripts --option kag-c0 --writes-only`, run at the same commit at 17:45:47 UTC; its last line is the one in runs.txt. Neither run changed the scripts, the sweep or the cover, whose code it did not touch.

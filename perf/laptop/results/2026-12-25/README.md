# The laptop's sheet, sixth sitting (2026-12-25)

This sitting ran `sh perf/laptop/run.sh cut`, then `sheet`, on the laptop (WSL2, Ubuntu 24.04, an i7-10750H with 12 hardware threads, Node 22.24.0, Rust 1.97.0). It ran at commit `c9070e9c` from 10:49 to 13:19 UTC on 25 December, for P4's round (spec/SHELL.md 5.5, "What is owed"). That commit holds the round's second cut, the take made ahead: under several kernel threads each thread steps its gather as it passes the wake on, so the main thread's take waits for no thread. The base is `de6849f6`, the commit just before it, built with the same cargo profile. Both run shared threads with the held seal.

`sheet.md` keeps the section this sitting added to the sheet, as `run.sh sheet` wrote it, byte for byte (sha256 `43172d86…`). The raw runs stay on the laptop.

**The clock and the box.** The clock was never off. Of 30 idle checks, one failed: Windows was busy for ten minutes before PERF-09's last run, so the first start stopped there. The second start ran that run and PERF-11. PERF-09's two void runs below came just before that stop.

## What it found

Each line gives the middle of three rounds. "Worse" and "not worse" are against the base's worst round, as `turns.py` reads it.

1. **P4's plain case is under a third of the base's, and within its bar.**
   - p99 with the wake: the cut 0.3005 ms, the base 0.8235. Every run of the cut beat every run of the base: 0.2215 to 0.3295, against 0.821 to 0.968.
   - Pooled over three runs: 0.2810 ms against the bar of 0.3 ms, the first reading of this row within it on shared threads. The base pooled 0.8435.
   - The p50 is lower too: 0.094 ms against the base's highest, 0.158.
   - With calls, 0.8725 against 1.2605, and with the running sum, 1.0325 against 1.827. Every run beat every base run in both, and both still miss the bar (pooled 0.880 and 1.263).
2. **PERF-08 is not worse.** p99 1,947 µs against the base's 2,875 and its worst, 4,207. The p50 is no higher: 1,222 µs against 1,235.
3. **PERF-09 is not judged.** A run of each side was void with a block, the base's third and the cut's second. The other runs read 353,103 and 410,411 writes a second for the base, 419,036 and 359,672 for the cut.
4. **PERF-11 is worse.** 614,795 deliveries a core-second against the base's worst, 640,022 (its middle 648,763), about 5 % lower. The follower's batches held 23.6 to 23.8 writes, against 24.6 to 24.9 (and 36.0 in one base round), also about 5 % fewer. PERF-11's look found that its ratio follows the writes a batch (5.5), so this reads as smaller batches, not dearer delivery. Why the batches are smaller is not measured. One likely reading: takes now come sooner, and each gather seals a held step.

## The verdict, by the rule fixed before the sitting

The cut is not kept by the page's rule. On its row, P4's plain case, each of its runs beat each of the base's, and the p50 guard holds there and on PERF-08. Calls, the sum and PERF-08 are not worse, and PERF-09 is not judged. But PERF-11, a row it reaches, has a middle worse than the base's worst. Keeping it anyway would be a looser reading, so it goes to the owner as [card 0027](../../../../spec/cards/0027-take-ahead.md), with the shape PERF-11's own round found. Until the answer, the cut's code is out of the tree.

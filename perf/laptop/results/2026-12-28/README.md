# The laptop's sheet, eighth sitting (2026-12-28)

This sitting ran `sh perf/laptop/run.sh designs`, then `sheet`, on the laptop (WSL2, Ubuntu 24.04, an i7-10750H with 12 hardware threads, Node 22.24.0, Rust 1.97.0), from 14:18 to 17:47 UTC on 28 December. It is the disk round's sitting ([probes/disk/README.md](../../../../probes/disk/README.md), "The pins"). The tree was `7d9391ef`: the disk designs' stand-in with its `on-top` form, and the `designs` step. Each server ran from a build kept at its commit (`perf/pins/keep.sh`):

- **The base** is `42460e72`: design C built in, its two dials off, so it does nothing.
- **C** is the base with the dials `first=24`, and **C with refill** the base with `written=4,first=4` (a build's `dials` file).
- **A** is `8f555bb8`: the base with design A. **A and C** is A with C's dials.

PERF-09 ran all five forms; PERF-08, PERF-11 and P4's batch line ran the base, C and A; three rounds each, the forms in turn, each run after the idle check. Then the stand-in ran on top: D on top of C, against C alone. `sheet.md` keeps the section the sitting added to the sheet, as `run.sh sheet` wrote it, byte for byte (sha256 `e14361f8…`), and `runs.md` each run's own lines in the order the runs started. The rest of the raw runs stays on the laptop. No run file holds a server's tape bytes, journal bytes or flush times, and the servers' own output is cleared before the next run.

**The clock and the box.** Every run ended with status 0, every idle check passed, and nothing stopped. Windows's time service set the clock back 3.27 s at 16:44:57 UTC, inside P4's second base run. By that run's phase lengths and the laptop's processor record, it fell in the calls' fill, which is not timed, about 20 s from either timed window. The series' own check let it through: 3.27 s is under 0.1 % of the series' 4,780 s. So that run counts as the check was fixed before the sitting. From the next sitting the clock is also read between two runs of a series, so a step inside one run stops it (spec/SHELL.md 5.5, "The clock").

## What it read

Each line gives the middle of three rounds. "Worse" and "not worse" are against the base's worst round, as `turns.py` reads it.

1. **PERF-09, writes a second.** The base 401,046; C 414,147; C with refill 400,934; A 445,096; A and C 443,888. Every form is not worse. Only A beat each base run: its lowest run, 443,996, is above the base's highest, 409,685. The base's first round (324,148) and A and C's first (332,333) read well below their other rounds.
2. **PERF-08, p99.** The base 1,916 µs; C 3,057, not worse; A 4,228, worse than the base's worst, 4,074. The p99s fall in two groups in every build, 1.6 to 2.0 ms and 3.0 to 4.4 ms, so the middle falls on whichever side two runs land. The p50 guard reads higher for both: 1,209 and 1,204 µs against the base's highest, 1,199. Each run's p50 lay between 1,196 and 1,210 µs in every build.
3. **PERF-11, deliveries a core-second.** The base 1,132,720; A 1,137,041, not worse; C 726,005, worse by 36 %, on all three rounds. Every build delivered the same, about 1,280,000 a second: with C server 2 spent 17.5 to 17.9 s of processor over the 10 s, against 11.2 to 11.4 s in the base and A. Its follower's batches held 7.8 writes, against 21.8 in the base and 21.5 in A, and its deliveries were younger: the middle 6 ms and 99 in 100 within 12 ms, against 10 and 16. Why was not measured.
4. **P4's batch line, p99 with the wake.** C beat each base run in all three cases: calls 0.625 ms against the base's 0.9725, plain 0.1655 against 0.2485, the sum 1.059 against 1.3135, with the p50 no higher. A is worse with calls (1.0245 against the base's worst, 0.9775), and not worse plain (0.252) or with the sum (1.394). Pooled over three runs, plain is within its bar of 0.3 ms in every build; calls and the sum miss in every build.
5. **The stand-in.** D on top of C fails for both of its forms, `both` and `through`, at a tape of 70 and of 140 MB/s, against C alone.

What each design's reading means for the round is judged by the rules in probes/disk/README.md, fixed before the sitting.

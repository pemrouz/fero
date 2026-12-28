# The laptop's sheet, seventh sitting (2026-12-27)

This sitting ran `sh perf/laptop/run.sh cut`, then `sheet`, then `wait` and `sheet` again, on the laptop (WSL2, Ubuntu 24.04, an i7-10750H with 12 hardware threads, Node 22.24.0, Rust 1.97.0). It ran at commit `ca87d2e2` from 22:41 on 27 December to 02:44 UTC on 28 December, for PERF-11's round (spec/SHELL.md 5.5, "What is owed"). The cut step judged the round's three steps, each against the one before it (`TURNS_CHAIN=1`):

1. `8bad00de`, against the base `5c6475fb`: a kernel thread that leads no group opens no wake's window (spec/SHELL.md 2.2).
2. `2bfafbb6`, against step 1: such a thread does not spin before it parks either.
3. The tip, `shared` at `ca87d2e2`, against step 2: one `DELTA` for a place, made once a seal (client/DESIGN.md 2.10). Between step 2 and the tip, only this changed in the server. The other commit there moves code that a release build leaves out, and the rest are pages and TypeScript.

Every build runs shared threads with the held seal and the take made ahead. Then the wait step read the wait before a delivery (V5-87) at `5276396f`, from 02:46 to 03:11 UTC: the tip's server, with only tools and pages changed. `sheet.md` keeps the two sections this sitting added to the sheet, as `run.sh sheet` wrote them, each byte for byte (sha256 `898d9815…` and `c7538773…`). The raw runs stay on the laptop.

**The clock and the box.** The clock was never off, every idle check passed, and nothing stopped. One run of 57 failed: P4's third base run, whose second fill took 97 s, not 66, and then ended `FAIL` with server 2 blocked 5 times. The laptop's processor record shows a burst of other work on Windows during that fill, from about 15 % busy to a minute's mean of 73 %. The run is void and was not made again.

## What it found

Each line gives the middle of three rounds. "Worse" and "not worse" are against the worst round of the build before, as `turns.py` reads it.

1. **PERF-11 rose at each step, and every run beat every run of the build before.**
   - In deliveries a core-second: the base 611,556; step 1 695,677 (+14 %); step 2 758,380 (+9 %); the tip 837,694 (+10 %). That is +37 % over the round, still 3.6 times short of the bar of 3,000,000.
   - The follower's batches held 22.0 to 23.1 writes in every build after the base, and 23.1 to 25.7 in the base. So the gain is cheaper delivery, not larger batches, which PERF-11's ratio would also follow (5.5).
2. **PERF-08 is not worse at any step.** p99 2,823 µs for the base, 2,229, 2,808, then 2,799. The p50 guard holds at each step: 1,210, 1,198, then 1,200 µs against the highest before (4,207, 4,202, 1,212). The first round of the base and of step 1 read high (9,456 and 6,590 µs); the later rounds read 1,881 to 2,823.
3. **PERF-09 is not worse at steps 1 and 2. At the tip it is worse by 0.3 %.**
   - The base 403,091 writes a second; step 1 416,408; step 2 417,513.
   - The tip 412,189, against step 2's worst run, 413,351. Its runs read 408,190 to 421,173, against step 2's 413,351 to 420,633.
4. **P4's batch line: step 1 is not judged, step 2 is not worse, and the tip is worse with the running sum.**
   - Step 1 against the base: not judged. The base's third run is void.
   - Step 2 against step 1: not worse in all three cases. With calls, every run beat every run of step 1: 0.9205 ms against step 1's worst, 1.7875. Plain 0.2555 against 0.2755, with the p50 lower, 0.074 against 0.0965. With the sum, 1.382 against 2.083.
   - The tip against step 2: with calls, 0.9445 against 0.959, and plain 0.3025 against 0.3125, both not worse, with the p50 no higher (0.099 against 0.099). With the sum it is **worse**: 1.589 against step 2's worst, 1.3835. The sum's runs spread wide in every build, 1.17 to 2.08 ms for step 1.
   - Pooled over three runs, the plain case is within its bar of 0.3 ms in every build after the base: 0.2485, 0.2540 and 0.2680 ms. With calls and with the sum it misses in every build.
5. **Where the tip's code runs (read from the code, not measured).** One `DELTA` for a place changes only how a seal frames deliveries to links that subscribe. With no subscription, a seal frames nothing, and the new code does no work. PERF-09 and P4's batch line have no subscriber: P4's running sum reads the rows through the main thread's line, not through a link. So the two rows that read worse at the tip are rows where its code does no work.

## The verdict, by the rule fixed before the sitting

- **Step 2 (`2bfafbb6`) is kept.** On its own row, PERF-11, each of its runs beat each of step 1's. Every other judged pin is not worse, and the p50 guards hold.
- **Step 1 (`8bad00de`) is not kept by the rule, and does not fail it either.** On PERF-11 each of its runs beat each of the base's, and PERF-08 and PERF-09 are not worse. But its P4 comparison has no result: a void run voids the reading and is not made again. The rule keeps a cut only when every judged pin it reaches is shown no worse, so keeping step 1 is the owner's call. Step 2 is built on it.
- **The tip's step, one `DELTA` for a place, is not kept by the rule.** On PERF-11 each of its runs beat each of step 2's, but PERF-09 and P4's sum case read worse than step 2's worst. Keeping it anyway would be a looser reading, so it goes to the owner as [card 0029](../../../../spec/cards/0029-delivery-steps.md). Until the answer, its code is out of the tree.

## The wait before a delivery

Recorded for the owner's pick of a default, never judged ([card 0030](../../../../spec/cards/0030-delivery-wait-default.md)). PERF-11 ran three rounds of each wait in turn. A delivery's age reads up to a tick (5 ms) over the real one, the same at every wait.

- **Deliveries a core-second rose with the wait:** 842,098 at 0, 975,749 at 2 ms (+16 %), 1,154,120 at 5 ms (+37 %). The three runs at each wait lie within 1.6 % of each other. At 0 it is close to the tip's own reading above, 837,694.
- **The ages rose by less than the wait:** the middle 7, 8 and 10 ms, and 99 in 100 within 12, 13 and 16 ms. The slowest delivery of a run read 17 to 23 ms at every wait.
- **The batches did not grow** (20.9 to 23.2 writes a batch), so the gain is not larger batches. By the design it is fewer frames, several batches each (client/DESIGN.md 2.10, "The wait before a frame"); frames were not counted here.

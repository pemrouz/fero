# The laptop's sheet, third sitting (2026-12-21)

This sitting ran `sh perf/laptop/run.sh meter`, then `dials`, then `sheet`, on the laptop (WSL2, Ubuntu 24.04, 12 hardware threads). It ran at commit `5ccff511`, from 08:40 to 10:48 UTC (spec/SHELL.md 5.5, "PERF-09's look on the laptop" and "The dials: the picks"). Each of the 37 timed runs came after a full idle check, and every check passed. The clock was never more than 0.1 ms off.

`sheet.md` keeps the two sections this sitting added to the sheet, as `run.sh sheet` wrote them, byte for byte (sha256 `d934fd60…` for the dials and `14d20d35…` for the look). The rest of that sheet repeats the second sitting's readings, kept in [../2026-12-20](../2026-12-20/README.md). The raw runs stay on the laptop.

## What it found

Nothing here is judged. It is all recorded for the owner, beside the cloud box's reading.

1. **PERF-09's look names server 1's kernel thread again, now with a processor to itself.** The look's rule 1 counts a thread as the cause when it has work for at least 90 % of the window.
   - The kernel thread had work for 99.0 % and 99.0 % of the window in two of the three metered PERF-09 runs, and 97.2, 97.4 and 95.5 % in the three one-writer runs.
   - It waited for a processor under 1 % of the window. On the cloud box it waited 22 to 25 %.
   - No other thread of server 1 came near 90 %. The busiest were the link threads, at up to 34 % on a processor plus waiting.
   - In the second metered run it read 89.9 %, just under the line. In that run the journal took 9.4 ms a flush, where the other runs took 2.5 to 2.8 ms. That is the slow speed the second sitting found on this disk. The journal's writes and flushes took 88.0 % of the window, so rule 2 names nothing in that run either.
2. **A write costs the same work on the laptop as on the cloud box.**
   - Server 1's kernel thread was busy 3.62 to 3.89 µs a write answered. On the cloud box, which held the thread back, it was 4.81 to 5.60 µs.
   - On a processor, less the spin, it was 3.65 to 3.93 µs. On the cloud box it was 3.59 to 4.29 µs.
   - At a whole core, 3.7 µs a write carries about 270,000 writes a second. That is what PERF-09 reads.
   - The split by input is like the cloud box's: client frames 54 to 63 % of the window, the journal's marks 12 to 23 %, member frames 11 to 23 %, the steps' effects 15 to 17.5 %.
   - So the cloud box's profile stands for both machines, as the picks said. By rule 4 the cause is still the server's shape (spec/SHELL.md 7.3 item 20).
3. **PERF-09 itself.**
   - Plain: 243,497, 243,859 and 259,271 writes a second, middle 243,859. The second sitting read 269,992.
   - With the meter on: middle 266,496. The meter's cost is lost in the spread.
   - One writer with 4,096 in flight: 250,048 to 260,179.
   - Each follower's kernel thread was busy 60 to 69 %. The followers would bind next.
4. **A large picture now arrives whole, and the kernel step stays short while it goes.** This is the rows on the addon's kernel step again, since a picture is built across steps.
   - Pictures: 55 whole, 0 cut. The second sitting read 0 whole and 2,001 cut.
   - The kernel step's p99 while they go: 0.394 ms, against 10 ms or more before.
   - While the main thread passes over every row: 0.330 ms.
5. **The dials: neither moves, by the page's rule.**
   - No value of `ready` passes.
   - For `threads`, two runs are void: PERF-11's third round at the code's 2 and at 1, each with its writer under 19,000 a second. So 2 stays, and no run is made again.
   - Beside the rule, recorded only: on every run that was not void, one link thread read above two on both rows. PERF-09 read 298,867 to 303,680 against 263,138 to 269,948, and PERF-11 read 1.19 to 1.30 million a core-second against about 746,000. Four threads read near two.
   - The void runs were not looked into. Server 2 used about 7 s of processor over their window, against about 17 s in the others, so less work was done rather than more work crowding in.
   - Whether to read `threads` again is the owner's.

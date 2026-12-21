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
   - Whether to read `threads` again was the owner's. It is read again at the laptop's next sitting (V5-67).
6. **The two void runs, looked into afterwards.** This reads the nine PERF-11 runs' files, the box's idle and processor samples and the kernel's log. Nothing was run again, and the reading stands as the rule gave it.
   - *What PERF-11's ratio reads (measured).* In all nine runs server 2 served 64 subscribers each write, so what it delivered follows the writer exactly. Its processor time follows its batches instead: its CPU over the window, over the batches it built in the run, was 1.13 to 1.29 ms in every run. So the ratio rises with the writes the leader puts in a batch, more than with how cheaply server 2 delivers.
   - *The void runs (measured).* The writer keeps 256 writes in flight and reached 15,166 and 15,769 a second, so a write took about 16 to 17 ms to be answered, against at most 12.8 ms in the runs at 20,000. Server 2 built 6,352 and 6,114 batches, against 13,246 to 13,725 in the five runs at two and four threads that kept pace: fewer, larger batches, as a slower commit gives. Nothing else was busy: server 2 used about 7 s of processor over the window against about 17 s, Windows read 15 to 23 % busy against 28 to 40 %, every idle check passed, and the kernel's log has nothing on the disk, the network or memory.
   - *Their likely cause (inferred).* The disk at its slow speed, seen in this sitting (one metered run's journal flushes took 9.4 ms) and in the last. The dials' runs record no flush times, so this is not measured.
   - *One link thread's PERF-11 gain (measured, its cause inferred).* Its two runs that were not void also built few batches, 8,560 and 9,158, with the writer on pace (21,345 and 21,314 a second over the window, catching up on time lost before it), and server 2 spent 1.23 to 1.25 ms a batch, near the code's 1.29. So most of that gain is larger batches made on the leader, not cheaper delivery on server 2. Its void third run read higher still, 1.44 million a core-second. Why one link thread makes larger batches is not measured; a likely reading is that it hands the kernel thread the client's asks in fewer, larger lumps.
   - *For the reading again.* Its picks, written before it, show the writes a batch beside each PERF-11 run, so a gain made by batch size is seen. The rule does not move.

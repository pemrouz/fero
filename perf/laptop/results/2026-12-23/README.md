# The laptop's sheet, fourth sitting (2026-12-23)

This sitting ran `sh perf/laptop/run.sh shared`, then `sheet`, on the laptop (WSL2, Ubuntu 24.04, an i7-10750H with 12 hardware threads, Node 22.24.0, Rust 1.97.0). It ran at commit `3cb44d19` from 18:53 UTC on 23 December to 05:07 UTC on 24 December (spec/SHELL.md 5.5, "Turns of builds and thread settings" and "The dials"). Every reading here is of that commit. The base is `8c257c76`, the commit before the kernel threads, built with the same cargo profile.

`sheet.md` keeps the section this sitting added to the sheet, as `run.sh sheet` wrote it, byte for byte (sha256 `409cd164…`). The raw runs stay on the laptop.

**The clock.** 191 idle checks ran, and only the two at Windows's clock step of 19:44 UTC failed. That step stopped the PERF-09 series. Four of its runs were made before the step, in the start it stopped, so they were set aside, as the clock rule says, and made again at the end; the tools now do that themselves. The step of 04:50 fell between the sitting's end and that last start. The clock was never off in a run that is read.

## What it found

`shared` is the shape that ships: a server's groups on a fixed set of kernel threads (V5-71). `one` is the same build with one kernel thread. Each line gives the middle of three rounds; "worse" and "not worse" are against the base's worst round, as `turns.py` reads it.

1. **Writes are faster on shared threads, and still miss PERF-09's bar.**
   - PERF-09: shared 313,302 writes a second, the base 267,001, one 264,224. The bar is 500,000. One reads worse than the base by 0.4 %, against the base's worst of 265,248.
   - With the meter on: shared 313,843. One writer with 4,096 in flight: shared 277,002 against 259,392.
   - PERF-08's p99: shared 2,316 µs, the base 3,344, one 3,258. All hold the bar.
2. **The work does not split as the shape planned.** In each of the three servers, each group's thread applies 50 % of the records, so (a) holds. But (b) and (c) miss on every server.
   - The leader's busiest kernel thread does 2.80 µs of work a write. That is 73.6 % of one thread's 3.80 µs, against at most 60 %.
   - The leader's kernel threads together do 5.60 µs a write, 1.47 times one thread's, against at most 1.3. On the followers it is 1.33 times.
   - On the leader the two group threads ran at 86.8 and 89.1 % of a core, and its link threads at 54 %. The box was 62 % busy. With one kernel thread, that thread ran at 99.5 %.
3. **A follower delivers less for its processor time.**
   - PERF-11: shared 636,840 deliveries a core-second, the base 744,887, one 923,590. The bar is 3,000,000.
   - Every run delivered the same, 1.28 to 1.33 million a second. Server 2 spent about 20.0 s of processor over the window on shared, 17.1 s on the base and 13.8 s on one (from the runs' files).
   - Server 2's batches held 23.5 to 24.3 writes on shared, 25.5 to 28.8 on the base and 25.7 to 26.1 on one. A follower's processor time follows its batches (the last sitting), so batches about 7 % smaller than one's explain little of a gap of 31 %; each batch costs more.
   - Measured with server 2 alone on half the processors, shared was still worse: 674,914 against 811,791. Sharing processors with the other servers is not the cause.
4. **The main thread's wait grows on shared threads.**
   - P4's plain case, pooled over three runs: shared 0.7385 ms, the base 0.2670, one 0.1970. The bar is 0.3 ms, so the base and one hold and shared misses.
   - With calls and with the running sum, every form misses. Shared reads best with calls (1.3015 ms) and worst with the sum (1.5385).
   - With server 1 alone on half the processors, shared's plain case read 0.3170 and the base's 0.2390.
   - The main thread spent 57.5 % of its windows inside takes on shared, against 33.7 % on the base. A take's p50 was about 30 µs against 13.5, and its p99 570 to 751 µs against about 100.
5. **The kernel step.** While the main thread passes over every row, shared's p99 was 0.298 ms against the base's 0.275. While pictures go, shared was 0.3675 ms against 0.5055.
6. **Neither dial moves, by the page's rule.**
   - `threads` stays 2: four runs were void. Two were one link thread's PERF-09 runs with a block on server 1. Two were PERF-11's second round, at 2 and at 4, with the writer under 19,000 a second, as two were in the last sitting. Beside the rule, recorded only: one link thread's PERF-09 run that was not void read 340,177, above every run at 2 (300,425 to 321,095).
   - The spin stays at 50 µs, with a wake window of 500 µs. No spin (0 and 0) read better on P4's p99 (0.596 against 0.754 ms) and on PERF-11 (789,629 against 635,449), but its P4 p50 rose from 0.087 to 0.1545 ms, which the rule's guard refuses. A long spin (500 and 500) read better on P4 but worse on PERF-11 (524,625).

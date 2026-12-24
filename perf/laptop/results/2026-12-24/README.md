# The laptop's sheet, fifth sitting (2026-12-24)

This sitting ran `sh perf/laptop/run.sh cut`, then `sheet`, on the laptop (WSL2, Ubuntu 24.04, an i7-10750H with 12 hardware threads, Node 22.24.0, Rust 1.97.0). It ran at commit `99975852` from 17:34 to 20:09 UTC on 24 December (spec/SHELL.md 5.5, "What is owed"). That commit holds the cut round's first cut, one seal over several inputs (2.2). The base is `8a28a223`, the commit just before that cut, built with the same cargo profile. Both run shared threads.

`sheet.md` keeps the section this sitting added to the sheet, as `run.sh sheet` wrote it, byte for byte (sha256 `932249e1…`). The raw runs stay on the laptop. The meter's lines below are from the metered runs' own files.

**The clock and the box.** All 38 idle checks passed, and the clock was never off. No series stopped.

## What it found

Each line gives the middle of three rounds. "Worse" and "not worse" are against the base's worst round, as `turns.py` reads it.

1. **PERF-09 is 28 % faster, and still misses its bar.**
   - Shared threads with the cut wrote 409,354 a second. The base wrote 319,589, and the bar is 500,000. Every run of the cut beat every run of the base: 408,738 to 414,975, against 285,099 to 321,220.
   - With the meter on, the cut read 399,709, the base 315,643, and one kernel thread with the cut 335,738.
2. **The rows the cut reaches.**
   - PERF-08's p99: the cut 2,861 µs, the base 2,853. Not worse; one base round read 9,005. The p50 is no higher: 1,220 µs against the base's highest, 4,055.
   - PERF-11: the cut 640,039 deliveries a core-second, the base 640,131. Not worse. The follower's batches held 24.1 to 24.7 writes, against 23.4 to 24.4. A writer at 20,000 a second leaves little waiting, so little is held.
   - **P4's plain case is worse.** Its p99 was 0.9595 ms against the base's worst, 0.8225 (the base's middle was 0.74). Pooled over three runs, it was 0.8645 against 0.7480. The p50 is the same, 0.12 ms. With calls (1.2575 against 1.2115) and with the running sum (1.702 against 1.6915), it is not worse. Every form misses the bar of 0.3 ms. Why the plain case is worse is not measured. One likely reading: a held seal makes fewer, larger batches, and P4 times each batch's turn.
3. **A batch now holds many more writes** (the meter, server 1, the leader). Under shared threads a group's entry held 231 to 249 asks, against 12.7 to 16.8 on the base. Under one kernel thread it held 406 to 414.
4. **The work still does not split as the shape planned, but it costs less.** On the followers, (a), (b) and (c) hold. On the leader, (a) holds, but (b) and (c) miss.
   - The busiest thread does 1.96 µs of work a write. That is 67.8 % of one thread's 2.89 µs, against at most 60 %.
   - The threads together do 3.93 µs a write, 1.36 times one thread's, against at most 1.3.
   - Against the base, the busiest thread's work a write fell from 2.80 to 1.96 µs, and the sum from 5.60 to 3.93. One kernel thread gained from the cut too, so the ratios moved less than the times.
   - The leader's two group threads were 77 to 82 % busy, against 75 to 93 % on the base.
5. **The journal is now the leader's nearest limit** (server 1, the meter). The look's rule 1 names a cause at 90 % of the window.

   | Form | Flushes a second | A flush | Of the window | Journal | A flush carries | Tape |
   |---|---|---|---|---|---|---|
   | The base | 188 to 192 | 4.0 to 4.1 ms | 80 to 82 % | 46 to 48 MB/s | 236 to 249 KiB | 113 to 117 MB/s |
   | One, the cut | 236 to 242 | 2.5 ms | 64 % | 45 MB/s | 184 to 186 KiB | 57 to 58 MB/s |
   | Shared, the cut | 132 to 141 | 6.4 to 6.6 ms | 92 to 94 % | 53 to 56 MB/s | 389 to 398 KiB | 136 to 143 MB/s |

   - One base round flushed only 71 times a second, at 12.4 ms a flush. That is the disk's slow speed, seen before. The table leaves that round out.
   - A flush takes longer as it carries more: about 13.5 to 16.7 µs a KiB in all three forms. The floors' disk look flushes 4 KiB at 2.1 ms fast and 8.0 ms slow (2026-12-20). Here the journal's flushes carry 50 to 100 times that.
   - Under shared threads the tape writes about 2.5 times the journal's bytes, with the cut and on the base, against 1.3 times under one kernel thread. It is never flushed, but it goes to the same disk. Whether its bytes slow the journal's flushes is not measured.

## The verdict, by the rule fixed before the sitting

The cut is not kept by the page's rule. On its row, PERF-09, each of its runs beat each of the base's. PERF-08 and PERF-11 are not worse, and the p50 guard holds on PERF-08 and P4's plain case. But on P4's plain case its middle p99 is worse than the base's worst. Keeping it anyway would be a looser reading, so it goes to the owner as [card 0026](../../../../spec/cards/0026-held-seal.md). The round's aims, (b) and (c) on the leader, still miss.

# The disk round: which journal writes most

**The question.** PERF-09 asks a server for 500,000 answered writes a second ([SHELL 5.5](../../spec/SHELL.md)). The laptop reads 409,000, and the leader's journal is busy for 92 to 94 % of the window ([2026-12-24](../../perf/laptop/results/2026-12-24/README.md)). Which change to how a server uses its disk lifts that most, with nothing lost and nothing a user sees changed?

Every rule on this page was written before the first reading.

## What is known

- The journal flushes 132 to 141 times a second. A flush takes about 6.5 ms, carries about 390 KiB, and takes longer the more it carries: 13.5 to 16.7 µs a KiB. So its time goes to bytes, not to the number of flushes.
- The leader's journal writes about 55 MB a second, and its **tape** (the recorder's file, never flushed) about 140 MB a second, 2.5 times as much. The three servers of the pin share one disk.
- Why 2.5 times: a client's frame holds writes of both groups. Each of the two kernel threads takes its own messages of the frame, and each writes the whole frame to its tape ([SHAPES 10.4](../../spec/SHAPES.md), kind 25).
- A segment's blocks are reserved, not written (SHELL 2.3). The file system notes each first write into a reserved block, so each flush also waits for its own log.

## The designs

Each is built alone, on one base commit.

| | Design | Why it may help |
|---|---|---|
| **A** | **The tape keeps only what a thread took.** A frame taken in part goes on the tape with the messages the thread did not take left out | About half the tape's bytes, on every server |
| **B** | **The next round starts early.** Rows that come during a flush are written at once, and the system is asked to begin moving them to the disk, so the next flush finds less to wait for | The disk is not idle between two flushes, and a flush carries less |
| **C** | **Blocks written before.** A segment's blocks hold old bytes, not reserved ones, so a flush moves data and nothing else. The bytes come from a retired segment once the log is trimmed; for the reading they are written before the run | No file system log in a flush |
| **D** | **Straight to the disk.** The journal's writes go past the system's page cache, lined up to the disk's blocks, two rounds under way at a time. A mark goes out only when its round and every round before it are down | No copy, no wait of one round for the one before |

## The stand-in, read first

`stand-in/` is one small program with no fero code. It runs three processes on the disk the pins use. Each has a journal writer, which always has a round of 390 KiB ready, writes and flushes it as the form says, and a tape writer that writes 64 KiB at a time, never flushed, at a fixed rate. Forms: `base` (as SHELL 2.3 says), `early` (B), `written` (C), `direct` (D). Tape rates: 0, 70 and 140 MB a second in each process.

- A reading is 20 s after 5 s of warm-up: the journal bytes flushed a second in the first process, and its flushes' p50 and p99. Three rounds, every form and rate once a round.
- **B, C or D passes** when each of its three readings at 140 MB a second beats each of `base`'s three at the same rate.
- **A passes** when each of `base`'s three readings at 70 MB a second beats each of its three at 140.
- Only a design that passes on the laptop goes to the pins. If none does, the journal stays as it is, and the miss goes to the owner with these numbers.

### How to run it

    sh probes/disk/stand-in/run.sh <folder on the disk> <out folder>

It wants 40 GB free, and a box with nothing else to do. It keeps its files under 20 GB, in a folder of its own that it removes. The readings alone take 15 minutes; writing the blocks of `written` beforehand comes on top. `SHORT=1` in front makes each reading 2 s: that checks the runner, and its numbers say nothing.

The out folder gets `box.txt` (kernel, file system), `readings.txt` (one line a reading) and `table.md` (the table, then pass or fail for A to D). Two columns tell if a reading was a full one. **Tape written** is what the first process's tape reached; under its rate, the disk did not keep up. **Segments trimmed** counts segments dropped, or in `written` used again, to stay under 20 GB; at 140 MB/s that starts when a journal keeps up about 100 MB/s.

### What it read

On the laptop, 28 December 2026 (an SK hynix PC711 NVMe disk of 1 TB, ext4 in a WSL2 disk image, kernel 6.18). All 36 readings, about 18 minutes. **A, B, C and D all pass.**

| Form | Tape MB/s | Journal MB/s, each round | Flush p50 ms | Flush p99 ms |
|---|---|---|---|---|
| base | 0 | 63.8, 35.9, 37.5 | 3.3, 10.1, 10.0 | 16, 17, 15 |
| base | 70 | 31.3, 30.3, 27.2 | 10.3, 10.7, 10.9 | 17, 18, 38 |
| base | 140 | 22.4, 21.8, 18.8 | 10.5, 9.7, 9.9 | 214, 324, 368 |
| early (B) | 0 | 45.3, 45.2, 43.5 | 6.4, 8.1, 9.0 | 20, 20, 20 |
| early (B) | 70 | 35.6, 37.0, 36.2 | 8.6, 8.6, 8.2 | 22, 21, 22 |
| early (B) | 140 | 29.0, 26.8, 30.4 | 8.5, 8.4, 8.0 | 140, 218, 205 |
| written (C) | 0 | 70.3, 66.7, 61.1 | 5.1, 5.8, 6.3 | 9, 8, 10 |
| written (C) | 70 | 65.5, 45.9, 49.7 | 4.8, 7.5, 6.4 | 10, 12, 12 |
| written (C) | 140 | 51.9, 56.2, 40.6 | 6.0, 3.9, 5.6 | 62, 70, 136 |
| direct (D) | 0 | 51.0, 54.2, 47.9 | 13.9, 13.2, 13.9 | 19, 18, 21 |
| direct (D) | 70 | 40.2, 47.9, 39.1 | 12.8, 11.6, 12.3 | 88, 119, 128 |
| direct (D) | 140 | 51.6, 47.6, 29.7 | 11.0, 11.4, 13.4 | 96, 138, 343 |

- **C lifts most:** about 2.4 times the base at the tape's real rate, and the only one that cuts the flush's time at every rate. **A** (base at 70 against 140) lifts about 1.4 times, and it adds to any other.
- The disk has two speeds. After about a minute of work the base falls from about 64 MB/s to about 36 and stays there. The first round's base at tape 0 is the fast one. The bars above read 140 MB/s, where every reading is a slow one.
- A tape at 140 MB/s makes the slowest flushes 10 to 20 times longer (p99), in every form. So the tape costs the slow answers most.
- These are the disk's numbers, not fero's: a server's writes a second also rest on Raft, the threads and the link.

## The pins

- A design is timed only when its safety rows are green: `journal.1`, `.2`, `.3`, `.5`, `.6`, `.12` and `.18` as the ledger has them, and a crash row for each new way it could lose or misorder a round, seen red with that mistake planted.
- It is judged beside the base in one sitting by SHELL 5.5's rule for a cut: on PERF-09 each of its three runs beats each of the base's three, and on PERF-08, PERF-11 and P4's plain case its middle is no worse than the base's worst.
- If more than one is kept, the one with the highest PERF-09 middle goes in. Each other is then put on top of it and judged the same way against the tree before it.
- No design may use `unsafe`, a new dependency, or change a rule's text. The tape's bytes are a draft shape, so A may change them: the tape's format version rises, and the pages say the new form.

Numbers from any box but the laptop are advice (V5-41).

## What the pins read

On the laptop, 28 December 2026, every run whole ([the sitting](../../perf/laptop/results/2026-12-28/README.md)). Each figure is the middle of three.

| | PERF-09, writes a second | PERF-08, p99 µs | PERF-11, a core-second | P4's plain case, ms |
|---|---|---|---|---|
| the base | 401,046 | 1,916 (worst 4,074) | 1,132,720 | 0.2485 |
| **A** | **445,096**, each run beats each of the base's | 4,228: **worse** | 1,137,041 | 0.252 |
| **C** | 414,147, not each run | 3,057 | 726,005: **worse** | 0.1655 |
| C, written beside the journal | 400,934 | | | |
| A and C | 443,888, not each run | | | |

**No design passes every rule.** A passes on its own row and misses one other. The owner kept it knowing that ([card 0031](../../spec/cards/0031-smaller-tape.md), V5-98). C fails twice and is not kept. D was read on top of C, in the stand-in: neither of its forms beat C alone, at 70 or at 140 MB a second, so it is not built. B lifted least in the stand-in and was not built.

**Why A missed PERF-08** (counted on a cloud box, both builds):

- PERF-08 has one write in flight, so each timed frame holds one ask and goes whole to one thread. A changes only a frame taken in part. None was on any server's tape in the timed part, in twelve runs. The tape and the journal took the same bytes a write.
- The runs of the base and of A fall in two groups by their fill, which comes before the timed part. The three with a fill of 6 or 7 s read 4,074 to 4,389 µs, one of the base and two of A. The three with a fill of 1 or 2 s read 1,898 to 1,985.
- In each round A ran straight after C, which writes 4.5 GiB first. That may be why A met a slow disk more often *(not tested)*. A sitting of designs should turn the order from round to round.
- The rule is strict on a design that changes nothing: the middle of three equal runs is past the worst of three others one time in five.

**Why C lost PERF-11.** A follower applies only what it has flushed itself. The pin writes at a fixed rate, so a faster flush there makes more and smaller steps, and each step frames its rows for all 64 links before the delivery wait holds anything. Server 2 spent 17.6 s of processor time against 11.3 for the same deliveries, which came about 4 ms younger. On a cloud box the base build with only its flush made faster loses as much, and C with its flush held to the base's time loses nothing. About 60 % of the added time is for the watchers; the rest a follower with none spends too. At 200 writes a second none was seen.

**What C does.** It cuts the floor of a flush, not the cost of its bytes. PERF-09's fill, small flushes, took 9 s against 19 to 28. PERF-09's own flushes are few and large, so little of that shows. And the stand-in gave each of its three processes a tape at the full rate, where the pin has one, the leader's. So its 2.4 times did not carry over.

**What limits PERF-09 now** *(a fit to three metered readings, not a proof)*. A flush takes about 3 µs for each KiB that all three servers write to the shared disk, tapes among them, and no less than about 2.5 ms. That puts the base near its limit, and A moves it, since the leader's tape was 2.5 times its journal. What holds A at 445,000 is not known. A run of A with the meter on would tell.

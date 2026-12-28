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

## The pins

- A design is timed only when its safety rows are green: `journal.1`, `.2`, `.3`, `.5`, `.6`, `.12` and `.18` as the ledger has them, and a crash row for each new way it could lose or misorder a round, seen red with that mistake planted.
- It is judged beside the base in one sitting by SHELL 5.5's rule for a cut: on PERF-09 each of its three runs beats each of the base's three, and on PERF-08, PERF-11 and P4's plain case its middle is no worse than the base's worst.
- If more than one is kept, the one with the highest PERF-09 middle goes in. Each other is then put on top of it and judged the same way against the tree before it.
- No design may use `unsafe`, a new dependency, or change a rule's text. The tape's bytes are a draft shape, so A may change them: the tape's format version rises, and the pages say the new form.

Numbers from any box but the laptop are advice (V5-41).

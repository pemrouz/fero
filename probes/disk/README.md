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

### D on top of C, read before it is built

D alone gave no more than C, and slower flushes. But the two were read apart, and D has most to win over blocks written before: its write then changes nothing but the data. So a second sitting reads D on top of C, before any of it is built. Two forms, each against `written`:

- `both`: past the page cache, two rounds under way, each followed by its own `fdatasync`, over written blocks.
- `through`: the same, but each write itself is flushed (`O_DSYNC`) and no flush is called. Where the disk can write one piece through its own cache, the round no longer waits for the tape's bytes in that cache. `box.txt` says if the system thinks the disk can.

A rate of 70 and of 140 MB a second, three rounds, every form and rate once a round, about 15 minutes with the writing before: `sh probes/disk/stand-in/run.sh <folder on the disk> <out folder> on-top`.

**The rule:** a form passes when each of its three readings beats each of `written`'s three, at the rate the tape has once A is judged: 70 if A is kept, 140 if not. If both pass, the one with the higher middle is built. If none does, D is not built.

## Design C in the shell

[SHELL 2.3](../../spec/SHELL.md), "Segments", has the form; `crates/io/src/segment.rs` holds it. It is two of the journal's dials:

- `written=<n>` keeps n spares written, 0 by default. A spare is made as ever, then filled with zeros a quarter of a round's cap (1 MiB) at a time, each step flushed. The maker hears a stop or an ask between two steps. When the journal takes a spare, the maker makes the next beside it.
- `first=<n>` writes n spares once, before the start: the server says it is up only then. They stand in for segments used again, so no zeros are written beside the journal. It is 0 by default, and is for the pins alone: n spares are n times 64 MiB of writes, and a server that comes back should serve as soon as it can, since until then its groups run one copy short. With `written` alone the life's first segment is not written, and flushes as with `written=0`.

An ask that finds no filled spare takes the next one as far as it is filled. So a journal faster than the fill falls back to reserved blocks and never waits for zeros.

**For the pins**, against the same command with no `PINS_DIALS`:

- **C:** `PINS_DIALS=first=24 sh perf/pins/run.sh perf09`. Each server's `dials` line then ends `written 0 first 24`. Each writes 1.5 GiB before it says `up`, and the runner waits 60 s for that. PERF-09 lasts about 14 s, so 24 segments last to its end at up to 110 MB/s; a run that took more says less than C can do, not more.
- **C with a refill:** `PINS_DIALS=written=4,first=4`. The maker fills beside the journal, so each segment taken costs the disk a second one's bytes. This is what C gives before segments are used again. It is read for that, and judged by the same rule.

**What it costs.**

- A life that dies leaves its spares in its retired folder, as it leaves its one spare with `written=0`, and nothing removes them yet.
- The free space the "disk-full" judge sees counts each spare's room (HEAL 2.11). Rows can take that room but a snapshot cannot, so with a large n the judge refuses data later than a snapshot needs.
- A power cut in the middle of a flush can leave more behind *(reasoned, not measured)*. Into reserved blocks the file system shows new bytes only once its log notes them, so a round cut short mostly reads as zeros. In a written block, whatever reached the disk shows. If the disk wrote the round out of order, that is a hole with whole rows after it, which boot cannot tell from damage: it taints (SHELL 2.5, "A torn end, or a bad row"). Nothing promised is lost, but the server does not start until slice 2 can repair its group. Settle this before the dial is on in a real server.

### A segment used again

Later a retired segment is to be taken instead of a new one, its old rows still in it. `crates/io/tests/common/wrows.rs` tries that with whole old rows of lower chain numbers, of the same groups and of others: after a clean stop, a kill, and a power cut that loses the last round or tears its end, and with a power cut at every call of a life. Boot finds the right end each time and taints nothing, as long as no new row's head meets an old batch. Four things must hold before it is built. The first three have a row that shows what boot does without them.

1. **Boot checks that a batch is its row's own.** A row's checksum does not cover its batch (SHAPES 6.3). If old and new rows lie in step and the tear falls between a row's head and its batch, the new head and the old batch both read whole, and boot gives a row nobody wrote. The batch names its group, its term and its base offset, so boot can compare them with the row's group, the entry's term and the group's last offset plus one. No byte shape changes. The sweep over old rows in step is red without that check and green with it.
2. **Only a segment of this life is used again.** A file an earlier life left may hold rows a paused holder wrote past the folder's end, with chain numbers this life has yet to give, and boot would read them on. That holder may still have the file open, too. A life's own segments hold only lower numbers.
3. **A hole in the last round is settled.** It taints, as over zeros. It may also taint the group of an old row that shows through, unless boot takes a bad row's group only when its chain number is the one due. A rule that knows a hole by its zeros does not know this one; with such a rule a segment is filled with zeros again before it is used.
4. **No reader holds the file.** The journal's reader opens segments by its own handles, so a segment is used again only once none of them is open.

## The pins

- A design is timed only when its safety rows are green: `journal.1`, `.2`, `.3`, `.5`, `.6`, `.12` and `.18` as the ledger has them, and a crash row for each new way it could lose or misorder a round, seen red with that mistake planted.
- It is judged beside the base in one sitting by SHELL 5.5's rule for a cut: on PERF-09 each of its three runs beats each of the base's three, and on PERF-08, PERF-11 and P4's plain case its middle is no worse than the base's worst.
- If more than one is kept, the one with the highest PERF-09 middle goes in. Each other is then put on top of it and judged the same way against the tree before it.
- No design may use `unsafe`, a new dependency, or change a rule's text. The tape's bytes are a draft shape, so A may change them: the tape's format version rises, and the pages say the new form.

Numbers from any box but the laptop are advice (V5-41).

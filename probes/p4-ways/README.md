# P4's other ways out

**Finished; this page is its record.** Its code and raw runs left the tree: they are in git [at 06104b4d](https://github.com/pemrouz/fero/tree/06104b4d/probes/p4-ways).

Probe P4 asked whether one thread can judge a write, hand it to Rust and fold the committed records fast enough. It was killed on both of its lines at a million rows (the [probe sheet](../README.md), section P4). Its written fallback is READY 3.6's experiment on rows held as bytes, then a card to the owner, since that could reopen V5-21. That fallback is separate work.

This page measures the other ways a leader might meet P4's two lines without reopening V5-21: smaller batches, where `data`'s lane spends its time, `data` 5's split key index, and the fold on another thread. It ends with arithmetic on the two lines themselves. **It changes neither P4's reading nor its verdict: P4 stays killed.** Each number here is read against P4's same two lines, measured the same way, so the owner can compare like with like.

Some words used here. A **leader** is the server that takes a group's writes. **Judging** is the check it makes before it takes a write: here, as in P4, the `version` guard (the write names the row version it last saw). A **crossing** is one call from JavaScript into Rust. The **fold** is `data` applying committed records to its rows through its hot **lane** (`lane()`). The **key index** is how `data` finds a row by its key.

**Every time on this page is provisional.** It was taken on a shared cloud box with 4 cores, not on the quiet machine (V5-41). Timed runs took the box alone, one at a time, under a lock. Each claim is marked: *(measured)* a run here gave the number, *(counted)* counted from files, *(checked)* compared or proven by a tool, *(reasoned)* argued and not run.

## The answer

No way measured here meets both of P4's lines at a million rows *(measured, provisional)*. One meets the batch line alone, by a smaller batch. None meets the rate line. And the two lines do not agree with each other.

1. **Batch size.** At 32 writes a batch, P4's whole path takes 0.228 ms at the 99th percentile at a million rows: under the 0.3 ms line, with little room (the runs alone gave 0.19 to 0.26 ms, and a second reader's run 0.28 ms). At 64 it takes 0.375 ms, over it. The rate does not move at any size: 319,339 to 331,377 records a second. A record costs a little more in a small batch, not less; the line passes only because it is counted per batch.
2. **Where the lane's time goes.** Finding the row by its key: 42 % of the lane's samples, and most of it is V8's string table, because each key arrives as a new string and P4's row table is one big object. Garbage collection: 20 %. Reading, copying and storing the row: 16 %. `data`'s own batch work: 14 %. In P4's whole path, lookups by key take about 45 %: 36 % in tables of a million entries (the row, P4's map of versions) and 10 % in the two small maps of the batch.
3. **`data` 5's split key index does not make the lane cheaper; it makes it a little dearer.** The lane alone takes 1.47 µs a record with 64 tables, 1.32 µs with one `Map`, and 1.38 µs in the store P4 ran: about 10 % dearer than one `Map`, and dearer in every pair of runs. Every store is 2.6 to 3 times the batch line with the lane alone. The split is for growth stalls and the key cap, not for speed. `data` 5's version column costs nothing that shows.
4. **The fold on a worker thread about halves the main thread's batch, not enough.** The main thread's p99 drops from 1.43 ms to 0.72 to 0.82 ms; the judge, the crossing and keeping the versions take 0.33 ms at the median. The hand-off costs 21 to 36 µs a batch. The worker's fold limits the rate to 340,101 a second, by either hand-off. Reads on the main thread would need the worker, a second copy, or rows as bytes, which is V5-21's question again.
5. **The two lines disagree.** The rate line allows 2 µs a record; the batch line 1.17 µs at the 99th percentile. On P4's own shape the batch line is about three times stricter at a million rows (five times at ten thousand), and it moves with the batch size. One comes from PERF-09, the other from a guessed split of PERF-08's 0.5 ms that slice 0 was to set from the floors.

## Against P4's two lines, at a million rows

| Way | Records a second (median of 5) | Against 500,000 | p99 a batch | Against 0.3 ms |
|---|---:|---|---:|---|
| P4 as it was read, kept | 310,602 | under: fails | 1.46 ms | over: fails |
| 1. P4's path again, 256 a batch | 323,376 | under: fails | 1.433 ms | over: fails |
| 1. 128 a batch | 331,377 | under: fails | 0.760 ms | over: fails |
| 1. 64 a batch | 329,772 | under: fails | 0.375 ms | over: fails |
| 1. 32 a batch | 319,339 | under: fails | **0.228 ms** | **under: passes** |
| 3. The lane alone, store P4 ran (part of the path) | 726,164 | | 0.892 ms | over, alone |
| 3. The lane alone, one `Map` (part of the path) | 755,907 | | 0.777 ms | over, alone |
| 3. The lane alone, 64 `Map`s (part of the path) | 681,567 | | 0.807 ms | over, alone |
| 3. The lane alone, `data` 5 (part of the path) | 737,105 | | 0.883 ms | over, alone |
| 4. The fold on a worker, ring | 340,101 | under: fails | 0.821 ms | over: fails |
| 4. The fold on a worker, post | | | 0.724 ms | over: fails |

All *(measured, provisional)*, read as P4 was read. The lane alone is a part of the path, not the path: its rate is its own (time inside its windows), so it is not read against the rate line, and it crosses the batch line on its own. Way 2 is a profile, not a reading. Way 5 is arithmetic. [The readings](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-ways/results/readings.txt) are printed by [judge.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-ways/judge.mjs).

## 1. Batch size

P4's reading fixed batches of 256 writes. Here P4's whole path ran again at 256, 128, 64 and 32 writes a batch: its own judge, crossings, decoder and fold, imported from [probes/p4](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4/p4.mjs) unchanged, with P4's reading at each size. The addon commits each hand-in as one batch.

| Rows | Writes a batch | Records a second (median of 5, and the range) | p99 a batch | p99 a record | Median a batch | Median a record |
|---|---:|---:|---:|---:|---:|---:|
| 1,000,000 | 256 | 323,376 (311,776 to 335,059) | 1.433 ms | 5.60 µs | 0.764 ms | 2.99 µs |
| 1,000,000 | 128 | 331,377 (318,817 to 348,913) | 0.760 ms | 5.94 µs | 0.406 ms | 3.17 µs |
| 1,000,000 | 64 | 329,772 (321,830 to 334,705) | 0.375 ms | 5.86 µs | 0.211 ms | 3.30 µs |
| 1,000,000 | 32 | 319,339 (312,164 to 332,449) | **0.228 ms** | 7.13 µs | 0.112 ms | 3.48 µs |
| 10,000 | 256 | 866,027 (822,260 to 883,458) | 0.871 ms | 3.40 µs | 0.460 ms | 1.79 µs |
| 10,000 | 128 | 860,985 (826,394 to 873,953) | 0.505 ms | 3.95 µs | 0.264 ms | 2.06 µs |
| 10,000 | 64 | 833,703 (788,269 to 847,910) | 0.269 ms | 4.20 µs | 0.141 ms | 2.21 µs |
| 10,000 | 32 | 800,809 (746,060 to 839,586) | 0.150 ms | 4.69 µs | 0.074 ms | 2.31 µs |

The batch columns are *(measured, provisional)*: every batch of three 60 s runs at 50,000 writes a second (35,157 batches at 256, up to 281,250 at 32). The record columns are the batch columns divided by the batch size *(arithmetic)*.

- **At a million rows, only 32 writes a batch is under the 0.3 ms line** *(measured)*: 0.228 ms. 64 is just over, at 0.375 ms. At ten thousand rows 64 is under too.
- **The pass at 32 has little room** *(measured)*. Its three runs alone gave 0.189, 0.257 and 0.217 ms at the 99th percentile, and a second reader's run gave 0.277 ms, 8 % under the line. The quiet machine could put it on either side.
- **The pacer runs small batches in pairs, and that does not flatter the reading** *(measured, the second reader's run at 32)*. A timer cannot wait less than about 1 ms, so at 32 (one batch every 0.64 ms) 56 % of batches start just as the one before ends. Such a batch is quicker at the median (0.105 against 0.122 ms) but not at the 99th percentile (0.279 against 0.275 ms).
- **The rate does not move** *(measured)*: 319,339 to 331,377 records a second at a million rows, at every size, against the line of 500,000. The five runs of each size overlap. Batch size does nothing for the rate line.
- **A record costs no less in a small batch; it costs a little more** *(arithmetic on the table)*. The median record takes 2.99 µs at 256 and 3.48 µs at 32; at the 99th percentile 5.60 µs and 7.13 µs. A batch has costs of its own (two crossings, `data`'s commit of the batch, starting the decoder) *(reasoned)*. The batch line is met at 32 only because the line is counted per batch and the batch is smaller.
- **The 256 row agrees with P4's kept runs** *(measured)*: 323,376 records a second against P4's 310,602, and 1.433 ms against 1.46 ms.
- **Garbage collection stayed between batches** *(counted)*: one pause fell inside a batch in all 24 paced runs (a million rows, 128 a batch). The thread is busy 16 % of the time at 256 and 18 % at 32 *(arithmetic: the mean batch over the time between batches)*.
- **What a batch of 32 means** *(reasoned)*. At 50,000 writes a second a batch of 256 takes 5.12 ms to fill, and one of 32 takes 0.64 ms. A leader does not wait to fill a batch: it takes what came since its last one, so its batch size follows the load and the pace of commits. This informs the owner. It does not change P4's verdict, since P4's reading fixed 256.

## 2. Where the lane's time goes

`data` 4's lane alone, at a million rows, flat out, was profiled over the counted 10 s with Node's two profilers: the CPU profiler, which puts each sample on its own line of source, and the tick profiler, which names V8's own C++ functions. The store is the one P4 ran: `$()` adopts one object as the row table, and writes to rows that exist keep that form. The records are made before each batch as P4's decoder makes them, with each key a new string. [The tables](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-ways/results/profile-adopted.txt) are kept.

| Part of the lane alone, a million rows | Share of the samples *(measured)* | What it is |
|---|---:|---|
| **Finding the row by its key** | **41.7 %** | `Object.hasOwn(rowTable, key)` in `write()` |
| of which V8's string table | 30.3 % of the ticks (the tick profiler's own run) | the key is a new string; to look up a property, V8 first finds its one stored copy of that string in its string table, which holds over a million strings |
| **Garbage collection** | **19.8 %** | the tick profiler agrees: 19.7 % |
| **Reading, copying and storing the row** | **15.5 %** | reading the old row's field, the first touch of the row (7.9 %); the copy `{ ...row }` (5.0 %); the store into the row table (2.1 %) |
| `data`'s loop, batch and commit | 9.9 % | |
| `data`'s record of the batch | 4.5 % | a `Map` of the batch's changed rows, one get and one set a record |
| Making the records, outside the timed window | 5.4 % | |
| Other | 3.1 % | |

The lane's own rate in that run was 719,553 records a second: 1.39 µs a record *(measured)*.

**The version map.** `data` 4 has no version column, so the lane alone has no version map. P4 kept the versions in a `Map` of its own beside `data`. P4's whole path, profiled the same way ([the tables](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-ways/results/profile-p4.txt)), shows what it costs *(measured)*:

| Part of P4's whole path, a million rows | Share of the samples |
|---|---:|
| The judge: its two maps and the encoder | 28.2 % |
| of which reading the version map (`ver.get`) | 14.4 % |
| of which the judge's map of the batch (`ov.get`, `ov.set`) | 7.5 % |
| Garbage collection | 19.4 % |
| The lane: finding the row by its key | 16.2 % (V8's string table: 9.8 % of the ticks) |
| The lane: reading, copying and storing the row | 10.6 % |
| The decoder | 7.6 % |
| `data`'s loop, batch and commit | 6.0 % |
| The fold writing the version map (`versions.set`) | 5.0 % |
| Making the writes, outside the window | 4.0 % |
| `data`'s record of the batch | 2.2 % |
| The two crossings | 0.5 % |

So the top costs, at a million rows, are these:

1. **Looking things up by key.** In P4's whole path, in tables of a million entries: the row in `data` (16.2 %) and the version in P4's map (14.4 % to read, 5.0 % to write), 36 % together. In the two maps of the batch, which hold at most 256 keys: the judge's (7.5 %) and `data`'s (2.2 %), 10 % together. About 45 % in all *(arithmetic on the table)*. A small map likely costs this much because each lookup is the first touch of its key string, one of a million spread through memory *(reasoned)*. The same lane takes 1.39 µs a record at a million rows and about 0.4 µs at ten thousand (section 3); the code is the same, so the extra time is the memory those tables sit in, which no longer fits in the processor's caches *(reasoned; the profilers show where the time goes, not why)*.
2. **Garbage collection**: about a fifth, flat out, as P4 found.
3. **The row object**: reading the old row, copying it for a field write, and storing it back: 11 to 16 %.
4. **`data`'s own batch work**: the loop, the commit and the `Map` of changed rows: 8 to 14 %.

The crossings into Rust are under 1 %.

## 3. `data` 5's split key index

V5-21 item 2 makes `data` 5's first storage piece a split key index: each source's keys in 64 small tables chosen by the key's hash, not in one `Map`. The smallest prototype is [split-keys.patch](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-ways/split-keys.patch), applied to a copy of `data` 4's store: a class with the part of `Map`'s surface the store uses, choosing one of 64 `Map`s by an FNV-1a hash of the key, and the store's walks done by slot, since 64 tables do not keep one order. It is 47 added lines *(counted)*.

A store with a key index is not the store P4 ran. P4's rows were adopted from one object, and `data` 4 never leaves that form while writes only touch rows that exist. `data` 5's version column leaves it at once: it needs slots, so it promotes the store to the key index and an array of rows (`keepVersions` on the `data-5` branch) *(checked by reading)*. So the lane alone ran on four stores, with P4's reading at each:

| Rows | Store | The lane's own records a second (median of 5, and the range) | Its time a record | p99 a batch | Median a batch |
|---|---|---:|---:|---:|---:|
| 1,000,000 | `data` 4 as P4 ran it, rows adopted from one object | 726,164 (708,045 to 788,824) | 1.38 µs | 0.892 ms | 0.466 ms |
| 1,000,000 | `data` 4 with its key index: one `Map` | 755,907 (709,962 to 808,250) | 1.32 µs | 0.777 ms | 0.452 ms |
| 1,000,000 | the split key index: 64 `Map`s | 681,567 (648,814 to 767,791) | 1.47 µs | 0.807 ms | 0.481 ms |
| 1,000,000 | `data` 5 as it stands: one `Map` and the version column | 737,105 (699,431 to 760,105) | 1.36 µs | 0.883 ms | 0.479 ms |
| 10,000 | adopted | 2,218,832 | 0.45 µs | 0.520 ms | 0.269 ms |
| 10,000 | one `Map` | 2,664,872 | 0.38 µs | 0.442 ms | 0.254 ms |
| 10,000 | 64 `Map`s | 2,461,173 | 0.41 µs | 0.460 ms | 0.264 ms |
| 10,000 | `data` 5 | 2,346,644 | 0.43 µs | 0.487 ms | 0.272 ms |

The rate and the batch columns are *(measured, provisional)*; the time a record is one over the rate *(arithmetic)*. The lane's own rate counts only the time inside the windows; with the making of the records counted too, as P4's reading counts, the rates at a million rows are 541,791 to 605,756 *(measured)*.

- **The split key index does not make the lane cheaper** *(measured)*. At a million rows it takes 1.47 µs a record against 1.32 µs for one `Map` and 1.38 µs for the store P4 ran: about 10 % slower than one `Map`, not faster. The ranges of the five runs overlap, but the two stores ran side by side in each round, and the split was the slower in all five rounds, by 3.5 to 19 % *(counted from the kept runs)*. Its batch takes 0.807 ms at the 99th percentile against 0.777 ms and 0.892 ms. All four stores are 2.6 to 3 times the batch line with the lane alone, before any judge or decoder.
- **Why** *(the profiles measured, the cause reasoned)*. Finding the row is about half the lane's samples in every store: 41.7 % adopted (most of it V8's string table), 48.1 % one `Map`, 49.5 % 64 `Map`s, 47.7 % `data` 5 ([the profiles](https://github.com/pemrouz/fero/tree/06104b4d/probes/p4-ways/results)). The split keeps the same million keys in the same memory; a lookup lands on memory the processor's caches do not hold whether the table has a million keys or 16,000. The hash made in JavaScript takes 1 to 2 % of the samples *(measured, the profile)*.
- **What the split is for** *(from E-66, not measured here)*: it keeps each table's growth step small (under 20 ms, where one `Map` stalled 249 to 688 ms at 4.2 to 8.4 million keys) and lifts one `Map`'s cap of 16,777,216 keys. It does those things; it does not make a lookup cheaper.
- **The key index in place of the adopted object** *(measured)*. It removes the string table's cost but its own lookup takes the same place: at a million rows one `Map` is 1.32 µs a record against 1.38 µs, inside the spread. At ten thousand rows it is faster (0.38 against 0.45 µs). It also makes less garbage work: 1.2 to 1.3 s of collection in each 10 s run against 1.7 to 1.9 s.
- **`data` 5's version column costs nothing that shows** *(measured)*: 1.36 µs a record against 1.32 µs for one `Map` without it, inside the spread. It would replace P4's own map of versions, whose write in the fold is 5.0 % of P4's path (section 2); the judge would still look a row's version up by key *(reasoned)*.
- **Paced, a record costs more than flat out** *(arithmetic on the table)*: at a million rows the median batch is 1.8 to 1.9 µs a record against 1.32 to 1.47 µs flat out, and at ten thousand rows about 1 µs against 0.4 µs. A batch every 5.12 ms finds the caches cold *(reasoned)*.

## 4. The fold on another thread

V5-20 item 14 keeps judging and the fold on the main thread, beside `data`'s rows. This measures the other shape, without designing it: a worker thread holds its own `data` store and folds every committed batch with P4's own decoder and fold; the main thread only judges, crosses into the addon, and hands the committed bytes off ([worker.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-ways/worker.mjs)). The main thread runs P4's own judge, unchanged. Since the fold no longer runs there, the main thread keeps each row's version itself: after each hand-in it writes the batch's versions into its map of all rows, the writes P4's fold made.

Two ways to hand off were timed:

- **ring**: `take` fills a slot of a ring of 64 slots in shared memory; the main thread moves the ring's head and wakes the worker (`Atomics.notify`).
- **post**: `take` fills the main thread's own buffer; it copies the bytes out and posts them to the worker (`postMessage`, the copy moved, not cloned).

A third way would cost the main thread nothing: Rust's own threads hand committed bytes straight to the worker. The stand-in addon keeps its state per thread, so that way is not built. The window up to the hand-off is its main-thread time.

| A million rows | Records a second (median of 5) | p99 a batch on the main thread | of it, up to the hand-off | The hand-off alone, mean (p99) |
|---|---:|---:|---:|---:|
| P4: the fold on the main thread (section 1, 256) | 323,376 | 1.433 ms | | |
| The fold on a worker, ring | 340,101 (323,867 to 355,659), the worker's fold | 0.821 ms | 0.767 ms | 20.8 µs (59.5 µs) |
| The fold on a worker, post | | 0.724 ms | 0.670 ms | 35.9 µs (87.5 µs) |

At ten thousand rows: 946,255 records a second, and 0.468 ms (ring) and 0.477 ms (post) a batch at the 99th percentile *(measured)*. All *(measured, provisional)*; the flat-out runs use the ring.

- **The main thread's batch is about half of P4's, and still over the line** *(measured)*. At a million rows: 0.72 to 0.82 ms at the 99th percentile against 1.43 ms, and 2.4 to 2.7 times the 0.3 ms line. Its median batch up to the hand-off is 0.33 to 0.34 ms, so the judge, the crossing and keeping the versions cross the line even at the median. The three ring runs gave 0.64, 1.07 and 0.67 ms; the one run at 1.07 ms lifts the reading.
- **The hand-off is cheap** *(measured)*: 21 µs a batch through the ring and 36 µs by posting, on average; 0.08 and 0.14 µs a record *(arithmetic)*.
- **The rate does not pass either** *(measured)*. The worker's fold sets the pace: 340,101 records a second at a million rows. The main thread's own work would allow 813,105 *(measured: records over the time inside its windows)*, but something has to fold every record. Posting instead of the ring does not raise it: a second reader's flat-out runs gave 290,022 and 283,257 records a second by posting, against 291,283 and 303,011 by the ring in the same hour, and flat out the worker's fold had the same 11 to 12 ms tail either way *(measured, provisional; not kept)*.
- **Garbage collection leaves the main thread mostly** *(measured)*. Its heap is 74 to 88 MB at a million rows in the paced runs, against 409 to 553 MB in P4, and flat out it collected for 27 to 31 ms in 10 s against about 1.9 s. It still holds a map of a million versions, and its full collections took up to 66 ms, between batches.
- **What is left on the main thread is the judge's maps** *(reasoned from section 2)*: the version of every row, read for each write, and the map of the batch. These are lookups in a table of a million entries, the same cost as finding a row in `data`.
- **The worker side was not tuned** *(measured)*. With the ring the worker waits on shared memory and never returns to its own event loop; in the paced runs its fold took 11 to 12 ms a batch at the 99th percentile there, against 1.7 to 1.9 ms when posting. That is the worker's own thread, not the main thread's reading.
- **Some long batches are not explained** *(measured)*: in one ring run at ten thousand rows, two batches took 144 and 563 ms with no pause reported inside. They are far above the 99.9th percentile and do not move the reading. P4 saw the same kind.

**What this would mean for reads on the main thread** *(reasoned, not designed further)*. The rows would live in the worker's store. The main thread would hold none, only each row's version for the judge. A read in the app's own code, a method's handler reading `ctx.data`, a view with an app function, all run on the main thread, and would have three choices, each against something decided:

1. **Ask the worker.** A message each way: the read is no longer synchronous, and what comes back is a copy. That breaks P-01's held read under 100 ns and the promise that two reads of an unchanged row give the same object (V5-21 item 4).
2. **Keep a second copy of the rows on the main thread.** Every record is folded twice, and the main thread's fold comes back: the cost this way was meant to move.
3. **Share the rows as bytes between the threads**, made into objects on read. That is READY 3.6's option B, the experiment that could reopen V5-21.

A method's handler reads rows while it judges, so the judge needs the rows on its own thread too. V5-20 kept judging on the main thread, beside the rows (item 14), and its rejected list turned down "judging on the kernel worker (and with it E-63's questions on a worker copy of the rows)". So this way does not avoid V5-21's question; it lands on one of the three above.

## 5. The two lines, by arithmetic

**The two lines do not agree.** On P4's own shape the batch line is about three times stricter than the rate line at a million rows, and five times at ten thousand, and it changes with the batch size, which the rate line does not *(arithmetic on measured ratios, below)*.

- **The rate line**: 500,000 records a second is 2 µs a record of one thread *(arithmetic)*. It is PERF-09's native number per process. It counts everything, garbage collection too, since it is wall time flat out. BUILD 3.3's P4 row reads it as "2 µs a record for judging and the fold together".
- **The batch line**: 0.3 ms for a batch of 256 records is 1.17 µs a record *(arithmetic)*, and at the 99th percentile, not on average. BUILD 3.3 took it as a part of PERF-08's 0.5 ms (a write's commit at the 99th percentile within the disk's floor, a round trip and 0.5 ms): 0.3 ms for the main thread and 0.2 ms for Rust. BUILD 3.3 says this split is a guess for slice 0 to set from the floors. The floors (P7, on the quiet machine) are not measured yet.
- **One against the other.** In P4's path at a million rows, a batch's 99th percentile is 1.87 times its median, and a paced batch costs about what the same records cost flat out (2.99 µs against 3.09 µs a record) *(arithmetic on section 1's 256 row)*. With those ratios:
  - A path that just meets the rate line, at 2 µs a record, would take about 0.49 ms a batch at the median and 0.93 ms at the 99th percentile: three times the batch line.
  - A path that just meets the batch line, at 0.3 ms at the 99th percentile, would take about 0.16 ms at the median, 0.63 µs a record: about 1.5 million records a second flat out, three times the rate line.
  - So, on this shape, the batch line decides. A pass on it passes the rate line with room, unless garbage collection grows much more flat out than paced; the reverse does not hold.
  - The flat-out figure counts garbage collection and the writers, and the paced median does not, so their being equal at a million rows is partly chance. At ten thousand rows a paced record costs 1.55 times a flat-out one (1.80 µs against 1.15 µs), and the same arithmetic makes the batch line five times stricter, not three *(arithmetic on section 1's 10,000-row 256 row)*. Three times is the least of the two.
- **The batch line moves with the batch size.** At 256 records, 0.3 ms is 1.17 µs a record; at 32 it is 9.4 µs. Section 1 shows the line passing at 32 with every record a little dearer. What PERF-08 counts is each write's own wait, not a batch's *(reasoned)*.
- **Not all of a batch's time is in a write's wait** *(reasoned)*. The fold runs after the commit. If a write's answer does not wait for the leader's own fold, only the judge, the crossing, and any batch the thread is busy with when the write comes, add to PERF-08. Section 4's split shows that part alone.

Said plainly: the two lines were set from different sources (one from PERF-09, one from a guessed split of PERF-08) and they ask for different things. The owner may want to restate the batch line per write, and set its share of PERF-08 from the floors once P7 has run. That is a question for the owner's card, not a change made here.

## How it was measured

- **The same box, Node and `data` as P4** *(checked by reading the run files)*: the cloud box with 4 cores, Node 22.23.5, `data` 4 at `63fea66`. The addon was built again from [probes/p4](https://github.com/pemrouz/fero/tree/06104b4d/probes/p4) and is P4's kept addon, byte for byte. `data` 5 is the `data-5` branch at `065c441`.
- **P4's reading, the same at every way.** Each run is its own Node process, under a lock that keeps other timed or heavy work off the box. The kinds take turns: sizes, batch sizes, stores, hand-offs. Records a second: 2 s of warm-up, 10 s counted, records over the wall time of the 10 s; the reading is the median of five runs. Main-thread time per batch: P4's pacer, one batch every batch ÷ 50,000 s for 60 s; a batch's window holds what the main thread does for it; a garbage collection pause inside a window is part of that batch; the reading is the 99th percentile over every batch of three runs, read from buckets of 0.5 µs as P4's verdict script reads it. [measure.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-ways/measure.mjs) holds both measures, copied from P4's with the batch size and the work as parameters. [judge.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-ways/judge.mjs) prints [the readings](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-ways/results/readings.txt).
- **One change in the flat-out loop**: it yields to the event loop every 16,384 records, which is P4's every 64 batches of 256 at any batch size.
- **The lane alone** ([lane.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-ways/lane.mjs)): only `lane(records)` is in the window. Its "own" rate counts only the time inside the windows; the rate with making the records counts the wall time, as P4's reading does.
- **The fold on a worker** ([worker.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-ways/worker.mjs)): the flat-out rate counts the records the worker has folded, read from a counter in shared memory, over the wall time. The main thread waits for a free slot of the ring before a batch's window opens, so the window holds only its own work. The paced window is cut at the hand-off, and the part before it and the hand-off are read apart.
- **The profiles** are separate runs at a million rows, not part of any reading. The CPU profiler runs from the start of the process, and [ticks.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-ways/ticks.mjs) keeps only the samples of the counted 10 s. Started later, it put the samples of inlined code on the caller's line, so V8 had not kept the positions it needs *(checked, in a trial run)*. The tick profiler runs in a run of its own and is cut at two marks [prof.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-ways/prof.mjs) writes into its log. Node's own reader cannot name the C++ functions of a binary this large, so ticks.mjs names them from the binary's symbols. V8 inlines code, and a sample's line can come from another file than the function it is filed under; ticks.mjs puts such a line in the `data` file where it sits inside a function of the write path *(reasoned; a few percent may land in the wrong part)*.

## How it was checked

- **The addon is P4's** *(checked)*: built again from probes/p4, the same bytes as P4's kept build.
- **Way 1 runs P4's own code** *(checked by reading)*: [batch.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-ways/batch.mjs) imports P4's `setup`, judge, crossings, decoder and fold. At 256 it gives P4's numbers again (section 1).
- **The split store keeps `data`'s behaviour** *(checked)*. `data`'s own 332 tests pass on the patched copy. A random walk of 400,000 writes and removes (160,413 removes, 267 compactions) ran on `data` 4's store and on the split store side by side, from empty and from an adopted object. The row read by key was compared after every step; the size and every row in iteration order every 97 steps and at the end. 0 steps differ ([split-check.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-ways/split-check.mjs)). Two planted mistakes each make it fail: iteration that does not skip removed rows, and a size that counts wrong.
- **The worker's rows equal a plain model** *(checked)*. As P4's check does, a plain model took the same writes one at a time, one write in 50 with a stale version. Every row and every version on the worker equals the model's, and so does every version the main thread keeps, at 10,000 rows (512,000 writes) and at a million (256,000 writes) with the ring, and at 10,000 with posting. The counts equal P4's own check: 495,385 and 250,844 writes folded. Two planted mistakes each make it fail: a worker fold that drops one record a batch, and a main thread that does not keep the versions ([the check](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-ways/results/check.txt)).
- **The profile windows** *(checked by reading the files)*: the samples kept span the counted 10.0 s of each run.
- **A second reader ran parts of it again** *(not kept)*. The readings script printed the same readings, byte for byte. The split copy was made again from `data` 4 and the patch, and matches the one measured. The split check passed again, and each of the two planted mistakes failed it *(checked)*. Single timed runs, under the same lock, with the box 11 to 21 % slower than in the kept runs *(measured, provisional)*:
  - P4's path at 32 a batch: 0.277 ms a batch at the 99th percentile (under the line) and 251,431 records a second (under the line).
  - P4's path at 256: 2.73 ms a batch at the 99th percentile, with one pause of 52 ms inside a batch. Its slow batches came in bursts with quiet stretches between them, so this reads as the box, not the code. Both lines are crossed, as in P4.
  - The lane alone, two rounds of one `Map` and 64 `Map`s side by side: 666,329 and 672,544 against 612,388 and 575,675 records a second of its own. The split was the slower in both rounds.
  - The fold on a worker, ring, paced: 1.034 ms a batch at the 99th percentile, the hand-off 23.2 µs on average, inside the kept runs' spread.
  - No conclusion on this page changed.

## What is not checked, and what is left open

- **The time bars.** Provisional (V5-41). The quiet machine must time them again.
- **The split key index is a prototype** in a copy of `data` 4's store, not `data` 5's own piece. It chooses one of 64 `Map`s by a hash of the key made in JavaScript. A table chosen another way, or a hash V8 already keeps, could cost a little less; the profile says the lookup itself, not the hash, is the cost *(reasoned)*.
- **The fold on a worker is measured, not designed.** Not built: the hand-off from Rust's own threads straight to the worker (the stand-in addon keeps its state per thread), a change of leader, views, methods that read rows, and reads on the main thread (section 4).
- **The batch size a real leader would use** depends on its load and the pace of its commits; it was not measured. Batches under 32 were not run.
- **As in P4**: one row shape and one key shape, keys spread evenly, no views, no disk, no network, no Raft, Node 22 on Linux in a virtual machine.
- **Left open for the owner.** Whether the batch line should be a line per write rather than per batch; how PERF-08's 0.5 ms splits between the main thread and Rust, once P7 has measured the floors; and which line decides when they disagree (section 5). None of these changes P4's verdict.

## How to run it again

From the repo root. It needs Rust with the pinned toolchain, Node 22.18 or later, a checkout of `data` at `63fea66`, and a checkout of `data`'s `data-5` branch at `065c441` for the fourth store.

    DATA_DIR=<data> sh probes/p4-ways/run.sh build      # P4's addon, and a copy of data with split-keys.patch
    DATA_DIR=<data> sh probes/p4-ways/run.sh check      # ends `ok p4-ways check`
    DATA_DIR=<data> sh probes/p4-ways/run.sh batch      # way 1, about 40 minutes
    DATA_DIR=<data> DATA5_DIR=<data 5> sh probes/p4-ways/run.sh profile   # way 2, a few minutes
    DATA_DIR=<data> DATA5_DIR=<data 5> sh probes/p4-ways/run.sh lane      # ways 2 and 3, about 40 minutes
    DATA_DIR=<data> sh probes/p4-ways/run.sh worker     # way 4, about 25 minutes
    sh probes/p4-ways/run.sh judge                      # the readings, from results/

`WORK=<scratch dir>` puts the builds and the copy of `data` elsewhere. On a shared machine `HEAVY=<a lock wrapper>` and `TIMING=<a lock wrapper>` wrap the builds and each timed run. The kept files: [way 1](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-ways/results/batch.jsonl), [the lane](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-ways/results/lane.jsonl), [the worker](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-ways/results/worker.jsonl), [the profiles](https://github.com/pemrouz/fero/tree/06104b4d/probes/p4-ways/results), [the check](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-ways/results/check.txt), [the readings](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-ways/results/readings.txt).

## The size

Code lines, with blank lines and comments left out *(counted)*.

| Part | Code lines |
|---|---:|
| The two measures, made to take any batch size and any work | 181 |
| Way 1, P4's path at a batch size | 31 |
| The lane alone, four stores | 65 |
| The split key index, a patch to `data` 4's store (lines added) | 47 |
| Its check against `data` 4's store | 67 |
| The judge with the fold on a worker, and its check | 270 |
| The profile window and the profile reader | 298 |
| The readings script and the run script | 235 |

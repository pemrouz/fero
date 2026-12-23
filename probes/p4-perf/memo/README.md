# P4-perf: a memo of the rows handed out, for `===` on a server

**Finished; this page is its record.** Its code and raw runs left the tree: they are in git [at 06104b4d](https://github.com/pemrouz/fero/tree/06104b4d/probes/p4-perf/memo).

[Card 0005](../../../spec/cards/0005-reads-values.md) question 1 asks whether, on a server, two reads of a row that has not changed give the same object (`===`). Its option B, "keep `===` on servers too", was not measured. This page measures the cheapest form of B: a memo of the rows a read hands out, checked at each take. It is a copy of [the stacked form](../best/README.md) with the memo added and nothing else changed.

Some words used here. A **take** is the main thread's call that collects what the kernel committed since the last take; it brings one **notice** per changed row. A **slot** is a row's number in Rust's store. A **read by key** is `data`'s `get` with a row's text key: in the stacked form it crosses to Rust, which copies the row's bytes, and JavaScript makes a new row from them, so two reads give two objects. A **batch** is the main thread's work for one wake of the kernel; its **window** runs from the wake's first line of JavaScript to its last. **Nothing listening** means no view or sink is attached to the rows, so `data` is told nothing per row.

## The answer

Read against [the reading fixed before any run](#the-reading-fixed-before-any-run): **pass 1 fails, pass 2 fails, pass 3 passes** *(measured, provisional; [the verdict](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/memo/results/verdict.txt))*. The reading's checksum before the runs equals its checksum now *(checked)*.

1. **While any row is handed out, the memo adds to a batch with nothing listening** *(measured)*. With 100,000 rows handed out, at a million rows, the mean window goes from 0.0060 to 0.0237 ms; the 99th percentile from 0.0205 to 0.0545 ms, and with the wake counted from 0.0610 to 0.0945 ms. That is about 69 ns a changed row *(arithmetic)*. The take must test the row of every notice while the memo holds anything, and at a million rows most of those tests miss the cache; the drops themselves are a smaller part *(measured in side runs, below)*. The memo held 100,000 rows at the start of each run and 4,896 at the end *(counted)*. With nothing handed out, the memo costs nothing: 0.0060 ms against 0.0060 at the mean, and 0.0215 against 0.0205 at the 99th percentile, within the runs' spread.
2. **A first read costs a third to three fifths more; a read again costs much less** *(measured)*. First read: 524 ns against 392 at 10,000 rows (+34 %), and 1,583 against 983 at a million (+61 %). Read again: 102 ns against 357, and 542 against 986. Every read again gave the first read's object *(checked)*. Held by weak references, a first read costs 1,108 and 2,156 ns, and a read again 210 and 1,161; that form fails both parts at a million rows.
3. **A filter view's batch at a million rows barely moves** *(measured)*: 0.364 ms against 0.363 at the 99th percentile (+0.4 %), 0.432 against 0.413 with the wake (+4.6 %), and 0.210 against 0.198 at the mean (+6.0 %). With a listener the backing already walks every notice, so the memo adds only its test, about 46 ns a changed row *(arithmetic)*. The stacked form's own runs spread wider than that, from 0.313 to 0.386 ms at the 99th percentile.
4. **It costs memory until each row changes** *(measured)*: 136 B of heap a row kept, and 34 to 52 B a key in the index, which keeps every key read. Held weakly, a row app code has let go of leaves 32 B. The arrays by slot take 16 MB at a million rows *(counted: 8 B a row each)*.
5. **P4's batch line still holds with it** *(measured)*: 0.095 ms with the wake, against 0.3. The notices need not carry the rows' bytes: the slot is enough.

## What the memo is

- **A read by key looks in the memo first.** The memo keeps a row by its slot: the row and its version in two arrays as long as the rows, and one bit a slot while the row is kept. A `Map` from the text key to the slot finds it. On a hit, the read gives the same object and does not cross to Rust. On a miss, it crosses as the stacked form does, makes the row with the shaped decoder, and keeps it. Rust also gives back the row's slot on that crossing.
- **At each take, while the memo holds anything, every changed row is dropped from it.** The backing walks the take's notices, tests each one's bit, and drops the row of each bit that is set. The notices stay lean: they carry the slot, and no bytes. With a listener the stacked form's notices carry the slot already; with nothing listening, the memo's forms turn the slot on. With the memo empty, the take checks one count and does nothing more. A dropped row's key stays in the `Map`, so a later read of it does not add the key again.
- **So a row made from bytes is given again until its row changes.** Reads still show each row as of the last take (`row-store.3`), so a row kept between two takes is the row a fresh read would give.
- **The memo holds its rows itself** in the timed batches (strong references). A second form, `memow`, holds them by weak references (`WeakRef`), so a row app code has let go of can be collected; it is timed for reads only.
- **Neither form freezes a row**, as the stacked form does not. Both options on card 0005 promise a frozen row; with a memo the freeze would run once a row a change, without it once a read *(reasoned)*.

## The reading, fixed before any run

### What is timed

1. **A batch with nothing listening**, at 1,000,000 rows, plain writes, paced as P4 was: the kernel thread makes 256 writes every 5.12 ms (50,000 a second) for 60 s, and wakes the main thread after each step. Three forms:
   - `best:B`: the stacked form, as its page ran it.
   - `best:B+memo0`: the memo on, with nothing handed out. Its lean notices carry the slot.
   - `best:B+memo`: the memo on, with 100,000 rows handed out. Before the run, the harness reads 100,000 different rows by key (every 7,919th row) through `data`'s `get`, and keeps none of them; the memo keeps each until its row changes.
2. **A filter view's batch**, at 1,000,000 rows, paced the same way. Two forms:
   - `best:B+filterk`: the stacked form's filter that keeps keys.
   - `best:B+filterk+memo`: the same, with 100,000 rows handed out before the run, as above.
3. **A read by key**, as the stacked form's page read it ([reads.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/memo/reads.mjs)): through `data`'s own `get`, in a random order, a first read of each row, then a read again in another order. At 10,000 rows every row, in 20 passes, with the memo emptied between passes; at 1,000,000 rows 200,000 rows in one pass, after 20,000 other rows read to warm the code. Also a key that is not there. Four forms: `data` 4's own object rows (`obj`), the stacked form (`best`), the memo (`memo`), and the memo held by weak references (`memow`). In every form the harness holds each row of a pass until that pass's read again ends, as app code that compares rows must.

Each batch is read two ways, as the stacked form's page read it: **the window**, and **with the wake counted** (the window plus the event loop's busy time since the window before, less collection pauses that fell there). A collection pause inside a window counts in it.

### How many runs

- **Batches:** three runs of 60 s of each form. In each round every form runs once, in the order listed above: `best:B`, `best:B+memo0`, `best:B+memo`, `best:B+filterk`, `best:B+filterk+memo`. That is 15 runs.
- **Reads:** five runs of each form at each size, in turn (`obj`, `best`, `memo`, `memow`): 40 runs. The reading is each form's median run.
- **Each run is its own Node process**, under the lock that keeps other timed or heavy work off the box, and first waits until the box is quiet, as the stacked form's runs did.
- **Read from the batch runs:** the 99th percentile over every batch of a form's three runs, from buckets of 0.5 µs read at the top of the bucket (as the stacked form's judge reads it), and the mean window over every batch of the three runs.
- **No rate runs.** The memo's work is on the main thread, and flat out the stacked form's main thread takes 0.04 to 0.08 of a core; the kernel thread sets the rate *(reasoned)*.

### What counts as a pass

Each of the three is judged on its own.

1. **No added cost to a batch with nothing listening.** `best:B+memo0` and `best:B+memo` are each read against `best:B`. The 99th percentile of the window, and of the batch with the wake counted, must each be at most `best:B`'s plus the larger of 10 % and 0.002 ms. The mean window must be at most `best:B`'s plus the larger of 10 % and 0.0005 ms. Both forms must pass.
2. **The added cost per read.** At each size, the memo's median first read must be at most 10 % over the stacked form's, and its median read again at most the stacked form's. The weak memo is judged the same way, apart.
3. **The effect on a filter view's batch at a million rows.** `best:B+filterk+memo` is read against `best:B+filterk`. The 99th percentile of the window, and of the batch with the wake counted, must each be at most 10 % over; and the mean window at most 10 % over.

Every timed batch run must be complete: 60 s, all its steps, and at least 11,000 batches. An incomplete run fails its form's reading. Before any timed run, the checks below must pass, and each planted mistake must make a check fail.

**Recorded beside the readings, not judged:** the rows in the memo at the start and the end of each run, and the rows it dropped; the mean window's difference per changed row (arithmetic); collection pauses inside windows; the heap at the end of each run; a read of a key that is not there; the memo's read again against twice `data`'s own object read (the pin API 3.9 owes) and against PERF-10's 100 ns; and the heap a kept row costs, strong and weak, after full collections.

**The checks.** A lockstep check of the memo ([bm.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/memo/bm.mjs) `mcheck`): each kernel step runs on the main thread, `data` is told every fourth step, and 256 rows are read by key after every step. Each read must equal the row as `data` was last told it. A row whose version, as `data` knows it, has not moved since its last read must give the same object; one whose version moved must give a new object. Plain, and with the filter (whose answer must equal a fresh read at the end), at 10,000, 500 and 1,000,000 rows. Two planted mistakes, each of which must make it fail: the take drops nothing (`nodrop`), and the memo keeps nothing (`nokeep`). The stacked form's own checks also run on the memo's forms: `check` and `audit` on `best:B+memo`, `vcheck` on `best:B+filterk+memo`.

**The times are provisional.** They are taken on the shared cloud box with 4 cores, not on the quiet machine (V5-41).

## What changed from the stacked form

The code is in this folder, a copy of [the stacked form's](../best/README.md). Nothing outside it changed *(checked by comparing the files)*.

| File | What changed |
|---|---|
| [backing.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/memo/backing.mjs) | The memo: `getMemo` (a read by key with the memo), the arrays by slot and the bit a slot, `dropLean` (the take's walk while nothing listens), the same drop inside `tell` (with a listener), and two planted mistakes |
| [src/lib.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/memo/src/lib.rs) | `get` takes a fifth argument; with 1, it also gives back the row's slot. Without it, the path is the stacked form's |
| [bm.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/memo/bm.mjs) | The forms `+memo` (100,000 rows read by key at setup) and `+memo0` (none); with nothing listening they turn the slot on in lean notices, an option bit the stacked form already has. The mode `mcheck`; the memo's counts in each result; a check of the memo's rows at the end of every check |
| [reads.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/memo/reads.mjs) | The forms `memo` and `memow`. In every form the harness now holds each row of a pass until the pass ends; after the timed passes it counts the reads that gave the first read's object, and measures the heap a kept row and a key cost |
| [run.sh](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/memo/run.sh), [judge.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/memo/judge.mjs) | Written for this reading |

[codec.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/memo/codec.mjs), [make.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/memo/make.mjs), the other Rust files and the crate's manifest are the stacked form's, byte for byte.

**The stacked form's batch runs use its own folder**, unchanged: its `bm.mjs`, its backing and its addon, built from [../best](../best). The memo's runs use this folder. The stacked form's reads run in this folder's harness with the memo off, since the harness itself changed (it holds rows): its read path differs from the stacked form's by one test for the memo in JavaScript and one count of arguments in Rust.

Two things learned while building it, before any timed run *(measured in short side runs under the shared lock, not timed; indicative only)*:

- **A take that tests a byte a slot paid a cache miss for most notices.** The kernel's thread sweeps the cache between wakes, so a table of a byte a slot (1 MB at a million rows) missed; a bit a slot (125 KB) misses less. A first form also dropped each row from the `Map` by its key, which cost about 1 µs a drop; dropping it from the array by slot costs one store.
- **`2 ** s` in a varint loop cost about 60 ns a notice.** The walk reads varints with shifts, as [codec.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/memo/codec.mjs) does.

## The batches

At 1,000,000 rows, paced at 50,000 writes a second, three runs of 60 s each form, in turn *(measured, provisional)*:

| Form | p99, the window | p99 with the wake | Mean window | Runs' p99 | Runs' mean |
|---|---:|---:|---:|---|---|
| `best:B`, the stacked form | 0.0205 ms | 0.0610 ms | 0.0060 ms | 0.0183, 0.0212, 0.0215 | 0.0058, 0.0061, 0.0060 |
| `best:B+memo0`, nothing handed out | 0.0215 ms | 0.0605 ms | 0.0060 ms | 0.0208, 0.0250, 0.0189 | 0.0058, 0.0063, 0.0060 |
| `best:B+memo`, 100,000 handed out | **0.0545 ms** | **0.0945 ms** | **0.0237 ms** | 0.0514, 0.0582, 0.0529 | 0.0229, 0.0238, 0.0243 |
| `best:B+filterk`, the stacked form's filter | 0.3625 ms | 0.4130 ms | 0.1979 ms | 0.3773, 0.3857, 0.3129 | 0.2060, 0.1975, 0.1902 |
| `best:B+filterk+memo` | 0.3640 ms | 0.4320 ms | 0.2097 ms | 0.4141, 0.3381, 0.3390 | 0.2092, 0.2078, 0.2120 |

- **Every run was complete** *(counted)*: 60 s, every step, 11,668 to 11,709 batches, 256 rows told a window. No collection pause fell inside a window. Beside each run the rest of the box was busy at most 0.032 cores.
- **The memo's rows** *(counted)*: 100,000 at the start of each `+memo` run, 4,896 at the end; 95,104 dropped as their rows changed. The stand-in's writes are the same in every run, so these counts are too.
- **Collection** *(measured)*: 84 to 93 ms in each 60 s run with the memo, against 47 to 65 without; with the filter, 67 to 156 ms against 30 to 52. None inside a window. The heap at the end: 59 to 61 MB against 42.5, and the arrays' 8 MB of versions sit outside the heap.
- **The stacked form ran as its page found** *(measured)*: 0.0205 ms against its page's 0.021 at the 99th percentile. Its filter read 0.3625 against its page's 0.322 ms: this session ran 13 % slower there, which is why each form is read against the other run in turn.
- **Where the 69 ns a changed row go** *(measured in short side runs before the timed ones, under the shared lock; indicative only)*: reading the notices took about 4.5 µs a batch, testing each slot's bit about 12 µs, and the drops the rest. In a loop with a warm cache the same walk took about 2 to 3 µs a batch. At a million rows the kernel's thread sweeps the cache between wakes, so each test of a slot's bit tends to miss.

## The reads

Through `data`'s own `get`, in a random order, ns a read; the median of five runs, each figure apart, and the runs' range *(measured, provisional)*:

| ns a read | 10,000: first | 10,000: again | 1,000,000: first | 1,000,000: again | A key not there (10,000 / 1,000,000) |
|---|---:|---:|---:|---:|---:|
| `data` 4's own object row | 53 (47 to 90) | 47 (42 to 82) | 396 (384 to 473) | 367 (329 to 426) | |
| The stacked form | 392 (374 to 425) | 357 (346 to 397) | 983 (977 to 1,056) | 986 (924 to 1,012) | 147 / 155 |
| **The memo** | **524** (511 to 868) | **102** (98 to 155) | **1,583** (1,497 to 1,674) | **542** (517 to 577) | 184 / 271 |
| The memo, held weakly | 1,108 (985 to 1,320) | 210 (184 to 245) | 2,156 (2,062 to 2,212) | 1,161 (1,085 to 1,231) | 188 / 234 |

- **Every read again gave the first read's object** in both memo forms, and none did in the stacked form *(checked: 10,000 of 10,000 and 200,000 of 200,000 in every run)*.
- **What a first read adds** *(reasoned from the code)*: a lookup in the key index that misses, the key added to it (at a million rows into a `Map` that grows to 220,000 keys), and three stores by slot. At 10,000 rows the key is already in the index from an earlier pass, as it is when a row changed and is read again; at a million rows every first read is a key never read before.
- **A read again of a kept row is one `Map` lookup and two loads by slot.** At a million rows the `Map` misses the cache, so it costs 542 ns; that is within twice `data`'s own read again (733 ns), the pin API 3.9 owes. At 10,000 rows it is 102 ns, just over twice `data`'s own (93 ns). Neither meets PERF-10's 100 ns at a million rows; at 10,000 rows 102 ns is at the line, not judged here.
- **The weak form pays for each `WeakRef`** *(measured)*: about 580 ns more a first read at both sizes, and at a million rows its read again is slower than no memo.
- **The heap** *(measured after full collections, the same in every run)*: 136 B a row kept, and 34 B (a million rows) to 52 B (10,000) a key in the index; held weakly, 32 B a row once the rows were let go of.
- **A first set of read runs is kept apart** ([reads-first.jsonl](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/memo/results/reads-first.jsonl)). It did not wait for a quiet box before each run, as the reading asks, so the reading uses the second set. Its medians agree: the memo's first read 603 and 1,565 ns against 376 and 1,013, and its read again 118 and 614 ns.

## What this means for card 0005

- **Option B costs where card 0005 said, but not all it guessed** *(measured)*. A memo by slot needs no full notices, only the slot, and a filter view hardly sees it. It costs a batch with nothing listening about 69 ns a changed row while any row is handed out, and a first read a third to three fifths more. A read again costs a quarter to a half as much as without it.
- **The batch's cost comes from testing every notice in JavaScript.** Rust touches each changed row's slot when it applies the change, so a mark kept in the slot, set by the read that hands the row out, would let the take list only the handed-out rows that changed *(reasoned, not built)*. That would add a rule to the row store and a field to the slot.
- **The memory is not bounded** unless rows are held weakly, which costs a first read about twice the stacked form's. A server whose code reads every row once would hold them all, as `data` 4's object rows do. The key index keeps every key read, either way.
- **A freeze would favour B** *(reasoned)*: both options promise a frozen row; with the memo a row is frozen once a change, without it once a read. Neither probe freezes.

## How it was checked

All *(checked)*, on the final build ([the check](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/memo/results/check.txt), `run.sh check`: 15 checks pass, 4 of 4 planted mistakes seen).

- **The memo in lockstep** (`mcheck`): plain at 10,000 and 500 rows (1,000 steps each) and at a million (200 steps), with nothing handed out at 10,000 and 500, and with the filter at all three sizes. 330,000 reads by key at 10,000 rows, of which 272,218 found a row whose version had not moved, each the same object, and the rest a new object; every read equal to the row `data` was last told (the model's row, or with the filter a fresh read), with the model's version. At the end every row the memo holds equals a fresh read, and the filter equals a fresh read.
- **The checks can fail**: the take drops nothing (`nodrop`), and the memo keeps nothing (`nokeep`), each plain and with the filter.
- **The stacked form's checks on the memo's forms**: `check` (rows, versions and every count equal the model; P4's own counts, 495,385 records at 10,000 rows and 395,397 at 500), `vcheck` with the filter, and `audit` with the kernel on its own thread, flat out, with 10,000 and 500 rows handed out and dropped as they changed. Each ends by comparing the memo's rows with fresh reads.
- **The addon's 22 tests pass**, and its lints and format check are clean.

## What is not checked, and what is left open

- **The times are provisional** (V5-41): the shared cloud box with 4 cores. The quiet machine must time them again.
- **One row shape, one key shape, keys spread evenly**, and reads by key in a random order with the kernel idle, as the stacked form's page read them.
- **100,000 rows handed out at the start, decaying** to 4,896 by each run's end. Only each run's whole was read, not how the cost moved as the memo shrank; most of it is the test of every notice, which does not depend on the count *(reasoned from the side runs)*. A skewed load, where hot rows change and are read again, was not run.
- **No rate runs**: the memo's work is on the main thread, which does not set the rate *(reasoned)*.
- **The memo is keyed by slot**, so it needs the same design for restarts, snapshots and slot moves that `data-backing.2` names.
- **A listener that comes or goes is not built**: the form is set at setup, as in the stacked form.
- **The Rust mark of handed-out rows is not built** (above).

## How to run it again

From the repo root. It needs Rust with the pinned toolchain, Node 22.18 or later, and a checkout of `data` at `63fea66`.

    sh probes/p4-perf/memo/run.sh build                      # both addons and the 22 tests
    DATA_DIR=<data> sh probes/p4-perf/memo/run.sh check      # ends `ok p4-perf-memo check: 15 checks pass; 4 of 4 planted mistakes seen`
    DATA_DIR=<data> sh probes/p4-perf/memo/run.sh lines      # the batches, in turn, about 16 minutes
    DATA_DIR=<data> sh probes/p4-perf/memo/run.sh reads      # the reads, a few minutes
    sh probes/p4-perf/memo/run.sh judge                      # the readings against the reading (results/verdict.txt)

`WORK=<scratch dir>` puts the builds elsewhere. On a shared machine `HEAVY=<a lock wrapper>` and `TIMING=<a lock wrapper>` wrap the builds and checks, and each timed run. The kept files: [the batch runs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/memo/results/timing.jsonl), [the reads](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/memo/results/reads.jsonl), [the first set of reads](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/memo/results/reads-first.jsonl), [the check](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/memo/results/check.txt), [the verdict](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/memo/results/verdict.txt).

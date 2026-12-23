# P4 with the built-in check judged in Rust

**Finished; this page is its record.** Its code and raw runs left the tree: they are in git [at 06104b4d](https://github.com/pemrouz/fero/tree/06104b4d/probes/p4-rust-judge).

Probe P4 asked whether one thread can judge a write, hand it to Rust and fold the committed records fast enough. It was killed on both of its lines at a million rows (the [probe sheet](../README.md), section P4): 310,602 records a second against 500,000, and 1.46 ms a batch at the 99th percentile against 0.3 ms. In P4, and in every way out tried since, JavaScript judged every write on the main thread, because the plan says so: V5-20 item 14 keeps judging on the main thread, and BUILD 4.1 says Rust never judges a write. Judging and fetching versions alone took about 0.25 ms a batch even when Rust held the rows ([P4-bytes](../p4-bytes/README.md)).

This page asks the next question. **The `version` guard runs no app code. If Rust tests it when a write arrives, and JavaScript only folds (and judges the writes that need app code), does P4's path meet its lines?** It builds that path in two forms, and a third with method calls mixed in, and reads each against P4's same two lines, measured P4's way. **It changes neither P4's reading nor its verdict: P4 stays killed.** It ends with what the move would mean for the design.

Some words used here. A **leader** is the server that takes a group's writes. **Judging** is the check it makes before it takes a write. A **built-in check** is one fero makes the same way for every app, here the `version` guard of slice 1 (`judged-writes.1`): the write names the row version it last saw, and it is refused if the row has moved on. An **app check** runs the app's own code, such as a method's handler. The **log end** is the committed rows plus the writes judged and not yet committed or folded (`writer-judging.1`). A **crossing** is one call between JavaScript and Rust. The **fold** is `data` applying committed records to its rows. A **step** is what the stand-in for the kernel does with one batch of 256 arriving writes.

**Every time on this page is provisional.** It was taken on a shared cloud box with 4 cores, not on the quiet machine (V5-41). Timed runs took the box alone, one at a time, under a lock. Each claim is marked: *(measured)* a run here gave the number, *(counted)* counted from files or runs, *(checked)* compared or proven by a run or a test, *(reasoned)* argued and not run.

## The answer

Moving the built-in check into Rust takes judging off the main thread. **With rows held as bytes in Rust (form B-R), P4's path meets both lines at a million rows; with method calls mixed in, its batch is at the line, not judged here (0.245 ms). With rows kept as `data`'s objects (form A-R), its rate is at the line, not judged here (581,029), and it fails the batch line, on the fold alone** *(measured, provisional)*.

1. **Form A-R, rows as `data`'s objects found by number id**: 581,029 records a second (passes, 16 % over the line) and 0.770 ms a batch at the 99th percentile (fails, 2.6 times the line). The main thread does only the take, the decode and `data`'s lane, and that alone is 0.33 to 0.40 ms at the median batch. It is busy 99 % of the time flat out, and a third of that is garbage collection.
2. **Form B-R, rows as bytes in Rust**: 896,088 records a second (passes, 79 % over) and 0.156 ms a batch (passes, 48 % under). The main thread only takes the notices and tells `data` which rows changed: 0.06 ms at the median batch. One Rust thread judges and applies, and it sets the rate.
3. **Form B-R with 10 % method calls judged in JavaScript**: 792,229 records a second (passes) and 0.245 ms a batch (passes, 18 % under). Each call's app function reads its row from `data` on the main thread, and that read is most of the added time. The margin on the batch line is thin: later 60 s runs gave 0.218 to 0.273 ms, and three 20 s runs with timers in them 0.30 to 0.35 ms, since a short run weighs its first seconds more (section 3) *(measured, not the reading)*. The wake that starts each batch costs the main thread about 23 µs more, outside the window (see "How it was measured").
4. **The ordering holds** *(checked)*. Rust judges every guard on the log end, in one order on one thread, including the writes JavaScript made for method calls. A write JavaScript judged and one Rust judged on the same row cannot both pass against one version. A plain model of the whole path, planted mistakes, and an audit of every judged write on the threaded path all agree (section 4).
5. **Two ways not asked push further** (section 6, at a million rows): the apply on a second Rust thread raises form B-R's rate to 1,131,346 records a second, with the same batch time (0.154 ms); and a call that brings its row up from Rust, so the main thread reads nothing, gives 1,007,531 records a second and 0.199 ms with calls mixed in.
6. **For the design** *(reasoned, section 7)*: 36 of the 99 L2 rules (25 of slice 1's 48) read only per-row facts or per-stream tables and could move to Rust in either form; 8 more read a row's value and could move only in form B-R; 4 run app code and stay. It reverses `writer-judging.9` and BUILD 4.1's "never judges a write", splits V5-20 item 14 and changes its watchdog, and keeps V5-14 and V5-21 only in form A-R, which fails the batch line.

## Against P4's two lines, at a million rows

| Form | Records a second (median of 5) | Against 500,000 | p99 a batch | Against 0.3 ms |
|---|---:|---|---:|---|
| P4 as it was read, kept | 310,602 | under: fails | 1.46 ms | over: fails |
| Rows by number id, judged in JavaScript ([p4-ids](../p4-ids/README.md) form b) | 460,307 | under: fails | 1.058 ms | over: fails |
| Rows as bytes, judged in JavaScript ([p4-bytes](../p4-bytes/README.md)) | 784,649 | over: passes | 0.81 ms | over: fails |
| **A-R**: rows as `data`'s objects by id, judged in Rust | **581,029** | over: passes | **0.770 ms** | over: fails |
| **B-R**: rows as bytes, judged and applied in Rust | **896,088** | over: passes | **0.156 ms** | **under: passes** |
| **B-R with 10 % method calls** judged in JavaScript | **792,229** | over: passes | **0.245 ms** | **under: passes** |

The three rows in bold are *(measured, provisional)* here, read as P4 was read: the median of five 10 s runs after 2 s of warm-up, and the 99th percentile over every batch of three 60 s runs at 50,000 writes a second, garbage collection pauses inside a batch counted. [The readings](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-rust-judge/results/verdict.txt) are printed by [judge.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-rust-judge/judge.mjs). The other rows are from their own pages, on the same box.

## 1. What was built

The code is in this folder. Nothing outside it changed. The addon is a small crate of its own, not in the workspace and not a kernel crate, with no outside crates; it talks to Node through Node's C interface, declared by hand, as P4's does.

**The Rust side** ([src/lib.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-rust-judge/src/lib.rs), [src/judge.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-rust-judge/src/judge.rs)). One thread of the addon stands for the network and the kernel. Each step it:

1. **takes the writes JavaScript made** for method calls since the last step, and judges them first;
2. **makes 256 writes**, as the network would bring them: P4's writers' mix (half set one number field, half set a whole row of three fields), on rows spread evenly, the same random rows and values, every write changing its row, each carrying the version its row last answered with. This part is the network's, timed apart;
3. **judges each write's `version` guard on the log end.** Rust keeps each row's version in its own table. A write that passes is stamped with its slot's next sequence (`slot-sequence.1`), and that becomes its row's version at once, before the write is committed or folded. So a second write to the same row in the same step, or in any later step, is judged against it. A refused write gets its answer in Rust and goes no further: **refusals never touch JavaScript**;
4. **encodes each record once** (SHAPES 5.2, the change's bytes copied as they arrived) and commits them at once, in batches of up to 256, as P4's stand-in does (no disk, no network, no Raft);
5. **hands the result on, by form** (below), and answers the network's writes;
6. when paced, **wakes the main thread once** (BUILD 2.2: native threads wake JavaScript once per round).

| | Form A-R | Form B-R |
|---|---|---|
| Rows | `data`'s JavaScript objects, in `data` 4's array store, found by number id (as [p4-ids](../p4-ids/README.md) form b) | Bytes in Rust, in P4-bytes's store (key, version, value), read by `data` through a store swapped in from outside |
| What Rust keeps to judge | A table from each row's key to its id, and each row's version by id (way 2 of p4-ids: ids inside one process only; the log keeps keys) | Each row's version at the log end by its slot in the store; the store finds the slot |
| What Rust hands up | The committed batches, with each record's row id beside it in a second buffer | Nothing to decode: Rust applies the batches to its rows and leaves a notice per record (key, version, new bytes, and the old bytes the first time) |
| The main thread, per wake | One take crossing; decode each record (skipping the key's text, taking the id); fold the batch through `data` 4's lane; set the row's version in a column | One take crossing; tell `data` which rows changed, as one commit, with change records made from bytes only when read |

**Method calls** (the mixed form). With 100 in 1,000 writes a call, the feeder sends a call instead of a write: a row's key, the version its caller last saw, and an argument. Rust does not judge a call; it sends it up as it is, beside the step's output. On the main thread, after the fold:

1. The call waits until the fold has reached every batch committed when it came. A guard can only name a version the caller heard, and a caller hears a version only once it has committed, so after this wait the rows `data` holds are at least as new as the guard.
2. **The app's function reads the row from `data`** (through `data`'s own `get`) **and its version as `data` holds it**, and makes a write: the row's `n` plus the argument.
3. If `data`'s version is not the caller's guard, the call is refused `conflict` in JavaScript; only the answer goes down.
4. Else the write goes down through one hand-in crossing, **carrying as its guard the version of the row the function read.** Rust judges it at its next step, at the log end, before that step's network writes.

**How a write judged in JavaScript and one judged in Rust are ordered.** Every version test that can take a write happens on the kernel's one thread, in one order: each step, the writes JavaScript handed in first, in the order they came, then the network's writes, in the order they arrived. A test that passes moves the row's version at once. So if a call's write and a network write both name version v of one row, the one Rust tests first passes and moves the row to v′, and the other names a version that is gone and is refused. JavaScript's own test in step 3 can only refuse what Rust would also refuse; it is a shortcut, not a second authority (section 7).

**The setups.** `data` is 4, the main branch at `63fea66`, as in P4. Form A-R's store is p4-ids form b's: a keyed source given `data` 4's array store by one line that reaches inside `data`. Form B-R's store is P4-bytes's, copied, with two small changes: a read also gives the row's version as `data` knows it, and the judge can find many rows at once ([backing.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-rust-judge/backing.mjs), [src/store.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-rust-judge/src/store.rs)). Its cache of made rows is off: each call reads a random row once, so a cache would only grow.

## 2. The readings at both sizes

| Rows | Form | Records a second (median of 5, and the range) | p99 a batch | The runs alone | Median a batch |
|---|---|---:|---:|---|---:|
| 1,000,000 | A-R | 581,029 (544,125 to 616,302) | 0.770 ms | 0.878, 0.672, 0.768 | 0.334 to 0.398 ms |
| 1,000,000 | B-R | 896,088 (830,710 to 918,607) | 0.156 ms | 0.188, 0.141, 0.143 | 0.060 to 0.066 ms |
| 1,000,000 | B-R with calls | 792,229 (770,930 to 851,324) | 0.245 ms | 0.251, 0.254, 0.227 | 0.107 to 0.121 ms |
| 10,000 | A-R | 1,653,319 (1,441,620 to 1,787,793) | 0.496 ms | 0.563, 0.480, 0.444 | 0.220 to 0.249 ms |
| 10,000 | B-R | 2,298,716 (2,144,998 to 2,546,129) | 0.160 ms | 0.188, 0.140, 0.147 | 0.057 to 0.066 ms |
| 10,000 | B-R with calls | 1,853,618 (1,615,460 to 1,895,498) | 0.264 ms | 0.279, 0.271, 0.229 | 0.101 to 0.109 ms |

All *(measured, provisional)*.

- **Form A-R fails the batch line at the median, not only at the tail** *(measured)*. At a million rows 9,160 to 11,467 of each run's 11,615 to 11,664 batches took over 0.3 ms *(counted)*. Nothing of judging is left on its main thread; the take, the decode and `data`'s lane are the whole window. P4's other ways out found `data` 4's lane alone over the line (0.74 to 0.89 ms at the 99th percentile); this agrees.
- **Form B-R passes the batch line with room at both sizes** *(measured)*: 16 to 46 batches a run of about 11,700 took over 0.3 ms (24 to 46 at a million rows). Its median batch, about 0.06 ms, is a fifth of the line.
- **With calls, form B-R still passes, by less** *(measured)*: 0.245 ms against 0.3, and 54 to 79 batches a run over 0.3 ms. Each batch carries about 26 calls.
- **The rate line passes in every form** *(measured)*. Form A-R by 16 %, with its main thread saturated; form B-R by 79 %, set by its one Rust thread; with calls by 58 %.
- **Few calls are refused, except on a small table flat out** *(counted from the runs)*. Paced, at 10,000 rows 2.5 % of the calls were refused in JavaScript (mostly a call that named the version a write earlier in the same step had just moved on from, as P4's writers' second write to a row in a batch is refused) and 0.13 to 0.16 % of their writes in Rust; at a million rows 85 of 299,263 calls were refused in JavaScript and 8 of their writes in Rust. Flat out, at 10,000 rows 3.0 to 4.3 % of the calls were refused in JavaScript and 3.7 to 6.1 % had their write refused in Rust, since Rust then runs up to 16 batches ahead of the fold; at a million rows 0.02 to 0.03 % each.
- **50,000 writes a second fit, as in P4** *(measured)*: every paced run held 50,004 writes a second, by the kernel thread's own clock.
- **A window that held two steps counts once, at its full time** *(counted)*. When the main thread is busy, or paused between batches, for longer than a step's 5.12 ms, the next wake finds two steps waiting and takes both. P4's pacer ran such a catch-up as two windows. Here it is one window with twice the work, so the reading can only read high. It happened in 2 to 26 windows a run in form B-R, and 49 to 96 in form A-R at a million rows.
- **The kernel thread was sometimes late** *(measured)*: by 7 to 31 ms in the paced runs at a million rows, and three times by 134 to 308 ms at ten thousand. No pause in the process explains it, so the virtual machine likely held the thread *(reasoned)*. P4 and P4-bytes saw such stalls on the main thread too. A late kernel only delays steps; the main thread's windows do not include the wait.

### Garbage collection and memory

| Rows | Form | Collecting flat out, in each 10 s | Longest pause flat out | Pauses inside a paced batch | Longest pause paced (between batches) | Heap and process, paced |
|---|---|---:|---:|---:|---:|---:|
| 1,000,000 | A-R | 3.08 to 3.58 s | 21 to 268 ms | 0 of 453 | 16 to 27 ms | 364 to 372 MB, 672 to 688 MB |
| 1,000,000 | B-R | 0.08 to 0.09 s | 0.7 to 1.6 ms | 0 of 135 | 22 to 33 ms | 52 MB, 329 to 332 MB |
| 1,000,000 | B-R with calls | 0.09 to 0.10 s | 0.7 to 1.7 ms | 0 of 177 | 23 to 36 ms | 58 MB, 332 to 334 MB |
| 10,000 | A-R | 1.24 to 1.35 s | 5 to 19 ms | 1 of 483 | 4 to 5 ms | 17 to 18 MB, 130 to 140 MB |
| 10,000 | B-R | 0.20 to 0.25 s | 1.4 to 2.2 ms | 0 of 534 | 2 to 2.4 ms | 13 to 14 MB, 89 to 97 MB |
| 10,000 | B-R with calls | 0.18 to 0.20 s | 1.3 to 15 ms | 0 of 672 | 2 to 12 ms | 15 MB, 98 to 101 MB |

All *(measured)*: the collecting is each rate run's total; the paced columns are the three paced runs.

After setup and 3 s flat out, then full collections, the process at a million rows held *(measured, one run each)*: form A-R 697 MB in all and 259 MB of heap (276 MB and 129 MB before the run: rows made by the decoder and the lane take about twice the heap of the rows made at setup); form B-R 329 MB and 42 MB of heap; with calls 341 MB and 42 MB. Rust's own count of what it holds: 45 MB for form A-R (its table from key to id and the versions, 45 bytes a row, 8 of them a second copy of the versions that only a planted mistake reads) and 152 MB for form B-R (the rows as bytes with their shadow, 136 bytes a row, 8 more than P4-bytes for the version `data` was told, and the judge's versions, 16) *(counted by the addon)*.

- **Form A-R collects more than P4 did** *(measured)*: 31 to 36 % of each 10 s at a million rows, against P4's 19 to 20 %. It folds 1.9 times as many records in the same time, and each makes a record object, a key array and a new row in `data`. At the end of a rate run its heap held 0.3 to 1.1 GB and the process 1.2 to 1.3 GB, most of it not yet collected; form B-R's stayed near 0.05 GB and 0.33 GB *(measured)*.
- **Form B-R collects almost nothing on the main thread** *(measured)*: under 1 % of the time, as in P4-bytes.
- **When paced, no pause fell inside a batch in form B-R** *(measured)*. The engine collected between batches, as P4 found.

## 3. What the main thread does per batch

Paced as in the reading, at 50,000 writes a second, for 20 s, with each part of every window timed. Milliseconds a batch, the mean, the median of three runs:

| ms a batch, paced | A-R, 10,000 | A-R, 1,000,000 | B-R, 10,000 | B-R, 1,000,000 | B-R with calls, 10,000 | B-R with calls, 1,000,000 |
|---|---:|---:|---:|---:|---:|---:|
| Take: one crossing | 0.005 | 0.005 | 0.006 | 0.006 | 0.006 | 0.006 |
| A-R: decode the records and set each version; B-R: tell `data` | 0.074 | 0.118 | 0.066 | 0.067 | 0.067 | 0.071 |
| A-R: `data`'s lane | 0.135 | 0.264 | | | | |
| The calls: read each row and its version from `data` | | | | | 0.035 | 0.045 |
| The calls: the app's function, the test, encoding the write | | | | | 0.014 | 0.015 |
| Hand in: one crossing | | | | | 0.001 | 0.001 |
| The window, its median by run | 0.19 to 0.22 | 0.31 to 0.42 | 0.061 to 0.067 | 0.063 to 0.067 | 0.11 to 0.12 | 0.11 to 0.13 |

*(measured, provisional; not part of the reading: the timers add a little to each part)*. A batch carried 253 to 258 records, and with calls 25.5 calls *(counted)*.

Flat out, the same parts in nanoseconds a record, 5 s after 2 s of warm-up, the median of three runs. A pause that fell inside a part is counted in it; the last line is all the collecting, wherever it fell:

| ns a record, flat out | A-R, 10,000 | A-R, 1,000,000 | B-R, 10,000 | B-R, 1,000,000 | B-R with calls, 10,000 | B-R with calls, 1,000,000 |
|---|---:|---:|---:|---:|---:|---:|
| Take | 5 | 6 | 8 | 9 | 9 | 10 |
| Decode (A-R), or tell `data` (B-R) | 215 | 574 | 152 | 157 | 172 | 168 |
| `data`'s lane | 246 | 866 | | | | |
| The calls: reads | | | | | 177 | 135 |
| The calls: the rest, and the hand-in | | | | | 36 | 34 |
| **The main thread in all** | **465** | **1,433** | **160** | **166** | **394** | **345** |
| Garbage collection | 57 | 459 | 8 | 10 | 9 | 11 |

*(measured, provisional; not part of the reading)*.

- **What is left on the main thread in form B-R is telling `data`: about 260 ns a record, 0.067 ms a batch** *(measured)*. In P4-bytes the main thread spent, per batch at a million rows, 0.154 ms judging, 0.100 ms fetching versions, 0.073 ms telling `data`, 0.028 ms handing in and 0.005 ms taking: 0.36 ms. Here the judging, the versions and the hand-in are gone from it, and 0.073 ms is left *(arithmetic on the two tables)*.
- **In form A-R, `data`'s lane is most of the window** *(measured)*: 0.264 ms of a 0.39 ms mean batch at a million rows, near the whole line by itself, as P4's other ways out found. The decode adds 0.118 ms. Neither is judging.
- **With calls, the batch line is close** *(measured, not the reading)*. These three paced runs, with timers in them, gave 0.303, 0.325 and 0.351 ms at the 99th percentile for form B-R with calls at a million rows, against the reading's 0.245; form B-R without calls gave 0.171 to 0.193 ms. The timers add about 50 reads of the clock a batch, a few µs *(reasoned)*. Much of the gap is the first seconds of a run, while the engine still compiles the path: a 20 s run gives them three times the weight a 60 s run does. A second reader's two 20 s runs without timers gave 0.237 and 0.295 ms, and 0.201 and 0.226 ms without their first 2 s; in a 60 s run, 32 of the 119 slowest windows fell in the first 2 s *(measured, provisional)*. P4's paced runs have no warm-up either, so the 60 s reading stands as P4 read it. The rest of the gap is the box from run to run. The quiet machine must judge it.
- **A method call costs the main thread about 2.4 µs at a million rows** *(arithmetic: 0.061 ms a batch over 25.5 calls)*. Of it, reading the row from `data` is 1.8 µs: one crossing into Rust, a lookup there, and a row made from bytes, as P4-bytes priced a first read (1.9 µs). The app's function, the test and encoding the write are 0.6 µs.
- **The rate runs' main thread polls without rest when nothing waits**, as P4's loop does: 25 to 31 million empty takes in each 10 s run of form B-R at a million rows *(counted)*. These runs, whose timers slow the polling, ran faster: 930,270 to 1,092,153 records a second for form B-R at a million rows, with Rust's thread at 955 ns a record against 1,115 in the rate runs *(measured, not the reading)*. Each empty take tries the store's lock, which the Rust thread uses; on a box of 4 virtual cores two of them may share one physical core *(reasoned, not measured)*. A main thread that waits for its wake would not compete.

## 4. How the order was checked

- **A plain model of the whole path** *(checked)*. In lockstep (each kernel step run on the main thread, so the order is fixed), a plain model took the same writes: P4's writers' rows and values, the same calls, judged one at a time at the log end; calls run on the rows as the fold had them, after the same wait; their writes judged again when they reached Rust. To reach the paths that matter, the fold ran only every fourth step (so calls waited, and the rows `data` held lagged the log end), and on odd steps the calls' writes reached Rust one step late (after more of the network's writes). Every row in `data`, every version in `data`'s column, every version at Rust's log end, and every count equal the model's: writes taken and refused from the network and from JavaScript, calls, calls that waited, calls refused in JavaScript. At 10,000 rows (512,000 writes), at a million (256,000) and at 500 rows (512,000, where rows collide often), in forms A-R and B-R, each with calls and without ([the check](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-rust-judge/results/check.txt)). The two ways of section 6 pass the same check at 10,000 and 500 rows.
- **Rust takes exactly the writes P4's JavaScript judge took** *(checked)*. Without calls, the check's counts are P4's own: 495,385 writes folded at 10,000 rows and 250,844 at a million, from the same writers with one write in 50 carrying an older version. Every one of those was refused.
- **The two judges collide, and Rust settles it** *(counted, from the check at 10,000 rows with calls)*. At 10,000 rows with calls (2,000 steps, 512,000 writes, 50,908 calls), a call waited for the fold 76,323 times, and 3,876 calls were refused in JavaScript. Of the 47,032 writes JavaScript made, Rust took 45,736 and refused 1,296: 1,058 of those because a network write had taken the row first. And Rust refused 1,796 network writes because a write JavaScript made had taken the row first. At 500 rows the same counts are 6,573 and 5,188. In each, the write refused named a version the other kind of write had just moved on from.
- **The threaded path keeps the order** *(checked)*. With the kernel on its own thread, flat out, and the main thread folding as in the rate runs, the judge kept an audit of every write it judged, in order: 1,024,000 writes a run without calls and 932,375 to 1,018,448 with them, at 500 and 10,000 rows. Replayed, every write taken named the version its row had just then, and every write refused named another. The versions at Rust's log end, in `data`'s column and in the audit's replay agree, and in form A-R every row in `data` equals a plain copy fed every record the fold decoded.
- **The checks can fail** *(checked)*. Nine planted mistakes each make one fail:
  - the judge reads each row's version as it stood at the end of the last step (last applied in form B-R, last handed up in form A-R), not at the log end, so it misses the tail judged in the same step (forms A-R and B-R). No planted mistake judges against the version the fold has reached; the judge cannot, since it reads only its own table, which only a write it takes moves *(checked by reading)*;
  - Rust takes the writes JavaScript made without testing their guard again (with calls, in both forms, and in the threaded audit);
  - JavaScript runs a call on the rows `data` holds without waiting for the fold and hands its write down with the caller's guard (with calls, in both forms);
  - the fold loses a record (form A-R: one a batch from `data`'s lane; form B-R: every 97th field write in Rust's apply).
- **The addon's own tests** *(checked)*: 17 tests of the judge, the table from key to id, the feeder, the batching, the store's fold, notices and shadow. The lints and the format check are clean. Every `unsafe` block says why it is sound.

## 5. The Rust side

The stand-in for the kernel is one thread. Flat out, in the rate runs, its time per record, the median of five runs, and its share of the wall time:

| ns a record, flat out | A-R, 10,000 | A-R, 1,000,000 | B-R, 10,000 | B-R, 1,000,000 | B-R with calls, 10,000 | B-R with calls, 1,000,000 |
|---|---:|---:|---:|---:|---:|---:|
| Making the writes (the network's part) | 43 | 131 | 42 | 132 | 49 | 160 |
| Judging the writes JavaScript made | 0.3 | 0.3 | 0.5 | 0.6 | 15 | 28 |
| Judging the network's writes: read each ask, find its row, test the guard, encode the record | 141 | 339 | 144 | 329 | 139 | 348 |
| Committing | 10 | 10 | 10 | 11 | 10 | 12 |
| Handing up (A-R), or applying with notices (B-R) | 6 | 20 | 234 | 632 | 317 | 694 |
| Answering the network | 3 | 7 | 4 | 10 | 8 | 19 |
| **In all** | **205** | **508** | **433** | **1,115** | **537** | **1,261** |
| The thread busy | 27 to 36 % | 28 to 35 % | 99 % | 100 % | 99 % | 100 % |

*(measured, provisional; the parts are timed inside each step)*. "Judging the writes JavaScript made" is per record of all records, so with calls it is about ten times that per write it judges *(arithmetic)*.

- **Judging in Rust costs 329 to 348 ns a record at a million rows, off the main thread** *(measured)*. In P4 the same guard cost 887 ns a record on the main thread, encoding included, and 785 ns in p4-ids form b, finding the id included. At ten thousand rows it is 139 to 144 ns, so most of the 200 ns more at a million is finding the row in a table of a million keys that no longer fits in the processor's caches *(reasoned, as P4's other ways out found for `data`'s lane)*.
- **Form A-R's rate is set by its main thread; form B-R's by its Rust thread** *(measured)*. In form A-R the Rust thread waits 65 to 72 % of the time for JavaScript to take what is committed, while the main thread is busy 99 % of the time. In form B-R the Rust thread is busy all the time and the main thread 15 to 18 % at a million rows. The rate, 896,088, is one over the Rust thread's 1,115 ns a record *(arithmetic)*.
- **How much work each form does, flat out at a million rows** *(arithmetic on the measured shares)*: form A-R about 1.3 cores (the main thread, and a third of the Rust thread); form B-R about 1.2 (the Rust thread, and a sixth of the main thread); with calls about 1.3.
- **The cores the process really took are more** *(measured by a second reader, the system's count of each thread's time, one run each)*. Flat out the process took 2.3 cores in form A-R, 2.0 in form B-R and 2.0 with calls. The probe's waits spin: the main thread polls without rest, and in form A-R the Rust thread yields in a loop while it waits for JavaScript, so each takes a whole core. In form A-R, Node's helper threads for garbage collection took another 0.5 core. A real server would sleep until woken. Paced at 50,000 writes a second the process took 0.18 cores in form A-R, 0.11 in form B-R and 0.12 with calls.
- **Paced at 50,000 writes a second, both threads are mostly idle** *(measured)*: the Rust thread is busy 3 to 4 % of the time in form A-R and 7 to 8 % in form B-R; the main thread's batches take 7 to 8 % of its time in form A-R, 1.3 to 1.4 % in form B-R, and 2.3 to 2.5 % with calls (the mean batch over the 5.12 ms between steps). Paced, a write costs Rust more than flat out (judging 430 to 550 ns a write at a million rows, against about 330), since each step starts with cold caches, as P4-bytes found for its apply.
- **Calls cost Rust little directly, more through the store** *(measured)*: sending a call up and judging the write that comes back adds 28 ns a record of all records at a million rows. But in all the Rust thread's time a record rises from 1,115 to 1,261 ns with calls, and the rate falls 12 %. Most of the rise is in the apply (632 to 694 ns), which lets the main thread's reads of the store in between its chunks *(the parts measured; the cause reasoned)*.
- **The network's part is not the kernel's** *(reasoned)*. Making the writes costs 131 to 160 ns a record at a million rows on the same thread. A real server decodes writes on its link threads. Without it, form B-R's thread would take about 983 ns a record, near 1,020,000 records a second *(arithmetic, not run)*.

## 6. Two ways not asked

Two changes, each measured at a million rows with P4's reading. Neither is part of the readings above.

| At 1,000,000 rows | Records a second (median of 5) | p99 a batch | Cores of work, flat out |
|---|---:|---:|---|
| B-R, as read above | 896,088 | 0.156 ms | about 1.2 |
| **B-R with the apply on a second Rust thread** | **1,131,346** (1,057,112 to 1,208,953) | **0.154 ms** (0.158, 0.152, 0.154) | about 1.9 |
| B-R with calls, as read above | 792,229 | 0.245 ms | about 1.3 |
| **B-R with calls that bring their row up** | **1,007,531** (970,827 to 1,031,948) | **0.199 ms** (0.190, 0.208, 0.196) | about 1.2 |

All *(measured, provisional)*. [The runs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-rust-judge/results/extras.jsonl).

**The apply on a second thread.** The kernel's thread judges and commits, and hands each step's batches to a second thread, which applies them, lets the step's calls up and wakes the main thread. This is the shape P4-bytes measured with JavaScript judging; here nothing of judging is on the main thread.

- **The rate rises 26 %** *(measured)*. The second thread now sets it: busy 99 % of the time, 823 to 943 ns a record. The kernel's thread is busy 70 to 77 %.
- **Judging costs more beside a second thread**: 473 ns a record, against 329 with one thread *(measured)*. Both threads touch the same rows' memory, the judge to find a row and the apply to change it *(reasoned)*.
- **The main thread's batch does not change** *(measured)*: 0.063 to 0.067 ms at the median, as with one thread; it does the same work.
- **It costs a core** *(arithmetic on the measured shares)*: about 1.9 cores of work flat out (the second thread, three quarters of the kernel's thread, a fifth of the main thread; the spinning waits of section 5 come on top). Paced at 50,000 writes a second, each Rust thread is busy under 4 % of the time.
- The first runs woke the main thread from the kernel's thread, before the second thread had applied the step, so most wakes found nothing. The wake was moved to the second thread and the runs taken again; the kept runs are those *(checked: about 11,700 windows a run)*.

**Calls that bring their row up.** In form B-R the rows are Rust's, and Rust finds a call's row anyway when the call arrives. So, after the step is applied, Rust sends the row's bytes and version up with the call: the row as `data` will hold it once told of that step. The main thread makes the row from those bytes, runs the app's function on it, tests the caller's guard against that version, and hands the write down guarded by it. It reads nothing through `data`, so there is no crossing to read and no wait for the fold.

- **The batch falls to 0.199 ms at the 99th percentile, and the median from 0.11 to 0.09 ms** *(measured)*. The read was most of what calls added (section 3).
- **The rate rises 27 %, to 1,007,531** *(measured)*. The Rust thread's work a record falls from 1,261 to 991 ns. With no reads, the main thread no longer takes the store's lock beside it, so the Rust thread runs freer *(reasoned)*.
- **The order is unchanged**: Rust tests the write again at the log end *(checked: the lockstep model, with the row as applied at the end of its step, and the audit, at 500 and 10,000 rows)*.
- **The trade-off** *(reasoned)*: the app's function reads its row from what Rust handed up, not through `data`'s `get`. In form B-R it is the same row, made from the same bytes, and its version is the one the write is guarded by. An app function that reads other rows still reads them through `data`, and pays the 1.8 µs a read of section 3.

## 7. What it would mean for the design

All of this section is *(reasoned)*, from the runs above, the ledger ([ledger.json](../../spec/ledger.json)) and the decisions. Nothing here is designed further or built.

### The line between built-in checks and app checks

A **built-in check** is one fero makes the same way for every app: the `version` guard, `absent`, `present`, a lock token, `expired`, a resend found by its stream number, the slot's next sequence. An **app check** runs the app's code: a validation, schema or write rule, a method's handler. The probe moves only the first kind.

The test for which checks can move is what they read:

1. **A check that reads only per-row facts or per-stream tables can move, in either form.** Per-row facts are a row's version, whether it exists, its ttl or lease end, and the lock fence. Per-stream tables are the high marks and kept answers. Rust can keep all of these at the log end without holding any row. That is the probe's form A-R: Rust holds a table from key to id with each row's version, 37 bytes a row as built *(counted by the addon, less the copy only a planted mistake reads)*.
2. **A check that reads a row's value can move only where Rust holds the value**, that is in form B-R. These are the `equals` guard, field guards, ops such as an add (they compute the new value from the old), the shape rule (it walks a field write's path in the row), room writes, and the merge into fields. In form A-R they stay in JavaScript, so a write that uses one goes up, as a method call does here.
3. **App code never moves.** BUILD 4.1's "it never runs user code" stands in every form.

So in form A-R, Rust can take only writes whose every check is in group 1. Even a plain field write `row.a.b = x` needs the shape rule (group 2): does `row.a` exist and is it an object? Only a whole row, or a field one step below the row, can be judged with per-row facts alone (with one more fact per row: is it an object). In form B-R everything but app code can move.

### Which ledger rules move from L2 TypeScript to Rust

Counted from the ledger, by the test above. 99 rules are in L2; 48 of them in slice 1 *(counted)*.

- **Can move in either form: 36 rules, 25 of them in slice 1.** The conditions and their refusal (`judged-writes.1`, all but `equals`; `.3`, `.4`, `.5`); resends by stream number (`stream-numbers.4` to `.9`); sessions that lapse (`client-sessions.5`, `.7`, `.9`); fences (`fence-tokens.1`, `.2`); the slot's next sequence (`slot-sequence.1`); writer time, ttl and leases (`writer-time.2` to `.6`); once names on writes (`caller-keys.9`, `.10`); marks (`srchi-marks.6`, `.10`, `.12`); session-bound rows (`presence-rows.5`); and most of `writer-judging` (`.1`, `.2`, `.3`, `.5`, `.6`, `.7`, `.9`, `.10`), with `judging-state.1`.
- **Can move only in form B-R: 8 rules.** `judged-writes.2` (ops), `field-guards.1`, `shape-rule.1`, `.2`, `room-write.1`, `.2`, `field-records.1`, `writer-judging.8`. None is in slice 1.
- **Stay in JavaScript: 4 rules.** `leader-code.1`, `.2` (rules that run app code), `call-path.1` and `access-rules.1` (they read what the app declares; the second could follow the door into Rust in slice 7).
- **The other 51 L2 rules are not checks a leader makes on a write**: the fold (`fold-all`, `fold-version`), what a row's version is, what a client or a writer sends, what a slot move carries, and how a once name runs its handler *(counted)*. They do not move with the judge. Those that carry the judge's tables in a slot move (`slot-sequence.2`, `stream-numbers.10`, `.11`, `writer-time.7`, `caller-keys.11`) would carry them from Rust *(reasoned)*.

Two of the rules that move change their words, not only their language:

- **`writer-judging.9`** says judging runs on the main thread and the kernel hands each write up. It turns around: the kernel judges each write whose checks are built in, and hands up only a write that needs app code.
- **`writer-judging.7`** fixes one order: repeats, the shape rule, app rules, conditions, ops. With two judges the order is kept by sending a write with any app rule up whole: JavaScript runs the app rules, and Rust then tests the conditions again at the log end, as the probe does with the `version` guard. A write with no app rule never goes up. The order holds; the place where each step runs depends on the write.

The ledger's budget counts rules per layer, not per language (V5-25), so the counts do not move. The kernel crate grows by the code of these rules, and the simulator runs them (below).

### Two judges that must agree

The probe has two places that test a guard, and they cannot disagree in a way that matters:

- **Rust is the one judge of conditions.** Every write's guard is tested on the kernel's one thread, at the log end, in one order: the writes JavaScript made first, then the network's, each step. A write JavaScript made carries the version of the row its app function read, so Rust tests that read too. Whichever of two writes on one row Rust tests first passes; the other names a version that is gone and is refused. *(checked: the model, the audit and the planted mistakes, above.)*
- **JavaScript tests the same guard early, on the rows `data` holds,** once the fold has reached what was committed when the call came. It can only refuse a write Rust would refuse too: versions only rise, and a caller hears a version only once it has committed. So its test is a shortcut, not a second authority. It could be dropped, leaving Rust as the only judge of conditions; the probe keeps it to refuse early.
- **The cost of this order is a wait, or a refusal, for app-judged writes on busy rows.** App code reads the committed rows, not the judged tail, so `leader-code.2` ("rules run on the log-end state") turns into "rules run on the committed state, and the write is guarded by the version they read". A method call on a row with a write still in flight waits for that write to commit and fold, or is refused `conflict` and tried again. In the probe a commit is instant, so the wait is at most one fold. With Raft a commit takes a round trip, so the wait is at least that.
- **On a hot row, an app-judged write can starve.** Plain writes go straight through Rust and never wait; a call must read, run, and come back down, and by then the row may have moved again. In the threaded audit at 500 rows flat out (a stress, not a load anyone runs), Rust took the writes of 36 of 101,865 calls in form A-R and of 30,923 in form B-R; the rest were refused in JavaScript or in Rust *(counted)*. In the rate runs of form B-R with calls the shares refused were a few percent at 10,000 rows and 0.03 % at a million (section 2). Form A-R, whose fold lags further behind Rust, refused 46 % of the calls in the audit at 10,000 rows, against 10 % in form B-R *(counted; in the audit the main thread also keeps a plain copy of every row, so its fold lags more than in a rate run)*. The design would need a rule for it: for example, a call refused for a row that moved is tried again at once, ahead of new plain writes to that row, or Rust holds the row's plain writes while a call on it is up.

### The watchdog of V5-20 item 14

V5-20 item 14 keeps judging on the main thread, with a watchdog that hands a group's leadership to a peer when the main thread stops answering. With built-in checks in Rust:

- **Plain writes keep going through a main-thread stall.** Rust keeps judging, committing and answering them. F-14 (keep writes going through a 5 s stall) is then met with no hand-over for these writes.
- **What stalls is the fold, and every write that needs app code.** The committed batches pile up for JavaScript, about 23 MB a second at 500,000 records a second *(arithmetic: about 46 bytes a record, as P4 measured its records)*, and the process's own reads go stale. Method calls wait.
- **So the watchdog's question changes** from "is main answering?" to "is main needed and not answering?": hand over when app-judged writes wait too long, or when the fold falls too far behind. A leader whose main thread has died keeps taking plain writes it cannot fold; its followers fold them, so nothing is lost, but its own readers are behind. `watchdog.1` to `.4` would be written again around that.

### Simulation and replay

- **Built-in judging joins the kernel crate**, which has no I/O and runs natively in the simulator with no Node (P2: 413 ns an event native). The judge's rules then run in the fast loop of TEST-01, over thousands of seeds, with the monitors (F-02, every acknowledged write applied once; F-04).
- **App-judged writes still need the WASM build with JavaScript hooks** (TEST-09), as today.
- **Replaying an app-judged write needs one more fact: where the fold stood when its app code ran.** Its result depends on the rows `data` held then. The probe's model had to follow exactly that (when each call came, when the fold caught up, when its write reached Rust) to replay the run. The recorder's tape (SHAPES 10.4) would record it.
- **The crossing gets simpler.** SHAPES 10.3 already has an item kind for "an ask to judge"; it carries only asks that need app code. "Hand in" carries only the writes app code made. A built-in write never crosses. SHAPES 10.2 has JavaScript stamp the slot's next sequence and writer time on each judged write; Rust would stamp both, as the probe stamps the sequence.

### The past decisions it touches

- **BUILD 4.1** ("it never judges a write") and SYSTEM.md's line ("Rust never builds a row, judges a write or runs app code", V5-23 item 1) would read: Rust judges built-in checks; it never runs app code; in form A-R it never builds a row.
- **V5-20 item 14** (judging stays on the main thread, with a watchdog) splits in two: built-in judging in the kernel, app judging on the main thread, and a watchdog with a new question (above). V5-20's rejected list turned down "judging on the kernel worker (and with it E-63's questions on a worker copy of the rows)". That was JavaScript judging on a worker with a copy of the rows; Rust judging built-in checks needs no copy of the rows in form A-R, so E-63's questions do not come back.
- **V5-14** rejected "Rust for data" (rows stay JavaScript objects, user functions JavaScript) and made `data` 5.0.0 TypeScript (pick 6). Form A-R keeps both. Form B-R does not: its rows are Rust's.
- **V5-21** keeps rows in `data` as objects (item 1). Form A-R keeps it, but Rust then holds a second table of every key, with each row's version and facts, beside `data`'s own key index; it needs V5-21 item 2's cure for growth stalls too. Form B-R reopens V5-21, as P4-bytes said.
- **V5-23 item 1** draws the line at A: L2 stays JavaScript. Part of L2 crosses the line in either form. Item 2's option B (rows as bytes in Rust) is weighed "only on a numbered experiment": this page adds to that evidence, with the judge in Rust beside it.
- **Card 0004** (P4 was killed) gets a fourth way: move the built-in checks into Rust, with rows as objects (A-R) or as bytes (B-R). Its numbers are in the table at the top.
- **P4's batch line and PERF-08's split** (BUILD 3.3, and its list of numbers slice 0 must set). The line gave the main thread 0.3 ms of PERF-08's 0.5 ms, leaving 0.2 ms for the Rust side, as a guess. Form B-R meets the main thread's part by moving judging into the Rust side's part. Paced at a million rows, judging a batch of 256 took 0.11 to 0.14 ms on the Rust thread on average *(arithmetic on 430 to 550 ns a write, measured)*, and it sits in each write's wait, before the commit. The apply comes after the commit, so it is not in a write's wait *(reasoned)*. The commit here is a stand-in, so what is left of the 0.2 ms for a real commit is not known. When the owner sets the split from P7's floors, judging belongs on the Rust side of it.

## How it was measured

- **The same box, Node and `data` as P4** *(checked by reading the run files)*: the cloud box with 4 cores and 15 GB, Node 22.23.5, `data` 4 at `63fea66`.
- **P4's reading, the same for every form.** Each run is its own Node process, under a lock that keeps other timed or heavy work off the box. The forms and sizes took turns: round 1 of all three forms at both sizes, then round 2, and so on. The load average at the start of each timed run was 0.01 to 2.27 *(counted from the run files)*.
- **Records a second**: the kernel thread runs flat out (it waits only when 16 committed batches wait for JavaScript); the main thread takes and folds, yielding to the event loop every 64 takes, as P4's loop does; 2 s of warm-up, then 10 s counted; records folded (A-R) or told to `data` (B-R) over the wall time of the 10 s. The median of five runs.
- **Main-thread time per batch**: the kernel thread makes 256 writes every 5.12 ms for 60 s (11,719 steps), judges and commits them, and wakes the main thread after each step. A batch's window is the wake's work on the main thread: the take crossing, the fold or telling `data`, and with calls, running them and the hand-in crossing. A pause inside a window is part of that batch. A wake that finds nothing (an earlier wake took its step) is not a window. The 99th percentile over every window of three runs, read from buckets of 0.5 µs as P4's verdict script reads it.
- **What is not in the window**: the wake itself (Node's dispatch of the call from the kernel thread) and anything Rust does. P4's window had no wake, since its main thread paced itself; its timer's dispatch was outside its windows in the same way.
- **The wake costs the main thread about 23 µs** *(measured by a second reader, by the event loop's own clock, provisional)*. With a wake that does nothing, the event loop was busy 23.2 and 23.5 µs a wake; the function itself took under 1 µs. In the paced runs of form B-R and with calls, the loop was busy 24 to 25 µs a wake outside the windows and the garbage collection. Added to every window, the 99th percentile at a million rows would be about 0.18 ms in form B-R and 0.27 ms with calls *(arithmetic)*: still under the line, with calls by little.
- **The timed code** is this folder's code before the two ways of section 6 were added. Adding them added branches that forms A-R, B-R and B-R with calls do not take, a counter, and a fix to a count in the check *(checked by reading the difference)*. With the final build, one more rate run and one more paced run of each form at a million rows gave: form A-R 598,709 records a second and 0.648 ms; form B-R 940,523 and 0.154 ms; with calls 861,712 and 0.273 ms *(measured, provisional; not part of the reading; [kept apart](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-rust-judge/results/rerun.jsonl))*. Every verdict stands. The last change after them, the second thread's wake, is used only by the way of section 6 that has a second thread; forms B-R and B-R with calls were checked again after it *(checked)*.
- **A second reader ran it again** *(measured, provisional; not part of the reading; not kept)*. From a fresh copy of the final code: the 17 tests pass, the lints and the format check are clean, and `run.sh check` ends with 9 of 9 planted mistakes seen *(checked)*. One rate run and one paced run of each form at a million rows, in turn, under the same lock: form A-R 754,326 records a second and 0.675 ms; form B-R 1,021,204 and 0.156 ms; with calls 964,786 and 0.218 ms. Every verdict stands. The rates are 14 to 30 % above the reading's medians: the box was that much faster an hour later.
- **Every write changes its row, and the keys are spread evenly** *(checked by the second reader, on P4's writers as the feeder makes them)*. Over 1,000 and 11,719 steps at a million rows and 2,000 at ten thousand, with and without calls, not one network write taken left its row as it was; a call's write adds 1 to 256 to `n`, so it changes its row too *(reasoned)*. Writes and records a row fit a uniform spread: a chi-square of 0.96 to 1.00 a degree of freedom.
- **One ask in ten is a call** *(counted)*: 299,263 of 3,000,064 asks in each paced run at a million rows (10.0 %), and 10.0 % in every rate run. Each call's function runs in JavaScript, so about one record in ten was judged there first.
- **The parts** ([rj.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-rust-judge/rj.mjs) `parts` and `flat`): the same paced run, 20 s, with marks at each part of every window; and flat out, 5 s after 2 s of warm-up, in nanoseconds a record. Not part of the reading: the timers add a little to each part.
- **Memory** (`memory`): after setup and 3 s flat out, the process's heap and size after full collections, and the bytes Rust holds for its tables and rows.

## What is not checked, and what is left open

- **The time bars.** Provisional (V5-41). The quiet machine must time them again.
- **One built-in check only.** The probe judges the `version` guard. `absent`, `present`, a lock token, `expired` and resends by stream number read the same kind of per-row and per-stream facts *(reasoned)*, but none was built.
- **The commit is instant.** With Raft, a commit takes a round trip. Rust's log-end table already carries the tail judged and not committed, so the judge does not change; but calls on rows with a write in flight would wait longer, or be refused more (section 7).
- **The stand-in network shares the kernel's thread.** Making the writes costs about 130 to 160 ns a record at a million rows; a real server would decode them on link threads. In form B-R the kernel thread sets the rate, so the rate shown is low by about that share *(reasoned)*.
- **A window that held two steps counts once** (section 2), and the wake is outside the window.
- **Form A-R's Rust table is one hash table** sized for its rows before the run. It never grows in a run and no row is added or removed, so its growth stalls (p4-ids found 38 ms at 524,289 ids for a `Map`) are not seen.
- **Form B-R's store is `data` 4 with one store swapped from outside**, as in P4-bytes, with the same limits: change records live only inside their commit and name the whole row; a made row is not frozen. No view or reader is served, so in form B-R no changed row is ever made on the main thread. A view would make each changed row it reads from bytes, and pay for it, as P4-bytes measured; in form A-R the fold makes every row anyway *(reasoned)*.
- **The app's function is one small function**: read the row, add to a field. A real handler may read several rows, each a read like this one.
- **As in P4**: one row shape and one key shape, keys spread evenly, no views, Node 22 on Linux in a virtual machine.

## How to run it again

From the repo root. It needs Rust with the pinned toolchain, Node 22.18 or later, and a checkout of `data` at `63fea66`.

    sh probes/p4-rust-judge/run.sh build                            # the addon and its 17 tests
    DATA_DIR=<data> sh probes/p4-rust-judge/run.sh check            # lockstep and threaded checks; 9 planted mistakes seen; ends `ok p4-rust-judge check`
    DATA_DIR=<data> sh probes/p4-rust-judge/run.sh lines            # P4's two lines in each form, about 30 minutes
    sh probes/p4-rust-judge/run.sh judge                            # the readings, from results/timing.jsonl
    DATA_DIR=<data> sh probes/p4-rust-judge/run.sh measures         # where the time goes, and memory, about 15 minutes
    DATA_DIR=<data> sh probes/p4-rust-judge/run.sh extras           # the two ways not asked, about 10 minutes
    node probes/p4-rust-judge/summary.mjs                           # the tables, from the kept runs

`WORK=<scratch dir>` puts the builds elsewhere. On a shared machine `HEAVY=<a lock wrapper>` and `TIMING=<a lock wrapper>` wrap the builds and checks, and each timed run. The kept files: [the runs of P4's lines](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-rust-judge/results/timing.jsonl), [the readings](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-rust-judge/results/verdict.txt), [the measures](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-rust-judge/results/measures.jsonl), [the two ways not asked](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-rust-judge/results/extras.jsonl), [the check](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-rust-judge/results/check.txt).

## The size

Code lines, with blank lines and comments left out *(counted)*.

| Part | Code lines |
|---|---:|
| The judge, the table from key to id, reading the asks (Rust) | 276 |
| The stand-in network: P4's writers' writes, and the calls (Rust) | 124 |
| The kernel's step, its thread, the second thread and the state they share (Rust) | 380 |
| The boundary with Node and the wake (Rust, Node's C interface by hand) | 683 |
| The rows as bytes, the fold in Rust, the notices and the shadow (Rust; P4-bytes's, with each row's version kept for reads) | 629 |
| Values (Rust; P4-bytes's, unchanged) | 138 |
| The stand-in for the commit (Rust; P4-bytes's, without its feeder) | 109 |
| The addon's tests | 325 |
| The backing seam (P4-bytes's, with the version on each read) | 260 |
| The bytes: the encoder and the lean decoder (P4's, unchanged) | 267 |
| The main thread in each form, and the calls | 237 |
| The setup and the command line | 92 |
| P4's two lines, the parts and memory | 285 |
| The check, its model and the audit | 319 |
| The verdict script, the summary and the run script | 283 |

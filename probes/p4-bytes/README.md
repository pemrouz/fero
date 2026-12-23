# P4-bytes: rows held as bytes in Rust (READY 3.6)

**Finished; this page is its record.** Its code and raw runs left the tree: they are in git [at 06104b4d](https://github.com/pemrouz/fero/tree/06104b4d/probes/p4-bytes).

Probe P4 was killed on the cloud box: at a million rows one thread judged, crossed and folded 310,602 records a second against a line of 500,000, and took 1.46 ms a batch at the 99th percentile against a line of 0.3 ms ([P4](../README.md#p4-judge-cross-and-fold-on-one-thread)). Its fallback, written before it ran, is READY 3.6's numbered experiment on rows held as bytes, then a card to the owner, since it could reopen V5-21. This is that experiment. It does not change P4's reading or its verdict. It reports its own numbers against P4's same two lines, measured the same way, so the two can be set side by side.

**Words.** A **row as bytes** is a row kept by Rust as its key, its version and its value in bytes (SHAPES section 4), not as a JavaScript object. A **crossing** is one call from JavaScript into Rust. The **fold** is applying committed records to the rows. **Judging** is the leader's `version` guard (`judged-writes.1`): a write names the row version it last saw, and is refused if the row has moved on. **Telling data** is giving `data` the keys that changed, so its views and its readers stay right.

**Marks.** *(measured)* a run here gave the number; *(counted)* counted from files or runs; *(checked)* compared or proven by a run or a test; *(reasoned)* argued, not run. **Every time on this page is provisional.** It was taken on a shared cloud box with 4 cores, not on the quiet machine (V5-41). Timed runs took the box alone, one at a time.

## The result

**In this form, P4's rate line passes and its batch line fails, at a million rows** *(measured, provisional)*. [The verdict](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-bytes/results/verdict.txt) is printed by [judge.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-bytes/judge.mjs), which reads the runs exactly as P4's script does.

| At 1,000,000 rows | P4 (rows as `data`'s objects) | This form (rows as bytes in Rust) | The line |
|---|---:|---:|---|
| Records a second, flat out: the median of five 10 s runs | 310,602 | **784,649** (749,695 to 843,378) | 500,000 or more passes |
| Main-thread time per batch at 50,000 writes a second: the 99th percentile over every batch of three 60 s runs | 1.46 ms | **0.81 ms** (35,157 batches; the runs alone 0.71, 0.98, 0.54) | 0.3 ms or less passes |

At 10,000 rows, which do not decide: **1,354,057** records a second (1,296,402 to 1,477,967) against P4's 812,773, and **0.48 ms** a batch at the 99th percentile against P4's 0.82 *(measured, provisional)*.

- **The rate line passes with room** *(arithmetic on the table)*: 57 % over the line, and 2.5 times P4. Flat out, the main thread's work per record at a million rows falls from P4's 2,510 ns to 1,175, since the fold has left it *(measured, each part timed; not the reading)*. The fold now runs on a second core: in the rate runs at a million rows the apply thread was busy 67 % to 71 % of the time (its ns a record times the rate), where P4 used one thread *(arithmetic on the runs)*. Garbage collection took 0.20 to 0.23 s of each 10 s run, against 1.90 to 1.98 s in P4 *(measured)*.
- **The batch line fails, and not narrowly** *(arithmetic on the runs)*: the 99th percentile is 2.7 times the line. The median batch is at the line already (0.27 to 0.31 ms by run), and 43 % to 52 % of the batches took 0.3 ms or more *(counted from the kept runs)*. No pause fell inside a batch *(measured)*.
- **What fails it is the judge and the versions, not the fold** *(measured, paced as in the reading, each part timed)*. At a million rows the main thread spends, per batch on average: judging 0.15 ms, the versions crossing 0.10 ms, telling `data` 0.07 ms, the hand-in 0.03 ms, the take 0.005 ms. Judging is P4's own code (the guard, the overlay and P4's encoder). Even with nothing to tell `data`, the judge and the versions alone average 0.25 ms a batch, so a 99th percentile under 0.3 ms is out of reach in this form *(reasoned from the measured parts)*. That run's batches were a little slower than the reading's (median 0.36 ms, against 0.27 to 0.31); scaled to the reading, the two still take about 0.2 ms of the mean batch *(arithmetic)*.
- **The other measures READY 3.6 asks for**, in short *(measured, provisional)*: a first read by key costs 3 to 6 times `data`'s read of its own object row (1.9 µs against 0.66 at a million rows); a read of a row already made is quick (0.21 µs; 0.09 at 10,000 rows, under P-01's 100 ns); a served view with an app function costs more per changed row on bytes than on objects, since each changed row must be made from bytes; a copy with no JavaScript in the path applies 500,000 records a second on under a quarter of one core at a million rows, and with `data` told of every change (no view) the main thread is 11 % busy, where P4's fold could not keep up; memory falls from 204 to 143 bytes a row at a million rows (244 with the versions `Map` P4 kept).
- **For V5-21** *(reasoned from the measured numbers; not a decision)*: holding rows as bytes in Rust takes the fold off the main thread, which is what the rate line needed. It does not pass the batch line alone, and reads and views pay for it. The card to the owner, which P4's fallback names, is not written here.

## What was built

The code is in this folder. Nothing outside it changed.

- **An addon in Rust** ([src/](https://github.com/pemrouz/fero/tree/06104b4d/probes/p4-bytes/src)): a small crate of its own, not in the workspace and not a kernel crate. It talks to Node through Node's C interface, declared by hand, with no outside crates, as P4's does ([src/lib.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-bytes/src/lib.rs)).
  - **The rows** ([src/store.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-bytes/src/store.rs)). Each row is its key, its version and its value (SHAPES 4), the way V5-21 item 1 names a row in a snapshot. A small hash table finds a row's slot from its key. The slot keeps the key's first 16 bytes, so finding a short key does not read the row's buffer.
  - **The fold, in Rust.** It applies committed records (SHAPES 5.2, in batches as 5.3) to the rows: a whole row, one field (it edits the object's bytes in place when the size does not change), a remove. It keeps `data`'s rules where they show: a field write to a row that is not there is refused alone; a plain value set to itself changes nothing `data` can see, though the version moves; a whole row always counts as a change, since `data` compares objects by identity. Each record's version becomes the row's version.
  - **Notices.** Each applied record leaves a notice for JavaScript: the key, the new version, the new bytes, and, the first time the row changes since `data` was last told, the bytes it had before. Those bytes are `data`'s `prev`.
  - **The shadow.** When a thread applies ahead of what `data` was told, a read must still see what `data` knows. A row changed since the last `take` is read from the bytes kept in its notice. The judge alone reads the newest version.
  - **Two ways to apply.** On the main thread, inside the `take` crossing; or on a thread of the addon's own, which stands where the kernel's thread will stand. The second is the form P4's lines are read in. The apply thread applies a batch in chunks of 8 records under a lock and lets the main thread's reads in between chunks. `take` hands up nothing, rather than wait, while a batch is part applied; the next `take` gets it.
  - **The stand-in for the kernel is P4's**: judged records commit at once, in batches of up to 256, as the same bytes ([src/kernel.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-bytes/src/kernel.rs)). No disk, no network, no Raft.
  - **A feeder** for the copy measures: a thread that stands for a leader elsewhere. It makes committed batches of 256 at a set rate, on keys spread evenly, with P4's writers' mix and values, so every record changes its row.
- **The backing seam** ([backing.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-bytes/backing.mjs)). `data` 4 keeps a source's rows in one store, and its `SourceNode` reads and writes rows only through that store's methods (`kernel/store.ts`, `kernel/node.ts`) *(checked: read)*. V5-21 item 3 puts a compact store there, as a second backing behind `data`'s own, so every operator still runs. `data` 4 has no switch for it. So the probe gives one `SourceNode` a `BytesStore` in place of its store: the same methods, with the rows in the addon. `data`'s files are not changed. `data` 4's `SourceBacking` and `mount()` were read and not used: `mount()` copies every row of a backing into a source of objects (`seam/index.ts`), so the rows would be held twice *(checked: read)*. The seam adds two things `data` 4 has no call for:
  - **`tell()`**: the addon applied the records itself, so `data` is told which rows changed, as one commit, with change records whose `row` and `prev` are made from the notice bytes only when an operator or a sink reads them. A second change to one row in one commit follows `data`'s own rules.
  - **A cache of made rows** (COMPACT's O1): a row read by key is made from bytes once and kept until it changes.
- **The leader in this form** ([bytes.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-bytes/bytes.mjs)). Per batch, on the main thread:
  1. **Take, and tell data**: one crossing gives the notices of what the apply thread applied since the last batch; `data` is told, as one commit.
  2. **The versions**: one crossing with the batch's 256 keys; Rust looks each up and fills an array with its version. It first brings all 256 index entries into the cache, then all 256 rows, so the misses overlap.
  3. **Judge**: each write's version against the overlay, else against Rust's; a write that passes takes its slot's next sequence and is encoded into the hand-in buffer with P4's own encoder.
  4. **Hand in**: one crossing; the stand-in commits and sends the batch to the apply thread.

  The form was tuned on short runs before the timed ones *(measured on short runs, not kept)*. At first the apply thread held its lock for a whole batch and `take` waited for it; flat out, the main thread then spent much of its time waiting for that lock. Chunks of 8, a `take` that does not wait, and lookups that bring all 256 rows into the cache together cut the main thread's time a batch at a million rows by about a third when paced, and by more flat out.

  **Where the versions live.** With the rows, in Rust: 8 bytes in each row's slot. JavaScript keeps only an **overlay**: the newest version of each row judged since Rust last caught up. When the versions crossing finds that Rust has applied every batch handed in, the overlay is cleared. Nothing else of the rows is kept in JavaScript, not even the keys (the stand-in writers, which stand for the app, keep their own). The side measure with the versions in a JavaScript `Map`, as P4 kept them, is below.

## The numbers

### P4's two lines, run by run

| | 10,000 rows | 1,000,000 rows |
|---|---|---|
| Records a second, the five runs | 1,296,402; 1,300,076; 1,354,057; 1,368,721; 1,477,967 | 749,695; 754,358; 784,649; 786,318; 843,378 |
| Batch time, median, by run | 0.24, 0.22, 0.22 ms | 0.27, 0.31, 0.29 ms |
| Batch time, 99th percentile, by run | 0.48, 0.51, 0.48 ms | 0.71, 0.98, 0.54 ms |
| Batches at 0.3 ms or more, by run, of 11,719 | 1,355; 1,439; 1,018 | 5,033; 6,096; 5,694 |
| The longest pause, between batches | 2.2 to 3.5 ms | 31 to 34 ms (a full collection; 8 to 12 a run) |
| The process's memory in the rate runs | 14 to 26 MB of heap, 168 to 196 MB in all | 56 to 189 MB of heap, 423 to 491 MB in all |

*(measured, provisional; counted from [the runs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-bytes/results/timing.jsonl))*. The load average at the start of the runs was 0.12 to 2.07. In the rate runs at a million rows the hand-in waited for the apply thread 0 to 32 times a run (it waits when more than 16 batches are not yet applied) *(counted)*. P4's processes held 409 to 553 MB of heap and 807 to 924 MB in all at a million rows. Here most of the heap is the stand-in writers', which keep every key as a string *(reasoned: with no writers, the rows as bytes add no heap, below)*.

### What the main thread does per batch

Per batch it makes **three crossings** (take, versions, hand-in), where P4 made two. Per record it reads one notice, makes the key as a string, and makes one change record for `data` and one entry in its list of changes. Per write it makes one overlay lookup, one compare, one slot hash and encodes one record. It makes no row object unless something reads it, and writes nothing into `data`'s store.

| ms a batch, paced as in the reading, the mean *(measured, provisional; one 20 s run each, each part timed; not the reading)* | 10,000 rows | 1,000,000 rows |
|---|---:|---:|
| Take: one crossing for the notices | 0.005 | 0.005 |
| Tell `data`: one commit | 0.067 | 0.073 |
| The versions: one crossing, 256 lookups in Rust | 0.051 | 0.100 |
| Judge: the guard, the overlay, P4's encoder | 0.122 | 0.154 |
| Hand in: one crossing, commit, send to the apply thread | 0.027 | 0.028 |
| **The batch** (median / 99th percentile in these runs) | 0.27 / 0.55 | 0.36 / 0.80 |

Flat out, the same parts cost, in ns a record *(measured, one 5 s run each; not the reading)*:

| ns a record, flat out | 10,000 rows | 1,000,000 rows |
|---|---:|---:|
| The stand-in writers (not on the batch's clock in the paced runs) | 25 | 89 |
| Take | 9 | 12 |
| Tell `data` | 167 | 195 |
| The versions crossing | 119 | 374 |
| Judge | 314 | 467 |
| ... of it, encoding the record alone, timed apart | 130 | 367 |
| Hand in | 48 | 40 |
| **The main thread in all** | **682** | **1,175** |
| The apply thread, on its own core | 416 | 848 |

Flat out at a million rows the versions crossing costs more than paced, because the apply thread is writing the same rows from another core at the same time *(reasoned)*. Encoding timed apart at a million rows also pays for the first touch of each key, which the judge does not (the versions crossing touched it first) *(reasoned)*.

### Where the versions live, and what that costs

The judge reads each write's row version **from Rust, where the rows are**: 8 bytes in each row's slot, one crossing a batch, 256 lookups. That costs 0.05 ms a batch paced at 10,000 rows and 0.10 ms at a million *(measured, above)*. JavaScript keeps only the overlay, cleared each time Rust has caught up. When paced, Rust has caught up by the next batch, so the overlay holds about one batch's writes *(reasoned from the code)*.

The other place tried: **a `Map` in JavaScript, as P4 kept them** *(measured, flat out, one run each)*. The lookup is cheaper (34 against 119 ns a record at 10,000 rows, 267 against 374 at a million), but every applied record must then set the `Map` too, so telling `data` costs more (260 against 167 ns; 855 against 195 at a million). In all the main thread costs 623 against 682 ns a record at 10,000 rows, and **1,756 against 1,175 at a million**. The `Map` also costs memory: 40 bytes of the process a row, 30 of heap, at a million rows (the objects rows with and without it, below) *(measured)*.

**The apply on the main thread instead**, inside the take crossing *(measured, one run each; not the reading)*: flat out the main thread costs 651 ns a record at 10,000 rows and 1,584 at a million (the take, which applies, 180 and 554). Paced, a batch takes 0.34 ms at the median and 0.71 at the 99th percentile at 10,000 rows, and **0.50 and 1.26 at a million**.

### A read by key

Through `data`'s source (its kernel `get`), in a random order: at 10,000 rows every row, 20 passes; at a million rows 200,000 rows, one pass. Each pass reads every row once first and then again in another order *(measured, provisional; median of three runs, range; 200,000 reads a run)*.

| ns a read | 10,000 rows | 1,000,000 rows |
|---|---:|---:|
| **First read**: one crossing, a row made from bytes, then kept in the cache | 747 (729 to 1,172) | 1,922 (1,918 to 2,111) |
| **Cached read**: the row made before | 90 (90 to 135) | 212 (181 to 215) |
| A row made each time (no cache) | 627 (602 to 931) | 1,222 (1,135 to 1,350) |
| A key that is not there: the crossing and the lookup, nothing made | 134 (132 to 205) | 265 (250 to 266) |
| `data`'s own object row, first read | 119 (97 to 158) | 659 (640 to 879) |
| `data`'s own object row, read again | 48 (45 to 76) | 359 (325 to 474) |

- The crossing with its lookup is about a fifth of a made read; making the row from bytes is most of the rest *(arithmetic on the table)*. A first read also pays to put the row in the cache: about 120 ns at 10,000 rows, 700 at a million, where the cache's `Map` grows to 200,000 rows.
- A cached read at 10,000 rows is under P-01's 100 ns. A first read is not, as E-66 found for a made row.
- At a million rows a cached read is quicker than `data`'s own read. The cache holds only the 200,000 rows read, so its table is smaller than `data`'s table of a million keys *(reasoned)*. The cache has no bound (see what is not checked).

### A served view with an app function

The view is `map(row => row.n).sum()`: a running sum of the app's function over every row, in `data`'s own operators, on the copy's rows. It is fed the changed rows of each commit. On bytes, each changed row is made from bytes when the view's `map` reads it *(checked: the view equals a fresh sum over every row at the end of each run)*. From the copy runs below, the view's own cost on the main thread per changed row *(arithmetic on measured runs, one each)*:

| ns a changed row, the view alone | 10,000 rows | 1,000,000 rows |
|---|---:|---:|
| On bytes (bytes with the view, less bytes without it), at 50,000 a second | 1,283 | 2,179 |
| On `data`'s objects (the same, for objects) | 633 | 1,364 |

Building the view over a million rows took 1.2 to 1.3 s on bytes, which makes every row once, and 1.0 to 1.7 s on objects *(measured, two runs each; the setup with the view less the setup without it)*.

### A copy applying 50,000 and 500,000 records a second

A thread of the addon's stands for a leader elsewhere and makes committed batches of 256 at the rate. With no JavaScript, Rust applies them on that thread. With JavaScript, the main thread wakes every millisecond and takes what is ready: in this form, the notices (Rust applied the records), and `data` is told as one commit; in P4's form, the committed batches, decoded and folded through `data`'s lane into `data`'s objects with P4's own fold code, each row's version kept in a `Map`. The main thread's time per batch is a wake's time divided by the batches it held. A wake's time does not count a collection that falls between wakes; P4's form collects far more (0.6 to 4.1 s in 20 s at a million rows, against 0.03 to 0.11 s), so its share of the thread is, if anything, shown too low *(reasoned)*. One 20 s run each *(measured, provisional)*.

| 1,000,000 rows | At 50,000 a second | At 500,000 a second |
|---|---|---|
| **No JavaScript**: Rust applies | 601 ns a record; 3 % of a core; a batch 0.15 ms at the median, 0.30 at the 99th percentile | 452 ns a record; 23 % of a core; 0.11 / 0.25 ms |
| **Rust applies, `data` told** (no view): the main thread | 269 ns a record; 1.4 % busy; a batch 0.06 / 0.14 ms | 220 ns a record; 11 % busy; 0.06 / 0.10 ms |
| ... and the apply thread | 834 ns a record; 4 % of a core | 746 ns a record; 37 % of a core |
| **P4's form**: decode and fold into objects, the main thread | 3,244 ns a record; 16 % busy; 0.78 / 1.93 ms | **does not keep up**: 99 % busy, 4.7 million records behind after 20 s |
| **Rust applies, `data` told, the view**: the main thread | 2,449 ns a record; 12 % busy; 0.59 / 1.58 ms | **does not keep up**: 99 % busy, 2.3 million records behind |
| **P4's form with the view**: the main thread | 4,607 ns a record; 23 % busy; 1.16 / 2.32 ms | **does not keep up**: 98 % busy, 5.9 million records behind |

| 10,000 rows | At 50,000 a second | At 500,000 a second |
|---|---|---|
| **No JavaScript**: Rust applies | 349 ns a record; 1.8 % of a core | 253 ns a record; 13 % of a core |
| **Rust applies, `data` told**: the main thread | 277 ns a record; 1.4 % busy; 0.06 / 0.19 ms | 213 ns a record; 11 % busy; 0.05 / 0.14 ms |
| **P4's form**: the main thread | 1,911 ns a record; 9.6 % busy; 0.48 / 0.88 ms | 1,162 ns a record; 58 % busy; 0.30 / 0.44 ms |
| **Rust applies, `data` told, the view**: the main thread | 1,560 ns a record; 7.8 % busy; 0.39 / 0.84 ms | 925 ns a record; 46 % busy; 0.23 / 0.43 ms |
| **P4's form with the view**: the main thread | 2,544 ns a record; 13 % busy; 0.64 / 1.24 ms | 1,318 ns a record; 66 % busy; 0.29 / 0.51 ms |

- **Without a view, telling `data` is cheap**: 213 to 277 ns a record on the main thread at either size, against 1,162 to 3,731 for P4's fold *(measured)*. Garbage collection at a million rows and 500,000 a second: 0.11 s in 20 s, the longest 16 ms, against 4.1 s and 476 ms in P4's form *(measured)*.
- **Rust alone is quicker with nothing else around it**: 142 to 147 ns a record at 10,000 rows and 348 to 357 at a million, flat out, about 2.8 million records a second at a million rows *(measured, three passes)*. Passes two and three replay pass one's writes, so at a million rows most of their field writes set a value the row already holds; pass one alone, where every write changes its row, gave 146 and 348 ns *(measured)*, so this does not move the number. Paced, or beside a busy main thread, the same apply costs 452 to 889 ns a record at a million rows *(measured, above and in the rate runs)*: a paced thread starts each batch with cold caches, the rows' cache lines move between the two cores, and the two threads share a lock *(reasoned)*.
- **With a view, neither form keeps up at 500,000 a second at a million rows** on one main thread *(measured)*.

### Memory

After full collections, the process's growth with the rows held, one run each *(measured)*:

| 1,000,000 rows | The process (RSS) | Heap | Rust's own count |
|---|---:|---:|---:|
| Rows as bytes in Rust, behind `data`'s source | 143 B a row | 0 B | 128 B a row |
| ... with the view | 267 B a row | 83 B | 128 B |
| `data` 4's own object rows | 204 B a row | 154 B | — |
| ... with each row's version in a `Map`, as P4 kept it | 244 B a row | 184 B | — |
| ... with the view | 278 B a row | 221 B | — |

Rust's count is each row's slot (56 bytes: version, key length, the key's first 16 bytes, a buffer), the buffer with the key and value (39 bytes in a 48-byte allocation, before the allocator's own overhead), the index (16 bytes a row) and the shadow's two marks (8 bytes) *(counted from the code)*. At 10,000 rows the process's own size hides the rows; the heap gives 146 bytes a row for `data`'s objects and 191 with the versions `Map`, and Rust's count is 135 *(measured)*. The row here is small: three fields, about 39 bytes of key and value. The saving would grow with bigger rows *(reasoned)*.

## How it was checked

- **Rows equal `data`'s own rows and a plain model** *(checked)*. At 10,000 rows (512,000 writes) and at a million (256,000 writes), with Rust applying on its own thread and on the main thread, a second `data` 4 source of objects took the same records through `data`'s own lane, and a plain model took the same writes one at a time. At the end every row read through the byte store equals both, every version Rust holds equals the model's, and every count agrees: writes taken, writes refused, records handed in and applied, records told. A full pass through `data` (`each`) gives every row once, and `size` agrees. One write in 50 carried an older version on purpose; the guard refused every one.
- **`data` sees the same changes** *(checked)*. A sink on each source kept every commit's change records (the change, the key, the row and the row before, as JSON). Commit by commit, the byte store's equal those `data` 4's own source makes. A served view with an app function (`map(row => row.n).sum()`) on each source agrees with the other after every batch, and with the model at the end. Rows read early and kept in the cache are read again at the end: none is stale.
- **The overlay and the shadow are tested where they matter** *(checked)*. With the apply thread, the check holds the thread on every other batch, so half the batches are judged before the batch before them is applied: the overlay must carry those versions. Then, after the thread has applied and before `data` is told, it reads rows the thread changed: each must read as `data` was told.
- **`data`'s own writes through the byte store** *(checked)*. A field write, a whole row, a remove and an add through `data`'s lane on both sources give the same rows.
- **The check can fail** *(checked)*. Eight planted mistakes each make it fail: no overlay (both ways to apply); an overlay that forgets the batches Rust has not yet applied; a fold that loses every 97th field write (both ways); one change a commit not told to `data` (both ways); and reads that ignore the shadow.
- **The addon's own tests** *(checked)*: 14 tests of the values, the field edits, the fold, the refusals, the shadow, the batching, the index and the full pass. The lints and the format check are clean. Every `unsafe` block says why it is sound.
- **How it was timed** *(checked by reading the run files)*. Each run is its own Node process (22.23.5), under a lock that keeps other heavy work off the box. The two sizes take turns. The rate and paced code is P4's, with P4's cycle swapped for this form's. A batch's window runs from the start of the take to the end of the hand-in. Pauses were read from Node's performance hooks, as in P4. Each paced run keeps every batch's time in buckets of 0.5 µs, and [judge.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-bytes/judge.mjs), P4's script with its file names and last lines changed, reads the 99th percentile over all three runs at once, rounded up.
- **A second reader ran it again** *(measured, provisional; not kept)*. A fresh build of the source is the timed addon, byte for byte; its 14 tests pass, and the lints and the format check are clean *(checked)*. The check passed at both sizes, both ways to apply, and five of the planted mistakes each failed it *(checked)*. Two rate runs at a million rows gave 809,152 and 906,492 records a second: the rate line passes again. One paced run at a million rows gave 0.57 ms a batch at the 99th percentile (median 0.31 ms; 55 % of the batches at 0.3 ms or more; no pause inside a batch): the batch line fails again. One paced run at 10,000 rows gave 0.41 ms. The verdict script read the kept runs and printed the same verdict, byte for byte; a separate script got the same medians and the same 99th percentiles *(checked)*.

## What is not checked

- **The time bars.** Provisional (V5-41). The quiet machine must time them again.
- **This is `data` 4 with one store swapped from outside, not a second backing inside `data`.** A real one would sit inside `data`'s store and its change records. Its costs could differ either way *(reasoned)*. `data` 5 does not exist yet; its first storage piece splits the key index (V5-21 item 2), which this probe does not need, since the keys live in Rust.
- **Change records are made lazily and live only inside their commit.** Their `row` and `prev` are made from the notice bytes on first read; a read after the commit is refused, loudly. A real backing would have to keep or remake them for a sink that holds them.
- **A change record says "the whole row" (`path` is empty), not which field changed.** `data` 4's own lane names the field. No operator here uses it; some could save work with it *(reasoned)*.
- **A change record's row is not the row a later read gives** (`===` does not hold between them). V5-21 item 4 allows that on a compact source; code compares `version`.
- **The cache has no bound.** It keeps every row read until that row changes. Under steady reads of many rows it grows back toward `data`'s objects *(reasoned)*.
- **A made row is not frozen.** V5-21 item 4 wants a frozen value on a compact source. Freezing adds to each made row, so the first reads and the view on bytes would cost a little more than measured here *(reasoned)*. A reader that changes a cached row would also change what the next read gives.
- **A row changed and changed back inside one commit is told as a change.** `data` 4's own lane drops it when both writes set the same field (its rule against a phantom update). Here every change is a whole row, so it stays *(reasoned from `data` 4's code)*. It did not happen in the check, where every commit matched `data`'s own *(checked)*, and the writers' values almost never repeat *(reasoned)*.
- **No disk, no network, no Raft, no wake-up.** The apply thread stands where the kernel's thread will stand. It is woken by a channel; the real kernel wakes JavaScript once per round (E-03 priced that at 52 ns a record at batch 256).
- **One row shape and one key shape.** Three fields a row, text keys of up to 7 letters. A key path of one row and at most one field: deeper paths and number keys are refused. Floats that are `NaN` with different bits would count as a change where `data` sees none.
- **`data`'s own writes through the byte store** are one crossing each and are refused while committed batches are not yet told. They are for completeness, not speed.
- **Some long batches are not explained** *(counted from the kept runs)*. Seven batches of the 70,314 took 12.6 to 232 ms, with no pause reported inside: one at 10,000 rows, six at a million. P4 saw seven such batches too, of 11 to 60 ms. They are above the 99.9th percentile and do not move the reading *(reasoned)*.
- **The judge's encoder is P4's**, unchanged. Encoding is a large part of judging (130 of 314 ns a record at 10,000 rows, above); a faster encoder would help this form and P4's alike *(reasoned)*.
- **One view only**: a running sum. An ordered view, such as a top 10 by an app's comparison, reads rows from its parent at each comparison (COMPACT's map, row 4); on bytes each of those reads is a made row or a cached one. Not measured.
- **The copy, Rust-alone and memory numbers are one run each**, not medians.
- **Only Node 22, on Linux x86-64, in a virtual machine.**

## How to run it again

From the repo root. It needs Rust with the pinned toolchain, Node 22.18 or later, and a checkout of `data` at commit `63fea66`.

    sh probes/p4-bytes/run.sh build                             # the addon and its 14 tests
    DATA_DIR=<data checkout> sh probes/p4-bytes/run.sh check    # both sizes, both ways to apply; 8 planted mistakes seen; ends `ok p4-bytes check`
    DATA_DIR=<data checkout> sh probes/p4-bytes/run.sh lines    # P4's two lines in this form, about 10 minutes of runs
    sh probes/p4-bytes/run.sh judge                             # the verdict against P4's lines, from results/timing.jsonl
    DATA_DIR=<data checkout> sh probes/p4-bytes/run.sh measures # the other measures, about 15 minutes of runs
    node probes/p4-bytes/summary.mjs                            # the tables, from the kept runs

`WORK=<scratch dir>` puts the builds elsewhere. On a shared machine `HEAVY=<a lock wrapper>` and `TIMING=<a lock wrapper>` wrap the builds and checks, and each timed run. The kept files: [the runs of P4's lines](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-bytes/results/timing.jsonl), [the verdict](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-bytes/results/verdict.txt), [the other measures](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-bytes/results/measures.jsonl), [the check](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-bytes/results/check.txt). One mode of [bytes.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-bytes/bytes.mjs) runs one measure; its head says how.

## The size

Code lines, with blank lines and comments left out *(counted)*.

| Part | Code lines |
|---|---:|
| The rows, the fold in Rust, the notices and the shadow (Rust) | 592 |
| Values and the field edit (Rust) | 138 |
| The stand-in for the kernel and the feeder (Rust; the stand-in is P4's) | 181 |
| The boundary with Node, the apply thread and the feeder's thread (Rust, Node's C interface by hand) | 762 |
| The addon's tests | 254 |
| The backing seam: the byte store and telling `data` | 242 |
| The bytes: encoder and decoder (copied unchanged from P4) | 267 |
| The leader in this form | 133 |
| P4's two lines and the parts (rate and paced are P4's code) | 268 |
| The reads, the copy, Rust alone and memory | 241 |
| The check, its model and its decoder | 239 |
| Setup and the command line | 86 |
| The verdict script, the summary and the run script | 209 |

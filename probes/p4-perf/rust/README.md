# P4's path: the Rust side made faster

**Finished; this page is its record.** Its code and raw runs left the tree: they are in git [at 06104b4d](https://github.com/pemrouz/fero/tree/06104b4d/probes/p4-perf/rust).

V5-42 chose form B-R of [p4-rust-judge](../../p4-rust-judge/README.md): on servers, rows are held as bytes in Rust, Rust's kernel runs the built-in checks as writes arrive, and JavaScript judges only the writes that run app code. That page measured it at a million rows: 896,088 records a second and 0.156 ms a batch at the 99th percentile, against P4's lines of 500,000 and 0.3 ms. Its one Rust thread was busy all the time and set the rate.

This page asks **how much further the Rust side can go, and what each way costs.** It tries each way alone against the baseline, then the ways together, then several groups in one process, all read P4's way and run in turn with the baseline on the same box. Every way keeps BUILD 4.1 as V5-42 amended it: Rust never makes a JavaScript row, never runs a view, never runs app code. It changes neither P4's lines nor V5-42's choice.

Some words used here. A **leader** is the server that takes a group's writes; a **group** is a set of rows one leader orders. **Judging** is the check the leader makes before it takes a write; here the built-in `version` guard: the write names the row version it last saw, and is refused if the row has moved on. The **log end** is the committed rows plus the writes judged and not yet committed. A **step** is what the stand-in for the kernel does with one batch of 256 arriving writes: judge them, commit them (at once, as in P4: no Raft, no disk), and **apply** them to the rows it holds as bytes, leaving a **notice** for each (the row's key, version, new bytes and old bytes) for the main thread to tell `data`. The **kernel thread** runs the steps; the **main thread** is JavaScript's. A **link thread** reads a network link's bytes; here a stand-in for one makes the writes. The **wake** is the kernel thread's call that starts the main thread's work for a step.

**Every time on this page is provisional.** It was taken on the shared cloud box with 4 cores, not on the quiet machine (V5-41). Timed runs took the box alone, one at a time, under a lock, and each recorded how busy the whole box was while it ran. Each claim is marked: *(measured)* a run here gave the number, *(counted)* counted from files or runs, *(checked)* compared or proven by a run or a test, *(reasoned)* argued and not run.

## The answer

1. **The Rust side can go about four times as fast at a million rows** *(measured, provisional)*. With the ways that helped and cost no rule (the stack, section 4), form B-R did 3,951,889 records a second against the baseline's 940,907 in the same runs, and its kernel thread spent 242 ns a record against 1,062. At ten thousand rows, 4,686,311 against 2,287,519. The batch line did not move: 0.157 ms against 0.165 at the 99th percentile.
2. **Most of the baseline's Rust time was the memory, and work done twice** *(measured, section 2)*. At a million rows the apply took 606 ns a record and judging 308; at ten thousand rows, 244 and 139. A write touched its row in seven places that do not fit in the cache, and the apply parsed each record and found its row again after the judge had done both.
3. **Each way alone, at a million rows, against the baseline** *(measured, section 3)*: the slot store, one cache-shaped place for each row (way 2), 1.80 times; judging in place, so the apply finds its row and value without reading the record again (way 1), 1.47 times; hashing a step's keys before touching memory (5d), 1.10 times more on way 2; the stand-in network and the reading of each ask on a link thread (5c and 5f), 1.22 and 1.30 times; huge pages (5a), 1.10 times; dropping a table only the check reads (way 0), 1.05 times; a take that looks before it locks (5b), 1.07 times. Way 1 helps as much at ten thousand rows (1.46 times), and so does 5f (1.31), since they save work; ways 2, 5a, 5c and 5d help little there, since they save cache misses.
4. **The apply on a second thread (way 3) is worth 16 % on the baseline's code, and does harm with the faster ways** *(measured)*. It costs most of a core, and once the apply costs under 100 ns, handing it to another core costs more than doing it.
5. **Several groups, each on its own kernel thread, scale until the one main thread is full** *(measured, section 5)*. With the baseline's kernel, three groups on 4 cores did 3,139,982 records a second at a million rows (3.2 times one group). With the stack, two groups filled the main thread at 4,725,262; with the stack on one thread each, 4,955,577. A third group adds nothing. The main thread's own work, telling `data`, is 160 to 200 ns a record: about 5 to 6 million records a second for one main thread.
6. **The wake is counted, and it matters for method calls** *(measured, section 6)*. It costs the main thread 13 to 16 µs at the median and up to 0.2 ms at the 99th percentile. With it, the batch's 99th percentile is 0.227 ms in the stack (0.231 in the baseline) without calls, and 0.309 ms with 10 % calls (0.347 in the baseline): over P4's 0.3 ms, which P4's reading does not count. The stack makes calls faster: 0.238 ms against 0.281 for the window alone.
7. **It costs threads, not memory** *(measured, section 7)*. Rust held 145 MB at a million rows in the stack against the baseline's 152 MB, and the process 323 MB against 329. The stack's Rust work a record is 39 % of the baseline's; flat out it took 2.92 cores against 1.98, since its link thread is a thread more, and paced 0.122 against 0.110.
8. **What I would stack** *(reasoned, section 9)*: ways 0, 1 and 2 first, with 5d; the link threads' reading of the asks as the design already places it (5c, 5f); the gate (5b) at the boundary; huge pages (5a) in the shell where the system allows. Not way 3, and not prefetch instructions (5e), which need `unsafe` in the kernel and did not beat 5d. Then groups for more cores, with the main thread as the next limit.

## Against the baseline, read P4's way

| 1,000,000 rows | Records a second (median of 5) | p99 a batch | p99 with the wake | Kernel thread, ns a record | Cores flat out (main, Rust) |
|---|---:|---:|---:|---:|---|
| The baseline, run here | 940,907 | 0.165 ms | 0.231 ms | 1,062 | 1.98 (0.99, 0.99) |
| 1. Judging in place | 1,384,112 | 0.169 ms | 0.236 ms | 721 | 1.99 (0.99, 0.99) |
| 2. The slot store | 1,689,349 | 0.155 ms | 0.228 ms | 589 | 1.99 (0.99, 0.99) |
| 3. The apply on a second thread | 1,089,109 | 0.149 ms | 0.221 ms | 672, and 916 on the second | 2.69 (0.99, 1.69) |
| **The stack** | **3,951,889** | **0.157 ms** | **0.227 ms** | **242**, and 171 on the link | 2.92 (0.99, 1.92) |
| Two groups, the stack | 4,725,262 | 0.146 ms | 0.211 ms | 246 | 3.70 (0.98, 2.71) |
| Three groups, the baseline's kernel | 3,139,982 | 0.137 ms | 0.203 ms | 952 | 3.96 (0.99, 2.97) |
| The baseline, 10 % calls | 929,821 | 0.281 ms | 0.347 ms | 1,074 | 1.96 (0.97, 0.99) |
| **The stack, 10 % calls** | **2,829,138** | **0.238 ms** | **0.309 ms** | **316** | 2.89 (0.98, 1.92) |

All *(measured, provisional)*: five 10 s rate runs after 2 s of warm-up, the median; three 60 s paced runs at 50,000 writes a second (for each group), the 99th percentile over every batch, pauses inside a batch counted. Every row passes both of P4's lines on P4's reading. The cores are the system's count of each thread's time, flat out; the main thread polls without rest in a rate run, so it shows a whole core. The baseline here is the baseline's own addon, run by this page's harness; the baseline page read 896,088 and 0.156 ms on the same box earlier. [The runs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/results/timing.jsonl), [the tables](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/results/summary.md).

## 1. What was built

The code is in this folder. Nothing outside it changed. The addon is a small crate of its own, not in the workspace and not a kernel crate, with no outside crates, as the baseline's is. It is the baseline's code ([p4-rust-judge](../../p4-rust-judge/README.md)), copied and cut to form B-R, with each way an option bit given at setup ([src/engine.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/src/engine.rs), `O_*`). With no bit set, the step is the baseline's, but for one table only the check reads (way 0 below).

| Way | What changes | Files |
|---|---|---|
| 0. The check's table only for the check | The baseline keeps a second table of every row's version, which only one planted mistake reads, and writes it for every record. Here it is kept only when that mistake is planted. Every way below has this. | [src/judge.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/src/judge.rs), [src/engine.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/src/engine.rs) |
| 1. Judging in place | The judge writes each record it takes straight into its committed batch, once, and stamps the batch's head when the batch closes. Nothing is copied or walked again: no scratch buffer, no second pass over the records to check their framing, no copy into the batch. The judge also keeps, for each record, the row's slot and where the record's field and value sit in its batch, so the apply goes straight to the slot and copies the value, with no parse and no second lookup by key. | [src/kernel.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/src/kernel.rs) `Batcher`, `Op`; [src/judge.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/src/judge.rs) `encode_in_place`; `apply_ops` in both stores |
| 2. A store laid out for the cache | One slot of 128 bytes a row, two cache lines side by side, holding the row's version at the log end (the judge's), its version as applied, its shadow marks, its key and, when they fit (87 bytes), its value. A row that does not fit moves to a buffer of its own. The index is the baseline's. Edits are made in place, and nothing is allocated for a write whose row still fits. | [src/store2.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/src/store2.rs) |
| 3. The apply on a second thread | The baseline's own way not asked: the kernel's thread judges and commits, a second thread applies and wakes JavaScript. | [src/engine.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/src/engine.rs) `apply_thread` |
| 4. Several groups in one process | Each group has its own rows, its own kernel thread, and its own source in `data`, as BUILD 4.2 plans (a kernel thread owns a set of groups; here one each). One main thread takes and tells for all of them. | [src/lib.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/src/lib.rs) `select`; [rj.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/rj.mjs) |
| 5a. Huge pages | The boundary asks the system to back the store's big tables with 2 MB pages (Linux's `madvise`), before they are first touched. The kernel's code does not change. | [src/os.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/src/os.rs) |
| 5b. A take that looks first | JavaScript's `take` reads one counter and returns when no step is new, instead of trying the store's lock each time it polls. | [src/lib.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/src/lib.rs) `take` |
| 5c. The network's part on a link thread | The stand-in network (making each write, as clients would send it) runs on a thread of its own, up to four steps ahead, as a real server reads its links on their own threads. | [src/engine.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/src/engine.rs) `link_thread` |
| 5d. Hash first, then touch | With way 2: the judge hashes a step's 256 keys first, then touches their index entries in one short loop, then their slots in another, so many cache misses are in flight at once. Plain loads, no `unsafe`. | [src/store2.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/src/store2.rs) `warm_split` |
| 5e. Prefetch instructions | As 5d, with the processor's prefetch instruction instead of a load: it does not wait for its line. It needs one `unsafe` call, which the kernel does not allow today. | [src/os.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/src/os.rs) `prefetch` |
| 5f. The link reads the asks | With 5c: the link thread also reads each ask (its key, guard, value), so the kernel gets each ask's parts and does not parse it. | [src/engine.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/src/engine.rs) |

## 2. Where the Rust side's time goes

Flat out, in the rate runs, the kernel thread's time per record, the median of five runs, at a million rows *(measured, provisional; the parts are timed inside each step)*:

| ns a record, 1,000,000 rows | Baseline | 0 | 1 | 2 | 2 + 5d | The stack |
|---|---:|---:|---:|---:|---:|---:|
| Making the writes (the network's part) | 123 | 119 | 118 | 115 | 108 | on the link thread (171) |
| Waiting for the link thread | | | | | | 8 |
| Reading the asks | 308 in all | 72 | 70 | 69 | 68 | 6 |
| Finding their rows | | 115 | 114 | 115 | 84 | 81 |
| The test, and writing the record | | 123 | 169 | 46 | 45 | 57 |
| Committing | 10 | 10 | 1 | 9 | 9 | 1 |
| Applying, with notices | 606 | 561 | 257 | 228 | 219 | 94 |
| Answering the network | 9 | 7 | 6 | 5 | 5 | 4 |
| **The kernel thread in all** | **1,062** | **1,006** | **721** | **589** | **537** | **242** |

And at 10,000 rows, where the rows fit in the processor's caches:

| ns a record, 10,000 rows | Baseline | 0 | 1 | 2 | 2 + 5d | The stack |
|---|---:|---:|---:|---:|---:|---:|
| Making the writes | 39 | 40 | 38 | 40 | 37 | on the link thread (132) |
| Waiting for the link thread | | | | | | 4 |
| Reading the asks | 139 in all | 70 | 70 | 70 | 68 | 7 |
| Finding their rows | | 31 | 29 | 31 | 27 | 33 |
| The test, and writing the record | | 45 | 53 | 51 | 43 | 61 |
| Committing | 9 | 9 | 1 | 9 | 8 | 1 |
| Applying, with notices | 244 | 230 | 103 | 219 | 209 | 94 |
| Answering | 4 | 4 | 4 | 4 | 4 | 5 |
| **In all** | **435** | **436** | **297** | **422** | **399** | **200** |

What the two tables say *(reasoned from them)*:

- **At a million rows most of the baseline's time is the memory, not the work.** The apply takes 606 ns a record at a million rows and 244 at ten thousand; judging 308 and 139. The difference is cache misses: the baseline touches a row in six places (an index entry, a slot, the row's own buffer, three shadow columns), and the judge's version in a seventh, and at a million rows none of them is in the cache.
- **The apply did its work twice.** The judge had read each write's key and found its row; the apply read the committed record again from its bytes, hashed its key again and found its row again. Way 1 takes that out: the apply falls from 606 to 257 ns at a million rows, and from 244 to 103 at ten thousand, where there are no misses to save.
- **The judge's own test was a miss.** "The test, and writing the record" is 123 ns at a million rows with the version in the judge's own table and 46 with it in the row's slot (way 2): the version's table no longer has to be fetched.
- **Reading the asks is 70 ns a record at any size.** It is pure work: a varint at a time, and a walk of each value to check it is whole. A real server reads its links' bytes on link threads, so way 5f moves it there; with the stand-in network on the same thread (5c), the kernel thread is left with finding rows, the test, the record and the apply.
- **What is left in the stack** at a million rows: finding the rows (81 ns, two misses a write, the index and the slot, overlapped across the step), the test and the record (57), and the apply (94, most of it writing the notices: the key, the old bytes and the new bytes of each row changed).

## 3. Each way alone

Records a second, flat out, the median of five 10 s runs, each way against the baseline, and against the way it builds on *(measured, provisional)*:

| Way | 1,000,000 rows | Against the baseline | Against what it builds on | 10,000 rows | Against the baseline | Against what it builds on |
|---|---:|---:|---:|---:|---:|---:|
| The baseline | 940,907 | | | 2,287,519 | | |
| 0. The check's table only for the check | 989,719 | 1.05x | | 2,283,544 | 1.00x | |
| 1. Judging in place | 1,384,112 | 1.47x | 1.40x (on 0) | 3,337,695 | 1.46x | 1.46x (on 0) |
| 2. The slot store | 1,689,349 | 1.80x | 1.71x (on 0) | 2,358,773 | 1.03x | 1.03x (on 0) |
| 3. The apply on a second thread | 1,089,109 | 1.16x | | 2,531,213 | 1.11x | |
| 5a. Huge pages | 1,038,660 | 1.10x | 1.05x (on 0) | 2,094,219 | 0.92x | 0.92x (on 0) |
| 5b. A take that looks first | 1,011,142 | 1.07x | 1.02x (on 0) | 2,465,221 | 1.08x | 1.08x (on 0) |
| 5c. The network's part on a link thread | 1,147,916 | 1.22x | 1.16x (on 0) | 2,396,082 | 1.05x | 1.05x (on 0) |
| 5f. 5c, and the link reads the asks | 1,220,773 | 1.30x | 1.23x (on 0) | 2,987,363 | 1.31x | 1.31x (on 0) |
| 5d. Hash first, then touch | 1,855,164 | 1.97x | 1.10x (on 2) | 2,491,909 | 1.09x | 1.06x (on 2) |
| 5e. Prefetch instructions | 1,769,979 | 1.88x | 1.05x (on 2) | 2,344,888 | 1.03x | 0.99x (on 2) |

The ranges of the five runs are in [the summary](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/results/summary.md). The ranges of two runs of one variant overlap by up to about 10 % on this box, so a gain under about 5 % is not shown by these runs *(measured: the baseline's five runs spread from 916,257 to 995,708)*.

- **Way 1, judging in place, is worth 40 to 46 % at both sizes** *(measured)*. It saves work, not misses, so it helps as much when the rows fit in the cache. The judge's part grows (it now writes each record into its batch, 169 ns against 123), the commit's falls to almost nothing (1 ns against 10), and the apply's falls by more than half.
- **Way 2, the slot store, is worth 71 % at a million rows and 3 % at ten thousand** *(measured)*. It saves misses, not work: at ten thousand rows the baseline's store is already in the cache. Its apply is as slow as the baseline's when it parses each record again (228 ns against 561 at a million rows, 219 against 230 at ten thousand); with way 1 it is 94.
- **Way 3, the apply on a second thread, is worth 16 % on the baseline's code** *(measured)*, as the baseline page found (it measured 26 % on a quieter run). It costs most of a core: the process used 2.69 cores against 1.98. The kernel thread's judging rises from 308 to 504 ns a record, as the baseline page saw, since two threads now touch every row's memory. With the faster ways it does harm: in the native bench, the stack with a second thread ran at 2.86 million records a second against 3.55 million without *(measured, not the reading)*. Once the apply costs under 100 ns, handing a step to another core costs more than doing it: the second thread must fetch every row and every batch the kernel thread just touched.
- **Way 5a, huge pages, is worth about 5 % at a million rows, and nothing at ten thousand** *(measured; the 8 % less at ten thousand is inside the runs' spread)*. It cuts the cost of each miss, not their number: finding rows falls from 115 to 104 ns, the apply from 561 to 548. The process held 84 MB in huge pages with the baseline's store and 138 MB with the slot store.
- **Way 5b, the gate, is worth 2 % at a million rows and 8 % at ten thousand** *(measured)*. It matters where the main thread polls most: the empty takes no longer fight the kernel thread for the store's lock. It is a small change at the boundary.
- **Ways 5c and 5f, the link thread, are worth 16 % and 23 % at a million rows, and 5 % and 31 % at ten thousand** *(measured)*. They take the network's part (and, with 5f, reading the asks) off the kernel thread: 190 ns a record at a million rows. They cost a thread: the link thread did 111 to 199 ns of work a record and, as built, yields in a loop when it is four steps ahead, so it took most of a core *(measured: 0.93 to 0.95 cores)*.
- **Way 5d, hash first, is worth 10 % on way 2 at a million rows** *(measured)*: finding the rows falls from 115 to 84 ns. Way 5e, prefetch instructions, did no better in the reading (77 to 85 ns to find the rows; 5 % on way 2, inside the spread), though the native bench put it 2 to 8 % ahead *(measured)*. It needs one `unsafe` call, which the kernel does not allow. 5d needs none.

## 4. The stack

The stack is every way that helped and costs no rule: 0, 1, 2, 5a, 5b, 5c with 5f, and 5d. A second stack has 5e (prefetch) in place of 5d. Neither has way 3, which does harm with them (section 3).

| 1,000,000 rows | Records a second (median of 5) | Range | Kernel thread, ns a record | p99 a batch, the window | p99 with the wake |
|---|---:|---|---:|---:|---:|
| The baseline | 940,907 | 916,257 to 995,708 | 1,062 | 0.165 ms | 0.231 ms |
| **The stack** | **3,951,889** | 3,473,145 to 3,987,714 | **242** | **0.157 ms** | **0.227 ms** |
| The stack with 5e | 3,547,650 | 3,346,573 to 4,357,929 | 258 | 0.164 ms | 0.234 ms |

| 10,000 rows | Records a second | Range | Kernel thread, ns a record | p99 a batch | p99 with the wake |
|---|---:|---|---:|---:|---:|
| The baseline | 2,287,519 | 2,167,435 to 2,504,514 | 435 | 0.153 ms | 0.269 ms |
| **The stack** | **4,686,311** | 4,224,177 to 5,070,987 | **200** | **0.142 ms** | **0.262 ms** |
| The stack with 5e | 4,722,598 | 4,574,750 to 5,145,676 | 199 | | |

All *(measured, provisional)*.

- **The stack is 4.2 times the baseline's rate at a million rows, and 2.0 times at ten thousand** *(measured)*. The kernel thread's work a record falls from 1,062 ns to 242 at a million rows, and the link thread does 171 ns more (making the writes and reading them), off the kernel's thread.
- **The Rust thread still sets the rate, but only just** *(measured)*: flat out the kernel thread was busy 94 % of the time, and the main thread 66 % (it polls the rest). The main thread's own work, the take and telling `data`, is 160 to 170 ns a record here at both sizes (up to 200 with several groups), so one main thread can tell at most about 5 to 6 million records a second, and fewer with method calls *(arithmetic on the measured main-thread time)*.
- **The batch line does not move** *(measured)*: 0.157 ms against 0.165 at a million rows. Every way here is on the Rust side; the main thread's work a batch is the same, and so is its time. The window's median is 0.063 and 0.064 ms.
- **Paced, judging a batch of 256 writes costs the kernel thread 0.066 ms in the stack, against 0.116 ms in the baseline** *(arithmetic on the measured 257 and 452 ns a write, judging and the record, paced at a million rows)*. That time sits in each write's wait, before the commit; the apply comes after the commit. So the stack also gives back about 0.05 ms of the 0.2 ms the batch line's guess left for the Rust side of PERF-08 *(reasoned)*.
- **The native bench agrees** *(measured, not the reading; three 5 s runs, the median; [the bench](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/results/bench.jsonl))*. With no Node, the kernel thread's step alone did 887,899 records a second at a million rows with the baseline's code (as the check's table kept, option 64) and 3,549,241 with the stack (option 1468); 3,793,640 with 5e in place of 5d. At ten thousand rows, 2,383,134 and 4,745,343. Way 1 with way 2 alone gave 1,967,665 at a million rows.
- **With 10 % method calls the stack is 3.0 times the baseline at a million rows, and its batch time falls too** *(measured)*: 2,829,138 records a second against 929,821, and 0.238 ms a batch at the 99th percentile against 0.281. A call reads its row through the store, and the slot store finds it faster. The main thread is now the limit (busy 90 % of the time, at 301 ns a record).

## 5. Several groups in one process

BUILD 4.2 plans one kernel thread for a set of groups. Here each group has its own kernel thread, its own rows (the million rows are split among the groups) and its own source in `data`; one main thread takes and tells for all of them. Records a second for the whole process, the median of five runs *(measured, provisional)*:

| Groups | Kernel as the baseline's (way 0) | Against one group | Main thread busy | Cores in all | The stack | Against one group | Main thread busy | Cores in all |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| 1, 1,000,000 rows | 989,719 | | 17 % | 1.99 | 3,951,889 | | 66 % | 2.92 |
| 2, 1,000,000 rows | 2,001,250 | 2.02x | 35 % | 2.98 | 4,725,262 | 1.20x | 94 % | 3.70 |
| 3, 1,000,000 rows | 3,139,982 | 3.17x | 55 % | 3.96 | 4,353,569 | 1.10x | 99 % | 3.90 |
| 1, 10,000 rows | 2,283,544 | | 38 % | 1.99 | 4,686,311 | | 75 % | 2.94 |
| 2, 10,000 rows | 4,596,470 | 2.01x | 73 % | 2.98 | 5,505,634 | 1.17x | 96 % | 3.75 |
| 3, 10,000 rows | 5,612,738 | 2.46x | 98 % | 3.96 | 5,543,119 | 1.18x | 99 % | 3.90 |

The stack's groups each have a link thread too, so their threads outnumber the cores at three groups. So the stack was also run with no link thread: ways 0, 1, 2, 5a, 5b and 5d, all on the kernel thread, the stand-in network included (the "one-thread stack"), alone and as groups, in turn with the baseline once more ([the runs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/results/extras.jsonl)) *(measured, provisional)*:

| Groups | 1,000,000 rows | Against the baseline | Main thread busy | Kernel threads, ns a record | Cores in all | 10,000 rows | Against the baseline | Main thread busy |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| The baseline (this pass) | 945,744 | | 16 % | 1,056 | 1.99 | 2,199,078 | | 37 % |
| 1, the one-thread stack | 2,213,443 | 2.34x | 36 % | 450 | 2.00 | 2,793,810 | 1.27x | 48 % |
| 2, the one-thread stack | 4,955,577 | 5.24x | 82 % | 382 | 2.98 | 5,098,477 | 2.32x | 96 % |
| 3, the one-thread stack | 4,188,664 | 4.43x | 99 % | 504 | 3.97 | 5,370,081 | 2.44x | 100 % |

- **With the baseline's kernel, groups scale until the main thread is full** *(measured)*: two groups give twice the rate, three give 3.2 times at a million rows (3.1 million records a second on 4 cores), with the main thread 55 % busy. At ten thousand rows three groups fill the main thread (98 %) and give 2.5 times.
- **With the stack, one main thread is full at two groups** *(measured)*: 4.7 million records a second at a million rows, the main thread 94 % busy; a third group adds nothing. The one-thread stack shows the same wall: two groups give 5.0 million records a second at a million rows (each group holds half the rows, so each is faster than one group of a million), and a third group gives less, the main thread 99 % busy and four threads on four cores.
- **The batch line holds with several groups** *(measured)*: paced at 50,000 writes a second for each group (100,000 and 150,000 for the process), the 99th percentile of a window was 0.137 to 0.166 ms, with the wake 0.20 to 0.23 ms (section 6). A window is still one group's batch; the main thread gets more of them, each as long as before.
- **So the next limit is the main thread, not Rust** *(reasoned)*. With the stack, one main thread tells `data` of about 5 million records a second at most here (170 to 200 ns a record, measured), and more groups in the same process cannot pass it. Past that, a box needs more than one JavaScript thread for its groups: more server processes, or a second thread with its own `data`, which the plan does not have.

## 6. The main thread and the wake

Every way here is on the Rust side, so the main thread's window, P4's batch line, stays where the baseline put it. Paced at 50,000 writes a second, three 60 s runs, the 99th percentile over every window *(measured, provisional)*:

| 1,000,000 rows | p99, the window (P4's reading) | Median | The wake: p50 / p99 | p99, window and wake | Batches over 0.3 ms, a run | Cores, paced |
|---|---:|---:|---:|---:|---|---:|
| The baseline | 0.165 ms | 0.063 ms | 0.016 / 0.096 ms | 0.231 ms | 26, 25, 47 | 0.109 |
| 3. The apply on a second thread | 0.149 ms | 0.062 ms | 0.013 / 0.095 ms | 0.221 ms | 26, 25, 21 | 0.117 |
| 1. Judging in place | 0.169 ms | 0.065 ms | 0.014 / 0.100 ms | 0.236 ms | 39, 31, 47 | 0.100 |
| 2. The slot store | 0.155 ms | 0.065 ms | 0.013 / 0.100 ms | 0.228 ms | 35, 28, 22 | 0.086 |
| The stack | 0.157 ms | 0.064 ms | 0.013 / 0.095 ms | 0.227 ms | 34, 22, 27 | 0.122 |
| The stack with 5e | 0.164 ms | 0.065 ms | 0.014 / 0.102 ms | 0.234 ms | 48, 13, 37 | 0.123 |
| Two groups, way 0 | 0.155 ms | 0.065 ms | 0.013 / 0.071 ms | 0.220 ms | 72, 23, 55 | 0.209 |
| Three groups, way 0 | 0.137 ms | 0.059 ms | 0.013 / 0.057 ms | 0.203 ms | 65, 103, 72 | 0.296 |
| Two groups, the stack | 0.146 ms | 0.062 ms | 0.013 / 0.068 ms | 0.211 ms | 61, 51, 56 | 0.235 |
| Three groups, the stack | 0.148 ms | 0.066 ms | 0.013 / 0.065 ms | 0.212 ms | 96, 42, 80 | 0.351 |
| The baseline, 10 % calls | 0.281 ms | 0.118 ms | 0.014 / 0.110 ms | 0.347 ms | 133, 67, 90 | 0.128 |
| The stack, 10 % calls | 0.238 ms | 0.106 ms | 0.014 / 0.110 ms | 0.309 ms | 86, 38, 62 | 0.138 |
| *Second pass:* the baseline | 0.174 ms | 0.065 ms | 0.015 / 0.100 ms | 0.251 ms | 29, 33, 51 | 0.110 |
| The one-thread stack | 0.167 ms | 0.066 ms | 0.015 / 0.101 ms | 0.240 ms | 21, 37, 44 | 0.074 |
| Two groups, the one-thread stack | 0.166 ms | 0.065 ms | 0.013 / 0.083 ms | 0.226 ms | 46, 56, 70 | 0.145 |
| Three groups, the one-thread stack | 0.162 ms | 0.066 ms | 0.013 / 0.074 ms | 0.224 ms | 46, 89, 102 | 0.213 |

| 10,000 rows | p99, the window | Median | The wake: p50 / p99 | p99, window and wake | Batches over 0.3 ms, a run | Cores, paced |
|---|---:|---:|---:|---:|---|---:|
| The baseline | 0.153 ms | 0.060 ms | 0.013 / 0.191 ms | 0.269 ms | 28, 25, 24 | 0.090 |
| 3. The apply on a second thread | 0.148 ms | 0.061 ms | 0.014 / 0.192 ms | 0.269 ms | 21, 20, 33 | 0.101 |
| The stack | 0.142 ms | 0.055 ms | 0.013 / 0.186 ms | 0.262 ms | 24, 20, 20 | 0.114 |
| The baseline, 10 % calls | 0.244 ms | 0.102 ms | 0.013 / 0.197 ms | 0.341 ms | 51, 67, 79 | 0.102 |
| The stack, 10 % calls | 0.223 ms | 0.091 ms | 0.013 / 0.197 ms | 0.333 ms | 42, 74, 68 | 0.125 |

No collection pause fell inside a window in any of these runs *(counted)*. A run is about 11,700 windows (twice and three times that with two and three groups), so over three runs the 99th percentile is about the 350th slowest window of one group.

- **No way moved the window** *(measured)*: 0.137 to 0.169 ms at the 99th percentile at a million rows, against the baseline's 0.165, and 0.059 to 0.066 ms at the median. The runs of one variant spread as much (the baseline's three: 0.151 to 0.179 ms).
- **The wake is counted here, and it is about 13 to 16 µs at the median, 0.06 to 0.2 ms at the 99th percentile** *(measured, by the event loop's own clock)*. The mean, 14 to 21 µs, is near the baseline page's 23 µs. Its tail is likely the loop's other work between windows (V8's own tasks, the loop's timers), not the call itself *(reasoned, not traced)*.
- **With the wake counted, plain writes stay under 0.3 ms, and method calls go over** *(measured)*: 0.20 to 0.24 ms at a million rows and 0.26 to 0.27 at ten thousand without calls; 0.31 to 0.35 ms with 10 % calls, in the baseline and in the stack, at both sizes. The baseline page added the mean wake to every window and got about 0.27 ms with calls; counted window by window, the tail is longer, since a slow window and a slow wake often come together *(reasoned)*. The quiet machine must say which reading P4's line means.
- **The stack's calls are faster** *(measured)*: 0.238 ms against 0.281 at a million rows. Each call reads its row from Rust through `data`, and the slot store finds it with fewer misses.
- **Paced, Rust's own cores fall** *(measured)*: the kernel thread took 0.042 cores in the stack against 0.085 in the baseline, at 50,000 writes a second. The link thread took 0.058 more, most of it its wait for the kernel (it yields for up to 200 µs before it blocks), so the process took 0.122 cores against 0.109.

## 7. Cores and memory

**Cores** *(measured: the system's count of each thread's time)*. Flat out, the probe's main thread polls without rest and a kernel thread that is ahead yields in a loop, so each shows as a whole core; the link thread, as built, also yields in a loop when it is ahead. The work behind them is less:

| 1,000,000 rows | Cores flat out (the system's count) | Rust's work a record (kernel and link threads) | Rust's work for a million records | Cores paced at 50,000 writes a second |
|---|---:|---:|---:|---:|
| The baseline | 1.98 | 1,062 ns | 1.06 core-seconds | 0.110 |
| The one-thread stack | 2.00 | 450 ns | 0.45 | 0.074 |
| The stack | 2.92 | 242 + 171 ns | 0.41 | 0.122 |
| The apply on a second thread (way 3) | 2.69 | 672 + 916 ns | 1.59 | 0.117 |

- **The stack does a record for 39 % of the baseline's Rust work, and the one-thread stack for 42 %** *(arithmetic on the measured parts)*. The second thread of way 3 does more work in all than the baseline (1.59 core-seconds for a million records), since two cores fetch every row.
- **Paced, the one-thread stack takes the fewest cores**: 0.074 against the baseline's 0.110 *(measured)*. The stack's link thread adds its 200 µs of yielding before it blocks each step, so it takes 0.122. A real link thread would wait on its sockets.

**Memory** at a million rows, after setup and 3 s flat out, then full collections *(measured, one run each; Rust's own count from the addon)*:

| 1,000,000 rows | Rust holds | The process | The heap |
|---|---:|---:|---:|
| The baseline | 152 MB | 329 MB | 42 MB |
| Way 0 (no second table of versions) | 144 MB | 326 MB | 42 MB |
| Way 2, the slot store | 145 MB | 315 MB | 42 MB |
| The stack (138 MB of it in huge pages) | 145 MB | 323 MB | 42 MB |

- **No way costs memory at this row's size** *(measured)*. The slot store holds 128 bytes a row plus 16 of index; the baseline's store held 136 bytes a row with its shadow, and the judge 16 more in two tables of versions. With huge pages the process held 138 MB in 2 MB pages; its size grew by about 8 MB against the slot store alone.
- **The main thread's heap is the same in every form** (42 MB). Its collection grows with the records it tells: 86 ms in each 10 s rate run in the baseline, 205 ms in the stack, and 527 and 654 ms with two and three groups of the stack *(measured)*. No pause fell inside a paced window.

## 8. What each way costs

All *(reasoned)*, from the code and the runs above. None of the ways makes a JavaScript row in Rust, runs a view or runs app code: BUILD 4.1 as amended by V5-42 holds for each *(checked by reading the code)*.

- **Way 0** costs nothing: the table it drops was read only by a planted mistake.
- **Way 1, judging in place**, ties the apply to the judge. The ops (each record's slot and spans) live in the leader's memory, not in the log, so only the leader that judged a write can apply it this way; a follower applies from the log's bytes and still parses each record and finds its row. And a slot an op names must not move or be reused between the judging and the apply: a store that frees slots (a removed row) or compacts must do so only between steps. The commit no longer walks the records to check their framing; the judge wrote them, and the real kernel checksums each batch (SHAPES 5.3 field 10, left at zero here as in the baseline).
- **Way 2, the slot store**, takes 128 bytes a row whatever the row's size, plus 16 for the index. For this probe's rows (38 bytes of key and value) it holds 145 MB at a million rows, with the judge's versions inside; the baseline's store held 136 MB and its judge 16 MB more *(counted by the addons)*. A row of 20 bytes still takes 128; a row over 87 bytes takes the slot and a buffer of its own, as in the baseline. Its table grows by copying every slot, as the baseline's does (a stall at large sizes; not measured). With the judge's versions in the slots, the judge reads them under the store's read lock, held for the whole judging of a step: JavaScript's take, which needs the write lock, then waits or tries again (here it tries again). With way 3 the versions go back to the judge's own table, so two threads do not write one cache line. It is 587 lines, a second store beside the baseline's; a real build would keep one.
- **Way 3, the apply on a second thread**, costs a core and, with the other ways, speed (section 3).
- **Way 5a, huge pages**, depends on the system: here Linux backs a range with 2 MB pages only when asked (`madvise`), and the call needs `unsafe`, so it belongs in the shell or the boundary, not the kernel. Memory is taken in 2 MB pages. It is worth about 5 %.
- **Way 5b, the gate**, costs one counter read on each empty take. None.
- **Ways 5c and 5f, the link thread**, put the stand-in network where a real server's link threads are, so their cost is a thread the server has anyway. As built, the link thread yields in a loop for up to 200 µs when it is four steps ahead, before it blocks; that is most of a core flat out, and 0.06 cores paced. A real link thread waits on its sockets. With 5f the kernel trusts the link's reading of each ask; both are the same process's code.
- **Way 5d, hash first**, costs nothing: two short loops in place of one.
- **Way 5e, prefetch instructions**, needs one `unsafe` call in the kernel, which the repo's rules do not allow (no `unsafe` in the kernel), so it would need the owner's gate. It did no better than 5d in the reading.
- **Way 4, several groups**, costs a thread a group (two with a link thread each), memory a group, and one main thread for all: beyond about 5 million records a second the main thread is full.

## 9. What I would stack

*(reasoned, from sections 3 to 8)*

1. **Ways 0, 1 and 2, together, first.** They are the bulk of the gain and need no rule changed: at a million rows, from way 0's 1,006 ns a record, way 1 saves 285 and way 2 saves 417. With 5a, 5b and 5d beside them, all on the one kernel thread with the network's part still there, the thread's work is 450 ns a record and the rate 2,213,443 records a second, 2.3 times the baseline (section 5). Way 1 is the leader's apply; way 2 is the shape of V5-42's store.
2. **Way 5d with them**: safe, small, 10 % on way 2.
3. **Ways 5c and 5f as the design already has them**: the kernel takes asks that link threads have read. This is not a new rule; it is where BUILD puts the work. It moves 190 ns a record off the kernel thread.
4. **Way 5b at the boundary**: free.
5. **Way 5a in the shell**, if the deployment's system allows huge pages: about 5 %.
6. **Not way 3**: it helps only the baseline's slow apply, and costs a core.
7. **Not way 5e** without a reason the owner accepts for `unsafe` in the kernel: it did not beat 5d here.
8. **Groups (way 4) for more cores**, knowing the main thread is then the limit: with the stack, two groups fill one main thread.

With all of these, one group at a million rows goes from 940,907 to 3,951,889 records a second on this box (4.2 times), the kernel thread's work from 1,062 to 242 ns a record, and the batch line stays where it was *(measured, provisional)*. The next limit is the main thread: telling `data` at 160 to 200 ns a record.

## How it was checked

- **Every way keeps the baseline's rows, versions and order** *(checked)*. The baseline's checks were kept and run on this probe's addon with the ways on ([the check](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/results/check.txt), `run.sh check`): in lockstep, each kernel step run on the main thread, every row in `data`, every version as `data` holds it, every version at Rust's log end and every count equal a plain model of the whole path, at 10,000 and 500 rows (and a million rows in form B), in forms B, B-mix, B-two and B-mix-rows; and with the kernel on its own thread, flat out, the judge's audit of every write replays with no write taken against an old version and none refused against the current one, at 500 rows (and 10,000 in form B-mix). That is for no way on, way 1, way 2, ways 1 and 2, and the two stacks (with 5d or with 5e), 86 checks in all. Ways 5b, 5c and 5f act only when the kernel runs on its own thread, so the audit is their check.
- **Several groups** *(checked)*: three groups in one process, each flat out on its own thread, with no way on and with the stack; each group's audit replays clean and its versions in Rust and in `data` agree.
- **The checks can fail** *(checked)*: the baseline's planted mistakes (the judge reads the version as last applied, not at the log end; Rust trusts JavaScript's test of a call's guard; JavaScript runs a call on rows not yet folded; the fold loses every 97th field write; and the first of these on the threaded path) each make a check fail, with no way on and with the stack: 12 of 12.
- **The addon's own tests** *(checked)*: 21, among them that the in-place batches are byte for byte the batches the baseline's commit makes, that an op's spans name its record's key, field and value, and that the two stores give the same reads, shadow and notices, byte for byte, for writes of every kind (a row set, added and removed; a field set, grown past the slot and deleted). The lints and the format check are clean. Every `unsafe` block says why it is sound.

## How it was measured

- **P4's reading, the same for every variant, and the baseline in turn with them** *(checked by reading the run files)*. The box, Node and `data` are the baseline's: the cloud box with 4 cores and 15 GB, Node 22.23.5, `data` 4 at `63fea66`. The baseline is the baseline's own addon, built from [p4-rust-judge](../../p4-rust-judge/README.md) unchanged, run by this folder's [rj.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/rj.mjs) (the baseline's, cut to form B-R, with the additions below). Each run is its own Node process under a lock that keeps other timed or heavy work off the box. The variants took turns: for each run number and size, every variant once, the baseline first ([run.sh](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/run.sh) `lines`).
- **Two passes, then a third** *(counted from the run files)*. The rate runs came first: 190 runs, five of each variant at each size, in 5 rounds. The paced runs were then taken again in a second pass (`run.sh lines-paced`, 51 runs), because the first pass counted the harness's own readings of the threads' times (every 250 ms, up to about 0.5 ms each) as part of the next window's wake; the 8 paced runs of the first pass are left out. That reading never touched the window itself. Then the one-thread stack and its groups, with the baseline again, in turn (`run.sh extras`, 52 runs). The box was busy with little but the run itself: in every one of the 293 runs, at most 0.26 cores more than the run's own process *(measured, the box's count)*.
- **Records a second**: the kernel threads run flat out (each waits only when 16 committed batches wait for JavaScript); the main thread takes and tells `data`, yielding to the event loop every 64 rounds of takes, as P4's loop does; 2 s of warm-up, then 10 s counted; records told to `data` over the wall time. The median of five runs.
- **Main-thread time per batch**: each kernel thread makes 256 writes every 5.12 ms for 60 s (11,719 steps; with several groups, each group does, its steps spread over the period), judges, commits and applies them, and wakes the main thread after each step. A batch's window is the wake's work on the main thread: the take crossing, telling `data`, and with calls, running them and the hand-in crossing. A pause inside a window is part of that batch. The 99th percentile over every window of three runs, read from buckets of 0.5 µs as P4's verdict script reads it.
- **The wake is counted** *(new here)*. The event loop's own clock (Node's `eventLoopUtilization`) says how long the loop was idle. For each window, the loop's busy time between the end of the callback before it and the start of the window is that window's wake: Node's dispatch of the call from the kernel thread, and anything else the loop did there. Collection pauses that fell there are taken out (P4 counts them only inside a window), and so are the harness's own readings of the threads' times (once a second). "p99 with the wake" is the 99th percentile of window plus wake.
- **Cores are measured** *(new here)*: each thread's CPU time from the system's own count (`/proc/self/task/*/schedstat`), over the counted 10 s or the whole paced run, by kind of thread: the main thread, the Rust threads (named in this probe's addon; in the baseline's addon, the threads made after setup began), V8's helpers, Node's others. These are what the system gave each thread, spinning included: the probe's main thread polls without rest in a rate run, and a kernel thread that waits for JavaScript yields in a loop, as the baseline's did.
- **The box was watched** *(new here)*: each run first waits until the box is quiet, and records how many cores the whole box was busy while it ran (`/proc/stat`), so a run that shared the box shows it.
- **Memory**: the process's heap and size at the end of each paced run, the huge pages it held, and Rust's own count of what it holds; and `run.sh measures`, after setup and 3 s flat out, then full collections.
- **The native bench** ([src/bin/bench.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/src/bin/bench.rs), `run.sh bench`): the kernel's step with no Node, flat out for 5 s after 1 s, its main thread taking notices as fast as it can and telling no `data`. Three runs, the median. It is not the reading; it shows where the Rust side's time goes, and how fast the Rust side alone can go once the main thread no longer sets the rate.

## How to run it again

From the repo root. It needs Rust with the pinned toolchain, Node 22.18 or later, and a checkout of `data` at `63fea66`.

    sh probes/p4-perf/rust/run.sh build                      # both addons, the 21 tests, the bench
    DATA_DIR=<data> sh probes/p4-perf/rust/run.sh check      # ends `ok p4-perf-rust check`
    sh probes/p4-perf/rust/run.sh bench                      # the native bench, about 10 minutes
    DATA_DIR=<data> sh probes/p4-perf/rust/run.sh lines      # P4's two lines for every variant, about 2 hours
    DATA_DIR=<data> sh probes/p4-perf/rust/run.sh extras     # the one-thread stack and its groups, about 30 minutes
    DATA_DIR=<data> sh probes/p4-perf/rust/run.sh measures   # where the time goes, and memory
    sh probes/p4-perf/rust/run.sh summary                    # the tables, from the kept runs

`WORK=<scratch dir>` puts the builds elsewhere. On a shared machine `HEAVY=<a lock wrapper>` and `TIMING=<a lock wrapper>` wrap the builds and checks, and each timed run. The kept files: [the runs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/results/timing.jsonl) (the first pass's rate runs and the second pass's paced runs), [the extra runs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/results/extras.jsonl), [the measures](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/results/measures.jsonl), [the bench](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/results/bench.jsonl), [the check](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/results/check.txt), and [the tables](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/results/summary.md) that `summary.mjs` prints from them.

## What is not checked, and what is left open

- **The time bars.** Provisional (V5-41). The quiet machine must time them again.
- **One built-in check only**, as in the baseline: the `version` guard. The others V5-42 moves to Rust (exists or absent, a lock token, expiry, a resend, the checks that read a row's value) were not built; each reads facts the slot store keeps beside the version, or the row's value in the slot *(reasoned)*.
- **The commit is instant**, as in the baseline: no Raft, no disk, no network.
- **The stand-in network.** In the baseline it makes the writes on the kernel's thread; with way 5c on a link thread, from a table of every row's version (8 MB at a million rows). A real link thread reads sockets; its handoff to the kernel is not this channel.
- **Way 1 is the leader's.** Its ops (each record's slot and spans) live in the leader's memory, not in the log. A follower applies from the log's bytes, so it parses each record and finds its row, as the baseline's apply and way 2's do; that apply was not timed apart. And a slot an op names must not move or be reused between the judging and the apply (here no slot ever is) *(reasoned)*.
- **Way 2's growth.** No row is added or removed in the runs, as in the baseline, so the slot table never grows (growing copies every slot, as the baseline's table of rows does). Rows larger than 87 bytes with their key move to a buffer of their own: tested for what they give, not timed.
- **Several groups** run form B only (no method calls), with the rows split among the groups, and one main thread for them all.
- **Huge pages** depend on the system's setting (here `madvise`, so the boundary asks).
- **As in the baseline**: one row shape and one key shape, keys spread evenly, no views, Node 22 on Linux in a virtual machine.

## The size

Code lines, with blank lines, comments and unit tests left out *(counted)*. The baseline's own files are in [p4-rust-judge](../../p4-rust-judge/README.md), section "The size".

| Part | Code lines | Of it new or changed here |
|---|---:|---|
| The kernel's step and its threads, the second thread, the link thread ([src/engine.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/src/engine.rs)) | 675 | moved from the baseline's lib.rs; the ways added |
| The judge, the asks and the stand-in network ([src/judge.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/src/judge.rs)) | 345 | the test split from the record; the record in place; the ring of answers |
| The commit and the batches made in place ([src/kernel.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/src/kernel.rs)) | 184 | `Batcher` and `Op`, new |
| The baseline's store ([src/store.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/src/store.rs)) | 806 | `apply_ops`, the edits by slot and `parse_record`, new |
| Way 2's slot store ([src/store2.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/src/store2.rs)) | 587 | new |
| What a store gives the kernel ([src/rows.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/src/rows.rs)) | 33 | new |
| Memory advice and the prefetch hint ([src/os.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/src/os.rs)) | 30 | new |
| The boundary with Node, with groups ([src/lib.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/src/lib.rs)) | 683 | from the baseline's lib.rs |
| Values ([src/value.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/src/value.rs)) | 138 | unchanged |
| The native bench ([src/bin/bench.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/src/bin/bench.rs)) | 145 | new |
| The addon's tests | 469 | 21 tests |
| The main thread, the readings, the check ([rj.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/rj.mjs)) | 1,000 | from the baseline's rj.mjs |
| The backing seam and the bytes ([backing.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/backing.mjs), [codec.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/codec.mjs)) | 527 | unchanged |
| The summary and the run script ([summary.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/summary.mjs), [run.sh](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/run.sh)) | 314 | new |

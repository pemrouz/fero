# P4-perf: the ways together

**Finished; this page is its record.** Its code and raw runs left the tree: they are in git [at 06104b4d](https://github.com/pemrouz/fero/tree/06104b4d/probes/p4-perf/best). Its Rust core moved to [perf/kernel-vs-best/best](../../../perf/kernel-vs-best/best), where the kernel is timed against it.

V5-42 chose form B-R of [P4-rust-judge](../../p4-rust-judge/README.md): on servers, Rust holds a resource's rows as bytes, Rust's kernel runs the built-in checks as writes arrive, and JavaScript judges only the writes that run app code, which Rust tests again at the log end. That page read it at a million rows: 896,088 records a second and 0.156 ms a batch at the 99th percentile; with 10 % method calls, 792,229 and 0.245 ms. Three pages then looked for more speed in it, each trying its ways one at a time against the baseline: [the Rust side](../rust/README.md), [the main thread](../main/README.md), and [reads and served views](../reads/README.md).

This page **stacks the ways that fit together into one form**, and reads it P4's way, at both sizes, plain and with 10 % method calls, with the wake counted, against the baseline run in turn on the same box. It also gives the form's cores, memory, garbage collection, a first read by key, and what a served view costs per changed row. Every way keeps BUILD 4.1 as V5-42 amended it: Rust never makes a JavaScript row, never runs a view, never runs app code. It changes neither P4's lines nor V5-42's choice.

Some words used here. A **leader** is the server that takes a group's writes. **Judging** is the check it makes before it takes a write; here the built-in `version` guard: the write names the row version it last saw, and is refused if the row has moved on. The **log end** is the committed rows plus the writes judged and not yet committed. A **step** is what the stand-in for the kernel does with one batch of 256 arriving writes: judge, commit (at once, as in P4) and **apply** them to the rows it holds as bytes, leaving a **notice** for each. The **kernel thread** runs the steps; a **link thread** stands for a network link's thread and makes the clients' writes; the **main thread** is JavaScript's. **Telling `data`** is handing it the changes the notices name, so its operators and sinks can follow. The **wake** is the kernel thread's call that starts the main thread's work for a step; the **window** is that work. A **method call** (a **call**) is a write that runs app code: it goes up to JavaScript, the app's function makes a write, and the write comes back down. A **slot** is a row's number in Rust's store. A **served view** is an operator a server keeps up to date for its clients.

**Every time on this page is provisional.** It was taken on the shared cloud box with 4 cores, not on the quiet machine (V5-41). Timed runs took the box alone, one at a time, under a lock. Each claim is marked: *(measured)* a run here gave the number, *(counted)* counted from files or runs, *(checked)* compared or proven by a run or a test, *(reasoned)* argued and not run.

## The answer

1. **The stacked form is 3.3 times the baseline's rate at a million rows, and its batch is a sixth of the baseline's** *(measured, provisional)*. Run in turn: 3,472,891 records a second against 1,054,324, and 0.021 ms a batch at the 99th percentile against 0.136 (0.059 against 0.201 ms with the wake counted). With 10 % method calls: 2,758,243 against 980,806 (2.8 times), and 0.067 against 0.231 ms (0.109 against 0.297 with the wake).
2. **It has room on P4's batch line, and the rate it timed is not PERF-09's** *(measured)*. It judged and applied 3,472,891 records a second in memory (2,758,243 with calls), with the commit at once, no journal, no Raft and no socket, the checksum off, the asks read on the link thread and rows of 38 bytes, where PERF-09's 500,000 counts persisted appends. The batch is 7 % of the 0.3 ms line as the window and 20 % with the wake counted (22 % and 36 % with calls). P4 as read gave 310,602 and 1.46 ms: the stacked form is 11 times its rate, at a seventieth of its batch.
3. **Each part does one job** *(measured)*. The Rust side's ways set the rate: the kernel thread does 242 ns of work a record against the baseline's 947, and the link thread 173 more on another core. The main thread's ways set the batch: with nothing listening, its window is a take and nothing else (0.005 ms at the median); with calls, the calls themselves. The ways for views set what a served view costs.
4. **Stacking found one cost the single ways did not show: the wake** *(measured)*. Once the kernel is four times faster, waking a waiting main thread after nearly every step takes about a tenth of the kernel thread's time, about 7 µs a wake on this box *(arithmetic)*. A small dial, new here, lets a busy kernel wake it at most once in 200 µs, and an idle one at once. It gives the rate back: 3,946,119 records a second (3.7 times the baseline; the Rust side's polling stack read 3,951,889), and 3,068,257 with calls. Paced, it changes nothing, since the kernel is idle between steps.
5. **A served view comes to P4's batch line at a million rows, and costs less a changed row** *(measured)*. A running sum, kept as `data` 5's operators should keep it, gives 0.226 ms at the 99th percentile (0.288 with the wake), against the baseline's 0.398 (0.474): at the line, not judged here. Serving it adds 409 ns a changed row to the stacked form, all told, against 549 for the baseline; read as the reads page read it, 179 ns against its 207. A filter that keeps keys, a top 10 with a reserve, and `data` 4's own `sum` read 0.32 to 0.40 ms: at the line or over it.
6. **A first read by key at a million rows is 984 ns, against the baseline's 1,317 and `data`'s own object row's 333** *(measured)*. A reader that holds the row's slot pays 496 ns.
7. **It costs threads, not memory** *(measured)*. Flat out the process takes about 2 cores, as the baseline does, but the work differs: the kernel thread is busy, the link thread spins when ahead, and the main thread takes 0.04 to 0.08 of a core instead of polling a whole one. Paced, 0.11 cores, as the baseline. At a million rows Rust holds 145 MB against 152, the process 318 MB against 340, and garbage collection flat out falls from 84 to 91 ms in each 10 s to 25 to 38 (none with the dial).
8. **BUILD 4.1 as V5-42 amended it holds** *(checked by reading the code)*: Rust finds rows, compares versions, keeps holds and copies bytes; it makes no JavaScript row, runs no view and runs no app code.

## Against P4's two lines

| 1,000,000 rows | Records a second (median of 5) | p99 a batch, the window | p99 with the wake | Against 500,000 and 0.3 ms |
|---|---:|---:|---:|---|
| P4 as it was read | 310,602 | 1.46 ms | | fails both |
| The baseline, as its page read it | 896,088 | 0.156 ms | | passes both |
| **The baseline, run in turn here** | **1,054,324** | **0.136 ms** | **0.201 ms** | passes both |
| **The stacked form** | **3,472,891** | **0.021 ms** | **0.059 ms** | passes both |
| The stacked form, with the coalesced wake | 3,946,119 | (as above) | (as above) | passes both |
| **The baseline, 10 % calls, in turn** | **980,806** | **0.231 ms** | **0.297 ms** | passes both as the window; with the wake at the line, not judged here (0.297; one run of three read 0.322 ms) |
| **The stacked form, 10 % calls** | **2,758,243** | **0.067 ms** | **0.109 ms** | passes both |
| The stacked form, 10 % calls, with the coalesced wake | 3,068,257 | (as above) | (as above) | passes both |
| The baseline with a running sum served, in turn | 965,453 | 0.398 ms | 0.474 ms | fails the batch line |
| **The stacked form with a running sum served** | **2,845,203** | **0.226 ms** | **0.288 ms** | rate passes; batch at the line, not judged here |

| 10,000 rows | Records a second | p99, the window | p99 with the wake |
|---|---:|---:|---:|
| The baseline | 2,497,036 | 0.127 ms | 0.261 ms |
| **The stacked form** | **3,883,107** | **0.021 ms** | **0.059 ms** |
| The stacked form, with the coalesced wake | 4,843,973 | | |
| The baseline, 10 % calls | 1,931,451 | 0.215 ms | 0.328 ms |
| **The stacked form, 10 % calls** | **3,173,603** | **0.067 ms** | **0.132 ms** |
| The stacked form, 10 % calls, with the coalesced wake | 3,676,282 | | |
| The baseline, a running sum | 2,012,072 | 0.379 ms | 0.476 ms |
| The stacked form, a running sum | 3,700,819 | 0.184 ms | 0.304 ms |

All *(measured, provisional)*, read as P4 was read: records a second, the median of five 10 s runs after 2 s of warm-up; the 99th percentile over every batch of three 60 s runs at 50,000 writes a second (about 35,100 batches), pauses inside a batch counted. P4's and the baseline page's rows are from their own pages, on the same box earlier. The baseline ran 18 % faster tonight than on its page; run in turn, the comparisons are like with like. The coalesced wake changes only a busy kernel's wakes, so it has rate runs alone: paced, the kernel is idle between steps and wakes the main thread at once, as without it. [The runs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/results/timing.jsonl), [the readings](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/results/verdict.txt).

## 1. What is stacked

The code is in this folder. Nothing outside it changed. The addon is a small crate of its own, not in the workspace and not a kernel crate, with no outside crates. It is [the Rust side's](../rust/README.md) addon, with the ways of [the main thread](../main/README.md) and [reads and served views](../reads/README.md) moved into it. The JavaScript is the main thread's harness, with the Rust side's count of cores and the reads page's served views. Each way is an option bit or a switch, so the baseline's path is still there; the stacked form turns them all on.

| Way | From | What it does | Where |
|---|---|---|---|
| 0. The check's table only for the check | Rust side | The baseline wrote a second table of every row's version that only a planted mistake reads. It is kept only for that mistake | [src/judge.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/src/judge.rs) |
| 1. Judging in place | Rust side | The judge writes each record it takes straight into its batch, once, and keeps the row's slot and where the field and value sit. The apply goes straight to the slot and copies the value: no second parse, no second lookup | [src/kernel.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/src/kernel.rs) `Batcher`, [src/engine.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/src/engine.rs) |
| 2. The slot store | Rust side | One slot of 128 bytes a row: its version at the log end, its version as applied, its shadow marks, its key and, up to 87 bytes, its value | [src/store2.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/src/store2.rs) |
| 5a. Huge pages | Rust side | The boundary asks the system to back the store's big tables with 2 MB pages | [src/os.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/src/os.rs) |
| 5b. A take that looks first | Rust side | A take with nothing new reads one counter and returns, without the store's lock | [src/lib.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/src/lib.rs) `take` |
| 5c, 5f. The link thread makes and reads the asks | Rust side | The stand-in network makes each step's writes on a thread of its own, up to four steps ahead, and reads each ask's parts there | [src/engine.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/src/engine.rs) `link_thread` |
| 5d. Hash first, then touch | Rust side | The judge hashes a step's keys first, then touches their index entries, then their slots, so the misses overlap | [src/store2.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/src/store2.rs) `warm_split` |
| Lean notices while nothing listens | Main thread | A notice is only flags, key and version; the old bytes go to a buffer of their own, for the shadow; `data` is told nothing per row | [src/store2.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/src/store2.rs), [backing.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/backing.mjs) `tellLean` |
| A main thread that waits | Main thread | The kernel wakes the main thread only when it has taken since the last wake, in every mode, so the main thread waits for its wake instead of polling | [src/engine.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/src/engine.rs) `run`, [bm.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/bm.mjs) `rate` |
| Calls that bring their row | Main thread (the baseline page's way not asked) | Rust sends each call's row bytes and version up with the call; the app's function reads that row, made by the shaped decoder. No read through `data`, no wait for the fold | [src/engine.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/src/engine.rs) `O_ROWS` |
| The fairness rule | Main thread | A call holds its row's place in line. Its guard is tested when it arrives; a stale one is refused at once in Rust. Asks for a held row wait, in order, until the call's write is judged, or 64 steps | [src/engine.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/src/engine.rs) `one`, `release_row` |
| The shared state on its own cache line | Main thread | The state both threads share starts on a line of its own, away from the counts of the `Arc` every take clones | [src/engine.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/src/engine.rs) `Shared` |
| Notices carry the slot; `data` keys rows by slot number | Reads | With a listener, each notice carries its row's slot, and a change record's key is that number, not a new string | [src/store2.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/src/store2.rs), [backing.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/backing.mjs) `tell` |
| Rows made with the declared fields | Reads | With a listener, change records hold only the fields it reads (field `n` here) | [backing.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/backing.mjs), [make.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/make.mjs) `projector` |
| The shaped decoder | Reads | A whole row (a read by key, a call's row) is made by a decoder that knows the row's shape | [make.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/make.mjs) `Shaped` |
| Views that keep keys and projected values, and take prev from the change | Reads | The served views are sinks written so: a running sum, a filter that keeps keys, a top 10 with a reserve | [bm.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/bm.mjs) `SumD`, `FilterK`, `TopK` |
| The coalesced wake, a dial (`+cw`) | New here | While the kernel is busy, it wakes the main thread at most once in 200 µs; when it is idle (paced, between steps, or waiting for JavaScript to take) it wakes it at once | [src/engine.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/src/engine.rs) `WakeRule` |

**Not stacked**: the apply on a second thread (way 3: it does harm beside ways 1 and 2, and costs a core); prefetch instructions (5e: `unsafe` in the kernel, and no better than 5d); the event loop's own async handle as the wake (no cheaper); one wake per two steps (a dial for the latency budget; the coalesced wake does the same only while the kernel is busy); lean notices with a listener, fetching rows later (dearer than carrying them); a cache of whole made rows, lazy rows, a Proxy, JSON, text keys kept by slot (each cost more than it saved); binding the read buffers (about 50 ns a crossing); several groups (a deployment choice: it adds rate until one main thread is full).

## 2. Records a second, and where the time goes

| Records a second, flat out | 1,000,000 rows | Against the baseline | 10,000 rows | Against the baseline |
|---|---:|---:|---:|---:|
| The baseline | 1,054,324 | | 2,497,036 | |
| **The stacked form** | **3,472,891** | **3.29x** | **3,883,107** | **1.56x** |
| The stacked form, with the coalesced wake | 3,946,119 | 3.74x | 4,843,973 | 1.94x |
| The baseline, 10 % calls | 980,806 | | 1,931,451 | |
| **The stacked form, 10 % calls** | **2,758,243** | **2.81x** | **3,173,603** | **1.64x** |
| The stacked form, 10 % calls, with the coalesced wake | 3,068,257 | 3.13x | 3,676,282 | 1.90x |

*(measured, provisional; the median of five 10 s runs; the ranges are in [the readings](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/results/verdict.txt): the runs of one form spread by up to about 10 %)*

What the kernel thread does a record, flat out at a million rows *(measured, the median of five runs; the parts are timed inside each step)*:

| ns a record | The baseline | The stacked form | The stacked form, 10 % calls |
|---|---:|---:|---:|
| Making the writes (the network's part) | 105 | on the link thread (173) | on the link thread (198) |
| Judging the calls' writes, and the holds they end | 1 | 0 | 36 |
| Reading the asks and finding their rows | in judging | 90 | 90 |
| The test and the record (and sending calls up) | 274, all judging | 66 | 94 |
| Applying, with notices (and the calls' rows) | 549 | 80 | 95 |
| Committing and answering | 18 | 5 | 5 |
| **The kernel thread in all** | **947** | **242** | **319** |
| The kernel thread's share of its time in steps | 100 % | 84 % | 88 % |

- **The rate is the kernel thread's, as in every form before** *(measured)*. The stacked form's kernel thread does 242 ns of work a record at a million rows; the Rust side's stack did 242 too. With calls it does 32 % more: it judges the calls' writes, keeps the holds and copies each call's row up after the step.
- **The wake costs the kernel thread about a tenth of its time** *(measured; the cost a wake is arithmetic)*. The main thread takes a step in a few µs and is asleep again before the next, so without the dial the kernel woke it about 13,500 times a second, after nearly every step; with the dial, about 4,600. Its steps filled 84 % of its time against 90 % with the dial: about 7 µs of the kernel thread's time a wake. The dial gives back 14 % of the rate at a million rows (11 % with calls) and 25 % at ten thousand (16 % with calls).
- **At 10,000 rows the gain is smaller** *(measured)*: the slot store saves cache misses, and there are few at that size. And the stand-in's clients run up to four steps ahead on the link thread, so 12 % of their writes name a version already gone and are refused, against 1.3 % for the baseline, whose clients hear every answer before they write again *(counted)*. Records a second count only the writes taken.
- **With a served view the main thread sets the rate** *(measured)*: it is busy 95 to 97 % of the time telling `data` and running the sink (336 to 392 ns a record), and the kernel thread waits for it a quarter of the time.

## 3. The batch, and the wake

Paced at 50,000 writes a second, three 60 s runs, the 99th percentile over every batch *(measured, provisional)*:

| 1,000,000 rows | p99, the window | p99 with the wake | Median, the window | Median with the wake | The wake alone: p50 / p99 | Windows over 0.3 ms, a run |
|---|---:|---:|---:|---:|---|---|
| The baseline | 0.136 ms | 0.201 ms | 0.054 to 0.062 ms | 0.071 to 0.081 ms | 0.013–0.016 / 0.055–0.061 ms | 21, 12, 21 |
| **The stacked form** | **0.021 ms** | **0.059 ms** | 0.005 ms | 0.018 to 0.019 ms | 0.013–0.014 / 0.043–0.052 ms | 1, 0, 0 |
| The baseline, 10 % calls | 0.231 ms | 0.297 ms | 0.098 to 0.108 ms | 0.116 to 0.126 ms | 0.013–0.016 / 0.063–0.072 ms | 88, 46, 67 |
| **The stacked form, 10 % calls** | **0.067 ms** | **0.109 ms** | 0.019 to 0.021 ms | 0.035 to 0.036 ms | 0.013 / 0.051–0.054 ms | 12, 9, 13 |

At 10,000 rows: the baseline 0.127 and 0.261 ms; the stacked form 0.021 and 0.059; with calls 0.215 and 0.328 against 0.067 and 0.132 *(measured)*. No collection pause fell inside a window in any paced run *(counted)*. Every run held 50,004 writes a second by the kernel thread's own clock, and was complete *(counted)*.

- **With nothing listening, the window is the take alone** *(measured)*: 0.005 ms at the median, 0.021 at the 99th percentile. The notices are lean and `data` is told nothing per row; reads go to Rust and show the rows as of the last take.
- **With calls, the window is the calls** *(measured)*: about 26 a batch, each made from the bytes that came up with it, its function run and its write encoded, and one crossing to hand them down: 0.019 to 0.021 ms at the median. The main thread's page measured 0.089 ms at the 99th percentile for its stack; here 0.067.
- **The wake is now most of the batch** *(measured)*: 0.013 to 0.014 ms at the median, and 0.04 to 0.05 at the 99th percentile, about the same as the baseline's. With it counted, the stacked form's batch is 0.059 ms (0.109 with calls), a fifth and a third of the line.
- **The fairness rule cost nothing measurable at this load** *(counted)*. At a million rows, about 430 calls of 299,263 in each run were refused at once in Rust and about 50 asks waited behind a call; no call that went up had its write refused, in JavaScript or in Rust. At 10,000 rows 35,000 calls a run were refused at once: the stand-in's clients, four steps ahead, named versions already gone; the baseline refused 7,500 in JavaScript. So at 10,000 rows about 12 % fewer calls reach JavaScript than in the baseline (264,000 against 299,263 a run), and the windows there hold fewer calls; at a million rows it is 0.1 % *(counted)*.

## 4. Cores, memory and garbage collection

**Cores** *(measured: the system's count of each thread's time)*:

| 1,000,000 rows | Flat out: main | Kernel | Link | All threads | Rust's work a record | Paced: the process |
|---|---:|---:|---:|---:|---:|---:|
| The baseline | 0.99 (it polls) | 0.99 | | 1.98 to 2.00 | 947 ns | 0.104 to 0.109 |
| The stacked form | 0.08 | 0.98 to 0.99 | 0.98 | 2.05 to 2.06 | 242 + 173 ns | 0.109 to 0.112 |
| The stacked form, with the dial | 0.04 to 0.05 | 0.97 to 0.99 | 0.98 to 0.99 | 2.00 to 2.02 | 228 + 165 ns | (as above) |
| The baseline, 10 % calls | 0.97 to 0.98 | 0.99 | | 1.97 to 1.98 | 1,018 ns | 0.118 to 0.122 |
| The stacked form, 10 % calls | 0.19 to 0.22 | 0.98 to 0.99 | 0.98 to 0.99 | 2.17 to 2.19 | 319 + 198 ns | 0.127 to 0.130 |

- **Flat out, both take about two cores, for different work** *(measured)*. The baseline's main thread polls without rest; the stacked form's waits, and its link thread spins when it is four steps ahead, as built (a real link thread waits on its sockets). For a million records, the stacked form's Rust threads work 0.42 core-seconds against the baseline's 0.95, and its main thread 0.01 against 0.15 *(arithmetic on the measured ns a record)*.
- **Paced, the stacked form takes about the cores of the baseline** *(measured)*: 0.11 a process. Its main thread takes 0.009 to 0.010 cores against 0.020 to 0.022; its link thread yields for up to 200 µs before it blocks each step, which the Rust side's page priced at about 0.06.
- **With a served view, the stacked form takes more cores than the baseline** *(measured)*: flat out, 2.76 to 2.82 against 1.99 to 2.37 for the running sum, since its main thread, its kernel thread and its link thread are all busy. It does less work a record (about 800 ns on all threads against about 1,600), at three times the rate *(arithmetic on the measured ns a record)*.

**Memory** at a million rows, after setup and 3 s flat out, then full collections *(measured, one run each)*:

| 1,000,000 rows | Rust holds | The process | The heap | In huge pages |
|---|---:|---:|---:|---:|
| The baseline | 152 MB | 340 MB | 41.6 MB | |
| The stacked form | 145 MB | 318 MB | 41.5 MB | 138 MB |
| The baseline, 10 % calls | 152 MB | 333 MB | 41.8 MB | |
| The stacked form, 10 % calls | 145 MB | 306 MB | 41.6 MB | 138 MB |
| The baseline, a running sum | 152 MB | 601 MB | 37.5 MB | |
| The stacked form, a running sum | 145 MB | 481 MB | 41.7 MB | 138 MB |

The slot store holds 128 bytes a row and 16 of index; the baseline's store held 136 with its shadow and its judge 16 more *(counted by the addons)*. The process sizes hold memory the collector freed and the system was not given back, so they read high and vary; the heap is the reliable figure *(reasoned, as the reads page found)*.

**Garbage collection** *(measured)*: flat out at a million rows, 25 to 38 ms in each 10 s against the baseline's 84 to 91; with the dial, none. Without the dial the longest pause of each run was 13 to 29 ms, against 0.7 to 1.7 ms for the baseline, and with it no pause at all; more wakes leave more garbage on the main thread *(the cause not traced)*. With a served view, 527 to 611 ms in each 10 s, at three times the baseline's rate. Paced, no pause fell inside a window in any form. Between windows, at a million rows, the stacked form's longest pause in each run was a full collection of 29 to 39 ms (two or three a run), and the baseline's a minor one of 7 to 30 ms; the reading with the wake leaves pauses between windows out, for both *(measured)*.

## 5. Served views

Each view is built over every row before the runs and kept up to date by every commit. What serving it adds is its form's mean window less the same addon's form with nothing listening, in the same runs, per batch and per changed row *(measured, provisional)*:

| 1,000,000 rows | Records a second | p99, the window | p99 with the wake | Serving it adds, a changed row | As the reads page read it |
|---|---:|---:|---:|---:|---:|
| The baseline, a running sum | 965,453 | 0.398 ms | 0.474 ms | 549 ns | 549 ns |
| **The stacked form, a running sum** | **2,845,203** | **0.226 ms** | **0.288 ms** | **409 ns** | **179 ns** |
| The stacked form, a filter that keeps keys | 2,315,760 | 0.322 ms | 0.374 ms | 711 ns | 481 ns |
| The stacked form, a top 10 with a reserve of 40 | 1,462,021 | 0.397 ms | 0.448 ms | 908 ns | 678 ns |
| The stacked form, `data` 4's own `sum('n')` | 1,495,652 | 0.371 ms | 0.433 ms | 874 ns | 644 ns |

At 10,000 rows, the running sum: the baseline 0.379 ms (0.476 with the wake) and 551 ns a changed row; the stacked form 0.184 ms (0.304) and 385 ns, or 143 ns as the reads page read it *(measured)*.

- **"Serving it adds" is the whole cost of serving a view in the stacked form** *(reasoned)*: with nothing listening the notices are lean and nothing is told, so the view brings back full notices, telling `data`, making the projected rows and the sink's own work. The reads page subtracted the baseline's window, which already told `data` with full notices; read its way, the stacked running sum adds 179 ns a changed row against that page's 207 for the same ways.
- **A running sum passes P4's batch line at a million rows, both ways** *(measured)*: 0.226 ms, and 0.288 with the wake. At 10,000 rows it is 0.304 with the wake, just over.
- **Views that keep a table per row do not, yet** *(measured)*: the filter 0.322 ms, the top 10 0.397, `data` 4's `sum` 0.371. Each keeps a `Map` or a `Set` keyed by slot number, which a changed row must update. They are 3 to 13 % under the reads page's own readings of the same views.
- **With a view, one main thread sets the rate** *(measured)*: 1.5 to 2.8 million records a second, its whole core.

## 6. A first read by key

Through `data`'s own `get`, in a random order: ns a read, the median of three runs *(measured, provisional)*:

| ns a read | 10,000: first | 10,000: again | 1,000,000: first | 1,000,000: again |
|---|---:|---:|---:|---:|
| `data` 4's own object row, keyed by text | 43 | 44 | 333 | 368 |
| The baseline: one crossing, P4's decoder | 620 | 677 | 1,317 | 1,253 |
| **The stacked form: one crossing, the slot store, the shaped decoder** | **377** | **368** | **984** | **931** |
| The stacked form, read by a reader that holds the slot | 256 | 239 | 496 | 529 |
| A key that is not there: the crossing and Rust's lookup alone | 142 (247 for the baseline) | | 171 (170) | |

- **The stacked form reads a row by key 25 % faster than the baseline at a million rows, and 39 % at ten thousand** *(measured)*. The slot store finds the row with fewer misses, and the shaped decoder makes it faster. It is still three times `data`'s own read at a million rows: the row is behind a crossing and misses in Rust's index and slot *(the cause reasoned)*.
- **A reader that holds the slot pays half** *(measured)*: 496 ns at a million rows. That reader is a view or a change record (with `data` keyed by slot number), not app code with a text key.

## How it was checked

All *(checked)*, on the final build ([the check](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/results/check.txt), `run.sh check`: 28 checks pass, 9 of 9 planted mistakes seen).

- **A plain model of the whole path, in lockstep.** P4-rust-judge's model, as the main thread's page taught it the fairness rule: each kernel step runs on the main thread, so the order is fixed; `data` is told only every fourth step, and on odd steps the calls' writes reach Rust a step late. Every row (read whole with P4's decoder, and through `data` with the shaped decoder), every version (at Rust's log end and as `data` holds it) and every count equal the model's: writes taken and refused from the network and from JavaScript, calls in, calls sent up, calls refused at once, asks held, holds ended by the clock. Plain and with calls, at 10,000 and 500 rows (512,000 writes each) and at a million (128,000), and with holds that end after one step and after two.
- **Reads between folds see what `data` was last told.** Every third step the check reads 64 rows from Rust and compares them with the rows as the model last folded them. With lean notices, the old bytes kept for the shadow must give them.
- **The served views.** In lockstep, with `data` told every fourth step, so a commit holds four steps and some rows change more than once in it. A sink keeps a copy of field `n` of every row as `data` was told it, checks each change record's prev against it, and takes the new value from the change record; between folds, reads through `data` by slot number must equal the copy. At the end every row, the copy and the view (the sum, the filter's keys, the top 10, and `data` 4's own `sum`) equal a fresh read of every row from Rust. At 10,000 and 500 rows (256,000 writes each), and the sum at a million (51,200). The baseline's view path in this harness passes the same check.
- **The kernel on its own thread.** Flat out, the main thread waiting for its wake, with and without the coalesced wake: the judge's audit of every write, replayed, shows every write taken named its row's version just then, and every write refused named another; the versions in Rust and in `data` agree; with a view, the sum equals a fresh read. At 500 and 10,000 rows, 4,000 steps each.
- **The checks can fail.** Nine planted mistakes each make one fail: the judge reads the version as last applied, not at the log end (lockstep and threaded); Rust trusts JavaScript's test of a call's guard while holds end by the clock (lockstep and threaded); the fold loses every 97th field write; the hold lets its row's writes through; reads ignore the shadow (new here: lean notices keep the shadow's old bytes apart); one change a commit is not told to `data`, under the running sum (it throws) and under the filter.
- **The addon's own tests**: 22, one new (lean notices carry no bytes, reads keep the shadow, a notice carries its slot, the full pass gives every row). The lints and the format check are clean. Every `unsafe` block says why it is sound; none is in the kernel's code.
- **The ways change no outcome.** With no calls, the counts are P4's own: 495,385 records at 10,000 rows and 395,397 at 500, as every page before found. With calls, 493,622 and 373,526, as the main thread's page found for its stack.

## How it was measured

- **The same box, Node and `data` as the three pages** *(checked by reading the run files)*: the cloud box with 4 cores and 15 GB, Node 22.23.5, `data` 4 at `63fea66`.
- **The baseline in turn.** The baseline is P4-rust-judge's own addon, built from its folder unchanged, with its own backing, run by this folder's harness ([bm.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/bm.mjs)), as the Rust side's page ran it. For each run number and size, every form ran once, the baseline first ([run.sh](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/run.sh) `lines`): 95 rate runs, then 45 paced runs. Each run is its own Node process under a lock that keeps other timed or heavy work off the box, and first waits until the box is quiet. Beside each run the rest of the box was busy at most 0.25 cores *(measured, the box's own count)*.
- **Records a second** (P4's rate line): the kernel thread runs flat out (it waits only when 16 committed batches wait for JavaScript); 2 s of warm-up, then 10 s counted; records told to `data` over the wall time; the median of five runs. The baseline's main thread polls without rest, yielding to the event loop every 64 polls, as P4's loop does. The stacked form's main thread waits for its wake, then takes until nothing is left.
- **Main-thread time per batch** (P4's batch line): the kernel thread makes 256 writes every 5.12 ms for 60 s (11,719 steps), judges, commits and applies them, and wakes the main thread. The 99th percentile over every batch of three runs, read from buckets of 0.5 µs, as P4's verdict reads it ([judge.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/judge.mjs)). A pause inside a window counts in it. A window that held two steps counts once, at its full time (at most 23 a run).
- **Two readings of each batch.** *The window*, as P4-rust-judge read it: from the wake's first line of JavaScript to its last. *With the wake counted*: the window plus the event loop's busy time since the callback before it, from the loop's own idle time (Node's `eventLoopUtilization`, read as the wake's callback starts), less any collection pause that fell there. No timer runs during a paced run: the wakes say when the last step was taken.
- **Cores**: in rate runs, each thread's CPU time from the system's own count (`/proc/self/task/*/schedstat`), by kind of thread (the main thread; the kernel and link threads, by name; the baseline's unnamed threads, made after its addon loaded; Node's and V8's others). In paced runs, the process's CPU time (threads that ended included) and the main thread's.
- **Garbage collection**: Node's own record of each pause, in every timed run.
- **Memory** (`run.sh memory`): after setup and 3 s flat out, then full collections, at a million rows; the heap, the process, the huge pages it holds, and Rust's own count of what it holds.
- **A first read by key** ([reads.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/reads.mjs), `run.sh reads`), as the reads page read it: through `data`'s own `get`, in a random order, a first read of each row and then a read again; at 10,000 rows every row 20 times over, at a million rows 200,000 rows after 20,000 others; three runs, the median.
- **One set of runs, on the final build.** A first set was stopped after 20 rate runs, when the coalesced wake was added; those runs are not kept. The final build adds only comments since *(checked by reading the difference)*.
- **A second reading** *(measured, provisional; not in the result files)*. A second reader built the same code again and ran one more rate run and one more paced run of each form at a million rows, in turn, under the same lock. Records a second: the baseline 998,448 and the stacked form 3,642,495 (3.65 times); with calls 913,774 and 2,752,361; with the dial 3,898,194, and 2,956,646 with calls. The batch at the 99th percentile, as the window and with the wake: the baseline 0.141 and 0.203 ms, the stacked form 0.023 and 0.057; with calls 0.232 and 0.305, against 0.069 and 0.116. Each is within 7 % of the kept readings, or 0.002 ms. The baseline with calls read 0.305 with the wake: it sits at the line. Two more rounds ran the baseline in its own page's harness beside this one: 972,468 and 1,052,662 records a second there, 894,598 and 1,036,587 here (8 % and 2 % under, within the runs' spread), and the stacked form 3,543,308 and 3,509,609. Against the baseline's own harness, the stacked form is 3.3 to 3.6 times. That harness's paced run read 0.136 ms, as here.

## What is not checked, and what is left open

- **The time bars.** Provisional (V5-41). The quiet machine must time them again, in this form.
- **One built-in check only**, as in every page before: the `version` guard. The other checks V5-42 moves to Rust (exists or absent, a lock token, expiry, a resend, the checks that read a row's value) read facts the slot keeps beside the version, or the value in the slot *(reasoned)*; none was built.
- **The commit is instant**: no Raft, no disk, no network. With Raft, a call holds its row for at least a round trip, and plain writes to that row wait as long *(reasoned)*.
- **The stand-in network.** The link thread makes the clients' writes up to four steps ahead of the kernel and hears their answers late. At 10,000 rows more of their writes and calls name a version already gone and are refused (12 % of writes, against 1.3 % for the baseline) *(counted)*; records a second count only the writes taken. As built, the link thread yields in a loop when it is ahead, so it shows most of a core flat out; a real link thread waits on its sockets.
- **Judging in place is the leader's.** A follower applies from the log's bytes and still parses each record and finds its row; that apply was not timed. A slot must not move or be reused between judging and applying *(reasoned, from the Rust side's page)*.
- **The slot store's growth.** No row is added or removed in the runs, so the slot table never grows; growing copies every slot. Rows over 87 bytes with their key move to a buffer of their own: tested, not timed.
- **Keys as slot numbers** need a design for restarts, snapshots and slot moves, which number rows anew. App code that names a row by its text key still crosses to Rust.
- **Lean notices need `data` 5 to know whether anything listens**, and to switch at the next take when a listener comes or goes; the probe decides at setup.
- **The fairness rule is the simplest one**: one call's own row, one call at a time, a clock counted in steps, a small sorted map of holds.
- **The coalesced wake delays the fold by up to 200 µs while the kernel is busy**; paced, it changes nothing. Its size belongs to the latency budget (PERF-08's split), not to a fixed rule. A real kernel would also wake JavaScript before it blocks on its links; here it blocks only on the stand-in's channel, which runs ahead.
- **Served views that keep a table per row** (a filter, a top 10, `data` 4's `sum`) still go over the batch line at a million rows. The views are sinks written as `data` 5's operators should be, not `data` 5's operators; one row shape; no client egress.
- **One group, one main thread.** The Rust side's page found two groups fill one main thread; with views that point comes sooner.
- **As in every page before**: one row shape and one key shape, keys spread evenly, Node 22 on Linux in a virtual machine.

## How to run it again

From the repo root. It needs Rust with the pinned toolchain, Node 22.18 or later, and a checkout of `data` at `63fea66`.

    sh probes/p4-perf/best/run.sh build                      # both addons and the 22 tests
    DATA_DIR=<data> sh probes/p4-perf/best/run.sh check      # ends `ok p4-perf-best check: 28 checks pass; 9 of 9 planted mistakes seen`
    DATA_DIR=<data> sh probes/p4-perf/best/run.sh lines      # P4's two lines for every form, in turn, about 75 minutes
    DATA_DIR=<data> sh probes/p4-perf/best/run.sh reads      # a first read by key
    DATA_DIR=<data> sh probes/p4-perf/best/run.sh memory     # memory at a million rows
    sh probes/p4-perf/best/run.sh judge                      # the readings and tables (results/verdict.txt)

`WORK=<scratch dir>` puts the builds elsewhere. On a shared machine `HEAVY=<a lock wrapper>` and `TIMING=<a lock wrapper>` wrap the builds and checks, and each timed run. The kept files: [the runs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/results/timing.jsonl), [the readings](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/results/verdict.txt), [the reads](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/results/reads.jsonl), [memory](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/results/memory.jsonl), [the check](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/results/check.txt).

## The size

Code lines, with blank lines, comments and unit tests left out *(counted)*:

| Part | Code lines | From |
|---|---:|---|
| The kernel's step and its threads, the fairness rule, the link thread, the wake rule ([src/engine.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/src/engine.rs)) | 834 | The Rust side's 675; the second apply thread taken out; the hold, the answers by who hears them and the wake rule added |
| The judge, the asks and the stand-in network ([src/judge.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/src/judge.rs)) | 365 | The Rust side's 345; the answer to a write that waited, hashed values |
| The slot store ([src/store2.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/src/store2.rs)) | 625 | The Rust side's 587; lean notices, the slot in a notice, the full pass, a planted mistake; prefetch taken out |
| What a store gives the kernel, memory advice ([src/rows.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/src/rows.rs), [src/os.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/src/os.rs)) | 61 | The Rust side's 63 |
| The boundary with Node ([src/lib.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/src/lib.rs)) | 715 | The Rust side's 683; the wake rule, the count of notices, the full pass |
| The baseline's store, the commit and values ([src/store.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/src/store.rs), [src/kernel.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/src/kernel.rs), [src/value.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/src/value.rs)) | 1,128 | The Rust side's, unchanged (the slot store uses the record's parser and the notices' flags from store.rs) |
| The addon's tests | 520 | 22 tests, one new |
| The backing seam ([backing.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/backing.mjs)) | 269 | The reads page's, cut to the ways stacked, with the main thread's lean tell |
| Making rows ([make.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/make.mjs)) | 185 | The reads page's, cut to the shaped decoder and the projection |
| The bytes ([codec.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/codec.mjs)) | 267 | P4's, unchanged |
| The main thread, the views, P4's lines, the model and the checks ([bm.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/bm.mjs)) | 1,214 | The main thread's harness, with the Rust side's count of cores and the reads page's views and view check |
| A first read by key ([reads.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/reads.mjs)) | 97 | Cut from the reads page's |
| The verdict and the run script ([judge.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/judge.mjs), [run.sh](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/run.sh)) | 306 | New |

# P4-perf: the main thread

**Finished; this page is its record.** Its code and raw runs left the tree: they are in git [at 06104b4d](https://github.com/pemrouz/fero/tree/06104b4d/probes/p4-perf/main).

The owner chose V5-42: on servers, Rust holds the rows as bytes, Rust's kernel runs the built-in checks as writes arrive, and JavaScript judges only the writes that run app code, which Rust tests again at the log end. The measured baseline is [P4-rust-judge](../../p4-rust-judge/README.md)'s form B-R: at a million rows, 896,088 records a second and 0.156 ms a batch at the 99th percentile; with 10 % method calls, 792,229 and 0.245 ms, a thin margin.

This page looks for more speed on the **main thread**: its time per batch, with plain writes and with 10 % method calls. It tries four ways, each alone against the baseline, run in turn on the same box, and then stacked. It keeps BUILD 4.1 as V5-42 amended it: Rust never makes a JavaScript row, never runs a view and never runs app code. It changes no reading and no verdict.

Some words used here. A **step** is what the stand-in for the kernel does with one batch of 256 arriving writes: judge, commit, apply. The **take** is the main thread's one crossing into Rust that collects what the steps since the last take left. A **notice** says which row a committed record changed. **Telling `data`** is handing those changes to `data`, so its operators and sinks can see them. A **listener** is an operator or sink attached to a source. The **wake** is the kernel thread calling the main thread to say a step is done. The **window** is the main thread's work for one wake, from its first line of JavaScript to its last. A **method call** (a **call**) is a write that runs app code: it goes up to JavaScript, the app's function makes a write, and the write comes back down.

**Every time on this page is provisional.** It was taken on a shared cloud box with 4 cores, not on the quiet machine (V5-41). Timed runs took the box alone, one at a time, under a lock. Each claim is marked: *(measured)* a run here gave the number, *(counted)* counted from files or runs, *(checked)* compared or proven by a run or a test, *(reasoned)* argued and not run.

## The answer

**There is room, and most of it is in telling `data`.** With nothing listening to the source, as in P4's reading, the main thread need not tell `data` row by row at all. With that, calls that bring their row, the fairness rule and a main thread that waits instead of polling, the main thread's batch at a million rows falls from 0.287 to 0.089 ms at the 99th percentile with 10 % calls, and from 0.344 to 0.197 ms with the wake counted *(measured, provisional)*. The rate does not move beyond the box's noise: the Rust thread sets it.

1. **Telling `data` is most of the main thread's batch, and with nothing listening it can go** (section 3). Lean notices (key and version only), with nothing told per row while nothing listens: plain writes at a million rows, 0.028 ms a batch at the 99th percentile instead of 0.158 (the median 0.005 instead of 0.066), and 0.070 instead of 0.217 with the wake counted *(measured)*. The notices shrink from about 19,400 bytes a batch to 2,500, and the Rust thread copies less *(counted)*. With a listener, the bytes are needed, and fetching them later costs more than carrying them: with a sink that reads every changed row, 0.378 ms at the 99th percentile when fetched, against 0.278 when carried *(measured, the side ways)*. So the notices should be lean only while nothing listens.
2. **The wake costs the main thread about 0.013 ms at the median and 0.04 to 0.12 ms at the 99th percentile** *(measured: the batch with the wake counted, less the window)*. Counted, it puts the baseline with calls over P4's batch line: 0.344 ms *(measured)*. An async handle of the event loop's own is no cheaper than Node's thread-safe function: 0.210 ms at the 99th percentile with the wake counted, against 0.217 *(measured)*. One wake per 2 or 4 steps cuts the cost per batch, to 0.181 and 0.144 ms at the 99th percentile with the wake counted, against 0.217 *(measured, the side ways)*, but each window holds 2 or 4 batches and `data` learns of a commit up to 1 or 3 steps later. In the flat-out runs, a main thread that waits for its wake instead of polling frees a core: the process takes 1.22 to 1.26 cores instead of 1.98 to 1.99, 1.03 to 1.04 with lean notices *(measured)*, at the same rate within noise.
3. **Calls that bring their row** (section 4): the reads through `data` (0.043 ms a batch) go *(measured)*; the batch with calls falls from 0.287 to 0.218 ms at the 99th percentile, and from 0.344 to 0.285 with the wake counted, at the line, not judged here *(measured)*. Run in turn with the baseline, the rate does not rise: 814,750 against 826,256 *(measured)*; P4-rust-judge's 27 % gain was not taken in turn.
4. **The fairness rule** (section 5): a call holds its row's place in line. In the 500-row stress, Rust took the writes of 70.0 to 70.6 % of the calls, against 29.8 to 31.8 % without the rule, and of every call that went up *(measured, three runs each)*. The rest named a version already gone when they arrived and were refused at once in Rust, with no trip to JavaScript. The cost falls on plain writes to busy rows: in the stress 8 to 10 % fewer were taken, and at 10,000 rows flat out the rate fell 14 % (1,503,910 against 1,739,088) *(measured)*. At a million rows, and at the paced load, it costs nothing measurable; 150 writes in three minutes waited one step *(counted)*.
5. **What I would stack: lean notices, calls that bring their row, the fairness rule, and a main thread that waits** (section 6). Measured stacked, with 10 % calls at a million rows: 854,175 records a second, 0.089 ms a batch at the 99th percentile (0.197 with the wake counted), and 1.10 to 1.11 cores flat out *(measured)*. The baseline with calls, run in turn: 826,256 and 0.287 ms (0.344 with the wake), and 1.95 to 1.98 cores. One wake per two steps on top gives 0.137 ms a batch with the wake counted, at the cost of a later fold *(measured, the side ways)*.
6. **BUILD 4.1 as amended holds in all four** *(checked by reading)*: Rust hands up keys, versions and bytes, never a JavaScript row; it runs no view and no app code.

## Against P4's two lines, at a million rows

| Form | Records a second (median of 5) | p99 a batch: the window | p99 with the wake counted | Median window, with the wake | Cores, flat out |
|---|---:|---:|---:|---:|---:|
| Baseline B, its own code (`orig:B`) | 974,489 | 0.169 ms | (not read) | 0.066 to 0.067 ms | |
| Baseline B, this harness (`B`) | 929,205 | 0.158 ms | 0.217 ms | 0.066 to 0.068; 0.077 to 0.080 | 1.98 to 1.99 |
| Waiting, not polling (`B+wait`) | 968,555 | | | | 1.22 to 1.26 |
| **Lean notices** (`B+lean`) | 937,013 | **0.028 ms** | **0.070 ms** | 0.005; 0.017 to 0.020 | 1.98 to 1.99 |
| Lean, and waiting (`B+lean+wait`) | 962,256 | | | | **1.03 to 1.04** |
| Baseline with calls, its own code (`orig:B-mix`) | 910,703 | 0.280 ms | (not read) | 0.114 to 0.120 | |
| Baseline with calls, this harness (`B-mix`) | 826,256 | 0.287 ms | 0.344 ms: **over the line** | 0.119 to 0.122; 0.132 to 0.135 | 1.95 to 1.98 |
| Calls that bring their row (`B-mix+rows`) | 814,750 | 0.218 ms | 0.285 ms | 0.092 to 0.099; 0.104 to 0.112 | 1.98 to 2.00 |
| The fairness rule (`B-mix+hold`) | 826,910 | 0.255 ms | 0.315 ms: **over the line** | 0.113 to 0.122; 0.125 to 0.135 | 1.97 to 1.99 |
| **The stack, with calls** (`B-mix+rows+hold+lean+wait`) | 854,175 | **0.089 ms** | **0.197 ms** | 0.026 to 0.029; 0.038 to 0.042 | **1.10 to 1.11** |

All *(measured, provisional)*, read as P4 was read ([the readings](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/main/results/verdict.txt)): records a second, the median of five 10 s runs after 2 s of warm-up; the 99th percentile over every batch of three 60 s runs at 50,000 writes a second, pauses inside a batch counted. Every form passes the rate line (500,000) with room, and every form passes the batch line (0.3 ms) as the window is read; with the wake counted, the baseline with calls and the fairness rule alone go over it. `+wait` changes only the flat-out runs, so those two rows have no paced reading of their own: their paced batches are those of `B` and `B+lean`.

At 10,000 rows the shape is the same *(measured)*:

| Form | Records a second | p99 window | p99 with the wake |
|---|---:|---:|---:|
| `orig:B` | 2,334,066 | 0.167 ms | |
| `B` | 2,190,141 | 0.167 ms | 0.285 ms |
| `B+wait` | 2,144,778 | | |
| `B+lean` | 2,191,304 | 0.026 ms | 0.064 ms |
| `B+lean+wait` | 2,227,750 | | |
| `orig:B-mix` | 1,946,648 | 0.281 ms | |
| `B-mix` | 1,739,088 | 0.257 ms | 0.355 ms |
| `B-mix+rows` | 1,949,583 | 0.212 ms | 0.325 ms |
| `B-mix+hold` | 1,503,910 | 0.278 ms | 0.365 ms |
| `B-mix+rows+hold+lean+wait` | 1,844,135 | 0.086 ms | 0.176 ms |

- **The rate is the Rust thread's** *(measured)*. Its thread was busy 99 to 100 % of the time in every polling form, and 91 to 96 % in the forms that wait. No way here is meant to raise the rate, and the medians differ by less than the runs of one form do (for example `B` at a million rows ran 854,595 to 987,518).
- **This harness's own baseline reads lower on the rate than the baseline's code, run in turn** *(measured)*: 5 % at a million rows (929,205 against 974,489) and 6 % at 10,000; with calls 9 % and 11 % (826,256 against 910,703, and 1,739,088 against 1,946,648). Its Rust thread spends more time a record in the apply when the main thread polls; even the feeder, whose code is unchanged, ran slower in some runs, so part of it is the box *(measured; the cause not found)*. Two earlier sets of these runs were set aside while it was looked into, and two causes were fixed: a take wrote a shared flag on every poll, and the shared state lay on the cache line of the counts of the `Arc` every take clones ([src/lib.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/main/src/lib.rs) says how). The gap that remains is not explained. The paced windows agree: 0.158 against 0.169 ms at a million rows, 0.167 against 0.167 at 10,000 *(measured)*. Every way is compared with both baselines.
- **Garbage collection** *(measured)*: flat out at a million rows, 75 to 85 ms in each 10 s for the baseline, 26 to 30 with lean notices, none at all with lean notices and waiting, 13 to 17 for the stack. Paced, no pause fell inside a window in any form but the stack, which had 1 or 2 a run of at most 0.68 ms.
- **50,000 writes a second held** in every paced run, by the kernel thread's own clock *(counted)*.

## 1. What was built

The code is in this folder. Nothing outside it changed. It is P4-rust-judge's form B-R, copied, with switches added. With every switch off it runs the baseline's path, with small changes *(checked by reading)*: the kernel's step judges each ask through one function, so the fairness rule can send an ask through it again, and notes who hears each answer; the state both threads share starts on a cache line of its own; and a paced take also reads the event loop's idle time. Run in turn, this harness's baseline reads 5 to 11 % under the baseline's own code on the rate, and about the same on the paced windows (see the notes under the readings).

**The addon** ([src/lib.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/main/src/lib.rs), [src/store.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/main/src/store.rs), [src/judge.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/main/src/judge.rs)): P4-rust-judge's crate, with:

- **Other wakes.** The kernel thread can wake JavaScript through Node's thread-safe function (the baseline's) or through an async handle of the event loop's own, whose callback calls the function. It can wake after every step or after every second or fourth, and only when JavaScript has taken since the last wake. It can wake in the flat-out runs too, so the main thread can wait instead of poll.
- **Lean notices.** A notice is then only its flags, the row's key and its new version. The bytes a row had before go to a buffer of their own, kept one take longer, and `fetch` hands JavaScript the new and old bytes of every row of the last take, in one crossing.
- **The event loop's idle time** with each take, so a batch's time can count the wake.
- **The fairness rule** (section 5), in the kernel's step.

**The main thread** ([pm.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/main/pm.mjs), [backing.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/main/backing.mjs)): P4-rust-judge's harness for form B-R, with each switch, a second reading of every paced batch (with the wake), the check's model taught the fairness rule, and a sink that reads every changed row.

The switches, named as the readings name them:

| Switch | What it changes |
|---|---|
| `B`, `B-mix` | Nothing: the baseline's forms B and B-mix |
| `+wait` | In the flat-out runs, the main thread waits for a wake instead of polling |
| `+uv` | The wake is the event loop's own async handle, not Node's thread-safe function |
| `+e2`, `+e4` | One wake per 2 or 4 steps |
| `+lean` | Lean notices while nothing listens to the source; then nothing is told per row |
| `+view` | A sink listens to the source and reads every changed row |
| `+fetch` | With `+lean` and a listener: lean notices still, with rows fetched when first read |
| `+rows` | Each call brings its row's bytes and version up from Rust |
| `+hold` | The fairness rule |

The fairness rule and the lean notices are built into the kernel's step and the store; the rest is the wake and the main thread's code. The size is at the end of this page.

## 2. The wake

The kernel thread wakes the main thread once a step (BUILD 2.2). P4-rust-judge's window left the wake out, and a second reader found it cost the event loop about 23 µs. Here every paced batch is read twice: the window, and the main thread's busy time from the end of one window to the end of the next, the pauses between windows left out ("with the wake counted"; see How it was measured).

- **The wake costs the main thread about 0.013 ms at the median** *(measured)*. With the wake counted, the median batch is 0.012 to 0.015 ms longer than the window in every form: 0.066 to 0.068 against 0.077 to 0.080 ms for `B` at a million rows, 0.005 against 0.017 to 0.020 for `B+lean`. The mean differs by 0.014 to 0.019 ms.
- **At the 99th percentile it costs more, 0.04 to 0.12 ms**, and it is noisy *(measured)*: `B` 0.158 against 0.217 ms at a million rows and 0.167 against 0.285 at 10,000; the stack 0.089 against 0.197.
- **Counted, it moves the baseline with calls over the batch line**: 0.344 ms at a million rows and 0.355 at 10,000 *(measured)*. P4-rust-judge's arithmetic guessed about 0.27 ms.
- **It is not Node's thread-safe function** *(measured, at a million rows)*: an async handle of the event loop's own, whose callback calls the function, gives 0.157 ms at the 99th percentile as the window and 0.210 with the wake counted, and 0.076 to 0.081 at the median with the wake; Node's thread-safe function gives 0.158, 0.217 and 0.077 to 0.080 (the readings; the side ways ran after them, not in turn). On the system's side a wake is two waits on the loop's poll and one read of its event counter *(counted with a system-call tracer, 781 wakes)*. The rest is the loop's own work around one callback, which starts cold after 5 ms idle *(reasoned)*.
- **Fewer wakes cut it** *(measured, at a million rows; the side ways, three 60 s runs each)*:

| Wakes | p99 a window | p99 with the wake, per window | Per batch | Median per batch, with the wake | The loop busy, ms a step |
|---|---:|---:|---:|---:|---:|
| One a step (`B`) | 0.158 ms | 0.217 ms | 0.216 ms | 0.077 to 0.080 ms | 0.090 |
| One per 2 steps (`B+e2`) | 0.285 ms | 0.363 ms | 0.181 ms | 0.068 to 0.072 ms | 0.074 to 0.080 |
| One per 4 steps (`B+e4`) | 0.500 ms | 0.578 ms | 0.144 ms | 0.066 to 0.072 ms | 0.076 |

  Per batch, two steps a wake save about 0.01 ms at the median and 0.04 at the 99th percentile; four save little more at the median. But a window then holds 2 or 4 batches, so the loop is shut to everything else for 0.36 or 0.58 ms at the 99th percentile, and `data` and the calls hear of a commit up to 5 or 15 ms later at this load *(reasoned from the step's 5.12 ms)*. With lean notices the window is so short that the wake is most of it; there, fewer wakes would save more in proportion *(reasoned)*.
- **A wake only when JavaScript has taken since the last** (what `+wait` uses): at 50,000 writes a second each step finds the main thread idle, so it would change nothing paced; it is what lets the flat-out runs wait without a flood of wakes *(reasoned)*. Waiting forms got 0.94 to 1.00 wakes a step flat out *(counted)*.
- **Waiting instead of polling, flat out** *(measured)*: the polling main thread takes a whole core (0.94 to 1.00 of one); waiting, it takes 0.22 to 0.26 of a core at a million rows (0.42 to 0.50 at 10,000), and 0.04 to 0.07 with lean notices. The process falls from 1.98 to 1.99 cores to 1.22 to 1.26, and to 1.03 to 1.04 with lean notices. The rate stays within noise: 968,555 against 929,205 at a million rows, 2,144,778 against 2,190,141 at 10,000. The Rust thread is then busy 91 to 96 % of the time in its steps, against 99 to 100 % *(measured)*; the rest is mostly the wake it now sends after each step, a system call each time *(reasoned)*.

## 3. Telling `data`

In form B-R, Rust applies each record to its rows and leaves a notice; the main thread takes the notices and tells `data`, as one commit, which rows changed. Nothing listens in P4's reading, so this work is for no one; it is still most of the batch.

**Where the batch goes** (paced 20 s, ms a batch, the mean, the median of three runs; the timers add a little to each part) *(measured, provisional; not the reading)*:

| Form | Rows | Take | Tell `data` | Calls: reads | Calls: the rest | Hand in | Median window | Median with the wake |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `B` | 1,000,000 | 0.006 | 0.067 | | 0.001 | | 0.072 | 0.086 |
| `B+lean` | 1,000,000 | 0.005 | 0.005 | | 0.001 | | 0.012 | 0.025 |
| `B-mix` | 1,000,000 | 0.006 | 0.069 | 0.043 | 0.014 | 0.001 | 0.126 | 0.139 |
| `B-mix+rows` | 1,000,000 | 0.006 | 0.069 | 0.002 | 0.026 | 0.001 | 0.099 | 0.112 |
| `B-mix+rows+hold+lean` | 1,000,000 | 0.005 | 0.005 | 0.002 | 0.028 | 0.001 | 0.038 | 0.051 |
| `B` | 10,000 | 0.006 | 0.064 | | 0.001 | | 0.067 | 0.081 |
| `B+lean` | 10,000 | 0.005 | 0.004 | | 0.001 | | 0.010 | 0.024 |
| `B-mix` | 10,000 | 0.006 | 0.066 | 0.033 | 0.014 | 0.001 | 0.113 | 0.128 |
| `B-mix+rows` | 10,000 | 0.007 | 0.066 | 0.002 | 0.024 | 0.001 | 0.096 | 0.110 |
| `B-mix+rows+hold+lean` | 10,000 | 0.005 | 0.004 | 0.002 | 0.028 | 0.001 | 0.035 | 0.049 |

**What telling costs, one rung at a time** ([tellparts.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/main/tellparts.mjs); µs a batch, walked hot, so lower than a paced window, which starts cold) *(measured, provisional)*:

| Rung | 10,000 rows | 1,000,000 rows |
|---|---:|---:|
| The take's copy of the notices alone | 1.3 | 1.0 |
| + walk each notice: flags, key length, version, skip the bytes | 5.7 | 4.5 |
| + make the key a string | 17.4 | 11.0 |
| + a change record per row | 18.7 | 18.8 |
| + into `data`'s map of pending changes, by key | 34.5 | 38.1 |
| The baseline's tell: + one `data` commit | 35.2 | 41.5 |
| Lean notices: the copy alone | 0.1 | 0.1 |
| Lean notices, walked | 2.1 | 1.6 |
| Lean notices, told with nothing listening | 0.2 | 0.2 |

The notices were 18,718 and 19,427 bytes a batch; lean, 2,053 and 2,541 *(counted)*.

- **The map of pending changes, by a fresh key string each time, is the largest part**: about 16 to 19 µs of 35 to 41 hot; making the key strings 6 to 12; the change records 1 to 8; walking the bytes 3 to 4; the commit itself 1 to 3 *(arithmetic on the ladder)*.
- **With nothing listening, none of it is needed** *(reasoned, then measured)*. `data` reads its rows from Rust, which shows them as of the last take, so a read sees what a commit would have shown. `+lean` tells `data` nothing per row while nothing listens: the tell falls from 0.067 to 0.005 ms a batch, and the batch from 0.158 to 0.028 ms at the 99th percentile *(measured)*.
- **Lean notices also help the Rust thread a little**: it no longer copies each row's new bytes into the notice *(measured: 618 against 642 ns a record in the apply at a million rows; within the box's noise)*.
- **With a listener the bytes are needed, and carrying them is cheaper than fetching them** *(measured, at a million rows; the side ways)*. With a sink that reads every changed row, notices that carry the bytes (`B+view`) give 0.278 ms at the 99th percentile (0.359 with the wake) and 0.141 to 0.154 at the median; lean notices with the rows fetched in one crossing when first read (`B+lean+fetch+view`) give 0.378 ms (0.450) and 0.179 to 0.202. The fetch reads 256 rows cold on the main thread's crossing, where the Rust thread had them in its cache when it applied them *(reasoned)*. So lean notices are only for while nothing listens; with a listener the notices should carry the bytes, as today. That is what `+lean` does: the probe decides at setup, since its sink is attached there; a server would switch at its next take *(reasoned)*.
- **What a listener costs**: one sink that reads every changed row adds 0.073 to 0.088 ms a batch at the median at a million rows, about 0.3 µs a row made from bytes and read, and 0.12 ms at the 99th percentile *(measured: `B+view` against `B`; 2,999,649 rows read in 11,714 commits a run)*. That is V5-42's "a served view pays to make each changed row from bytes", measured.
- **Change records batched** are not tried: `data` 4 takes one change record per row into a map by key. One batch object per take, with keys as numbers and rows made only for the operators that read them, would cut the map and the strings, the two largest rungs; that is `data` 5's to design *(reasoned)*.

## 4. Calls that bring their row

In the baseline, each call waits until the fold has reached the step it came in, then its app function reads the row through `data` (one crossing into Rust and a row made from bytes) and its version. With `+rows`, Rust sends the row's bytes and version up with the call, as the row stands once its step is applied, which is the row `data` will hold once told of that step. This is P4-rust-judge's B-mix-rows, measured again in turn with the baseline.

- **The reads go, and with them the wait for the fold** *(measured)*: reads 0.043 ms a batch at a million rows (0.033 at 10,000) become 0.002; making the rows from the bytes that came up adds 0.010 to 0.012 to the rest of the call's work. The calls cost the batch 0.029 ms instead of 0.058 at a million rows *(arithmetic on the parts)*.
- **The batch** *(measured)*: 0.218 ms at the 99th percentile against 0.287 at a million rows; 0.285 with the wake counted against 0.344, at the line, not judged here. At 10,000 rows: 0.212 against 0.257, and 0.325 against 0.355 with the wake, still over.
- **The rate does not rise when run in turn** *(measured)*: 814,750 against 826,256 at a million rows; 1,949,583 against 1,739,088 at 10,000, inside the runs' spread (1,483,283 to 2,091,999). P4-rust-judge's 1,007,531 against 792,229 was not taken in turn.
- **The same calls are refused** *(counted, paced)*: at a million rows 255 calls of 897,789 refused in JavaScript in both; at 10,000 rows 22,598 against 22,599. Each names a version that a write in the same step replaced, before the call came or after it (section 5).
- **The trade-off** *(reasoned)*: the function reads its own row from the bytes that came up, not through `data`'s `get`; another row it reads still costs a read through `data`.

## 5. The fairness rule

**Why calls starve.** A plain write is judged the moment it arrives. A call must go up, run, and come back; by then a plain write that came after it may have moved its row, and the call's write is refused. On a hot row this repeats. P4-rust-judge saw it in a stress (500 rows, flat out): Rust took the writes of 36 of 101,865 calls with rows as `data`'s objects, and of 30,923 with rows as bytes.

**The rule, as simple as I could make it: a call holds its row's place in line.**

1. When a call arrives, Rust tests its guard at once (it is a built-in check). If it names a version already gone, the call is refused there, with no trip to JavaScript.
2. Else the call goes up and **holds its row**. A plain write or another call that arrives for that row waits in the row's queue, in the order it came. Writes to other rows go on.
3. When the call's write comes back (or JavaScript's refusal), Rust judges it, as every write, at the log end. Then the row is free, and the asks that waited are judged in order; a call among them holds the row again.
4. A hold ends after 64 steps in any case (about 0.3 s paced), and its queue is judged then. So a stalled main thread holds no row for long.

This is arrival order per row: each ask is judged as if at the moment it came. The kernel keeps one flag a row and a small map of the rows held ([src/lib.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/main/src/lib.rs), `one`, `release_row`).

**The stress** (500 rows, flat out, 4,000 steps, the kernel on its own thread, three runs each; [the runs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/main/results/stress.jsonl)) *(measured)*:

| Form | Calls whose write Rust took (of 101,865) | Refused in JavaScript | Refused in Rust after the round trip | Refused at once in Rust | Plain writes taken | Plain writes refused | Asks that waited, mean steps |
|---|---:|---:|---:|---:|---:|---:|---:|
| `B-mix`, the baseline | 30,394 to 32,361 (29.8 to 31.8 %) | 43,441 to 44,518 | 26,063 to 27,300 | | 716,132 to 716,831 | 205,304 to 206,003 | |
| `B-mix+rows` | 35,032 to 36,224 (34.4 to 35.6 %) | 39,150 to 39,211 | 26,430 to 27,683 | | 714,762 to 715,162 | 206,973 to 207,373 | |
| `B-mix+hold` | 71,260 to 71,903 (70.0 to 70.6 %) | 0 | 0 | 29,962 to 30,605 | 642,254 to 648,276 | 273,859 to 279,881 | 73,821 to 82,509; 2.7 to 4.3 |
| `B-mix+rows+hold` | 71,867 to 72,194 (70.5 to 70.9 %) | 0 | 0 | 29,671 to 29,998 | 647,633 to 650,755 | 271,380 to 274,502 | 70,104 to 74,764; 3.1 to 3.5 |
| The stack | 72,551 to 72,789 (71.2 to 71.5 %) | 0 | 0 | 29,076 to 29,314 | 654,341 to 656,160 | 265,975 to 267,794 | 62,179 to 64,970; 1.9 to 2.2 |

- **Every call that goes up has its write taken** *(measured, and checked by the model at 500 and 10,000 rows)*. The 28 to 30 % refused named, when they arrived, a version already gone: their callers had not yet heard of a write before them. No rule can take those without running the app again on newer rows; they are refused at once now, and cost JavaScript nothing.
- **The cost falls on plain writes to the held rows** *(measured)*: in the stress, 8 to 10 % fewer plain writes were taken. A write that waited behind a call and named the version the call replaced is refused, where before it would have won. That is the trade: on a contested row, the one that came first wins, call or not.
- **At a normal load it costs almost nothing** *(counted, the paced runs, three minutes each)*. At a million rows, 150 asks waited behind a call, one step each, and 147 calls were refused at once instead of in JavaScript. At 10,000 rows, 11,362 asks waited one step on average; Rust took 884,022 calls' writes instead of 873,969, as 13,692 calls were refused at once and none after a round trip, against 22,599 refused in JavaScript and 1,143 more in Rust after the round trip before (78 a run were still up when it ended).
- **Flat out at 10,000 rows it costs the rate** *(measured)*: 1,503,910 against 1,739,088 (14 %), with the Rust thread at 663 ns a record against 573. Flat out, the kernel runs up to 16 batches ahead of JavaScript, so hundreds of rows are held at once, and their queues are copied, kept and judged again. At a million rows: 826,910 against 826,256, no cost.
- **The main thread's batch does not change** *(measured)*: 0.255 ms at the 99th percentile against 0.287 at a million rows; the rule runs in the kernel.
- **Rust's second test is still needed** *(checked)*: with holds that never end by the clock, the row cannot move while its call is up, and trusting JavaScript's test changes nothing; once a hold can end by the clock, it can.

## 6. The stack

**What I would stack: lean notices (`+lean`), calls that bring their row (`+rows`), the fairness rule (`+hold`), and a main thread that waits for its wake (`+wait`, with the wake only when JavaScript has taken).** Each helps alone and none undoes another; measured together, with 10 % calls *(measured, provisional)*:

| At a million rows | Records a second | p99 window | p99 with the wake | Median, with the wake | Cores flat out | Collecting flat out, each 10 s |
|---|---:|---:|---:|---:|---:|---:|
| Baseline with calls, its own code | 910,703 | 0.280 ms | (not read) | | | 88 to 97 ms |
| Baseline with calls, this harness | 826,256 | 0.287 ms | 0.344 ms | 0.132 to 0.135 ms | 1.95 to 1.98 | 83 to 90 ms |
| **The stack** | **854,175** | **0.089 ms** | **0.197 ms** | **0.038 to 0.042 ms** | **1.10 to 1.11** | **13 to 17 ms** |
| The stack at 10,000 rows | 1,844,135 | 0.086 ms | 0.176 ms | 0.036 to 0.041 ms | 1.18 to 1.21 | 61 to 93 ms |

- **The batch line has room again**: 0.089 ms against 0.3 at the 99th percentile, and 0.197 with the wake counted *(measured)*. The window is now the take, the calls (about 1 µs each: their row made from bytes, the function, the write encoded) and the hand-in: 0.038 ms at the median *(measured, the parts)*.
- **The main thread is free most of the time**: flat out it is busy 0.11 to 0.12 of a core at a million rows *(measured)*.
- **Every call that goes up is taken**, and at the paced load at a million rows 147 of 897,789 calls were refused at once *(counted)*.
- **The rate is the Rust thread's**, as in every form here *(measured)*.
- **What the wake leaves**: about 0.012 ms at the median and the tail above. With the stack, one wake per two steps (`B-mix+rows+hold+lean+e2`) gives 0.137 ms a batch at the 99th percentile with the wake counted, and 0.030 at the median, against 0.197 and 0.038 to 0.042; each window then holds two batches, 0.155 ms at the 99th percentile as the window and 0.273 with the wake *(measured, the side ways)*. It is the one place where fewer wakes pay clearly, since the window is short; it costs a fold and calls up to one step (5 ms here) later.

**What I would not stack**: lean notices while something listens (the bytes are needed, and fetching them is dearer; section 3); a different kind of wake (no gain). **What I would leave as a dial**: one wake per two steps. With the stack it cuts the batch's tail by about a third, and it delays the fold and the calls by up to one step; whether that is worth it belongs to the latency budget (PERF-08's split), not to a fixed rule. Alone, without lean notices, it gains little (section 2).

## 7. What it would mean for the design

All of this section is *(reasoned)*, from the runs above and V5-42. Nothing here is designed further or built beyond the probe.

**BUILD 4.1 as V5-42 amended it holds in every way here.** Rust never makes a JavaScript row: lean notices hand up keys and versions, `fetch` and the calls hand up bytes, and JavaScript makes any row from them. Rust runs no view: the sink is JavaScript's. Rust runs no app code: the fairness rule is a queue and a version test in the kernel, and the call's function still runs in JavaScript.

**The wake.** BUILD 2.2 says native threads wake JavaScript once per round. The probe says how: wake only when JavaScript has taken since the last wake, and let the main thread wait, never poll. The wake itself is not Node's thread-safe function: the loop's own handle costs the same, so the cost is the loop waking from idle. Fewer wakes cut it, at the cost of a later fold. Two rules follow: wake only when JavaScript has work (calls to judge, a listener to tell, a read that waits), and treat one wake per several steps as a dial of the latency budget, since a wake per round is what keeps a commit visible within one step.

**`data` 5 and the tell.** With rows in Rust, telling `data` is only for the operators and sinks that listen. So `data` 5 needs two things it does not have: to know whether anything listens to a source, and a way to be told by notices without making a change record per row when nothing does. Reads already go to Rust and show the rows as of the last take, so nothing is lost. When something listens, the notices should carry the bytes, made on the Rust thread while the row is in its cache: fetching them later on the main thread is dearer. A change record per row and the `Map` of pending changes are most of what is left; one batch object per take, with rows made only for the operators that read them, is the way to cut it, and it is `data` 5's to design.

**The calls.** A call that brings its row up needs no read through `data` and no wait for the fold. It keeps `writer-judging.7`'s order: the app's function reads the row as it will be once `data` is told of that step, and Rust tests the write again at the log end. An app function that reads other rows still reads them through `data`.

**The fairness rule.** It changes three things in the design:

- **A call's guard is a built-in check, judged when the call arrives.** A call whose guard names a version already gone is refused at once, without a round trip to JavaScript.
- **`leader-code.2`, reworded by V5-42 to "rules run on the committed state, and the write is guarded by the version they read", gets stronger:** while a call holds its row, nothing else moves that row, so the state the app's function reads is the log end for that row.
- **The kernel keeps a hold per row with a call up**, and a clock on it. Plain writes to a held row wait one round trip. If the main thread stalls, holds end by the clock and plain writes go on, so the watchdog's question of V5-42 (is the main thread needed and not answering?) is unchanged; the hold only adds its clock's wait to writes on held rows. Rust must still test every call's write at the log end: when a hold has ended by the clock, the row may have moved.

## How the order was checked

The four ways change what crosses between the threads and, with the fairness rule, the order in which Rust judges writes. Each was checked as P4-rust-judge checked its paths ([the check](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/main/results/check.txt), on the final build):

- **A plain model of the whole path, in lockstep** *(checked)*. P4-rust-judge's model, taught the fairness rule: a call whose guard is current holds its row; asks on a held row wait in their queue, in order; the call's write, or its refusal, ends the hold and the asks that waited are judged then; a call whose guard is gone is refused at once; a hold ends after a set number of steps in any case. Every row, every version (at Rust's log end and as `data` holds it) and every count equal the model's, at 10,000 and 500 rows for nine forms (each switch alone, and stacked), and at a million rows for two. The counts include calls sent up, calls refused at once, asks held, holds ended by the clock, and the network's and JavaScript's writes taken and refused.
- **Holds that end by the clock** *(checked)*: with holds ended after one step and after two, at 500 rows, rows, versions and counts still equal the model's (18,493 and 28,493 holds ended by the clock).
- **The kernel on its own thread** *(checked)*: ten forms at 500 and 10,000 rows, polling and waiting for the wake, flat out. The judge's audit of every write, replayed, shows every write taken named its row's version just then and every write refused named another. With a sink listening (`+view`), its copy of every row equals Rust's at the end, and every change record's `prev` was the row the sink held before.
- **The checks can fail** *(checked)*: nine planted mistakes each make one fail. Four are P4-rust-judge's (the judge reads the version as last applied; Rust trusts JavaScript's test; a call runs on rows the fold has not reached; the fold loses a record). Five are new: the hold lets plain writes through (two forms); `fetch` gives the rows as applied, not as `data` was told; and Rust trusts JavaScript's test while holds end by the clock, in lockstep and on threads.
- **What the last plant shows** *(checked)*: with the fairness rule and no hold ending by the clock, trusting JavaScript's test changes nothing, since the row cannot move while its call is up. Once holds can end by the clock, Rust's second test is needed again.
- **The addon's own tests** *(checked)*: 18, one of them new (lean notices and `fetch`). The lints and the format check are clean.

## How it was measured

- **The same box, Node and `data` as P4-rust-judge** *(checked by reading the run files)*: the cloud box with 4 cores and 15 GB, Node 22.23.5, `data` 4 at `63fea66`.
- **P4's reading, for every form.** Each run is its own Node process, under a lock that keeps other timed or heavy work off the box. The forms and sizes took turns: round 1 of every form at both sizes, then round 2, and so on. The baseline ran in the same rounds, from its own folder and its own build, unchanged (`orig:B` and `orig:B-mix`), and from this folder's harness with every switch off (`B` and `B-mix`).
- **Records a second**: 2 s of warm-up, then 10 s counted; records told to `data` over the wall time of the 10 s; the median of five runs. The baseline's main thread polls without rest, yielding to the event loop every 64 polls, as P4's loop does. With `+wait` it waits for the kernel's wake (sent only when it has taken since the last), then takes until nothing is left.
- **Main-thread time per batch**: the kernel thread makes 256 writes every 5.12 ms for 60 s (11,719 steps), judges, commits and applies them, and wakes the main thread. The 99th percentile over every batch of three runs, read from buckets of 0.5 µs as P4's verdict script reads it. A window that held two steps counts once, at its full time.
- **Two readings of each batch.** *The window*, as P4-rust-judge read it: from the wake's first line of JavaScript to its last. *With the wake counted*: the main thread's busy time from the end of one window to the end of the next. The event loop's idle time is read in Rust with each take; it moves only while the loop waits, so the busy time between two windows is the wall time between their ends less the idle time between them. Garbage collection pauses that fell between two windows are taken out, as the window leaves them out; pauses inside a window count in both. So this reading is the window, plus the wake's dispatch, plus the loop's own work around it. The first window of a run has no last window and is left out of this reading.
- **No timer runs during a paced run.** The baseline's harness polled `running()` every 50 ms; here the wake itself says when the last step was taken, so no timer's work lands between two windows.
- **Per batch, for one wake per several steps**: with the wake counted, divided by the steps the window held.
- **Cores**: the system's count of each thread's time, from `/proc`, over the counted time.
- **One set of runs, on the final build.** Two forms were dropped after three rounds of rate runs, to give the shared box back sooner: lean notices with calls but without the rest of the stack (`B-mix+lean`), and waiting with calls (`B-mix+wait`). Their runs are kept apart, not read ([partial.jsonl](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/main/results/partial.jsonl)). A waiting run counts its 10 s by a timer, which ended 1 ms early in 8 of 30 such runs (9.999 s); its rate is over the time it measured *(counted)*.
- **The side ways** (`+e2`, `+e4`, `+uv`, `+view`, `+fetch`, and the stack with `+e2`) ran at a million rows only, three 60 s paced runs each, after the readings, the first four in turn with each other and the last two after them. They are compared with the readings' `B` and the stack, not run in turn with them.
- **The parts and the stress** ran under the same lock, between the readings' runs: the parts as paced runs of 20 s with a timer at each part (not the reading); the stress as the threaded check at 500 rows, flat out, 4,000 steps, three runs of each form.

## What is not checked, and what is left open

- **The time bars.** Provisional (V5-41). The quiet machine must time them again.
- **The wake's cost is this box's.** About 0.013 ms a wake at the median here; on a quiet, bare machine it may be less. Its tail on this box is wide.
- **No view in the readings.** As in P4-rust-judge, nothing listens to the source in the readings, so with lean notices nothing is told per row. A served view pays to tell `data` and to make each changed row it reads; the side ways measure one sink that reads every changed row, and that is all.
- **One app function.** Each call's function reads its own row and adds to a field. A function that reads other rows reads them through `data`, at the cost P4-rust-judge measured for a read.
- **The fairness rule is the simplest one.** It holds only the call's own row, one call at a time; the clock is a count of steps; and the kernel keeps its holds in a small sorted map, which is fine for the few rows held at once here, not built for many. A call that touches several rows, or a hold that must last across a real commit's round trip (with Raft, not the instant stand-in), is not tried.
- **The rate is the Rust thread's.** None of the four ways is meant to raise it, and none does by more than the box's noise. Room on the Rust thread is another page's.
- **The harness's own baseline is slower than the baseline's code on the rate**, by 5 to 11 % run in turn (the notes under the readings); the cause is not found. Every way is compared with both.
- **`data` 4 with a store swapped from outside**, as in P4-bytes and P4-rust-judge, with the same limits: change records live only inside their commit, and with lean notices they read their rows from Rust on first read.

## How to run it again

From the repo root. It needs Rust with the pinned toolchain, Node 22.18 or later, and a checkout of `data` at `63fea66`.

    sh probes/p4-perf/main/run.sh build                      # the addon, its 18 tests, and the baseline's addon from its own folder
    DATA_DIR=<data> sh probes/p4-perf/main/run.sh check      # every switch, lockstep and on threads; 9 planted mistakes seen
    DATA_DIR=<data> sh probes/p4-perf/main/run.sh lines      # P4's two lines for each form and the baseline, then the side ways
    sh probes/p4-perf/main/run.sh judge                      # the readings, from results/
    DATA_DIR=<data> sh probes/p4-perf/main/run.sh measures   # where the time goes, and the ladder of telling data
    DATA_DIR=<data> sh probes/p4-perf/main/run.sh stress     # the fairness reading at 500 rows
    node probes/p4-perf/main/summary.mjs                     # the tables, from the kept runs

`WORK=<scratch dir>` puts the builds elsewhere. On a shared machine `HEAVY=<a lock wrapper>` and `TIMING=<a lock wrapper>` wrap the builds and checks, and each timed run. The kept files: [the runs of P4's lines](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/main/results/timing.jsonl), [the side ways](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/main/results/side.jsonl), [the readings](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/main/results/verdict.txt), [where the time goes](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/main/results/measures.jsonl), [the stress](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/main/results/stress.jsonl), [the check](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/main/results/check.txt).

## The size

Code lines, with blank lines, comments and the tests left out *(counted)*; P4-rust-judge's for the same files beside them.

| Part | Here | P4-rust-judge |
|---|---:|---:|
| The boundary with Node, the kernel's step and its thread, the wakes, the fairness rule ([src/lib.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/main/src/lib.rs)) | 1,395 | 1,063 |
| The rows as bytes, the notices, lean notices and `fetch` ([src/store.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/main/src/store.rs)) | 687 | 629 |
| The judge and the stand-in network ([src/judge.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/main/src/judge.rs)) | 407 | 400 |
| The commit's stand-in and values, unchanged | 247 | 247 |
| The backing seam, with the lean tell ([backing.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/main/backing.mjs)) | 368 | 260 |
| The bytes, unchanged ([codec.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/main/codec.mjs)) | 267 | 267 |
| The main thread, the readings, the model and the checks ([pm.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/main/pm.mjs)) | 967 | 933 (with form A-R) |
| The ladder of telling `data`, the verdict, the summary, the run script | 509 | |

The addon's tests: 18, one new.

# P4-perf: room for speed in the chosen form

V5-42 chose form B-R of [P4-rust-judge](../p4-rust-judge/README.md): on servers, Rust holds a resource's rows as bytes, Rust's kernel runs the built-in checks as writes arrive, and JavaScript judges only the writes that run app code, which Rust tests again at the log end. Its baseline, at a million rows: 896,088 records a second and 0.156 ms a batch at the 99th percentile; with 10 % method calls, 792,229 and 0.245 ms. The owner asked whether there is more speed in it, beyond P4's two lines, and at what cost.

Three pages each looked at one part, trying each way alone against the baseline: [the Rust side](rust/README.md), [the main thread](main/README.md), and [reads and served views](reads/README.md). A fourth, [the stacked form](best/README.md), puts the ways that fit together into one form and reads it P4's way, at both sizes, plain and with 10 % method calls, with the wake counted, against the baseline run in turn. This page leads with the answer, then says what each win added and cost, which should become rules, and what did not help.

Some words used here. A **leader** is the server that takes a group's writes; **judging** is the check it makes before it takes a write (here the `version` guard: a write names the row version it last saw, and is refused if the row has moved on). A **step** is the kernel's work on one batch of 256 arriving writes: judge, commit and **apply** them to the rows it holds as bytes. The **kernel thread** runs the steps; a **link thread** reads a network link; the **main thread** is JavaScript's. **Telling `data`** is handing it the rows that changed, so its views can follow. The **wake** is the kernel thread's call that starts the main thread's work for a step. A **method call** (a **call**) is a write that runs app code in JavaScript. A **served view** is an operator a server keeps up to date for its clients. P4's two lines, at a million rows: **500,000 records a second or more**, and **0.3 ms of main-thread time a batch or less** at the 99th percentile.

**Every time on these pages is provisional.** It was taken on the shared cloud box with 4 cores, not on the quiet machine (V5-41). Timed runs took the box alone, one at a time, under a lock. Each claim is marked: *(measured)* a run gave the number, *(counted)* counted from files or runs, *(checked)* compared or proven by a run or a test, *(reasoned)* argued and not run.

## The answer

1. **There is a lot of room, on both lines** *(measured, provisional; [the stacked form](best/README.md))*. At a million rows, run in turn with the baseline, the stacked form did **3,472,891 records a second against 1,054,324 (3.3 times)**, and its batch took **0.021 ms at the 99th percentile against 0.136 (0.059 against 0.201 with the wake counted)**. With 10 % method calls: 2,758,243 against 980,806 (2.8 times), and 0.067 against 0.231 ms (0.109 against 0.297). Against P4 as it was read (310,602 and 1.46 ms) that is 11 times the rate at a seventieth of the batch. In these runs nothing listens to the rows, as in P4's lines. The stacked form then tells `data` nothing per row; the baseline still tells it of every row. With a served view the batch is longer (item 5).
2. **Against P4's two lines** *(measured)*: what was timed is a leader judging and applying 3,472,891 records a second in memory (2,758,243 with calls), with the commit at once, no journal, no Raft and no socket, the checksum off, the asks read on a link thread, and rows of 38 bytes. PERF-09's 500,000 counts persisted appends, so this is no reading of it. The batch is 7 % of the 0.3 ms line as P4 read it and 20 % with the wake counted (22 % and 36 % with calls). At 10,000 rows the gain is smaller, 1.6 times the rate, since there are few cache misses to save there; the batch is the same.
3. **The three parts add up because each sets a different line** *(measured)*. The Rust side's ways set the rate: the kernel thread's work falls from 947 to 242 ns a record, with 173 ns more on a link thread. The main thread's ways set the batch: with nothing listening its window is one take (0.005 ms at the median); with calls, the calls. The ways for views set what a served view costs. None of the three undid another. Part of the rate comes from the second Rust thread: with the stand-in network and the reading of the asks kept on the kernel thread, the Rust side's stack read 2.34 times its baseline, not 4.20 *(measured there, each against the baseline of its own pass)*.
4. **Stacking showed one new cost, and a dial for it** *(measured)*. Once the kernel is four times faster, waking a main thread that waits (instead of polling) after nearly every step takes about a tenth of the kernel thread's time. A dial added here lets a busy kernel wake it at most once in 200 µs, and an idle one at once: **3,946,119 records a second (3.7 times the baseline), and 3,068,257 with calls**, with the main thread taking 0.05 of a core. Paced, it changes nothing.
5. **A served view comes to P4's batch line, if it is written as V5-21 asks** *(measured)*. A running sum kept from each change's row and prev, on `data` keyed by slot number with only field `n` made, gives 0.226 ms at the 99th percentile at a million rows (0.288 with the wake), against the baseline's 0.398 (0.474): at the line, not judged here. Views that keep a table per row (a filter, a top 10, `data` 4's own `sum`) read 0.32 to 0.40 ms: at the line or over it.
6. **Reads by key are faster, but still dearer than `data`'s own** *(measured)*. A first read at a million rows: 984 ns against the baseline's 1,317 and `data`'s own object row's 333. A reader that holds the row's slot (a view, a change record) pays 496.
7. **The costs are threads and rules, not memory** *(measured, and reasoned from the code)*. Memory falls a little (Rust holds 145 MB against 152 at a million rows). Garbage collection flat out falls from 84 to 91 ms in each 10 s to 25 to 38 (none with the dial), though without the dial its longest pause is longer: 13 to 29 ms against under 2. Flat out the process still takes about two cores, as the baseline does, but its main thread is nearly idle and a link thread does the network's part. With a served view it takes more: 2.8 cores against 2.0 to 2.4, at three times the rate. The real price is in the design: about ten of the wins change a rule, a store shape or `data` 5's plan (below).
8. **Every way keeps BUILD 4.1 as V5-42 amended it** *(checked by reading the code)*: Rust never makes a JavaScript row, never runs a view, never runs app code.

## Against P4's two lines, at a million rows

| | Records a second (median of 5) | p99 a batch, as P4 read it | p99 with the wake counted |
|---|---:|---:|---:|
| P4 as it was read | 310,602 | 1.46 ms | |
| The baseline, as its page read it | 896,088 | 0.156 ms | |
| **The baseline, run in turn** | **1,054,324** | **0.136 ms** | **0.201 ms** |
| **The stacked form** | **3,472,891** | **0.021 ms** | **0.059 ms** |
| The stacked form, with the wake dial | 3,946,119 | (as above) | (as above) |
| The baseline, 10 % calls, in turn | 980,806 | 0.231 ms | 0.297 ms |
| **The stacked form, 10 % calls** | **2,758,243** | **0.067 ms** | **0.109 ms** |
| The stacked form, 10 % calls, with the wake dial | 3,068,257 | (as above) | (as above) |
| The baseline serving a running sum, in turn | 965,453 | 0.398 ms | 0.474 ms |
| **The stacked form serving a running sum** | **2,845,203** | **0.226 ms** | **0.288 ms** |
| The Rust side's stack alone (its page; main thread polling) | 3,951,889 | 0.157 ms | 0.227 ms |
| The main thread's stack alone, 10 % calls (its page) | 854,175 | 0.089 ms | 0.197 ms |

All *(measured, provisional)*, read as P4 was read: records a second, the median of five 10 s runs after 2 s of warm-up; the 99th percentile over every batch of three 60 s runs at 50,000 writes a second, pauses inside a batch counted. The bold rows ran in turn on the same box, the baseline first in each round; the others are from their own pages, on the same box earlier. The baseline ran 18 % faster on the night of the stacked runs than on its own page. Both sizes, the parts, cores, memory and garbage collection are in [the stacked form's page](best/README.md).

## What each win added, and what it costs

Each win alone, as its page measured it against the baseline run in turn, at a million rows *(measured, provisional)*; what it costs *(reasoned, from its page and the code)*; and whether it should become a rule in the redesign or stay tuning (next section).

**The Rust side** ([rust/](rust/README.md)). These set the rate; none moves the batch.

| Win | Alone | Costs | Rule or tuning |
|---|---|---|---|
| 1. Judging in place: the judge writes each record once, into its batch, and keeps the row's slot and spans for the apply | 1.47x the rate (1.46x at 10,000 rows: it saves work) | Only the leader that judged applies this way; followers parse the log's bytes. A slot must not move or be reused between judging and applying | Rule |
| 2. The slot store: one 128-byte slot a row, with the version at the log end, the version as applied, the shadow, the key and up to 87 bytes of value | 1.80x (1.03x at 10,000 rows: it saves cache misses) | 128 bytes a row whatever its size, and 16 of index; a longer row spills to a buffer; growing copies every slot; the judge holds the store's read lock while it judges a step. 587 lines, beside the old store | Rule |
| 5c, 5f. The link threads make and read the asks | 1.30x (1.31x at 10,000 rows) | A thread, which a server has anyway; the kernel trusts the link's reading of an ask | Rule (BUILD's placement) |
| 5d. Hash a step's keys first, then touch their rows | 1.10x on way 2 | Two short loops for one | Tuning |
| 5a. Huge pages for the big tables | 1.05x on way 0 | The system's setting; one `unsafe` call in the shell, not the kernel; memory in 2 MB pages | Tuning |
| 5b. A take that reads one counter first | 1.02x on way 0 (1.08x at 10,000 rows) | None | Tuning |
| 0. Drop a table only a planted mistake reads | 1.05x | None | Tuning |
| All together | 4.20x (2.05x at 10,000 rows) | A link thread; Rust held 145 MB against 152 | |

**The main thread** ([main/](main/README.md)). These set the batch; none moves the rate.

| Win | Alone | Costs | Rule or tuning |
|---|---|---|---|
| Lean notices while nothing listens: a notice is flags, key and version, and `data` is told nothing per row | p99 0.158 → 0.028 ms (0.217 → 0.070 with the wake); collecting flat out 75–85 → 26–30 ms in 10 s | `data` 5 must know whether anything listens to a source, and switch at the next take. With a listener the notices must carry the bytes: fetching them later costs more | Rule |
| Calls that bring their row: Rust sends the row's bytes and version up with the call | With calls, p99 0.287 → 0.218 ms (0.344 → 0.285 with the wake: at the line, not judged here) | The app's function reads its own row from what came up, not through `data`; other rows it reads still cross | Rule |
| The fairness rule: a call holds its row's place in line; its guard is judged when it arrives | In a 500-row stress, 70 % of calls had their write taken, against 30 %; at a million rows, no cost measured | Plain writes to a held row wait a round trip (with Raft, a commit's); in the stress 8 to 10 % fewer plain writes taken, and flat out at 10,000 rows 14 % less rate; a clock per hold; Rust's second test stays | Rule |
| A main thread that waits for its wake, woken only when it has taken since the last | Flat out, the process takes 1.22–1.26 cores, not 1.98–1.99, at the same rate | Each wake is a system call on the kernel thread: at the stacked form's rate, about a tenth of its time (the stacked page), which the dial gives back | Rule |
| All four together | With calls, p99 0.287 → 0.089 ms (0.344 → 0.197 with the wake) | | |

**Reads and served views** ([reads/](reads/README.md)). These set what a served view and a read cost; P4's lines have no view.

| Win | Alone | Costs | Rule or tuning |
|---|---|---|---|
| On servers, `data` keys rows by slot number | A view's cost a changed row 8 to 41 % less | What restarts, snapshots and slot moves do to the numbers is not designed; app code with a text key still crosses | Rule |
| Rows made with only the fields the listeners declare | 10 to 55 % less a changed row; a projected row 2.2 to 3.6 times cheaper to make | Operators must declare the fields they read; a listener that runs app code on rows gets the whole row | Rule |
| Operators keep keys and projected values, and take prev from the change record | A running sum 581 → 207 ns a changed row, and p99 0.433 → 0.261 ms, with the two above | None new: V5-21 item 5 already asks it | Rule (V5-21's) |
| The shaped decoder for whole rows | A row made 1.2 to 2.1 times as fast | A small function per shape of row, made once | Tuning |
| The tagged encoding, not JSON | JSON makes rows 1.3 to 2.3 times slower, and Rust's field writes must scan to the field | None | Rule (SHAPES question 2) |

**Found by stacking** ([best/](best/README.md)).

| Win | Added in the stack | Costs | Rule or tuning |
|---|---|---|---|
| The coalesced wake: a busy kernel wakes the main thread at most once in 200 µs; an idle one at once | 14 % more rate at a million rows (11 % with calls), 25 % at 10,000; no change paced | The fold, and the calls, wait up to 200 µs more while the kernel is busy | Tuning (a dial of the latency budget) |

## Which wins should become rules, and which are tuning

*(reasoned, from the pages and the stacked form's code)*

**Rules for the redesign.** Each changes what the spec, the ledger, `data` 5's plan or SHAPES says, so each belongs in the redesign before slice 1a:

1. **The slot store is the server's store.** A row is one fixed slot: its version at the log end, its version as applied, its shadow, its key and, when they fit, its bytes. The judge reads and writes the log-end version there. It fixes the memory a row takes and how the store grows.
2. **The leader applies from its judge.** The judge writes each record once, into its batch, and keeps the row's slot and spans; the apply uses them. Slots move or are reused only between steps. Followers apply from the log's bytes.
3. **The kernel takes asks its link threads have read.** BUILD already puts the work there; the rule is that the kernel never parses an ask.
4. **The wake.** The kernel wakes JavaScript only when JavaScript has taken since the last wake, and the main thread waits for it, never polls. This words BUILD 2.2. How often a busy kernel may wake it is a dial.
5. **`data` 5 knows whether anything listens to a source.** While nothing does, notices are lean and nothing is told per row; when something does, notices carry the bytes, made on the kernel's thread.
6. **A call brings its row.** The app's function reads its own row from the bytes Rust sends up with the call, at the version the call is judged against. This rewords `leader-code.2` and `writer-judging.7`.
7. **The fairness rule.** A call's guard is a built-in check, judged when the call arrives; a call holds its row's place in line until its write is judged or a clock runs out; Rust tests the call's write again at the log end. New rules in the ledger.
8. **On servers, `data` keys rows by slot number.** A change record and every view's table hold numbers. What restarts, snapshots and slot moves do to the numbers must be designed with it.
9. **Rows are made with only the fields the listeners declare**, and operators keep keys and projected values and take prev from the change record (V5-21 item 5 already asks the last part). `data` 5's operators declare the fields they read.
10. **The tagged encoding** answers SHAPES question 2.

**Tuning.** Each is a change inside one piece, with no rule and no shape changed; each can be made, kept or dropped at any time:

- dropping the table only a planted mistake reads; hashing a step's keys before touching memory; a take that reads one counter first; the shared state on a cache line of its own;
- huge pages for the store's big tables, in the shell, where the system allows them;
- the shaped decoder for whole rows;
- the dials: how often a busy kernel may wake the main thread (200 µs here); how far the kernel may run ahead of JavaScript (16 batches here); how long a hold may last (64 steps here); one wake per several steps (the main thread's page).

## What was tried and did not help

All from the three pages *(measured there)*:

- **The apply on a second Rust thread**: worth 16 % on the baseline's code, but harmful beside judging in place and the slot store (2.86 against 3.55 million records a second in the Rust side's native bench), and it costs a core.
- **Prefetch instructions**: no better than hashing first, and they need `unsafe` in the kernel.
- **The event loop's own async handle as the wake**: no cheaper than Node's thread-safe function.
- **Lean notices with a listener, fetching the rows later**: 0.378 against 0.278 ms a batch; carrying the bytes is cheaper.
- **A cache of whole made rows by slot**, kept as a write-through: it rebuilt `data`'s object heap a row at a time and doubled a filter's batch (1.095 against 0.551 ms).
- **Lazy rows, a Proxy, JSON, text keys kept by slot**: each cost more than it saved on nearly every view.
- **Binding the read buffers**: about 50 ns a crossing; a boundary detail.
- **Several groups in one process**: they add rate until one main thread is full (two groups with the Rust side's stack, about 4.7 million records a second); a deployment choice, not part of the one-group form.

## What is left open

- **The time bars are provisional** (V5-41). P4's lines are to be judged again on the quiet machine in V5-42's form (V5-42 item 4); the stacked form is the one to time there.
- **One built-in check only** (the `version` guard) in every page; the others V5-42 moves to Rust were not built *(reasoned: each reads facts the slot keeps)*.
- **The commit is instant** in every page. With Raft, a call holds its row for at least a round trip, and plain writes to it wait as long.
- **Keys as slot numbers** need a design for restarts, snapshots and slot moves; **lean notices** need `data` 5 to know when a listener comes or goes; **judging in place** is the leader's apply only; **the slot store's growth** was not timed.
- **Served views that keep a table per row** still go over the batch line at a million rows; no client egress was built; one row shape.
- **One main thread is the next limit**: with the Rust side's stack, two groups fill it; with a served view it is full at one group (1.5 to 2.8 million records a second).
- **The stand-in network** runs its clients up to four steps ahead on the link thread, so at small sizes more of their writes are refused than the baseline's; records a second count only writes taken.

## The pages

- [best/](best/README.md): the stacked form, its readings at both sizes, the parts, cores, memory, garbage collection, a first read by key, served views, and how it was checked.
- [rust/](rust/README.md): the Rust side, each way alone, the stack, groups, the native bench.
- [main/](main/README.md): the main thread, the wake, telling `data`, calls that bring their row, the fairness rule.
- [reads/](reads/README.md): reads by key, making rows, the encoding, served views.

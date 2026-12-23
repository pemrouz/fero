# P4: the server's write path

How it came to be: [P4's section of the probe sheet before 2026-12-23](https://github.com/pemrouz/fero/blob/06104b4d/probes/README.md). Each section below also links its own old page.

## The question and the verdict

On a leader each write is judged, handed to Rust, committed, and applied to the rows. Can one JavaScript thread do its part of that fast enough? If not, which side judges, where do the rows live, and how do bytes cross into Node?

**One JavaScript thread cannot.** P4 missed both of its lines on the cloud box, and that kill was taken as real (V5-41). Of the forms tried after it, one met both: a server's rows are bytes held in Rust, Rust runs the built-in checks, and JavaScript runs app code only. The owner chose that form (V5-42, [card 0004](../../spec/cards/0004-p4.md)). A performance pass then stacked the ways that fit together and made it 3.3 times as fast. The pass's Rust code is **best**, the bar the kernel's speed is read against ([perf/kernel-vs-best](../../perf/kernel-vs-best/README.md)).

The two lines, fixed before the first run, at a million rows:

- **The rate line**: 500,000 records a second or more, flat out.
- **The batch line**: 0.3 ms or less of main-thread time a batch at the 99th percentile, with batches of 256 writes at 50,000 writes a second.

| Form, a million rows, the cloud box | Records a second | A batch, p99 | With the wake |
|---|---:|---:|---:|
| P4: JavaScript judges, rows are objects | 310,602 | 1.46 ms | |
| Objects found by number, JavaScript judges | 460,307 | 1.06 ms | |
| Bytes in Rust, JavaScript judges | 784,649 | 0.81 ms | |
| Objects, Rust judges | 581,029 | 0.77 ms | |
| **Bytes in Rust, Rust judges** (V5-42's form) | **896,088** | **0.156 ms** | |
| The same with 10 % method calls | 792,229 | 0.245 ms | |
| **The stacked form** | **3,472,891** | **0.021 ms** | **0.059 ms** |
| The same with 10 % method calls | 2,758,243 | 0.067 ms | 0.109 ms |
| The same with a running sum listening | 2,845,203 | 0.226 ms | 0.288 ms |

The last three rows ran in turn with V5-42's form, which read 1,054,324 records a second and 0.136 ms (0.201 with the wake) in that session. That is where 3.3 times comes from. In every row but the last, nothing listened to the rows.

**How sure.** These are readings of a shared cloud box whose sessions drift by 14 to 30 %, so only a gap of a factor is evidence. The laptop, which judges speed (V5-47), read the stacked form again, alone in a process: 3,646,310 records a second and 0.167 ms with the wake for plain writes, and 2,898,031 and 0.270 ms with calls. The plain case passes, where V5-42's form as first built reads 0.347 ms and misses. The case with calls is only 10 % under the line, so its pass stands only once a second, independent run passes too (the probe sheet's reading; V5-40 item 3), and none is recorded. **A running sum reads 0.677 ms there, over the line** ([the sheet](../../perf/laptop/results/2026-12-20/sheet.md), "P4 again"). The calls still brought their row up and held it, which a method no longer does. In the real server, with methods as they are, the batch line misses in all three cases ([SHELL](../../spec/SHELL.md) 5.5).

None of these is a reading of PERF-09, which counts appends kept on disk. Here the commit was instant and in memory.

**What rests on it.** V5-42 and the note after it (the form), V5-43 items 1 and 4 (what a read gives, and how a value comes back), V5-47 and V5-48 (the kernel's bars against best), V5-58 item 1 (the addon declares Node-API by hand), and V5-59 and V5-63 (the hop is judged by the batch line, and the miss is owed). The rules that rest on it are named beside each finding. `data-store.1`, `data-store.2`, `data-views.4`, `data-views.7` and `fold-all.1` rest on other experiments, and P4 agrees with them.

## What was built

One process with a stand-in for the kernel in Rust, a hand-written boundary with Node, and `data` 4 with its store swapped where a form needed it. The commit was instant. There was no disk, network or Raft. One row shape: three fields, 38 bytes of key and value. Keys were spread evenly; half the writes set one field and half the whole row. The only built-in check was the `version` guard. Every form was held to a plain model, and planted mistakes had to be caught, before any timed run.

The words used below:

- A **step** is the kernel's work on one batch: judge, commit, apply. The **kernel thread** runs it. A **link thread** reads a network link. The **main thread** is JavaScript's.
- The **fold** is `data` applying committed records to its rows, through its **lane**.
- A **take** is the main thread's call that fetches what the kernel did since the last one. The **wake** is the kernel's call that starts it.
- A batch's time runs from the wake's first line of JavaScript to its last. **With the wake** adds the event loop's busy time since the batch before. A form that does almost nothing in a batch can fail only with the wake counted, so that is what is judged now.
- A **notice** tells `data` that a row changed. The **shadow** is a row as the last take showed it.
- A **call** is a method call: its handler runs in JavaScript.
- **The baseline** is V5-42's form as first built. Each way below was timed in turn with it.

## The first form

[The old page](https://github.com/pemrouz/fero/blob/06104b4d/probes/README.md), section P4. JavaScript judged, handed records to Rust, took them back and folded them, all on the main thread.

- **The crossing is cheap; the work around it is not.** Two crossings cost 17 ns a record. The lane costs 1,097 ns, the judge with its encoding 887, and the decoder 421.
- **The lane alone breaks the batch line**: 0.74 ms with nothing else in the batch. So no better judge or decoder would have saved this form.
- **A trap for later timings.** An earlier experiment (E-03) read the lane at 76 ns a record because it folded the same batches again and again, so its writes changed nothing. Every write in a timed run must change its row.

## Rows as objects: the other ways

[The old page](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-ways/README.md). Can the first form be saved while rows stay JavaScript objects? No way met both lines.

- **Smaller batches** meet the batch line (32 writes: 0.228 ms) only because the line counts a batch. Each record costs a little more, and the rate does not move at any size.
- **Finding a row by its key is 42 % of the lane**, mostly because each key arrives as a new string.
- **A key index split into 64 tables** makes the lane about 10 % dearer than one `Map`. `data` 5 has it to end the long stalls when a table grows and the cap on keys, not for speed (`data-store.1`). A version column costs nothing that shows (`data-store.2`).
- **The fold on a worker** halves the main thread's batch (0.72 to 0.82 ms), holds the rate near 340,000, and leaves app code on the main thread with no rows to read.
- **The two lines disagree.** The rate line allows 2 µs a record; the batch line allows about 1.2 µs, and moves with the batch's size. The 0.3 ms was a guess at the main thread's share of PERF-08's 0.5 ms. It is still to be set from the disk's floors (P7; [NOTES](../../spec/NOTES.md) 48). Loosening the line would change a speed promise, so only the owner can.

## Rows found by number

[The old page](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-ids/README.md). Does a small number for each row, in place of its text key, save the first form? It makes the path 45 % faster and still fails both lines.

- **An array indexed by the number is what pays.** Numbers as the keys of a `Map` gain only 14 %.
- **The number lives inside one process.** Frames, records and snapshots keep the text key, so a copy or a restart may number its rows its own way. V5-42's form kept this idea: `data` keys its tables by the row's number in the kernel's row store (`data-backing.2`), and whatever `data` gives out uses the text key (`data-backing.5`).
- One `Map` from key to number stops for 38 ms when it grows past 524,288 keys.

## Rows as bytes, judged in JavaScript

[The old page](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-bytes/README.md). Rows are bytes in Rust, the apply runs on a second core, and JavaScript still judges. The rate passes and the batch fails: judging and fetching the versions alone take about 0.25 ms a batch. So the judge had to move too.

It showed that the pieces work, and the design kept them:

- **A backing** behind `data`'s source: `data` asks it for a row by key or by number, and a row is made only when one is read (`data-backing.1`).
- **The shadow.** A read between two takes shows the row `data`'s listeners were last told of, not a newer one (`row-store.3`).
- **A take never waits for the apply.** One that waited for its lock cost much of the gain.
- A follower with no JavaScript in its path applied 500,000 records a second on under a quarter of a core. `data`'s own objects did not keep up at that rate, and with a view listening neither form did.

## The judge in Rust

[The old page](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-rust-judge/README.md). Rust runs the built-in checks, in two forms: with the rows as `data`'s objects, and with the rows as bytes. With objects the fold alone breaks the batch line (0.77 ms). With bytes both lines pass.

What it settled for the design (its section 7):

- **Which side runs a check is decided by what the check reads.** A check that reads facts of a row (its version, whether it is there, its lease) or a stream's tables can run in Rust in any form. A check that reads a row's value can run in Rust only where Rust holds the value. A check that runs app code stays in JavaScript ([spec/README](../../spec/README.md)).
- **Rust is the one judge of conditions** (`writer-judging.9`). Every write is tested on the kernel thread, at the log end, in one order. A write app code made comes back down and is tested there like any other. If JavaScript tests a guard early, that is a shortcut and never a second authority.
- **The order of the checks holds** (`writer-judging.7`), because a write with an app rule goes up whole, and Rust judges it again when it comes back.
- **App code reads rows as of the last take, not the judged tail.** So what it writes may rest on a row that has moved since. A write with an app rule is judged again against the version its row came up at (`leader-code.2`, `app-judging.3`). An ordinary handler's write carries only the guard its author gave it (V5-43 item 3), and a step comes down whole, as one entry (`method-steps.3`).
- **Plain writes go on when the main thread stalls.** So the watchdog asks "is main needed, and not answering?" (`watchdog.1`, `error-shape.4`).
- **A replay needs one more fact**: where the take stood when app code ran.
- **App code starves on a hot row.** Plain writes never wait, so by the time a call's write comes down its row has moved. In a stress on 500 rows, 30 % of calls had their write taken. The hold, under "The main thread", is the cure.
- **The judging moved into the write's wait**: 0.11 to 0.14 ms a batch, on the Rust side of PERF-08's split (NOTES 48).

## The Rust side

[The old page](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/rust/README.md). Where does the kernel thread's time go, and what cuts it? These ways set the rate and leave the batch alone. The numbers of the ways are kept, since other pages cite them. Each number is against the baseline, by itself, unless it says "on way 2". Runs of one form differ by up to 10 %, so a gain under about 5 % shows nothing.

| Way | Alone, a million rows | Alone, 10,000 rows | What became of it |
|---|---:|---:|---|
| **1. Judging in place**: the judge writes each record once, into its batch, and the apply uses the parts it kept | 1.47 times | 1.46 | `row-store.2` |
| **2. The row store**: a fixed place of 128 bytes for each row, which holds both versions, and the key and the value when the two fit in 87 bytes | 1.80 | 1.03 | `row-store.1` |
| **5c. A link thread makes the asks**, as a real one would receive them | 1.22 | 1.05 | `links.8` |
| **5f. The link thread also reads them**, so the kernel parses none | 1.30 | 1.31 | `links.8` |
| **5d. Hash a step's keys first, then touch their rows** | 1.10, on way 2 | 1.06, on way 2 | tuning |
| **5a. Huge pages** for the big tables | 1.10 | 0.92 | not taken: needs one `unsafe` call in the shell |
| **5b. A take reads one counter first** | 1.07 | 1.08 | tuning |

- **Every way above also drops a store of versions that only a check read**, worth 1.05 at a million rows. So 5a by itself gives about 5 %, and 5b about 2 %.
- **Way 1 saves work, and way 2 saves cache misses.** That is why way 2 gains so little on a small table.
- **Way 1 is only for the leader that judged the record.** A follower, or a new leader with an earlier term's entry, applies from the log's bytes (`row-store.9`). That path was not timed on the row store.
- **A place must not move, or go to another key, while a record judged against it waits for its apply** (`row-store.7`).
- With the network's part kept on the kernel thread the whole stack gains 2.3 times, not 4.2. So part of the gain is the second thread.
- **Two groups fill one main thread**, at about 5 million records a second, when it tells `data` of every changed row. This is the next limit (NOTES 47).

Tried and not kept:

- **Way 3, the apply on a second thread.** 16 % alone, slower beside ways 1 and 2, and it costs a core.
- **Way 5e, prefetch instructions.** No better than way 5d, and they need `unsafe` in the kernel.

## The main thread

[The old page](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/main/README.md). What does the main thread do in a batch, and what can it stop doing? These ways set the batch and leave the rate alone.

- **The wake.** A main thread that waits for its wake takes 1.2 cores where one that polls takes 2, at the same rate. So the kernel wakes the main thread only when it has taken since the last wake, and it never polls (`main-wake.1`). Another way to raise the wake, the event loop's own async handle, was no cheaper.
- **Lean notices.** While nothing listens, a notice names the row and its version, and `data` is told nothing per row: 0.158 ms a batch falls to 0.028 (`row-store.4`, `data-backing.3`). **With a listener the notice carries the row's bytes**, made on the kernel's thread: 0.278 ms, against 0.378 for fetching them later.
- **App code that gets its row handed up.** Sending the row's bytes up with a call cut the batch from 0.287 to 0.218 ms with 10 % calls. This is now only for a write with a synchronous app rule (`app-judging.1`). A method awaits, so its row could be old by the time it is used, and it brings none (V5-43 item 3).
- **The hold.** A call holds its row's place in line until its write is judged or a clock runs out. In the stress on 500 rows, 70 % of calls had their write taken, against 30 % without it. The price there was 8 to 10 % fewer plain writes taken. Flat out at 10,000 rows it cost 14 % of the rate, and at a million rows nothing. **Rust must still test the write again**, because a hold can end by its clock (`app-judging.2` to `app-judging.4`). It too is now only for a write with an app rule. A method holds nothing, except a step that has clashed three times (`method-steps.8`).

## Reads and views

[The old page](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/reads/README.md). What do a read by key and a view on a server cost when rows are bytes?

- **At a million rows a read by key is memory, not code.** A read of a key that is not there took 0.17 µs, a first read of a row 1.3.
- **Make only the fields that are read.** A row made with one field is 2.2 to 3.6 times cheaper than the whole row (`data-backing.4`).
- **Key a view's tables by row number.** A changed row costs 8 to 41 % less (`data-backing.2`).
- **A view keeps keys and the values it projects, never whole rows**, and takes a row's old value from the change (`data-views.7`). With the two ways above on, a running sum kept so costs 207 ns a changed row, and `data` 4's own sum 604.
- **An ordered view must not pass over every row at each commit.** `data` 4's does, and cannot keep up at a million rows (`data-views.4`).
- **The value's encoding is tagged binary, not JSON.** A row is made 1.3 to 2.3 times faster from it. A field write in Rust on JSON must scan to its field: 1,276 ns against 64 on a 2 KB row (SHAPES question 2).
- **A shaped decoder**, a small function built once for each list of fields, makes a whole row 1.2 to 2.1 times as fast. It is tuning.

Tried and not kept: a cache of whole made rows (it doubled a filter's batch), rows whose fields decode when touched, a `Proxy`, and text keys kept beside the numbers. Each cost more than it saved on nearly every view.

## The stacked form

[The pass's page](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/README.md) and [the form's page](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/best/README.md). Do the ways add up? Yes: the Rust side sets the rate, the main thread's ways set the batch, the ways for views set what a view costs, and none undid another. The kernel thread's work fell from 947 to 242 ns a record, with 173 more on a link thread. Its Rust core is in [perf/kernel-vs-best/best](../../perf/kernel-vs-best/best) and must not change, since PK1 to PK4 are ratios to it ([kernel DESIGN](../../crates/kernel/DESIGN.md) 5.6).

- **Stacking showed one new cost.** Once the kernel is this fast, waking the main thread after nearly every step takes a tenth of the kernel thread. So a busy kernel wakes it at most once in 200 µs, and an idle one at once: 14 % more rate, no change when paced, and a fold up to 200 µs later while busy. The shell has this dial (`wake_gap_ns` in `crates/io/src/kthread.rs`).
- **A first read by key, a million rows** (section 6 of the form's page): 984 ns, or 496 for a reader that holds the row's number, against 333 for `data`'s own object (`data-backing.1`, `data-backing.6`). In the real server a read also hops to the kernel thread and back, so it costs 3.2 to 3.7 µs on the laptop (SHELL 2.8, 5.5).
- **A view that keeps an entry for each row** (a filter, a top 10, `data` 4's own sum) took 0.32 to 0.40 ms on the cloud box and 0.59 to 0.70 on the laptop: over the line (NOTES 46).
- **Memory**: Rust holds 145 MB for a million rows, no more than the baseline.
- **Garbage collection** never fell inside a paced batch on the cloud box, and seldom on the laptop. A full collection of 29 to 39 ms still fell between batches, and calls wait behind it (NOTES 45).
- **The kernel ran at most 16 batches ahead of JavaScript**, and then waited. That is a stand-in. The rule is that it drops the notices and says "read again" (`row-store.8`, slice 2).

## The memo

[The old page](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/memo/README.md). Can a server keep the promise that two reads of an unchanged row give the same object, by keeping the rows it handed out? This was option B of [card 0005](../../spec/cards/0005-reads-values.md) question 1. It failed two of its three tests, fixed before the run.

- With 100,000 rows handed out, a batch with nothing listening goes from 0.021 to 0.055 ms, about 69 ns a changed row, since each notice must be looked up.
- A first read costs 61 % more at a million rows. A second read costs 542 ns there, still far over the 100 ns PERF-10 asks.
- It keeps 136 bytes a row with no bound. Weak references bound it and make a first read 2.2 to 2.8 times dearer.

So a server's read gives a frozen value, and two reads are compared by version (V5-43 item 1, `data-backing.6`). A client still gives the same object (`data-store.5`). One idea was not built: a mark in the row's place in Rust for rows handed out, which would spare the lookup.

## How a value comes back

[The old page](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/values/README.md). Two questions about bytes (V5-43 item 4, SHAPES question 2). Do an object's keys come back in the order JavaScript gave them (**K1**), or sorted (**K2**)? Is a field set to `undefined` kept (**U1**) or dropped (**U2**)? Neither change won, so **K1 and U1 stand**.

- **The key order was close to going the other way.** K2 was faster in 90 of 174 cases and K1 in 14, but the test let one lost or one unsettled case bar a win. K2 gains most on `equals` between values whose bytes differ (3.5 to 11 times) and on views over rows written in several key orders (2.3 to 4 times). Apps seldom write one resource's rows in more than one key order: 1 of 19 resources in v4's examples. If they turn out to, this question may be opened again. K2 would then need one order for both sides, since UTF-8 bytes and UTF-16 units sort some keys differently.
- **U2 lost on clients**, where a field written as `undefined` becomes a remove, 1.4 to 1.8 times dearer.
- **The server's apply must copy two laws of `data` 5's lane** (`fold-all.1`, NOTES 50). A field write of `undefined` to a field the row lacks writes nothing. A remove of a field that holds `undefined` removes nothing. Without them a server and a client hold different rows.
- **Keys that look like array indexes come first in any JavaScript object**, whatever order the bytes hold. So bytes made from a row that was read can differ from the bytes it was read from.
- **`data` 5 and Rust differ on a field write below an array or bytes.** The shape rule refuses those writes (`shape-rule.2`, `shape-rule.3`).
- Two faster forms were found. `equals` walks both values in step before it searches; `wire` does this, and its bar is now V5-70's. **A shaped encoder**, a small function for each list of keys, takes about a third less time. It is not taken: the client's codec (`client/src/codec/value.ts`) has neither it nor the shaped decoder.

## What it does not cover, and what is owed

The probes had one row shape, one built-in check and an instant commit. So these were argued, not timed, and each has a home:

- **The batch line in the real server.** It misses on the laptop, plain, with calls and with a sum. A round of cuts is owed after PERF-11's, so the miss is owed and not yet a kill (V5-63; SHELL 5.5). If the cuts fail, SHELL 2.8's two other ways go to the owner on a card (SHELL 7.1). The kill line stays [the sheet's reading](../README.md), "P4 again": it also asks for rows of 256 bytes, 100 % calls, 4 and 8 million rows and skewed keys, to be recorded and not judged. The tree holds no such run.
- **Views over the line**: the running sum on the laptop, and every view that keeps an entry for each row. Slice 5 (NOTES 46).
- **How PERF-08's 0.5 ms is split** between the kernel thread and the main thread, once P7 gives the disk's floors (NOTES 48).
- **Whether a follower keeps up at PERF-09's rate** when it applies from the log's bytes (NOTES 43). PK4 holds the ratio only.
- **The hold under a real commit**, which takes a round trip, and its clock as a time. The probe's clock was 64 steps, about 0.3 s. Slice 4 (NOTES 49).
- **Pauses against the watchdog's wait**, which must be longer than the longest pause. Slice 2 (NOTES 45).
- **Several groups on one main thread.** Slice 3 (NOTES 47).
- **How the row store grows, and rows longer than a place**, which were tested and not timed (NOTES 44).
- **A frozen row.** No probe froze the rows it read, so the freeze is in none of these numbers.

## To run it again

The code and the raw runs left the tree. They are in git: [P4](https://github.com/pemrouz/fero/tree/06104b4d/probes/p4), [its other forms](https://github.com/pemrouz/fero/tree/06104b4d/probes) and [the pass](https://github.com/pemrouz/fero/tree/06104b4d/probes/p4-perf); each old page has its commands. The stacked form's Rust core still runs, as one side of `sh perf/kernel-vs-best/run.sh`.

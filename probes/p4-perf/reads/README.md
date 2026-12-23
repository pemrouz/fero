# P4-perf: reads and served views

**Finished; this page is its record.** Its code and raw runs left the tree: they are in git [at 06104b4d](https://github.com/pemrouz/fero/tree/06104b4d/probes/p4-perf/reads).

V5-42 chose form B-R of [P4-rust-judge](../../p4-rust-judge/README.md): on servers, Rust holds a resource's rows as bytes, Rust's kernel runs the built-in checks as writes arrive, and JavaScript judges only the writes that run app code. V5-42 named two things it makes dearer on a server. A first read of a row by key cost about 1.9 µs, against 0.66 µs for `data`'s own object row, at a million rows ([P4-bytes](../../p4-bytes/README.md)). And a served view pays to make each changed row from bytes.

This page asks **how far those two costs can come down, without Rust running a view or making a JavaScript row** (BUILD 4.1 as V5-42 amended it). It tries five things, each against the baseline and against `data` 4 on object rows: (1) a cache of made rows by number id in JavaScript, kept right by version; (2) making only the fields a view or a read needs (a projection); (3) a lazy row over the bytes; (4) the value's encoding, the tagged binary form against JSON with a tagged escape (SHAPES question 2); and (5) three served views, a running sum, a top 10 and a filter, fed changed rows at 50,000 writes a second, each way. It changes no reading and no verdict. Its siblings look at [the main thread](../main/README.md) and [the Rust side](../rust/README.md).

Some words used here. A **row as bytes** is a row kept by Rust as its key, its version and its value in bytes (SHAPES 4). A **slot** is a row's number in Rust's store; it never changes while the process runs. **Making a row** is building the JavaScript object a reader gets from those bytes. A **crossing** is one call from JavaScript into Rust. **Telling `data`** is handing it a change record for each row that changed, so its views can follow. A **view** is an operator kept up to date as rows change; a **served view** is one a server keeps for its clients. A change record's **prev** is the row as it was before the change. The **window** is the main thread's work for one wake of the kernel thread; **with the wake counted** adds the event loop's own time around that wake.

**Every time on this page is provisional.** It was taken on the shared cloud box with 4 cores, not on the quiet machine (V5-41). Timed runs took the box alone, one at a time, under a lock. Each claim is marked: *(measured)* a run here gave the number, *(counted)* counted from files or runs, *(checked)* compared or proven by a run or a test, *(reasoned)* argued and not run.

## The answer

**Reads by key come down at 10,000 rows, but at a million rows the cost is finding the row in memory, not making it. Served views come down far more, and most of the gain is not in making rows from bytes but in what a view keeps. A running sum keyed by slot numbers, holding projected values and taking each change's prev from the change passes P4's batch line on bytes as the window (0.261 ms at a million rows), where the same sum on object rows takes 0.678 ms** *(measured, provisional)*.

1. **A first read by key** is 0.81 µs at 10,000 rows and 1.33 µs at a million on the baseline, against `data`'s own 0.06 and 0.47 µs (section 2). At 10,000 rows way 1 with a projection brings it to 0.35 µs, and the shaped decoder alone to 0.40. At a million rows no way of making the row cuts more than about 0.2 µs: the crossing costs 0.17 µs, making the row 0.5, and the rest is finding the row in Rust's tables *(the parts measured; the misses reasoned)*. A reader that already holds the row's slot skips Rust's index: 0.79 µs, and 0.08 to 0.28 µs once the row is kept, under `data`'s own read. That reader is a view or a change record, not app code with a text key.
2. **Making a row from bytes** (section 3): the shaped decoder is 1.2 to 2.1 times as fast as P4's; a projection of one field 2.2 to 3.6 times, more on wider rows; a lazy row pays only when few fields of a wide row are read, is not a plain object, and costs up to 2.7 times a whole row when every field is read. **JSON (SHAPES question 2) is slower to make a row from, on every shape tried** (1.3 to 2.3 times P4's decoder), and in Rust a field write on JSON must scan up to the field: 1.3 µs against 0.06 on a 2 KB row. These runs favour the tagged form.
3. **Served views at 50,000 writes a second** (section 4, at a million rows): `data` 4's own views cost two to five times as much on bytes as on objects per changed row (`sum` 1,301 against 542 ns), but the bytes form still has the shorter window, since the object form folds every record into objects (0.719 against 0.975 ms at the 99th percentile for `sum`). Every `data` 4 view misses P4's 0.3 ms line in both forms.
4. **What cuts a view's cost on bytes** (section 4): keys as slot numbers with a projection halve it (`sum` 604 ns a changed row, 0.381 ms at the 99th percentile). A view that keeps keys and projected values and takes the prev from the change record, as V5-21 item 5 asks of `data` 5, costs least: a running sum adds 207 ns a changed row and gives **0.261 ms at the 99th percentile (0.313 with the wake counted)**, against 0.678 ms for the same sum on object rows. A filter that keeps keys gives 0.366 ms and a top 10 kept with a reserve 0.456.
5. **Way 1, made rows kept by slot, helps only repeated reads and views that read rows by key** (sections 2, 4). As a write-through of every made row it hurts at a million rows: the filter's batch goes from 0.551 to 1.095 ms at the 99th percentile, with 810 MB of heap. A kept whole row costs 265 B of heap, a kept projection 32 B; its columns cost 28 B a slot (section 5).
6. **`data` 4's ordered view does a pass over every row each commit**: `za('n', 10)` takes 1.3 ms a batch at 10,000 rows on objects, 29 ms on bytes without a cache (each comparison a crossing), 1.4 ms with `n` kept by slot; at a million rows it does not keep up in any form (section 4.1). A top 10 kept with a reserve does not need the pass.
7. **What I would stack** (section 6): on servers, `data` keys rows by slot number; rows made with only the fields their listeners declare, and with the shaped decoder when a listener runs an app function; operators that keep keys and projected values and take prev from the change; a cache by slot of projected values only, bounded, for views that read rows by key and for repeated reads; the tagged encoding. Not lazy rows, a Proxy, JSON, or a cache of whole rows.
8. **BUILD 4.1 as V5-42 amended it holds in every way** *(checked by reading)*: Rust finds rows, compares versions and copies bytes, including one field's bytes for `getField`. It makes no JavaScript row, runs no view and runs no app code.

## Against the baseline, read P4's way

| At 1,000,000 rows | Records a second (median of 5) | p99 a batch | p99 with the wake | Against 0.3 ms |
|---|---:|---:|---:|---|
| The baseline, `B`, no view, run here | 921,778 | 0.175 ms | 0.237 ms | passes |
| `data` 4's object rows, `A`, no view | 635,346 | 0.695 | 0.801 | fails |
| `data` 4's `sum` on objects (`A+sum`) | 574,271 | 0.975 | 1.133 | fails |
| `data` 4's `sum` on bytes (`B+sum`) | 788,027 | 0.719 | 0.763 | fails |
| ... with way 2 and keys as slot numbers | 947,817 | 0.381 | 0.435 | fails |
| A running sum by sink on objects (`A+sumd`) | 616,479 | 0.678 | 0.787 | fails |
| **The same on bytes, way 2, slot numbers** (`B+ids+proj+sumd`) | **1,000,751** | **0.261** | **0.313** | **passes** as the window; over by 0.013 ms with the wake |

All *(measured, provisional)*, read as P4 was read: the median of five 10 s rate runs after 2 s of warm-up, and the 99th percentile over every batch of three 60 s runs at 50,000 writes a second, pauses inside a batch counted. The baseline page read 896,088 and 0.156 ms on the same box earlier; P4-perf's main-thread page read it at 929,205, 0.158 and 0.217 with the wake. Every form passes the rate line. The full tables are in section 4.

## 1. What was built

The code is in this folder. Nothing outside it changed. The addon is P4-rust-judge's, by way of [P4-perf's main-thread](../main/README.md) copy (whose harness reads the wake), with every switch of that page off, and with the additions below. It runs form B-R and, for `data` 4 on object rows, P4-rust-judge's form A-R. Rust still never makes a JavaScript row, runs a view or runs app code: it finds rows, compares versions and copies bytes *(checked by reading)*.

**Rust** ([src/lib.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/reads/src/lib.rs), [src/store.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/reads/src/store.rs), [src/judge.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/reads/src/judge.rs), [src/value.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/reads/src/value.rs)):

- **A notice can carry its row's slot**, the row's number in Rust's store, after its version (a setup switch). Way 1 and the kept keys use it.
- **`getc` and `getb`, a read for a cache by slot.** Rust finds the row's slot and its version as `data` knows it, and copies no bytes when JavaScript already holds a row made at that version: JavaScript's column of kept versions is one of the call's arrays. `getb` is the same with its four buffers bound once by `bind`, so the read crosses with two numbers, not four typed arrays (`bound`).
- **`getField`, a projection cut in Rust**: one field's value bytes alone (way 2's other half).
- **`dump`, a full pass for `data`'s `each`**, which a view makes when it is built (P4-rust-judge had no view, so it never needed one); it can carry each row's slot too.
- **Hashed values.** The writers' numbers are a hash of the write's count, not the count, so a top 10 by `n` is not always the newest writes. The writers are otherwise P4's: the same rows, the same mix of writes, every write changing its row.
- **The Rust side of the two encodings**: one field found and set in a row, in the tagged form and in JSON, timed in a test.

**JavaScript**:

- [make.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/reads/make.mjs): the ways to make a row from bytes. `Shaped`, a decoder that knows each shape of object it has seen (a small function per shape, made once, that checks the keys' bytes in line and builds the object in one go); `projector`, which makes only the named fields and skips the rest; `Lazy`, rows that keep their bytes as a one-byte string and make each field on first read (a class per shape, with a getter per field), and the same behind a Proxy; and the JSON form with PA-1b's tagged escape.
- [backing.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/reads/backing.mjs): P4-rust-judge's byte store behind `data`'s source, with each way as an option: the cache (none, by key, or by slot), how rows are made (whole, shaped, projected, lazy), kept keys, keys as slot numbers, and bound reads.
- [rd.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/reads/rd.mjs): the served views, P4's two lines, memory, and the check. A form is a base, a view and ways, joined by `+`.
- [reads.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/reads/reads.mjs): reads by key, making rows, and the heap a kept row costs.

**The forms.**

| Switch | What it does |
|---|---|
| `B` | The baseline: P4-rust-judge's form B-R. Nothing reads a row, so none is made |
| `A` | `data` 4 on object rows: P4-rust-judge's form A-R. Rust judges; the main thread decodes each committed record and folds it through `data`'s lane into objects, found by number id |
| `+sum` | `data` 4's `sum('n')`: it keeps each row's `n` in a `Map` |
| `+top` | `data` 4's `za('n', 10)`: it keeps every key in order and reads rows from the source as it compares |
| `+filter` | `data` 4's `filter(r => r.n % 8 === 0)`: it keeps every row that passes |
| `+sumd` | A running sum kept by a sink: it adds each change's `row.n` and takes away its `prev.n`, keeping nothing per row |
| `+topi` | A top 10 kept by a sink: each row's `n` in a `Map` and the 40 largest in order; one pass over the `Map` refills the 40 when fewer than 10 are left |
| `+filterk` | The same filter kept by a sink that keeps the keys that pass, not the rows, as V5-21 item 5 asks of `data` 5's operators |
| `+id` | Way 1: made rows kept by slot, kept right by version: each kept row carries the version it was made at, and `data`'s known version of every slot is a column in JavaScript; a change record's prev is the kept row when its version is the one `data` knew, and the row a change record makes is kept (a write-through). `RJ_CAP` bounds it, first in first out |
| `+keys` | Way 1 for keys: each row's key made as a string once, kept by slot |
| `+ids` | `data` keys rows by slot number, not by text, as form A-R keys its object rows by number id: change records, `data`'s pending table and every view's table hold numbers, and a read by number finds the row by slot |
| `+proj` | Way 2: rows made with field `n` only. Valid only for a view that reads `n` alone and keeps no rows: all but `filter` |
| `+lazy` | Way 3: lazy rows that own their bytes |
| `+shape` | Way 4b: the decoder that knows the shape |
| `+bound` | Reads cross with numbers only |

## 2. A read by key

A read through `data`'s own `get`, in a random order, as P4-bytes read it: a first read of each row, then a read again in another order. ns a read, the median of three runs (the range in [results/verdict.txt](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/reads/results/verdict.txt)) *(measured, provisional)*.

| ns a read | 10,000: first | 10,000: again | 1,000,000: first | 1,000,000: again |
|---|---:|---:|---:|---:|
| `data` 4's object row, keyed by text | 57 | 55 | 471 | 663 |
| `data` 4's object row, found by number id (form A-R's store) | 33 | 32 | 284 | 341 |
| **The baseline**: one crossing, the whole row made by P4's decoder | 810 | 804 | 1,326 | 1,322 |
| The crossing with its buffers bound (`bound`) | 437 | 439 | 1,303 | 1,464 |
| P4-bytes's cache by key (`key`) | 1,108 | 91 | 2,406 | 501 |
| **Way 1**: kept by slot, right by version (`id`) | 777 | 331 | 1,777 | 1,245 |
| ... read by a reader that holds the slot, the row kept | | 42 | | 134 |
| Way 4b: the decoder that knows the shape (`shape`) | 398 | 408 | 1,411 | 1,405 |
| Way 2: field `n` alone, cut in JavaScript (`proj`) | 415 | 414 | 1,316 | 1,099 |
| Way 2: field `n` alone, cut in Rust (`rustproj`) | 422 | 360 | 1,229 | 1,084 |
| Way 3: a lazy row (`lazy`), reading `n` | 642 | 609 | 1,431 | 1,403 |
| Way 3 behind a Proxy (`proxy`), reading `n` | 807 | 793 | 1,734 | 1,676 |
| Ways 1 and 4b (`id+shape`) | 446 | 253 | 1,185 | 750 |
| Ways 1 and 2 (`id+proj`) | 348 | 190 | 1,117 | 748 |
| A reader that holds the slot, no cache (`slot`) | 403 | 395 | 792 | 766 |
| ... with way 1 (`slot+id`) | 532 | 69 | 1,287 | 283 |
| ... with ways 1 and 2 (`slot+id+proj`) | 343 | 46 | 824 | 195 |
| A key that is not there: the crossing and Rust's lookup alone | 177 | | 168 | |

- **The baseline's read is 1.3 µs at a million rows, 2.8 times `data`'s own** *(measured)*. P4-bytes's 1.9 µs added a cache insert: its cache by key costs 2.4 µs for a first read here, and 0.5 µs again.
- **At a million rows the read is memory, not code** *(measured, and reasoned from the parts)*. A key that is not there costs 0.17 µs, the same at both sizes, so the crossing is cheap. Making the probe's row costs 0.53 µs at a million rows (section 3), against 0.22 at 10,000. The rest is finding the row: Rust's index, its slot and its bytes, each a miss in a table of a million rows. Every way that only makes the row cheaper (`shape`, `proj`, `lazy`) saves 0.1 to 0.2 µs of 1.3 µs there.
- **A reader that already holds the row's slot skips Rust's index** *(measured)*: 0.79 µs at a million rows, against 1.33. With the row kept by slot, a read again costs 0.28 µs (0.20 with only `n` kept), and a read that skips the crossing too costs 0.08 to 0.13 µs: under `data`'s own 0.28 to 0.66 µs. That reader is a view or a change record, which carries the slot, not app code with a text key.
- **Way 1 pays on a second read, not a first** *(measured)*. A first read must make and keep the row: 1.78 µs at a million rows, against 1.33 for the baseline. A read again by key still crosses to find the slot (1.25 µs; 0.75 with the shaped or projected row kept). Only P4-bytes's cache by key beats a crossing on a read again by text key (0.50 µs), at 2.4 µs for the first read and 338 bytes of heap a row kept.
- **Binding the crossing's buffers saves about 50 ns a crossing** *(measured)*: a key that is not there costs 126 ns bound, against 177. Node checks each typed array on every call; a bound read passes two numbers. The first reads at 10,000 rows differ more (437 against 810 ns), more than the crossing explains, and their runs vary (486 to 846 for the baseline); at a million rows the two are within noise.
- **At 10,000 rows, the cheapest first read is 0.34 µs** (`id+proj` or `slot+id+proj`): six times `data`'s own 57 ns. The baseline is 14 times *(arithmetic)*.

## 3. Making a row from bytes, and the encoding

Rows made from bytes already in JavaScript, no crossing, in a random order. ns a row, the median of three runs *(measured, provisional)*. "Dropped" makes the row and lets it go, as a view that reads a field does; "kept" stores it, as a cache does; "every field" reads each field once.

| ns a row | Probe's row, 10,000 | Probe's row, 1,000,000 | 12 short fields, 10,000 | 12 short fields, 1,000,000 | 2 KB, 10,000 | 2 KB, 250,000 |
|---|---:|---:|---:|---:|---:|---:|
| Bytes a row: tagged, JSON | 32, 43 | 32, 43 | 148, 180 | 150, 184 | 2,030, 2,047 | 2,036, 2,054 |
| **P4's lean decoder (the baseline)**, dropped | 221 | 531 | 945 | 1,868 | 1,521 | 1,991 |
| ... kept | 368 | 1,030 | 1,355 | 2,409 | 2,004 | 3,506 |
| Way 4b, shaped, dropped | 125 | 378 | 521 | 904 | 1,127 | 1,693 |
| ... kept | 159 | 760 | 626 | 1,749 | 2,241 | 4,027 |
| Way 4b keeping text values too, dropped | 131 | 465 | 913 | 1,187 | 1,294 | 1,803 |
| Way 2, field `n` alone, dropped | 102 | 372 | 267 | 633 | 420 | 804 |
| ... kept | 134 | 518 | 287 | 666 | 352 | 1,024 |
| Way 3, lazy, dropped | 254 | 483 | 526 | 717 | 795 | 1,159 |
| ... then reading `n` | 332 | 575 | 595 | 958 | 956 | 1,231 |
| ... then reading every field | 516 | 860 | 1,519 | 1,679 | 3,552 | 3,557 |
| Way 3 behind a Proxy, reading `n` | 718 | 981 | 623 | 1,042 | 1,191 | 1,372 |
| Way 4, JSON (`JSON.parse`), dropped | 454 | 689 | 2,122 | 4,220 | 2,926 | 3,513 |
| ... kept | 456 | 1,167 | 2,039 | 6,687 | 3,867 | 5,361 |

- **The shaped decoder makes a whole row 1.2 to 2.1 times as fast as P4's** *(measured, dropped)*. It builds each object in one go with its final shape, and checks its keys' bytes in line, where P4's adds keys one at a time and looks each up *(the cause reasoned)*. Keeping short text values as well pays only when values repeat: the probe's `'user'`, `'a'` and `'b'` do; on twelve fields with no two rows alike it costs back most of the gain (913 against 521 ns).
- **A projection is the largest cut, and it grows with the row** *(measured)*: field `n` alone costs 2.2 times less than the whole probe's row at 10,000 rows, 3.5 times less on twelve fields, and 3.6 times less on a 2 KB row. It skips the other fields' bytes without making them.
- **A lazy row pays only when few fields are read, and costs more than a whole row when all are** *(measured)*: on twelve fields, reading `n` costs 595 ns against 945 for the whole row; reading every field costs 1,519. On the probe's small row it never wins. Its field read is a getter; `data`'s operators read a field by a computed name (`row?.[col]`), a slower path for a getter *(reasoned; section 4 shows it)*. The Proxy form, a plain row to `Object.keys` and spread, adds up to 0.4 µs to reading one field.
- **Way 4: JSON is slower to make a row than the tagged form, on every shape** *(measured)*: 2.1 times P4's decoder on the probe's row, 2.2 times on twelve short fields, 1.9 times on 2 KB, at 10,000 rows; 1.3 to 2.3 times at the larger sizes. PATHS's PA-1b found JSON 55 % faster than v4's decoder, which made a `TextDecoder` call and a subarray per string; P4's lean decoder makes short ASCII text without either, so the gap closed and turned. The escape adds nothing on these rows, since none holds a value that needs it *(reasoned from the shapes)*.
- **In Rust, JSON costs a scan up to the field** *(measured, three runs)*: finding and setting `n` costs 48 ns in JSON against 90 tagged on the probe's row, but 1,276 ns against 64 on a 2 KB row whose `n` comes after a long text. The tagged form skips a text by its length; JSON must read every byte of it looking for its end. V5-42 puts field writes, field guards and the shape rule in Rust, so this falls on the thread that sets the rate *(reasoned)*.
- **For SHAPES question 2, these runs favour the tagged form** *(reasoned from the two tables)*: it is quicker to make a row from in JavaScript on every shape tried, and quicker for Rust to edit on any row whose later fields sit behind long text.
- **A kept row costs more than a dropped one at a million rows** *(measured)*: 1.0 µs against 0.53 for the probe's row. Rows that live go to the old heap, which the collector must move and later scan, as PATHS found ("kept" rows).

## 4. Served views at 50,000 writes a second

Each view is built over every row before the runs, then kept up to date by every commit the main thread tells `data`. Read P4's way, run in turn with the baseline (`B`, no view) and with `data` 4 on object rows (`A`, form A-R) *(measured, provisional)*. "The view adds" is the form's mean window less its base's (`A` or `B`), per batch and per changed row.

**At 1,000,000 rows**

| Form | Records a second | p99 a batch | p99 with the wake | Mean | The view adds, a batch | ... a changed row |
|---|---:|---:|---:|---:|---:|---:|
| `B`: the baseline, no view | 921,778 | 0.175 ms | 0.237 ms | 0.072 ms | | |
| `A`: `data` 4's object rows, no view | 635,346 | 0.695 | 0.801 | 0.367 | | |
| `A+sum`: `data`'s `sum('n')` on objects | 574,271 | 0.975 | 1.133 | 0.507 | 0.140 ms | 542 ns |
| `B+sum`: the same on bytes | 788,027 | 0.719 | 0.763 | 0.406 | 0.333 | 1,301 |
| `B+proj+sum`: way 2 | 914,064 | 0.622 | 0.660 | 0.357 | 0.285 | 1,113 |
| `B+ids+proj+sum`: way 2, keys as slot numbers | 947,817 | **0.381** | 0.435 | 0.227 | 0.155 | 604 |
| `A+filter`: `data`'s `filter` on objects | 573,947 | 0.785 | 0.930 | 0.434 | 0.067 | 262 |
| `B+filter`: the same on bytes | 853,215 | **0.551** | 0.604 | 0.310 | 0.238 | 928 |
| `B+id+filter`: way 1 | 508,122 | 1.095 | 1.226 | 0.542 | 0.470 | 1,825 |
| `B+ids+id+shape+filter`: ways 1 and 4b, slot numbers | 784,660 | 0.707 | 0.825 | 0.376 | 0.304 | 1,181 |
| `A+sumd`: a sum by sink on objects | 616,479 | 0.678 | 0.787 | 0.362 | within noise | |
| `B+sumd`: the same on bytes | 896,576 | 0.433 | 0.503 | 0.221 | 0.149 | 581 |
| `B+ids+proj+sumd`: way 2, slot numbers | 1,000,751 | **0.261** | **0.313** | 0.125 | 0.053 | 207 |
| `A+filterk`: a filter keeping keys, on objects | 589,080 | 0.789 | 0.904 | 0.400 | 0.033 | 128 |
| `B+filterk`: the same on bytes | 962,328 | 0.598 | 0.677 | 0.331 | 0.259 | 1,010 |
| `B+ids+proj+filterk`: way 2, slot numbers | 997,159 | **0.366** | 0.414 | 0.205 | 0.133 | 517 |
| `A+topi`: a top 10 by sink on objects | 547,953 | 0.772 | 0.891 | 0.442 | 0.075 | 293 |
| `B+topi`: the same on bytes | 607,589 | 0.880 | 0.918 | 0.483 | 0.411 | 1,605 |
| `B+ids+proj+topi`: way 2, slot numbers | 983,891 | **0.456** | 0.496 | 0.244 | 0.172 | 670 |

**At 10,000 rows**

| Form | Records a second | p99 a batch | p99 with the wake | Mean | The view adds, a batch | ... a changed row |
|---|---:|---:|---:|---:|---:|---:|
| `B` | 1,924,756 | 0.155 ms | 0.284 ms | 0.067 ms | | |
| `A` | 2,020,557 | 0.397 | 0.462 | 0.213 | | |
| `A+sum` | 1,770,166 | 0.571 | 0.636 | 0.295 | 0.082 ms | 325 ns |
| `B+sum` | 1,730,305 | 0.600 | 0.669 | 0.286 | 0.219 | 866 |
| `B+ids+proj+sum` | 2,152,354 | **0.271** | 0.383 | 0.155 | 0.088 | 347 |
| `A+filter` | 1,630,520 | 0.445 | 0.518 | 0.248 | 0.035 | 140 |
| `B+filter` | 1,891,018 | 0.445 | 0.497 | 0.211 | 0.144 | 568 |
| `B+ids+id+shape+filter` | 2,354,747 | 0.470 | 0.517 | 0.211 | 0.144 | 568 |
| `A+top`: `data`'s `za('n', 10)` on objects | 243,073 | 2.425 | 2.655 | 1.335 | 1.121 | 4,424 |
| `B+top`: the same on bytes | 72,235 | 101.1 | 101.2 | 29.0 | 28.9 | |
| `B+ids+id+proj+top`: ways 1 and 2, slot numbers | 824,817 | 2.346 | 2.470 | 1.435 | 1.367 | 5,407 |
| `A+sumd` | 2,000,720 | 0.438 | 0.495 | 0.226 | 0.013 | 51 |
| `B+sumd` | 1,542,846 | 0.399 | 0.492 | 0.208 | 0.141 | 558 |
| `B+ids+proj+sumd` | 2,244,373 | **0.217** | 0.335 | 0.106 | 0.039 | 155 |
| `A+filterk` | 1,905,614 | 0.422 | 0.487 | 0.229 | 0.015 | 61 |
| `B+filterk` | 2,168,411 | 0.420 | 0.475 | 0.203 | 0.136 | 539 |
| `B+ids+proj+filterk` | 2,233,668 | **0.257** | 0.342 | 0.114 | 0.047 | 186 |
| `A+topi` | 1,726,937 | 0.548 | 0.617 | 0.278 | 0.065 | 257 |
| `B+topi` | 1,850,593 | 0.511 | 0.570 | 0.282 | 0.215 | 850 |
| `B+ids+proj+topi` | 2,244,289 | **0.321** | 0.404 | 0.161 | 0.094 | 370 |

All *(measured, provisional)*: five 10 s rate runs, the median; three 60 s paced runs, the 99th percentile over about 35,000 batches. No collection fell inside a window at a million rows in any form *(counted)*. [The runs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/reads/results/timing.jsonl), [the readings](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/reads/results/verdict.txt).

What the tables say:

- **With a view, the bytes form still beats object rows on the whole window, by less than without one** *(measured)*. At a million rows `data` 4's `sum` gives 0.719 ms at the 99th percentile on bytes against 0.975 on objects, and its filter 0.551 against 0.785. The object form pays the fold into objects in every batch (0.367 ms at the mean with no view); the bytes form pays to make each changed row a view reads.
- **`data` 4's views themselves cost two to five times as much on bytes** *(measured, the view adds)*: at a million rows 1,301 ns a changed row for `sum` against 542 on objects, 928 for the filter against 262. Every form misses P4's batch line with a view of `data` 4's, objects included.
- **Making the row is only part of it** *(measured and reasoned)*. A whole row costs 0.2 to 0.5 µs to make (section 3); the projection saves about 0.2 µs a changed row at a million rows (1,113 against 1,301 ns for `sum`). The rest is the view's own table: `data` 4's `sum` keeps every row's `n` in a `Map` keyed by the row's key, and on bytes that key is a new string made from the notice for every change, which the `Map` must hash and compare by its text. On objects form A-R keys rows by number id.
- **Keys as slot numbers and a projection together halve a view's cost on bytes** *(measured)*: `sum` 604 ns a changed row against 1,301, and 0.381 ms at the 99th percentile against 0.719. The filter that keeps keys (`filterk`) 517 against 1,010; the sink's top 10 (`topi`) 670 against 1,605. They also cut the baseline's own telling of `data`, since no key string is made per change (section 4.1).
- **A view written to keep keys and projected values, and to take a change's prev from the change record, costs least** *(measured)*. The sum by sink, with way 2 and slot numbers, adds 207 ns a changed row at a million rows (155 at 10,000) and passes P4's batch line as the window: 0.261 ms (0.313 with the wake counted). On objects the same sink adds almost nothing (it reads two fields of objects already made), but the fold before it keeps the object form at 0.678 ms. This is V5-21 item 5's rule for `data` 5's operators *(reasoned)*.
- **Way 1 hurts the served views at a million rows** *(measured)*. Kept as a write-through of every made row, it fills the heap with whole rows (810 MB) and the collector with work (1.5 s in a 60 s run): the filter goes from 0.551 to 1.095 ms at the 99th percentile. With slot numbers and the shaped decoder it is 0.707: still worse than the filter alone. Its gain, prevs taken from kept rows, is smaller than its cost here. At 10,000 rows the stack with it is even with the plain filter (0.470 against 0.445 ms), and way 1 alone costs more there too (section 4.1).
- **`data` 4's ordered view does a pass over every row each commit** *(measured, and read in its code)*. `za('n', 10)` keeps every key in order; when a commit touches more than 32 rows it rebuilds that order in one pass over every key, merging the changed rows back in, and each comparison reads both rows from the source. At 10,000 rows that is 1.3 ms a batch on objects. On bytes each comparison is a crossing and a made row: 29 ms a batch at the mean, and it fell behind (6,377 windows for 35,157 steps; the verdict marks this reading incomplete, as its runs ran past 60 s). With field `n` kept by slot it is back to 1.4 ms, as on objects. At a million rows it does not keep up in any form (section 4.1). A top 10 kept by a sink with a reserve of 40, which rescans only when the reserve runs out, costs 670 ns a changed row on bytes with way 2 and slot numbers at a million rows.

### 4.1 Each way alone

One 60 s run is too long for every way on every view, so each way alone ran once for 10 s, paced as above, at both sizes (`run.sh ways`). With about 1,950 batches a run the 99th percentile is noisy; the table gives what the view adds to the baseline's mean window, per changed row *(measured, provisional; one run each; not P4's reading)*:

| ns a changed row, the view's cost | `sum` | `sumd` | `topi` | `filterk` | `filter` |
|---|---:|---:|---:|---:|---:|
| **1,000,000 rows**: on bytes, no way | 1,414 | 704 | 1,799 | 1,191 | 1,047 |
| Way 2, the projection | 1,271 | 314 | 1,399 | 921 | (not valid) |
| Way 4b, the shaped decoder | 1,201 | 346 | 1,352 | 886 | 800 |
| Way 3, the lazy row | 1,519 | 995 | 1,817 | 1,282 | 1,281 |
| Way 1, rows kept by slot | 2,127 | 1,510 | 2,258 | 1,649 | 1,651 |
| Keys kept by slot as text | 1,520 | 1,184 | 1,716 | 1,509 | 1,535 |
| Keys as slot numbers | 856 | 649 | 1,061 | 783 | 809 |
| **10,000 rows**: on bytes, no way | 725 | 681 | 902 | 527 | 664 |
| Way 2 | 612 | 246 | 752 | 312 | (not valid) |
| Way 4b | 659 | 414 | 753 | 378 | 539 |
| Way 3 | 922 | 942 | 1,020 | 719 | 810 |
| Way 1 | 1,147 | 818 | 1,315 | 957 | 989 |
| Keys kept by slot as text | 789 | 798 | 924 | 654 | 905 |
| Keys as slot numbers | 526 | 592 | 666 | 366 | 526 |

With no view at all, keys as slot numbers make the baseline's own window shorter (0.061 ms at the mean against 0.082 at a million rows), since no key string is made per change; keys kept by slot as text make it longer (0.171), and so do rows kept by slot (0.143), each a lookup in a column of a million slots per change *(measured, one run each)*. [The runs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/reads/results/ways.jsonl).

- **Two ways help every view: keys as slot numbers (8 to 41 % less at a million rows) and a cheaper row (the projection or the shaped decoder: 10 to 55 % less)** *(arithmetic on the table)*. The two stack: `B+ids+proj` in section 4.
- **The projection helps most where the view reads two rows a change** (`sumd` reads `row.n` and `prev.n`: 55 % less), and least under `data`'s `sum`, whose `Map` is most of its cost.
- **Three ways cost more than they save on nearly every view**: the lazy row (1 to 41 % more at a million rows), rows kept by slot as a write-through (26 to 114 % more, with 0.22 to 0.33 s of collecting in 10 s), and keys kept by slot as text (from 5 % less on `topi` to 68 % more).
- **`data` 4's ordered view at a million rows does not keep up in any form** (`run.sh side`, one 10 s paced run each) *(measured)*. On object rows (`A+top`) the main thread took the run's 1,953 steps in 5 windows; the median window took 78 s, and collecting took 18.6 s. Form A-R commits each batch through `data`'s lane on its own, so the ordered view makes its pass over every key once a batch. On bytes with field `n` kept by slot and slot numbers (`B+ids+id+proj+top`) it took 51 windows with a median of 182 ms, each holding about 38 steps: one pass a window, since the bytes form tells `data` once a take. Neither is near a batch's 5.12 ms. [The runs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/reads/results/side.jsonl).

## 5. Memory

**What a kept row costs, way 1 and P4-bytes's cache** *(measured, one run each; the heap after full collections, with 200,000 rows read at a million rows and every row at 10,000)*:

| Heap a row kept | 10,000 rows | 1,000,000 rows |
|---|---:|---:|
| P4-bytes's cache by key: the row, and its version, in two `Map`s | 373 B | 338 B |
| Way 1, the whole row kept by slot | 275 B | 265 B |
| Way 1, the row lazy (its bytes as a string) | 147 B | 129 B |
| Way 1, field `n` alone | 40 B | 32 B |
| Way 1's columns, every slot, kept or not: the rows, the kept versions, `data`'s known versions, the order kept | 28 B a slot | 28 B a slot |

For scale: building the rows at setup took 162 MB of heap for `data` 4's million object rows keyed by text, 96 MB found by number id, and 32 MB for the byte store; each figure holds the harness's own million keys, about 32 MB, and the second a list of the ids, 8 MB *(measured)*. So `data`'s own object row is about 130 B of heap keyed by text and about 56 B by number id *(arithmetic)*. A whole row kept by way 1 costs about twice that: each made row has its own text values and its own array, where the rows made at setup share their text *(reasoned)*. A kept projection costs an eighth of a kept whole row.

**With each view, at a million rows**, after setup and 3 s flat out, then full collections (`run.sh memory`, one run each) *(measured)*:

| At 1,000,000 rows | Heap | The process | Rust's own count |
|---|---:|---:|---:|
| `B`, no view | 42 MB | 345 MB | 152 MB |
| `A`, no view | 261 MB | 707 MB | 45 MB |
| `data`'s `sum`: objects, bytes, bytes with way 2 and slot numbers | 272, 95, 71 MB | 639, 472, 372 MB | |
| `data`'s filter: objects, bytes, bytes with way 1 | 249, 85, 291 MB | 611, 561, 819 MB | |
| The sum by sink: objects, bytes, bytes with way 2 and slot numbers | 261, 38, 42 MB | 713, 645, 478 MB | |
| The filter that keeps keys: the same three | 257, 50, 47 MB | 663, 643, 444 MB | |
| The top 10 by sink: the same three | 263, 95, 71 MB | 590, 756, 432 MB | |

- **On bytes a view holds only what it keeps** *(measured)*: the sum by sink nothing (42 MB, as the baseline), the filter that keeps keys its 125,000 keys (5 to 8 MB more), `data`'s `sum` and the top 10 by sink each row's `n` in a `Map` (53 MB more by text key, 29 MB by slot number). On objects every form holds the rows themselves: 249 to 272 MB of heap.
- **Way 1 brings the object heap back** *(measured)*: with a write-through of every made row the filter's heap is 291 MB after 3 s, against 85 MB without it.
- The process sizes hold memory the collector freed and the system was not given back, so they read high and vary; the heap is the reliable figure *(reasoned)*. Rust's count is its store and its tables: 152 MB for the rows as bytes, against 45 MB for form A-R's table from key to id *(counted by the addon)*.

## 6. What I would stack

All of this section is *(reasoned)* from the runs above. Nothing here is designed further.

**Stack, in this order:**

1. **On a server, `data` keys rows by slot number** (`+ids`). Rust's store already numbers every row; a change record, `data`'s pending table and every view's table then hold small numbers, not a new string per change. It is the bytes form of what form A-R already does with number ids, and it is half of the largest cut measured (section 4). The text key stays Rust's: app code that names a key (a method's context, a filter on the key) asks for it, from Rust or from a column kept by slot. What a restart, a snapshot or a slot move does to the numbers is left open (see the end of this page).
2. **Rows are made with only the fields their listeners declare** (way 2). `data` 4's declarative operators already name their field (`sum('n')`, `za('n', 10)`, `gt('n', x)`); a source can make the union of its listeners' fields, and the whole row only while some listener runs an app function on rows. The other half of the largest cut, and 2.2 to 3.6 times cheaper than a whole row to make.
3. **The shaped decoder, for whole rows** (way 4b): 1.2 to 2.1 times as fast as P4's, for any listener that needs the whole row, and for reads by key. Text values kept only where they repeat.
4. **Operators that keep keys and projected values, and take a change's prev from the change record**, as V5-21 item 5 already asks of `data` 5. The running sum written that way is the one view measured under P4's batch line at a million rows (0.261 ms). The filter that keeps keys serves its rows from Rust's bytes when a client reads them. No operator does a pass over every row per commit: an ordered view keeps a bounded reserve, as the top 10 by sink does, or an index it updates per change.
5. **A cache by slot of projected values only, bounded** (way 1, narrowed): for views that read other rows by key (an ordered view's comparisons), and for repeated reads. 32 B a kept row and 28 B a slot of columns at a million rows, against 265 B a kept whole row.
6. **The tagged encoding** (SHAPES question 2): quicker to make a row from on every shape tried, and no scan for Rust's field writes.

**Do not stack:**

- **A cache of whole rows as a write-through** (way 1 as built): it rebuilds `data`'s object heap a row at a time, and at a million rows it made the filter's batch twice as slow (1.095 against 0.551 ms).
- **Lazy rows** (way 3): not plain objects (`Object.keys`, spread and `hasOwnProperty` miss their fields), slower than the shaped decoder unless the row is wide and few fields are read, and slower in `data`'s operators, which read fields by a computed name. The Proxy form fixes the plainness and costs up to 0.4 µs a field.
- **JSON with a tagged escape**: slower to make a row from in JavaScript on every shape tried, and, in Rust, a field write must scan to its field (20 times slower on the 2 KB row, though quicker on the probe's small row).
- **Keys kept by slot as text** (`+keys`), to save making a key string per change: in the ways measured it cost more than it saved (section 4.1).
- **Binding the read buffers** is worth about 50 ns a crossing: a cheap boundary detail, not a design point.

**Still beyond reach on a server:** a first read by text key at a million rows. It costs 1.1 to 2.4 µs in every form by text key, against 0.3 to 0.5 µs for `data`'s own object row, because the bytes sit in Rust's tables and each table is a miss. Reads by slot, and a cache of hot rows, are the only ways measured that close it; the slot store of [P4-perf's Rust side](../rust/README.md), one cache-shaped place per row, should cut the misses on Rust's side *(reasoned, not measured here)*.

## How it was checked

- **Every form gives the rows and the views a fresh read gives** *(checked)*. `rd.mjs check` runs the kernel's steps inline and tells `data` every fourth step, so between folds reads must see the rows as `data` was last told, and a commit holds four steps with some rows changed more than once. A sink keeps a copy of every row as `data` was told it; it checks each change record's prev against its copy, and takes the new row from the change record for every other change and from a fresh read for the rest, so with no view some changed rows are never made and a kept row can go stale. Between folds the check reads 64 rows through `data` every third step and compares them with the copy. At the end, against a fresh read of every row (Rust's bytes, decoded by the baseline's decoder, no cache, no way): every row read through `data`, the copy, the view (the sum, the top 10's numbers, the filter's keys and rows), and with way 1 every row it keeps. A projected form is compared on `n`. In form A the rows are `data`'s own objects, so there the views and the copy are compared with them. 68 forms pass at 10,000 and at 500 rows (1,000 steps, 256,000 writes each; at 500 rows many rows change several times a commit), and 8 at a million rows (400 steps): 144 checks ([the check](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/reads/results/check.txt)).
- **The check can fail** *(checked)*. Five planted mistakes each make it fail: way 1 using a kept row as prev whatever its version (`stale`); the cache by key not dropping a row when it changes (`nodrop`); one change a commit not told to `data` (`skip`, with `data`'s sum, with the sum by sink on the stack, and with the filter that keeps keys). The sum by sink fails loudly: a later change of the row it was not told of has no prev to read.
- **The decoders make the baseline's rows** *(checked)*. Each maker in `reads.mjs make` is compared field by field with P4's lean decoder on the first 2,000 rows of each shape before it is timed, and each read form in `reads.mjs read` is compared on the first 1,000 rows.
- **The addon's own tests** *(checked)*: 20 tests (the 18 of P4-perf's main-thread copy, one for the notices' slot and one for the JSON form's field finder), and the timing of the two encodings, run apart. The lints and the format check are clean. The one new `unsafe` block, the bound buffers, says why it is sound.

## How it was measured

- **The same box, Node and `data` as P4-rust-judge** *(checked by reading the run files)*: the cloud box with 4 cores and 15 GB, Node 22.23.5, `data` 4 at `63fea66`, a fresh copy of it.
- **P4's reading, the same for every form** (`run.sh lines`). Each run is its own Node process, under a lock that keeps other timed or heavy work off the box. The forms and sizes took turns: round 1 of every form at both sizes, then round 2, and so on, with the baseline first in each round.
  - **Records a second**: the kernel thread runs flat out (it waits only when 16 committed batches wait for JavaScript); the main thread takes and tells `data`, yielding to the event loop every 64 takes, as P4's loop does; 2 s of warm-up, then 10 s counted. The median of five runs.
  - **Main-thread time per batch**: the kernel thread makes 256 writes every 5.12 ms for 60 s, judges, commits and applies them, and wakes the main thread. Read two ways, as [P4-perf, the main thread](../main/README.md) reads it: *the window*, from the wake's first line of JavaScript to its last (P4-rust-judge's reading), and *with the wake counted*, the main thread's busy time from the end of one window to the end of the next, read from the event loop's own idle time, less the collections that fell between windows. The 99th percentile over every batch of three runs, from buckets of 0.5 µs. A collection inside a window counts in it. A window that held two steps counts once, at its full time.
  - **What a view adds**: its form's mean window less its base's (B or A, no view), in the same runs; per changed row, that over the records a batch.
- **The views are built before the runs start**, over every row, so a built view's cost is in the setup, not the window. Building one over a million rows took 0.2 to 2.5 s *(measured)*.
- **The ways alone** (`run.sh ways`): one paced run of 10 s each, at both sizes, not P4's reading. The first such survey, run before the reading to pick its forms, is not kept.
- **Reads and making rows** (`run.sh reads`), each its own process, three runs, the median:
  - *Reads by key* through `data`'s own `get`, in a random order, as P4-bytes read them: at 10,000 rows every row 20 times over, each pass reading each row once first and then again in another order, every cache emptied between passes; at a million rows 200,000 rows, one pass. 20,000 other rows are read first, to warm the code.
  - *Making rows* from bytes already in JavaScript, in a random order, a million rows made a timing (100 passes at 10,000 rows); each timing run twice and the second kept. Three shapes: the probe's row (3 fields, 32 bytes tagged), ten short text fields and two numbers with no two rows alike (12 fields, 148 bytes), and a row of about 2 KB (6 fields, a long text before `n`). At 10,000 rows and a million (250,000 for the 2 KB row).
  - *The heap a kept row costs*: after full collections, with 200,000 rows read (all rows at 10,000), less the heap before, one run each.
  - *Rust's side of the encodings*: finding field `n` and writing the row with a new value, two million times, in the tagged form and in JSON, three runs.
- **Memory with each view** (`run.sh memory`): after setup and 3 s flat out, the heap and the process after full collections, one run each.

## What is not checked, and what is left open

- **The time bars.** Provisional (V5-41). The quiet machine must time them again.
- **One row shape in the pipeline.** The served views run on the probe's row (three fields, 32 bytes). Making rows was timed on two more shapes, but no view ran on them. Wider rows make projection and the lazy row pay more, and the whole-row decoders less *(reasoned from section 3)*.
- **`data` 4's operators, unchanged.** `data` 5 is to keep keys and projected values, never whole rows (V5-21 item 5), and to split its key index (item 2). The views written as sinks here (`sumd`, `filterk`, `topi`) stand in for that; they are not `data` 5's operators.
- **No clients.** A served view's changes are not sent anywhere. Sending a filter's rows to clients could copy Rust's bytes without making a row at all (PA-3's deltas from committed bytes); that was not built.
- **Keys as slot numbers (`+ids`)** are the probe's: a view's table and a change record name a row by its slot. App code that reads a key (a filter on the key, a method's context) would need the text, from Rust or a column kept by slot (`+keys`). Slots never change while the process runs, but a restart, a snapshot or a slot move would number rows anew; what `data`'s tables then hold is not designed *(reasoned)*.
- **A lazy row is not a plain object.** Its fields are getters on its class: `Object.keys`, spread and `hasOwnProperty` do not see them, and a write to a field throws in strict code. The Proxy form fixes that and costs more (section 3).
- **The cache by slot (`+id`) has a plain bound**, first in first out. No eviction rule was tuned.
- **Rust's projection into notices** (a notice carrying only the fields its listeners declared) was not built; `getField` only shows the read side of it. The notice's bytes before a change also serve reads of rows applied ahead of `data`, so a projected notice would need those kept apart *(reasoned)*.
- **The JSON form was timed apart, not in the pipeline.** Rust's store holds the tagged form; the JSON decode and Rust's JSON field set were timed alone (section 3).

## How to run it again

From the repo root. It needs Rust with the pinned toolchain, Node 22.18 or later, and a checkout of `data` at `63fea66`.

    sh probes/p4-perf/reads/run.sh build                      # the addon and its 20 tests
    DATA_DIR=<data> sh probes/p4-perf/reads/run.sh check      # lockstep checks of every form; 5 planted mistakes seen
    DATA_DIR=<data> sh probes/p4-perf/reads/run.sh reads      # reads, making rows, memory, Rust's encodings, about 30 minutes
    DATA_DIR=<data> sh probes/p4-perf/reads/run.sh lines      # P4's two lines for each form, in turn, about 3 hours
    DATA_DIR=<data> sh probes/p4-perf/reads/run.sh ways       # each way alone on each view, 10 s each, about 15 minutes
    DATA_DIR=<data> sh probes/p4-perf/reads/run.sh side       # data 4's ordered view at a million rows
    DATA_DIR=<data> sh probes/p4-perf/reads/run.sh memory     # memory with each view
    sh probes/p4-perf/reads/run.sh judge                      # the readings and tables (results/verdict.txt)
    node probes/p4-perf/reads/summary.mjs                     # this page's tables

`WORK=<scratch dir>` puts the builds elsewhere. On a shared machine `HEAVY=<a lock wrapper>` and `TIMING=<a lock wrapper>` wrap the builds and checks, and each timed run. `FORMS="..."` reads other forms. The kept files: [the runs of P4's lines](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/reads/results/timing.jsonl), [the readings](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/reads/results/verdict.txt), [the reads](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/reads/results/reads.jsonl), [the ways alone](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/reads/results/ways.jsonl), [the side runs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/reads/results/side.jsonl), [memory](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/reads/results/memory.jsonl), [the check](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/reads/results/check.txt).

## The size

Code lines, with blank lines and comments left out *(counted)*. The addon is P4-perf's main-thread copy of P4-rust-judge's; the lines it adds are counted apart.

| Part | Code lines |
|---|---:|
| Rust added: the read for a cache by slot, the bound buffers, a field's bytes, the full pass (`src/lib.rs`) | 171 |
| Rust added: the slot in a notice and in the full pass (`src/store.rs`), hashed values (`src/judge.rs`) | 21 |
| Rust added: the JSON form's field finder (`src/value.rs`) | 74 |
| Rust added, tests and the timing of the encodings | 88 |
| Making rows: the shaped decoder, the projection, the lazy row, JSON with its escape ([make.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/reads/make.mjs)) | 411 |
| The byte store behind `data`, with each way ([backing.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/reads/backing.mjs)) | 437 |
| The views, the forms, the check and memory ([rd.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/reads/rd.mjs); its timing code is P4-perf's main thread's) | 882 |
| Reads, making rows and the heap a kept row costs ([reads.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/reads/reads.mjs)) | 319 |
| The verdict, the tables and the run script ([judge.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/reads/judge.mjs), [summary.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/reads/summary.mjs), [run.sh](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/reads/run.sh)) | 333 |

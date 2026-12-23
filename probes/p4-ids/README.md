# P4 with rows named by a number id

**Finished; this page is its record.** Its code and raw runs left the tree: they are in git [at 06104b4d](https://github.com/pemrouz/fero/tree/06104b4d/probes/p4-ids).

Probe P4 asked whether one thread can judge a write, hand it to Rust and fold the committed records fast enough. It was killed on both of its lines at a million rows (the [probe sheet](../README.md), section P4): 310,602 records a second against 500,000, and 1.46 ms a batch at the 99th percentile against 0.3 ms. [P4's other ways out](../p4-ways/README.md) found that finding each row by its key is 42 % of `data`'s lane, mostly in V8's string table, because each key arrives as a new string. In P4's whole path, lookups by key take about 45 %.

This page names each row by a small number on the fold path instead, in two forms, and measures P4's whole path again with each, read against P4's same two lines, measured P4's way. **It changes neither P4's reading nor its verdict: P4 stays killed.** It ends with what each form would mean for the design.

Some words used here. A **leader** is the server that takes a group's writes. **Judging** is the check it makes before it takes a write: here, as in P4, the `version` guard (the write names the row version it last saw). A **crossing** is one call from JavaScript into Rust. The **fold** is `data` applying committed records to its rows through its hot **lane** (`lane()`). An **id** is a small whole number a row gets when it is first written. The **id table** maps a row's key to its id and back.

**Every time on this page is provisional.** It was taken on a shared cloud box with 4 cores, not on the quiet machine (V5-41). Timed runs took the box alone, one at a time, under a lock. Each claim is marked: *(measured)* a run here gave the number, *(counted)* counted from files, *(checked)* compared or proven by a tool, *(reasoned)* argued and not run.

## The answer

Naming rows by id makes P4's path faster at both sizes, and most when `data` finds the row by its place in an array. **Neither form meets either of P4's lines at a million rows** *(measured, provisional)*.

1. **Form a, the same key strings**: 411,637 records a second, 30 % more than P4's own path run in turn with it (317,808), and 1.604 ms a batch at the 99th percentile. It fails both lines.
2. **Form b, number keys**: 460,307 records a second, 45 % more than P4's path and 8 % under the rate line; 1.058 ms a batch, 3.5 times the batch line. It fails both lines. Its median batch alone, 0.539 ms, is 1.8 times the batch line.
3. **The array is what pays in form b.** With the same number keys kept in `data` 4's key `Map` (not asked; called b-map here), the path gains only 14 %, and `data`'s lane is dearer than P4's.
4. **Where the time went** (nanoseconds a record at a million rows, garbage collection apart). The lane: 1,076 in P4's path, 835 in form a, 743 in form b. The decoder: 402, then 240 and 273, since it no longer makes a string a record. The judge: 936, then 672 and 785, which now includes finding each write's id from its key (272 and 339). Garbage collection still takes 17 to 25 % of the time flat out.
5. **A read by key** costs the same in form a as today: 202 ns at a million rows with the key held. In form b it costs 307 ns with the key held (through the id table), 808 ns with a new string, and 47.5 ns with the id held.
6. **Giving ids costs little on average, but the table stops to grow** *(measured; not part of the reading)*. In the four forms of the reading every row has its id before the run, as every row exists before the run in P4. With form a's id table empty at the start, so that about 420,000 rows took their id inside each counted 10 s, the rate fell 2 to 4 % and the 99th percentile did not move. But the table is one `Map`, and it copies itself each time it passes a power of two: 38 ms at 524,289 ids. The longest batch went from 10.7 to 41.8 ms (section 3).
7. **For the design** *(reasoned, section 5)*. Form a needs nothing in `data`, only a table from id to the key's string. Form b needs an id-keyed store in `data` 5. The real question is where ids live. If they ride in the log, the bytes clients read change (SHAPES 5.1 and 5.2), and the id table becomes state that every copy and client must keep alike. If they live in one process only, Rust must keep a table from key to id on every copy and hand up an id beside each record. Either way rows stay in `data` as objects (V5-21 item 1). Form b moves `data` 5's split key index off the fold, and the id table needs that split itself.

## Against P4's two lines, at a million rows

| Form | Records a second (median of 5) | Against 500,000 | p99 a batch | Against 0.3 ms |
|---|---:|---|---:|---|
| P4 as it was read, kept | 310,602 | under: fails | 1.46 ms | over: fails |
| P4's path again, in turn with the forms | 317,808 | under: fails | 1.748 ms | over: fails |
| a, the same key strings | 411,637 | under: fails | 1.604 ms | over: fails |
| b, number keys by index | **460,307** | under: fails | **1.058 ms** | over: fails |
| b-map, number keys in `data` 4's `Map` (not asked) | 362,524 | under: fails | 1.681 ms | over: fails |

All *(measured, provisional)*, read as P4 was read: the median of five 10 s runs after 2 s of warm-up, and the 99th percentile over every batch of three 60 s runs at 50,000 writes a second (35,157 batches), garbage collection pauses inside a batch counted. [The readings](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-ids/results/readings.txt) are printed by [judge.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-ids/judge.mjs).

## 1. The forms

All the forms run P4's own code ([probes/p4](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4/p4.mjs)): its writers, its judge's guard, its two crossings into its addon, its decoder and `data` 4's lane, with batches of 256 writes. Only how a row is named on the fold path changes ([ids.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-ids/ids.mjs)).

- **P4's path**, imported unchanged. The judge looks up each write's version in a `Map` by key. A record carries the key's text. The decoder makes a new string from those bytes, keeps the version in a `Map` by key, and `data` finds the row by that new string in the object it adopted as its row table.
- **Form a, the same key strings.** Each row has an id from its first write. The judge first finds each write's id from its key (one lookup in the id table a write), then keeps the versions in a typed array by id and the batch's own versions in a `Map` by id. A record carries the id where P4's carried the key: a tag byte and the id as a varint. The decoder takes the key's string from the id table by id, so `data` gets **the same string object** each time, and keeps the version in the typed array. `data`'s rows are keyed by their strings, through `data` 4's lane unchanged.
- **Form b, number keys.** As form a, but `data`'s rows are keyed by the id itself, so the decoder hands `data` the id, and `data` finds the row at that place in an array. `data` 4 already keeps number keys this way, in its array store (key i is slot i), but only for sources made from an array, and its lane refuses those. So the probe makes a keyed source and gives it that store, in one line that reaches inside `data` 4. The lane and its write path are `data` 4's, unchanged.
- **Form b-map** (not asked). As form b, but the rows are added through the lane with number keys, so `data` 4 keeps them in its key `Map` (number to slot) and an array of rows. It shows how much of form b comes from the array itself.
- **Form a-lazy** (not asked; added by a second reader). As form a, but the id table starts empty, so each row takes its id at its first write in the run, on the clock. It prices giving ids, which the other forms do before the run (section 3).

Why the same string object matters *(checked, in a separate small run)*: once a string has been used as a property name, V8 turns it into a thin string that points at its stored copy, so the next use finds the copy at once. A new string with the same letters must first be looked up in V8's string table, which at a million rows holds over a million strings ([P4's other ways out](../p4-ways/README.md), section 2).

A row's id needs a key step of its own. SHAPES 5.1 gives a step tag 1 (text) or 2 (a number, which a user's key may be). A row's id is neither, so the probe gives it tag 3 *(reasoned)*. It is 4 to 5 bytes a record shorter than P4's at a million rows: 42.5 bytes against 46.3 to 47.4 *(measured)*.

## 2. The readings at both sizes

| Rows | Form | Records a second (median of 5, and the range) | p99 a batch | The runs alone | Median a batch |
|---|---|---:|---:|---|---:|
| 1,000,000 | P4's path | 317,808 (290,950 to 329,193) | 1.748 ms | 1.294, 1.386, 2.794 | 0.754 ms |
| 1,000,000 | a | 411,637 (357,786 to 430,731) | 1.604 ms | 1.037, 1.087, 2.078 | 0.608 ms |
| 1,000,000 | b | 460,307 (436,591 to 477,411) | 1.058 ms | 0.870, 1.151, 1.151 | 0.539 ms |
| 1,000,000 | b-map | 362,524 (361,572 to 384,084) | 1.681 ms | 1.188, 1.829, 1.544 | 0.734 ms |
| 10,000 | P4's path | 823,081 (744,944 to 887,404) | 1.188 ms | 0.816, 0.911, 1.387 | 0.502 ms |
| 10,000 | a | 1,090,767 (995,348 to 1,174,339) | 0.795 ms | 0.586, 0.718, 0.954 | 0.333 ms |
| 10,000 | b | 1,268,696 (1,193,227 to 1,290,429) | 0.700 ms | 0.598, 0.715, 0.792 | 0.341 ms |
| 10,000 | b-map | 1,061,464 (968,011 to 1,082,970) | 0.837 ms | 0.721, 0.776, 0.980 | 0.425 ms |

All *(measured, provisional)*.

- **Form b is the fastest at both sizes, and form a next** *(measured)*. At a million rows, flat out, a record takes 3.15 µs in P4's path, 2.43 µs in form a and 2.17 µs in form b *(arithmetic: one over the rate)*. At ten thousand rows the gains are larger: 33 % for form a and 54 % for form b.
- **Form b is near the rate line, not over it** *(arithmetic)*. 500,000 a second allows 2 µs a record. Form b would have to lose 0.17 µs a record (8 %), form a 0.43 µs (18 %). The five runs of form b ran from 436,591 to 477,411: none reached the line.
- **No form is near the batch line** *(measured)*. Form b's best run was 0.870 ms, 2.9 times the line. Its median batch, 0.539 ms, is 1.8 times the line. At ten thousand rows every form crosses the line too.
- **On the batch line, forms a and b are close when the box is quiet** *(measured)*. Form b's 99th percentile over the three rounds is lower mostly because of the slow third round. In round 2 form a was below form b (1.087 against 1.151 ms), and in a second reader's later runs too (0.861 against 0.875 ms, one run each). On the rate, form b was ahead of form a in all five rounds.
- **The third round of paced runs was slow** *(measured)*: for every form at ten thousand rows, and for P4's path and form a at a million. P4's path gave 2.794 ms in round 3 against 1.294 and 1.386 ms before, and form a 2.078 against 1.037 and 1.087. The forms took turns, so the box, not a form, is the likely cause *(reasoned)*. Round by round, form a's p99 is 0.74 to 0.80 of P4's path, and form b's 0.41 to 0.83 *(arithmetic)*. The reading pools all three rounds, as P4's did.
- **P4's path in turn with the forms agrees with P4's kept runs** *(measured)*: 317,808 records a second against 310,602. Its p99, 1.748 ms against 1.46 ms, is lifted by the slow third round.
- **50,000 writes a second fit, as in P4** *(measured)*: every paced run held 50,002 to 50,004 writes a second. At a million rows the batches took 15 to 17 % of the thread in P4's path, 12 to 15 % in form a and 10 to 12 % in form b *(arithmetic: the mean batch over the 5.12 ms between batches)*.

### Garbage collection and memory

| Rows | Form | Collecting, flat out, in each 10 s (median, and the range) | A record's share of it | Longest pause flat out | Pauses inside a paced batch | Longest pause paced | Heap kept, once collected |
|---|---|---:|---:|---:|---:|---:|---:|
| 1,000,000 | P4's path | 1.88 s (1.86 to 1.93) | 601 ns | 35 to 46 ms | 1 of 606 | 51.5 ms | 266.3 MB |
| 1,000,000 | a | 2.50 s (2.45 to 2.56) | 619 ns | 34 to 39 ms | 0 of 564 | 54.4 ms | 278.3 MB |
| 1,000,000 | b | 2.16 s (2.13 to 2.54) | 464 ns | 16 to 23 ms, and once 485 ms | 0 of 528 | 59.3 ms | 246.8 MB |
| 1,000,000 | b-map | 1.75 s (1.71 to 1.79) | 473 ns | 19 to 31 ms | 0 of 541 | 35.4 ms | 278.2 MB |
| 10,000 | P4's path | 0.76 s | 94 ns | 5 to 36 ms | 0 | 13.5 ms | 13.6 MB |
| 10,000 | a | 0.94 s | 83 ns | 4 to 7 ms | 0 | 11.5 ms | 13.6 MB |
| 10,000 | b | 0.89 s | 70 ns | 4 to 9 ms | 0 | 9.2 ms | 13.3 MB |
| 10,000 | b-map | 0.80 s | 76 ns | 6 to 14 ms | 0 | 7.1 ms | 13.9 MB |

The collecting time and the pauses are *(measured)*; a record's share is the collecting time over the records of each run, the median of five *(arithmetic)*. The heap kept is a separate run: 3 s flat out, then two full collections *(measured)*.

- **A record costs about as much collecting in form a as in P4's path, and less in form b** *(measured)*: 619 and 464 ns a record, against 601. Form a collects for longer in each 10 s only because it folds more records in them. At a million rows collecting takes 17 to 25 % of the time flat out, about what it took in P4.
- **One long pause** *(measured)*: one of form b's five runs had a pause of 485 ms; its other four runs' longest were 16 to 23 ms. Its cause was not found. It is far from any reading's percentile. Long pauses came again in a second reader's later runs, between batches: 152 ms in a paced run of form b, and 185 ms in the paced run of form a-lazy. So they are not form b's alone.
- **Paced, the pauses fell between batches** *(measured)*: one of 2,239 pauses at a million rows fell inside a batch, in P4's path. As P4 found, the engine collects in the gaps.
- **Each form keeps about the same memory** *(measured)*: 247 to 278 MB of heap at a million rows once collected, and 485 to 539 MB in all. Form a swaps P4's `Map` of versions for the id table's `Map` and a typed array of 4 MB; form b swaps the adopted object of a million keys for an array, and adds the id table *(reasoned)*. The heap read at the end of each timed run (344 to 1,169 MB at a million rows) holds garbage not yet collected, so it says little about what a form keeps.

## 3. Where the time goes

P4's own measure of the parts, run three times for each form at each size, with each write's lookup of its id (`names`) timed apart from the rest of the judge. Each garbage collection pause is filed under the part it fell in and taken out, since pauses do not land in the same part from one form to the next (below). Nanoseconds a record, each part the median of three runs:

| Rows | Form | Writers | Names | Judge | Crossings | Decoder | Lane | In all | Garbage collection |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| 1,000,000 | P4's path | 89 | | 936 | 16 | 402 | 1,076 | 2,519 | 586 |
| 1,000,000 | a | 91 | 272 | 400 | 16 | 240 | 835 | 1,855 | 678 |
| 1,000,000 | b | 128 | 339 | 446 | 18 | 273 | 743 | 1,947 | 511 |
| 1,000,000 | b-map | 105 | 321 | 394 | 17 | 260 | 1,246 | 2,367 | 488 |
| 10,000 | P4's path | 29 | | 341 | 14 | 295 | 477 | 1,156 | 95 |
| 10,000 | a | 28 | 51 | 229 | 13 | 177 | 354 | 852 | 93 |
| 10,000 | b | 25 | 48 | 221 | 12 | 169 | 262 | 737 | 74 |
| 10,000 | b-map | 26 | 50 | 223 | 12 | 170 | 374 | 852 | 79 |

*(measured, provisional; not part of the reading)*. "In all" is the median of each run's sum. The parts are separate runs with timers in them, so they do not add up to the rate runs' time a record.

- **The lane gains most in form b** *(measured)*: 1,076 ns a record in P4's path, 835 in form a, 743 in form b. Form a saves V8's string table and the new string; form b also saves `data`'s lookup in its row table.
- **What is left of the lane in form b is the row, not the key** *(reasoned)*. At ten thousand rows form b's lane takes 262 ns; at a million, 743. The code is the same, so the extra 481 ns is memory: the array and the row objects no longer fit in the processor's caches, and the row is read, copied and stored back for every record.
- **The decoder saves 130 to 160 ns a record** *(measured)*: it no longer makes a string, and keeps the version by index, not in a `Map` by key.
- **The judge gains less, because each write's id must be found first** *(measured)*. Without the lookup the judge drops from 936 to 400 and 446 ns. The lookup of each write's id from its key takes 272 to 339 ns at a million rows, so the judge as a whole saves 151 to 264 ns. That lookup is now the largest single step after the lane.
- **In b-map the lane is dearer than in P4's path** *(measured)*: 1,246 against 1,076 ns. Finding a number key in `data` 4's `Map` of a million keys costs more than P4's lookup of a new string in the adopted object. So number keys pay only when the store is an array *(reasoned)*.
- **The crossings stay under 1 %** *(measured)*: 16 to 18 ns a record at a million rows.
- **Where the pauses fall** *(measured)*. In P4's path and form a almost every pause began outside every part; in P4's path a separate run showed them starting just after a batch's fold. In forms b and b-map 60 to 65 % of the collecting fell inside the decoder, the lane or the judge. So the parts are given without pauses, and the last column counts every pause, wherever it fell.

### Giving ids on the clock

In forms a, b and b-map every row has its id before the run: P4 makes every row before the run, and a row gets its id at its first write. So those runs time only finding an id that exists. Form a-lazy times giving ids too: form a with the id table empty at the start, so each row takes its id at its first write in the run. The rows in `data` are still made before the run, as in P4. Two rate runs and one paced run of each, in turn, at a million rows ([the runs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-ids/results/lazy.jsonl)):

| Form | Records a second | p99 a batch | p99.9 a batch | Longest batch | Batches over 10 ms |
|---|---:|---:|---:|---:|---:|
| a | 432,636 and 436,311 | 0.909 ms | 2.528 ms | 10.7 ms | 1 |
| a-lazy | 425,358 and 420,382 | 0.913 ms | 3.752 ms | 41.8 ms | 3 |

*(measured, provisional; not part of the reading)*. In each rate run of a-lazy, about 420,000 rows took their id inside the counted 10 s: about one write in ten. In its paced run, 950,408 rows took their id in the 60 s *(counted from the runs)*.

- **On average it costs little** *(measured)*. The rate falls 2 to 4 %, and the 99th percentile does not move. In a separate small run, a new id cost 500 to 560 ns at a million rows, against 160 to 190 ns to find one that exists *(measured by the second reader; not kept)*.
- **The table stops to grow** *(measured in a separate small run; the link to the long batch is reasoned)*. The id table is one `Map`. Each time it passes a power of two it copies itself into a bigger one: 16 ms at 262,145 ids, 38 ms at 524,289. The paced run's longest batch, 41.8 ms against 10.7 ms in form a, is most likely that copy. It is the stall V5-21 found in `data` 4's one key `Map` (249 to 304 ms at 4.2 million keys), and it has the same cure: split the table into small ones, as `data` 5's key index does (V5-21 item 2).
- **Nothing gives an id back.** No form removes a row.

## 4. A read by key

In form a, `data`'s rows stay keyed by their strings, so a read by key is `data` 4's read as it is. In form b, a read by the user's key first finds the id in the id table, then the row by index. [reads.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-ids/reads.mjs) times `data`'s own read of a random row (`get` on the source), each way three times. Nanoseconds a read, the median:

| Way | 10,000 rows | 1,000,000 rows |
|---|---:|---:|
| Form a's store, the key held (the string the row was written with) | 34.0 | 202.1 |
| Form a's store, the key a new string (as from a message) | 155.2 | 595.4 |
| Form b's store, the key held, then the id table, then the row | 34.2 | 306.6 |
| Form b's store, the key a new string, then the id table, then the row | 103.2 | 808.1 |
| Form b's store, the id held (as a handle that kept it), then the row | 4.4 | 47.5 |

*(measured, provisional; not part of the reading)*. The reads are random rows in a tight loop, so the processor overlaps their misses: these are the cost of each read in a stream of reads, not the time of one read alone *(reasoned)*.

- **At a million rows, a read by key costs more in form b than today** *(measured)*: 307 against 202 ns with the key held, and 808 against 595 ns with a new string. The id table is one more table of a million keys to look in.
- **A read that holds the id is the cheapest of all** *(measured)*: 47.5 ns at a million rows, four times cheaper than today's read with the key held.
- **A write that comes over a link brings a new string** *(reasoned from the table)*. Its lookup of the id costs about what the "new string" row costs, less the row: about 760 ns at a million rows, against about 260 ns with the key held. P4's writers, and so every form here, hand the judge the very strings the tables hold. So the judge's figures are a floor, in P4's path too.

## 5. What each would mean for the design

All of this section is *(reasoned)*, from the runs above and the shapes in [SHAPES](../../spec/SHAPES.md). Nothing here is designed further or built.

### Where the id table lives, and who gives ids

The probe gave ids in JavaScript, on the leader's main thread, and put them in the records it handed to Rust. In the real design those committed records are the log: the same bytes go to the journal, to each follower and to clients (SHAPES 5.3, "encoded once"; 11.11: a `DELTA` sends the log's own record bytes). So there are two ways to take it, and they differ a lot.

1. **Ids in the log, the same on every copy.** The leader gives a row its id at the row's first write, and the record says so: the key and the id the first time, the id alone after. Every follower and every client builds the same table from the log, in order. The table becomes state every copy must keep alike. A picture (`SNAP`) carries each row's id beside its key. A slot move carries its rows' ids. A restore keeps them. An id is never given twice in a resource. With many groups (V5-18) each group's leader gives ids, so ids must come from ranges that do not overlap, for example numbered within each slot. Ids numbered within each slot are not dense in one process, so form b's array would be full of holes; a dense index is one a single process gives, as in way 2. A removed row's id cannot be given again while any copy or client may still hold it.
2. **Ids inside one process only.** The log keeps keys, so SHAPES 5.1 and 5.2 do not change and clients never see an id. Then the crossing carries ids beside the log's bytes: with each committed batch, Rust hands up one id per record, and the decoder skips the key's text and takes the id. Rust must give the ids on every copy, since a follower has no judge: it keeps a table from key to id, looks up each record's key on its own threads, and tells JavaScript each new id with its key before the first record that uses it. JavaScript keeps the table from id to key (form a), or the rows by id and a table from key to id (form b). On a leader the judge also needs each write's id, since the versions are kept by id, so JavaScript looks it up from the write's key, as the probe did: the `names` part above.

Way 2 keeps every byte a client reads. Its cost is a second table in Rust, its lookup on Rust's threads, and the rule that keeps the two tables in step. Way 1 changes the bytes clients read and adds a table every copy and client must keep alike, with its own rules.

### The same across copies, or within one process

As probed, the ids were in the records, so they were the same on every copy that read those records: way 1. The probe has one process, so it does not show the rules way 1 needs (pictures, moves, restores, ranges per group). Way 2 gives ids that hold within one process and mean nothing outside it. A restart builds its table again from the journal or a picture, in any order.

### What a read by a user's key costs

- **Form a.** Nothing changes. `data`'s rows stay keyed by their strings, so a read by key is `data`'s read as today (section 4).
- **Form b.** A read by the user's key first finds the id in the table from key to id, then the row by index: about half as dear again as today at a million rows. A read that holds the id skips the lookup and is the cheapest read measured. So P-01's held read under 100 ns is easier, not harder, for a handle that keeps its row's id.
- **Writes.** App code names rows by key (a method's handler writes `ctx.data[key]`). So in both forms the judge pays one lookup from key to id a write, more for a write that came over a link (section 4).

### What changes in `data` 5

- **Form a needs nothing in `data`.** The gain is only that `data` gets the same string object each time, so V8 finds its stored copy of the key at once. fero could keep that table beside `data`, or `data` 5's own key index could give it, since it holds each key's string already. `data` 5's split key index (V5-21 item 2) still runs once a record.
- **Form b needs an id-keyed store in `data` 5**: the rows in an array by id, and the keys in a table beside it (key to id), used for reads by key and for a new row, not on every record. The lane takes records that name a row by id. `data` 4 has much of this already, in its array store, but only for sources made from an array, which its lane refuses; the probe gave it to a keyed source by hand. Two things that store does not do *(checked by reading `data` 4's store)*: it leaves its array form at the first removal, building a key `Map` (from then on every lookup costs what form b-map's does), and in that form its compaction moves rows to new slots. Under form b an id is a row's place for good, so a removal must leave a hole, and compaction must not move rows. And every key `data` shows would be an id: in its iteration, its views' keys and the changes it hands subscribers. `data` 5's operators keep keys (V5-21 item 5), so under form b they keep ids, and each key a user sees must go back through the table from id to key, inside `data` or around it.
- **Either form adds a table of a million keys**, from key to id, that grows as rows are made. As one `Map` it stops to grow (section 3), so it needs the split that V5-21 item 2 gives `data`'s key index. Under form b it can be that index; under form a it sits beside it.
- **V5-21.** Neither form changes item 1: rows stay in `data` as objects, and `===` holds for object rows (item 4). Form a touches nothing in V5-21. Form b moves item 2's split key index off the fold: it becomes the table from key to id, and if a row's id is its slot, `data`'s key index and the id table are one table. Snapshots and pictures stay "rows as key, version and bytes" under way 2; under way 1 they must carry each row's id too.
- **The record bytes clients read (SHAPES 5.2).** Way 2 does not touch them. It changes only what crosses between Rust and JavaScript (10.2 and 10.3): an id with each committed record, and each new id with its key. Way 1 changes 5.1's key step: a row named by id needs a tag of its own, since a user's key can itself be a number. That is a change every client must understand (11.11, whose rule 3 gives key step tags no class yet), and every client keeps the table.

### Against the lines

Neither form meets P4's lines here, so taking one does not by itself let slice 1a start.

- **The rate line.** Form b comes within 8 % of it. If each write named its row by id, as a handle that kept the id would, the judge would skip its lookup of 339 ns: about 1.83 µs a record, near 546,000 a second *(rough arithmetic: a part from the parts runs taken from the rate runs' time; not run)*. Writes that come over a link go the other way: their new strings make the lookup about 500 ns dearer (section 4).
- **The batch line.** It stays 3.5 times away. Form b's lane alone, with the key lookup gone, still takes 743 ns a record at a million rows, and the line allows 1.17 µs a record for the whole path at the 99th percentile *(arithmetic)*. [P4's other ways out](../p4-ways/README.md), section 5, found that the two lines disagree; that stands.

## How it was measured

- **The same box, Node and `data` as P4** *(checked by reading the run files)*: the cloud box with 4 cores, Node 22.23.5, `data` 4 at `63fea66`. The addon was built again from [probes/p4](https://github.com/pemrouz/fero/tree/06104b4d/probes/p4) and is the same bytes as P4's own build *(checked)*.
- **P4's reading, the same for every form.** Each run is its own Node process, under a lock that keeps other timed or heavy work off the box. The forms took turns: round 1 of all four forms at both sizes, then round 2, and so on. Records a second: 2 s of warm-up, 10 s counted, records over the wall time of the 10 s; the median of five runs. Main-thread time per batch: one batch of 256 writes every 5.12 ms for 60 s; a batch's window holds its judging, the two crossings and the fold; a pause inside a window is part of that batch; the 99th percentile over every batch of three runs, read from buckets of 0.5 µs as P4's verdict script reads it. Both measures are the copy of P4's in [P4's other ways out](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-ways/measure.mjs), at 256 writes a batch.
- **The load average** at the start of each timed run was 0.01 to 1.71 *(counted from the run files)*.
- **The parts** ([ids.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-ids/ids.mjs), `parts`): P4's own measure, 2 s of warm-up and 5 s counted, with marks at the end of each part of every counted batch; each pause is filed by its start time.
- **The heap kept** (`live`): 3 s flat out, then two full collections, then the heap's size.
- **The reads** ([reads.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-ids/reads.mjs)): 1 s of warm-up and 3 s counted, in blocks of 4,096 reads; the keys and ids are made before each block, outside the window, so each new string is new to the read that uses it.

## How it was checked

- **Rows equal a plain model** *(checked)*. In forms a, b, b-map and a-lazy, at 10,000 rows (512,000 writes) and at a million (256,000 writes), a plain model took the same writes one at a time. Every row in `data` equals the model's, every version equals the model's, and every count agrees. The counts equal P4's own check: 495,385 and 250,844 writes folded. One write in 50 carried an older version on purpose; the guard refused every one ([the check](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-ids/results/check.txt)).
- **The check can fail** *(checked)*. Four planted mistakes each make it fail, in form a and in form b: a judge that does not see the writes judged earlier in the batch, a fold that does not keep the versions, a fold that drops one record a batch, and a lookup that gives a neighbour's id one write in 64.
- **Each store is the one claimed** *(checked)*: each check line reads it back. Form a's store keeps the adopted object; form b's is the array store with no key `Map`; form b-map's has a key `Map` of a million number keys.
- **The crossing was real** *(checked)*: one `handIn` and one `take` call a batch, by the addon's own counters.
- **The timed code is the code here** *(checked)*: since the timed runs, only the parts measure (the pauses filed by part), the heap mode and the removal of an unused mode changed in [ids.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-ids/ids.mjs). The judge, the decoder, the fold, the setup and the loop the measures time did not. A second reader then added form a-lazy: a few lines in the setup, the check and the printed counts, none of them on the other forms' path.
- **The same string object** *(checked, in a separate small run)*: V8 reports a key string used as a property name as a thin string, and a new string with the same letters becomes one only after a lookup.
- **One round more, at a million rows** *(measured, provisional; not part of the reading, [kept apart](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-ids/results/again.jsonl))*. One more paced run and one more rate run of each form, in turn, after the reading. Paced, at the 99th percentile: P4's path 3.129 ms, form a 1.361, form b 1.274, b-map 1.767. Flat out: 301,839, 370,878, 442,814 and 373,824 records a second. The box was slower than in the reading, for P4's path too. Form b stayed the fastest on both measures, and no form came near either line.
- **A second reader ran it again** *(measured, provisional; not part of the reading; not kept)*. One rate run and one paced run of each form at a million rows, in turn, under the same lock. P4's path: 318,586 records a second and 1.101 ms a batch at the 99th percentile. Form a: 421,219 and 0.861 ms. Form b: 480,392 and 0.875 ms. Form b-map: 389,209 and 1.121 ms. Every form crosses both lines again; form b is 4 % under the rate line. The box was quieter than in the reading's third round, so each 99th percentile is lower.
- **Every write changes its row** *(checked by the second reader)*. Over 1,000 batches at a million rows and 2,000 at ten thousand, in each of the four forms, not one of the 255,963 and 505,371 records left its row as it was, and no row took two records in one batch. So `data` never skips a write as unchanged.
- **The keys are spread evenly** *(checked by the second reader)*. The writes a row and the records a row fit a uniform spread: a chi-square of 0.96 to 1.00 a degree of freedom, at both sizes. They are the same in every form, since the writers replay one seed.

## What is not checked, and what is left open

- **The time bars.** Provisional (V5-41). The quiet machine must time them again.
- **The id table is not designed.** P4's writers never make a new row and never remove one. So in forms a, b and b-map every id is given before the run, off the clock, as P4 makes every row off the clock. Form a-lazy gives ids on the clock (section 3), but no form gives one back, and no form b run gives ids on the clock. There is no table in Rust, no ids across copies, no picture, move or restore with ids.
- **The writers hold the keys' own strings.** A write that comes over a link brings a new string, which makes its lookup dearer in every form (section 4).
- **Form b's store was given by hand.** One line reaches inside `data` 4 to give a keyed source its array store. `data` 4 does not offer that.
- **The slot is still the hash of the key's letters**, as in P4, once a write. A table of each row's slot by id would save a few nanoseconds more.
- **The 485 ms pause** in one of form b's rate runs is not explained. It does not move the median.
- **As in P4**: one row shape and one key shape, keys spread evenly, no views, no disk, no network, no Raft, Node 22 on Linux in a virtual machine.

## How to run it again

From the repo root. It needs Rust with the pinned toolchain, Node 22.18 or later, and a checkout of `data` at `63fea66`.

    sh probes/p4-ids/run.sh build                            # P4's addon, built from probes/p4
    DATA_DIR=<data> sh probes/p4-ids/run.sh check            # ends `ok p4-ids check`
    DATA_DIR=<data> sh probes/p4-ids/run.sh timing           # the reading, about 30 minutes
    DATA_DIR=<data> sh probes/p4-ids/run.sh parts            # where the time goes, about 4 minutes
    DATA_DIR=<data> sh probes/p4-ids/run.sh live             # the heap kept
    DATA_DIR=<data> sh probes/p4-ids/run.sh lazy             # ids given on the clock, about 4 minutes
    DATA_DIR=<data> sh probes/p4-ids/run.sh reads            # a read by key, about 3 minutes
    sh probes/p4-ids/run.sh judge                            # the readings, from results/

`WORK=<scratch dir>` puts the builds elsewhere. On a shared machine `HEAVY=<a lock wrapper>` and `TIMING=<a lock wrapper>` wrap the builds and each timed run. The kept files: [the runs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-ids/results/timing.jsonl), [the parts](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-ids/results/parts.jsonl), [the heap](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-ids/results/live.jsonl), [ids given on the clock](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-ids/results/lazy.jsonl), [the reads](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-ids/results/reads.jsonl), [the check](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-ids/results/check.txt), [the readings](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-ids/results/readings.txt), and the one round more, [kept apart](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-ids/results/again.jsonl).

## The size

Code lines, with blank lines and comments left out *(counted)*.

| Part | Code lines |
|---|---:|
| The id table, the encoder's id record, the judge and the fold by id | 172 |
| The setup of the five forms | 34 |
| The parts measure, with pauses filed by part, and the heap mode | 124 |
| The check, its model and its planted mistakes | 93 |
| The command line and imports, with a-lazy's counts | 60 |
| The reads | 73 |
| The readings script and the run script | 264 |

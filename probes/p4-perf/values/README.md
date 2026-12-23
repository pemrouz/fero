# P4-perf: how a value comes back (SHAPES question 2)

**Finished; this page is its record.** Its code and raw runs left the tree: they are in git [at 06104b4d](https://github.com/pemrouz/fero/tree/06104b4d/probes/p4-perf/values).

[Card 0005](../../../spec/cards/0005-reads-values.md)'s question 2 has two parts that users can see. When a row is read back, are an object's keys in the order JavaScript gave them, or sorted? And does a field set to `undefined` come back? The owner did not pick. Under V5-40 the choice is then the builder's, made on speed, by a probe whose reading is fixed before it runs. This page is that probe. It times the four forms on the paths the choice touches, on servers and on clients, and reads them by the rule written before the first timed run.

Some words used here. **K1** keeps an object's keys in the bytes in the order JavaScript gives them; **K2** sorts them by their bytes. **U1** keeps a field that holds `undefined` (tag 2 of SHAPES section 4); **U2** drops it when the value is encoded. The draft is K1+U1. A **place** is a row's fixed spot of 128 bytes in a server's row store. **Applying** a write is changing a row's bytes in Rust; **folding** a record is a client changing its object row through `data` 5's **lane**, the call that takes fero's records into a `data` source. The **strict check** is Rust's test that a value's bytes are in their one legal form before they enter the log. **`equals`** is the built-in check that compares a row's value with a value a write names (V5-42).

**Every time on this page is provisional** (V5-41). It was taken on the shared cloud box with 4 cores, not on the quiet machine; each timed run held the box alone under a lock. Only differences measured in turn in one session count. Each claim is marked: *(measured)* a run here gave the number, *(counted)* counted from files or runs, *(checked)* proven by a run or a test here, *(reasoned)* argued and not run.

## The answer

1. **Key order: no clear winner, so the draft stands: keys come back in JavaScript's order (K1)** *(measured, provisional; [the verdict](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/values/results/verdict.txt))*. K2 was faster by 5 % or more in 90 of the 174 cases, K1 in 14; 13 were ties, and 57 were unsettled, because this box's runs spread so widely that two sets of runs disagreed. The reading lets a form win only with no case lost or unsettled, so neither wins. Those two rules are stricter than the lead's rule; read path by path, and with unsettled cases not counted against a winner, K2 would have won ([the verdict](#the-verdict-by-the-reading)) *(reasoned)*.
2. **`undefined`: no clear winner, so the draft stands: a field set to `undefined` is kept (U1)** *(measured, provisional)*. U2 was faster in Rust and in views, but on a client a field written as `undefined` becomes a remove under U2, and `data` 5's remove cost 1.4 to 1.8 times the set U1 makes.
3. **Where K2 is faster, it is much faster** *(measured)*. Rust's `equals` is 3.5 to 11 times as fast whenever the two values' bytes differ (equal values written in another key order, or values that differ): 7 to 14 ns against 39 to 111 at 10,000 rows. A view's function for each row runs 2.3 to 4 times as fast over rows written in 4 key orders at 10,000 rows, since K2 makes them one shape; at a million rows, where memory sets the time, 1.4 to 3 times for R and up to 1.3 times for F and N. A client adding a key folds 17 to 30 % faster, where the cases settled; but that gain most likely comes from writing the rebuilt object whole, which a K1 client could do too ([faster forms](#faster-forms-found), item 3) *(reasoned)*. With the encoder this probe found (item 6), sorting at encode cost about nothing: 5 of the 6 cases of P6 tie, and one was lost by 7 %.
4. **Where K2 lost, it was mostly where both forms do the same work** *(measured)*: 11 of its 14 losses were over rows in one key order, where the two forms differ only in where each field sits. Differences there reached 30 % either way, which says more about the box, or where objects fall in memory, than about the forms *(reasoned)*.
5. **Apps seldom write one resource's rows in more than one key order** *(counted)*: none of the 22 patterns of the design record, and one of 19 resources in v4's examples (the kanban board, whose users add fields in any order). So K2's largest gains, on rows in several key orders, rarely apply.
6. **Faster forms found** *(measured in side runs, indicative)*: an encoder that makes one small function for each list of keys it meets takes about a third less time than the stacked form's loop, in every form; and K1's `equals` got about twice as fast by walking both objects in step before searching.
7. **The checks found two things the spec must say** *(checked)*. Under U1, `data` 5 already drops a field written as `undefined` when the field is absent, and removes nothing from a field that holds `undefined`; the server's apply must copy both laws, or the server and a client hold different rows. And a field write below an array or bytes gives a different row in `data` 5 than "a parent that is not an object becomes `{}`".

## Reading, fixed before the run

Written before any timed run of this folder. The lead's rule is kept whole; where this reading is stricter, it says so.

### The four forms

- **K1**: an object's keys sit in the bytes in the order JavaScript gives them (`Object.keys`). **K2**: they sit sorted by their UTF-8 bytes, shortest first on a tie of the common part. Every object is sorted, nested ones too.
- **U1**: a field set to `undefined` is kept, as tag 2. **U2**: it is dropped when the value is encoded, and a field write of `undefined` is sent as a remove of that field. An `undefined` inside an array keeps tag 2 in both forms: question 2 asks about fields.
- **The draft is K1+U1.** The key-order comparison holds U at U1 (K1+U1 against K2+U1). The `undefined` comparison holds K at K1 (K1+U1 against K1+U2).
- **Each form is built as fast as I can make it before the timed runs.** Short side runs that are not part of the reading may guide that. The code's checksum is written to `results/code-before-run.txt` before the first timed run and checked again at the end.
- **The server and the client must keep the same row** (spec/NOTES item 50). So each form's Rust apply and its client fold follow the same laws, including `data` 5's laws for `undefined` where they apply (a field write that changes nothing writes nothing; a remove of a field that holds `undefined` removes nothing). Under K2 the client's fold puts a new key in its sorted place, and that work is timed in P4.

### Row shapes

- **R**, the probes' row: `{ name: 'user', n, tags: ['a', 'b'] }` (38 bytes of key and value).
- **F**, a flat row of 6 fields: `{ id: 'u' + i, name: 'Ada Lovelace', n, score: n + 0.5, active: true, city: 'Paris' }`.
- **N**, a row with one nested object: `{ name: 'user', n, addr: { city: 'Paris', zip: '75001' } }`.
- **Fu**, for the `undefined` comparison only: `{ id: 'u' + i, name: 'Ada Lovelace', n, nick: undefined, active: true, city: 'Paris' }`.
- **Key orders.** Each shape has a fixed list of key orders; the first is the order written above. Rows "in k orders" means row i is written in order number (i × 2654435761 mod 2^32) mod k of that list, so the orders are mixed through the rows. N's orders change the order of both levels. R has only 6 orders, so where 8 are asked R uses its 6.
- **Sizes**: 10,000 and 1,000,000 rows, wherever the path has a row count.

### The paths timed

Each is timed for K1 against K2, and for U1 against U2 where it touches `undefined` (the Fu cases).

- **P1, the server's apply in Rust**, ns a write. Rows sit in fixed places of 128 bytes, as in the stacked form's slot store; a write goes straight to its row's place, as the judge's parts let it. Three writes, each over rows in 1 and in 4 key orders:
  - **a whole-row write**: the strict check of the write's value, then its copy into the place;
  - **a field write to a key the row has** (`n`; for N, `addr.zip`): the check of the value, then the field found and its value replaced;
  - **a field write that adds a key** (`m`; for N, `addr.m`): the field looked for, then added (K1 at the end, K2 in its sorted place).
  - The **strict check** refuses bytes that are not the form's one legal form: a malformed value, nesting past 60, two equal keys in one object (K1 tests each key against every earlier one; K2 tests each key against the one before, which must sort before it), and under U2 a field that holds tag 2.
  - Fu: a whole-row write, and a field write of `undefined` to `city` (U1 sets it to tag 2; U2 removes the field).
- **P2, Rust's `equals` check** (the built-in check of V5-42), ns a check, the row's bytes against a value's bytes, deep and by value. K1 compares the bytes first and, when they differ, compares field by field, finding each key in the other object; K2 compares the bytes alone, since equal values have equal bytes. Four cases: equal, in the row's key order; equal, in another key order; one field different, in the row's order; one field different, in another order. Fu: equal, and one field different.
- **P3, a server read**, ns a read: a row's bytes, already on the JavaScript side, made into a frozen JavaScript object by the stacked form's shaped decoder, nested objects and arrays frozen too. Over rows written in 1, 2, 4 and 8 key orders (R: 1, 2, 4 and 6). The decoder keeps a small built function for each key order it meets, up to 8 for each count of fields, in both forms. Fu: rows in 1 order.
- **P4, a client's fold through `data` 5's lane**, ns a record: batches of 256 records, each with its version, into a `data` 5 source keyed by text. Three records, over rows in 1 and 4 key orders: a whole-row write, a field write to a key the row has, and a field write that adds a key, as in P1. Under K2 the fold does, before the lane, whatever keeps NOTES 50 true: for each field write it looks at the row's object, and when the key is new and does not sort last, it writes the object rebuilt with the key in its sorted place. That work is part of K2's time. Fu: a whole-row write, and a field write of `undefined` to `city` (U1 a set; U2 a remove).
- **P5, a view's function for each row**, ns a row: a filter (`r.n % 7 === 0`) and a running sum of `r.n`, over the rows read back, in 1 and 4 key orders, each as a server holds them (made by P3's decoder, frozen) and as a client holds them (the same decoder, not frozen, as the lane keeps a whole row). Each case gets a function of its own, made fresh, so no case sees another's rows. Fu: rows half Fu and half `{ id, name, n, active, city }`, which under U2 are one shape.
- **P6, the JavaScript encode of a write's value**, ns a value, as a client or app code does before it crosses: whole rows of R, F and N, made by object literals in 1 and in 4 key orders, a pool of 10,000. Fu: 1 order.

How each is run:

| Path | Warm-up | Timed, at 10,000 rows | Timed, at 1,000,000 rows | Order of the writes or reads |
|---|---|---|---|---|
| P1, P2 | 1 pass | 100 passes over every row | 3 passes over every row | a fixed random order of the rows; the places are put back between passes, untimed, when a pass changed their shape |
| P3 | 2 passes (1 at a million rows) | 100 passes | 3 passes | a fixed random order |
| P4 | 2 passes | 10 passes of 39 batches (9,984 records) | 3 passes of 1,024 batches (262,144 records), rows drawn at random without repeat | each record built before the pass; a pass that added keys is undone, untimed |
| P5 | 3 passes | 1,000 passes | 20 passes | the rows' own order |
| P6 | 20 passes | 100 passes over the pool | (no row count) | the pool's order |

- **One process per run.** A run is one Node process for one form, one path and one shape (Rust's paths: one process for one form and one size, every shape inside). It never times the other form. Inside a process the cases run in a fixed order, key orders from fewest to most, so a case sees only the key orders of cases before it, which are its own subset; P5's cases each have a fresh function.
- Each timed run takes the timing lock, first waits until the box is quiet (under 0.3 cores busy for two seconds, at most ten minutes) and records how busy it was.

### The runs and how they are read

- **Each comparison in turn, 5 runs each side, alternating**: form A, then form B, then A, and so on, A being K1 or U1.
- **A case's figure** on one side is the median of its runs. Its **spread** is (largest − smallest) / median. Its **difference** is B's median over A's, less one.
- **A difference under 5 % is a tie.**
- **If either side of a case spreads over 20 %**, its group (the processes that time it) runs 5 more times each side, alternating. The case is read on each set of 5 apart; the two readings must agree (both a tie, or both the same form faster by 5 % or more). If they disagree, the case is **unsettled**, and an unsettled case counts against a form that would win (stricter than the lead's rule, which does not say).

### The decision

- **A path's figure for a form** is the geometric mean, over the path's cases, of that form's median over the other's (stricter than the lead's rule: the form must be faster on the path as a whole, not in one case).
- **K2 wins over K1** if, on at least one of P1, P2 and P3, K2's path figure is 0.95 or less and no case of that path is a loss for it, and **no case of P1 to P6** is worse for K2 by more than 5 % or unsettled (stricter: each case, not each path). K1 wins over K2 by the same test the other way.
- **Otherwise** the reading gives each path's numbers and the case for each form, and says **"no clear winner"**: the draft (K1) stands, since it changes nothing a user sees. A tie keeps the draft.
- **U1 against U2** is decided the same way, separately, on the Fu cases.
- **The checks must pass first.** No timed run counts unless every check below passed on the code that ran.

### The checks, before any timed run

- **Round trip.** For each form, every value kind of SHAPES section 4 (null, `undefined`, false, true, whole numbers at and past ±2^31, -0, NaN, infinities, fractions, text: empty, ASCII, past 127 bytes, not ASCII; objects: empty, nested, keys that look like array indexes, keys not in ASCII; arrays: empty, nested, with `undefined`; bytes) is encoded, passes Rust's strict check, and decodes to the value it came from, as the form says it comes back (K2: keys sorted; U2: no field that held `undefined`). Each form's bytes are its one legal form: Rust refuses the other K form's bytes when their keys are out of order (K2), and two equal keys (both).
- **Rust's `equals`** agrees with a deep compare in JavaScript on random pairs, equal and not, in mixed key orders.
- **The same row on both sides (NOTES 50)**, for each form: random writes (whole rows in random key orders, field writes to keys the row has and to new ones, nested ones, keys that look like array indexes, `undefined`, removes) are applied by Rust into bytes and folded on a client through `data` 5's lane. After each batch every row read from Rust's bytes equals the client's row: the same keys in the same order at every level, and the same values.
- **Planted mistakes, each of which must make a check fail**: the K2 client fold that adds a new key at the end; a U1 apply in Rust that ignores `data`'s law for a field write of `undefined`; a K2 encode that does not sort a nested object.

### Recorded, not judged

- The bytes a row takes in each form, each shape.
- How often apps write one resource's rows in more than one key order: counted over the 22 patterns of the design record (`docs/v5-space/experiments/E22-api-prototype/patterns/*.ts` on the `design` branch) and v4's examples on `main`, for rows written by an object literal, a spread or field writes.
- Any faster form found beyond the four.
- Rust's strict check alone, apart from the copy, in P1.
- The case of 8 key orders for P5, as a side reading.

**The times are provisional** (V5-41): the shared cloud box with 4 cores, not the quiet machine. Only differences measured in turn in one session count.

## How the reading was applied

- **The checks passed first** *(checked: [results/check.txt](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/values/results/check.txt))*, on the code that then ran. Its checksums were written before the first timed run ([results/code-before-run.txt](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/values/results/code-before-run.txt)). At the end every timed file had the same checksum; only `judge.mjs` differed, for the change below *(checked by `run.sh judge`)*.
- **The reading did not change**: the section above is its file byte for byte, and the file was last written at 06:45 (UTC), before the code's checksums were taken (07:08) and before every timed result *(checked by a second reader: `ls --full-time`)*. Its own checksum was not kept before the runs, so the file's time is the record.
- **640 timed runs** *(counted)*: 5 rounds of the 32 groups, form A then form B in each ([results/timing.jsonl](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/values/results/timing.jsonl)). Every group had at least one case whose runs spread over 20 % on one side, so every group ran 5 more rounds ([results/more-asked.txt](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/values/results/more-asked.txt), [results/timing-more.jsonl](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/values/results/timing-more.jsonl)). The box's load average before a run was 0.45 to 2.67 over the last minute, most of it the run before *(counted)*. In the one run looked at while it ran, no other process was busy and the host took back 0.1 % of the time *(measured)*. The spread is the box's own: even Rust comparing a row's 31 bytes with 31 equal bytes, at 10,000 rows, took 5 to 16 ns from one run to the next *(measured: 20 runs)*.
- **The judge was changed once after the runs, before this verdict** *(checked: the two verdicts agree)*. As first written it judged a case read on two sets of 5 by the median of all 10 runs. The reading says such a case is judged by the class both sets agree on. The judge now does that; it also shows how many runs a side each case had, and compares the code's checksums file by file. Both forms of the judge give "no clear winner" for both questions.
- **A second reader ran it again** *(measured, provisional; not part of the reading; [results/second-read.jsonl](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/values/results/second-read.jsonl))*. The check passed again, its output byte for byte the same. Then one set of 5 runs a side, in turn, under the same lock: Rust's paths and P3 at both sizes, and the `undefined` groups of P1 to P4 (14 groups, 140 runs). Again 92 of the 98 cases spread over 20 %. Even where both forms do the same work (P2, equal values with the same bytes) the two sides differed by up to 44 %. Of the 57 cases the first runs settled in these groups, 48 gave the same class again, and 2 gave the other form faster (P1 over rows in one key order, at 10,000 rows). K2 again lost cases on the server's paths: 5 in P1, 1 in P2 and 6 in P3, 8 of them over rows in one key order or values with the same bytes. So by the reading it still cannot win. U2 again lost P4's field write of `undefined` (+120 % at 10,000 rows, +36 % at a million). Both answers stand. One figure moved: P3's at a million rows was 1.003 here, against 0.903 in the first runs.
- **How to read the tables.** Each figure is a median, in ns an op. "(10 runs)" means the case ran 10 times a side, in two sets of 5; its class is the one both sets of 5 gave, and its figures are the medians of all 10, so a class and its difference can look at odds (for example "+16.8 %, tie": both sets of 5 were ties). A case is **unsettled** when its two sets disagreed. The difference is K2's (or U2's) median over K1's (or U1's), less one.

## The numbers

### Key order, the server's paths

**P1, Rust's apply** (ns a write; `whole` is the strict check and the copy; `set` writes a key the row has; `add` writes a new one; `o1` and `o4` are rows in 1 and 4 key orders) *(measured, provisional)*:

| Case | 10,000: K1 | K2 | Difference | 1,000,000: K1 | K2 | Difference |
|---|---:|---:|---|---:|---:|---|
| F:o1:add | 64.3 | 58.0 | −9.8 %, K2 faster (10 runs) | 200.8 | 228.4 | +13.7 %, K1 faster (10 runs) |
| F:o1:set | 43.0 | 52.4 | +21.7 %, K1 faster (10 runs) | 186.9 | 217.8 | +16.5 %, unsettled (10 runs) |
| F:o1:whole | 74.0 | 61.4 | −17.0 %, unsettled (10 runs) | 218.9 | 211.6 | −3.3 %, unsettled (10 runs) |
| F:o4:add | 72.0 | 51.8 | −27.9 %, K2 faster (10 runs) | 214.1 | 201.4 | −5.9 %, unsettled (10 runs) |
| F:o4:set | 54.8 | 49.3 | −9.9 %, unsettled (10 runs) | 202.9 | 201.5 | −0.7 %, unsettled (10 runs) |
| F:o4:whole | 73.5 | 61.5 | −16.3 %, unsettled (10 runs) | 182.9 | 198.0 | +8.3 %, unsettled (10 runs) |
| N:o1:add | 78.8 | 74.2 | −5.8 %, unsettled (10 runs) | 242.0 | 223.1 | −7.8 %, K2 faster (10 runs) |
| N:o1:set | 69.1 | 64.5 | −6.6 %, unsettled (10 runs) | 205.9 | 209.9 | +1.9 %, unsettled (10 runs) |
| N:o1:whole | 64.3 | 67.8 | +5.4 %, unsettled (10 runs) | 184.7 | 215.7 | +16.8 %, tie (10 runs) |
| N:o4:add | 86.4 | 72.5 | −16.1 %, K2 faster (10 runs) | 257.9 | 214.8 | −16.7 %, unsettled (10 runs) |
| N:o4:set | 74.8 | 66.5 | −11.0 %, K2 faster (10 runs) | 211.4 | 208.6 | −1.3 %, unsettled (10 runs) |
| N:o4:whole | 69.6 | 60.1 | −13.6 %, unsettled (10 runs) | 210.3 | 198.3 | −5.7 %, unsettled (10 runs) |
| R:o1:add | 65.4 | 38.5 | −41.1 %, K2 faster (10 runs) | 238.6 | 208.4 | −12.7 %, K2 faster (10 runs) |
| R:o1:set | 39.9 | 33.7 | −15.7 %, K2 faster (10 runs) | 174.8 | 197.7 | +13.1 %, unsettled (10 runs) |
| R:o1:whole | 61.1 | 55.2 | −9.8 %, unsettled (10 runs) | 178.8 | 199.3 | +11.5 %, unsettled (10 runs) |
| R:o4:add | 75.0 | 38.2 | −49.1 %, K2 faster (10 runs) | 253.4 | 179.8 | −29.1 %, K2 faster (10 runs) |
| R:o4:set | 58.8 | 33.7 | −42.6 %, K2 faster (10 runs) | 254.0 | 177.7 | −30.0 %, K2 faster (10 runs) |
| R:o4:whole | 63.8 | 50.5 | −20.8 %, K2 faster (10 runs) | 178.2 | 176.3 | −1.0 %, unsettled (10 runs) |

**P2, Rust's `equals`** (ns a check; the row against a value equal to it or with field `n` changed, written in the row's key order, `same`, or in another, `other`; under K2 both are the same bytes) *(measured, provisional)*:

| Case | 10,000: K1 | K2 | Difference | 1,000,000: K1 | K2 | Difference |
|---|---:|---:|---|---:|---:|---|
| F:differ-other | 75.4 | 14.2 | −81.2 %, K2 faster (10 runs) | 198.1 | 57.2 | −71.1 %, K2 faster (10 runs) |
| F:differ-same | 58.0 | 12.3 | −78.7 %, K2 faster (10 runs) | 217.9 | 55.0 | −74.8 %, K2 faster (10 runs) |
| F:eq-other | 111.2 | 9.9 | −91.1 %, K2 faster (10 runs) | 257.3 | 51.8 | −79.9 %, K2 faster (10 runs) |
| F:eq-same | 11.7 | 10.2 | −13.2 %, unsettled (10 runs) | 49.7 | 52.0 | +4.5 %, unsettled (10 runs) |
| N:differ-other | 65.8 | 8.7 | −86.8 %, K2 faster (10 runs) | 240.3 | 49.3 | −79.5 %, K2 faster (10 runs) |
| N:differ-same | 39.8 | 9.0 | −77.4 %, K2 faster (10 runs) | 178.1 | 50.4 | −71.7 %, K2 faster (10 runs) |
| N:eq-other | 104.8 | 9.2 | −91.3 %, K2 faster (10 runs) | 270.9 | 43.3 | −84.0 %, K2 faster (10 runs) |
| N:eq-same | 10.7 | 10.3 | −2.8 %, unsettled (10 runs) | 44.6 | 42.2 | −5.5 %, unsettled (10 runs) |
| R:differ-other | 62.3 | 8.3 | −86.7 %, K2 faster (10 runs) | 197.6 | 45.7 | −76.9 %, K2 faster (10 runs) |
| R:differ-same | 38.7 | 8.8 | −77.2 %, K2 faster (10 runs) | 188.9 | 44.9 | −76.3 %, K2 faster (10 runs) |
| R:eq-other | 83.2 | 7.3 | −91.3 %, K2 faster (10 runs) | 228.8 | 38.3 | −83.3 %, K2 faster (10 runs) |
| R:eq-same | 7.6 | 7.6 | +0.7 %, unsettled (10 runs) | 39.5 | 39.3 | −0.5 %, unsettled (10 runs) |

**P3, a server's read**: bytes on the JavaScript side to a frozen object (ns a read; `o1` to `o8`, rows written in that many key orders; R has only 6) *(measured, provisional)*:

| Case | 10,000: K1 | K2 | Difference | 1,000,000: K1 | K2 | Difference |
|---|---:|---:|---|---:|---:|---|
| F:o1 | 166.3 | 169.6 | +2.0 %, tie | 351.5 | 342.8 | −2.5 %, unsettled (10 runs) |
| F:o2 | 197.6 | 168.6 | −14.7 %, K2 faster (10 runs) | 379.1 | 358.2 | −5.5 %, unsettled (10 runs) |
| F:o4 | 189.9 | 159.9 | −15.7 %, K2 faster (10 runs) | 385.6 | 343.3 | −11.0 %, K2 faster (10 runs) |
| F:o8 | 224.9 | 171.9 | −23.6 %, K2 faster (10 runs) | 431.4 | 366.3 | −15.1 %, unsettled (10 runs) |
| N:o1 | 163.9 | 173.5 | +5.9 %, unsettled (10 runs) | 291.1 | 354.3 | +21.7 %, K1 faster (10 runs) |
| N:o2 | 178.0 | 175.1 | −1.6 %, unsettled (10 runs) | 320.7 | 316.1 | −1.4 %, unsettled (10 runs) |
| N:o4 | 180.8 | 163.6 | −9.5 %, K2 faster (10 runs) | 381.6 | 313.5 | −17.8 %, K2 faster (10 runs) |
| N:o8 | 203.3 | 167.3 | −17.7 %, K2 faster (10 runs) | 373.8 | 313.2 | −16.2 %, unsettled (10 runs) |
| R:o1 | 129.6 | 128.3 | −1.0 %, tie (10 runs) | 296.5 | 225.6 | −23.9 %, K2 faster (10 runs) |
| R:o2 | 149.7 | 134.0 | −10.5 %, K2 faster (10 runs) | 272.0 | 266.0 | −2.2 %, unsettled (10 runs) |
| R:o4 | 150.4 | 130.0 | −13.6 %, K2 faster (10 runs) | 308.4 | 231.3 | −25.0 %, K2 faster (10 runs) |
| R:o6 | 167.4 | 131.8 | −21.3 %, K2 faster (10 runs) | 293.2 | 269.1 | −8.2 %, unsettled (10 runs) |

Path figures, K2 over K1, the geometric mean of a path's cases *(measured, from [the verdict](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/values/results/verdict.txt))*: P1 0.895, P2 0.271, P3 0.899. Each is under the reading's 0.95, but each path also has cases K2 lost or that are unsettled, so none counts as a path K2 is faster on.

### Key order, the other paths

**P4, a client's fold through `data` 5's lane** (ns a record, in batches of 256; under K2 the time includes the work that keeps a new key in its sorted place) *(measured, provisional)*:

| Case | 10,000: K1 | K2 | Difference | 1,000,000: K1 | K2 | Difference |
|---|---:|---:|---|---:|---:|---|
| F:o1:add | 971.8 | 711.3 | −26.8 %, K2 faster (10 runs) | 2551.6 | 1834.8 | −28.1 %, K2 faster (10 runs) |
| F:o1:set | 276.8 | 274.9 | −0.7 %, unsettled (10 runs) | 1796.3 | 1708.5 | −4.9 %, unsettled (10 runs) |
| F:o1:whole | 192.2 | 200.6 | +4.3 %, unsettled (10 runs) | 1067.1 | 940.1 | −11.9 %, K2 faster (10 runs) |
| F:o4:add | 1040.1 | 729.3 | −29.9 %, K2 faster (10 runs) | 2833.8 | 2123.9 | −25.0 %, K2 faster (10 runs) |
| F:o4:set | 378.1 | 268.9 | −28.9 %, K2 faster (10 runs) | 1999.3 | 1977.9 | −1.1 %, tie (10 runs) |
| F:o4:whole | 258.7 | 228.4 | −11.7 %, K2 faster (10 runs) | 1039.5 | 1079.5 | +3.9 %, K1 faster (10 runs) |
| N:o1:add | 867.7 | 712.5 | −17.9 %, K2 faster (10 runs) | 2313.4 | 2079.4 | −10.1 %, unsettled (10 runs) |
| N:o1:set | 307.0 | 370.4 | +20.7 %, unsettled (10 runs) | 1780.9 | 1830.7 | +2.8 %, unsettled (10 runs) |
| N:o1:whole | 219.9 | 242.5 | +10.3 %, unsettled (10 runs) | 1082.5 | 1019.1 | −5.9 %, unsettled (10 runs) |
| N:o4:add | 963.2 | 689.2 | −28.4 %, K2 faster (10 runs) | 2610.0 | 2348.8 | −10.0 %, unsettled (10 runs) |
| N:o4:set | 441.3 | 367.3 | −16.8 %, unsettled (10 runs) | 1989.0 | 2017.7 | +1.4 %, tie (10 runs) |
| N:o4:whole | 272.5 | 203.9 | −25.2 %, K2 faster (10 runs) | 1019.1 | 973.7 | −4.5 %, unsettled (10 runs) |
| R:o1:add | 847.1 | 626.1 | −26.1 %, K2 faster (10 runs) | 2222.3 | 1855.2 | −16.5 %, K2 faster (10 runs) |
| R:o1:set | 315.0 | 315.0 | 0.0 %, unsettled (10 runs) | 1361.7 | 1518.3 | +11.5 %, K1 faster (10 runs) |
| R:o1:whole | 253.6 | 235.1 | −7.3 %, tie (10 runs) | 898.8 | 944.7 | +5.1 %, unsettled (10 runs) |
| R:o4:add | 829.7 | 750.0 | −9.6 %, unsettled (10 runs) | 2624.8 | 1884.0 | −28.2 %, K2 faster (10 runs) |
| R:o4:set | 320.2 | 344.1 | +7.5 %, K1 faster (10 runs) | 1734.2 | 1722.5 | −0.7 %, unsettled (10 runs) |
| R:o4:whole | 254.5 | 225.4 | −11.4 %, unsettled (10 runs) | 1069.3 | 1168.3 | +9.2 %, unsettled (10 runs) |

**P5, a view's function for each row** (ns a row: a filter and a running sum over field `n`; `server` rows are made by P3's read, frozen; `client` rows are made the same way, not frozen, as the lane keeps a whole row) *(measured, provisional)*:

| Case | 10,000: K1 | K2 | Difference | 1,000,000: K1 | K2 | Difference |
|---|---:|---:|---|---:|---:|---|
| F:o1:filter:client | 2.0 | 1.8 | −8.9 %, K2 faster (10 runs) | 5.1 | 6.6 | +28.9 %, K1 faster (10 runs) |
| F:o1:filter:server | 1.9 | 1.8 | −6.8 %, K2 faster | 6.1 | 6.6 | +8.5 %, K1 faster (10 runs) |
| F:o1:sum:client | 1.5 | 1.4 | −7.5 %, K2 faster | 4.6 | 5.9 | +28.0 %, K1 faster (10 runs) |
| F:o1:sum:server | 1.4 | 1.3 | −9.2 %, K2 faster (10 runs) | 4.9 | 5.1 | +4.2 %, K1 faster (10 runs) |
| F:o4:filter:client | 7.0 | 2.0 | −71.4 %, K2 faster (10 runs) | 8.5 | 7.2 | −15.3 %, K2 faster (10 runs) |
| F:o4:filter:server | 7.1 | 2.1 | −70.7 %, K2 faster (10 runs) | 8.7 | 6.8 | −21.9 %, K2 faster (10 runs) |
| F:o4:sum:client | 3.6 | 1.5 | −57.0 %, K2 faster (10 runs) | 6.9 | 6.8 | −1.0 %, unsettled (10 runs) |
| F:o4:sum:server | 3.7 | 1.6 | −55.5 %, K2 faster (10 runs) | 6.6 | 5.8 | −11.6 %, unsettled (10 runs) |
| N:o1:filter:client | 1.9 | 1.7 | −11.4 %, K2 faster | 6.0 | 6.2 | +2.3 %, tie (10 runs) |
| N:o1:filter:server | 1.9 | 1.7 | −11.7 %, K2 faster (10 runs) | 5.6 | 6.6 | +18.2 %, K1 faster (10 runs) |
| N:o1:sum:client | 1.4 | 1.2 | −8.8 %, K2 faster | 5.1 | 6.2 | +20.9 %, K1 faster (10 runs) |
| N:o1:sum:server | 1.4 | 1.3 | −9.3 %, K2 faster (10 runs) | 4.7 | 6.1 | +29.7 %, K1 faster (10 runs) |
| N:o4:filter:client | 6.6 | 1.8 | −73.0 %, K2 faster | 8.1 | 7.0 | −14.0 %, K2 faster (10 runs) |
| N:o4:filter:server | 6.8 | 1.7 | −74.8 %, K2 faster | 8.3 | 6.8 | −17.8 %, K2 faster (10 runs) |
| N:o4:sum:client | 3.2 | 1.3 | −57.9 %, K2 faster | 6.7 | 7.0 | +3.9 %, K2 faster (10 runs) |
| N:o4:sum:server | 3.2 | 1.3 | −59.6 %, K2 faster | 5.9 | 5.7 | −3.1 %, unsettled (10 runs) |
| R:o1:filter:client | 2.0 | 1.9 | −6.8 %, K2 faster | 3.2 | 3.0 | −6.2 %, unsettled (10 runs) |
| R:o1:filter:server | 2.0 | 1.7 | −13.4 %, K2 faster (10 runs) | 3.3 | 2.8 | −16.7 %, K2 faster (10 runs) |
| R:o1:sum:client | 1.5 | 1.4 | −4.8 %, tie | 3.0 | 3.0 | +1.9 %, unsettled (10 runs) |
| R:o1:sum:server | 1.4 | 1.3 | −10.1 %, K2 faster | 3.0 | 2.5 | −14.8 %, K2 faster (10 runs) |
| R:o4:filter:client | 7.0 | 1.9 | −72.5 %, K2 faster | 7.9 | 3.0 | −62.5 %, K2 faster (10 runs) |
| R:o4:filter:server | 6.7 | 1.7 | −74.7 %, K2 faster | 7.7 | 2.6 | −66.2 %, K2 faster (10 runs) |
| R:o4:sum:client | 3.4 | 1.4 | −58.6 %, K2 faster | 4.0 | 2.9 | −27.0 %, K2 faster (10 runs) |
| R:o4:sum:server | 3.1 | 1.3 | −58.8 %, K2 faster | 4.3 | 2.3 | −45.1 %, K2 faster (10 runs) |

**P6, the encode of a write's value** (ns a value, a pool of 10,000 rows made by object literals) *(measured, provisional)*:

| Case | K1 | K2 | Difference |
|---|---:|---:|---|
| F:o1 | 114.6 | 118.3 | +3.3 %, tie (10 runs) |
| F:o4 | 135.0 | 132.9 | −1.6 %, tie |
| N:o1 | 101.1 | 100.2 | −0.9 %, tie (10 runs) |
| N:o4 | 108.3 | 107.7 | −0.6 %, tie (10 runs) |
| R:o1 | 70.4 | 69.9 | −0.8 %, tie (10 runs) |
| R:o4 | 73.7 | 78.9 | +7.1 %, K1 faster |

Path figures, K2 over K1 *(measured)*: P4 0.903, P5 0.699, P6 1.010.

### `undefined`, every path

Rows `Fu`, one field `undefined`, one key order. U1 keeps the field (6 fields, 62.1 bytes); U2 drops it (5 fields, 56.1 bytes). P1's `undef` and P4's `undef` are a field write of `undefined` to `city`: a set under U1, a remove under U2. P5's rows are half `Fu` and half the same row without `nick`, one shape under U2 and two under U1 *(measured, provisional)*:

**P1, Rust's apply**:

| Case | 10,000: U1 | U2 | Difference | 1,000,000: U1 | U2 | Difference |
|---|---:|---:|---|---:|---:|---|
| Fu:o1:undef | 46.4 | 41.8 | −9.9 %, U2 faster (10 runs) | 224.6 | 192.8 | −14.2 %, unsettled (10 runs) |
| Fu:o1:whole | 66.7 | 52.0 | −22.0 %, U2 faster (10 runs) | 237.1 | 195.8 | −17.4 %, unsettled (10 runs) |

**P2, `equals`**:

| Case | 10,000: U1 | U2 | Difference | 1,000,000: U1 | U2 | Difference |
|---|---:|---:|---|---:|---:|---|
| Fu:differ-same | 57.4 | 55.4 | −3.5 %, unsettled (10 runs) | 219.9 | 221.3 | +0.6 %, tie |
| Fu:eq-same | 9.1 | 8.8 | −2.2 %, unsettled (10 runs) | 50.3 | 45.9 | −8.7 %, U2 faster (10 runs) |

**P3, a server's read**:

| Case | 10,000: U1 | U2 | Difference | 1,000,000: U1 | U2 | Difference |
|---|---:|---:|---|---:|---:|---|
| Fu:o1 | 158.9 | 149.5 | −5.9 %, U2 faster (10 runs) | 324.4 | 302.1 | −6.9 %, unsettled (10 runs) |

**P4, a client's fold**:

| Case | 10,000: U1 | U2 | Difference | 1,000,000: U1 | U2 | Difference |
|---|---:|---:|---|---:|---:|---|
| Fu:o1:undef | 319.3 | 567.3 | +77.7 %, U1 faster (10 runs) | 1565.1 | 2133.3 | +36.3 %, U1 faster (10 runs) |
| Fu:o1:whole | 239.2 | 224.7 | −6.1 %, unsettled (10 runs) | 948.3 | 1006.8 | +6.2 %, tie (10 runs) |

**P5, a view's function for each row**:

| Case | 10,000: U1 | U2 | Difference | 1,000,000: U1 | U2 | Difference |
|---|---:|---:|---|---:|---:|---|
| Fu:omix:filter:client | 2.4 | 2.0 | −17.2 %, U2 faster (10 runs) | 5.1 | 4.3 | −15.7 %, unsettled (10 runs) |
| Fu:omix:filter:server | 2.4 | 1.9 | −19.2 %, U2 faster (10 runs) | 5.0 | 4.3 | −15.4 %, U2 faster (10 runs) |
| Fu:omix:sum:client | 1.8 | 1.5 | −17.8 %, U2 faster (10 runs) | 4.7 | 4.0 | −13.9 %, U2 faster (10 runs) |
| Fu:omix:sum:server | 1.7 | 1.4 | −17.2 %, U2 faster (10 runs) | 4.8 | 3.9 | −19.5 %, U2 faster (10 runs) |

**P6, the encode**:

| Case | U1 | U2 | Difference |
|---|---:|---:|---|
| Fu:o1 | 116.8 | 105.6 | −9.6 %, U2 faster (10 runs) |

Path figures, U2 over U1 *(measured)*: P1 0.840, P2 0.965, P3 0.936, P4 1.247, P5 0.830, P6 0.904.

## The verdict, by the reading

Applied by [judge.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/values/judge.mjs); the whole of it is in [results/verdict.txt](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/values/results/verdict.txt) *(measured, provisional)*.

**Key order: no clear winner. The draft stands: keys in JavaScript's order (K1).**

- K2 cannot win: on each of P1, P2 and P3 its path figure is under 0.95, but each path has cases it lost or that are unsettled, and across P1 to P6 it lost 14 cases and 57 are unsettled (71 in all).
- K1 cannot win either: no server path is faster under it, it lost 90 cases, and 57 are unsettled.
- **What decides it** *(reasoned, from the verdict's figures; noted by a second reader)*: two choices the reading made before the run, both stricter than the lead's rule. An unsettled case counts against a winner, and no single case of P1 to P6 may be lost, not just no path. Without both, these same figures would make K2 the winner: it lost no case of P2 (path figure 0.271), and no path is worse for it by more than 5 % (the worst is P6, at 1.010). With either one, K2 cannot win. The `undefined` answer does not turn on them: P4 as a whole is 25 % worse for U2 (1.247).

The case for K2, from the numbers:

- **`equals` (P2).** When two equal values' bytes differ, or the values differ, K1 must compare field by field; K2 compares bytes. K2 took 7 to 14 ns against 39 to 111 at 10,000 rows, and 38 to 57 against 178 to 271 at a million. When the bytes are the same, both compare bytes, and the two tie within the noise.
- **Rows in several key orders (P3, P5).** K2 gives them one shape. A server's read was 9 to 24 % faster in 8 of the 9 cases with 2 to 8 key orders at 10,000 rows. A view's function was 2.3 to 4 times as fast at 10,000 rows with 4 key orders, and up to 3 times at a million.
- **A new key (P1, P4).** K2's apply stops at the key's place instead of walking the whole row: 38 against 65 to 75 ns for R. That is K2's best case: the new key `m` sorts before all of R's keys; a key that sorts last walks the whole row in both forms *(reasoned)*. A K2 client rebuilds the object with the new key in place, which was 17 to 30 % cheaper than `data` 5's copy and append, where the cases settled; a K1 client could rebuild the same way and write it whole *(reasoned)*.
- **The encode (P6) tied**, with the encoder this probe found (below).

The case for K1:

- **It changes nothing a user sees**: `Object.keys` shows the order the app wrote, as v4 does.
- **K2's gains need rows in several key orders, or `equals` on values written in another order** — and the apps counted below seldom write a resource's rows in more than one order.
- **K2 adds work and code on the client**: every field write must look at its row before it applies, to place a new key; that look-up cost K2 7.5 to 11.5 % in two settled cases of P4 (R, a key the row has).
- **Where K2 lost, the forms mostly did the same work**: 11 of its 14 losses were over rows in one key order, where the two differ only in where each field sits. A gap there of up to 30 % either way (P3 for N and R at a million rows, P5 for F and N at a million rows) is more likely this box's noise, or where objects fall in memory, than the forms *(reasoned)*.

**`undefined`: no clear winner. The draft stands: a field set to `undefined` is kept (U1).**

- U2 cannot win: it lost both cases of P4's field write of `undefined` (+36 % and +78 %), and 7 of its cases are unsettled.
- U1 cannot win: no server path is faster under it, it lost 12 cases, and 7 are unsettled.

The case for U2: Rust's whole-row write and its write of `undefined` were 10 to 22 % faster at 10,000 rows (fewer bytes; a remove instead of a set); rows written with and without the field are one shape, so a view was 14 to 20 % faster; the encode was 10 % faster; a row is 6 bytes smaller here. "Absent" and "`undefined`" become one, as JSON makes them.

The case for U1: it changes nothing a user sees, and a client's field write of `undefined` stays a set. Under U2 it becomes a remove, and `data` 5's remove copies the row and deletes the field, which cost 1.4 to 1.8 times the set *(measured)*. That cost is `data` 5's, not the form's: a remove that copies all fields but one would likely cost about what a set costs *(reasoned, not built)*.

## Recorded, not judged

**Bytes a row** (the value alone) *(counted: the encoder's output, every form)*: R 31.2, F 71.1, N 48.2 in both K forms (sorting moves bytes, it adds none); Fu 62.1 under U1 and 56.1 under U2 (the key `nick` and its tag).

**How often apps write one resource's rows in more than one key order** *(counted, by reading the files)*:

| Where | Files | Resources whose rows are written as objects by the code | Of these, rows of more than one key | Of these, one set of keys written in more than one order |
|---|---:|---:|---:|---:|
| The 22 patterns of the design record (`docs/v5-space/experiments/E22-api-prototype`, `p01` and `p14` in `examples/`, the rest in `patterns/`) | 22 | 16 | 7 | 0 |
| v4's examples (`examples/**/*.ts` on `main`, the 28 checks left out) | 52 | 19 | 14 | 1: `41-kanban`'s board. A card is made with `status` and `title`; users then add any field in any order |

- Spreads keep the order: `{ ...row, price }` puts `price` back where it was (p14, p20, and v4's `04-rows`, `42-web-bridge`, `43-ledger`). A field write of a new key adds it last.
- Rows of different keys in one resource are common (at least 5 of the resources above: an order with and without `status`, a ledger row with `outbox` or with `notified`). They are different shapes in either K form.
- No pattern and no example writes `undefined` into a row *(counted)*.
- The pattern libraries (`lib/*.ts`: `queue`, `saga`, `group` and the rest) write their rows in one order each too *(counted)*.

**Rust's strict check alone** (P1, recorded) *(measured, provisional)*: 46 to 78 ns a value at 10,000 rows, 175 to 213 at a million, the two K forms within −14 to +13 % of each other; for Fu, U2's check was 15 % faster at 10,000 rows. K1's test for two equal keys and K2's test of order cost about the same for these rows of 3 to 6 keys.

**A view over rows in 8 key orders** (P5, recorded) *(measured, provisional)*: K2 was 2.0 to 3.8 times as fast at 10,000 rows, and up to 3.1 times at a million (one case, N's sum at a million, 15 % slower).

**The decoder's built functions** *(counted)*: K1 built one for each key order it met (up to 8 for each count of fields), K2 one for each shape. N's nested object counts as a second shape in both.

## Faster forms found

Each was found while building, before the timed runs, in short side runs that were not part of the reading *(measured in side runs on the shared box; indicative only)*.

1. **A shaped encoder**, in every form: for each list of keys it meets, it makes a small function once, which writes the keys' bytes and reads each field by name; it finds the function by the identity of the list's strings. For F, the stacked form's loop over `Object.keys` took 167 to 207 ns a value, a `for … in` loop 140 to 158, and the shaped encoder 113 to 132. It is what made K2's sort free: sorted once for each list of keys, not once for each value. It belongs in the codec in any form (tuning, no rule).
2. **K1's `equals`, walking in step**: compare the two objects' keys in step first, and list the other object's fields only at the first key out of step, with one-step reads of short texts and scalars. For R in another key order it went from 176 to 87 ns at 10,000 rows. The timed K1 has it.
3. **A client's new key, rebuilt** (measured in P4, above): building the object fresh with the new key, and writing it whole, was 17 to 30 % cheaper than `data` 5's copy and append. `data` 5 could add a key that way for any form *(reasoned)*.
4. **Sorting at the leader, not at the client** *(reasoned, not built)*: clients send keys in their own order, and the leader's strict check sorts them before the record enters the log. Clients and the log then hold K2's rows, and no client sorts. It costs the leader a sort for each object out of order, and a record's logged bytes are no longer the bytes its client sent.

## What the checks found

All *(checked)* on the code that ran: `run.sh check` passes 9 checks and sees 3 of 3 planted mistakes ([results/check.txt](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/values/results/check.txt)).

- **Round trip**, in each of the three forms timed: 38 values of every kind of SHAPES section 4 each encode, pass Rust's strict check and decode to the value as the form gives it back: whole numbers at and past ±2^31, -0, NaN, the infinities, fractions; text empty, past 127 bytes and not in ASCII; empty and nested objects, keys that look like array indexes, keys not in ASCII, a field of `undefined`; empty and nested arrays, an array with `undefined`; bytes; a value 59 arrays deep. A value 62 arrays deep is refused, and so are two equal keys; K2 refuses keys out of order, U2 a field of `undefined`.
- **Rust's `equals`** agrees with Node's strict deep compare on 4,000 pairs in each form, about half equal, one side's keys shuffled at every level.
- **The same row on server and client** (NOTES 50), in each form: 300 rows, 150 batches of 32 random writes (whole rows in random key orders; field writes to keys a row has and to new ones, at the top and one level down, under a parent that is absent, an object or not an object; keys that look like array indexes; `undefined`; removes), applied by Rust into bytes and folded on a client through `data` 5's lane. After every batch every row read from Rust's bytes equals the client's row: the same keys in the same order at every level, and the same values. Under K2, 714 of the client's field writes were rebuilt to keep a new key in place.
- **Each planted mistake made a check fail**: a K2 client that adds a new key last (server `["name","é"]`, client `["é","name"]`); a U1 apply in Rust that adds a field written as `undefined` (server `["7","m"]`, client `["m"]`); a K2 encode that leaves nested objects unsorted (Rust refuses its bytes).

What they found, besides that every form can be built:

1. **Under U1, a field written as `undefined` does not always come back** *(checked)*. `data` 5's lane writes nothing for a field write that changes nothing, and there it counts "absent" and "`undefined`" as the same. So `row.x = undefined` on a row without `x` leaves no `x` on a client. The lane also removes nothing from a field that holds `undefined`. The server's apply must copy both laws, or the two hold different rows, as the planted mistake shows. So "`undefined` kept" holds for a whole row, for an object value, and for a field the row already has, but not for a new field.
2. **Under K2 a client must do work `data` 5 does not do**: put a new key in its sorted place *(checked)*. Here a record whose key is decided when it applies did it, with `data` 5 unchanged; `data` 5 could do it inside its lane *(reasoned)*.
3. **Keys that look like array indexes come first in any JavaScript object**, in number order, whatever the bytes hold *(checked: the round trip)*. So in both K forms the bytes and the object can list such keys in different orders. Server and client still agree, since both make their objects the same way. But under K1 a server's bytes are then not what encoding the row it reads would give (bytes `a`, `7` read as `{ 7, a }`), one more case K1's `equals` handles field by field.
4. **K2 needs one order of keys on both sides** *(reasoned)*. Rust sorts by UTF-8 bytes; JavaScript's `<` compares UTF-16 units. They agree for every key below U+D800 and differ only between a character at U+E000 or above and one past U+FFFF. A codec picks one, at a cost only for such keys. The check's keys stay below U+D800.
5. **A field write below an array or bytes gives another row in `data` 5** *(checked in a side run)*: below an array, `data` 5 keeps the array and sets a named field on it; below bytes, it spreads them into an object with keys `0`, `1`, … and the field. Rust makes a clean object, as it does below text, where `data` 5 agrees. The check leaves these writes out. From slice 4 the shape rule refuses them (NOTES 50); until then "a parent that is not an object becomes `{}`" is not `data` 5's whole law.

## What it means for SHAPES question 2

- **Both draft picks stand** *(measured, by the reading)*: keys come back in the order JavaScript gave them, and a field set to `undefined` is kept. Card 0005 question 2 is settled the way it would be in silence.
- **The draft's words for `undefined` need one more clause** *(checked)*: kept in a whole row and in an object value, and in a field the row has; a field write of `undefined` to a field the row lacks writes nothing, and a remove of a field that holds `undefined` removes nothing, because `data` 5's lane does so on clients and the server's apply must agree (NOTES 50). Either SHAPES section 4 and the apply's rule say so, or `data` 5 changes its lane.
- **K1 makes `equals` slower when values differ in their bytes** *(measured)*: up to about 100 ns more at 10,000 rows and 230 at a million for rows of 3 to 6 fields, field by field. It runs only for guarded writes (`equals`, field guards, from slice 4), not for every write.
- **If apps turn out to write rows in many key orders**, K2's gains on views and `equals` are large, and question 2 could be opened again with that evidence, under V5-40. The apps counted here do not *(counted)*.
- **Whatever the form, the codec should use the shaped encoder**, and K1's `equals` the walk in step (tuning).

## What was built

The code is in this folder; this probe changed nothing outside it *(checked: under `probes/`, `git status` shows only this new folder)*. The addon is [the stacked form's](../best/README.md) crate with one module added; the JavaScript is new but for the stacked form's encoder and decoder.

| File | What it is |
|---|---|
| [src/vals.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/values/src/vals.rs) | New. The four forms in Rust: the strict check of a value's bytes, the apply of a whole-row write, a field write and a field remove into a row's bytes, and `equals`; places of 128 bytes, and the timed loops of P1 and P2 |
| [src/lib.rs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/values/src/lib.rs) | The stacked form's, with five calls added for `vals`: `vload`, `vrun`, `vrow`, `vcheck`, `veq` |
| [forms.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/values/forms.mjs) | New. The forms on the JavaScript side: the encoder, the decoder, the client's fold, the row shapes and their key orders |
| [values.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/values/values.mjs) | New. The checks, and P3 to P6 (and the calls that time P1 and P2) |
| [make.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/values/make.mjs) | The stacked form's shaped decoder, with two options added: `freeze`, and how many key orders of one count of fields get a built function (`shapes`) |
| [judge.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/values/judge.mjs), [run.sh](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/values/run.sh) | Written for this reading |

[codec.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/values/codec.mjs), the other Rust files, `Cargo.toml` and `Cargo.lock` are the stacked form's, byte for byte. The stacked form's harness (`bm.mjs`, `backing.mjs`, `reads.mjs` and its `judge.mjs`) was not copied: nothing here runs the kernel's steps.

**How each form is built.**

- **The encoder** (P6, and every value a check or a path writes). One class for every form, [forms.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/values/forms.mjs) `ShapedOut`: for each list of keys it meets, it makes a small function once, which writes the keys' bytes and reads each field by its name. It finds that function by the identity of the list's strings. K2's function writes the fields sorted; U2's leaves out a field that holds `undefined` and writes the count after the fields.
- **The decoder** (P3, P4's records, P5's rows). The stacked form's shaped decoder: a built function for each key order it meets, up to 8 for each count of fields, tried in turn. A server's read freezes every object and array it makes.
- **The apply and `equals` in Rust.** K1 finds a new key's absence by walking every field, and adds it last. K2 stops at the first key that sorts after it, and puts it there. K1's `equals` compares the bytes first; when they differ, it walks both objects together, and only when a key is not in step does it list the other object's fields once and look each key up. K2's compares the bytes.
- **The client's fold under K2.** data 5's lane adds a new key last, as JavaScript does, so a K2 client would hold a row in another order than the server's bytes. A field write under K2 is made as a record whose `key` and `value` are getters (`SortedRec`). The lane reads a record's `key` first, when that record applies, so the getter looks at the row as it is then. When the key is new and would not sort last, the record becomes a write of the parent, rebuilt with the key in its place. data 5's lane takes such records by its own contract; data 5 is not changed.

## What is not covered

- **The times are provisional** (V5-41): the shared cloud box, whose runs spread by 20 % or more in nearly every group. The quiet machine would likely settle many of the 57 unsettled cases; by the reading's rule that changes a verdict only if, there, K2 lost no case at all *(reasoned)*.
- **Rows of 3 to 6 fields, with short ASCII keys.** Longer objects make K1's search for a key, and its `equals`, cost more *(reasoned)*; a key past U+D800 needs the codec's one order (above).
- **P3 times the decode alone**, from bytes already on the JavaScript side: the crossing to Rust and the store's look-up, the same bytes in every K form, are left out (the stacked form measured a whole first read at 984 ns at a million rows).
- **Rust's apply goes straight to the row's place**, as the judge's parts let it; it does not find the row by its key.
- **The strict check does not test that text is valid UTF-8**, nor that a float holds no whole number that tag 5 should carry; both are the same work in every form.
- **The client's rows** are read back in P5 from the decoder, as the lane keeps a whole row; rows changed by field writes have other shapes in both forms (`data` 5 copies them with a spread), which no path timed *(reasoned)*.

## How to run it

```sh
sh probes/p4-perf/values/run.sh          # build, then the check (ends "ok p4-perf-values")
sh probes/p4-perf/values/run.sh time     # 5 rounds of every group, in turn (about 50 minutes)
sh probes/p4-perf/values/run.sh judge    # names any group to run again in results/more.txt
sh probes/p4-perf/values/run.sh more     # 5 more rounds of those groups
sh probes/p4-perf/values/run.sh judge    # the verdict (results/verdict.txt)
```

It needs Rust (the pinned toolchain), Node 22.18 or later, and a checkout of `data` 5 (branch `data-5`; these runs used `1a6787f`): `DATA_DIR`, or `data5` next to this repo. `WORK=<dir>` puts the builds elsewhere. On a shared machine `HEAVY=<a lock wrapper>` and `TIMING=<a lock wrapper>` wrap the builds and checks, and each timed run. The kept files: [the reading](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/values/results/reading-before-run.md), [the code's checksums before the runs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/values/results/code-before-run.txt), [the check](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/values/results/check.txt), [the first five rounds](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/values/results/timing.jsonl), [the groups asked to run again](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/values/results/more-asked.txt), [the five more](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/values/results/timing-more.jsonl), [the verdict](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/values/results/verdict.txt), and a second reader's runs, not part of the reading ([second-read.jsonl](https://github.com/pemrouz/fero/blob/06104b4d/probes/p4-perf/values/results/second-read.jsonl)).

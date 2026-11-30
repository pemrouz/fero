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

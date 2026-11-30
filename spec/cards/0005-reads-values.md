# Question 5. Two things users see in V5-42's form: the read promise on a server, and how a value comes back

**Answered 2026-11-30: question 1, A; question 2 settled by the builder** (V5-43 in [DECISIONS](../../docs/DECISIONS.md)). On a server a row read is a frozen value made on read, compared by `version`; clients keep `===`, and API 3.9 adds "on a client". PERF-10's held-row read under 100 ns binds clients only. Question 2 the owner left to be settled by speed (V5-43 item 4), and the probe [probes/p4-perf/values/](../../probes/p4-perf/values/README.md) settled it the same day, by its reading fixed before the run: no clear winner on either part, so option A of each stands, keys in the order JavaScript gave them and a field set to `undefined` kept, with `data` 5's two laws for `undefined` (SHAPES section 4). The card below is kept as it was asked.

**Open until 2026-11-30.** Under V5-40 both are the owner's: each changes what a read gives back (API 3.9 and 7), which is a promise and the shape of a public call. Question 1 is due before slice 1's backing is built, in slice 1a. Question 2 is due before the byte shapes are fixed, at the end of slice 1. If they wait, the draft picks stand: `data-store.5` binds clients and is not built for servers; values keep keys in JavaScript's order and keep `undefined`. Silence is never a yes. Question 2 changes no rule count; option B of question 1 would add about one rule to row D, which sits at its cap.

**Rewritten on 2026-11-30, before the owner answered.** An independent review found that question 1 left out PERF-10 and offered only option A, with B unmeasured. B is now measured, PERF-10 is named, and V5-21's earlier rejection is cited. The recommendation is unchanged, A, for the reasons under it: B fails its own reading fixed before the run, and does not meet PERF-10 on a server either.

## Question 1. On a server, does a read of an unchanged row give the same object (`===`)?

Today the API promises that two reads of an unchanged row give the same object (API 3.9, `data-store.5`, V5-21 item 4). It also says a compact source makes a new row on each read, compared by its `version`, and that a resource turns compact only by an explicit setting (V5-21 item 7). V5-42 made every server's rows compact, with no setting, and neither V5-42 nor card 0004 named this. REQUIREMENTS PERF-10, a MUST, asks for a held-row read under 100 ns. All numbers below are at a million rows on the shared cloud box, provisional (V5-41), unless named.

- **A. Recommended: on a server, a row is a frozen value made on read, compared by `version`, as V5-21 item 4 already says of a compact source. Clients keep `===`.** API 3.9 adds "on a client".
  - It also restates PERF-10's held-row read for servers: it holds on clients only. On a server every read makes the row from bytes: a first read by key costs 984 ns, and 496 ns by row number, against 333 for `data`'s own object row *(measured: [P4-perf](../../probes/p4-perf/best/README.md))*.
  - The case for it: no memo and no cost, so V5-42's numbers hold as measured; the promise matches V5-21 item 4's words for a compact source.
  - The case against: on a server, app code (handlers, a server process's `get()` and `connect()`) cannot compare rows by identity, and code moved from a client to a server can behave differently; a row is frozen once a read, not once a change; and a MUST is restated.
- **B. Keep `===` on servers too:** `data` keeps each row a read hands out, by its row number, until a notice says the row changed: a memo checked at each take *(measured, its cheapest form: [P4-perf memo](../../probes/p4-perf/memo/README.md))*.
  - With nothing handed out it costs nothing. With 100,000 rows handed out, a batch with nothing listening goes from 0.006 to 0.024 ms at the mean, and from 0.061 to 0.095 ms at the 99th percentile with the wake counted: about 69 ns a changed row, because the take must test every changed row while any row is kept. The notices need only the row number, not the bytes, and a filter view's batch moves by 0.4 to 6 %.
  - A first read costs 34 to 61 % more (524 against 392 ns at 10,000 rows, 1,583 against 983), and a read again a quarter to a half as much (102 against 357 ns, 542 against 986); every read again gave the same object *(checked)*. Each kept row costs 136 B of heap until it changes, and each key read 34 to 52 B. Held by weak references, so that memory stays bounded, a first read costs 2.2 to 2.8 times the stacked form's.
  - The case for it: one promise everywhere; a memo keyed by identity works in a handler; a row is frozen once a change, not once a read; P4's batch line still holds (0.095 ms against 0.3).
  - The case against: it fails the probe's own reading, fixed before the run, of no added cost for a batch and for a first read; its memory has no bound unless rows are held weakly; PERF-10's 100 ns is still missed on a server (542 ns for a read again at a million rows; 102 at 10,000, at the line, not judged here), so it restates the MUST too; and it adds a rule to row D. V5-21 rejected "`===` promised on compact sources too", and COMPACT.md named this memo then as O1, with its cost a guess. A mark kept in the row's place in Rust could leave only the handed-out rows to drop *(reasoned, not built)*.
- **C. Keep `===` on a server only while a live handle holds the row, not for `get()`.** A middle way, but a harder promise to state, and not measured.

## Question 2. How does a value come back?

The bytes are settled as tagged binary: it changes no value a user can store, and a shape no user reads is the builder's (V5-40). Two parts of how a value comes back are users' to see:

- **(a) Key order.**
  - **A. Recommended:** keys come back in the order JavaScript gave them, as `JSON.stringify` and v4 do.
  - **B:** keys are sorted in the bytes, so equal values have equal bytes. The case for it: Rust's `equals` check could compare bytes, and digests are simpler. The case against: `Object.keys` shows another order than the one written.
- **(b) A field set to `undefined`.**
  - **A. Recommended:** kept, as v4 does; a row comes back as JavaScript wrote it.
  - **B:** dropped, as JSON does. The case for it: it matches API 7's "JSON-like" values; gateways and the command line never see `undefined`; "absent" and "set to undefined" become one. The case against: a write of `undefined` quietly changes the row's shape.

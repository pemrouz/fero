# Question 5. Two things users see in V5-42's form: the read promise on a server, and how a value comes back

**Open.** Under V5-40 both are the owner's: each changes what a read gives back (API 3.9 and 7), which is a promise and the shape of a public call. Question 1 is due before slice 1's backing is built, in slice 1a. Question 2 is due before the byte shapes are fixed, at the end of slice 1. If they wait, the draft picks stand: `data-store.5` binds clients and is not built for servers; values keep keys in JavaScript's order and keep `undefined`. Silence is never a yes. Neither question changes the rule count.

## Question 1. On a server, does a read of an unchanged row give the same object (`===`)?

Today the API promises that two reads of an unchanged row give the same object (API 3.9, `data-store.5`, V5-21 item 4). It also says a compact source makes a new row on each read, compared by its `version`, and that a resource turns compact only by an explicit setting (V5-21 item 7). V5-42 made every server's rows compact, with no setting, and neither V5-42 nor card 0004 named this. A first read by key on a server costs 984 ns at a million rows. The probe's cache of whole made rows, kept as each row changed, doubled a filter's batch: 1.095 against 0.551 ms *(measured, provisional)*.

- **A. Recommended: on a server, a row is a frozen value made on read, compared by `version`, as V5-21 item 4 already says of a compact source. Clients keep `===`.** API 3.9 adds "on a client".
  - The case for it: no cache and no cost, so V5-42's numbers hold as measured.
  - The case against: on a server, app code (handlers, a server process's `get()` and `connect()`) cannot compare rows by identity, and code moved from a client to a server can behave differently.
- **B. Keep `===` on servers too:** `data` keeps each row it hands out, by row number, until the row changes.
  - The case for it: one promise everywhere, and a memo keyed by identity works in a handler.
  - The case against: not measured; it adds a lookup and a weak reference per read and a drop per changed row; the nearest form measured doubled a filter's batch; and while any row is handed out, notices must be full.
- **C. Keep `===` on a server only while a live handle holds the row, not for `get()`.** A middle way, but a harder promise to state.

## Question 2. How does a value come back?

The bytes are settled as tagged binary: it changes no value a user can store, and a shape no user reads is the builder's (V5-40). Two parts of how a value comes back are users' to see:

- **(a) Key order.**
  - **A. Recommended:** keys come back in the order JavaScript gave them, as `JSON.stringify` and v4 do.
  - **B:** keys are sorted in the bytes, so equal values have equal bytes. The case for it: Rust's `equals` check could compare bytes, and digests are simpler. The case against: `Object.keys` shows another order than the one written.
- **(b) A field set to `undefined`.**
  - **A. Recommended:** kept, as v4 does; a row comes back as JavaScript wrote it.
  - **B:** dropped, as JSON does. The case for it: it matches API 7's "JSON-like" values; gateways and the command line never see `undefined`; "absent" and "set to undefined" become one. The case against: a write of `undefined` quietly changes the row's shape.

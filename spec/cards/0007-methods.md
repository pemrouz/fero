# Question 7. How is an app method written?

**Answered 2026-11-30: A, the awaited handler; a method is not a transaction** (V5-43 in [DECISIONS](../../docs/DECISIONS.md)). Slice 1's shared form is the method's whole form. The row brought up and the hold serve only synchronous app rules (the `app-judging` rules, slice 4; built since with no hold, [RULES.md](../RULES.md) 2). V5-42 item 3's promise for method calls is restated: a call whose writes are ops or plain sets never starves; a call that reads and then writes with a version guard can be refused `conflict`, as any guarded write can. The card below is kept as it was asked.

*Changed in part on 2026-12-22 (V5-69, [card 0023](0023-methods-act-alone.md)):* a method called on a row or a partition acts as if it ran alone there, from slice 4. The answer above stays for a method called on the root.

**Open until 2026-11-30.** Under V5-40 it is the owner's twice over: it is the shape of a public call (NOTES E), and one answer moves a promise to a later slice (gate 8). It is due by slice 4, where the method's own form is built; the review of 2026-11-30 asked for it now, because slice 1 builds the method's shared part and V5-42 item 3's promise depends on it. If it waits: slice 1 builds only the form both answers share (below), so no code is lost either way; V5-42 item 3's promise that method calls on hot rows do not starve stays written but unplaced. Silence is never a yes. A method, here, is app code a server runs for a client (`methods:`): in v5 the only way a client changes data (V4-5).

## What slice 1 builds either way

The handler runs in JavaScript on the main thread. Each write it makes goes down to Rust as an ordinary write, judged there with only the guard its author wrote. The call's answer waits until those writes commit (`writer-judging.9`, SHAPES 10.2). Both answers below start from this.

## What the existing handlers do

Counted over API.md's 12 handlers and the 13 in v4's example servers *(counted)*:
- 1 of 25 awaits an answer from outside its own writes: example 30's `record` waits until two of three disks hold its fact.
- 4 await their own write, to return its result (API 3.8's `sell` returns the stock left) or to read after it; 1 awaits a read of its own row, which is local at the leader.
- 19 are synchronous bodies: read, decide, write.
- At least 4 read rows other than the one they were called on (example 43's `transfer` sums every row; example 44's `sell` reads the item's price).

## The choice

- **A. Recommended: keep the awaited handler, as API 3.8 and v4 write it. A method is not a transaction.**
  - What it means: a handler may `await` anything. Each write commits on its own; a handler that awaits its write gets that write's result. Slice 1's shared form *is* this form, so slice 4 adds nothing for methods. The hold (`app-judging.1` to `.3`, slice 4) serves only synchronous app rules: validation rules.
  - The promise it restates (gate 8): V5-42 item 3 said a fairness rule keeps method calls on hot rows from starving. An awaited handler cannot hold a row across an `await`, so the promise becomes: a call whose writes are ops or plain sets never starves, because no guard can fail; a call that reads and then writes with a version guard can be refused `conflict`, as any guarded write can, and its caller sees that. The probes' hold showed the difference under load: in a 500-row stress, calls with the hold had 70 % of their writes taken, against 30 % without *(measured, probes/p4-perf/main/README.md section 5)*.
  - The case for it: it is the call every page and example already shows; 24 of 25 handlers fit it as written, and the one that awaits a disk needs it; slice 4 stays smaller; the recorder keeps every crossing (`input-recorder.6`), so a handler still replays.
  - The case against: a handler that writes twice can leave half its work committed if it fails between; a read-then-write handler on a hot row can lose again and again, which is the starving V5-42 item 3 named; a method costs one commit per write it awaits, not one per call.
- **B. A synchronous step at the path's leader.** The handler is not async. It reads its row, decides and writes; all its writes commit as one entry, and its row is held while it runs.
  - The case for it: a method is atomic and replays exactly, with no outside answer to record; the hold gives V5-42 item 3's fairness as written, at a measured 0.218 to 0.287 ms a batch with 10 % calls (at the line, not judged here); one commit per call. 19 of 25 handlers fit it unchanged; the 4 that await their own write would return the step's result instead, and the one that awaits its row's read would read it in sync.
  - The case against: every page that shows `async` handlers changes, and so does v4's habit; a handler that needs an outside answer (1 of 25) must split into a job and a second method; a long step holds its row and delays every write behind it; a read of other rows inside the step is still unguarded, so the step is atomic but not isolated beyond its row; slice 4 grows by about 2 rules for the method's hold *(reasoned)*.
- **C. Both: a synchronous step by default, and `async` as an opt-out that holds nothing.**
  - The case for it: each app picks; the common case gets atomicity and fairness.
  - The case against: two kinds of method to explain, document and test; the hold and the plain path both ship; about 3 rules more in slice 4 *(reasoned)*; and a user has to know which kind they wrote to know what it promises.

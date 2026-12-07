# Question 11. Five small calls from slice 1a's design pages

**Open from 2026-12-07.** The rest of slice 1a is now designed on paper, before its code: [server/DESIGN.md](../../server/DESIGN.md), [client/DESIGN.md](../../client/DESIGN.md), [server/derive/DESIGN.md](../../server/derive/DESIGN.md) and [spec/RECORDER.md](../RECORDER.md). Every other call in them is the builder's, logged in STATUS. These five are yours under V5-40: three change what users read, one is a promise, and one reads a rule's text. Each has a pick; each page's 7.3 has the detail.

Silence is never a yes. Until a question is answered, the step it names waits, and every other step goes on.

| # | The question | (A), the pick | (B) | Due before |
|---|---|---|---|---|
| 1 | What a method call answers when its deadline passes in slice 1 | `unknown`, as the models do; from slice 4 it becomes `timeout` (`error-shape.3`), so a code users see changes once | `timeout` now, with outcome `unknown`: `error-shape.3` comes forward from slice 4, a rule moved between slices | the client's step C4 (writes, the call and errors) |
| 2 | The text of an attempt in a `FeroError` (SHAPES question 29). Its draft says "session in hex, a dash, the call id", and slice 1 has no call id for a write | the session in hex, the slot and the number, dash-joined: no new id, and the server logs all three. A call on a whole resource has no slot or number (SHAPES 7.5 field 5), so its text names only the session | a call id for every attempt, as drafted, a call on a whole resource too: one more id to make, about 8 bytes an attempt *(a guess)*. The `ASK` has no field for it, so a server sees it only if SHAPES 7.5 gains one, a change to a fixed byte shape; without it, only the client knows the id | the client's step C4 |
| 3 | `connect` below the root of a resource. `connect.1` (slice 1) says "the lens's partition", but slice 1 builds a link to a whole resource only | root only in slice 1; a `connect` below it is refused `bad-path` until slice 4 | a partition's link now: about 400 lines *(a guess)*, with `selection.4` and `.5` moved from slice 4 | the client's step C5 (`connect`) |
| 4 | How far back a deriver can restart in slice 1. It reads its source from the server's in-memory ring of recent batches | it can restart from the ring's floor only: a deriver down too long stops with `expired`, and its target is rebuilt by hand. API's promise holds "while the source keeps its log" only as far as the ring | it reads the log from a place, from slice 4's reader brought forward (no rule moves): about 400 lines in 1a, reading the simulator's log, and 600 more in 1b, reading the journal *(a guess)* | the deriver's step R4 |
| 5 | `client-sessions.7` says a refusal "is left out of the log only for an attempt's first send". `srchi-marks.6` needs a deriver's write that is refused on the row logged even on its first send | yes: read it as a limit on when a refusal may be left out, not an order to leave it out; both rules hold as written, and SHAPES 7.5 field 10's note gains the exception | no: it means "always left out on a first send"; then its text must name the exception for a deriver's write, a ledger text change | the kernel's stage M, step M2 |

## Why these picks

1. (A) keeps every rule in its slice and matches the models that checked calls (models/leader-path, models/call-stream). The cost is one code that changes at slice 4, before any user.
2. (A) needs nothing new: the slot and the number already name an attempt in its writer's stream, and the server's log holds them. Its gap is a call on a whole resource, named by its session alone. (B) names every attempt, but its id rides no message today, so matching it to a server's log needs a new byte field. *Amended 2026-12-07, before any answer:* the first text left out both of these costs; the client's step C4 found them.
3. (A) is what BUILD 3.4's L3 row builds. A partition's link is slice 4's, with the rules that make it safe.
4. (A) is the least code. Its cost is a stop a person must clear by hand if a deriver is down past the ring. (B) is the stronger promise, and is built in slice 4 anyway.
5. (A) keeps both rules' words. (B) would change a rule's text.

## Due later, for the weekly note

The recorder's speed bar is due in slice 1b, after its first reading on the quiet machine (spec/RECORDER.md 7.3): no bar of its own, with PERF-08 judged with the recorder on (the pick); or 3 % of a core as a judged bar (E-42 read 1.1 % to 1.7 % *(measured: E-42)*); or a new bar on commit p99 with the recorder on against off.

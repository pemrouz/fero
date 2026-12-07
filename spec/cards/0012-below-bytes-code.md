# Question 12. Which code does Node answer for a field write below bytes?

**Answered 2026-12-07: option A, the recommended option, by the owner** (V5-50 in [DECISIONS](../../docs/DECISIONS.md)). How the rule splits, which the card put to the owner, the owner left to the builder, who settled it under the answer: two ids, `shape-rule.2` as written and a new id beside it in slice 1 for the bytes part (V5-50 item 2), with slice 1's budget 1 higher and slice 4's 1 lower.

**Open from 2026-12-07 until 2026-12-07.** One question, yours under V5-40: a name users read (SHAPES 11.7) and, with some options, a rule's text and a slice's budget. Raised by the client's lane with V5-48's answer; the kernel's page holds it as crates/kernel/DESIGN.md 7.3 item 15.

When it is due, and what waits:
- Due before slice 1's client writes bytes in a seeded world (client step C6), and at the latest before SHAPES is fixed for the build at slice 1's end.
- If it waits, nothing stops: the kernel answers its internal code, 255 (`judge::LEFT_OUT`), which never ships, and the client page's 2.11 stands. What stays wrong in the meantime is the point below.

Silence is never a yes.

## Background

Since V5-48 the judge refuses a field write only when, at the log end, its path steps below bytes by a name that is not an index or `length` (kernel DESIGN 2.5). `data` 5 would spread the bytes into keys; `wire`'s edits refuse it (`Inherited`). So a legal write beside bytes always goes through now.

**The point.** The refusal turns on the row the server holds, not on the ask alone, and it writes no record on any copy. So two copies of one ask can get different answers: a later copy is refused, and an earlier copy, still on its way, is taken once the row has changed. A client that reads the refusal as final tells app code `refused` for a write that then commits. Every other refusal of this kind is a function of the ask's bytes, so this is the first that can split copies.

**Why no code fits** *(checked: SHAPES 11.7 and 11.11, the ledger)*:
- `bad-shape` (5) is the nearest. Its rule, `shape-rule.2`, is slice 4's, and names as a parent a string, a number or null, an index past an array's end and a step on an array that is not an index. It never names bytes. And it refuses an index past an array's end, which below bytes is taken (the bytes spread by index).
- `bad-path` (4) is a path the call's form rules out, with no row read.
- `unencodable` (2) is a value that would not arrive unchanged.
- `unknown` says the write may have committed, where this one was judged and refused.

**The resend.** `client-sessions.7` logs every refusal but a first send's, so a resend's refusal is a record and its copies agree. The kernel's internal code cannot go in a record, since it never ships, so today this refusal skips that rule on every copy. Once it has a code users read, it can join the rule; that closes the split above for any resend, since a late earlier copy then meets the kept refusal.

## Options

### A: `bad-shape`, its rule widened to bytes, that part in slice 1
`shape-rule.2`'s text gains "bytes, stepped by a name that is not an index or `length`", and that part of the rule comes into slice 1; the refusal is logged on a resend by `client-sessions.7`.
- Cost: a rule text change, and a rule record in slice 1's budget (266, with 5 % headroom) for a rule now wholly slice 4's: either the rule splits in two ids, or it moves whole and slice 1 holds its other parts too.
- Cost: `bad-shape` sits in 11.7's "fix the call" block, which a client reads as final; with the resend logged, the copies agree, so final is right.
- Gain: no new name. Slice 4's `bad-shape` already turns on the row (a parent that is a string at the log end), so slice 4 must meet the same copy point; this meets it once, early.

### B: a new name in 11.7's first block
- Cost: a name users read for ever, and its rule record in slice 1's budget; two names for "the row's shape rules this path out" once slice 4 lands, beside `bad-shape`.
- Gain: `shape-rule.2` and slice 4 stay as written.

### C: no code for now; the client reads the internal code's answer as `unknown`
- Cost: app code is told `unknown` for a write that was refused and will never commit, and the writer's next write names the number before it, as after any `unknown` (SHAPES 7.5 field 10, `stream-numbers.2`). The refusal stays outside `client-sessions.7`.
- Cost: owed again by slice 4, where `bad-shape` meets the same point.
- Gain: nothing changes now: no name, no rule text, no budget.

## Recommendation

**A.** It adds no name users must learn, and the family it names, a path the row's shape rules out, is the one slice 4 already answers with `bad-shape`, whose own refusal turns on the row in the same way. Logging the refusal on a resend, by the rule the other refusals already keep, closes the split copies, which C leaves open and B closes only at the cost of a second name. Its cost is a rule text change and one rule record in slice 1's budget; how the rule splits (two ids, or the whole rule into slice 1) is yours with it.

*Added with the answer, 2026-12-07, not part of the question as asked:* the budget line under (A), with the rule split in two ids (V5-50 item 4), which the ledger gate reads:

```
budget 0012: layers L0 86 L1 218 L2 115 L3 146 L4 107 L5 110 D 56 | slices S0 0 S1 269 S2 132 S3 58 S4 142 S5 78 S6 84 S7 22 S8 54 | whole 838 | headroom 5 %
```

*Note, 2026-12-07, after the answer:* option A's cost names slice 1's budget as 266; it was 268 since V5-49 (card 0011's question 7), holding 281 against a ceiling of 281, so the new record needs the line above either way.

# Question 6. Slice 1, L2 and row D in V5-42's form: their budgets

**Answered 2026-11-30: A, the budget line at the end of this card** (V5-43 in [DECISIONS](../../docs/DECISIONS.md)). Row D goes to 56, L2 to 110, slice 1 to 262 and the whole to 833, with 5 % of headroom. The three records are split: `data-backing.5`, app-judging.4 (retired since, [RULES.md](../RULES.md) 4) and `row-store.9` each take one of the two rules that `data-backing.2`, `app-judging.2` and `row-store.2` held. The card below is kept as it was asked.

**Open until 2026-11-30.** Under V5-40 it is the owner's: a budget passed beyond its headroom is a promise. It is due before slice 1's server backing is built (`data-backing.1` to `.4`), and before any new record in slice 1, L2 or row D. If it waits: the plain write path goes on; the backing waits; `data-backing.2` keeps two rules in one record. Silence is never a yes. Every count below is from the ledger on 2026-11-30 *(counted)*.

## What V5-42's form costs in rules

V5-42 moved a server's rows and its built-in checks into Rust. The pass and the review that followed added the rules that form needs, and three lines now sit at or next to their caps (the budget plus 5 %):

| Line | Budget | Cap | Holds now | High count |
|---|---:|---:|---:|---:|
| Row D, `data` 5 | 53 | 55 | 55 | 78 |
| L2, fold and ops | 106 | 111 | 110 | 144 |
| Slice 1 | 257 | 269 | 267 | 307 |

- **Row D is full.** To stay inside it, two of `data`'s rules already moved to the kernel's row store because a server's rows are the kernel's (data-snapshot.1 and data-store.4, now `row-store.5` and `row-store.6`). That move is right on a server. But `data-backing.2` still holds two rules in one sentence, keys by row number inside `data` and the text key for everything given out, and splitting it takes D to 56. Card 0005's option B would add one more, and what a picture installed does to `data`'s tables (spec/NOTES 41, slice 2) likely one more. D's real price in this form is 56, and up to 58.
- **L2 has one place left.** The review asked to split two records that may hold two rules each: `app-judging.2` (how long a hold lasts, and that later asks wait in order) and `row-store.2` (a leader's apply from its judge's parts, and every other apply from the log's bytes). Both splits take L2 to 112. The open designs due in slice 1 and 2 (spec/NOTES 43, 44 and 52) may add one or two more. L2's real price is 112, and up to 114.
- **Slice 1 has two places left.** The splits above that land in slice 1 (`row-store.2`, `data-backing.2`) take it to 269. Five open designs close inside slice 1 (spec/NOTES 41, 42, 44, 50 and 52), and each may need a rule. Slice 1's real price is 269, and up to 274.

## The choice

- **A. Recommended: raise the three budgets so that each one's 5 % covers its count once the splits are made, with room left for the open designs.** D goes from 53 to 56 (cap 58; it would hold 56), L2 from 106 to 110 (cap 115; it would hold 112), slice 1 from 257 to 262 (cap 275; it would hold 269), and the whole from 826 to 833 (cap 874), so that the whole stays the sum of the layers, as V5-25 set it. The builder then splits `data-backing.2`, `app-judging.2` and `row-store.2`.
  - Costs: 7 rules of budget, about 1 % of the whole; no bar changes.
  - The case for it: the form the owner chose costs these rules; a budget that forces rules into the wrong layer, or into one sentence, hides cost instead of capping it (V5-25 item 3).
- **B. Keep the budgets, and make room by moving rules.** Move more of `data`'s server rules into the kernel, and move slice 1's open designs to the slices after.
  - The case for it: no number the owner set changes, and a cap that holds is a cap that means something; slice 1 is already the largest slice by far, and the plan says to keep it thin.
  - The case against: a rule would sit where it fits, not where it runs; `data-backing.2`'s two rules stay in one sentence, which the gate cannot see; and the open designs due in slice 1 are due there because slice 1 uses them.
- **C. Raise row D only, to 56, and leave L2 and slice 1 to their headroom.**
  - The case for it: the smallest change; only D is past its cap.
  - The case against: L2 and slice 1 come back as a card within the slice, once any open design needs its rule.

If card 0003's question 1 is answered A first, slice 1's budget there is 253, and A here makes it 258 (cap 270).

Budget line if A is taken (with card 0003 unanswered):

```
budget 0006: layers L0 86 L1 218 L2 110 L3 146 L4 107 L5 110 D 56 | slices S0 0 S1 262 S2 132 S3 58 S4 145 S5 78 S6 84 S7 22 S8 54 | whole 833 | headroom 5 %
```

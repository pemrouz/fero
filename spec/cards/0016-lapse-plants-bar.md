# Question 16. The lapse model's planted mistakes: 16 caught of 20, and the bar is 17

**Open from 2026-12-15, and again after its first answer (see Answer).** One question, yours under V5-40: a written bar is not met, and its page names no fallback (a miss goes to the owner). Raised by the client model's lapse part on V5-54's design ([models/client](../../models/client/README.md), "Results on V5-54's design").

When it is due, and what waits:
- Nothing waits. The model's safety runs pass on V5-54's design, and the kernel's lapse step and the server's `#sessions` half are built on it.
- What is open is how well the model is shown to catch mistakes: the bar it was held to before the run.

Silence is never a yes.

## Background

A **planted mistake** is a one-line change to the model, such as a check dropped. The model is run on it; it is **caught** when a property that holds on the real model fails, or a goal can no longer be reached. The bar, written before the run, is 85 % of the 20 mistakes: 17.

**What the run found** *(checked: TLC on each bound, the main bound capped at 20 minutes a mistake, as written before the run)*. 16 of 20 are caught. Four are not:
1. Two read the answer to a renew from the wrong ask: one of an older session, one an older renew of the same session.
2. One sends every waiting answer of `#sessions` at a commit, not only those resting on it.
3. One sends the last renew again after its answer.

The first three change nothing on the small bound: in every state it reaches, the planted line gives what the real line gives *(checked: one TLC run of the real model each, with that as an invariant)*. They need two answers in flight at once, which only the main bound reaches, and the main bound does not end within its hour. So the page's second figure, which sets such mistakes aside, is 16 of 17 (94 %). The fourth changes the model's steps but no property: the renew sent again is judged a repeat *(a guess, from reading it)*.

## Options

### A: run the four again on the main bound as first written, and count both readings (recommended)

The main bound was cut to one copy of an ask in flight before the run, to fit the hour. With two copies, the bound as first written, the first three can show *(a guess)*. Each of the four runs up to an hour, in the background: about four hours of the box, no other work stops. Both counts go on the page, this one first. If the second reaches 17, the bar is met on the second reading; if not, this card's question stands again, with that result.

Cost: box time only. It reads the run more loosely than its frame, which is why it is yours.

### B: accept 16 of 20 for slice 1a

The page records the bar as missed, with the four and why each was not caught, and B's figure beside it. A later step that widens the model owes the reading again.

Cost: none now. The bar stays missed in the ledger until then.

### C: add properties to the model that catch the four, and run them again

For example, a client never sends a renew already answered. Both counts written.

Cost: about an hour of work. Properties written after seeing which mistakes were missed can fit the test to the mistakes, so a catch then says less.

## Answer

**A**, the owner's choice, 2026-12-15 ([V5-56](../../docs/DECISIONS.md)). The four run again on the main bound as first written, two copies of an ask, each up to an hour, and both readings go on the page, the first first.

**The second reading: 16 of 20 again** *(checked, 2026-12-15; [models/client](../../models/client/README.md), "The second reading, at two copies")*. None of the four is caught: each passes the small bound, leaves each goal reachable, and ends its hour on the main bound with no fault. The run was made the same day, before the answer, as A wrote it: the model, the list and the script as on the branch, only the bound's copies and the cap changed. It is the one recorded, and was not run a second time.

So the bar is not met on the second reading either, and the question stands again, with that result: B or C above. *(Open again from 2026-12-15.)*

**B**, the owner's second answer, 2026-12-15 ([V5-57](../../docs/DECISIONS.md)). 16 of 20 is accepted for slice 1a. The bar is recorded as missed, with the four and why each was not caught, and B's figure, 16 of 17, beside it. A later step that widens the model owes the reading again; until then the miss stays in the ledger's open bugs.

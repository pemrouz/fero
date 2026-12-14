# Question 14. A deriver restarted after its source's log is cut: when is the restart rule fixed?

**Open from 2026-12-14.** One question, yours under V5-40: a written count is not met, and the step that would meet it changes a rule of the deriver's design. Raised by step R4c of the deriver's build ([server/derive/DESIGN.md](../../server/derive/DESIGN.md) 6.4, R4c's amendment 2; STATUS, Open bugs).

When it is due, and what waits:
- R4c is built, reviewed and fixed. Every seed of its five configurations is green, twice with the same lines. Its done line, gate 28, fails on one count alone: in `cut`, no deriver ever jumps past a cut (`derive-loop.7`). R4c can merge with that line marked owed, or wait.
- Nothing else stops. The journal, which cuts a real log, comes in slice 1b. Until then only the test world cuts a log.

Silence is never a yes.

## Background

A deriver keeps its place in each source slot by marks on the rows it writes. When a deriver restarts, it reads its marks and runs again the source record its lowest mark names (2.4 step 4). It does this because that record's writes may have landed only in part. So a slot's place sits one record below the slot's last record, even when every write of that record has landed.

When a log is cut, the records up to the cut are gone. A reader that needs a gone record is told `expired`. The deriver then reads its marks again. If the marks are at or past the cut in every slot, it jumps and goes on (`derive-loop.7`). Else it stops for good, and never skips a record (`derive-loop.8`).

**What the run gave** *(measured, 200 seeds twice)*. In `cut`, a second deriver under the same name keeps running while the first pauses and the log is cut. The plan was that the second deriver's marks would let the first one jump. It never did: 229 stops in 200 seeds, 0 jumps.

**Why.** Take a slot whose last record is at or below the cut. Every deriver's place in it sits one below that record, and that record is gone. So every restart is told `expired`, and every one stops. The twin's marks do not help, because they sit one below the same record. A jump needs every slot of the cut to have a later record that some life has already run. In the world, each of the 64 rows a pause writes is a slot with one record, so there is never a jump. Wherever a log is cut, the same thing happens: a deriver restarted after a cut past an idle slot's last record stops for good.

No dial reaches the count. Nothing was changed after the run to make it pass.

## Options

### A: write the bug down now, and fix the restart rule with the deriver's model checks (recommended)
The bug is in STATUS's open list now. R4c merges with gate 28's `cut` line marked owed. The fix comes in R5, the deriver's last step, where its model (E-61, the marks under stream numbers) is run: a record counts as done once a mark says that all of its writes have landed, so a restart can pass a cut record. The `cut` count must then be met.
- Cost: a written count stays failed until R5.
- Cost: the fix touches the issuer, the marks and their tests, about a day of work, in R5.
- Gain: the new rule is checked by the model before it is relied on, and is built once.

### B: fix the restart rule now, in R4c
Same fix as A, before R4c merges.
- Cost: about a day more on R4c. The rule is built before the model that checks it, so R5 may change it again.
- Gain: gate 28 holds whole when R4c merges.

### C: accept it as how slice 1 works
The pages say that a deriver stops for good after a log cut past an idle slot's last record. Gate 28's `cut` line is dropped.
- Cost: from 1b on, the journal's cuts would stop derivers that had done all their work. Someone must then start them under a new name, and that deriver reads the source again from its start.
- Gain: no more work.

## Answer

**A**, the owner's choice, 2026-12-14 ([V5-53](../../docs/DECISIONS.md)). The bug stays on STATUS's open list and gate 28's `cut` count is owed; the restart rule is fixed in R5, checked by the deriver's model before it is relied on, and the `cut` count must then be met.

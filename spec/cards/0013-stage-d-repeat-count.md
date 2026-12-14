# Question 13. Stage D's record: how is the line "no call judged a repeat" read?

**Answered 2026-12-13: option A, the recommended option, by the owner** (V5-52 in [DECISIONS](../../docs/DECISIONS.md)). Point 3 is written again for what it guards, a copy of a call a leader took; the runner's second count judges it and the first is printed; the record is run again whole by it. Reading E11 is read the same way (the added point 3 below).

Open from 2026-12-08 to 2026-12-13. One question, yours under V5-40: a condition written before a run reads as not met after it, and a looser reading of a written condition is the owner's. Raised by step D4 of the kernel's build (crates/kernel/DESIGN.md 5.3 and 7.2; [the leader-path page](../../models/leader-path/README.md), "Results: the kernel's record with calls, as run").

When it is due, and what waits:
- Stage D, calls and the stream behind a call, merges into `v5` once its record passes its reading (V5-45). The record passes every line but this one. So stage D's merge waits on this answer.
- If it waits, nothing else stops. The server's steps that take calls build on stage D, and wait with it.

Silence is never a yes.

## Background

The kernel builds no table of running calls (V5-45). The model the record was first run on has one. The two differ in one case only: a copy of a call that a leader has taken and whose run is still live. With the table, the copy waits for the run's answer. Without it, the copy is a repeat, and is told `skipped`.

The reading for stage D's record was written before any stage D code. Its point 3 is there to show that this case never comes up in the record's seeds, so that the kernel and the model can be compared. It says: this world sends no copy of a call a leader took, so the count of call asks judged a repeat must be 0 in every seed.

**What the run gave** *(measured: [models/leader-path/results/kernel/](../../models/leader-path/results/kernel/README.md))*. Every other line of the reading is met: the 16,000 seeds and the deep sweep's 20,000 are green, the pick's `order` count is 0, 30 of 30 plants are caught, T4 reads 33 of 33 against a bar of 29, 31 of 31 minima are met, the cost behind a call is 12, the scripts pass 20 of 21, and the control's count is above 0. The count of call asks judged a repeat is not 0. It is 90 for the pick `kag-c0`, in 87 of its 8,000 seeds, 62 for the control `ka-c0`, and 205 in the deep sweep.

**What the 357 are** *(read one by one, outside the repo, with prints added to a copy of the world)*. None is a copy of a call a leader took. Each is a late copy of a call that no leader ever took:
1. The client came to the call's deadline with a copy still on its way, and told its caller `unknown` (`error-shape.3`).
2. That made the call's number a hole (`stream-numbers.14`). The client's next write went past the hole, and a leader took it.
3. Then the late copy came, at or below the stream's mark. The leader judged it a repeat and told it `skipped`. It never ran (`stream-numbers.8`).

That is what the rules ask. The kernel and the plain model agree on every one of them, and every seed is green. The model with its table on judges such a copy the same way, since a call that was never taken has no run to wait for. And the model's own seeds, run with the table on and with it off over the record's whole block of 16,000, differ in no seed *(measured: results/kernel/table-dial-1000.txt)*.

**So the line counts more than it meant to.** It counts every call ask judged a repeat. What it was written to guard is a copy of a taken call. The sentence took "no copy of a taken call is sent" to mean "no call ask is ever judged a repeat", and the second does not follow from the first.

Nothing was changed after the run: no row, no bar, no count and no sentence.

## Added on 2026-12-13: what two reviews of this step found

Two reviews read the record on their own. Nothing they found changes the question. They add facts you should have, and they correct two of this card's sentences.

1. **The 357, read a second time.** One review printed its own facts for each of the 357, apart from the builder's reading. It agrees: no judge, on any server, in any term, ever gave any copy of these calls the verdict that takes a call, before the late copy or after it. "No leader took it" does not mean no leader saw it: earlier copies of most of them reached a leader and were refused with a code that leaves no record (a gap, no leader, retry). *(read outside the repo, twice, apart)*
2. **The model's own record has such repeats too.** On the model's path, with its table on, in 1,000 seeds of four of the eight configurations: 84 for the pick and 60 for the control. So point 3's sentence was not true of the model's record either, before any kernel code. *(a review's count, with a print added outside the repo)*
3. **A second written line is wrong in the same way.** The model page's reading E11 says: "No call is ever answered `skipped` in this world". The record holds 357 such answers. E11 gave that as the reason why one check of the `calls` monitor, the one on `skipped`, was never built. E11's other half holds: no copy of a taken call is sent again. The page says so under E11, in a dated paragraph. The option you pick for point 3 is read for E11 too.
4. **A correction: the check of the model's table covers less than this card said.** It covers the 16,000 seeds of the two sweeps, on the model's path. It does not cover the deep sweep's 20,000 seeds, where 205 of the 357 are. Where the Background says "the record's whole block of 16,000", read it as those 16,000 and no more.
5. **With calls, the kernel and the model do not send one step's answers in one order.** Where one commit answers several calls, the kernel answers them in the order the calls were taken and the model in another, also to one session on one link (in about half of the seeds sampled). The answers are the same, and every monitor is green. No rule fixes an order among the answers of one step. It does not bear on point 3. It is an open question of its own (spec/NOTES), not asked here.
6. **What stage D costs a plain write.** About 94 instructions a record with one codegen unit (2 %), 7 as built and 22 with link-time optimisation, on the write path that is already over its speed bar (V5-47). Most of it is code a write now shares with a call. Two cuts are named on the design page and not made. It is not asked here; it goes with slice 1b's round of cuts.
7. **The count of option A is being added to the runner now, and it judges nothing of point 3 until you answer.** Beside the first number the runner will count the copies of a call a leader took, with "took" read at its widest: any judge, any server, any term, any time in the seed, whether or not the take later committed. The record is then run again whole. Point 3 stays as written and stays failed in that run. What the run gives is added here when it is in. *What it gave (2026-12-14): the count is 0 in all 36,000 seeds. And, after the answer, the record run again by option A at commit `c5c7b627` passes: `ok leader-path`.*

What this changes in the options: nothing in A or C. In B, the first cost gets smaller once the run of point 7 is in: the claim that matters would then rest on a count in the record, and what stays is that a written line is left failed.

## Options

### A: point 3 is written again for what it guards, and the record is run again by it
Point 3 becomes: no copy of a call that a leader took is judged a repeat. The runner counts two numbers in every seed: the call asks judged a repeat, and, of those, the copies of a call a leader took. The second must be 0. The first is recorded and judges nothing. The record is run again whole, so the proof is in the record, not in a reading made outside the repo. Stage D merges when that run passes.
- Cost: a written condition changes after its run. The page says so, with both counts, and only by this answer.
- Cost: a small change to test code, and about half an hour of runs.
- Gain: the line then checks exactly the one case where the kernel and the model differ.

### B: the record is taken as it ran
Point 3 stays as written, the page says it is not met, and the record is accepted as it is, as V5-45 accepted the stream model's 74 %. Stage D merges now.
- Cost: the record keeps a failed line, and the claim that matters, no copy of a taken call, rests on a reading made outside the repo.
- Gain: no more runs.

### C: point 3 stays as written and must be met
The test world or its client changes so that no late copy of a call the client gave up reaches a leader. Until then stage D does not merge.
- Cost: the late copy is real behaviour, which the rules name and the kernel must handle. Taking it out of the test world makes the world test less.
- Cost: stage D waits for that change, and so does the server's work on calls.
- Gain: no written condition changes.

## Recommendation

**A.** The line was written to guard one case. A makes it guard that case exactly, with the count in the committed runner and the record run again. B leaves the proof outside the repo. C makes the test world weaker to save a sentence. A's cost is that a condition changes after a run, which is why it is your call and not the builder's.

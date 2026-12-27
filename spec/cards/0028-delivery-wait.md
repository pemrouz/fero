# Question 28. May a follower wait a few milliseconds, to send several batches in one frame?

**Answered 2026-12-27 (see the end); open from 2026-12-25.** Yours under V5-40 and V5-85: a wait before a delivery is something users see. The numbers are from the cloud box, so provisional ([client DESIGN](../../client/DESIGN.md) 2.10, "What a delivery costs").

When it is due, and what waits: before PERF-11's next laptop reading. The two cuts no user sees (no spin on a thread that leads no group, and one `DELTA` for links that share it) go on meanwhile.

## The question

PERF-11 counts a follower's deliveries over its processor time, against 3,000,000 a core-second. Today every subscriber's link gets one frame for each batch, and about 36 % of the follower's time is paid once a frame: one socket write each, and the work a link. The follower applies about one batch a step, so a frame can carry more batches only if a link waits for them. Each link gets about 310 batches a second from each group, so a wait of T ms carries about 1 + 0.31 T batches a frame:

| Wait | Batches a frame | Time saved | Later delivery |
|---|---|---|---|
| 0 | 1 | none | none |
| 2 ms | about 1.6 | about 14 % | up to 2 ms |
| 5 ms | about 2.6 | about 22 % | up to 5 ms |
| 10 ms | about 4.1 | about 27 % | up to 10 ms |

The wait would hold only a busy link: a batch after a quiet spell goes at once, and a link sent a frame less than T ago waits until T has passed. Even so, without a wait PERF-11 cannot reach its bar by these numbers: the two cuts with no wait take it to about 1.4M to 1.9M.

**A (recommended): build the wait as a setting, off by default, and read it.** The laptop then reads PERF-11 and the delivery time at 0, 2 and 5 ms, and you pick the default with those numbers. The case for it: you choose on measured numbers, not on these estimates. The case against: a step of work that may stay off, and a longer wait for the answer.

**B: a wait of 2 ms, on by default.** Every subscriber of a busy follower sees a change up to 2 ms later. The case for it: about 14 % more deliveries a core-second, with no more laptop time. The case against: a cost every user pays, for a bar that still misses.

**C: no wait.** After the two cuts, PERF-11 stays a miss of slice 1, owed by a later slice, with a cheaper write than one socket call a frame looked at then. The case for it: delivery stays as quick as it is. The case against: the bar stays far off, about 1.6 to 2.1 times on the cloud box. The laptop reads lower still (614,795 at its last sitting), so there the gap is larger.

## Answer

2026-12-27: A, recorded as V5-87 (docs/DECISIONS.md). The wait is built as a setting, off by default; the laptop reads it at 0, 2 and 5 ms, and the default is chosen on those numbers.

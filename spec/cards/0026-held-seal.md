# Question 26. Keep the held seal, which lifts PERF-09 but slows P4?

**Answered 2026-12-24 (see the end); open from 2026-12-24.** One question, yours under V5-40 (a looser reading of a rule fixed before its run). V5-79 asked for one cut round at the work shared kernel threads add, a cut kept only by the dials' rule against the commit before it (spec/SHELL.md 5.5, "What is owed"), and said that if PERF-09 still misses, the cause and the change it needs come back to you. The numbers are of commit `99975852` against `8a28a223` ([perf/laptop/results/2026-12-24](../../perf/laptop/results/2026-12-24/README.md)).

**The round's one cut lifts PERF-09 by 28 %, but P4's plain case reads worse, so the rule does not keep it.** Keep it anyway? And what comes next for PERF-09?

When it is due, and what waits: now. Until you answer, the cut's code is on v5 with `hold` at 0, as the rule says, so no seal is held. Nothing else waits on it. Silence is never a yes.

## What the cut does

When the kernel thread already has the next input in hand, it holds the seal of the step it is on, at most 16 steps in a row (spec/SHELL.md 2.2). So one batch carries the writes of several inputs, and Raft, the journal and the followers pay their costs once a batch, not once an input. A seal never waits for an input that has not come.

## What the laptop read

Three rounds of each, in turn; each figure is the middle.

- **PERF-09**: 409,354 writes a second, against 319,589. Every run of the cut beat every run of the base. The bar is 500,000.
- **PERF-08** and **PERF-11**: the same as the base (2,861 against 2,853 µs; 640,039 against 640,131 a core-second).
- **P4's plain case**: p99 0.9595 ms, against the base's 0.74 and its worst 0.8225; pooled, 0.8645 against 0.7480. Its p50 is the same. P4's two other cases are not worse. Every form misses P4's bar of 0.3 ms by 2.5 times or more. Why the plain case is worse is not measured; a likely reading is that batches are now fewer and larger, and P4 times each batch's turn.
- **Where PERF-09 stops now.** A batch holds about 240 writes, against 15. The leader's busiest thread does 1.96 µs of work a write, against 2.80, and is 77 to 82 % busy. Its journal is now the nearest limit: its writes and flushes take 92 to 94 % of the window, at 6.4 to 6.6 ms a flush, each flush carrying about 395 KiB. The tape writes about 2.5 times the journal's bytes to the same disk. Whether that slows the journal is not measured.

## A (recommended): keep it, and go on to the owed rounds

`hold` goes back to 16. The miss on P4's plain case is recorded, and P4's own owed round takes it up. PERF-09's next limit, the journal, waits for its own round after the owed rounds, PERF-11 then P4.

The case for it: the round's own row gains 28 %, and every run beat every base run. PERF-08 and PERF-11 do not move. P4 already misses its bar by about 2.5 times on both builds, and its p50 does not move.

The case against: a row the cut reaches reads worse, P4's plain p99 0.96 against 0.74 ms, past the base's worst run, and the rule fixed before the run says no. P4's round starts further back.

## B: keep it, and look at the journal first

As A, but the next round cuts the journal's work on the leader: the bytes a flush carries, and the tape's bytes on the same disk. Then PERF-09 is read again, before PERF-11's and P4's rounds.

The case for it: PERF-09 is the slice's write bar, and the journal now stops it. The case against: the owed rounds wait longer, and P4 stays worse meanwhile.

## C: drop it

`hold` stays at 0, and the cut's code goes. PERF-09 stays about 320,000. The owed rounds go on as planned.

The case for it: the rule stands as fixed, and no row is worse. The case against: the round ends with nothing kept, and its largest gain is lost.

## D: try smaller holds, in one more sitting

`hold` at 2, 4 and 8, each held to this round's own rule against `hold` at 0 (no cut), three rounds each, on PERF-09, PERF-08, PERF-11 and P4's plain case. Of the values that pass, the one with the highest PERF-09 is kept; if none passes, C. That is about 3 hours on the laptop.

The case for it: a smaller hold may keep much of PERF-09's gain without the P4 miss, and the rule fixed before the run decides. The case against: another sitting and a step, and a smaller hold may lose most of the gain and still slow P4.

## Answer

2026-12-24: A, recorded as V5-82 (docs/DECISIONS.md). The cut is kept by the owner's choice after the run, against the verdict of the rule fixed before it.

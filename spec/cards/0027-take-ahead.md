# Question 27. Keep the take made ahead, which brings P4 within its bar but lowers PERF-11?

**Answered 2026-12-25 (see the end); open from 2026-12-25.** Two questions, yours under V5-40: a looser reading of a rule fixed before its run, and a change of shape for a speed bar. V5-63 owed a round at PERF-11 and one at P4, each cut kept only by the rule against the commit before it (spec/SHELL.md 5.5, "What is owed"). The numbers are of commit `c9070e9c` against `de6849f6` ([perf/laptop/results/2026-12-25](../../perf/laptop/results/2026-12-25/README.md)).

When it was due, and what waited: at once. Until the answer, the cut's code was out of the tree, as the rule says, and the journal's round, PERF-09's next limit, waited.

## Question 1: the take made ahead

With several kernel threads, the main thread's take used to wait for each thread to be scheduled and step its gather. Now each thread steps its gather as it passes the wake on, so the take waits for no thread. Reads in between stay as of the take before.

What the laptop read, each figure the middle of three runs:

- **P4's plain case**: p99 0.30 ms, against 0.82. Every run of the cut beat every run of the base. Pooled, 0.281 ms is within the bar of 0.3 ms; the base read 0.84. With calls (0.87 against 1.26) and with the running sum (1.03 against 1.83) it is better too, and both still miss.
- **PERF-08**: not worse, 1,947 against 2,875 µs. **PERF-09**: not judged, two runs void.
- **PERF-11**: 5 % lower, 614,795 against the base's worst 640,022 deliveries a core-second. Its batches were 5 % smaller too, and PERF-11 follows the writes a batch, so delivery itself is no dearer. Why the batches are smaller is not measured.

**A (recommended): keep it.** P4's plain case meets its bar, and the cut goes back in. The case for it: a 2.7 times gain on its own row, every run better, and every other judged row but one better too. PERF-11 misses its bar by about 4.7 times either way, and question 2 is about that. The case against: a row reads worse past the base's worst run, and the rule fixed before the run says no.

**B: drop it.** P4's plain case stays at about 0.84 ms, 2.8 times its bar. The case for it: the rule stands as fixed, and no row is worse. The case against: the round's only gain on P4 is lost, and nothing else in view closes P4's miss.

**C: keep it only with batches as large as before.** A cut that keeps a held step open across the gather, then one more sitting of about 2 hours, judged by the same rule. The case for it: it may keep both rows. The case against: another sitting and a step, and a gather that kept a held seal read no better on its own (5.5).

## Question 2: PERF-11's shape

PERF-11's look found that the shape is the cause, by the look's rule 4. Every link gets a frame for every batch, so deliveries a core-second follow the writes a batch, about 24 here. Socket writes, one a frame, take about 40 % of the follower's time, and its kernel threads about half. Two cuts at the work a frame does read no better. It reads 615,000 to 650,000 against a bar of 3,000,000.

**A (recommended): a design round on delivery first.** The page is written before any code: what a frame could carry (several batches for a link, at a short wait), what each delivery costs, and how much each part could gain. Whatever users would see, such as a longer wait before a delivery, comes back to you. The journal round comes after. The case for it: the bar is 4.7 times away, and only a change of shape can close it. The case against: it is a large step with no gain measured yet, and PERF-09's journal round waits longer.

**B: the journal first, PERF-11 later.** PERF-11 is recorded as a miss of slice 1, owed by a later slice, as the write step's PK1 was. The case for it: PERF-09 is slice 1's stop line, and its next limit is known. The case against: PERF-11 stays far from its bar, and later work may build on the shape that misses.

**C: change the bar's reading.** PERF-11 is read at a writer rate that gives larger batches, or judged a write, not a delivery. The case for it: it measures delivery's own cost, which the look says is not the problem. The case against: the bar stops measuring the case users hit, a modest rate with many watchers.

## Answer

2026-12-25: 1 A and 2 A, recorded as V5-85 (docs/DECISIONS.md). The cut is kept by the owner's choice after the run, against the verdict of the rule fixed before it.

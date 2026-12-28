# Question 29. Keep all three of delivery's steps, though the rule keeps one?

**Answered 2026-12-28 (see the end); open from 2026-12-28.** Yours under V5-40: a looser reading of a rule fixed before its run. V5-85 owed a round at PERF-11, each step kept only by the rule against the build before it (spec/SHELL.md 5.5, "What is owed"). The numbers are the laptop's, of three steps judged in one sitting ([perf/laptop/results/2026-12-27](../../perf/laptop/results/2026-12-27/README.md)).

When it is due, and what waits: at once. Until the answer, the third step's code is out of the tree, as the rule says. The other two stay in, since the rule keeps the second, and the second is built on the first. The journal's round, PERF-09's next limit, goes on meanwhile.

## The three steps

1. **No wake's window** on a kernel thread that leads no group.
2. **No spin before a park** on such a thread either.
3. **One `DELTA` for a place**: links that wait at the same place in a group's batches share one message, made once a seal.

What the laptop read, each figure the middle of three runs:

- **PERF-11**, deliveries a core-second: 611,556 for the base, then 695,677, 758,380 and 837,694 after the three steps. That is +37 % in all. At each step, every run beat every run of the build before. The batches did not grow, so delivery itself got cheaper. The bar is 3,000,000.
- **PERF-08**: not worse at any step.
- **PERF-09**: not worse at steps 1 and 2. After step 3 it is 0.3 % below step 2's worst run: 412,189 against 413,351 writes a second.
- **P4's batch line**: step 1 has no result there, since one base run was void. Step 2 is not worse. After step 3, the running sum case is worse, 1.589 ms against step 2's worst run, 1.3835. The plain case is within its bar of 0.3 ms after every step.

So the rule keeps step 2. It cannot keep step 1, because one comparison has no result, and a void run is not made again. Step 3 it does not keep, because two rows read worse. But step 3's code runs only for links that subscribe, and neither of those two rows has one: P4's sum reads its rows through the main thread's line. This is read from the code, not measured.

**A (recommended): keep all three.** PERF-11 gains 37 %, and step 3 goes back in. The case for it: every run is better on the round's own row at every step. The rows that read worse are rows where step 3's code does no work, and PERF-09's 0.3 % lies inside its own runs' spread (408,190 to 421,173). The case against: two rows read worse than the run before's worst, and step 1's P4 comparison is missing, while the rule fixed before the run asks for both.

**B: keep steps 1 and 2 only.** PERF-11 gains 24 %, to 758,380, and step 3 stays out. The case for it: no row reads worse. The case against: step 1 is still kept past a missing comparison, and the round's largest single gain is lost.

**C: read steps 1 and 3 again in another sitting.** About 3 hours on the laptop: the base against step 1, and step 2 against step 3, all four pins, judged by the same rule. The case for it: the rule decides with nothing missing. The case against: a void run is not made again under the rule, so a second reading is itself a looser rule. The laptop is now shared with other work, and the readings that slipped are likely noise.

## Answer

2026-12-28: A, recorded as V5-91 (docs/DECISIONS.md). All three steps are kept, as a looser reading than the rule, taken knowingly; the third step's code comes back.

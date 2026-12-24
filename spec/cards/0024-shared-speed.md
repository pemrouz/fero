# Question 24. One server's write speed on shared kernel threads

**Answered 2026-12-24 (see the end); open from 2026-12-24.** One question, yours under V5-40 (a speed bar). V5-68 said PERF-09 is read again on the laptop once a server's groups have their own kernel threads, and that a miss there comes back to you. This is that card. Its numbers are of commit `3cb44d19` ([perf/laptop/results/2026-12-23](../../perf/laptop/results/2026-12-23/README.md)).

**PERF-09 still misses on shared threads.** What next?

When it is due, and what waits: now. Slice 1 is not done while this is open. Since V5-68, no later slice's code waits on it. Silence is never a yes.

## What the laptop read

Three rounds of each form, in turn. The base is the build from before the kernel threads.

- **PERF-09**, writes a second in one server process, against 500,000: shared threads 313,302, the base 267,001, one kernel thread 264,224. Card 0022 put the best case at about 540,000.
- **The work does not split as the shape planned** (spec/SHELL.md 2.15). Each of the leader's two group threads applies half the records, as planned. But together they do 5.31 to 6.02 µs of work a write, against one thread's 3.74 to 3.96 µs: 1.47 times as much, where the plan allowed 1.3. Each thread does 2.6 to 3.05 µs a write, so it carries at most about 330,000 to 380,000 writes a second.
- **Where the extra goes** (the meter, measured). One thread takes about 4,100 client frames a second, each with about 64 asks. On shared threads each group thread takes about 10,500 to 12,600 a second, each a part of a frame with about 13 asks. So a thread pays a frame's fixed costs about five times as often for each ask. Member frames take 16 to 23 % of a group thread's work, against 10 to 11 %.
- **Two limits sit close together.**
  - The two group threads had work for 83 to 90 % of the window. The look's rule 1 names a thread as the cause at 90 %, which they reached in one run of three.
  - The journal's writes and flushes took 81 to 87 % of the window, at 4.1 to 7.3 ms a flush. With one kernel thread they took 70 %, at 2.5 ms. Its line is 90 %.
  - So a cut at the threads alone would soon meet the journal. Why its flushes slowed is not measured. This disk has a slow speed under steady flushing, seen before (spec/SHELL.md 7.1 item 3).

Two other rows read worse on shared threads than with one kernel thread. They are already owed cut rounds, so they are not asked here.
- PERF-11's follower delivers 636,840 a core-second, against 923,590.
- P4's plain case reads 0.739 ms against 0.197, so the bar of 0.3 ms that one kernel thread holds is now missed.

## A (recommended): one cut round at the split, then read again

Cut the extra work that shared threads add: a client frame's fixed costs paid by each thread, and the member frames handled twice. The aim is the plan's own bounds: the busiest thread at most 60 % of one thread's work a write, and the sum at most 1.3 times. Each cut is kept only by the kept rule (spec/SHELL.md 5.5). The journal is looked at beside it: why its flushes slowed, and its share of the window. Then PERF-09 is read again on the laptop, in a sitting of about 3 hours. If it still misses, the cause and the change it needs come back to you.

The case for it: the extra work is a defect in the shape against its own plan, and it likely costs PERF-11 and P4 too, so it is worth cutting either way. It is the step that learns whether shared threads can reach the bar.

The case against: at the plan's bounds the busiest thread would do about 2.3 µs a write, which carries about 390,000 a second at 90 %. That is still under 500,000, and the journal may bind first. So A alone likely does not reach the bar. It costs a step and a sitting before PERF-11's and P4's rounds.

## B: accept the miss for slice 1, and go on to the owed rounds

Slice 1 ends with PERF-09 at 313,302, 63 % of the bar. The cut rounds go in the order owed: PERF-11, then P4's batch line. PERF-09 is read again after them.

The case for it: no step waits on a bar that one cut round likely cannot reach. PERF-11's and P4's rounds may cut the same extra work.

The case against: a bar is missed at a slice's end, and the later slices add work to the same threads. The split's extra work stays until a round happens to cut it.

## Answer

2026-12-24: A, recorded as V5-79 (docs/DECISIONS.md).

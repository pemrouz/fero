# Question 22. One server's write speed: the server's shape

**Answered 2026-12-21 (see the end); open from 2026-12-21.** Two questions, yours under V5-40 (a speed bar and the direction of the build). [Card 0020](0020-laptop-speed.md)'s answer (V5-63) said: find where one server's time goes under PERF-09, try one round of cuts, read it again on the laptop, and if it still misses, bring the cause and the change it needs to you. This is that card. Its numbers are the laptop's third sitting ([perf/laptop/results/2026-12-21](../../perf/laptop/results/2026-12-21/)), with the clock right at every check, and [spec/SHELL.md](../SHELL.md) 5.5 ("PERF-09's look", on the cloud box and on the laptop) and 7.3 item 20.

1. **The shape.** One thread does all of a server's core work, and that thread is full. How should the build go on?
2. **One dial.** One link thread read faster than two on every valid run, but the dial's rule kept two. Read it again?

When it is due, and what waits: question 1 is due now. BUILD 3.4's kill line still stands, so slice 2's code and slice 4's slice-1 steps wait on it (V5-63). Their pages and models go on. Question 2 waits for the next laptop sitting.

Silence is never a yes.

## What the laptop read

- PERF-09, writes a second in one server process, against 500,000: 243,859 (plain, middle of three) and 266,496 (with the meter). The second sitting read 269,992.
- The kernel thread is the one thread that does the route, the judge, Raft, the apply, the walk for watchers, the answers and the tape for every group in the process. It had work for 99.0 %, 89.9 % and 99.0 % of the window, and waited for a processor under 1 % of it. In the 89.9 % run the disk was at its slow speed. Nothing else in the leader came near 90 %; the busiest, the link threads, reached 34 %.
- Each write costs that thread 3.6 to 3.9 µs, so a whole core carries about 270,000 a second. The cloud box read the same cost and the same split.
- The cuts: the look added up the most every known cut could take, without changing which thread does what: its own (about 9 %), the kernel's owed round on the judge and the apply (12.9 %), the walk for watchers reading the leader's own batches again (10.6 %), and the route's second read of each ask, which V5-61 left unbuilt (10.9 %). Together they would make the thread at most 43.5 % lighter, where 46 % is needed. So the round built no cut. This rests on the cloud box's split of the work, and the laptop's split matched it.
- The followers' kernel threads were 60 to 69 % busy, so they would bind next.

Also confirmed: a watch of a million rows now works. 55 pictures went whole and none were cut, with the kernel step's p99 at 0.394 ms. Before the fix, none went whole, 2,001 were cut, and the step took 10 ms or more.

## Question 1. The shape

### A (recommended): a kernel thread for each group, built next

Each group of a process gets its own kernel thread with its own Node and its own tape. The link threads hand each ask to its group's thread. The journal takes rows from each. PERF-09's resource has two groups, so up to twice the writes: about 540,000 on the laptop at best, if nothing else binds first. It is built as a step of its own before slice 2's and slice 4's code, then PERF-09 is read again on the laptop.

The case for it: it is the one change that reaches the bar on the measured split. It costs least now, before slice 2 adds more code to the same thread.

The case against: several thousand lines across `io`, the kernel, the simulator and the test world, about the size of the step that put Raft into the kernel *(a guess)*. What spans groups today needs a home or a hand-off: a session and its lapse, a call's nested calls, a watch of a whole resource, the line's calls and health. Each thread needs a tape and a replay, and the recorder's pages change. Slice 2's page names the parts that would need another look ([HEAL](../HEAL.md) 7.1, item 7). Slices 2 and 4 start code later.

### B: build it beside slice 2

The same change, but slice 2's and slice 4's code start now, beside it.

The case for it: no wait.

The case against: slice 2 changes the same thread's code (Node and Raft). Two lanes reshaping one part at once means hard merges and likely rework of slice 2's first steps. BUILD 3.4's stop is set aside until the change lands.

### C: keep one thread, cut what can be cut, and your word on the bar

Build what is short of the full change: the walk for watchers moved to a thread of its own (20.8 % of the kernel thread's work), the kernel's owed round on the judge and the apply (at most 12.9 %), and the route's second read of each ask (at most 10.9 %, which takes back V5-61's answer on it). On the measured split that reaches at most about 490,000, and likely less. So PERF-09's bar needs your word: a lower number, or the bar read for a machine running more than one process.

The case for it: much less code, and each server keeps one Node and one tape, which keeps replay as it is.

The case against: a bar moves. The headroom left for later slices' work on that thread is near zero.

## Question 2. One link thread against two

**What it is.** The shell's dials were read on the laptop by a rule fixed before the runs. On every valid run, one link thread read above two: PERF-09 298,867 to 303,680 against 263,138 to 269,948, and PERF-11 1.19 to 1.30 million deliveries a core-second against about 746,000. But two of PERF-11's runs were void (the writer fell under 19,000 a second, not yet looked into), and the rule needs every run, so it kept two.

### A (recommended): read it again in the next laptop sitting

Look into the void runs first, then run the dial again under the same rule. If one thread passes, it becomes the default.

The case against: about an hour of the laptop.

### B: keep two

The case against: a likely gain of about 13 % on PERF-09 and 60 to 70 % on PERF-11 is left unread.

## How to answer

"Yes to both" takes A on each. Or answer either question in words.

## Answer

2026-12-21: A on both questions, recorded as V5-67 (docs/DECISIONS.md).

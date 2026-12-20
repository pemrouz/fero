# Question 20. Slice 1's speed, read on the laptop

**Answered 2026-12-20 (see the end); open from 2026-12-20.** Four questions, yours under V5-40 (speed bars, and what users can do). The numbers are the laptop's second sitting ([perf/laptop/results/2026-12-20](../../perf/laptop/results/2026-12-20/README.md)), with the clock right at every reading. No cloud number is judged here. [Card 0019](0019-slice1-end.md) asked slice 1's other questions and is answered (V5-60, V5-61).

1. **The kill line.** PERF-09, writes a second in one server process, reads about half its bar. BUILD 3.4 made that a stop: no later slice starts until you decide.
2. **The other bars the laptop missed.** Six more rows.
3. **A large resource cannot be watched whole.** A bug the sitting found.
4. **Six small points**, each with one recommended answer.

When it is due, and what waits:
- Question 1 is due now. Slice 2's code and slice 4's slice-1 steps wait on it (HEAL 6, V5-66). Their pages go on.
- Questions 2 to 4 are due before slice 1 is closed. Until then the code stays as built.

Silence is never a yes.

## What passed

PERF-08, a write's time inside the leader with one write in flight: p99 2.822 ms against its bar of 9.471 ms (the disk's floor C, 8.971 ms, plus 0.5 ms). No lock and no wait held in all 36 runs. PK4 and PK5 hold. The time to change passes (16.5 s projected against 30 s). P4 on its own, with no server, passes both its lines.

## Question 1. The kill line: PERF-09

**What it is.** PERF-09 is the most writes a second one server process commits, with 64 clients keeping 16,384 writes in flight. The bar is 500,000. The laptop read 269,992 (runs 268,032 to 271,366). BUILD 3.4 set this, with PERF-08, as slice 1's kill line: a result fixed before the build that stops later slices until you choose a way on.

**What we know.** One client alone, with 4,096 in flight, gets the same 265,504. So the limit is inside the server process, not in the clients or their number. The kernel thread never blocked (0 blocks). The run used `bare`, a server with no JavaScript, so the full path would read lower, not higher. Where the time goes inside the process is not measured yet. Redis on the same laptop, for scale: one server with no copies, about 326,000 sets a second with its log flushed before each answer (`aof`, 16 in flight a client), about 584,000 without the log.

### A (recommended): find the cause, one round of cuts, then read it again

Measure where server 1's time goes under PERF-09 (each thread's share of a core, and a profile of the busiest one), with the frame written before the run. Then one round of cuts at that cause, each kept only by the kept rule (kernel DESIGN 5.6). Then PERF-09 again on the laptop, about 30 minutes. If it still misses, it comes back to you with the cause, the design change it needs, and its cost. Slices 2 and 4 stay on paper until then.

The case for it: the bar is read again before new code is built on the path. If the cause needs a change to the server's shape (for example, more than one thread doing the kernel's work in a process), it costs least now.

The case against: slice 2's and slice 4's code wait, about two to four days of build *(a guess)* and one short sitting.

### B: start the later slices now, owe PERF-09

Slices 2 and 4 start code now, as V5-66 framed, and A's look and cuts run beside them. PERF-09 is owed by a named point, for example the first release.

The case for it: no wait.

The case against: it sets aside a stop BUILD put there for this case. If the cause is the server's shape, the change lands under two lanes' new code and costs more.

### C: read the per-process half as a target, not a stop

REQUIREMENTS calls PERF-09 a SHOULD. Record the miss and drop the stop.

The case for it: cheapest.

The case against: it gives up the number one server's capacity is planned on, and the one users compare with Redis, NATS, etcd and Kafka.

## Question 2. The other bars the laptop missed

Each is a bar you set. None stops a slice. Several may share PERF-09's cause, so the recommended order puts them after question 1's look.

| Bar | Laptop | Bar's number | Recommended |
|---|---|---|---|
| PERF-11, deliveries a core-second at a follower | 746,288 | 3,000,000 | Owed. A cut round after question 1's look. Four link threads gave about 14 % more on the cloud box *(provisional)* |
| P4's batch line in the real server (card 0018's question 1: the hop, judged here), p99 with the wake: plain, 10 % calls, a running sum | 0.329, 1.395, 1.325 ms | 0.3 ms | Owed. A cut round on the hop after PERF-11's |
| PK1 and PK2, the kernel's write step against the best probe (owed by now, V5-47, V5-48) | PK1 2.49, 2.83, 3.32; PK2 2.94, 3.23, 3.57 | 1.8 | Owed by the first release, with question 1's cuts |
| PK3 and PK6, as built | 2.801 and 1.390 | 2.437 and 1.268 | Owed with PK1 |
| E-62, a version's text | 45.5 ns at epoch 0; up to 61.4 ns at a raised epoch | 50 ns | A small cut round now (the builder's). The 16-bit epoch split stays |
| TEST-01, 200 seeds of the test world, and a seed's p99 | 11.8 s and 93.7 ms | 1 s and 5 ms | Owed. A cut round on the world when its time slows the build. It is the test world's speed, not a user's |

### A (recommended): the table's answers

Slice 1 closes with each row owed by the point named, in that order.

The case against: six bars stay unmet past slice 1.

### B: slice 1 stays open until each row is met

The case against: much longer; the rows' causes are not known yet.

### C: your own word on any row, in words

For example, a bar moved, or a row dropped.

## Question 3. A large resource cannot be watched whole

**What it is.** A client that watches a whole resource first gets a picture of every row, then each change. The server builds a group's whole picture in one step into the link's queue, which holds at most 8 MiB. At a million rows the picture is larger, so the link is cut every time (2,001 times in a minute) and the watch never starts. The same walk holds the kernel thread 10 ms or more each time. The size, not the write rate, decides it: at 100,000 rows every picture was whole. This was known on paper since 2026-12-07 (STATUS); the laptop measured it.

### A (recommended): build the picture across steps, as the link takes bytes

Node keeps its place in the rows and walks the next part only when the link has room. Any size can be watched, and no step holds the thread long.

The case against: a few days of build in `flow` and Node, with its rows and the world's runs. No byte changes.

### B: a larger cap

The case for it: one number.

The case against: it only moves the size where watching breaks, and a bigger walk holds the kernel thread longer.

### C: leave it to slice 4's pacing (`CREDIT`)

The case against: until then the docs must say a whole resource can be watched only up to about 8 MiB of rows a group, about 120,000 rows of 100-byte values *(a guess from the cap)*.

## Question 4. Six small points

| Point | Recommended | Cost |
|---|---|---|
| RT1, the recorder's cost on a write (RECORDER 7.3 item 1). The laptop's reading is lost in the disk's two speeds (on less off: -0.2 ms at p50) | No bar of its own: PERF-08 is judged with the recorder on, and RT1 stays recorded | The recorder's cost has no number of its own to hold it |
| The version's text split (kernel 7.3 item 1): 16 bits of epoch, 47 of sequence | Keep it (E-62 passes at epoch 0) | A change moves a text users read |
| The keyed hash with link-time optimisation (kernel 7.2): 47 to 63 ns more a record on the cloud box, where its counts bear about 7 | Keep the guard; read its cost again in question 1's look | If the look shows it, a cut later |
| CP1's batch half (SHELL 7.3): about eleven heap calls a batch against one | Keep the bar and the scan, and list each call with its reason | The bar stays unmet and listed |
| `batch-checksum.1`'s text (kernel 7.3 item 5) | No change, unless question 1's look finds the checksum on the kernel thread is the cause | None now |
| A client that only watches (`connect()`) exits when its link drops, since nothing it waits on holds the process (SHELL 7.2, found 2026-12-20) | An open `connect()` holds the process until `close()`, as an open socket does | A script that forgets `close()` never exits, as already happens while its link is up |

The disk's two speeds need no answer. Under steady flushing the laptop's disk slows to about a third within a minute and comes back after a rest. PERF-08 passed at the fast speed. At the slow speed its bar would be about 11 ms, and the slow runs read 9.0 and 9.6 ms, so it passes either way.

## How to answer

"Yes to all" takes A on questions 1 to 3 and the table's answers on question 4. Or answer any question in words.

## Answer

2026-12-20: the recommended option on each question, recorded as V5-63 (docs/DECISIONS.md).

# A thread a group, or shared threads: the results

**Finished; this page and [FRAME.md](FRAME.md) are its record.** The bench and its readings left the tree: they are in git [at 06104b4d](https://github.com/pemrouz/fero/tree/06104b4d/perf/threads).

Read on 2026-12-22 by [FRAME.md](FRAME.md), whose rows and rule were fixed before the first timed run. Cloud box, 4 processors, provisional (V5-41). `group` and the control `one` ran at 2eaba9ed, `shared` at dde97488 with its own default, 3 threads that hold groups. Five rounds in turns. Readings are the middle of five runs, with the lowest and the highest in brackets.

The readings are in [results/2026-12-22](https://github.com/pemrouz/fero/tree/06104b4d/perf/threads/results/2026-12-22): `python3 judge.py results/2026-12-22` prints each row and the rule again. One line of each pin's output, which named a folder of the box, is shortened. `side/` holds what was read once and never judged, `check2/` the choice of `group`'s build (no real difference, so the plan's own).

## In short

- **The rule gives no winner.** The heavy rows split, one each. Counting every row, `shared` has 5 and `group` has 4, and the rule asks for a lead of two. So by the rule the plan in force, `group`, stays.
- **The judge would choose `shared`**, against the rule's default. The reasons are under "The judge's own view". The choice is the owner's.
- **With one busy resource the two are alike.** The difference is what happens with many resources (`shared` is better) and when something on the same thread is slow or stuck (`group` is better).

## Every row

| # | Question | `group` | `shared` | `one`, the control | Counts for |
|---|---|---|---|---|---|
| 1, heavy | One busy resource, writes a second (three servers and the clients on one box) | 2 good runs: 133,440 and 139,637 | 1 good run: 149,902 | 179,763 (170,931 to 187,756) | not read |
| 2, heavy | One busy resource, p99: one write in flight | 2.58 ms (2.10 to 2.63) | 2.42 ms (2.14 to 2.83) | 2.46 ms (2.10 to 2.73) | neither |
| | the same at 50,000 a second | 135 ms (112 to 151) | 115 ms (100 to 157) | 227 ms (145 to 256) | |
| 3 | A small quiet project, processor | 13.2 % (12.6 to 14.1) | 7.4 % (6.9 to 7.7) | 2.9 % (2.8 to 3.0) | **`shared`** |
| 4, heavy | 2,000 groups at all | failed, 5 of 5 | opened in 1.05 s, 0 of 5 failed | opened in 1.5 s | **`shared`, heavy** |
| 5 | 2,000 quiet groups, processor | not reached | 14.4 % (13.0 to 15.3) | 32.5 % (29.0 to 35.3) | not read |
| 6 | Memory an idle resource | not reached | 520 MB for 1,000 | 497 MB for 1,000 | not read |
| 7 | One busy among 500 quiet groups, p99 | 4.46 ms (3.80 to 9.96) | 2.82 ms (2.56 to 3.21) | 2.49 ms (1.97 to 3.34) | **`shared`** |
| | the same flat out, thousand writes a second | 318 (307 to 343) | 573 (516 to 625) | 342 (282 to 382) | |
| 8 | 4 busy resources, thousand writes a second in all | 664 (618 to 741) | 697 (650 to 711) | 393 (350 to 505) | **`shared`** |
| | 16 busy | 438 (392 to 477) | 572 (530 to 633) | 324 (309 to 427) | |
| 9 | The slowest of 4 busy, p99 | 9.96 ms (8.91 to 20.4) | 7.73 ms (5.64 to 13.4) | 5.77 ms (4.33 to 9.96) | **`shared`** |
| | the slowest of 16 busy | 277 ms (252 to 470) | 14.9 ms (12.6 to 18.4) | 193 ms (117 to 256) | |
| 10 | Two busy that meet on both threads, thousand writes a second in all | 668 (649 to 775) | 640 (619 to 658) | 394 (342 to 422) | neither |
| 11, heavy | A light one beside a neighbour at half load, p99 | 4.59 ms (4.00 to 11.3) | 5.77 ms (4.33 to 23.1) | 4.00 ms (2.82 to 51.4) | **`group`, heavy** |
| | beside one flat out | 113 ms (86 to 155) | 101 ms (90 to 193) | 69 ms (57 to 84) | |
| | beside a picture of a million rows | 4.13 ms (3.67 to 4.72) | 5.11 ms (4.46 to 5.37) | 4.33 ms (4.00 to 6.29) | |
| | beside a restore of a million rows | 4.46 ms (3.34 to 11.3) | **45.1 ms** (27.3 to 53.5) | 1,480 ms (1,240 to 2,110) | |
| 12 | One thread held still for 2 s: resources stopped, of 16 | 1 | 8 | 16 | **`group`** |
| | for 30 s: stopped, and the longest | 16; 26.8 s | 16; 27.3 s | 16; 1.03 s | |
| 13 | A restart with 500 groups, three servers on the box | void, 5 of 5 rounds | all back 0.51 s after the start | all back after 1.04 s | not read |
| 14 | Code and risk | | about 510 lines and three mechanisms more | | **`group`** |
| 15 | Healing and hosting | 3 later steps | 4 later steps | | **`group`** |

Counted: `shared` 3, 4, 7, 8, 9; `group` 11, 12, 14, 15. One row fewer for `group`, or one more for `shared`, and the rule would name `shared`.

**Rows 14 and 15 are read by hand**, and they decide between "no winner" and `shared`. Their lists were drafted before the first timed run, and nothing was added to either side after it.

## Row 14: code and risk

Only `shared` needs these (lines of code added in `crates/flow`, `crates/kernel` and `crates/io`, with no tests, comments or test tools; about 510 added and 140 taken out):

1. The placer: which thread a group runs on (`crates/kernel/src/hub/seats.rs`), a thread that holds groups of several resources, and its hub.
2. Raft ticks that go in turns, so hundreds of copies do not tick in one step.
3. A restore's pieces that share the thread's time with the other groups' work.

A step's end that looks only at the groups it touched is in that count too. A seal in `flow` that looks only at subscriptions with something to send helps both, so it is not. The hub's `Line` and the kernel fixes that came with the test world are for both.

- Bugs: each version's reviews found some, all mended before the runs. No bug is open in one and not in the other. (`group`'s slow opens are a cost its page names, and row 4 counts them.)
- Our own nine planted mistakes: four in parts only `shared` has, all caught by its tests. Five in parts both have, none caught by either's tests. So neither gains, and both have five missing rows (below).
- The simulated test world runs both.

## Row 15: later steps with new work or a new decision

`group`:
1. Quiet groups (HEAL 2.9): a quiet group's thread must park, and a member's ping must stop waking every thread. Today a `PING` goes to every kernel thread. The floor program, 2,000 parked threads woken by two members' pings every 100 ms and doing nothing else, read 66 % of a processor. PERF-12 allows 1 %.
2. Many groups in one process (HEAL 7.3 item 17): an owner decision, still open. `shared` closes it.
3. Many projects in one process (hosting): the threads are those of every project's groups together.

`shared`:
1. Slots that move (slice 3): several groups of one resource on one thread, and a new form of the row number.
2. Snapshots, installs and repair (HEAL 2.10, 2.12): their pieces must take turns with the other groups' work, as a restore's do.
3. Whether a group may ever move to another thread: a decision.
4. Many projects in one process: one project's load on another's thread, a decision.

## The judge's own view

`shared`, for three reasons.

1. *It meets a requirement that `group` misses.* SC-10 asks for 2,000 groups in a process. `group` could not open them in 120 s in any of ten tries, or in two more of a later build. The cause is known: each idle thread's tick costs about 0.33 % of a processor, so 2,000 want more than the box has. Quiet groups (slice 2) would take most of that away, but only for groups that are quiet, and only once item 1 of row 15 is built.
2. *It is the better one with many busy resources*, where quiet groups do not help: at 16 busy, 30 % more writes and a worst p99 of 15 ms against 277 ms.
3. *What it loses is smaller.* A light resource's p99 went from 4.5 to 45 ms while a neighbour of a million rows was restored, some 2.5 s; and a thread held still for 2 s stopped 8 resources of 16, not 1.

The rule counts rows and does not weigh them, beyond "heavy". Rows 5, 6 and 13 could not be read because `group` did not get as far as the reading, so they count for nobody; that is what the frame says, and it is kept.

A mix, built by nobody: shared threads, with a thread of its own for a resource that is very busy or being restored. It may give back most of rows 11 and 12. No number is claimed for it.

## What the laptop could change

- *Rows 7 to 11* need free processors to spread over, and the laptop has 12. Row 11's restore is the one to watch, since it is heavy.
- *Rows 1 and 2* hold the project's speed bars. With one busy resource both versions run the same two threads, so no difference between them is expected. Row 1 is void here for late wakes on a box with too few processors: `group`'s nine runs read 133,440 to 164,645 and `shared`'s ten 126,934 to 159,801.
- *Rows 3, 4 and 12 to 15* are settled here, by the frame.

## Read once, never judged

- *Row 5's floor*: 2,000 parked threads woken for two members' pings, 66 % of a processor at a ping every 100 ms and 7.0 % at one a second.
- *Quiet groups on the way to row 4* (one server, idle for 60 s; processor, memory):

| groups | `group` | `shared` | `one` |
|---|---|---|---|
| 8 | 6.7 %, 12 MB | 4.2 %, 9.5 MB | 2.1 %, 7.8 MB |
| 100 | 30 %, 82 MB | 4.6 %, 34 MB | 3.5 %, 30 MB |
| 500 | 141 %, 368 MB | 6.8 %, 138 MB | 9.5 %, 129 MB |

- *`shared` with 2 and with 4 threads*, one round each: 16 busy resources 452 and 607 thousand writes a second (572 with 3), the slowest one's p99 21 and 10 ms (14.9), 2,000 idle groups 14.4 and 15.6 % of a processor (14.4). Rows 10 and 11 say nothing there, since their names were picked to share threads out of 3.
- *64 busy resources*: `group` 219, `shared` 384, `one` 328 thousand writes a second.
- *`group` as `shared`'s own build runs it*, which has the later kernel fixes (the front alone pings): 9.7 % of a processor on row 3, and row 4 failed the same way in two tries. So row 4 does not hang on which commit was timed.
- *Row 13* has three servers on one box of 4 processors, so 1,500 kernel threads. On a machine each, a server would have 500. The void says as much about the box as about `group`.

## Found on the way, for whichever is chosen

1. **A core thread stuck for long stops every resource**, in both versions: at 30 s all 16 stopped for some 27 s. With one kernel thread the clients were served again within about 1 s. A link thread waits until every named inbox took its frame, so it waits on the stuck one, while the server's other threads go on and keep the lead of their groups *(reasoned from the code and SHELL 2.15, not traced)*.
2. **Pings wake every kernel thread** (row 15, `group`'s item 1).
3. **Five planted mistakes no test catches**: a full inbox that loses its order; a close that leaves the tables before its hand-off; the bytes sent told to the front thread alone; a take recorded with no threads; a late thread not handed the last ping.

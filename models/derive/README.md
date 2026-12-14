# The deriver's model

The model the deriver's page owes ([server/derive/DESIGN.md](../../server/derive/DESIGN.md) 5.5, its picks). No product code. It has the shape of [models/client](../client/README.md): a TLA+ model, [Derive.tla](Derive.tla), one `.cfg` per bound, `run.sh`, planted mistakes in `mutants.txt`, results in `results/`.

Each claim below is marked: *(checked)* by the model checker on every reachable state of the stated bound, *(measured)* a time or a state count from a run here, or *(reasoned)* argued and not run.

**In short** *(checked, measured 2026-12-14)*: the design holds once one change is made, and the model found that change. On every exhaustive bound each safety property, ENDS and DONE hold, on `d-twice` and `d-lag-two` over 6,541,920 states; the four seeded runs find no fault; each reach goal is reached; each of the five variants that must break does; and 28 of 29 planted mistakes are caught, the one missed being the design's own read. The change: before a life stops `expired`, it must read the marks from copies that have caught up with their leaders' commit points. Read from a copy that lags, as the page had it, a life can stop for good where it could go on (the finding below).

## What it holds

A deriver reads one source slot's records 1 to `R` and writes outputs to two slots, P in group `b0` and Q in `b1`; its home slot H is in `b0`, and `#groups` is a group `gc`. Each output is a number on the reader's stream at its slot, `q × K + w` for record `q`'s `w`-th write there, and a bare mark is `q × K + (K − 1)`, "all of record `q`" (`w` 255 in the bytes; `K` is 4 here). One or two processes run under the one name, on one stream, each with lives. This is P5's [OneNumberDerived.tla](../../probes/p5/OneNumberDerived.tla) grown by the page's 2.1 to 2.7:

- **A life's start** (2.4): the marks, read from the process's own copies of `b0` and `b1`; the home row written to `#groups` and its commit awaited; the barrier, until its own `#groups` copy has applied the home row; J read from that copy, the home slot always in it; the cursor `r − 1`, `r` the lowest mark over J divided by `K`, or 0.
- **Records** in order, `fn` in one step. A write to a slot not in J waits for its join, a plain write to `#groups`, committed; then a bare mark for `r − 1` goes to that slot, then the write. The next record starts once the record's joins are answered. After a record, a bare mark may go to each joined slot it did not write (2.5). Each slot's numbers are chained in the life: the number before is the life's last number sent there, 0 at its first.
- **The leader** of a slot takes a copy by P5's rule, reading its log to the end: above the high mark, with its number before at or below it. A write whose condition on the row is false is logged as a refusal, on its first send too (2.6). A copy at or below the high mark is answered once the high mark's entry has committed: the kept answer when an entry has its number, else `skipped`. A copy whose number before is past the high mark is not taken (a gap). The issuer learns a take when its entry commits.
- **Copies and failures**: a write, join or home row is sent again while it has no answer, up to `C` copies; one not taken with its copies spent and none in flight ends the life (`derive-loop.9`), as a crash of the process may at any time; a new life starts while lives are left.
- **Groups**: a log, a commit point and an uncommitted tail that a leader change may drop in part and bring back, as P5's.
- **The cut** (2.7): the floor rises; a life whose next record is below it reads the marks and J again; if the new cursor is at or past the floor less one it starts a new life (`derive-loop.7`), else it stops `expired` for good (`.8`).

Lines marked `\* @rule <name>` hold the design's rules; `mutate.py` plants its mistakes on them.

### Reductions

Each is said where the model makes it *(reasoned)*:

1. A number is sent in the step that makes it, chained, all of a record's at once; a write not sent before a crash is the same as a copy lost.
2. A bare mark pass to every idle joined slot is one step.
3. One life's copies to one slot arrive in number order: one ordered link to each leader.
4. In a group whose leader cannot change in the bound, an entry commits as it is appended.
5. A copy is sent again only while its number has no entry in the leader's log.
6. Where the bound has no lag (`Lag` off), the marks are read at the commit point: a copy that lags gives lower marks, which only move the cursor back, so LOST, HANDLED, ANSWER, ONCE and STAND hold all the same. NOSTOP does not, so the bounds `d-lag` and `d-lag-two` read the marks from copies that lag. A lagging copy's applied point is taken at the read, anywhere from the process's last read (0 after a crash) to the commit point, and kept.
7. `#groups` is read at any point of the process's copy from its home row to the commit point (the barrier), so its catching up adds no steps.

## The properties, fixed before the first run

| Name | What it says (the page's 5.5, pick 7) |
|---|---|
| `Once` | no number is committed twice at a slot |
| `Stand` | no output is both taken and refused |
| `Lost` | no life computes a cursor past a record with an output neither taken nor refused in a committed entry |
| `Handled` | no write (a bare mark may) is told `skipped`, the answer of a number with no entry |
| `Answer` | a repeat's kept answer is a committed entry |
| `NoStop` | where cuts go at most to the committed restart point, no process stops `expired` |
| `Ends` | *(added after a probe's run, below)* a process starts at most `Lives + 1 + R + 2` lives: its lives, one more in calm, a jump for each cut and one for each slot J may gain. A loop of lives that never ends breaks it, where TLC would otherwise run without end |
| DONE | TLC's deadlock check. A switch to calm may come in any state; after it nothing is lost, no group or process crashes and nothing is cut, and each process may start one more life. A calm state with no step left must have each output taken or refused, or, where cuts go anywhere, every process stopped |

**Reach checks.** Each says "the goal is never reached", and TLC must find it violated, so a model that does nothing cannot pass: `reach-jump` (a life jumps after `expired`), `reach-stop` (a life stops `expired`, cuts anywhere), `reach-fail` (a life ends with its copies spent), `reach-drop` (a leader change drops a taken write), `reach-both` (both processes run records at once), `reach-goal` (every output is done).

**Variants that must break**, each on a bound named before its run (pick 8, and the finding below): `v-joins-first`, J read before the marks (on `d-twice`); `v-no-barrier`, J read with no barrier (E-61's `marks-marked`, on `d-bare`); `v-cursor-r`, the cursor at `r` (E-61's K09, on `d-two`); `v-refuse-unlogged`, a first send's refusal not logged (on `d-refuse`); `v-lag-stale`, at `expired` the marks read again from a copy that may lag (on `d-lag`).

## Results

Run at one commit on a 4-core cloud box, four workers, `./run.sh`, which ends `ok derive model` *(measured)*. A seeded run is TLC's random simulation: it checks each property on every state of its traces, and says nothing of the states it did not draw; a sample run of `w-derive` with the goal's reach check found the goal in its first traces. Each bound's `.cfg` names its constants; the table says what is in each world.

| Bound | The world | Result | Distinct states | Depth | Time |
|---|---|---|---|---|---|
| `d-short` | one process, records 1 (P, Q) and 2 (P), one crash of the process | pass | 680,328 | 38 | 53 s |
| `d-two` | two writes to P in record 1 | pass | 1,067,004 | 40 | 84 s |
| `d-bare` | record 1 writes P, record 2 Q: a join, its bare mark, idle slots | pass | 309,196 | 39 | 21 s |
| `d-refuse` | record 2's write has a condition on the row, which flips once | pass | 853,294 | 40 | 50 s |
| `d-tail` | a leader change in `b0` (P and H); one copy a write | pass | 1,816,284 | 41 | 106 s |
| `d-drop` | one copy lost | pass | 573,184 | 40 | 38 s |
| `d-cut` | cuts anywhere, so a life may stop (NOSTOP not judged) | pass | 686,846 | 40 | 41 s |
| `d-tail-gc` | a leader change in `#groups`; one copy each | pass | 4,424 | 37 | 2 s |
| `d-twice` | two processes, one life each, each starting when it will | pass | 6,541,920 | 37 | 543 s |
| `d-lag` | `d-short`, the marks read from copies that lag | pass | 680,328 | 38 | 50 s |
| `d-lag-two` | `d-twice`, the marks read from copies that lag | pass | 6,541,920 | 37 | 521 s |
| `d-tail-gc3` | `d-tail-gc` with three records and a crash of the process | no fault, seed 4 | 2,542,498 checked, 20,000 traces | 120 | 151 s |
| `d-twice-tail` | two processes, a leader change in `b0`, one copy a write | no fault, seed 3 | 3,119,523 checked, 20,000 traces | 120 | 169 s |
| `w-derive` | two processes, three records, two leader changes anywhere, a loss, a flip, copies that lag | no fault, seed 1 | 3,457,976 checked, 20,000 traces | 120 | 289 s |
| `w-derive-cut` | `w-derive` with cuts anywhere | no fault, seed 2 | 2,972,929 checked, 20,000 traces | 120 | 174 s |

`d-tail-gc3` and `d-twice-tail` are bounds whose exhaustive search did not end in an hour here: before it was stopped, `d-tail-gc3`'s had passed 19,979,459 states to depth 40 in 23 minutes, and `d-twice-tail`'s 11,804,615 states in 11 minutes, each with no fault. Their record is a seeded run, as `w-derive`'s is; `mutate.py` still searches `d-tail-gc3` exhaustively, which ends at the first fault a mistake makes.

`d-lag` reaches exactly as many states as `d-short`, and `d-lag-two` as `d-twice` *(measured)*, though a life's start does read from a copy that lags there (a planted check fails on it). The reason *(reasoned)*: a read from a copy that lags at a life's start is the same as a read at the commit point made earlier, with the steps between run after it. So the lag matters only at the read before a stop, which is the finding below, and reduction 6 holds for the start.

| Check | Want | Got | Steps to it |
|---|---|---|---|
| `reach-jump` | reached | reached | 25 |
| `reach-stop` | reached | reached | 8 |
| `reach-fail` | reached | reached | 12 |
| `reach-drop` | reached | reached | 12 |
| `reach-both` | reached | reached | 11 |
| `reach-goal` | reached | reached | 16 |
| `v-joins-first` | breaks | `Lost` fails | 19 |
| `v-no-barrier` | breaks | `Lost` fails | 20 |
| `v-cursor-r` | breaks | `Lost` fails | 21 |
| `v-refuse-unlogged` | breaks | `Stand` fails | 24 |
| `v-lag-stale` | breaks | `NoStop` fails | 25 |

## The finding: a copy that lags can stop a life for good

The page's 7.2 item 2 held that a stop read from a copy that lags is "safe, if perhaps needless". The model shows the needless stop, and that it is for good *(checked: `v-lag-stale`, 25 steps)*. A process runs records 1 and 2 to the end, and crashes. The log is cut to its committed restart point. The process comes back with its copy of `b0` behind, reads the old marks there, and its next record is below the floor: `expired`. It reads the marks again from the same copy, still behind, and stops for good, where the committed marks would have let it jump. So the page's 2.7 now has the read before a stop wait until each target group's copy has applied the commit point its leader gives when asked (a read index), and the model's `Catch` is that wait. The builder's call, since it only makes NOSTOP hold; how the main thread asks a leader for its commit point is owed (the page's 7.2 item 2; STATUS, Open bugs).

## What the bounds were changed for, before their results

The bounds were committed before any of them ran (a05c32c4). Three runs then did not end in their time, and were cut down before they gave a result, each change below written before the bound's next run:

- `d-tail`, a leader change in any group, passed 19 million states and grew. Leader changes now come only in the groups a bound names (`Crashy`): `d-tail` in `b0`, which holds P and H, and a new bound, `d-tail-gc`, in `#groups`. Both now keep one copy a write and no crash of the process, so a write a leader change drops ends the life, and the next life reads the marks.
- `d-twice`, two processes with a crash of the process, passed 8 million states and grew. Its processes no longer crash; each starts when it will, so one reads the marks and J while the other runs.
- `d-lag` and `d-lag-two` are new, with the finding above; so is `v-lag-stale`.
- `d-tail-gc3` is new after the planted mistakes' first run (below); its exhaustive search, and `d-twice-tail`'s, did not end in an hour, so both are run as seeded runs (Results).
- `w-derive` and `w-derive-cut` take two leader changes in any group and copies that lag, before their first run.

## Planted mistakes

[results/mutants.md](results/mutants.md): **28 of 29 caught (96 %)**, against V5-46's bar of 85 %, and the two probes not caught *(checked)*. Each mistake is a one-line change on a marked line (`mutants.txt`), run on the exhaustive bounds but the two largest, quickest first, until one catches it. Every property and DONE catch at least one. Three of the first list's runs changed the list or the model, each written before the run that judged it:

- **m10**, J read one entry before the home row, was not caught: that read leaves out the home row alone, which holds no join, so it is the design's read. It stays in the count, not caught. **m28**, two entries before, is what it meant, and is caught.
- **m13**, a slot's writes sent once its join is appended, before it commits, was not caught on the first bounds: with two records a cursor never passes the record that joined. **d-tail-gc3**, written after, has three records and catches it.
- **x01**, written as a harmless probe (no marks read at a life's start), ran without end: the life a jump starts reads no marks either, so it expires again, for ever. The model had no check that sees a loop of lives, so **ENDS** was added, and x01 is now **m29**, caught by it.

Of the two probes, x03 (J read at the commit point) is not caught on any bound; x02 (bare marks to the slots a record wrote too) is not caught on the two bounds it ended on, and `d-drop` did not end in 30 minutes with it. The first list's mistakes ran before ENDS and `d-tail-gc3` were added; adding a check cannot let a caught mistake through.

## Not covered

- **A join after a cut** (the page's 7.2 item 5). No world here joins a new slot after record 1's, so no bound has a join commit after a cut raised past it; the page says such a join can stop a life, safe and rare.
- **More than three records, three processes, a second source slot**: not in these bounds *(reasoned: each rule here acts on one record, one slot and one other process at a time)*.
- **`K` is 4**, not 256: a record has at most three writes to one slot. The 256th write's case is the page's 7.2 item 6.
- **Mutants on the two largest bounds**: `mutate.py` runs every exhaustive bound but `d-lag-two` and `d-twice-tail`.

## Running it

`TLA_JAR=<tla2tools.jar> ./run.sh` runs every bound, reach check and variant and ends `ok derive model`; `./run.sh <name>...` runs the named ones; `./run.sh mutants` plants each mistake of `mutants.txt` (`mutate.py`; results in `results/mutants.md`). `WORKERS`, `LIMIT`, `WORK`, `JAVA_MEM` and `TRACES` are as `run.sh`'s head says.

# Many elections at once after a crash

`HealElect.tla` models [spec/HEAL.md](../../spec/HEAL.md) 5.2 item 5: one machine leads every group and crashes; each group elects on its own; the machine comes back, and the hand-back brings each group to its preferred member under the cap, while the watchdog hands a stalled server's groups away. `run.sh` reruns every check (it needs `TLA_JAR`).

## The question

Many groups elect at once after a crash. Does each group get one leader a term? Does the hand-back keep its cap, counted across a process's groups by one count on the front thread (HEAL 2.5, "Caps across a process's groups", V5-67), with asks and returns lost, late or doubled? Does a place come back when a transfer is not won in time? Does the watchdog (HEAL 2.8), judged once a process on the front thread and handed to each group's thread, hand every group away from a stalled server and keep it from taking any, while it still votes? Once things settle, does each group end with its preferred member, busiest first?

## In short

(Filled in after the runs.)

## The world

Three machines, 1 to 3. Every group has a voter on each. A machine is one process: a front thread (thread 0, which keeps the cap's count and judges the main thread) and a kernel thread for each group (SHELL 2.15). Threads cross only by hand-offs, which are never lost or doubled but may wait; a crash loses them with the life.

The groups and their preferred members (`Layout`): `two`, groups 1 and 2, both preferred on machine 1; `three`, preferred on 1, 2, 1; `four`, on 1, 2, 3, 1 (HEAL 2.2's spread). At the start machine 1 leads every group. A group's recent writes are its number: group 2 is busier than group 1.

The cap is 1, not the design's 4. The cap only matters when a member is preferred for more groups than the cap. With preferred members spread over three machines, a member is preferred for at most two groups of four, so a cap of 2 would never bind. A cap of 1 does, on machine 1, in every layout.

Raft is cut down to what the properties read:

- A copy's term is its vote's: a copy votes at most once a term (raft-term-vote.8).
- An election's pre-vote and vote are one step: a copy stands only when its group has no live leader, and wins only with a majority (raft-prevote-checkquorum.4). Every copy that is up and below the new term takes it.
- A round of appends and their answers is one step (`Beat`): every follower that is up takes the leader's term and its whole log, and its answer says whether its main thread is healthy (watchdog.3). `cu` is what the leader knows of each follower: `no` (not caught up since the win), `ok`, or `sick`.
- A transfer: the leader sends TIMEOUT-NOW once the target holds its whole log (raft-leader-transfer.3); the target stands at once and still needs a majority (raft-leader-transfer.5). A transfer not won is given up (raft-leader-transfer.6).
- One leader a group is kept in one variable, `ldr`. So two leaders at once cannot be written; `OneLeader` checks what makes them impossible instead.

The world's steps, each tagged `\* env` or outside the marked region: a crash (the life's memory goes: the front's count and list, each thread's state, the hand-offs; frames on their way to the machine are lost; each copy's term stays on disk) and the return; a stall of the main thread and its recovery; a machine that starts to say draining; a frame lost or doubled; a timer that runs out while a frame of its own is still on its way (`MaxLate`: the frame is late); a lead hint from the planner; a client's call that the leader hands to its main thread. Each has a budget a run.

Time is the world's. A hand-back not won within election.ms gives back its place (`GiveUp`) once nothing of it is left on its way, or earlier while the late budget lasts. The same holds for Raft's abort of a transfer.

## The rules

Each rule line in the spec ends `\* @rule <id>` with the ledger's id, or `line:<name>` for a line that is part of how a rule is carried out and has no id of its own.

| Action | What it does | Ids |
|---|---|---|
| `Votes`, `Wins`, `Win` | one vote a term; a majority wins; on a win the voters take the term, the winner leads, its followers are not caught up yet, any transfer ends, and a place its thread held goes back | `raft-term-vote.8`, `raft-prevote-checkquorum.4`, `raft-term-vote.4`, `.13`, `.15`, `raft-config.3`, `line:return-on-win` |
| `Stand` | a copy stands only when its group has no live leader, and never while its thread knows its main thread stalled | `raft-term-vote.2`, `watchdog.2` |
| `Beat` | followers take the leader's term; their answers carry the health bit | `raft-term-vote.14`, `watchdog.3` |
| `JudgeStalled`, `JudgeHealthy`, `Tell` | the front judges the main thread once a process and hands each change to every group's thread | `watchdog.2`, `line:judged-healthy`, `line:told-each-group` |
| `HandAway` | a leader whose thread knows its main thread stalled, or that says draining, hands the group to a follower whose answers say healthy and that holds every entry, never to one that says draining | `watchdog.1`, `planner-hints.6`, `line:one-transfer` |
| `AskPlace` | the preferred member's thread, caught up and not leading, asks its front for a place; not while stalled or draining | `handback.1`, `handback.3`, `watchdog.2`, `planner-hints.6`, `line:one-ask-a-group` |
| `Grant`, `GrantSpare` | the front grants a place while fewer than the cap are out, busiest group first; a thread that still wants it asks the leader, else gives it back at once | `handback.3`, `handback.1`, `watchdog.2`, `planner-hints.6`, `line:grant-a-waiting-ask`, `line:grant-still-wanted`, `line:grant-not-wanted` |
| `TakeAsk` | the leader takes a hand-back ask only from the preferred member, caught up, healthy, not draining, with no transfer in flight, and sends TIMEOUT-NOW | `planner-hints.3`, `handback.1`, `watchdog.2`, `planner-hints.6`, `raft-leader-transfer.3`, `line:one-transfer` |
| `SendTN` | a transfer whose target was not caught up sends TIMEOUT-NOW once it is | `raft-leader-transfer.3`, `line:tn-once` |
| `TakeTN` | the target stands at once and needs a majority; it drops a TIMEOUT-NOW of an older term, and one that comes while its thread knows its main thread stalled; with the fixes, one that comes while it says draining, and a hand-back's that comes when its thread holds no place | `raft-leader-transfer.5`, `watchdog.2`, `line:older-term-dropped`, `line:fix-leaving-drops-tn`, `line:fix-no-place-drops-tn` |
| `GiveUp`, `FrontRet` | a hand-back not won in time frees its place; the front steps the return | `handback.4`, `handback.3`, `line:front-steps-return` |
| `Abort` | Raft gives a transfer up | `raft-leader-transfer.6` |
| `TakeHint`, `TakeHintHere` | a lead hint sets the preferred member and moves the leadership at once by a transfer, never to a machine that says draining | `planner-hints.3`, `.4`, `.6` |
| `Answer`, `Apply` | the main thread hands a call's result to the group's thread, which applies it only while it leads in the term it took the call | `line:result-handed-off`, `watchdog.4` |

Outside the region: the drop of a frame no copy can take (`Discard`), the drop of a late result (`DropResult`), the world and `Init`.

## The properties

Safety, on every reachable state:

- `OneLeader`: each new leader's term is above every copy's term before the win, and a majority took that term in the win, each from a lower term. With one vote a term, two majorities meet, so no term has two leaders.
- `NoBadWin`: no copy takes a leadership while its thread knows its main thread stalled (watchdog.2); no transfer is won by a machine that says draining (planner-hints.6).
- `NoDisrupt`: a copy wins by election only when its group had no live leader.
- `TransferSound`: a transfer pauses its group's writes until it is won or given up, so none starts toward a machine that cannot take it. None toward a machine that says draining (planner-hints.6); a hand-over or hand-back only toward a follower whose answers say healthy (watchdog.1 to .3); TIMEOUT-NOW only to a follower that holds the leader's whole log (raft-leader-transfer.3).
- `CapHeld`: a member holds at most `Cap` places at once (handback.3). `CountRight`: the front's one count equals the places held plus the returns on their way.
- `PullsUnderCap`: a hand-back is won only while its thread holds a place. `CapPulls`: a hand-back won counts with its member's other held places within the cap (handback.3).
- `BusiestFirst`: the front grants the busiest group waiting first (handback.3).
- `NoLateApply`: a result is applied only by the leader of the term that took its call (watchdog.4).
- `TermRoom`: no copy reaches the bound's last term. The design never needs it in any bound here, so a run that uses it up has churned leaderships with no end: this is the bounded form of "leadership settles".

At rest (no calm step can run and change anything):

- `NoStuck`: with every machine up, every place is back and no ask waits; every group has a leader while some main thread takes; its leader is its preferred member when that member is healthy and not draining (handback.1); no transfer is in flight; no call's result waits, and a call waits in a main thread only while it is stalled.
- `HintKept`: with every machine up, a group whose last lead hint named a healthy machine not draining is led by it (planner-hints.3).
- `Elects`: with a majority up and some main thread taking, every group has a leader. A stalled copy still votes (watchdog.2).
- `StallLeadsNone`: while some machine is healthy and not draining, no group is led by a stalled or draining machine (watchdog.1, clean-stop.7).

Liveness, under `FairSpec` (every calm step weakly fair, and each frame's delivery to its group and machine weakly fair):

- `Settles`: every fair run comes to rest. With `NoStuck`, this says: once the world is quiet, every group has a leader, the preferred one where it can, every place comes back, and nothing loops.

### Reach checks

Each says a goal is never reached; TLC must find it violated.

| Check | The goal |
|---|---|
| `reach-elect` (`NotReElected`) | every group elected again while machine 1, which led them all, is down |
| `reach-pref` (`NotPrefBack`) | after the crash and return, every group led by its preferred member again, by the hand-back |
| `reach-cap` (`NotCapFull`) | a member's cap full and a group of its waiting |
| `reach-away` (`NotAllAway`) | with no crash, machine 1 stalled and every group handed away, each by its own transfer |
| `reach-loss` (`NotBackAfterLoss`) | a place given back after a frame was lost, and the group then led by its preferred member |
| `reach-vote` (`NoStalledVote`) | a group elects a leader with the vote of a stalled copy |
| `reach-lag` (`NoLagWin`) | a copy wins after its front judged its main thread stalled, before its thread was told (the hand-off's lag) |

## The reading

Written and committed before any mutant run (V5-62). It may get stricter after a run, never looser.

**The bounds.** One TLC worker, `-Xmx2g`. The size of each was measured before this reading (below, "The runs"). Every bound runs the fixed variant, `Fix = {"leavedrop", "placedrop"}` (findings 1 and 2), and every bound but `four` runs `FairSpec` with `Settles`.

| cfg | The world | Why |
|---|---|---|
| `crash` | `two`; machine 1 crashes once and comes back | the plain case: two elections at once, then the hand-back of two groups through a cap of 1 (a mutant bound) |
| `down` | `two`; machines 1 and 3 crash, twice in all; `MaxTerm` 7 | a majority down: an election that must not be won (a mutant bound) |
| `drain` | `two`; the crash; machine 1 or 2 says draining once | draining during the hand-back and the hand-over (a mutant bound) |
| `stall` | `two`; no crash; machine 1's main thread stalls once with a call in its hands, and recovers | the watchdog: every group handed away, a late result, the hand-back after recovery (a mutant bound) |
| `wire` | `two`; the crash; one frame lost, one doubled, one late | asks and TIMEOUT-NOWs lost, doubled and late; places given back (a mutant bound) |
| `vote` | `two`; machine 1 crashes, machine 2's main thread stalls | machine 3 needs the stalled copy's vote (a mutant bound) |
| `hint` | `two`; the crash; one lead hint for any group, naming any machine | the hint and the hand-back together (a mutant bound) |
| `both` | `two`; machine 1 crashes and stalls, once each | the crash and the watchdog on the same machine (a mutant bound) |
| `three` | `three`; the crash | three groups, preferred members spread |
| `three-stall` | `three`; machine 1 stalls once | the watchdog across three groups |
| `three-wire` | `three`; the crash; one frame lost and one late | the wire across three groups |
| `four` | `four`; the crash; `Spec`, safety and the rest checks only | four groups, HEAL 2.2's spread |

**The variants** run beside them, each with the answer it must give: `asis-leave` (no fix, on `drain`'s world: violated, finding 1), `asis-late` (no fix, the crash and one late frame, `CapPulls` alone: violated, finding 2). The reach checks are in the table above.

**The frame was changed before this reading, each time by a run** *(measured)*:

1. The first three-group bound with the crash took 387,177 states. Steps that only pass a value between threads were merged (the front's ask into `AskPlace`; the leader's TIMEOUT-NOW into `TakeAsk` when the asker is caught up; each follower's answer into `Beat`): 30,582 states.
2. An observer step that recorded wins made every trace show it; it went, and the properties read the step itself.
3. The first liveness run failed `Settles` with a stutter that no fair run has: `Beat` had no fairness. It has now.
4. `NoStuck`, `Elects` and `StallLeadsNone` first left out a group whose terms reached the bound's last. Then a mutant that elects forever would end at the bound and pass. They now count every group, and `TermRoom` holds that no bound's last term is ever reached on the design.
5. With one leader variable, a win with no majority broke nothing the first `OneLeader` read. It now checks the majority, and the `down` bound puts two machines down. The `hint` bound with two crashes passed 862,000 states in 9 minutes, unfinished, and used up its terms (each crash and each hand-back takes a term), so `down` is a bound of its own, without a hint. `down` with a stall too passed 440,000 states in 6 minutes, unfinished; it has no stall.
6. `four` passed 1.8 million states in 15 minutes, unfinished, its queue shrinking. It runs `Spec`, without the liveness check, with the 30-minute limit.
7. Before this reading, the sites were read one by one for what would catch them, and three properties were added: `TransferSound`, `HintKept`, and the call clause of `NoStuck`. A frame taken off the wire on delivery is the network's, so those lines are `env`.

**The scored model** is the fixed variant. The mutant tool runs it on `crash`, `down`, `drain`, `stall`, `wire`, `vote`, `hint` and `both`, in that order, each under `FairSpec` with every property above.

**The tool's settings.** Cap: the tool's factor 10, per bound. Per-run limit: `--limit 600`. One worker (`--workers 1`), `JAVA_MEM=-Xmx2g`. The bar: 85 % on the whole score, strict as the tool counts it (V5-62, DEV-03).

**The tool's twelve choices** are as [models/tools/README.md](../tools/README.md) "Choices where V5-62 says nothing" gives them, with no change here: (1) a site whose drop is ill-formed or unbounded is not a rule; (2) a drop that ends tlc-failed or timeout is unfinished, and the line starts `FAIL`; (3) Java's and TLC's own failures are tlc-failed; (4) a rule's flip or swap that is ill-formed, unbounded, timed out or tlc-failed stays in the denominator, not caught; (5) a rule's own drop is one of its mutants, and the bar is read on the whole; (6) a `later` tag is accepted only if its drop is equivalent on every bound; (7) a mutant runs on each bound until one catches it; (8) equivalence compares first states, states and steps, stuttering left out; (9) swaps only inside one update's ordered list; (10) every kind of property failure counts as caught, but a temporal one in a run that hit the cap is unbounded; (11) a tag covers the sites that start on its line, and text no site covers is a note; (12) the cap is per bound, with one worker.

**The sites** (`mutants.py sites`, before any run): 82 to drop (45 guards, 37 updates), 43 `env`, no `later`, no notes.

**Lines tagged `env`, and why.** "The copy is up" (`up[...]`) in every step: who is up is the world's. The term bound (`term < MaxTerm`) in `Stand` and `TakeTN`. "The group has a leader" and "a transfer is in flight" where a step reads the leader's or the transfer's fields. `HandAway`'s "not to itself". A frame's kind and its addressee (`x.k = ...`, `ldr[x.g] = x.d`, `x.h # x.d`, `x.h = x.d`), and the frame taken off the wire when it is delivered. `GiveUp`'s "a place is held" and its clock (`Gone` or a late frame), and `Abort`'s clock (`XGone` or a late frame), with the late budget's updates: when election.ms has passed is the world's. `FrontRet`'s "a return is on its way". `Answer`'s two guards: when the main thread answers is the world's. The ghosts `gu` and `hn`, which only the checks read. No line is tagged `later`: nothing here waits for another slice.

**What is not mutated, and why.** `Upd`, `NoX`, `X`, `Frame`, `Ask`, `TN`, `NoCall`, `Gone`, `XGone` are definitions outside the region, each part of a rule's text or of an env line. `Discard` and `DropResult` (the complement of the takes and of `Apply`), the world, `Init` and the fairness are outside it.

**Sites that may not be rules here, said before the run.** 18 of the 82:

- `s006` (`raft-config.3`, followers not caught up at a win): the model holds no log; a copy that is up and has the term holds the whole log, so "not caught up" only waits for the next `Beat`.
- `s007` (`raft-term-vote.15`, a win ends any transfer): an inherited transfer is always the one just won, and `Abort` clears it.
- `s028`, `s068` (`line:one-transfer`): once the first transfer is won, the second's TIMEOUT-NOW is of an older term and is dropped. Raft lets a new transfer replace an old one.
- `s032`, `s072` (the transfer's record in `HandAway`, `TakeAsk`): the TIMEOUT-NOW still goes.
- `s038`, `s049` (the asker caught up, at the ask and at the grant): the leader drops such an ask (`s071`), and the place comes back.
- `s041` (the thread's "waiting"): the front's list is a set, so a second ask adds nothing.
- `s047`, `s067` (the preferred member, at the grant and at the leader): only a hint changes it, and a stale hand-back is undone by the next.
- `s050`, `s051` (the grant's stalled and draining checks): the leader's checks and the target's drop catch the same ask later.
- `s078` (`SendTN` marks TIMEOUT-NOW sent): sending it twice changes nothing a property reads.
- `s079`, `s111` (the hint's transfer): with no transfer, the hand-back still brings the hinted member; the model has no clock to see "at once" (planner-hints.4).
- `s082` (`line:older-term-dropped`): a stale TIMEOUT-NOW still needs a majority of copies below its new term.
- `s088` (`raft-leader-transfer.5`, the target needs a majority): no bound has a TIMEOUT-NOW reach a copy whose two peers are both down.

The other 64 should be caught. No flip or swap is made unless its site is a rule; the seven comparisons are in `s002`, `s003`, `s045`, `s046`, `s058`, `s059` and `s082`. `s003`'s flip (`* 2 >= 3`) is the same as `* 2 > 3` for whole numbers, so it should be equivalent.

Each is listed after the run with its class.

## The runs

(Filled in after the runs.)

## The mutants

(Filled in after the run.)

## What the model found

(Filled in after the runs.)

## What it leaves out

(Filled in after the runs.)

# Quiet groups with failure detection

The model [spec/HEAL.md](../../spec/HEAL.md) 5.2 item 8 owes: quiet groups (HEAL 2.9) with the failure detection LAYERS left owed (K-22 and G-30). No product code. A TLA+ model, [Quiet.tla](Quiet.tla), one `.cfg` per bound, `run.sh`, and results in `results/`.

Each claim below is marked: *(checked)* by the model checker on every reachable state of the stated bound, *(measured)* a time or a state count from a run here, or *(reasoned)* argued and not run.

## The question

A quiet group sends nothing: its leader stops its heartbeats and its followers stop their election timers. Raft finds a dead leader, or a leader cut off from the rest, by those heartbeats and timers. So, with them stopped, does the group still find a failure, and only a real one? HEAL 2.9 says how: a quiet follower whose link to the leader is silent for `election.ms` wakes the group (`quiet-groups.6`), returning links report log ends (`.7`), and Node steps made-up heartbeat answers into the leader's Raft for each voter whose link pings answer (`raft-prevote-checkquorum.7`). The model asks whether these lines, built with the Raft port's own calls and no change in it, keep one leader, keep what is committed, start no election while the leader and every link are up, step down a leader cut off from everyone, find a crashed leader, and always settle back into a quiet group.

## In short

**The design as HEAL 2.9 writes it does not hold, and the model gives five fixes that make it hold** *(checked, measured 2026-12-20)*.

- **As written**, one cut link or one crash leaves a copy that missed `QUIET` standing for ever against quiet copies whose leases never age, so the group never settles (`NoStuck` red); and a leader cut off from every voter goes quiet on an empty "every live voter" and, never ticked, leads for ever (`NoDeafLeader` red).
- **With five fixes** (a vote ask wakes a quiet copy; a wake holds the group awake two ticks; a leader goes quiet only with a heard majority and wakes when it hears none; a follower that goes quiet starts its count from 0; a quiet leader whose Raft sends entries wakes), every property holds on nine bounds, the largest over 5,381,884 states, and each fix is needed on some bound.
- **Timings** at `election.ms` = 2 ticks, each tight: no stand later than `2E` ticks after the last fault; a leader for two linked machines within 7 ticks; a cut-off leader steps down within `3E − 1` ticks (a ticking one: `2E − 1`); the group settled within 9 ticks.
- **The plant** of HEAL 7.1 item 3, Node making up answers for a dead voter, turns `NoDeafLeader` red. Every reach goal (`Detects`, `CatchUp`, a write after the quiet, a follower asking to wake, the whole group quiet) is reached.
- **The mutants are not finished**: the tool's run was stopped after two hours, 83 of 142 sites in (32 rules so far), so there is no score yet (the mutants, below).

## The world

One group on three voters, machines 1, 2 and 3. Machine 1 leads at term 1 at the start, every copy holds the one entry, and the group is awake.

- **Machines** crash and restart. A crash keeps the disk (term, vote, log, commit index) and loses the rest; the memory comes back as a boot makes it: a follower with no leader, not quiet. The quiet mark is memory (HEAL says nothing of keeping it). `MaxCrash` crashes in a run.
- **Links**: one link per pair of machines. A cut loses every frame on it. `MaxCut` single cuts; `MaxIso` cuts of all of one machine's links at once (each comes back alone). A cut link may come back.
- **Ticks**: time moves in ticks. At a tick Node ticks each copy that is up and not quiet. A leader sends a heartbeat each tick (fero's `heartbeat_tick` is 1); `election.ms` is `E` ticks, 2 in every bound.
- **Link pings** are per pair of machines, shared by all groups, quiet or not: at each tick a link that is up between two machines that are up answers, and its age goes to 0; else its age grows to `E`. A voter is **heard** while its age is under `E` (`raft-prevote-checkquorum.7`).
- **Writes** arrive at any copy, up to `MaxWrites`. A leader appends one; a follower forwards it to the leader it knows. A read index wakes a group as a write does (`.5`); the model has writes only, and reads are left out.
- **Frames**: Node's `QUIET`, `WAKE` and log-ends frames are a set in flight, each lost if its link is cut or its receiver is down. A frame must be taken within `Late` ticks of its sending (0 in all bounds but one).
- **Everything due before a tick**: a frame due, a heartbeat on a live link, a copy whose timer reached its last tick, and each of Node's steps at a tick (going quiet, a wake, a write handled) come before the next tick. So a tick is one round of the real tick loop.

### What is cut from Raft *(reasoned)*

Raft is the port's (pre-vote, check-quorum, terms, a log with a commit index), cut down to what the properties read:

1. **An exchange is one step**: a heartbeat and its answer, an append and its answer, an election's pre-vote and vote. A stand wins at once with a majority of grants from the voters it reaches, or stays a pre-candidate. So there are no split votes and no vote messages in flight.
2. **The randomized timeout** of the port (`[E, 2E)`) is the choice of when to stand: a follower may stand once its count reaches `E`, and must by `2E − 1`.
3. **A follower takes the leader's whole log** in an append. So logs never diverge past what an election leaves.
4. **A grant** needs the voter not in its lease (it heard a leader within `E`: `raft-prevote-checkquorum.3`), a term not past the candidate's next, and the candidate's log as long and as new (`raft-term-vote.9`).
5. **The leader's quorum check** runs when its tick count reaches `E`; it steps down unless a majority (itself among them) answered since the last check (`raft-prevote-checkquorum.6`).
6. **Stepping down** clears what only a leader reads (its heard marks, its progress, its idle ticks), as the port's `reset` does, so a copy that is not leading has one state for them.
7. **Terms** stop at `MaxTerm`: no copy stands past it. A lost pre-vote raises no term and may still be made.
8. **Commit** follows the port: a leader commits an entry of its own term held by a majority; a heartbeat carries the commit up to what the follower holds.
9. **Left out**: membership changes and leadership transfers (LAYERS' rule that a group with a transfer in flight does not go quiet is not in the model), snapshots, the read index's context (a made-up answer carries none, HEAL 2.9), the small project's shorter `election.ms`, the time a disk flush takes, and more than one group (the pings are per pair already, so other groups would add nothing to them).

## The rules

Each line of the model that holds a rule ends `\* @rule <id>` with the ledger's id, or `line:<name>` for a line that is part of how a rule is carried out. The design's own rules:

| Id | What the model does |
|---|---|
| `quiet-groups.1` | `GoQuiet`: the leader goes quiet only with no write waiting and none handled for two ticks (`idle` counts its ticks with nothing, a write sets it to 0), its log all committed |
| `quiet-groups.2` | `GoQuiet`: only once every voter it hears holds its commit index (by its match) |
| `quiet-groups.3` | `GoQuiet`: it is quiet, and sends `QUIET` with its commit index to each voter |
| `quiet-groups.4` | `HoldQuiet`: a follower whose term and leader are the frame's (`line:quiet-from-leader`), and holds the index, goes quiet; `AskWake`: one below it asks the leader to wake; `GetWake`: the leader wakes |
| `quiet-groups.5` | `WakeWrite`: a write at a quiet copy wakes it before it is handled; `Propose` and `Forward` only while awake |
| `quiet-groups.6` | `WakeSilent`: a quiet follower whose pings with its leader have been silent for `E` ticks wakes, asks the leader to wake, and may then stand |
| `quiet-groups.7` | `Restore` and `Restart`: when a link comes back, each side sends its log end; `EndsWake`: a leader wakes when a follower's end is below its own |
| `raft-prevote-checkquorum.7` | `Heard`; at each tick of a quiet leader and at each wake, Node steps a made-up answer from each heard voter (`Answers`, `OnWake`); a quiet leader's Raft may then send entries to a heard voter it thinks behind (`Replicate`) |
| `line:quiet-not-ticked` | `Ticked`: a quiet copy is not ticked; its count does not move |
| `line:leader-frame-wakes` | any heartbeat or append from the leader wakes a quiet follower and sets its count to 0 |

The port's rules the model keeps, by their ledger ids: `raft-prevote-checkquorum.1` (a pre-candidate), `.2` (pre-votes judged as votes), `.3` (the lease), `.4` (a majority), `.5` (the leader marks each voter that answers), `.6` (the quorum check); `raft-term-vote.2` (the timer: stand at its end, start again on hearing the leader or granting a vote), `.4` (a new term), `.8` (one vote a term), `.9` (the log rule), `.10` (the vote kept), `.14` to `.17` (a higher term taken, a leader or candidate steps down, the vote cleared, a candidate follows the leader of its term); `raft-log.2`, `.4`, `.5`, `.10`; `raft-commit.1`, `.3`, `.5`, `.6`, `.7`; `raft-config.3` (a new leader appends an empty entry). `line:heartbeat-each-tick` and `line:frame-sent` name how a heartbeat goes out and when a leader's frame meets a higher term.

**The fixes.** The design as HEAL 2.9 writes it fails (what the model found, below). The constant `Fix` turns on five fixes, each named for a finding; the variant with all five is the **fixed variant**, and the mutants run on it:

| Fix | Its lines (`line:` names) | Finding |
|---|---|---|
| `votewake` | `fix-vote-wakes`: a quiet copy asked for a vote wakes; a leader so woken steps its made-up answers | 1 |
| `wakeholds` | `fix-wake-holds`: any wake starts the two idle ticks of `quiet-groups.1` again | 2 |
| `leaderwake` | `fix-quiet-needs-majority`: a leader goes quiet only while a majority's pings answer; `fix-leader-wakes`: a quiet leader that hears no majority wakes | 3 |
| `quietzero` | `fix-quiet-count-zero`: a follower that goes quiet starts its count again from 0 | 4 |
| `sendwakes` | `fix-send-wakes`: a quiet leader whose Raft sends entries wakes | 5 |

**The plant.** `Made = "dead"` is HEAL 7.1 item 3's planted leader: Node steps a made-up answer from every voter, at every tick, whether its pings answer or not. So the leader keeps a dead voter active. It is a named variant, not a mutant.

## The properties

Safety properties, checked on every reachable state:

| Name | What it says | What guards it |
|---|---|---|
| `TypeOK` | each commit index within its log; each count within `0 .. 2E − 1` | |
| `OneLeader` | at most one leader a term | the vote rules, the lease, the log rule |
| `Agree` | the committed parts of any two logs agree | the log and commit rules |
| `KeepCommitted` | a step never lowers a commit index or changes a committed entry (with `Agree`, this is the task's KeepCommitted) | the commit rules, `quiet-groups.4`'s hold |
| `NoFalseElection` | while every machine and link is up and has been for `StandCalm` ticks, and a leader is known to every other copy at its term, no copy stands, pre-vote or vote, quiet or not | `quiet-groups.4`, `.6`, the made-up answers, fixes 1, 2, 4, 5 |
| `NoDeafLeader` | a leader that is up and reaches no voter by any link leads for at most `DeafBound` ticks, quiet or not | the quorum check, `.7` of `raft-prevote-checkquorum`, fix 3 |
| `Elects` | where two machines are up and linked, no leader that is up reaches a voter, and a term is left, a leader comes within `HeadBound` ticks: the bounded form of `Detects` | `quiet-groups.6`, the timer, fix 1 |
| `WakeBeforeJudge` | a write leaves a copy's queue only while that copy is awake | `quiet-groups.5` |
| `NoStuck` | with every machine and link up, no fault for `CalmCap` ticks and no write for as long (and a term left, or a leader at the top term), the group has settled: one leader with its log committed, every log the same, every copy quiet, every ping answered, nothing in flight, nothing waiting | all of them; it is the one that sees a group that never settles |
| `TimeGoes` | at most `BurstCap` steps between two ticks | a loop of wakes and quiets that never lets time move |

`calm` counts the ticks since the last fault (a crash, a restart, a cut, a link back), and `still` those since the last write; each stops at `CalmCap`, and goes to `CalmCap` once the group has settled, so a settled group that leaves its settled state with no fault and no write breaks `NoStuck`.

Reach checks, each "the goal is never reached", which TLC must find violated (`Track = TRUE` keeps the history they read):

| Name | The goal |
|---|---|
| `NotAllQuiet` | the whole group is quiet |
| `NotWroteAfterQuiet` | a write is handled after the group was quiet |
| `NotDetected` | `Detects`: a quiet leader crashes, and a new leader is elected while a machine is down |
| `NotCaughtUp` | `CatchUp`: a link (or a restart) comes back to a follower below a quiet leader's index, and that follower then holds the index |
| `NotAsked` | a follower below the quiet index asks the leader to wake (`quiet-groups.4`) |

## The reading

Written, and committed, before any result below; nothing in it changes after a run (V5-62). It was shaped by smoke runs on earlier drafts of the model, which found the five findings; those drafts' runs are not results and are not kept.

**The bounds.** Every bound has three voters and `E = 2`.

| Cfg | What it adds | Why |
|---|---|---|
| `w` | two writes, no fault | the quiet cycle itself: writes on a quiet group, forwards, `.1`, `.5` |
| `cut` | one link cut | a lost `QUIET`, `.7` on a link's return, a follower that lags |
| `crash` | one crash | a crashed quiet leader (`.6`, `Elects`), a restart with the quiet mark lost |
| `iso` | one machine cut off by every link at once; `MaxTerm` 2 | a leader cut off from everyone (`NoDeafLeader`, the plant) |
| `big-cutw` | one cut and one write | a follower below the quiet index |
| `big-crashw` | one crash and one write | a quiet leader whose Raft sends entries |
| `big-late` | one cut and one write; a frame may wait a tick (`Late` 1) | frames across a tick |
| `big-two` | one crash and one cut | two faults together |
| `big-isow` | one machine cut off, one write, `MaxTerm` 3 | a cut-off leader with writes and two elections |

The four small bounds take seconds each; each big bound must end under one hour (DEV-03). The constants of the properties are the same in every bound: `StandCalm` 4 (2E), `CalmCap` 9, `DeafBound` 5 (3E − 1), `HeadBound` 7, `BurstCap` 30. Each of the first four was the least that held on the small bounds in the smoke runs, and each `tight-*` cfg sets one of them one tick lower and must fail. `BurstCap` is a guard, not a timing claim: no real run comes near 30.

**The checks `run.sh` makes**, with what each must end as:

- the four small bounds, the five big bounds: pass (the fixed variant);
- `asis-cut`, `asis-crash`, `asis-iso`: the design as HEAL writes it, no fix: must fail; each trace is kept in `results/traces/`;
- `no-votewake`, `no-wakeholds` (on `cut`'s world), `no-leaderwake`, `no-quietzero` (on `iso`'s), `no-sendwakes` (on `big-crashw`'s): every fix but one: each must fail, so each fix is needed;
- `tight-stand`, `tight-calm`, `tight-deaf`, `tight-head`: must fail;
- `plant` (on `iso`'s world): the planted leader must turn a property red; we expect `NoDeafLeader`;
- the five reach checks: each must be violated.

**The mutants.** `./run.sh mutants` runs the tool of [models/tools](../tools/README.md) on the fixed variant:

```
python3 models/tools/mutants.py run models/quiet/Quiet.tla --cfg w.cfg --cfg cut.cfg --cfg crash.cfg --cfg iso.cfg \
  --out models/quiet/results/mutants --limit 900 --workers 1
```

- the bounds, in that order: `w`, `cut`, `crash`, `iso` (the cheapest first; the big bounds are the model's only, since each mutant runs on each bound it is not caught on);
- the state cap: the tool's default, 10 times the model's own states on each bound;
- the time limit: 900 s a run; one worker; `JAVA_MEM=-Xmx3g`;
- the bar: 85 % on the whole score, strict;
- the rules: those the ablation finds, in the same run; they are listed with the score below, and the sites that are not rules with their class;
- the tool's twelve choices where V5-62 says nothing are taken as [its README](../tools/README.md) gives them ("Choices where V5-62 says nothing"), with no change.

**The marks.** Three regions: the predicates the actions read (`Heard`, `InLease`, `LogOk`, `Grant`, `Wins`, `Ticked`, `Checks`, `Quorate`, `Counts`), the actions of Raft and Node, and the tick with the restart and the link's return. The world's own steps (`Crash`, `Cut`, `Isolate`, `Arrive`), `Init`, `Due`, the properties and the helpers stay outside. Lines tagged `\* env`, never mutated *(reasoned)*:

- the term bound in `StandWin`, `qlead[f] \in M` in `WakeSilent` and the fix switch in `WakeDeaf`: bounds and switches of the frame, not rules;
- `up[l] /\ up[f] /\ Link(l, f)` in `Heartbeat`, `Replicate`, `Rebuff`, and the leader's link in `Forward`: a frame crosses only a live link;
- `<<x.s, f>> \notin hb` in `HoldQuiet`, `AskWake`, `DropQuiet`: one link's frames arrive in order, so the leader's last heartbeat is taken before its `QUIET`;
- the resets of a leader's own state when it steps down or a follower hears its leader (`match`, `active`, `idle` in `Heartbeat`, `Replicate`, `Rebuff`, and `match` at a tick): no copy that is not leading reads them, and a new leader sets each afresh (item 6 above);
- the ping ages and the frames' ages at a tick, `~Due`, and the restart's and the link's return's own steps: the world's time and faults.

No line is tagged `later`: no rule of the quiet groups waits for a later slice.

**The notes the tool gives**, and why each stays *(reasoned)*:

- Each `IF` in an update (`StandWin`, `StandLose`, `Heartbeat`, `Replicate`, the tick, `GetWake`, `EndsWake`, `WakeDeaf`): the condition says which copy the step changes (the candidate, those that granted, the leader or the follower of an exchange, a copy that is ticked), or reads a fix's switch. The parts that are rules are `Upd` marks inside them, so the tool drops each; a flip of "which copy" is not a rule of the design.
- `Due` (a call of a predicate defined outside the regions, with `ENABLED` of the actions): it reads the actions as they are, mutated or not, so a mutant's own steps are what must come before a tick.
- The `\* env` tag on `~Due`'s line, which starts no site: kept, to say the line is the world's.

## The runs

`./run.sh big` at the reading's commit, 2026-12-20, every line `ok`, ending `ok quiet` (`results/runs.txt`). One TLC worker each, on a box of four cores shared with another model's runs and this model's mutant run, so the times are long *(measured)*. Each pass is *(checked)* on every reachable state of its bound.

| Check | Must end | Ended | Distinct states | Depth | Time |
|---|---|---|---|---|---|
| `w` | pass | pass | 7,327 | 33 | 5 s |
| `cut` | pass | pass | 17,283 | 42 | 10 s |
| `crash` | pass | pass | 27,144 | 38 | 10 s |
| `iso` | pass | pass | 172,616 | 40 | 43 s |
| `big-cutw` | pass | pass | 373,643 | 54 | 79 s |
| `big-crashw` | pass | pass | 587,737 | 46 | 140 s |
| `big-late` | pass | pass | 999,150 | 55 | 233 s |
| `big-two` | pass | pass | 5,381,884 | 60 | 1,298 s |
| `big-isow` | pass | pass | 4,509,933 | 53 | 1,035 s |
| `asis-cut` | violated | `NoStuck` | 3,585 | 23 | 4 s |
| `asis-crash` | violated | `NoStuck` | 26,380 | 24 | 9 s |
| `asis-iso` | violated | `NoDeafLeader` | 34,783 | 15 | 12 s |
| `no-votewake` | violated | `NoStuck` | 2,530 | 23 | 7 s |
| `no-wakeholds` | violated | `NoStuck` | 21,284 | 29 | 10 s |
| `no-leaderwake` | violated | `NoDeafLeader` | 45,408 | 15 | 16 s |
| `no-quietzero` | violated | `NoFalseElection` | 89,034 | 21 | 23 s |
| `no-sendwakes` | violated | `NoFalseElection` | 401,927 | 25 | 86 s |
| `tight-stand` | violated | `NoFalseElection` | 3,393 | 17 | 6 s |
| `tight-calm` | violated | `NoStuck` | 24,213 | 30 | 9 s |
| `tight-deaf` | violated | `NoDeafLeader` | 35,185 | 15 | 10 s |
| `tight-head` | violated | `Elects` | 19,504 | 24 | 6 s |
| `plant` | violated | `NoDeafLeader` | 30,159 | 14 | 8 s |
| `reach-quiet` | violated | goal reached | 696 | 10 | 2 s |
| `reach-wrote` | violated | goal reached | 1,681 | 13 | 3 s |
| `reach-detect` | violated | goal reached | 1,008 | 9 | 1 s |
| `reach-catchup` | violated | goal reached | 13,581 | 12 | 4 s |
| `reach-asked` | violated | goal reached | 8,930 | 11 | 7 s |

A violated run's distinct states are those found before TLC stopped. Every failing run's trace is in `results/traces/`.

So: the fixed variant holds every property on all nine bounds, the largest over 5,381,884 states *(checked)*; the design as written fails on the three small fault bounds, and each fix is needed on some bound *(checked)*; each timing bound is tight *(checked)*; the plant goes red; every goal is reached *(checked)*.

## The mutants

**Not finished.** The tool ran as the reading says (`./run.sh mutants`) from the reading's commit. Its first step, the model on each bound, held: `w` 7,327 states, `cut` 17,283, `crash` 27,144, `iso` 172,616 *(measured)*. Its ablation then ran for two hours, on a box shared with another model's mutant runs, and was stopped there, after 83 of the model's 142 sites that are not `env` (165 sites, 23 `env`, none `later`). So there is no score and no last line yet. `results/mutants/mutants.json` keeps the 83 ablations; `--resume` keeps them when the run is made again with nothing changed:

```
cd models/quiet && TLA_JAR=<jar> JAVA_MEM=-Xmx3g python3 ../tools/mutants.py run Quiet.tla \
  --cfg w.cfg --cfg cut.cfg --cfg crash.cfg --cfg iso.cfg --out results/mutants --limit 900 --workers 1 --resume
```

The next site, the guard `pend[l] > 0` of `Propose`, lets a write be handled that is not there: the queue goes below 0 without end, so each bound runs to its state cap. That one site takes about ten minutes; the rest take one or two minutes each *(measured)*. The remaining 59 sites and then the mutants of every rule need about two to three hours more *(measured, at this run's pace)*.

**What the 83 sites gave** *(checked)*: 32 rules (their drops are caught), 33 drops that survive (no property breaks, the graph is not the model's), 17 drops that are equivalent (the graph is the model's on every bound), 1 unbounded. The rules so far, by the bound and property that caught each drop: `NoStuck` 9, `NoFalseElection` 6, `TimeGoes` 4, `OneLeader` 3, `TypeOK` 3, `NoDeafLeader` 2, `Agree` 2, `Elects` 2, `WakeBeforeJudge` 1; `w` caught 12, `cut` 11, `crash` 3, `iso` 6. Among them: `Heard`'s ping age (`raft-prevote-checkquorum.7`, caught by `NoDeafLeader` on `iso`), the quorum check's majority (`.6`), the lease's `lead[v] # 0` (`.3`, by `Elects`), a quiet copy not ticked (`line:quiet-not-ticked`, by `NoStuck`), the vote ask's wake and its idle reset (fixes 1 and 2, by `NoStuck` on `cut`), and `Propose`'s `~quiet[l]` (`quiet-groups.5`, by `WakeBeforeJudge`). A survivor so far worth a look: the lease's whole guard `~InLease(v)` in `Grant` survives, since no property here reads a needless leader change in the ticks after a fault, and a stand in a settled group is red on its own (`NoFalseElection` counts the pre-vote).

**The tool's notes** (`python3 ../tools/mutants.py sites Quiet.tla`), and the decision on each, as the reading gave them:

- "an IF in no site, whose condition holds no site" on lines 164 to 175 (`StandWin`), 187 to 189 (`StandLose`), 205 (`Heartbeat`), 226 to 233 (`Replicate`), 337 (`GetWake`), 367 (`EndsWake`), 387 (`WakeDeaf`), 420 to 430 (the tick): kept. Each condition picks the copy a step changes or reads a fix's switch; the rule in it is an `Upd` mark, which the tool drops.
- "Due is an action defined outside the marked regions" and "a tag on a line that starts no site", both line 416 (`~Due` in the tick): kept. `Due` reads the actions as they are, mutated or not.

## What the model found

**The design as HEAL 2.9 writes it does not hold** *(checked)*. With no fix, one cut link, one crash or one machine cut off is enough to break it: `asis-cut` and `asis-crash` break `NoStuck`, `asis-iso` breaks `NoDeafLeader` (traces in `results/traces/`). Five findings, each with the fix the model carries and the run that shows it is needed (each `no-*` run has every other fix on). Every line of HEAL named below is in 2.9.

**Finding 1: a copy that misses `QUIET` never settles** (`quiet-groups.3`, `.4`, `.7`; `raft-prevote-checkquorum.3`). Trace `asis-cut`: the leader goes quiet while the link to machine 3 is cut. Machine 3 still counts as live (its pings stopped less than `election.ms` ago) and holds the index, so `.2` allows it; but the `QUIET` frame to it is lost on the cut. The link comes back; `.7`'s log ends show machine 3 is not behind, so nothing wakes. Machine 3 is awake, gets no heartbeat, and stands every `2E` ticks. Each time, the two quiet copies refuse it: they heard their leader less than `election.ms` before they went quiet, and their counts no longer move, so they stay in Raft's lease for ever. The group never settles, with every machine and link up. `asis-crash` is the same through a restart: machine 3 crashes as the group goes quiet and boots awake (the quiet mark is not on disk), its log whole. *Fix (`votewake`, `no-votewake` red)*: a quiet copy that is asked for a pre-vote or a vote wakes (and a quiet leader so woken steps its made-up answers). CockroachDB's quiet ranges wake on any message (MECHANISMS). Suggested line for 2.9: "A quiet copy asked for a vote wakes the group before it answers."

**Finding 2: a woken leader goes quiet again at once** (`quiet-groups.1`). Trace `no-wakeholds`: with fix 1 alone, the stand wakes the leader, but the leader's "no write for two ticks" is still true, so it goes quiet again in the same instant, before any heartbeat. Its new `QUIET` finds machine 3 a pre-candidate with no leader, which drops it (a `QUIET` counts only from the leader it follows). So machine 3 stands again, for ever. *Fix (`wakeholds`)*: any wake starts the two idle ticks again, so a woken leader sends at least two heartbeats first. Suggested words for `.1`: "none came for two ticks since the group last woke".

**Finding 3: a leader cut off from everyone can go quiet and lead for ever** (`quiet-groups.2`; `raft-prevote-checkquorum.6`, `.7`). Trace `asis-iso`: machine 1, the leader, is cut off. Its first quorum check still passes on the answers it had before the cut. The other two elect machine 2. Machine 1's pings have now been silent for `election.ms`, so it hears no voter, and `.2` ("every live voter holds the index") is true of an empty set: it goes quiet. A quiet copy is not ticked, so its quorum check never runs again, and it leads at its old term for as long as the cut lasts. *Fix (`leaderwake`, `no-leaderwake` red)*: a leader goes quiet only while a majority's pings answer, and a quiet leader whose pings from a majority have been silent for `election.ms` wakes, so Raft's own check runs. With it, a cut-off leader steps down within `3E − 1` ticks, 5 at `E` = 2 (`tight-deaf`: 4 fails). A ticking leader takes at most `2E − 1` *(reasoned)*; the extra `E` is the wait for the pings to go silent. HEAL's premise that "during the quiet nothing was sent", so the heard marks are empty, is half right: the marks from before the quiet still count at the first check after a wake.

**Finding 4: a follower can stand at once on waking** (2.9, "A follower must not stand at once"). Trace `no-quietzero`: HEAL reasons that a quiet follower's count does not move, so it cannot stand at once. But the count does not start at 0: it is wherever it was when the follower went quiet. A follower that missed heartbeats just before the quiet (a short cut, while its pings still counted it live) goes quiet with its count near its timeout. Woken by anything but the leader's frame (a write, a vote ask under fix 1), it reaches its timeout at the next tick, before the leader's first heartbeat reaches it, and stands with the leader up and every link up. *Fix (`quietzero`)*: a follower that takes `QUIET` starts its count again from 0. With the port's own calls: Node steps into the follower's Raft an empty heartbeat from the leader, at its term, with commit 0. Raft sets the count to 0 for any message from its leader, and commit 0 commits nothing *(reasoned; the port's `step` for a heartbeat sets `election_elapsed` to 0 and commits up to the message's commit only)*.

**Finding 5: entries sent from a quiet group wake only the follower** (2.9, "Raft marks that voter active and, if it is behind, sends it entries"; `quiet-groups.3`). Trace `no-sendwakes` (on `big-crashw`'s world): a machine restarts while the group is quiet, its log whole. Raft's progress for it says it holds nothing, so the next made-up answer makes Raft send it entries. The follower takes them and wakes (any frame from its leader wakes it); but the leader stays quiet and sends nothing more, so the follower stands `2E` ticks later, with the leader and every link up. *Fix (`sendwakes`)*: a quiet group whose Raft sends entries wakes. Suggested words: "A quiet leader whose Raft has entries to send wakes the group."

**With the five fixes, every property holds on every bound** (the runs above). The timings the fixed variant gives, at `E` = 2, each the least that holds and each one less failing *(checked)*: a stand comes at most `2E` = 4 ticks after the last fault (`StandCalm`; it is the stand that mends a missed `QUIET`, finding 1); two linked machines have a leader within 7 ticks (`HeadBound`); the group is settled 9 ticks after the last fault or write (`CalmCap`); a cut-off leader steps down within 5 (`DeafBound`).

**The plant** (HEAL 7.1 item 3): Node stepping made-up answers from every voter, live or dead, turns `NoDeafLeader` red on `iso`'s world (trace `plant`): the cut-off leader passes every quorum check on answers no voter gave, and leads for ever. So the property bites on the very mistake 7.1 names.

**Smaller points, for the page** *(reasoned)*:

- **`.7` compares log ends by index only.** A follower whose log has a tail of the same length from an older term is not "behind" by it. The model cannot show this (a follower takes the leader's whole log), but a heard follower that diverged would be caught by Raft's own append, and one that is not heard is not sent to. Comparing the last entry's term too would close it.
- **A quiet follower's commit index may lag the leader's** for as long as the group stays quiet: `QUIET` carries the index, but `.4` only checks that the follower holds an entry at it, not that the entry is the leader's, so committing up to it is not safe. Reads through the leader are not touched; a follower read would wake the group (`.5`). The model's settled state allows the lag.
- **"Wakes the group" in `.6`** is read as: the follower wakes itself and sends the leader a wake. If the leader is gone, the follower's stand (with fix 1) wakes the others.
- **A deposed leader's heartbeats.** An earlier draft of the model let a heartbeat sent by a leader that had since stepped down be taken at the new term; the big bound with a cut-off leader and a write showed it as a loop of forwards that never ends. That was the model's mistake, not the design's (a real heartbeat carries its term), and it was fixed before the reading.

## What it leaves out

*(reasoned)*

- One group: HEAL's many groups share each pair's pings, and the model's pings are per pair already; groups do not otherwise touch in 2.9.
- Three voters only; no learners, no membership change and no leadership transfer, so LAYERS' rule that a group with a transfer in flight does not go quiet is not checked.
- Raft's exchanges as single steps, the whole log in each append, and no split votes (the list in "What is cut from Raft").
- Read index: a read wakes a quiet group as a write does (`.5`), and the made-up answer carries no read context; neither is modelled beyond that.
- `small-project-timers.1` (a smaller `election.ms`) and the 1.5 s bar: the model's time is in ticks with `E` = 2.
- Disk timing: a crash keeps all of term, vote, log and commit; the journal's flush points are SHELL's.
- Liveness under fairness: `NoStuck`, `Elects` and `NoDeafLeader` are bounded safety properties (a counter of ticks), not temporal ones.
- The fixes are the model's; HEAL 2.9 must take them (or others) before G11's code.

## Running it

`TLA_JAR=<path to tla2tools.jar> ./run.sh` runs the small bounds, the design as written, each fix left out, the tight bounds, the plant and the reach checks; `./run.sh big` adds the big bounds; `./run.sh mutants` runs the mutant tool. `results/runs.txt` keeps each run's line.

# Quiet groups with failure detection

The model [spec/HEAL.md](../../spec/HEAL.md) 5.2 item 8 owes: quiet groups (HEAL 2.9) with the failure detection LAYERS left owed (K-22 and G-30). No product code. A TLA+ model, [Quiet.tla](Quiet.tla), one `.cfg` per bound, `run.sh`, and results in `results/`.

Each claim below is marked: *(checked)* by the model checker on every reachable state of the stated bound, *(measured)* a time or a state count from a run here, or *(reasoned)* argued and not run.

## The question

A quiet group sends nothing: its leader stops its heartbeats and its followers stop their election timers. Raft finds a dead leader, or a leader cut off from the rest, by those heartbeats and timers. So, with them stopped, does the group still find a failure, and only a real one? HEAL 2.9 says how: a quiet follower whose link to the leader is silent for `election.ms` wakes the group (`quiet-groups.6`), returning links report log ends (`.7`), and Node steps made-up heartbeat answers into the leader's Raft for each voter whose link pings answer (`raft-prevote-checkquorum.7`). The model asks whether these lines, built with the Raft port's own calls and no change in it, keep one leader, keep what is committed, start no election while the leader and every link are up, step down a leader cut off from everyone, find a crashed leader, and always settle back into a quiet group.

## In short

*(To be written once the runs below have ended. The reading, further down, was written and committed before any of them.)*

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

*(To come, after this reading's commit.)*

## The mutants

*(To come, after this reading's commit.)*

## What the model found

*(To come with the runs: each finding below the reading's frame, with its trace.)*

## What it leaves out

*(To come.)*

## Running it

`TLA_JAR=<path to tla2tools.jar> ./run.sh` runs the small bounds, the design as written, each fix left out, the tight bounds, the plant and the reach checks; `./run.sh big` adds the big bounds; `./run.sh mutants` runs the mutant tool. `results/runs.txt` keeps each run's line.

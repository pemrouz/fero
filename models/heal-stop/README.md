# A clean stop behind a partition

The model [spec/HEAL.md](../../spec/HEAL.md) 5.2 item 4 owes: a clean stop, with a leaver cut off from part of its groups, and the drain, the calls and the whole-project stop that HEAL 2.7 added. No product code. Three TLA+ specs, one `.cfg` a bound, [run.sh](run.sh), results in `results/`.

- [Leave.tla](Leave.tla): the leave (HEAL 2.7, LAYERS 8.9 B): `clean-stop.1` to `.6`, `meta-members.1` and `.2`, the healing steps a leave rides on (HEAL 2.5), the leaver's ask and the leader's answer as messages.
- [Drain.tla](Drain.tla): the drain (`clean-stop.7`, `planner-hints.6`), the calls through a stopping server (HEAL 2.7, "Calls are not cut off"; `route-forward.3`) and a whole project stopped at once ("A whole project stops at once", with the pings' drained flag).
- [Steady.tla](Steady.tla): the third reading ("The third reading", at the end): Leave.tla's leave under writes that never stop (HEAL 7.2 item 15), the page's lean, and what a group is left with (`clean-stop.1`, `.3`, `.4` and `.5`'s timing).

Each claim is marked: *(checked)* by TLC on every reachable state of the stated bound, *(measured)* a count or a time from a run here, *(reasoned)* argued and not run.

## The question

A server stops cleanly in two ways. A **leave** is for good: it says retiring, every group heals around it, and it exits once each group can go on without it. A **drain** is for a while: it says draining, hands its groups away, stays a voter, and exits. The design record checked the leave with global facts and no partitions (E-59), and said what was owed: a real leaver learns each fact by a message, and behind a partition it may not learn it at all (LAYERS 8.9, "Owed"). And since HEAL's fold-in, 2.7 also says that no call through a stopping server ends `unknown` before `leave.ms`, and that every server of a project drained together exits at once, with no wait on each other.

So: with asks and answers that can be late or lost, links cut and healed, and machines that crash, does a leave keep every committed entry, change one config at a time, and end, by an exit or by a stop as a crash at `leave.ms`? Does a drain hand leadership only to machines that do not say draining, cut off no call, and end without waiting for `leave.ms` when a whole project stops?

## In short

HEAL 2.7 as written loses an entry, leaves a group that can never commit, cuts off a call, and lets a leave wait for ever; each has a short trace, and a variant with four small fixes holds on every bound run here *(checked)*:

1. **`goindex`** (`clean-stop.2`): a leaver that stays a voter keeps taking entries after its yes, so the yes goes stale. The yes should name the least index the voters left hold, and the leaver exits only while it holds no more.
2. **`deadask`** (`clean-stop.5` against `.2`): the leader can remove a dead voter after it said yes, and the leaver then exits from a two-voter config. Remove a dead voter for a leave only while the leaver's ask waits unanswered.
3. **`keepmajority`** (`clean-stop.7`, "A whole project stops at once"): pings lag, so a follower that has not yet heard its leader drain exits under its leader's running call. A draining follower should stay until its leader says drained or its link closes, unless the voters that stay are a majority without it.
4. **`majhold`** (`clean-stop.2`): a voter of the new config that dies lacking the last committed entry holds the leave for ever. Read "hold every committed entry" over the voters left that answer the leader.

With the fixes: no committed entry is lost, one config change is in flight at a time, the leaver exits only on the conditions, no hand-over goes to a retiring or draining machine, no call through a stopping server ends `unknown` before `leave.ms`, two servers that each lead a group the other follows both stop, and every leave and drain ends (`NoStuck`) *(checked)*. Each goal is reached: a leave and a drain finish, a leaver behind a cut stops at `leave.ms`, a whole project's stop ends with every server gone, and a forwarded call is answered across a drain *(checked)*. The mutant tool scores Drain 24 of 24 and Leave 50 of 51 (bar 85 %) *(measured)*. Not scored: what a group is left with after a leave ("The mutants").

## The world

### Leave.tla

One machine, `Lv`, leaves. One or two groups on three or four machines (`Shape`: `one`, `two`, `solo`).

- **Raft, cut down** *(reasoned)*. Each group has one log; each copy holds a prefix of it (`has`), the leader the whole of it. A copy uses the newest config in its own copy, as Raft's one-at-a-time changes do; healing reads the committed one. An election: a voter of the newest config in its own copy wins with a majority of that config that answer it and hold no more than it does; entries past its copy are dropped. A leader that no majority of its newest config answers, or that has committed its own removal, steps down (check quorum). A leader sends its log to the members of its committed and its newest config; it commits the highest index a majority of its newest config holds. A transfer wins once its target is caught up and a majority answers it; one that cannot be reached ends. There is one leader at a time: a new one is elected only once the old one has stepped down.
- **The leave.** It begins with the leaver saying retiring in its pings (`meta-members.1`); a ping carries the flag to each machine it reaches. As a follower, the leaver asks each group's leader whether it may go (LAYERS 8.9: "a leaving follower must ask the leader"); the ask and the yes are messages, which can be late (they stay in flight in any order), or lost when their link is cut or a machine goes down. A yes names the least index the voters left hold. A stale ask, at a machine that no longer leads, is dropped.
- **Time.** `leave.ms` is one world step, any time after the leave begins (`lms`). "Gone", for healing, is a machine that left for good: it is silent past `evict.after` in the end, so the model takes it as gone at once. `election.ms` is in the transfer's end and in check quorum, both steps that may come at any time.
- **The world's steps** (`\* env` and the `World` action, never fair): the leave's start, a write at a leader (`MaxW`), a link cut and its heal (`MaxCut`), a crash of another machine (`MaxCrash`, its disk kept), a restart of a machine in `Back` (the leaver too, after a stop as a crash), a late machine's start (`Late`), and `leave.ms`.

### Drain.tla

Servers drain; no config changes. `Shape`: `one` (one group on machines 1 to 3, led by 1), `pair` (two machines, two groups on both, each led by one: each leads a group the other follows), `cross` (three machines, two groups on all three, led by 1 and 2). `Stop` is the set of machines a supervisor stops; `Together` makes them all start in one step.

- **Raft, cut down** *(reasoned)*. A leader per group; a call commits once a majority of the group's voters that have not exited are linked to the leader; a leader that reaches no majority steps down; a transfer wins once its target is linked; one that cannot be reached ends. No election: a drain never needs one, and a group with no leader just takes no new call.
- **A call** is one client ask of one group (calls go to groups 1, 2, 1, ... in turn). The client sends it to any server that has not exited (a world step). That server answers `moved` if it stops; runs it if it leads with no hand-over in flight; or, as a follower, forwards it to the leader it knows. The leader takes a forwarded call, or answers `moved` if it stops, no longer leads or is in a hand-over. A running call commits, and a forwarded call's answer goes back to the follower. A call ends `unknown` when the server it went through exits with it out, when its leader steps down or loses leadership while it runs (the forwarder's wait ends, `route-forward.3`), or when the link it went over is cut.
- **Pings** carry draining and drained. A round of one server's pings reaches every machine linked to it in one step, so one server's views lag the others' state, but two receivers never hear one sender differently while their links are whole. A link to a machine that exited, or a cut link, is closed.
- **Time.** `leave.ms` is one flag for every wait, set by a world step only once every machine in `Stop` has begun its drain, so no wait ends before its own `leave.ms`. A call that ends `unknown` records why: `fault` (some link was cut in the run), `lms` (`leave.ms` has passed) or `stop` (nothing but the stop).
- **The world's steps**: a client's ask arriving at a server, the supervisor's stops (`Begin`), `leave.ms`, a link cut and its heal.

## The rules

Each rule line in the specs ends `\* @rule <id>` with the ledger's id, or `line:<name>` for a line that is part of how a rule is carried out and has no id of its own.

### Leave.tla

| Action | What it does | Ids |
|---|---|---|
| `Place` | a placed machine said retiring or is gone: the leader picks a machine not placed, not retiring, that answers it, and writes the new placement first | `healing-self.15`, `.16`, `meta-members.2` |
| `AddLearner` | adds a placed machine, not in the config, not retiring, that answers, as a learner | `healing-self.1`, `.2`, `.15`, `.16`, `meta-members.2` |
| `Promote` | promotes a placed learner that answers now and holds the commit index, from three voters to four | `healing-self.3` to `.5`, `.14`, `.15`, `learners.3`, `meta-members.2` |
| `Remove` | removes the voter the placement leaves out, from four to three, once the voters left answer and hold the commit index | `healing-self.6`, `.10` to `.13` |
| `RemoveDead` | at `leave.ms`, a leave that cannot finish because a voter does not answer: the leader removes that voter first | `clean-stop.5` |
| `PromoteOnly`, `RemoveTwo` | an only voter that retires promotes a caught-up learner; once handed over, the leaver is removed from two voters | `clean-stop.4` |
| `HandOver` | the leaver hands each group it leads to a voter that does not say retiring and answers | `handback.2`, `planner-hints.6`, `meta-members.1` |
| `Write` | a write reaches a leader; refused in a hand-over (slice 1's `moved`), by a stopping leader (2.7), and by a leader that appended its own removal | `clean-stop.6`, `line:stop-takes-no-ask` |
| `GoAsk`, `GoAnswer`, `GoTake` | the leaver asks each group's leader; the leader says yes once, in its view, nothing is in flight, the voters left that answer it are a majority, they hold every committed entry, and the leaver is out of the config or no spare can replace it (`Heals`: no placed newcomer and no unplaced spare answers the leader); the yes names the least index the voters left hold | `clean-stop.1`, `.2` |
| `Exit` | the leaver exits once every group it is in said yes, and it leads none | `clean-stop.2` |
| `CrashStop` | at `leave.ms`, a voter whose own copy shows a group it cannot be carried without (no live majority it hears, or no one it hears that could stand in) stops as a crash | `clean-stop.3` |

**The fixes** (`Fix`; see "What the model found"):

| Fix | Its lines | What it does |
|---|---|---|
| `goindex` | `line:fix-go-index` (`GoAgain`, and a guard of `Exit`) | the leaver exits only while its own copy holds no more than the index its yes named; otherwise it drops the yes and asks again |
| `deadask` | `line:fix-dead-on-ask` (a guard of `RemoveDead`) | the leader removes a dead voter for a leave only while the leaver's ask waits at it unanswered |
| `majhold` | `Left` (read by `GoAnswer`'s hold guard and the yes's index) | "the voters left hold every committed entry" is read over the voters left that answer the leader, which the yes already needs to be a majority, and not over each voter left (second reading) |

### Drain.tla

| Action | What it does | Ids |
|---|---|---|
| `Refuse` | a stopping server answers a new ask `moved` (or `no-leader`) | `line:stop-answers-moved` (HEAL 2.7) |
| `RunNew`, `Forward` | a server that does not stop runs a new ask as leader (not in a hand-over), or forwards it to the leader it knows | `line:stop-takes-no-ask`, `line:leader-runs`, `line:hand-over-refuses`, `line:forward-to-leader` |
| `TakeFwd`, `RefuseFwd` | a leader takes a forwarded call only while it does not stop, leads and has no hand-over in flight; otherwise it answers `moved` | `line:stop-takes-no-call` (2.7) |
| `HandOver` | a stopping leader hands a group, by a transfer, to a voter it has not heard say draining, once that group's calls at it have ended | `clean-stop.7`, `planner-hints.6`, `handback.2`, `line:hand-over-after-calls` (2.7) |
| `SayDrained` | a stopping server says drained once it has no ask out and no call running | `line:drained-*` (2.7) |
| `Exit` | a stopping server exits once it leads no group that has a voter not draining, has no ask out (`route-forward.3`'s unknown not met) and no call running or forwarded to it, and, as a follower, need not stay | `clean-stop.7`, `line:no-one-to-hand-to`, `line:exit-after-calls`, `line:follower-stays` |
| `ExitAtMs` | at `leave.ms` each wait ends: it exits, and any call still out through it ends `unknown` | `line:exit-at-ms` |

"Need not stay" (`FollowerFree`, outside the mutated region, read through `Exit`'s guard): as written, a draining follower stays until each group's leader that also says draining says drained or its link closes. The fix `keepmajority` (see "What the model found") makes it: it stays until its leader says drained or its link closes, unless the voters left that do not say draining are a majority without it.

**Ledger ids the task names and where they are.** `clean-stop.1` to `.6`, `meta-members.1`, `.2`, the healing rules (Leave); `clean-stop.7`, `planner-hints.6` (both specs); `route-forward.3` (Drain: the forwarder's `unknown`, and the exit's wait for its answer); `stream-numbers.14` is reached only as a call that ends `unknown`: the hole it leaves in the writer's numbers is the client's, checked by models/call-stream, and not here.

## The properties

### Leave.tla

| Name | What it says | Rules it guards |
|---|---|---|
| `NoLoss` | in every group, the copies that hold the commit index and did not leave for good meet every majority of the committed config | `clean-stop.2`, `.4`, `.5`, healing's holds |
| `KeepCommitted` (action) | no committed entry changes, and the commit index never goes down | the same, and Raft's frame |
| `OneChange` | at most one config or placement entry in flight a group | `line:one-change` |
| `ExitSafe` (action) | a clean exit leaves, in every group the leaver was in, no group led by it, and a committed and a newest config whose voters other than the leaver are a majority | `clean-stop.2`, `.4`, `.5` |
| `NoShrink` (action) | a retiring voter is never removed from three voters | `clean-stop.1` |
| `NoPickRetiring` (action) | a leader that heard the leaver say retiring never newly places, adds or promotes it | `meta-members.2` |
| `NoWriteAfterOwnRemoval` (action) | a leader that appended its own removal takes no write | `clean-stop.6` |
| `NoXferToRetiring` | no hand-over goes to the leaver, or to a machine its leader heard say retiring | `planner-hints.6` |
| `HealSteps` (action; second reading) | a config entry adds only machines the placement names that answer the leader, and makes a voter only of a learner, from three voters to four or from one to two, that holds the commit index and answers now | `healing-self.3`, `.4`, `.14` to `.16`, `learners.3`, `clean-stop.4` |
| `LeadUp` | a leader is up | Raft's frame |
| `NoStuck` | at rest (no calm step can run) with every machine up, or left, or down for good, and every link whole: the leave has ended, every group that has a live majority has a leader, nothing in flight, its log committed, and the leaver is still a voter only if no spare could take its seat | every rule whose loss leaves the leave or the heal waiting (`clean-stop.1` to `.5`, healing) |
| `Settles` | every fair run comes to rest | every rule whose loss loops |

### Drain.tla

| Name | What it says | Rules it guards |
|---|---|---|
| `NoCutOff` | no call ends `unknown` before `leave.ms`, unless a link was cut | 2.7's calls (`line:stop-*`, `line:exit-after-calls`, `line:hand-over-after-calls`, `route-forward.3`'s wait), the drained flag and `line:follower-stays` |
| `NoTakeWhileStopping` (action) | a call starts to run, or is forwarded, only at or by a server that does not say draining | `line:stop-takes-no-ask`, `line:stop-takes-no-call` |
| `NoXferToDraining` (action) | no hand-over starts to a machine its leader heard say draining | `planner-hints.6` |
| `NoXferWithCalls` (action) | a hand-over starts only once the group's calls at its leader have ended | `line:hand-over-after-calls` |
| `DrainedTrue` | a server that says drained has no ask out and no call running | `line:drained-*` |
| `ExitHandsOver` (action; second reading) | a drain that exits before `leave.ms` leads no group that still has a voter that does not stop | `clean-stop.7`, `line:no-one-to-hand-to` |
| `LeadLive` | a leader has not exited and is a voter | the exit's frame |
| `NoStuck` | at rest with every link whole, once every machine in `Stop` has begun its drain: every drain has ended and every call a client sent has its answer; `leave.ms` is a world step that need not come, so a drain that waits for it fails here | `clean-stop.7`, 2.7's "does not wait for one", the drained flag, `line:no-one-to-hand-to` |
| `Settles` | every fair run comes to rest | every rule whose loss loops |

### Reach checks

Each says a goal is never reached; TLC must find it violated.

| Check | Spec | Goal | cfg |
|---|---|---|---|
| `NotLeft` | Leave | a leave finishes | `reach-left` |
| `NotAbsent` | Leave | the leaver gone, still in the config, absent (`.1`) | `reach-absent` |
| `NotSwapped` | Leave | the leaver gone and swapped out for the spare | `reach-swap` |
| `NotLateSwap` | Leave | the absent voter swapped out once a late spare came | `reach-late` |
| `NotDeadRemoved` | Leave | the dead voter removed first and the leave ended (`.5`) | `reach-dead` |
| `NotStoppedBehind` | Leave | a leaver behind a cut stops as a crash at `leave.ms` (`.3`) | `reach-behind` |
| `NotPartStop` | Leave | a leaver stops at `leave.ms` cut off from one group while it hears a majority of the other | `reach-part` |
| `NotDrained` | Drain | a drain finishes before `leave.ms` | `d-reach-drained` |
| `NotAllGone` | Drain | a whole project's stop ends with every server gone, before `leave.ms` (two machines; three) | `d-reach-allgone`, `d-reach-allgone3` |
| `NotFwdAcross` | Drain | a forwarded call answered `done` across a drain | `d-reach-fwd` |

## The reading

Written and committed before any mutant run (V5-62). It may get stricter after a run, never looser.

**The bounds.** Every property bound runs the fixed variant (`Fix = {"goindex", "deadask"}` in Leave, `{"goindex", "deadask", "majhold"}` since the second reading; `{"keepmajority"}` in Drain). One TLC worker, `-Xmx2g`.

| cfg | Spec | The world | Why |
|---|---|---|---|
| `solo` | Leave | 2 machines: 1 the only voter and the leaver, 2 a learner; one write; one cut | `clean-stop.4`, the hand-over |
| `dead` | Leave | 3 machines, one group led by 2; machine 3 may crash for good; one write | `clean-stop.5` |
| `absent` | Leave | 3 machines, no spare; one write; one cut | `clean-stop.1`, `.2`, `.3`: the leaver stays absent |
| `lead` | Leave | as `absent`, the leaver leads | the hand-over, `.6` |
| `spare` | Leave | 4 machines, one a spare; no write, no cut | the swap, small (a mutant bound) |
| `spare-crash` | Leave | as `spare`, with one crash for good of a machine other than the leaver | a fault while healing runs (second reading) |
| `swap` | Leave | as `spare`, one cut | the swap behind a cut |
| `late` | Leave | 4 machines, the spare starts late; one cut | `.1`: absent until a spare shows up |
| `crash` | Leave | 3 machines; one crash and any restart (the leaver's too); one write; one cut | a stop as a crash and its restart, a crash beside a cut |
| `two` | Leave | 4 machines, two groups, each group's spare in the other; two cuts, of the leaver's links only | the leaver cut off from part of its groups; safety and `NoStuck` only (`Settles` at this size would pass the hour *(reasoned)*) |
| `d-m1` | Drain | `one`, machine 1 (the leader) stops; one call | a roll of a leader, small (a mutant bound) |
| `d-m2` | Drain | `pair`, both stop in any order; one call | a whole project of two, small (a mutant bound) |
| `d-roll` | Drain | as `d-m1` with two calls | a roll of a leader |
| `d-rollf` | Drain | `one`, machine 2 (a follower) stops; two calls; one cut | a roll of a follower behind a cut |
| `d-pair` | Drain | `pair`, both stop in any order; two calls | two servers that each lead a group the other follows |
| `d-pairtog` | Drain | as `d-pair`, both stop in one step | the same with only the pings lagging |
| `d-cut` | Drain | as `d-m2` with one cut | a whole project of two behind a cut |
| `d-whole` | Drain | `one`, all three stop in any order; one call | a whole project of three in one group |
| `d-cross` | Drain | `cross`, all three stop in any order; one call | a whole project of three, two groups; safety and `NoStuck` only |
| `d-tog` | Drain | as `d-cross`, all in one step | the same with only the pings lagging; safety and `NoStuck` only |

**The variants** run beside them, each with the answer it must give: `lv-asis` (`absent`, no fix), `lv-nogoindex` (`absent` without `goindex`), `lv-nodeadask` (`dead` without `deadask`), `lv-nomajhold` (`spare-crash` without `majhold`; second reading), `d-asis-roll`, `d-asis-rollf`, `d-asis-pair`, `d-asis-pairtog`, `d-asis-whole`, `d-asis-cross` (each Drain bound with no fix). The reach checks are in the table above; each runs `Spec` with no fairness.

**The scored models** are the fixed variants. The mutant tool runs Drain on `d-m1` then `d-m2`, and Leave on `solo`, `dead`, `absent` and `spare`, in that order: each takes seconds, and the tool runs TLC once a site and once a mutant on each bound, with graph dumps for the equivalence check. The bigger bounds are for the properties.

**The tool's settings.** Cap: the tool's factor 10, per bound. Per-run limit: `--limit 600`. One worker (`--workers 1`), `JAVA_MEM=-Xmx2g`. The bar: 85 % on the whole score, strict as the tool counts it (V5-62, DEV-03, DEV-10 (c) and (d)).

**The tool's twelve choices** are as [models/tools/README.md](../tools/README.md) "Choices where V5-62 says nothing" gives them, with no change here: (1) a site whose drop is ill-formed or unbounded is not a rule; (2) a drop that ends tlc-failed or timeout is unfinished, and the line starts `FAIL`; (3) Java's and TLC's own failures are tlc-failed; (4) a rule's flip or swap that is ill-formed, unbounded, timed out or tlc-failed stays in the denominator, not caught; (5) a rule's own drop is one of its mutants, and the bar is read on the whole; (6) a `later` tag is accepted only if its drop is equivalent on every bound; (7) a mutant runs on each bound until one catches it; (8) equivalence compares first states, states and steps, stuttering left out; (9) swaps only inside one update's ordered list; (10) every kind of property failure counts as caught, but a temporal one in a run that hit the cap is unbounded; (11) a tag covers the sites that start on its line, and text no site covers is a note; (12) the cap is per bound, with one worker.

**Lines tagged `env`.** Leave: `Write`'s budget, its leader, its entry and its count (a write is the world's; its refusals are rules); `GoAsk`'s and `GoAnswer`'s link (a message needs its link); `GoAnswer`'s "the leader heard the retiring ping" (sent first on the same link, so it came first); `GoAgain`'s `"goindex" \in Fix` (the variant's switch). Drain: each `cl[i].st = "new"` and `ph[s] # "gone"` (a client's ask reaches a live server), `Forward`'s link, and `HandOver`'s target alive and linked. No line is tagged `later`: every rule here is slice 2's.

**The tool's notes** (from `sites`, before any run). Leave: two, the calls of `GoDown` in `Exit` and `CrashStop`; Drain: two, the calls of `GoOut` in `Exit` and `ExitAtMs`. Each stays as it is: `GoDown` and `GoOut` are what a process going away does (its groups lose it as leader, its messages are lost, its calls end), shared with the world's crash; the design's rules are the guards on when it may go, which are sites.

**What is not mutated, and why.** `FollowerFree` (Drain) is a definition of disjunctions outside the region: the tool mutates `/\` bullets only, and its whole is one guard of `Exit` (`line:follower-stays`), whose drop is a site. Raft, the pings and the world are outside the regions.

**Sites that cannot be rules here, said before the run.** With one leaver, the only machine that says retiring is the leaver, so Leave's `HandOver` guard `~Ret(l, t)` and `Carry`'s "one could stand in" should come out equivalent *(reasoned)*; Leave's mutant bounds have no late machine and no restart. Each such site is listed after the run with its class.

**The second reading** (written after the first mutant runs, before the second; stricter, never looser). The first run of Drain ended `ok` at 23 of 23 (`results/first-reading/mutants-drain/`), but `Exit`'s guard `line:no-one-to-hand-to` survived its drop: a stopping leader that exits without handing its group to a voter that stays broke no property, since a group with no leader costs nothing in this frame. The first run of Leave was stopped after 29 of its 101 sites (`results/first-reading/leave-ablation-stopped.txt`): healing's own rules there (`healing-self.4`, `.15`'s "adds the placed", `.16`, `learners.3`) survived their drops, since no property read them. And a stricter bound written for them, `spare` with a crash while healing runs, showed two errors in the model's own frame and one gap in the design, before any mutant ran on it:
- *The frame*: the leader's "a spare can replace the leaver" (`Heals`) held while the placement left the leaver out, also once the spare it names had died, so the leave waited for ever; it now holds only while a placed newcomer or an unplaced spare answers the leader. And a copy whose newest config entry removes it, not yet committed, could not stand for election, so with the leader dead before that entry committed no one could win; it now may, as in the port, where a config takes effect once applied.
- *The design*: with a voter of the new config dead after the leaver's removal, "the voters left ... hold every committed entry", read over each voter left, never holds again, and neither `.3` nor `.5` ends the leave (`lv-nomajhold`, "What the model found", 4). The fix `majhold` joins the fixed variant.

So the second reading adds `HealSteps` (Leave, an action property: a config entry adds only placed machines that answer the leader; it makes a voter only of a learner, from three voters to four or from one to two, that holds the commit index and answers now; `healing-self.3`, `.4`, `.14` to `.16`, `learners.3`, `clean-stop.4`) and `ExitHandsOver` (Drain, an action property: a drain that exits before `leave.ms` leads no group that still has a voter that does not stop; `clean-stop.7`) to every bound and variant, adds the bound `spare-crash` (`spare` with one crash for good, 21,860 states, 35 s *(measured)*) and the variant `lv-nomajhold`, and keeps everything else: the mutant bounds and their order, the cap, the limit, one worker, `-Xmx2g`, the bar and the choices. `spare-crash` is not a mutant bound: at 35 s a run it would make the Leave run several hours. The second runs go to `results/mutants-drain/` and `results/mutants-leave/`, and the bar is read on them.

## The runs

`./run.sh big`, one TLC worker, `-Xmx2g`, TLC 2026.12.16; one line a run in `results/runs.txt` (the small bounds alone: `results/runs-small.txt`), and each failing run's trace in `results/traces/`. Every run ends as the reading says it must *(checked)*; the counts and times are *(measured)* on a shared machine. The biggest bound, `two`, takes 34 minutes, under the hour.

| run | spec | result | distinct states | depth | seconds |
|---|---|---|---|---|---|
| `solo` | Leave | every property holds | 1,211 | 21 | 1 |
| `dead` | Leave | every property holds | 1,627 | 20 | 3 |
| `absent` | Leave | every property holds | 4,226 | 23 | 6 |
| `lead` | Leave | every property holds | 11,276 | 25 | 14 |
| `spare` | Leave | every property holds | 2,633 | 26 | 6 |
| `spare-crash` | Leave | every property holds | 21,860 | 29 | 33 |
| `lv-asis` | Leave | `ExitSafe` fails, a 10-state trace | 870 | 10 | 2 |
| `lv-nogoindex` | Leave | `NoLoss` fails, a 10-state trace | 813 | 10 | 2 |
| `lv-nodeadask` | Leave | `ExitSafe` fails, a 10-state trace | 871 | 10 | 2 |
| `lv-nomajhold` | Leave | `NoStuck` fails, a 21-state trace | 13,691 | 21 | 18 |
| `reach-left` | Leave | reached: `NotLeft` fails, a 7-state trace | 238 | 7 | 0 |
| `reach-absent` | Leave | reached: `NotAbsent` fails, a 7-state trace | 238 | 7 | 0 |
| `reach-swap` | Leave | reached: `NotSwapped` fails, a 21-state trace | 22,875 | 21 | 4 |
| `reach-late` | Leave | reached: `NotLateSwap` fails, a 14-state trace | 6,525 | 14 | 3 |
| `reach-dead` | Leave | reached: `NotDeadRemoved` fails, a 14-state trace | 1,372 | 14 | 1 |
| `reach-behind` | Leave | reached: `NotStoppedBehind` fails, a 6-state trace | 584 | 6 | 1 |
| `reach-part` | Leave | reached: `NotPartStop` fails, a 6-state trace | 363 | 6 | 0 |
| `d-m1` | Drain | every property holds | 1,070 | 12 | 2 |
| `d-m2` | Drain | every property holds | 11,558 | 19 | 4 |
| `d-roll` | Drain | every property holds | 15,622 | 16 | 5 |
| `d-rollf` | Drain | every property holds | 17,543 | 17 | 5 |
| `d-pair` | Drain | every property holds | 90,841 | 23 | 27 |
| `d-pairtog` | Drain | every property holds | 62,629 | 21 | 22 |
| `d-cut` | Drain | every property holds | 52,787 | 21 | 15 |
| `d-whole` | Drain | every property holds | 479,358 | 23 | 107 |
| `d-asis-roll` | Drain | every property holds | 15,622 | 16 | 5 |
| `d-asis-rollf` | Drain | every property holds | 17,543 | 17 | 4 |
| `d-asis-pair` | Drain | `NoCutOff` fails, a 7-state trace | 2,474 | 7 | 2 |
| `d-asis-pairtog` | Drain | `NoCutOff` fails, a 7-state trace | 1,913 | 7 | 2 |
| `d-asis-whole` | Drain | `NoCutOff` fails, a 6-state trace | 1,748 | 6 | 1 |
| `d-asis-cross` | Drain | `NoCutOff` fails, a 8-state trace | 18,743 | 8 | 2 |
| `d-reach-drained` | Drain | reached: `NotDrained` fails, a 5-state trace | 310 | 5 | 1 |
| `d-reach-allgone` | Drain | reached: `NotAllGone` fails, a 6-state trace | 1,922 | 6 | 0 |
| `d-reach-allgone3` | Drain | reached: `NotAllGone` fails, a 7-state trace | 15,869 | 7 | 1 |
| `d-reach-fwd` | Drain | reached: `NotFwdAcross` fails, a 6-state trace | 1,090 | 6 | 1 |
| `swap` | Leave | every property holds | 69,008 | 39 | 128 |
| `late` | Leave | every property holds | 82,732 | 40 | 145 |
| `crash` | Leave | every property holds | 166,227 | 39 | 183 |
| `d-cross` | Drain | every property holds | 2,540,871 | 26 | 145 |
| `d-tog` | Drain | every property holds | 1,374,884 | 23 | 80 |
| `two` | Leave | every property holds | 3,135,542 | 49 | 2031 |

Under the first reading, before the frame's two fixes and `majhold`, the small bounds gave the same answers, `spare` with 1,753 states (`git log` of `results/runs-small.txt`).

## The mutants

Run by `./run.sh mutants`, with the settings of "The reading"; the tool's last lines are in `results/mutants-last-lines.txt`. Both specs pass the bar. The first runs, under the first reading, are kept in `results/first-reading/`.

**Drain** (`results/mutants-drain/`), the tool's last line:

```
ok mutants Drain: rules 24, made 24, equivalent 0, frame-dead 0, caught 24 of 24 (100.0 %), bar 85 %; flips and swaps 0 of 0 (-)
```

Every rule's drop is caught. `Exit`'s `line:no-one-to-hand-to`, which survived in the first run, is a rule now (`ExitHandsOver`). The tool made no flip or swap: no rule here is a comparison it flips, or an update with an ordered list. The sites that are not rules, with the decision on each:

| site | line | class | decision |
|---|---|---|---|
| s03, s04 | `Refuse`: `ph[s] = "drain"`, its `moved` | survived | kept. A `moved` answer is always safe, and a call left `new` counts as done at rest: the client's resend is models/call-stream's, so no property here asks that a call be taken |
| s10 | `RunNew`'s update | survived | kept, the same: a leader that never takes a new call breaks nothing here |
| s16 | `Forward`'s update | survived | kept, the same |
| s23 | `RefuseFwd`'s guard | survived | kept, the same: a leader may always answer `moved` |
| s27 | `HandOver`'s `xfer[g] = 0` | survived | kept. A second hand-over over one in flight only changes the target, and both targets pass `planner-hints.6` and the calls' guard |
| s09, s19, s20 | `RunNew`, `TakeFwd`: "leads", "no hand-over in flight" | equivalent | kept. On these bounds a hand-over starts, and leadership moves, only once its holder drains, and a draining server already fails the guard `ph = "run"` beside these |
| s14, s17, s22 | `Forward`'s "a leader to forward to"; `TakeFwd`, `RefuseFwd`: "a forwarded call" | ill-formed | kept. Each is a type guard: without it the action reads `ph[0]` |

The tool's notes, two, as said before the run: the calls of `GoOut` in `Exit` (line 188) and `ExitAtMs` (line 196). Decision: unchanged, as the reading says.

**Leave** (`results/mutants-leave/`), the tool's last line:

```
ok mutants Leave: rules 46, made 51, equivalent 0, frame-dead 0, caught 50 of 51 (98.0 %), bar 85 %; flips and swaps 4 of 5 (80.0 %)
```

Of 110 sites, 46 are rules and 8 are `env`; of Drain's 44, 24 and 8. `HealSteps` made rules of what survived in the first run: `AddLearner`'s `s \in Plc(g)` and `Ans(l, s)`, `Promote`'s `Cardinality(Vot(g)) = 3` and `Hold(g, s) >= cmt[g]`, and `PromoteOnly`'s `Ans` and hold. The one flip that survived is `PromoteOnly`'s hold, `>=` to `>` (s052): an only voter commits each entry at once, so its learner never holds more than the commit index, the promotion never comes, and the leaver stops as a crash at `leave.ms` instead, which no property here tells from an exit (below). The sites that are not rules, by class, with the decision on each:

| sites | class | decision |
|---|---|---|
| s006, s014, s020, s031, s041 (`Place`'s "said retiring, or gone", `AddLearner`'s "not a member yet", `Promote`'s "a learner", `Remove`'s "not placed", `RemoveDead`'s "a voter") | unbounded | kept. Each drop lets a config or a placement grow with no end, past the cap; choice (1) does not count it |
| s001, s005, s008, s009, s018, s022 to s024, s027, s030, s032, s035, s040, s042, s043, s045, s048 to s050, s057, s062, s064, s066, s072, s073, s077, s084, s085, s094, s098, s103, s108 | equivalent | kept. Each follows from the others on these bounds: one leaver, so only it says retiring (as said before the run for `HandOver`'s `~Ret`); one log a group, so the `l = ldr[g]` of a healing step does not show in the state; no cut or crash on `spare`, so every machine answers there; every group is the leaver's; only a stopping leaver has an ask out; with `goindex`, `Exit`'s "a yes from every group" follows from the index check beside it |
| s003, s054 (`Place`, `RemoveTwo`: "the leader") | survived | kept. Only a leader appends in Raft, which is outside the region; in this one-log model another machine's append is the same append |
| s033 (`Remove`'s "the others hold every committed entry", `healing-self.12`) | survived | kept. One change at a time keeps the overlap of majorities whatever the others hold; the rule is for speed (the new config commits at once), which no property reads |
| s090 (`GoAnswer`'s "the voters left hold every committed entry", `clean-stop.2`) | survived | kept. With `goindex` the yes's index does this check's work: the leaver exits only while it holds no more than the voters left. A remark for HEAL 2.7, not a failure: with the index, this check can go |
| s002, s107, s109, s110 (`Carry`'s "one could stand in"; `CrashStop`'s "at `leave.ms`", "a voter there", "nothing can carry it"), s091 (`GoAnswer`'s `clean-stop.1`), s047, s053, s058, s059 and the flip s052 (`PromoteOnly`, `RemoveTwo`: `clean-stop.4`), s037, s038 (`RemoveDead`'s "at `leave.ms`", "a leave": `clean-stop.5`), s063, s065 (`HandOver`'s "a stopping leader", "to another voter"), s071 (`Write`'s "a stopping leader takes no write"), s080 (`GoAsk`'s "not itself") | survived | kept, and a gap said here. These rules are about what a group is left with, not about loss: a stop as a crash, an exit as a voter while a spare could take the seat, a removal before it is needed, a hand-over to a learner, all keep every committed entry and one change at a time. `leave.ms` is a fair step here, so every leave ends, by an exit or by a stop as a crash, and `NoStuck` cannot tell the two apart. A next reading would add a property that, with every link whole and no crash, the leaver exits before `leave.ms` and leaves each group three voters when a spare was there. `Carry`'s "one could stand in", said before the run to come out equivalent, survived instead: in `solo` it is what makes an only voter stop at `leave.ms` rather than wait. `Write`'s guard is the call rule that Drain checks (`NoTakeWhileStopping`) |

The tool's notes, two, as said before the run: the calls of `GoDown` in `Exit` (line 312) and `CrashStop` (line 323). Decision: unchanged, as the reading says.

## What the model found

Four findings against the design as HEAL 2.7 writes it. Each has a trace in `results/traces/`, a fix the model runs as a named variant, and the fixed variant holds on every bound. The fixes are suggestions; HEAL.md is not changed here.

**1. The leaver's yes goes stale as it keeps taking entries** (HEAL 2.7, "A leave"; `clean-stop.2`; `lv-nogoindex`, `NoLoss`, 10 states) *(checked)*. With no spare, the leaver stays a voter, absent, so it keeps taking the leader's appends while it waits to exit. The leader's yes is right when it is given: the voters left can commit and hold every committed entry. Then a write comes, the leaver takes it and answers, and exits. The leader commits the write on the leaver's answer and its own: a write committed on two copies, one of which has left for good. One more crash and it is lost. A check of `clean-stop.2` at the moment of the exit, with global facts, passes too: the write was not committed yet. So the words "hold every committed entry" are not enough. *Suggested*: the leaver's yes names the least index the voters left hold, and the leaver exits only while its own copy holds no more than that; if it holds more, it drops the yes and asks again (`goindex`). In the ledger's words, `clean-stop.2` would say "hold every entry the leaver holds". (A leaver that stops answering appends once it has its yes is the same fix seen from the leader's side.)

**2. `clean-stop.5`'s removal can come after the yes** (HEAL 2.7; `clean-stop.5` against `.2`; `lv-nodeadask`, `ExitSafe`, 10 states; also `lv-asis`) *(checked)*. The leader said yes to the leaver while all three voters answered. Then a voter crashes (or its link to the leader is cut), `leave.ms` passes, and the leader, which still hears the leaver say retiring and sees that the voters left cannot commit without it, removes the dead voter: the config becomes the leader and the leaver. The leaver exits on the yes it already holds. Now the group's config has two voters and one of them has left for good: it can never commit again. The leaver cannot see the removal in time: it may not hold the new config entry yet. *Suggested*: the leader removes a dead voter for a leave only while the leaver's ask waits at it unanswered, that is, only for a leave it cannot answer yes (`deadask`). This is how `clean-stop.5`'s own words, "a leave that ... cannot finish", read once the leave is an ask.

**3. A whole project drained together cuts off a call** (HEAL 2.7, "A whole project stops at once"; `clean-stop.7`, `planner-hints.6`; `d-asis-pairtog`, `NoCutOff`, 7 states; also `d-asis-pair`, `d-asis-whole`, `d-asis-cross`) *(checked)*. A draining follower stays only for a leader "that also drains", and it reads that from the leader's pings. Pings lag. In the case HEAL names, two servers that each lead a group the other follows, both told to stop in the same step: server 2 has not yet heard server 1 say draining, so it hands its group to 1 (`planner-hints.6` is kept: 2 has not heard it), and then, as a follower whose leader does not say draining, exits at once. Server 1 runs a call that needs 2's vote. It can no longer commit; 1 steps down, and the call ends `unknown` before `leave.ms`. With three machines the same happens once both followers of a group exit before they hear their leader drain. A roll of one server passes as written (`d-asis-roll`, `d-asis-rollf`). *Suggested*: a draining follower stays until each group's leader says drained or its link closes, unless the voters left that do not say draining are a majority without it (`keepmajority`). A roll still exits at once; a whole-project stop waits for the drained flags, as 2.7 meant. The cost *(reasoned)*: when a drain would leave a group without a majority of voters that stay, as in a roll of a two-machine project or a drain of two voters of three while the leader stays, the drainer now waits for `leave.ms` and then exits as before.

**4. A dead voter of the new config holds the leave for ever** (HEAL 2.7, "A leave"; `clean-stop.2`, with `.3` and `.5`; `lv-nomajhold`, `NoStuck`, 21 states) *(checked)*. A spare joins, becomes a voter, and the leaver's removal commits on the leader and one other voter; the new voter holds every entry but that last one. Then it crashes for good, after `leave.ms`. Now "the voters left ... hold every committed entry" can never hold again, so the leader never says yes. `.5` does not apply: the leaver is no longer a voter. `.3` does not apply either: in the leaver's view its group can carry on, as it can. So the leaver neither exits nor stops, with two of three voters live and nothing in flight. In the port a dead voter is replaced once it is gone past `evict.after` *(reasoned)*, but only if a spare is left; here none is, so the leave waits for ever. *Suggested*: read "hold every committed entry" over the voters left that answer the leader, which the yes already needs to be a majority (`majhold`). That is what safety needs: an entry the leaver holds is then on a majority that stays.

**Two errors in the model's own frame** were found and fixed in the second reading (see "The reading"); they are not findings against the design.

## What it leaves out

- **One leaver.** A second leave at once, and a leave beside a retire hint and a crash together (LAYERS 8.9's owed bound), are not run: with one leaver the retiring checks on other machines cannot bite *(reasoned)*.
- **The leave's calls.** HEAL 2.7's call rules hold for a leave as for a drain; Drain.tla checks them on drains, and Leave.tla has only the stopping leader's refusal of a new write. A leaver's exit also waits for its calls (2.7); that wait is the same line as the drain's *(reasoned)*.
- **Raft's terms and messages.** One leader at a time, one log, an exchange as one step (Leave); no election, no log (Drain). Split votes, two leaders in two terms, and appends that arrive late are not modelled.
- **Gone.** A machine is gone to a leader only once it left for good; a machine that crashed for good is never gone, so healing never replaces a dead voter here (that is the heal model's, HEAL 5.2 items 3 and 5). `RemoveDead`'s "dead" is a voter that does not answer the leader now.
- **The exit is one step.** A server decides and exits at once, and its link closes at once. Two servers deciding in the same instant, each on the other's last ping, are not modelled.
- **Pings reach every linked machine at once** (Drain), so two receivers never hear one sender differently while their links are whole.
- **What a group is left with.** The properties read loss, one change at a time, the exit's conditions and that the leave ends; `leave.ms` is a fair step, so a leave that cannot exit ends by a stop as a crash, and nothing here tells the two apart. So `clean-stop.1`, `.3`, `.4` and `.5`'s timing, which keep a group at three voters and working, are in the model but not scored ("The mutants", Leave) *(checked)*.
- **A call's own resend.** Drain counts a call that no server took as done at rest; no property asks that a call be taken, so the refusals are not scored ("The mutants", Drain) *(checked)*.
- **Writes by number, holes and the client's resend** (`stream-numbers.14`): the client's side, models/call-stream's.

## The third reading

Written and committed before its mutants run (V5-62). It may get stricter after a run, never looser. It adds a third spec, [Steady.tla](Steady.tla), and its bounds (`s-*.cfg`). Leave.tla, Drain.tla, their bounds, their results and their scores stay as the first two readings left them.

### The question

1. **A leave under steady writes** (HEAL 7.2 item 15, with 2.7). The leader's yes names the least index the voters left hold (`goindex`), and the leaver goes only while its own copy holds no more. A leaver that stays a voter (no spare) or a learner keeps taking the leader's appends while it waits. If writes never stop, its copy may be past each yes's index by the time the yes comes, so it drops every yes and the leave never ends. Leave.tla gives each run a budget of writes (`MaxW`), so it never meets this. Does a leave end when writes never stop? The page leans to a fix, *the lean*: once a leaver has dropped a yes, its copy takes no append past its log's end until a yes comes or `again.ms` passes. Does the lean keep every safety property, does it make the leave end, and what does it cost the group?
2. **What a group is left with.** Most of the second reading's survivors were `clean-stop.1`, `.3`, `.4` and `.5`'s timing: they keep a group at three voters and working, and no property read that ("The mutants", above). Which properties read it, so the mutants on those lines count?

### The world: what changes from Leave.tla

Steady.tla is Leave.tla rule for rule: the same lines in the region, with the same ids. These things change.

- **Writes never stop.** A write may come at any step while its leader takes writes, with no budget (`Writes`). `Write` is weakly fair, so writes keep coming. `MaxW` is gone, and so is `Settles`: with writes that never stop, no run comes to rest.
- **The window that keeps it finite** (`Norm`, outside the region). Every read of an index in the spec is an order between two indexes (a copy's hold, the commit index, the log's end, the index a yes names), or the config or placement entry last at or before one. So a write entry that no index sits on can be merged away, and every index above it moved down by one, and every guard and every property reads the same. `Norm` merges every such entry in one step, and sets the leader's own hold, which nothing reads while it leads (`Hold` reads the log's end), to the log's end. Every other step runs only from a state with nothing to merge (`Canon`). *Why it is sound* *(reasoned)*: no index sits on a merged entry, so no two indexes change order, and a write is never a config or a placement, so "the last config at or before" names the same entry. So a merged state enables the same steps as the state it stands for, each to the merge of the same next state, and breaks the same properties: the merge is a bisimulation. Fairness reads only which steps are enabled and taken, so it carries over too. The log then holds at most one write entry for each index, besides its configs and placements, so it stays finite while writes never stop. This is the smallest sound form: it keeps exactly the entries some index names. Keeping only the last k entries, or counting the index mod k, would cut an entry that an index still names (a copy far behind) and change what a guard reads. The action properties that compare the log across a step leave the merge step out.
- **The clients' window** (`Window`, the world's, `\* env`). In three worlds (`pair`, `spare`, `lrn3`) a write comes only while no entry waits uncommitted, as from clients that wait for each answer. Writes still never stop; they just come in fewer orders. It keeps those worlds under the hour. The worlds that read item 15 itself (`three`, `learner`, `solo`, `absent`, `dead`, `lead`, `crash`) have no window.
- **The lean** (`"lean"` and `"again"` in `Fix`). Once the leaver drops a yes (`GoAgain`), its copy of that group holds (`held`): it takes no append (`Takes`, read by Raft's `Replicate`). The hold ends when `again.ms` passes (`AgainMs`), and when the leaver goes. A yes does not end it: a group whose yes the leaver holds keeps holding while the leaver waits on its other groups, since the next append would drop that yes again. The page's "until a yes comes" runs as a variant, `liftyes`. A restart of the leaver after a stop as a crash clears its holds.
- **Time** (`Timed`). Each timer is read as "longer than what it waits for, when nothing is wrong":
  - `again.ms` outlasts a yes's round trip. So it passes only while the hold keeps the group from committing (`Stalled`: an entry waits, and the voters of the leader's newest config that hold it, or that answer and would take it with the leaver held, are not a majority). While the group commits on the others, the next yes comes first.
  - `leave.ms` outlasts a leave when nothing is wrong. So it passes only while the leave is held up: none of the leave's own steps can run, no ping is on its way, no learner that answers its leader is catching up (a promotion waits on it), and no config or placement entry waits on copies that answer and take appends (it would commit within a round trip). Raft's other steps are not waited on: under steady writes they never end.
  - Untimed (`Timed = FALSE`, the `s-u-*` bounds): each timer may pass at any step after its start, as in Leave.tla. These bounds check safety and `NoStuck` in every order of the timers.
- **Fairness** (`FairSpec`). Leave.tla's, with `Write` and a cut's heal weakly fair, and four steps strongly fair: the leader's healing changes (`Heal`), the yes (`GoAnswer`, one formula a group), `again.ms` and `leave.ms`. Under steady writes each of these may be possible only at moments: a learner holds the commit index between two commits, and so do the voters left. Weak fairness would let a run miss every such moment. Strong fairness says that a leader that checks at each answer finds one. Each group's ask and answer are fair on their own (a group has one in flight at most), so one group's messages cannot starve another's. Crashes, cuts and the leave's start are never fair. A machine in `Back` (only `s-crash` has any) starts again in the end; a crash for good is the worlds with `Back` empty. Two other forms, each for variants: `FairWeak`, with the yes only weakly fair (a check that may miss every moment), and `FairStay`, where a machine down may stay down.
- **Shapes.** Leave's `one` and `solo`, and two new: `pair` (two groups, both on machines 1 to 3, led by 2 and 3: the leaver waits on two groups, with no spare in either) and `lrn3` (one group on machines 2 to 4, machine 1 a learner and the leaver: a leave with three voters left).
- `fault` notes whether a link was cut or a machine crashed in the run; the new properties read it.

### The rules

The region is Leave.tla's, with these lines added:

| Line | Where | What it does |
|---|---|---|
| `line:lean-takes-no-append` | `Takes`, read by `Replicate` | a copy the leaver holds takes no append |
| `line:lean-holds` | `GoAgain`'s update of `held` | the leaver's copy holds once it dropped a yes (with `"lean"` in `Fix`) |
| `line:lean-again` | `AgainMs`, two lines | at `again.ms` a hold ends |
| `\* env` | `Write`'s `Window` | the clients' window |
| `\* env` | `AgainMs`'s `"again" \in Fix` and `Timed => Stalled(g)` | the variant's switch, and the timer, which is the world's |

`Write`'s budget line (`nw < MaxW`) is gone; `Writes` takes its place, `\* env`. `GoAnswer`'s hold line reads `"nohold" \notin Fix => ...`: with no `nohold` in `Fix` it is Leave's line.

| Variant | Where | What it does |
|---|---|---|
| no lean (`Fix` as the second reading's) | | item 15 as the page has it |
| `lean` without `again` | | the hold never ends |
| `liftyes` | `LiftAtYes`, outside the region | a yes taken also ends the hold (the page's "until a yes comes") |
| `nohold` | `GoAnswer`'s hold line | the yes does not ask that the voters left hold every committed entry |

### The properties

All of Leave.tla's but `Settles`, read the same way, on every bound. `NoStuck` is Leave's: at a moment when no calm step can run (writes are the world's, so such moments come between writes), with every machine up and every link whole, the leave has ended and every group is whole. New:

| Name | What it says | Rules it guards |
|---|---|---|
| `LeaveEnds` (temporal) | on every fair run, writes never stopping, a leave that has begun ends: by an exit, or by a stop as a crash | `clean-stop.2` (the ask, the yes, the exit, `goindex`), the lean's lines, `.3` to `.5`, healing |
| `CalmThree` (action) | in a run with no cut and no crash, the leaver exits as a voter of a group only while no machine outside that group's voters is running, so no spare could have taken its seat | `clean-stop.1` (`GoAnswer`'s "healed, or no spare"), healing's steps, `clean-stop.4` (an only voter promotes its learner first) |
| `CalmExit` | in a run with no cut and no crash, the leaver never stops as a crash | `clean-stop.3` (`CrashStop`, `Carry`), `clean-stop.4` (`PromoteOnly`) |
| `CalmLead` | in a run with no cut and no crash, every group has a leader at every step | `clean-stop.4`'s order (hand over, then be removed), `line:hands-every-group-away` |
| `StopLate` | the leaver is down only after `leave.ms` | `clean-stop.3`'s "at `leave.ms`" |
| `RemovedLate` (action) | a voter other than the leaver leaves a config of three voters or fewer only after `leave.ms` | `clean-stop.5`'s "at `leave.ms`", healing's "from four to three" (`healing-self.10`) |

With `NoShrink` (a retiring voter is never removed from three) these read what a group is left with: a leave takes no group below three voters while a spare is up (`NoShrink`, `CalmThree`); a group that had a live majority and a leader keeps both through a calm leave (`CalmExit`, `CalmLead`; `NoLoss` for its entries); `.5`'s removal and `.3`'s stop come only at `leave.ms` (`RemovedLate`, `StopLate`). The calm properties read runs with no fault: after a cut or a crash, a stop as a crash and a removal are the design's own answers, not mistakes.

**Reach checks** (`Spec`, timed, no fairness; TLC must find each violated):

| Check | Goal | cfg |
|---|---|---|
| `NotLeft` | a leave ends by an exit under steady writes | `s-reach-left` |
| `NotHeldLeft` | a leaver that dropped a yes and held exits | `s-reach-heldleft` |
| `NotStalled` | the lean's cost: the leaver holds and the group cannot commit | `s-reach-stall` |
| `NotHeldDone` | a group with its yes taken, holding, while the leaver still waits on the other | `s-reach-helddone` |
| `NotSwapped` | the leaver gone and swapped out for the spare under steady writes | `s-reach-swap` |

### The bounds

Every property bound runs the lean: `Fix = {"goindex", "deadask", "majhold", "lean", "again"}`. The timed bounds (`FairSpec`) check every invariant and property above; the untimed ones (`Spec`) check safety, `StopLate`, `RemovedLate` and `NoStuck` (not `LeaveEnds` nor the calm properties, which read time). One TLC worker, `-Xmx3g`.

| cfg | The world | Why |
|---|---|---|
| `s-three` | 3 machines, one group led by 2, machine 1 leaves; no fault | item 15 itself: a voter with no spare |
| `s-learner` | `solo`: 1 the only voter and the leader, 2 a learner and the leaver; one cut | item 15 for a learner, as the kernel's row |
| `s-solo` | `solo`, 1 the only voter and the leaver; one cut | `.4` under writes: promoting a learner that keeps falling behind |
| `s-solo0` | as `s-solo`, writes off | `.4` small, where the learner never holds more than the commit index (a mutant bound) |
| `s-spare0` | 4 machines, one group on 1 to 3 led by 2, machine 4 a spare; writes off | `.1` small (a mutant bound) |
| `s-m-dead` | as `s-dead`, window one | `.5`, the stall and `again.ms`, small (a mutant bound) |
| `s-m-absent` | as `s-absent`, window one | `.1` to `.3` behind a cut, small |
| `s-dead` | as `s-three`; machine 3 may crash for good | `.5`, the stall and `again.ms` |
| `s-absent` | as `s-three`, with one cut | `.1` to `.3` behind a cut |
| `s-lead` | as `s-absent`, the leaver leads | the hand-over under writes |
| `s-pair` | `pair`, window one | two groups: a group done and holding while the other is not |
| `s-lrn3` | `lrn3`, window one | a leave with three voters left |
| `s-spare` | as `s-spare0` with writes, window one | `.1` and healing under writes |
| `s-crash` | 3 machines; one crash, any machine down starts again in the end (the leaver too); one cut | a stop as a crash and its restart under writes |
| `s-u-absent`, `s-u-dead`, `s-u-crash`, `s-u-spare` | as `s-absent`, `s-dead`, `s-crash`, `s-spare`, untimed | safety and `NoStuck` in every order of the timers |

**The variants**, each with the answer it must give:

| cfg | What | Must |
|---|---|---|
| `s-asis` | `s-three` without the lean (the second reading's fixes only) | fail `LeaveEnds`: item 15 |
| `s-asis-learner` | `s-learner` without the lean | fail `LeaveEnds` |
| `s-noagain` | `s-dead` with the hold and no `again.ms` | fail `NoStuck`: the hold never ends |
| `s-liftyes` | `s-pair`, a yes taken ends the hold | fail `LeaveEnds` |
| `s-lrn3-weak` | `s-lrn3` under `FairWeak` | fail `LeaveEnds`: the hold check holds only at moments |
| `s-lrn3-nohold` | `s-lrn3` under `FairWeak`, with `nohold` | every property holds |
| `s-crash-stay` | `s-crash` under `FairStay` | fail `LeaveEnds`, on the frame (below) |

**A frame matter, found while measuring the bounds, before any mutant ran.** `s-crash` under `FairStay` fails `LeaveEnds` (the variant `s-crash-stay`, its trace kept in `results/traces/`): a cut hides machine 3 from the leader past `leave.ms`, so `.5` removes it, and the entry is not yet committed; the cut heals and 3 takes the entry; then the leader crashes and stays down. No copy can win an election in the model's Raft: 3 counts the votes of its newest config, which no longer holds it, and machine 1, the leaver, needs 3's vote, which 3's longer log refuses. So the group has no leader for good, the leaver's own copy (behind the removal) still shows a group it can be carried without, `.3` never fires, and the leave waits for ever. In the port a config takes effect once applied, so 3 would win in the old config, commit the removal and step down, and the leaver, holding the new config, would stop as a crash at `leave.ms` *(reasoned)*. So the model's Raft hangs here, not the design's leave, and `FairSpec` has the crashed machine start again in the end in `s-crash`. Leave.tla has the same Raft; its properties do not read a leave that never ends with a machine down. This is not scored and not a finding against HEAL.md; "What it leaves out" names it.

### The mutants' settings

- **The scored model**: Steady.tla with the lean (`Fix` as the bounds'). Its sites are scored on its own bounds; Leave's score stays Leave's.
- **The bounds**, in the order they run: `s-learner`, `s-solo`, `s-solo0`, `s-spare0`, `s-m-dead`. Each takes seconds (2 to 16 *(measured)*); the bigger bounds are for the properties. `s-learner` holds item 15 and the lean; `s-solo` and `s-solo0` hold `.3` and `.4`; `s-spare0` holds `.1` and healing; `s-m-dead` holds `.5`, the stall and `again.ms`.
- **The cap**: the tool's factor 10, per bound. **The per-run limit**: `--limit 600`. One worker (`--workers 1`), `JAVA_MEM=-Xmx2g`. **The bar**: 85 % on the whole score, strict as the tool counts it (V5-62, DEV-03, DEV-10 (c) and (d)). The results go to `results/mutants-steady/`.
- **The tool's twelve choices**: as [models/tools/README.md](../tools/README.md) "Choices where V5-62 says nothing" gives them, repeated in "The reading" above, with no change.
- **Lines tagged `env`**: Leave's (`Write`'s leader and entry, `GoAsk`'s and `GoAnswer`'s links, `GoAnswer`'s retiring ping, `GoAgain`'s switch), with `Write`'s budget replaced by `Writes`, and three more: `Write`'s `Window`, `AgainMs`'s switch `"again" \in Fix`, and its `Timed => Stalled(g)`, the timer. No line is tagged `later`.
- **The tool's notes** (from `sites`, before any run): two, the calls of `GoDown` in `Exit` (line 339) and `CrashStop` (line 350), as in Leave. Decision: unchanged, for the second reading's reason.
- **Sites**: 116, of which 106 are to ablate (91 guards, 15 updates) and 10 are `env`. Numbers below are the tool's for Steady.tla.
- **Said before the run.** Caught, and by what: `Takes` (s003) and `GoAgain`'s hold (s103), by `LeaveEnds` on `s-learner`, as `s-asis-learner`; `AgainMs`'s end of the hold (s107), by `NoStuck` on `s-m-dead`, as `s-noagain`; `CrashStop`'s "at `leave.ms`" (s113), by `StopLate` on `s-solo`; `GoAnswer`'s `clean-stop.1` (s092), by `CalmThree` on `s-spare0`; `PromoteOnly`'s update (s054) and the flip of its hold (s053), by `CalmExit` on `s-solo0`; `RemoveTwo`'s "after the hand-over" (s059), by `CalmLead` on `s-solo`; `RemoveDead`'s "at `leave.ms`" (s038), by `RemovedLate` on `s-m-dead`. Not rules, and why: `AgainMs`'s `held[g]` (s105) is equivalent (on a copy that does not hold, `AgainMs` changes nothing); the second reading's equivalents stay equivalent, for its reasons; and these stay survivors: `Carry`'s "one could stand in" (s002; cuts heal, so a leaver that waits behind one breaks nothing), `Place`'s and `RemoveTwo`'s "the leader" (s004, s055; one log), `Remove`'s hold (s034; for speed), `GoAnswer`'s hold (s091; with `goindex` the index does its work, and `s-lrn3-weak` shows what it costs), `CrashStop`'s "a voter there" and "nothing can carry it" (s115, s116; a learner's stop as a crash costs no group anything, and a voter's that the group could carry costs it a voter until a restart, which no property reads), and the lines about order and naming that keep every entry, one change at a time, three voters and a leader: `RemoveDead`'s "a leave" (s039), `PromoteOnly`'s "retires" (s048), `RemoveTwo`'s "said retiring" (s060), `HandOver`'s "a stopping leader" and "to another voter" (s064, s066), `Write`'s "a stopping leader takes no write" (s073; Drain's), `GoAsk`'s "not itself" (s081).
- **The limit, made longer** (written after the first run was stopped, before the scored run; it makes the frame stricter, never looser). The first run, with `--limit 600`, was stopped at its first unfinished site: the drop of `RemoveDead`'s "a voter" (s042) ran past 600 s on `s-m-dead`, growing without end but slowly, since every config entry it adds stays in the log and every step reads the log (`results/third-reading/ablation-stopped.txt`, its first 42 sites). Under the tool's choice 2 such a site is unfinished, and the last line would start `FAIL`. With one worker a run is the same whatever its limit, so the sites that ended there end the same way again. The scored run starts again from the first site with `--limit 3600`, the tool's default; nothing else changes.

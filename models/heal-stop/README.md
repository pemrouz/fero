# A clean stop behind a partition

How it came to be: [the page before 2026-12-23](https://github.com/pemrouz/fero/blob/fef77d86/models/heal-stop/README.md), with each reading's frame, written before its runs.

## The question

A server stops cleanly in two ways ([spec/HEAL.md](../../spec/HEAL.md) 2.7). A **leave** is for good: it says retiring, every group heals around it, and it exits once each group can go on without it. A **drain** is for a while: it says draining, hands its groups away, stays a voter, and exits.

With asks and answers that can be late or lost, links cut and healed, machines that crash, and writes that never stop: does a leave keep every committed entry, change one config at a time, leave each group with three voters and a leader where it can, and end, by an exit or by a stop as a crash at `leave.ms`? Does a drain hand leadership only to machines that stay, cut off no call, and end at once when a whole project stops?

**The verdict: HEAL 2.7 as it now reads, which holds the model's five fixes.** As first written it lost an entry, left a group that could never commit, cut off a call, let a leave wait for ever, and under steady writes let a leave never end. Each has a short trace, and with the five fixes every property holds on every bound:

1. **The yes names an index** (`goindex`, `clean-stop.2`). A leaver that stays a voter keeps taking entries after its yes, so a write can commit on its copy and the leader's alone and leave with it. The yes names the least index the voters left hold, and the leaver exits only while its own copy holds no more; if it holds more, it drops the yes and asks again.
2. **A dead voter is removed for a leave only while its ask waits unanswered** (`deadask`, `clean-stop.5` against `.2`). Removed after the yes, it leaves the leader and the leaver as the group's two voters, one gone for good, and the group never commits again.
3. **A draining follower stays until its leader says drained** (`keepmajority`, `clean-stop.7`), or its link closes, unless the voters that stay are a majority without it. Pings lag, so a follower that has not heard its leader drain would exit under its leader's running call.
4. **"Hold every committed entry" is read over the voters left that answer the leader** (`majhold`, `clean-stop.2`). Over every voter left, a voter of the new config that dies lacking the last entry holds the leave for ever.
5. **A leaver that dropped a yes holds its copy** (`lean`, `clean-stop.2`). Under writes that never stop, the leaver's copy is past each yes's index by the time the yes comes, so it drops every yes. From its first dropped yes its copy takes no append. A yes does not end the hold; `again.ms` does, and it passes only while the group cannot commit without the copy.

How sure it is:

- TLC walked every state of the 41 bounds that must pass, in three specs (below), up to 3,135,542 states, and the 30 variants and reach checks that must fail all do. Each fix's absence fails in 10 to 21 states, and every goal is reached: a leave and a drain finish, a leaver behind a cut stops at `leave.ms`, a whole project's stop ends, a forwarded call is answered across a drain, and under steady writes a held leaver exits and a done group holds while the leaver waits on another.
- The mutant tool catches Drain 24 of 24, Leave 50 of 51 and Steady 55 of 55 of their one-line mistakes, against the bar of 85 % (V5-62, DEV-03).
- What it leaves out is listed at the end. The biggest gaps: one leaver, Raft with one log and no terms, and a drain's pings that reach every linked machine at once.

## The three specs

- [Leave.tla](Leave.tla): the leave (`clean-stop.1` to `.6`, `meta-members.1` and `.2`), the healing steps a leave rides on (HEAL 2.5), the ask and the yes as messages. Writes have a budget (`MaxW`).
- [Drain.tla](Drain.tla): the drain (`clean-stop.7`, `planner-hints.6`), the calls through a stopping server (`route-forward.3`) and a whole project stopped at once, with the pings' drained flag.
- [Steady.tla](Steady.tla): Leave.tla rule for rule, under writes that never stop, with the hold (fix 5) and the properties that read what a group is left with.

`TLA_JAR=<tla2tools.jar> ./run.sh` runs the small bounds, variants and reach checks; `./run.sh big` adds the big bounds; `./run.sh steady` runs Steady's; `./run.sh mutants` runs the mutant tool on all three; `./run.sh NAME...` runs the named checks. One line a run goes to `results/runs-small.txt`, `runs.txt` and `runs-steady.txt`; the mutant tool's summaries are in `results/mutants-drain/`, `mutants-leave/` and `mutants-steady/`.

Each claim below is marked: *(checked)* by TLC on every reachable state of the stated bound, *(measured)* a count or a time from a run here, *(reasoned)* argued and not run.

## The world

**Leave.tla and Steady.tla.** One machine, `Lv`, leaves. One or two groups on three or four machines. Raft is cut down *(reasoned)*: each group has one log, each copy holds a prefix of it, and a copy uses the newest config in its own copy. A voter of its newest config wins an election with a majority of that config that answer it and hold no more than it does. A leader that no majority answers, or that has committed its own removal, steps down. A leader commits the highest index a majority of its newest config holds. One leader at a time. The leave starts with the leaver saying retiring in its pings; as a follower it asks each group's leader whether it may go. The ask and the yes are messages, late in any order, or lost when their link is cut or a machine goes down. The world's steps, never fair: the leave's start, writes, a link cut and its heal, a crash (the disk kept), a restart, a late machine's start, and `leave.ms`.

**What Steady changes.** Writes never stop: a write may come at any step, and `Write` is weakly fair. The log stays finite by a merge (`Norm`): a write entry that no index sits on is merged away and every index above it moves down by one. Every read of an index in the spec is an order between two indexes, or the config last at or before one, so the merge is a bisimulation and fairness carries over *(reasoned)*. In three worlds a write comes only while none waits uncommitted, as from clients that wait for each answer (`Window`). Time (`Timed`): each timer is longer than what it waits for when nothing is wrong. So `again.ms` passes only while the hold keeps the group from committing (`Stalled`), and `leave.ms` only while the leave is held up. The untimed bounds (`s-u-*`) let each timer pass at any step after its start. Four steps are strongly fair (the leader's healing changes, the yes, `again.ms`, `leave.ms`), since under steady writes each may be possible only at moments; a machine in `Back` starts again in the end.

**Drain.tla.** Servers drain; no config changes. A call is one client's ask of one group. Its server answers `moved` if it stops, runs it if it leads, or forwards it to the leader it knows. A call ends `unknown` when the server it went through exits with it out, when its leader loses leadership while it runs, or when its link is cut. Pings carry draining and drained; a round of one server's pings reaches every machine linked to it in one step. `leave.ms` comes only once every stopper has begun.

## The properties

| Property | What it says | Specs |
|---|---|---|
| `NoLoss`, `KeepCommitted` | no committed entry is lost or changed, and the commit index never goes down | Leave, Steady |
| `OneChange` | one config or placement change in flight a group | Leave, Steady |
| `LeadUp` | a leader is up | Leave, Steady |
| `ExitSafe` | a clean exit leaves, in every group the leaver was in, a committed and a newest config whose voters but the leaver are a majority, and no group led by it | Leave, Steady |
| `NoShrink`, `NoPickRetiring`, `NoXferToRetiring` | a retiring voter is never removed from three voters; a leader that heard it say retiring never places, adds, promotes or hands over to it | Leave, Steady |
| `NoWriteAfterOwnRemoval` | a leader that appended its own removal takes no write | Leave, Steady |
| `HealSteps` (action) | a config entry adds only placed machines that answer the leader, and makes a voter only of a caught-up learner | Leave, Steady |
| `NoStuck` | at rest, with every machine up and every link whole, the stop has ended and every group is whole | all three |
| `Settles` (temporal) | every fair run comes to rest | Leave, Drain |
| `LeaveEnds` (temporal) | on every fair run, writes never stopping, a leave that has begun ends | Steady |
| `CalmThree`, `CalmExit`, `CalmLead` | in a run with no cut and no crash: the leaver exits as a voter only while no spare could take its seat; it never stops as a crash; every group has a leader at every step | Steady |
| `StopLate`, `RemovedLate` | a stop as a crash, and a removal from three voters or fewer, come only after `leave.ms` | Steady |
| `NoCutOff` | no call through a stopping server ends `unknown` before `leave.ms` | Drain |
| `NoTakeWhileStopping`, `NoXferToDraining`, `NoXferWithCalls` | a stopping server takes no new call; a hand-over goes to no machine heard draining, and starts only once the group's calls at its leader have ended | Drain |
| `ExitHandsOver`, `DrainedTrue`, `LeadLive` | a drain that exits early leads no group with a voter that stays; drained means no ask out and no call running; a leader leads only while a voter that has not exited | Drain |

**Reach checks** run with no fairness, and TLC must find each goal: a leave ends by an exit, by a stop behind a cut, by a swap for a spare, with a dead voter removed; a drain ends drained, every server of a project goes, a forwarded call is answered across a drain; under steady writes a held leaver exits, a done group holds while the leaver waits on another, and the hold stalls a group.

## The runs

One TLC worker, `-Xmx2g`, TLC 2026.12.16, on a shared machine; `s-crash`, which did not end within the hour its list gives it, ran again with three workers and three hours and passed at 951,560 states in 34 minutes. Every run ends as its frame says it must *(checked)*; counts and times *(measured)*. The full lines are in `results/`.

| Spec | Bounds that pass | Variants that must fail, and fail | Reach checks reached | Biggest |
|---|---|---|---|---|
| Leave | 12 (`solo` to `two`) | `lv-asis`, `lv-nogoindex`, `lv-nodeadask` in 10 states, `lv-nomajhold` in 21 | 7 | `two`, 3,135,542 states, 34 minutes |
| Drain | 10, and `d-asis-roll`, `d-asis-rollf` (a roll of one server passes as written) | `d-asis-pair`, `-pairtog`, `-whole`, `-cross` in 6 to 8 states | 4 | `d-cross`, 2,540,871 states |
| Steady | 18 (`s-three` to `s-u-spare`) | `s-asis`, `s-asis-learner` (no hold) in 19 and 20 states; `s-liftyes` (a yes ends the hold) in 25; `s-noagain` (the hold never ends) in 16; `s-lrn3-weak` (the yes only weakly fair) in 18; `s-crash-stay` (a frame matter, below) in 15 | 5 | `s-u-crash`, 1,064,526 states, 22 minutes |

`s-lrn3-nohold` passes, as it must: without the yes's check that the voters left hold every committed entry, a yes only weakly fair still ends the leave, and safety holds, since the index (fix 1) does the check's work. With the check, a weakly fair yes can miss every moment it holds (`s-lrn3-weak`). So the model reads the yes as strongly fair, a leader that looks at each answer it takes, and HEAL 2.7 asks Node for that; the page keeps the check, as `clean-stop.2`'s words say.

**A frame matter.** `s-crash` with a machine that may stay down (`s-crash-stay`) fails `LeaveEnds`: a removal not yet committed, then the leader crashes for good, and in the model's Raft no copy can win an election, since one counts the votes of a config that left it out and the other needs a vote that a longer log refuses. In the port a config takes effect once applied, so the old config elects and the leaver stops as a crash at `leave.ms` *(reasoned)*. So `s-crash` has its crashed machine start again in the end. It is not a finding against HEAL.

## The mutants

The tool ([models/tools](../tools/README.md)) drops each guard and update of a spec's region alone; a site is a rule if a property then fails, and each rule's mutants (its drop, and its flips and swaps) must be caught. Scored on the small bounds: Drain on `d-m1`, `d-m2`; Leave on `solo`, `dead`, `absent`, `spare`; Steady on `s-learner`, `s-solo`, `s-solo0`, `s-spare0`, `s-m-dead`. One worker, the tool's cap of 10 times a bound's states.

```
ok mutants Drain: rules 24, made 24, equivalent 0, frame-dead 0, caught 24 of 24 (100.0 %), bar 85 %; flips and swaps 0 of 0 (-)
ok mutants Leave: rules 46, made 51, equivalent 0, frame-dead 0, caught 50 of 51 (98.0 %), bar 85 %; flips and swaps 4 of 5 (80.0 %)
ok mutants Steady: rules 50, made 55, equivalent 0, frame-dead 0, caught 55 of 55 (100.0 %), bar 85 %; flips and swaps 5 of 5
```

Leave's one survivor is a flip of `PromoteOnly`'s hold, `>=` to `>`: an only voter commits each entry at once, so its learner never holds more, the promotion never comes, and the leaver stops as a crash instead. Leave's properties cannot tell that from an exit; Steady's `CalmExit` can, and catches it. So do the rest of Leave's survivors about what a group is left with (`clean-stop.1`, `.3`, `.4`, `.5`'s timing): each is a rule in Steady.

Steady's 17 sites that survive are not rules, each said before its run: the leaders' and the leaver's own phases that one leaver and one log make the same (`l = ldr[g]`, `ph[l] = "stop"` and the like); `Carry`'s "one could stand in", since cuts heal; `Remove`'s hold, which is for speed; the yes's hold over the voters left, whose work the index does (`s-lrn3-nohold`); and `CrashStop`'s "a voter there" and "nothing can carry it", since a learner's stop as a crash costs no group anything. Each site the frame named as caught was caught, three by another property than the one it named.

## What it leaves out

- **One leaver.** Two leaves at once are not run; the kernel's drawn world for stops has two.
- **Raft's terms and messages.** One leader at a time, one log, an exchange as one step; in Drain, no election and no log. Split votes, two leaders in two terms and late appends are not modelled.
- **Gone.** A machine is gone to a leader only once it left for good; one that crashed for good is never gone, so healing never replaces a dead voter here (the heal model's).
- **The exit is one step**, and its link closes at once.
- **Pings reach every linked machine at once** (Drain).
- **A call's own resend**: the client's side, models/call-stream's. No property asks that a call be taken.
- **How the kernel reads `again.ms`.** The model lets it pass only while the group cannot commit without the held copy. The kernel reads that as the commit index the appends name standing still for `again.ms` while one offers an entry past it (HEAL 2.7); the rows check it, not this model.

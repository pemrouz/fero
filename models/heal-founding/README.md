# Slice 2's founding models

A model study. No product code. Two TLA+ models of [spec/HEAL.md](../../spec/HEAL.md) 5.2 items 2 and 3, one `.cfg` a bound, [run.sh](run.sh), results in `results/`.

- [HealFound.tla](HealFound.tla): founding through the store (HEAL 2.3), the preferred member (2.2), growth from one voter (2.4), and the directory's machine listing with the dials (LAYERS 8.2 step 9).
- [HealFind.tla](HealFind.tla): finding a resource through the soft directory (2.13; E-51's D1 and fix 2).

Each claim is marked: *(checked)* by TLC on every reachable state at the stated bound, *(measured)* a count or a time from a run here, *(reasoned)* argued and not run.

## The question

Does slice 2's founding, as HEAL.md writes it, keep one id for each resource name, make the home group first and the other groups from its records, grow every group from one voter to three, spread the preferred members, and let a client find the resource through a directory that loses and learns its entries again? And what does `slot-move.22`, a slice 3 rule, change here?

## In short

*(Filled in after the runs; see "The runs", "The mutants" and "What the model found".)*

## The world

**HealFound.** One resource name of one project, machines 1 to N, each a server. Box 1 holds the machines not in `Box2`; every machine's settings name box 1's directory, so a machine on box 1 has settings that name one box (`genesis-conditional-create.7`) and a machine on box 2 does not. Each box has a store, a local folder with one exclusive create (`store-calls.1`). Group 0 is the home group; the size hint asks for G groups. Raft is abstract: a group works while its leader and a majority of its voters are up; a learner catches up (a world step) and then holds the commit index and answers now; Raft elects a voter that is up. The soft directory is box 1's seed: a host (a server of box 1), a table of machine entries, each owned by the link that made it, an older link the host still thinks alive until it notices (20 beats, one world step). The leaders know the machines the directory lists and the members record names; a leader reaches a machine by a dial (`healing-self.17`), and a reached machine that goes down becomes gone after `evict.after` (a world step, `link-pings.3`). The world's faults: a machine that starts late, a crash (of the directory's host too, whose table is then lost), a restart, a cut link to the directory, and stale entries of another project (address 11) or another resource (12).

**HealFind.** One resource, already founded. Copies on some machines; healing moves them (a world step). One or two seed directories, one a box, each with its host and table, as above; every server links to every seed and announces each copy it holds. One client. A dead machine's address can be taken for good by another project's server; a directory can list stale entries of another project (11), another resource (12) or this name under another id (13). The client works in rounds: in one round it tries each address once. A round that finds nothing waits, and the wait ends with a new round once something in the world changed since the round began (`cdirty`, the world's flag): a retry in a world where nothing changed meets the same answers. A cut client link counts as a change, since the copy behind it may still answer.

## The rules

Each rule line in the models carries `\* @rule <id>`; a `line:` name marks a line that carries out a rule and has no id of its own.

**HealFound, founding (2.3).** `Cand`: an opener whose settings name one box (`genesis-conditional-create.7`) writes a candidate id to its own disk while its dir holds none (`.2`). `Put`: only then asks its box's store to create it, only if absent (`.1`, `store-calls.1`). `Found`: after the answer or a restart it founds only if the stored id is its candidate (`.3`), the home group with itself the only voter, the slot table, a first placement naming it alone (`.4`), its share of slots open (`.8`), and a record of each other group naming it as first voter and no preferred member (`growth.5`). `Drop`: another id is stored, so it drops its candidate and adopts the stored id (`.3`, `.5`). `Join`: an opener on another box never asks the store; it adopts the id a resource check names at an address the directory lists, the same project and name (`.6`, `.7`, `soft-directory.8`). `Make`: only the machine a group record names makes that group, once (`growth.5`).

**HealFound, growth (2.4) and the pick (2.2).** `PlacePick`/`PlaceKeep`: a placement of three, or of every listed machine while fewer are listed, written again as machines come, keeping the voters (`growth.1`), of reached machines only (`healing-self.16`), least preferred first (`line:place-order`); the preferred member is picked when none is, or once it left the placement (`handback.5`), and then it is the first voter the placement names (`handback.6`; see "The variants"). `Dial`: a leader dials a machine the directory lists or the members record names (`healing-self.17`), and a gone mark clears when it answers (`link-pings.4`). `AddLearner`: only placed machines, as learners (`healing-self.15`, `.2`, `.16`). `Promote`: only a caught-up learner (`learners.3`), from one voter only once every other placed machine is caught up, so both go back to back (`growth.2`). `StepBack`: two voters, fewer than three live candidates, more than two machines: one voter becomes a learner again (`growth.3`). `DropLearner`: a learner gone to the leader is dropped (`growth.4`). `RecWrite`: a group record written again whenever it differs (`meta-directory.1`). `Open`: `slot-move.22`, a switch (below).

**HealFound, the directory's machine listing (2.13).** `Host`: another server of the box hosts a stopped directory, with an empty table (`soft-directory.6`). `Link`: once it holds the id a server links and announces itself as a machine (`.2`, `.7`), again on every new link (`.3`), taking over an older link's entry (`.11`). `Notice`: an older link silent for 20 beats drops only the entries it made (`.4`).

**HealFind, the directory (2.13).** `Host` (`.6`), `Link` (`.7`), `Announce` (`.1`, `.3`, `.11`), `Withdraw` (`.5`), `Notice` (`.4`), as above, for copies.

**HealFind, the client (2.13).** `Redial`: it tries a member it learned that has not failed in this round (`.9`). `Ask`: once every member it learned has failed, it asks a directory for an address not tried in this round (`.9`). `AskNone`: a round that found nothing waits (`.10`). `Retry`: after the delay, a new round, never given up, trying the members it knew again (`.9`, `.10`). `Keep`: it keeps an address only if the resource check names the same project and resource (`.8`) and the id it took first (`.13`), takes the id from its first check (`.13`) and learns the members (`.9`). `Refuse`: any other answer drops the address, and it tries the next (`.8`). `Learn`: it learns the members again when they change (`.9`), from any copy (`home-records.1`, `.2`).

**Ledger ids not reached.** `soft-directory.12` (a server seen at once on announce: the model has no beats); `handback.1` to `.4` (the hand-back itself: HEAL 5.2's model 5); `meta-directory.1` runs only under `CountFrom = "records"` (E-51 holds it, REC).

### The variants

Four constants pick between the design as written and a fixed variant. Each is a guard or a definition, never a frame change.

| Constant | As written | Fixed variant | Why it is there |
|---|---|---|---|
| `PickRule` | `"voter"`: the pick takes the first voter the placement names (`handback.6`, HEAL 2.2) | `"named"`: the first machine the placement names, least preferred first | when the placement first names three the founder is often the only voter (reasoned) |
| `CountFrom` | `"records"`: growth counts preferred members from the home records, written again by `meta-directory.1` | `"live"`: every pick sees every earlier pick, as if the pick went through the home log (the record written, then taken) | the records lag the picks (reasoned) |
| `GrowFix` | `FALSE`: `growth.2` as written | `TRUE`: from one voter a group promotes to two only while the resource has two machines, or to three back to back | see "What the model found" |
| `SlotRule` | `FALSE`: slice 2 has no `slot-move.22` | `TRUE`: the switch on, the evidence the task asks for | `slot-move.22` is slice 3's; its lines are tagged `later: 3` |

The `GrowFix` row was added while the bounds were sized, after a run on the design as written failed (see "The reading").

## The properties

**HealFound.**

| Name | What it says | Rules it guards |
|---|---|---|
| `OneId` | every machine that holds an id holds box 1's stored id; no machine on box 2 ever holds a candidate, and box 2's store stays empty | `genesis-conditional-create.1` to `.3`, `.5`, `.7`, `store-calls.1` |
| `OneLog` | each group's log is made once | `.3`, `growth.5` |
| `Adopt` (action) | a machine takes an id only while it holds none, and keeps it | `.6` |
| `HomeFirst` (action) | the home group is made with the founder as only voter, the slot table, a placement of the founder alone, and every group record naming the founder as first voter and no preferred member | `.4`, `growth.5` |
| `LeadVoter`, `PrefPlaced`, `PlacedHold` | a leader is a voter; a preferred member is placed; only a machine that holds the id is placed or in a config | `handback.5`, `healing-self.15` to `.17`, `soft-directory.2` |
| `B2B` (action) | from one voter, with three placed, a promotion happens only when the other placed machine is caught up too | `growth.2`, `learners.3` |
| `NoChurn` | at most 12 config changes with no outside event | `growth.2`, `.3`, `healing-self.16` |
| `GrowThree` (in `Rest`) | at rest with every machine up, each group's voters are its placement of three (or of every machine); a working group never rests at two voters while a third machine is known | `growth.1` to `.4` |
| `Spread` (in `Rest`) | at rest with every machine up, no machine is preferred for more groups than an even share, rounded up, plus one | `handback.5`, `.6`, `growth.1`'s order |
| `Table` (in `Rest`) | at rest the directory lists exactly the machines that are up and hold the id, and no stale entry | `soft-directory.2` to `.4`, `.6`, `.7`, `.11` |
| `NoStuck` (in `Rest`) | at rest with every machine up, everything is done: every machine holds the id, every group grown, opened and picked, the directory full | every rule |
| `Settles` | every fair run comes to rest (second reading) | every rule whose loss loops |
| `NoLonelyWrites` | no group holds its slots open at one voter while three machines hold the id | `slot-move.22`'s question; run on its own bounds only |

`Rest` is one invariant, `Quiet => GrowThreeAt /\ SpreadAt /\ TableAt /\ NoStuckAt`, so TLC computes `ENABLED` once a state; `Quiet` is "no calm step can run" (calm: the design's steps and the world's timers, no fault).

`Settles` (both models; added by the second reading): every fair run comes to rest and stays there, `<>[]Quiet` under `FairSpec`, which takes a calm step that can run and changes something; faults are not fair. It fails when calm steps loop, or when a calm step stays able to run but changes nothing, so that the rest properties would never be read. It guards every rule whose loss leaves the design going round.

**HealFind.**

| Name | What it says | Rules it guards |
|---|---|---|
| `NoForeign` (action; E-51's D1) | the client never takes another project's or resource's server, or one with no copy, for its copy, and every link after the first holds the id it took first | `soft-directory.8`, `.13` |
| `RightId` | the id the client holds is the resource's (13 is listed only once it holds one) | `.13` |
| `Finds` (in `Rest`; E-51's FIND and CONN) | at rest, when a directory that answers lists a live copy, or a member the client learned is one, the client holds a live copy, so also while every directory is down | `.8` to `.10`, `home-records.2` |
| `Table` (in `Rest`; E-51's REBUILD) | at rest each directory that answers lists exactly the live copies, and no stale entry | `.1`, `.3` to `.7`, `.11` |
| `NoStuck` (in `Rest`) | at rest with every machine up and a live copy, the client holds one and knows the members | `.9`, `home-records.1` |
| `Settles` | every fair run comes to rest (second reading) | every rule whose loss loops |

**Reach checks** (each says a goal is never reached; TLC must find it violated). HealFound: `NotDone` (small and big), `NotThree`, `NotJoined` (the box-2 machine a voter), `NotSpread` (three different preferred members), `NotRelisted` (done after a crash and a cut), `NotSteppedBack` (`growth.3`), `NotDropped` (`growth.4`). HealFind: `NotFound`, `NotRefound` (after a move), `NotConn` (found while every directory is down), `NotPastForeign` (found while a stale foreign entry is listed), `NotPast13` (refused this name under another id, then found), and `NotRefound` on the big bound.

## The reading

Written and committed before any mutant run (V5-62). It may get stricter after a run, never looser.

**The bounds.**

| cfg | Model | The world | Why |
|---|---|---|---|
| `small` | HealFound | 3 machines on box 1, 1 and 2 at once, 3 later; 2 groups; no fault | the task's small bound: the store race, a late opener that adopts, two groups grown |
| `join` | HealFound | machines 1, 2 on box 1, machine 3 on box 2; stale entries 11 and 12; 2 groups; no fault | across boxes: the join through the directory and the resource check |
| `spread` | HealFound | 3 machines, 3 groups, no fault; `SpreadSchedule`, a constraint: every pick before any learner, then one group grows at a time | the spread bound (`Spread`'s even share plus one bites only from 3 groups) |
| `big` | HealFound | two boxes, machine 3 on box 2 and late, stale 11 and 12, one crash, one cut; 1 group | the task's big bound |
| `big2` | HealFound | `big` with 2 groups, one crash, no cut, no stale entries | a second big bound, if it ends within the hour |
| `find-small` | HealFind | 3 machines, one seed, the copy on 1, stale 11 and 12, one crash, one move | the client's small bound |
| `find-steal` | HealFind | copies on 1 and 2, one crash, an address taken for good, one cut link, one client cut, 13 listed once the client holds its id | D1 with a taken address, `.13` |
| `find-big` | HealFind | two seeds, one a box, stale 11, one crash, one move | the client's big bound: `.7`, a seed's table lost |

The variants and probes run beside them: `aswritten-small`, `aswritten-big`, `aswritten-spread` (all four constants as written), `aswritten-pick`, `aswritten-count` and `aswritten-grow` (one constant as written each); `slot22-off` and `slot22-on` (`NoLonelyWrites`), `slot22-on-props` (every property, the switch on); `find-first13` (a probe: 13 listed from the start).

**The scored model** is the fixed variant (`"named"`, `"live"`, `GrowFix`, `SlotRule` off), as each bound's cfg sets it. The mutant tool runs HealFound on `small` and `join`, and HealFind on `find-small` and `find-steal`: those runs take seconds, and the tool runs TLC once a site and once a mutant on each bound, with graph dumps for the equivalence check. The big bounds and `spread` are run for the properties, not for the mutants.

**The tool's settings.** Cap: the tool's factor 10, per bound, times the model's own distinct states there. Per-run limit: `--limit 600` for HealFound, `--limit 300` for HealFind. One worker (`--workers 1`), `JAVA_MEM=-Xmx3g`. The bar: 85 % on the whole score, strict as the tool counts it (V5-62, DEV-03, DEV-10 (c) and (d)).

**The tool's twelve choices** are as [models/tools/README.md](../tools/README.md) "Choices where V5-62 says nothing" gives them, with no change here: (1) a site whose drop is ill-formed or unbounded is not a rule; (2) a drop that ends tlc-failed or timeout is unfinished, and the line starts `FAIL`; (3) Java's and TLC's own failures are tlc-failed; (4) a rule's flip or swap that is ill-formed, unbounded, timed out or tlc-failed stays in the denominator, not caught; (5) a rule's own drop is one of its mutants, and the bar is read on the whole; (6) a `later` tag is accepted only if its drop is equivalent on every bound; (7) a mutant runs on each bound until one catches it; (8) equivalence compares first states, states and steps, stuttering left out; (9) swaps only inside one update's ordered list; (10) every kind of property failure counts as caught, but a temporal one in a run that hit the cap is unbounded; (11) a tag covers the sites that start on its line, and text no site covers is a note; (12) the cap is per bound, with one worker.

**Lines tagged.** `\* env` marks the world's guards and updates inside the regions: a machine up, a directory up, a group working, the churn counter, the ghost `made`, the `CountFrom` gate of `RecWrite`, and in HealFind the `cdirty` flag. `\* later: 3` marks `Open`'s four lines, `slot-move.22`'s switch: with `SlotRule` off no bound reaches them, which the tool checks.

**The second reading** (written after the first mutant runs, before the second; stricter, never looser). The first run of HealFind ended `ok` with 16 rules, all caught, but 31 of its 57 sites survived their drop and so were not rules; HealFound's first run showed the same in its first sites and was stopped before its score. Most of those survivors drop a step's update or a guard so that the step does nothing, or loops: the client asks, checks and asks again without linking; a directory's host never takes over; a candidate is never written. The models never come to rest there, and `Rest` is read only at rest, so nothing failed. The first reading's frame was too weak for this. The second reading adds `Settles` (above) to `small`, `join`, `big`, `slot22-on-props`, `aswritten-small`, `aswritten-big`, `aswritten-grow`, `find-small`, `find-steal` and `find-big`, whose cfgs now name `SPECIFICATION FairSpec`. Not to `spread` and its variants: their constraint cuts runs short, which a liveness check would read as a stop. Not to `big2`: its 6,523,155 states were checked under the first reading, and a liveness check there would pass the hour. Everything else in the first reading stands: the bounds, the cap, the limits, the bar and the choices. Both models' mutants are run again under it; the first runs are kept in `results/first-reading/`.

**What happened while the bounds were sized** (before this reading; nothing here was scored). The first world put founding, growth, the directory and the client in one module; at 2 machines it passed 300,000 states in a minute, so the client went to HealFind, as E-51 split its models. The first big bound, 2 groups with stale entries, a crash and a cut, passed 2,000,000 states in 7 minutes and kept growing; `big` has 1 group, and `big2` is the 2-group bound without stale entries and cut. Two frame errors showed as churn and were fixed in the world, not in the rules: a restarted leader counted itself gone, and a learner that had caught up stayed gone (now a learner that answers is reached and not gone, `link-pings.4`). In HealFind a cut client link left the client waiting for good beside a live copy: the cut now counts as a change. And one run failed on the design as written, `growth.2` against `growth.3` (`NoChurn`): it is the finding in "What the model found", and `GrowFix` was added for it.

## The runs

*(To come.)*

## The mutants

*(To come.)*

## What the model found

*(To come.)*

## What it leaves out

- The hand-back itself (`handback.1` to `.4`), the lead hints and healing past three voters: HEAL 5.2's other models.
- Raft: a group's config changes and record writes are single steps; no entry is lost in flight (E-51's REC covers a lost record write).
- Time: `evict.after`, the 20 beats, the growing delay and `settle.ms` are world steps with no clock. `soft-directory.12` needs beats.
- Disks are never lost (F-12); the store's create never fails; every opener reaches its store.
- One project and one resource name; no delete, so no second id for a name, except the probe's address 13.
- The client's rounds: a retry in a world that has not changed is not taken (it meets the same answers). A livelock of retries is not checked; `Finds` is checked at rest.
- `big` grows one group; two groups grow side by side on `small`, `join` and `big2`.

# Slice 2's founding models

A model study. No product code. Two TLA+ models of [spec/HEAL.md](../../spec/HEAL.md) 5.2 items 2 and 3, one `.cfg` a bound, [run.sh](run.sh), results in `results/`.

`results/` keeps a line for each run and a row for each mutant. The other files this page names there (traces, each run's JSON, the tools' last lines, earlier readings) are in git: `git show f266ec3c:models/heal-founding/results/`.

- [HealFound.tla](HealFound.tla): founding through the store (HEAL 2.3), the preferred member (2.2), growth from one voter (2.4), and the directory's machine listing with the dials (LAYERS 8.2 step 9).
- [HealFind.tla](HealFind.tla): finding a resource through the soft directory (2.13; E-51's D1 and fix 2).

Each claim is marked: *(checked)* by TLC on every reachable state at the stated bound, *(measured)* a count or a time from a run here, *(reasoned)* argued and not run.

## The question

Does slice 2's founding, as HEAL.md writes it, keep one id for each resource name, make the home group first and the other groups from its records, grow every group from one voter to three, spread the preferred members, and let a client find the resource through a directory that loses and learns its entries again? And what does `slot-move.22`, a slice 3 rule, change here?

## In short

- **One id, adopt, home first, growth to three, the directory's table and finding hold** on every bound of the fixed variant: 11 bounds, up to 5,122,701 states (`big2`, 1,935 s), every one under the hour *(checked, measured)*. Every reach goal is reached (15 checks) *(checked)*.
- **The design as written fails twice.** `growth.2` and `growth.3` undo each other while a gone machine is still listed: a config entry each time (`NoChurn`, 30 states). And the preferred member's first pick lands on the same machine in every group, twice over: `handback.6` takes the founder, the only voter when a placement first names three, and growth orders placements by home records that lag the picks (`Spread`, 34 and 37 states) *(checked)*. Each has a suggested fix, which the fixed variant runs.
- **The pick through the home group, as HEAL 2.2 now writes it, holds** (the fourth reading): the home apply orders the placement and picks, and the group's leader takes the record into its log in a second step, with a crash allowed between them and a lead hint through the same record. Every property holds on its 8 bounds run so far, up to 621,464 states, and its 9 reach checks are reached *(checked)*. Its mutant run stopped at its 27th site, and `home-big2` has not run: the box's disk is full ("The mutants"). Four points of the page's wording are not exact enough to build from ("What the model found", 5).
- **Growth's two promotions as one joint change hold** (the fifth reading, HEAL 2.4, V5-100): every HealFound bound and check gives the result it gave before, with no group at two voters on the way from one to three *(checked)*.
- **Founding by the take ([spec/DISK.md](../../spec/DISK.md) 2.9; the sixth reading) holds with one take for a box, and breaks with one take for each root.** With the candidate and the create folded into one step and the candidate in memory, every bound run gives the result it gave as written, a crash included (`fold-small`, `fold-home-small`, `fold-home-crash`, `fold-big`, up to 392,520 states). With the take a machine's own root's, as DISK 1 has each extra root play a computer, two machines of one box each find an empty log and found: `OneId` fails in 5 states (`fold-root`, `fold-root-home`) *(checked)*.
- **`slot-move.22`, on or off, does not keep a founding group from taking writes at one voter while three machines hold the id** (9 and 10 states) *(checked)*: evidence for the owner.
- **Mutants:** HealFind 41 of 41 (100 %), HealFound 67 of 68 (98.5 %), bar 85 % *(checked)*. The reading got stricter twice after a run, as V5-62 allows: `Settles` (a step that loops or does nothing broke no property), then a `B2B` that also checks the promoted learner and a mutant bound with a crash. Every reading up to the fourth is committed before its run, the fifth written before its runs and committed with them; every run is kept.

## The world

**HealFound.** One resource name of one project, machines 1 to N, each a server. Box 1 holds the machines not in `Box2`; every machine's settings name box 1's directory, so a machine on box 1 has settings that name one box (`genesis-conditional-create.7`) and a machine on box 2 does not. Each box has a store, a local folder with one exclusive create (`store-calls.1`). Group 0 is the home group; the size hint asks for G groups. Raft is abstract: a group works while its leader and a majority of its voters are up; a learner catches up (a world step) and then holds the commit index and answers now; Raft elects a voter that is up. The soft directory is box 1's seed: a host (a server of box 1), a table of machine entries, each owned by the link that made it, an older link the host still thinks alive until it notices (20 beats, one world step). The leaders know the machines the directory lists and the members record names; a leader reaches a machine by a dial (`healing-self.17`), and a reached machine that goes down becomes gone after `evict.after` (a world step, `link-pings.3`). The world's faults: a machine that starts late, a crash (of the directory's host too, whose table is then lost), a restart, a cut link to the directory, and stale entries of another project (address 11) or another resource (12).

**HealFind.** One resource, already founded. Copies on some machines; healing moves them (a world step). One or two seed directories, one a box, each with its host and table, as above; every server links to every seed and announces each copy it holds. One client. A dead machine's address can be taken for good by another project's server; a directory can list stale entries of another project (11), another resource (12) or this name under another id (13). The client works in rounds: in one round it tries each address once. A round that finds nothing waits, and the wait ends with a new round once something in the world changed since the round began (`cdirty`, the world's flag): a retry in a world where nothing changed meets the same answers. A cut client link counts as a change, since the copy behind it may still answer.

## The rules

Each rule line in the models carries `\* @rule <id>`; a `line:` name marks a line that carries out a rule and has no id of its own.

**HealFound, founding (2.3).** `Cand`: an opener whose settings name one box (`genesis-conditional-create.7`) writes a candidate id to its own disk while its dir holds none (`.2`). `Put`: only then asks its box's store to create it, only if absent (`.1`, `store-calls.1`). `Found`: after the answer or a restart it founds only if the stored id is its candidate (`.3`), the home group with itself the only voter, the slot table, a first placement naming it alone (`.4`), its share of slots open (`.8`), and a record of each other group naming it as first voter and no preferred member (`growth.5`). `Drop`: another id is stored, so it drops its candidate and adopts the stored id (`.3`, `.5`). `Take` (the sixth reading, `Store` not `"file"`): `Cand` and `Put` as one step, the candidate in memory, which a crash loses (spec/DISK.md 2.9). `Join`: an opener on another box never asks the store; it adopts the id a resource check names at an address the directory lists, the same project and name (`.6`, `.7`, `soft-directory.8`). `Make`: only the machine a group record names makes that group, once (`growth.5`).

**HealFound, growth (2.4) and the pick (2.2).** `PlacePick`/`PlaceKeep`: a placement of three, or of every listed machine while fewer are listed, written again as machines come, keeping the voters (`growth.1`), of reached machines only (`healing-self.16`), least preferred first (`line:place-order`); the preferred member is picked when none is, or once it left the placement (`handback.5`), and then it is the first voter the placement names (`handback.6`; see "The variants"). `Dial`: a leader dials a machine the directory lists or the members record names (`healing-self.17`), and a gone mark clears when it answers (`link-pings.4`). `AddLearner`: only placed machines, as learners (`healing-self.15`, `.2`, `.16`). `Promote`: only a caught-up learner (`learners.3`), from one voter only once every other placed machine is caught up (`growth.2`); with `GrowFix` and three placed, `Grow` makes both voters in one step, one joint change (`growth.2`, V5-100). `StepBack`: two voters, fewer than three live candidates, more than two machines: one voter becomes a learner again (`growth.3`). `DropLearner`: a learner gone to the leader is dropped (`growth.4`). `RecWrite`: a group record written again whenever it differs (`meta-directory.1`). `Open`: `slot-move.22`, a switch (below).

**HealFound, the directory's machine listing (2.13).** `Host`: another server of the box hosts a stopped directory, with an empty table (`soft-directory.6`). `Link`: once it holds the id a server links and announces itself as a machine (`.2`, `.7`), again on every new link (`.3`), taking over an older link's entry (`.11`). `Notice`: an older link silent for 20 beats drops only the entries it made (`.4`).

**HealFind, the directory (2.13).** `Host` (`.6`), `Link` (`.7`), `Announce` (`.1`, `.3`, `.11`), `Withdraw` (`.5`), `Notice` (`.4`), as above, for copies.

**HealFind, the client (2.13).** `Redial`: it tries a member it learned that has not failed in this round (`.9`). `Ask`: once every member it learned has failed, it asks a directory for an address not tried in this round (`.9`). `AskNone`: a round that found nothing waits (`.10`). `Retry`: after the delay, a new round, never given up, trying the members it knew again (`.9`, `.10`). `Keep`: it keeps an address only if the resource check names the same project and resource (`.8`) and the id it took first (`.13`), takes the id from its first check (`.13`) and learns the members (`.9`). `Refuse`: any other answer drops the address, and it tries the next (`.8`). `Learn`: it learns the members again when they change (`.9`), from any copy (`home-records.1`, `.2`).

**HealFound, the home form (2.2, 2.6).** `HomePick`: the home apply. The group's leader proposes a placement of three, or of every listed machine while fewer are listed (`growth.1`), of reached machines only (`healing-self.16`), keeping its voters, the first time its record holds none (`line:home-first`); the home group orders it by its own table, least preferred first (`line:home-order`), writes it in the record (`line:home-record`) and picks the first machine (`handback.6`), while the record names no preferred member, or one the placement left out (`handback.5`). `HomeKeep`: the same apply when the record already names a preferred member the placement names, as after a lead hint: it keeps it (`handback.5`). `TakePlace`: the group's leader writes the record's placement into its log and takes its pick (`healing-self.15`, `line:take-pick`), when the record's placement is ahead of the log's (`line:home-ahead`). The page has no index for "ahead" (2.2's last commit took it out), so the model reads "ahead" as "names more machines": in growth a placement only grows, and the writes after the first, as machines come, go to the group's own log alone (`growth.1`), so the record is then behind and never taken again. `TakePref`: once the placement is taken, a preferred member the record names and the group does not reaches the group, as each copy keeps the home records (`home-records.1`, `planner-hints.3`). `Hint`, the world's: a lead hint names a voter (`line:hint-voter`), moves leadership to it at once (`planner-hints.4`) and sets the record's preferred member (`planner-hints.3`). `PlacePick` does not run in the home form; `PlaceKeep` does, for the later writes. `RecWrite` stays gated to `CountFrom = "records"`: `meta-directory.1` compares the config, which the model leaves out, and the home form writes the pick into the record itself.

**Ledger ids not reached.** `soft-directory.12` (a server seen at once on announce: the model has no beats); `handback.1` to `.4` (the hand-back itself: HEAL 5.2's model 5); `meta-directory.1` runs only under `CountFrom = "records"` (E-51 holds it, REC).

### The variants

Four constants pick between the design as written and a fixed variant. Each is a guard or a definition, never a frame change.

| Constant | As written | Fixed variant | Why it is there |
|---|---|---|---|
| `PickRule` | `"voter"`: the pick takes the first voter the placement names (`handback.6`, HEAL 2.2) | `"named"`: the first machine the placement names, least preferred first | when the placement first names three the founder is often the only voter (reasoned) |
| `CountFrom` | `"records"`: growth counts preferred members from the home records, written again by `meta-directory.1` | `"live"`: every pick sees every earlier pick, as if the pick went through the home log (the record written, then taken) | the records lag the picks (reasoned) |
| `GrowFix` | `FALSE`: `growth.2` as written | `TRUE`: from one voter a group promotes to two only while the resource has two machines, or to three in one step (`Grow`; the fifth reading) | see "What the model found" |
| `SlotRule` | `FALSE`: slice 2 has no `slot-move.22` | `TRUE`: the switch on, the evidence the task asks for | `slot-move.22` is slice 3's; its lines are tagged `later: 3` |

The `GrowFix` row was added while the bounds were sized, after a run on the design as written failed (see "The reading").

**The home form** (the fourth reading). HEAL 2.2 now builds the fix of findings 2 and 3 in its own way ("The home group orders the placement and makes the pick"), and 5.2 item 3 asks this model to run it. So `PickRule` and `CountFrom` each take a third value, `"home"`, always together, with `GrowFix` on and `SlotRule` off as in the fixed variant. A group's leader whose placement first reaches three (or every listed machine) proposes it as its group record, with no order and no pick; the home group's apply orders it by its own table as it stands at that entry, least preferred first, and picks the first. That is one step. Then, in a second step, the group's leader writes the committed record's placement into its group's log, before any add; between the two steps the leader may crash and come back, or another may lead. A lead hint sets a preferred member through the same record. A new constant, `MaxHint`, bounds the groups that get a lead hint; it is 0 in every cfg but the hint bounds, and in every earlier cfg.

## The properties

**HealFound.**

| Name | What it says | Rules it guards |
|---|---|---|
| `OneId` | every machine that holds an id holds box 1's stored id; no machine on box 2 ever holds a candidate, and box 2's store stays empty | `genesis-conditional-create.1` to `.3`, `.5`, `.7`, `store-calls.1` |
| `OneLog` | each group's log is made once | `.3`, `growth.5` |
| `Adopt` (action) | a machine takes an id only while it holds none, and keeps it | `.6` |
| `HomeFirst` (action) | the home group is made with the founder as only voter, the slot table, a placement of the founder alone, and every group record naming the founder as first voter and no preferred member | `.4`, `growth.5` |
| `LeadVoter`, `PrefPlaced`, `PlacedHold` | a leader is a voter; a preferred member is placed; only a machine that holds the id is placed or in a config | `handback.5`, `healing-self.15` to `.17`, `soft-directory.2` |
| `B2B` (action) | from one voter, with three placed, a promotion to two happens only when the other placed machine is caught up too, and (fifth reading) never with `GrowFix`; and (third reading) a learner becomes a voter only once it is caught up | `growth.2`, `learners.3` |
| `NoChurn` | at most 12 config changes with no outside event | `growth.2`, `.3`, `healing-self.16` |
| `GrowThree` (in `Rest`) | at rest with every machine up, each group's voters are its placement of three (or of every machine); a working group never rests at two voters while a third machine is known | `growth.1` to `.4` |
| `Spread` (in `Rest`) | at rest with every machine up, no machine is preferred for more groups than an even share, rounded up, plus one | `handback.5`, `.6`, `growth.1`'s order |
| `Table` (in `Rest`) | at rest the directory lists exactly the machines that are up and hold the id, and no stale entry | `soft-directory.2` to `.4`, `.6`, `.7`, `.11` |
| `NoStuck` (in `Rest`) | at rest with every machine up, everything is done: every machine holds the id, every group grown, opened and picked, the directory full | every rule |
| `Settles` | every fair run comes to rest (second reading) | every rule whose loss loops |
| `NoLonelyWrites` | no group holds its slots open at one voter while three machines hold the id | `slot-move.22`'s question; run on its own bounds only |
| `NoSplit` (home form) | a group's log names more than its first voter only once its record holds a placement; the log's placement is never shorter than the record's; at the record's length it is the record's, in the record's order | `line:home-first`, `line:home-ahead`, `healing-self.15` |
| `TakenAt` (in `Rest`; home form) | at rest, every group that works has taken its record: its log's placement is not behind the record's, and once the record holds a placement the group's preferred member is the record's. With `Settles`: no group stays for ever with a committed home placement its log never takes, while its leader and a majority are up | `TakePlace`, `TakePref`, `home-records.1` |
| `SpreadHome` (home form) | in every state, not only at rest, no machine is the records' preferred member for more groups than an even share, rounded up, plus one, plus one a lead hint given | `line:home-order`, `handback.5`, `.6` |
| `HintKept` | a group record keeps the machine a lead hint named as its preferred member: a hint is never undone | `handback.5`, `planner-hints.3` |

In the home form `Spread` (in `Rest`) reads the groups' own preferred members, which at rest are the records' (`TakenAt`), so it checks the new pick at rest; `SpreadHome` checks the records' picks in every state.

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

**Reach checks** (each says a goal is never reached; TLC must find it violated). HealFound: `NotDone` (small and big), `NotThree`, `NotJoined` (the box-2 machine a voter), `NotSpread` (three different preferred members), `NotRelisted` (done after a crash and a cut), `NotSteppedBack` (`growth.3`), `NotDropped` (`growth.4`). HealFind: `NotFound`, `NotRefound` (after a move), `NotConn` (found while every directory is down), `NotPastForeign` (found while a stale foreign entry is listed), `NotPast13` (refused this name under another id, then found), and `NotRefound` on the big bound. The home form: `NotDone` (small and big) and `NotSpread` again, and `NotPicked` (three groups taken, three different picks), `NotWindowDown` (a group's leader down between the home apply and the take), `NotRetaken` (done after that), `NotHintTaken` (done with a hint's pick taken), `NotHomeKept` (a home apply that kept a hint's pick; an action check) and `NotHintAfter` (a hint's pick taken after the placement; an action check).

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

**The second reading** (written after the first mutant runs, before the second; stricter, never looser). The first run of HealFind ended `ok` with 16 rules, all caught, but 31 of its 57 sites survived their drop and so were not rules; HealFound's first run showed the same in its first sites and was stopped before its score. Most of those survivors drop a step's update or a guard so that the step does nothing, or loops: the client asks, checks and asks again without linking; a directory's host never takes over; a candidate is never written. The models never come to rest there, and `Rest` is read only at rest, so nothing failed. The first reading's frame was too weak for this. The second reading adds `Settles` (above) to `small`, `join`, `big`, `slot22-on-props`, `aswritten-small`, `aswritten-big`, `aswritten-grow`, `find-small`, `find-steal` and `find-big`, whose cfgs now name `SPECIFICATION FairSpec`. Not to `spread` and its variants: their constraint cuts runs short, which a liveness check would read as a stop. Not to `big2`: its 6,523,155 states were checked under the first reading, and a liveness check there would pass the hour *(reasoned)*. Everything else in the first reading stands: the bounds, the cap, the limits, the bar and the choices. Both models' mutants are run again under it; the first runs are kept in `results/first-reading/`.

**The third reading** (HealFound only; written while the second run of HealFound's mutants was still going, before the third run; stricter, never looser). The second run's ablation showed two gaps. `learners.3`'s guard in `Promote` (`m \in caught[g]`) survived its drop: `B2B` checked that the other placed machine was caught up, never the learner promoted itself. And no mutant bound had a fault, so `StepBack`, `DropLearner`, the gone marks and the dials after a crash were never reached there: their lines came out equivalent. The third reading makes `B2B` also say that a learner becomes a voter only once it is caught up, and adds a third mutant bound for HealFound, `grow-crash` (3 machines, machine 3 on box 2, one group, one crash; 41,165 states, 14 s with `Settles` *(measured)*). Everything else stands. The second run is kept as it ends, in `results/mutants-found/`; the third goes to `results/third-reading/mutants-found/`, and it is the one the bar is read on.

**The fourth reading: the home form** (written and committed before any run of the home form; stricter than the third, never looser). It reads the home form (see "The variants") on its own bounds and scores it on its own mutant run. Nothing of the first three readings changes: their bounds, runs and scores stand, each on the model's text as its run began. The model's text grows by the home form's steps, a variable (`hpl`, the record's placement), two ghosts (`hint`, `win`) and the constant `MaxHint`, 0 in every earlier cfg. Before this reading was written, the edited model was run again on four earlier cfgs and gave the same distinct states and results as before: `small` 62,404 and `join` 70,480 (pass), `grow-crash` 41,165 (pass), `aswritten-pick` 20,516 (`Rest` fails, 37 states in the trace) *(checked)*. No bound of the home form has been run.

The home form's bounds, one cfg each, each with the fixed variant's every property (`OneId`, `OneLog`, `LeadVoter`, `PrefPlaced`, `PlacedHold`, `Rest` with `TakenAt` in it, `NoChurn`, `Adopt`, `HomeFirst`, `B2B`, and `Settles` where the cfg names `FairSpec`) and the new `NoSplit`, `SpreadHome` and `HintKept`:

| cfg | The world | Why |
|---|---|---|
| `home-small` | `small`'s: 3 machines, 1 and 2 at once, 3 later; 2 groups; no fault, no hint | as `small` |
| `home-join` | `join`'s: machine 3 on box 2, stale 11 and 12; 2 groups | as `join` |
| `home-crash` | `grow-crash`'s: machine 3 on box 2, 1 group, one crash of any machine | a crash in the window between the two steps, the group's leader's among them |
| `home-spread` | `spread`'s: 3 machines, 3 groups, `SpreadSchedule`; no `Settles` (the constraint) | `Spread` with the new pick |
| `home-big` | `big`'s: two boxes, machine 3 late, stale 11 and 12, one crash, one cut; 1 group | the big bound |
| `home-big2` | `big2`'s: two boxes, 2 groups, one crash; no `Settles` | the second big bound, run only if it ends within the hour; if it does not, it is reported cut at the hour with its states then, and not as a pass |
| `home-picks` | 3 machines, 3 groups, no fault, one lead hint; `PickOnly` (no group adds a learner); safety only, as no state is at rest | the three picks and the hint in every order, small enough for the mutant tool, where `SpreadHome` bites |
| `home-hint` | `small`'s world with one lead hint | a hint before a pick, between the two steps, or after them, with `Settles` |
| `home-hint1` | 3 machines, machine 3 later, 1 group, one lead hint | the hint's bound for the mutant tool |

The reach checks of the home form, each of which TLC must find violated: `reach-home-done` (`NotDone`, `small`'s world), `reach-home-done-big` (`NotDone`, `big`'s), `reach-home-spread` (`NotSpread`, `spread`'s), `reach-home-picked` (`NotPicked`, `home-picks`' world with no hint), `reach-home-window` and `reach-home-retaken` (`NotWindowDown`, `NotRetaken`, `home-crash`'s world), `reach-home-hint`, `reach-home-kept` and `reach-home-after` (`NotHintTaken`, `NotHomeKept`, `NotHintAfter`, `home-hint`'s world).

A property that fails on the home form is a finding against HEAL 2.2 as it now reads: the run and its trace are kept, the page is not changed here, and a fixed variant may run beside it, named as such. Each bound runs on one worker with `JAVA_MEM=-Xmx2g` (the box is shared with two other runs) and a limit of one hour.

**The mutant run of the home form.** `./run.sh mutants-home`: the tool on HealFound named `HealFound-home`, on `home-hint1`, `home-crash`, `home-small`, `home-join` and `home-picks`, in that order, out to `results/fourth-reading/mutants-home/`. (This reading first put `home-picks` first, as the cheapest; its first run, 188,988 states in 141 s, showed it is the dearest, so it moved to the end before the mutant run. The order changes only the time: a mutant is caught when any bound catches it, and one that no bound catches runs on every bound.) Cap: the tool's factor 10, per bound. Per-run limit: `--limit 1800`, three times the third reading's, since no home bound is sized before this reading and a run to the cap must end inside the limit. One worker, `JAVA_MEM=-Xmx2g`. The bar: 85 % on the whole score, strict as the tool counts it (V5-62, DEV-03, DEV-10 (c) and (d)). The tool's twelve choices: as above, with no change. Lines tagged `\* env`: those of the earlier readings, the home form's gates (`PickRule = "home"` in `HomeOk`, `TakePlace` and `TakePref`, `PickRule # "home"` in `PlacePick`), the two groups that work in the home apply and the take, and the world's parts of `Hint` (a machine up, the group without a hint, the count against `MaxHint`, and the `hint` ghost). The `later: 3` lines are unchanged. The tool reads 104 sites to ablate (61 guards, 43 updates), 47 `env` lines, 4 `later` lines and no note *(checked: `mutants.py sites`)*. The sites of the other variants (`PlacePick`'s pick, `RecWrite`) are not reached in the home form: their drops should come out equivalent, and so not rules. If the home form fails a property on a mutant bound, the tool cannot score it (the model must hold on its bounds); then the mutants run on the fixed home variant, named as such, under this same reading, and this page says so.

**The fifth reading: growth's one joint change** (written before any run of the edited model and committed with the runs; stricter than the fourth, never looser). HEAL 2.4 now makes both promotions from one voter one joint change (V5-100), and the fixed variant does too. With `GrowFix`, `Grow(g, m, n)` makes two caught-up learners the placement names voters in one step, from one voter with three placed, once every other placed machine is caught up; `Promote` from one voter goes only while fewer than three are placed and the resource has at most two machines; and `B2B` says that with three placed a group never goes from one voter to two. The design as written (`GrowFix` false) is unchanged, so the four runs that set it false (`aswritten-small`, `-spread`, `-grow`, `-big`) were not made again *(reasoned: no step they reach changed)*. Every other HealFound run in "The runs" was made again on the edited model, each with the same result as before; the counts there are the new ones *(checked)*. HealFind did not change. The mutant runs were not made again: their scores are of the text before `Grow`, whose lines are not scored.

**The sixth reading: founding by the take** (written before any run of the edited model and committed with the runs). [spec/DISK.md](../../spec/DISK.md) 2.9 has the take of a table's home group stand in for the store on one computer: a taker whose read finds an empty log founds with an id it draws, and one that finds a first entry adopts it, so the candidate needs no file; it asks for `Cand` and `Put` to run again as one step. A constant, `Store`, picks between the two: `"file"`, HEAL 2.3 as written (`Cand`, then `Put`), in every cfg before this reading, so their runs stand; and the fold, `Take(m)`, which draws the candidate and asks the put-if-absent in one step, with the candidate in memory, so a crash loses it (`Crash`). The fold's put-if-absent is a folder's: `"box"`, one take for each box, which the machines of a box share, or `"root"`, one take for each machine's own root. `OneId` gains a first part, that every two machines holding an id hold the same one, implied by its old parts wherever they apply; with `"root"` only that part is read, as no box's store holds the id. The fold's cfgs: `fold-small`, `fold-home-small`, `fold-home-crash` and `fold-big`, each its namesake's world with `"box"`; `fold-root` and `fold-root-home`, `small`'s and `home-small`'s worlds with `"root"`, probes. The mutant runs were not made again: their scores are of `"file"`'s text.

**What happened while the bounds were sized** (before the first reading; nothing here was scored). The first world put founding, growth, the directory and the client in one module; at 2 machines it passed 300,000 states in a minute, so the client went to HealFind, as E-51 split its models. The first big bound, 2 groups with stale entries, a crash and a cut, passed 2,000,000 states in 7 minutes and kept growing; `big` has 1 group, and `big2` is the 2-group bound without stale entries and cut. Two frame errors showed as churn and were fixed in the world, not in the rules: a restarted leader counted itself gone, and a learner that had caught up stayed gone (now a learner that answers is reached and not gone, `link-pings.4`). In HealFind a cut client link left the client waiting for good beside a live copy: the cut now counts as a change. And one run failed on the design as written, `growth.2` against `growth.3` (`NoChurn`): it is the finding in "What the model found", and `GrowFix` was added for it.

## The runs

Every run below is on one worker, `-Xmx3g`, on a 4-core box shared with another model's runs and, for most of them, with this folder's own mutant runs, so the times are loose *(measured)*. `results/runs.txt` has one line a run; `results/runs/<name>.txt` has TLC's output, with each trace. `./run.sh` runs them all (about 75 minutes, `big2` and `aswritten-count` the longest).

**The bounds: every property holds** *(checked)*.

| Run | Model | Distinct states | Time | Result |
|---|---|---|---|---|
| `small` | HealFound | 55,240 | 44 s | pass, `Settles` too |
| `join` | HealFound | 64,744 | 75 s | pass, `Settles` too |
| `spread` | HealFound | 157,456 | 93 s | pass (no `Settles`: the constraint) |
| `big` | HealFound | 393,316 | 265 s | pass, `Settles` too |
| `big2` | HealFound | 5,122,701 | 1,935 s | pass, under the first reading (no `Settles`) |
| `slot22-on-props` | HealFound | 217,700 | 191 s | pass: with `slot-move.22` on, every property holds |
| `find-small` | HealFind | 77,213 | 22 s | pass, `Settles` too |
| `find-steal` | HealFind | 42,630 | 11 s | pass, `Settles` too |
| `find-big` | HealFind | 1,348,648 | 472 s | pass, `Settles` too |
| `find-move` | HealFind | 125,053 | 33 s | pass, `Settles` too (added after the runs, below) |
| `grow-crash` | HealFound | 37,797 | 15 s | pass, `Settles` too (third reading) |

**The reach checks: every goal is reached** *(checked)*. HealFound: `reach-done` (27 states in the trace), `reach-three` (19), `reach-joined` (12), `reach-spread` (33), `reach-relisted` (24), `reach-stepback` (19), `reach-dropped` (13), `reach-done-big` (21). HealFind: `find-reach-found` (5), `find-reach-refound` (6), `find-reach-conn` (7), `find-reach-foreign` (5), `find-reach-13` (12), `find-reach-big` (6), `find-reach-relearn` (7).

**The design as written** *(checked)*.

| Run | What is as written | Result |
|---|---|---|
| `aswritten-small` | all four constants | pass, 134,468 states: two groups on three machines never bite `Spread` |
| `aswritten-pick` | the pick (`handback.6`) | `Spread` fails (in `Rest`), 34 states in the trace |
| `aswritten-count` | the count from the home records | `Spread` fails (in `Rest`), 37 states; 2,966,738 states searched, 1,837 s |
| `aswritten-spread` | all four, on `spread` | `Spread` fails (in `Rest`), 40 states |
| `aswritten-grow` | `growth.2` | `NoChurn` fails, 30 states |
| `aswritten-big` | all four, on `big` | `NoChurn` fails, 30 states |

**`slot-move.22`** *(checked)*: `slot22-off` fails `NoLonelyWrites` in 9 states, `slot22-on` in 10.

**The probe** *(checked)*: `find-first13` fails `RightId` in 3 states.

**The home form (the fourth reading): every property holds, every goal is reached** *(checked)*. Each run on one worker, `-Xmx2g`, beside two other models' runs on the box *(measured)*.

| Run | Distinct states | Time | Result |
|---|---|---|---|
| `home-small` | 65,304 | 52 s | pass, `Settles` too |
| `home-join` | 78,624 | 101 s | pass, `Settles` too |
| `home-crash` | 45,912 | 22 s | pass, `Settles` too |
| `home-spread` | 188,312 | 133 s | pass (no `Settles`: the constraint) |
| `home-big` | 502,076 | 422 s | pass, `Settles` too |
| `home-big2` | | | not run yet: the box's disk is full |
| `home-picks` | 188,988 | 145 s | pass (safety only: `PickOnly`) |
| `home-hint` | 621,464 | 556 s | pass, `Settles` too |
| `home-hint1` | 6,084 | 4 s | pass, `Settles` too |

The reach checks of the home form, each violated as it must be: `reach-home-done` (29 states in the trace), `reach-home-done-big` (22), `reach-home-spread` (36), `reach-home-picked` (20), `reach-home-window` (10: machine 1 founds, machine 3 joins from box 2 and is dialled, the home apply writes the home group's placement `<<1, 3>>` and picks machine 1, and machine 1, the group's only voter, crashes before its log takes it), `reach-home-retaken` (22: the founder crashes in the window, comes back, takes the record and the group ends done), `reach-home-hint` (30), `reach-home-kept` (10: a hint names the founder before the pick; the home apply orders `<<2, 1>>`, the hinted machine last since it counts, and keeps the hint's pick) and `reach-home-after` (12: the placement taken, then a hint, then its pick taken).

**Founding by the take (the sixth reading)** *(checked)*. `small` with `Store = "file"` was run again on the edited text: 55,240 states, as before.

| Run | Store | Distinct states | Time | Result |
|---|---|---|---|---|
| `fold-small` | box | 55,230 | 48 s | pass, `Settles` too |
| `fold-home-small` | box | 65,294 | 53 s | pass, `Settles` too |
| `fold-home-crash` | box | 45,756 | 22 s | pass, `Settles` too: a crash between the take and the founding loses the candidate, and the next take finds the box's put-if-absent as it was |
| `fold-big` | box | 392,520 | 276 s | pass, `Settles` too |
| `fold-root` | root | 32 | 1 s | `OneId` fails, 5 states in the trace |
| `fold-root-home` | root | 32 | 1 s | `OneId` fails, 5 states in the trace |

The trace of `fold-root` (and of `fold-root-home`, the same five states): machines 1 and 2 are up on box 1, 3 not yet; `Take(1)` finds root 1's home group empty and takes candidate 1; `Found(1)` founds with id 1; `Take(2)` finds root 2's home group empty and takes candidate 2; `Found(2)` founds with id 2, a second log of the home group (`made[0]` = 2) and a second id for the name. So the take stands in for the store only where every server that may found shares one root: on one computer with several roots whose settings name one box (`fero run --servers 3`, and the test world's machines on one box), each root founds the name once. This is a finding against DISK 2.9 as written; the page is not changed here.

**Changed after the runs** (each stricter, none looser). Three reach checks were wrong in the first reading. `NotSteppedBack` and `NotDropped` were reached by traces with no step back and no drop in them (a placed machine gone was enough), and `NotPast13` could never be violated (it asked for a refusal of 13 and a kept link at once, and a kept link clears the refusals). Each is now an action check on the step itself, and each is reached by a trace that holds the step. And no bound had the client learn the members again under a kept link (`Learn`'s update was equivalent on the mutant bounds), so `find-move` and `find-reach-relearn` were added: the copy beside the client's moves. The mutant runs of the second reading were made before these edits; they touch only the properties and the cfgs outside the regions, and no mutant bound, so `mutants.json` names the models' text as it was when each run began. After the third reading every bound and variant that checks `B2B` was run again, with the same state counts and results; the times above are from those runs.

## The mutants

The tool ran HealFind under the second reading and HealFound under the second and the third. Its notes and choices: it printed no note on either model (no text in a region that no site covers); every `later: 3` tag was accepted, each drop equivalent on every bound; no run timed out or failed in TLC; the one unbounded drop (`Ordered(P)`) is not a rule, by choice 1. The first reading's runs are in `results/first-reading/`.

**HealFind** (`results/mutants-find/`; bounds `find-small`, `find-steal`; limit 300 s). The tool's last line:

`ok mutants HealFind: rules 41, made 41, equivalent 0, frame-dead 0, caught 41 of 41 (100.0 %), bar 85 %; flips and swaps 0 of 0 (-)`

57 sites (34 guards, 23 updates) and 14 `env` lines. 41 sites are rules: 25 caught first by `Settles`, 12 by `Rest`, 4 by `RightId`. The client's and the directory's rules hold no `<`, `<=`, `>` or `>=` and no ordered update, so the tool makes no flip or swap: the score is the 41 drops alone, which are caught by construction. Flips and swaps: 0 of 0, so the share of flips and swaps is 0 % of the mutants made. 16 sites are not rules:

| Class | Sites | Why |
|---|---|---|
| survived | `Notice`'s `ero'` | an older link's owner mark left behind harms nothing: a later notice finds no entry of it |
| survived | `Redial`'s `a \in cknown` | redialling any machine finds no more than the members; the check at the address guards the rest |
| survived | `Ask`'s and `AskNone`'s `cknown \subseteq cfail` | asking the directory before every member failed costs load, not safety (E-51 found the same for rule 9's first half) |
| survived | `Retry`'s `cwait` | a new round before the wait ends changes no answer |
| survived | `Keep`'s `cid'` | the id is never taken, so 13 never appears (the world lists it only once an id is held): `.13`'s first half is guarded only by the probe |
| survived | `Keep`'s `cknown'`, `cfail'` | `Learn` learns the members right after; a stale failed mark ends with the round |
| survived | `Learn`'s `Good(clink)` | learning from a copy that no longer answers is undone when the client sees the loss |
| equivalent | `Redial`'s `~cwait`, `Ask`'s and `AskNone`'s `clink = 0`, `Learn`'s `cknown'` | other guards cover them; on these bounds the members never change under a kept link (now covered by `find-move`, not a mutant bound) |
| ill-formed | `Keep`'s, `Refuse`'s `cnext # 0`, `Learn`'s `clink # 0` | they keep `Answer` in its domain |

**HealFound, second reading** (`results/mutants-found/`; bounds `small`, `join`; limit 600 s). The tool's last line:

`ok mutants HealFound: rules 50, made 58, equivalent 0, frame-dead 5, caught 53 of 53 (100.0 %), bar 85 %; flips and swaps 3 of 3 (100.0 %)`

84 sites (48 guards, 36 updates), 33 `env` lines, and the four `later: 3` lines of `slot-move.22`'s switch, each tag accepted (its drop equivalent on both bounds; their five mutants are frame-dead, counted at slice 3). 50 rules, caught first by `Settles` (12), `NoChurn` (8), `OneId` (7), `PlacedHold` (6), `Rest` (6), `HomeFirst` (4), `OneLog` (3), `LeadVoter` (2), `PrefPlaced` (1) and `B2B` (1). Four flips were made: three caught (`Len(P) > Len(place[g])` by `Settles`; `Cardinality(LiveCand(g)) < 3` and `Cardinality(Known(g)) > 2` by `NoChurn`), one frame-dead. 34 sites are not rules: 24 equivalent, 9 survived, 1 unbounded (`Ordered(P)`'s drop passes the cap: placements in every order). Most of the equivalent ones are lines no fault-free bound reaches: the step back, the drop of a gone learner, the gone marks, the directory's notice and its host's take-over. And `learners.3`'s guard (`m \in caught[g]`) survived: no property said the promoted learner itself is caught up. These two gaps are the third reading's reason.

**HealFound, third reading** (`results/third-reading/mutants-found/`; bounds `small`, `join`, `grow-crash`; limit 600 s). The bar is read on this run. The tool's last line:

`ok mutants HealFound: rules 64, made 73, equivalent 0, frame-dead 5, caught 67 of 68 (98.5 %), bar 85 %; flips and swaps 3 of 4 (75.0 %)`

The same 84 sites. The four `later: 3` tags accepted again, now on three bounds. 64 rules, caught first by `NoChurn` (16), `Settles` (14), `Rest` (8), `OneId` (7), `PlacedHold` (6), `HomeFirst` (4), `OneLog` (3), `LeadVoter` (3), `B2B` (2) and `PrefPlaced` (1). `grow-crash` turned the step back, the drop of a gone learner, the gone marks and the directory's notice and take-over into rules, and `learners.3`'s guard is now caught by `B2B`. Five flips were made: three caught, one frame-dead, and one survived, the one mutant not caught: `GrowFix`'s `Cardinality(Known(g)) <= 2` made `< 2`. It changes the state space (42,772 states against 62,404) but breaks nothing, because no mutant bound has a resource of only two machines for good, where a group must rest at two voters; the fixed variant's own line is the one that bound would test. 20 sites are not rules:

| Class | Sites | Why |
|---|---|---|
| survived | `Found`'s `holds'` | the founder holds the other groups too once it makes them, so the resource check still answers |
| survived | `Drop`'s `disk[m].k = "cand"` | an opener that finds an id already stored may adopt it without a candidate first: `OneId` holds; the candidate matters only before the store holds one |
| survived | `Join`'s `a \in Listing` | the resource check at the address is what guards a join |
| survived | `Make`'s `place'` | the first placement write fills it |
| survived | `PlaceOk`'s `Len(P) = Target(g)` and `voters[g] \subseteq Set(P)` | with three machines every placement grows to the same three |
| survived | `PlacePick`'s `pref[g] = 0 \/ pref[g] \notin Set(P)` (`handback.5`) | a re-pick breaks nothing here: the hand-back it would undo is model 5's |
| survived | `AddLearner`'s `m \in Set(place[g])` (`healing-self.15`) | with three machines every machine is placed in the end; a fourth machine would test it |
| survived | `StepBack`'s `learners'` | a stepped-back voter left out of the config is added again as a placed learner |
| survived | `Notice`'s `eno'` | an owner mark left behind harms nothing |
| equivalent | `Join`'s `~OneBox(m)`, `Make`'s `g # 0`, `PlaceOk`'s `Len(place[g]) < 3`, `PlaceKeep`'s two guards, `Promote`'s `m \in Set(place[g])`, `DropLearner`'s `caught'`, `RecWrite`'s guard and update | covered by other guards, or (`RecWrite`) gated off by `CountFrom = "live"` |
| unbounded | `PlaceOk`'s `Ordered(P)` | placements in every order pass the cap |

**HealFound, the home form (fourth reading)** (`results/fourth-reading/mutants-home/`; bounds `home-hint1`, `home-crash`, `home-small`, `home-join`, `home-picks`; limit 1800 s; `JAVA_MEM=-Xmx2g`). Done, resumed with `RESUME=1 ./run.sh mutants-home` after each stop (a full disk once, restarts of the box after), with every input unchanged. Its last line *(checked; `mutants.md` there)*:

```
ok mutants HealFound-home: rules 76, made 87, equivalent 0, frame-dead 5, caught 81 of 82 (98.8 %), bar 85 %; flips and swaps 5 of 6 (83.3 %)
```

Drops: 76 of 76 caught (4 frame-dead). The one survivor is a flip in growth's fixed guard, `Cardinality(Known(g)) <= 2` to `< 2` (`s080.flip1`, line 342, `growth.2`): it changes the graph on `home-hint1` (4,716 states against 6,276) but breaks no property on the five bounds; why no bound needs the two-machine case is not read here, and a bound that grows a two-machine resource from one voter is owed beside `home-big2`.

**The score.** HealFind 41 of 41 (100 %), HealFound 67 of 68 (98.5 %): both above the 85 % bar, read strictly. Both scores rest mostly on drops, which are caught by construction: the flips and swaps alone are 0 of 0 for HealFind and 3 of 4 for HealFound.

## What the model found

Four findings against the design as first written, a fifth on the pick as HEAL 2.2 now writes it (it holds, with four points of wording), a sixth on founding by the take (spec/DISK.md 2.9), one piece of evidence the task asked for, and one probe. No design page is changed here.

**1. `growth.2` and `growth.3` undo each other while a gone machine is still listed** (HEAL 2.4; `growth.2`, `growth.3`) *(checked: `aswritten-grow` and `aswritten-big`, `NoChurn`, 30 states)*. Machine 1 founds; machine 2 adopts; only two machines are listed, so the home group's placement names 1 and 2. Machine 3 starts on box 2, joins through the directory and is dialled; it crashes and is gone to the leader before the placement is written again (a pick takes only a machine reached within `evict.after`, `healing-self.16`). Machine 2 is added and catches up. Now `growth.2` promotes it: from one voter, every other placed machine is caught up. At two voters `growth.3` sees fewer than three live candidates and three machines (the directory still lists machine 3 until 20 of its beats pass), so it makes machine 2 a learner again. `growth.2` promotes it again, and so on: a config entry each time, until the directory drops machine 3. Suggestion: in `growth.2`, from one voter promote to two only while the resource has two machines, counted as `growth.3` counts them; otherwise only two at once, one joint change, to three. That is the fixed variant (`GrowFix`; its one joint change since the fifth reading), which holds on `big`, `big2`, `small` and `join` *(checked)*. Another way: `growth.3` counts only machines a placement could name now.

**2. The first pick of the preferred member is the founder in every group** (HEAL 2.2 and 2.4; `handback.6`) *(checked: `aswritten-pick`, `Spread`, 34 states)*. At founding every group record names the founder as first voter (`growth.5`: it is the only machine listed), so every group starts with the founder as its one voter. When a group's placement first names three, the pick "takes the first voter the stored placement names": the founder, in every group. With three groups on three machines, machine 1 is preferred for all three, against `handback`'s spread bound of two. Suggestion: the first pick takes the first machine the placement names, which `growth.1` writes least preferred first; "the first voter" only for a later pick. That is `PickRule = "named"`.

**3. Growth counts preferred members from home records that lag the picks** (HEAL 2.2 and 2.4; `growth.1`'s order, `growth.5`, `meta-directory.1`) *(checked: `aswritten-count`, `Spread`, 40 states)*. Even with finding 2's fix, each group orders its placement least preferred first by the group records it reads in the home log. A pick reaches those records only when the group's leader writes its record again (`meta-directory.1`). So groups that place close together read the same counts, write the same order and pick the same machine: in the trace all three pick machine 1 before any record shows a pick. Suggestion: a pick goes through the home log: the leader writes its group record with the new preferred member, and takes the pick only once that write commits, ordering by the records it read just before; then each pick counts every earlier one. That is `CountFrom = "live"` in the model, which makes the pick and its record one step *(reasoned: two leaders that read the same records and write at once still need the home log to refuse the second write, for instance a write on the condition that the records it read are unchanged; the model does not show that part)*.

**4. With all four as written, `Spread` fails on `spread`** *(checked: `aswritten-spread`, 40 states)*, as findings 2 and 3 say. On `small` the design as written holds *(checked, 134,468 states)*: two groups on three machines cannot break a spread bound of two.

**5. The pick through the home group, as HEAL 2.2 now writes it, holds** (the fourth reading; HEAL 2.2, "The home group orders the placement and makes the pick"; `handback.5`, `.6`, `growth.1`, `healing-self.15`, `planner-hints.3`) *(checked: every home bound passes, up to 712,536 states; every reach check is reached)*. The home apply is the one place where picks are made, one entry at a time, and it counts every earlier pick, one whose take is still to come and a lead hint's included. So the picks spread in every state, not only at rest (`SpreadHome` on `home-picks` and `home-spread`), and at rest (`Spread`). The take writes exactly the record's placement, in its order (`NoSplit`). A group whose leader crashes between the apply and the take takes the record once it comes back (`reach-home-window`, `reach-home-retaken`; `TakenAt` with `Settles` on `home-crash` and `home-big`). This settles finding 3's reasoned part: no two leaders read the same counts, since no leader reads them at all. Its mutant run stopped part way when the box's disk filled ("The mutants").

Four points where the page's words are not exact enough to build from; each is a line the model had to choose, and the page could say it:

- **"Ahead" has no measure** (`line:home-ahead`, `healing-self.15`). A leader that takes over "finds the home record's placement ahead of its own log's", but the page's last fix took the index out, and the record's placement is written once, at the first pick: later placements, as machines come (`growth.1`) and in healing (2.5), go to the group's log alone, and `meta-directory.1` compares only the config. So after growth the record's placement is behind the log's for good, and after a heal it can differ at the same length. Read as "differs", a new leader would write a stale placement back over a newer one. The model reads "ahead" as "names more machines", which is exact in growth, where a placement only grows. Suggestion: "a leader whose log's placement still names only the group's first voter, while its group record holds a placement, writes the record's placement": exact, with no index.
- **A second proposal** (`line:home-first`). The proposal is an own ask that can be lost and asked again, and a new life of the leader may ask again. The page says nothing is refused or tried again, but not what the apply does with a second proposal for a group whose record already holds a placement. The model's apply takes a group's first placement only while its record holds none; a later one changes nothing.
- **"Picks the first" must keep a hint's pick** (`handback.5`, `planner-hints.3`; `HintKept`). A lead hint may set the record's preferred member before the group's placement first reaches three (`reach-home-kept`, 10 states: the hint names the founder, and the apply orders `<<2, 1>>`, the hinted machine last). Read as written, the apply then picks machine 2 and undoes the hint, against `handback.5`'s "a lead hint is never undone". The model's apply keeps a preferred member the placement names (`HomeKeep`). Suggestion: "and picks the first, unless the record already names a preferred member the placement names".
- **How a hint's pick reaches the group** (`planner-hints.3`, `home-records.1`). The page says a hint sets the preferred member "through the same record", not how the group learns it. Taking "the committed record's placement" for it would write the stale placement of the first point. The model has the group take only the preferred member, from the home table each copy keeps (`TakePref`; `reach-home-after`).

In growth a group's first pick comes while it has one voter, its first voter, so the leader change the page allows between the two steps is that machine's own restart: no other machine can lead the group then *(reasoned; the window's traces show it)*.

**6. Founding by the take founds once a root, not once a box** (spec/DISK.md 2.9; `genesis-conditional-create.7`, `store-calls.1`) *(checked: `fold-root`, `OneId`, 5 states)*. Folded into one step with a box's put-if-absent, founding holds as written did, a crash that loses the candidate included (`fold-*` with `Store = "box"`). But a take is of one root's home group, and DISK 1 has each extra root play an extra computer whose settings still name one box (`genesis-conditional-create.7` reads the addresses, all loopback). Two such roots each find their own home group's log empty and each found the name, with two ids. Today's store, one folder beside the dirs of one box, is what keeps them to one id. Suggestion, the page's to pick: on one computer, keep one put-if-absent for every root of the box (the store folder, or the take of one root's home group that every root reads first), or found only at the root the settings name first, and join at the others as across boxes.

**`slot-move.22`, the evidence asked for** (HEAL 7.3 item 5; `slot-move.22`, slice 3) *(checked)*. Off, as in slice 2: a group takes writes at one voter while three machines hold the id (`slot22-off`, 9 states: machine 1 founds and opens the home group's share in its first entry; machines 2 and 3 adopt). On: the same (`slot22-on`, 10 states). The founder opens at one voter because, at the open, the only machine it may place a copy on and the only one any placement names is itself: machine 2 already holds the id but is not yet listed. The rule speaks of the open only, so the slots stay open while machines come, and writes go to one voter until growth promotes both learners (`growth.1`: it "stays at one voter while they catch up"). With the switch on, every property holds on `small` (`slot22-on-props`, 246,284 states). So `slot-move.22` as worded does not keep a founding group from taking writes at one voter while three machines exist; to do that the open would have to wait for the copies setting, or for growth. This is evidence for the owner, not a change.

**The probe: `soft-directory.13` binds a client to the first id it checks** *(checked: `find-first13`, `RightId`, 3 states)*. If a directory lists this name under another id before the client holds one, the client takes that id and refuses the real resource from then on. Inside this model only `OneId`'s breach could list such an entry, so this is not a finding against slice 2; it matters once a name can be deleted and founded again, or for E-33's carry-over across boxes.

**Not findings, but worth knowing.** The first reading's frame was too weak: a step that loops or does nothing broke no property (see "The second reading"). Three frame errors in the world were fixed while sizing (see "The reading"). And `handback.5`'s guard is not a rule on the mutant bounds: re-picking at every placement write breaks nothing here, since the hand-back that a re-pick would undo is model 5's.

## What it leaves out

- The hand-back itself (`handback.1` to `.4`), the lead hints' transfer in full and healing past three voters: HEAL 5.2's other models.
- Raft: a group's config changes and record writes are single steps; no entry is lost in flight (E-51's REC covers a lost record write).
- Time: `evict.after`, the 20 beats, the growing delay and `settle.ms` are world steps with no clock. `soft-directory.12` needs beats.
- Disks are never lost (F-12); the store's create never fails; every opener reaches its store.
- One project and one resource name; no delete, so no second id for a name, except the probe's address 13.
- The client's rounds: a retry in a world that has not changed is not taken (it meets the same answers). A livelock of retries is not checked; `Finds` is checked at rest.
- `big` grows one group; two groups grow side by side on `small`, `join` and `big2`. `big2` and `spread` have no `Settles`.
- No bound has a resource of two machines for good, or a fourth machine: the one surviving flip and `healing-self.15`'s survivor show it.
- `.13`'s first half (the client takes the id of its first check) is guarded only by the probe, since the world lists address 13 only once the client holds an id.
- The race of two picks at the home log (finding 3's fix) is reasoned, not modelled. The home form (finding 5) needs no such race: its apply makes every pick, one entry at a time.
- The home form's proposal is one step with its apply: a proposal lost or asked twice is the apply not yet made, or a second one that changes nothing (`line:home-first`). The home group's own leader change between a proposal and its apply is not modelled.
- A lead hint is modelled once per bound, on `home-hint`, `home-hint1` and `home-picks`; a re-pick, once a preferred member left the placement, never happens in growth on three machines, so the home apply's re-pick is not reached.
- That the home apply counts a lead hint's pick is not tested by any property here: on three machines, an even share plus one tolerates one miscount, so a pick that ignored the hint would still pass `Spread` and `SpreadHome`. A tighter bound, or a fourth machine, would test it.
- The group record's placement after growth and healing (finding 5's first point): the model keeps it as the apply wrote it, and reads nothing from it but at the take.

# The home group's recovery window

The model [spec/HEAL.md](../../spec/HEAL.md) 5.2 item 9 owes: after an operator's recovery of the home group, old home copies come back, and resource checks from other groups' members carry the incarnation (HEAL 2.15; LAYERS 8.4 fix 4 and E-51 on the `design` branch). No product code. One TLA+ spec, [Recover.tla](Recover.tla), one `.cfg` a bound, [run.sh](run.sh), results in `results/`.

`results/` keeps a line for each run and a row for each mutant. The other files this page names there (traces, each run's JSON, the tools' last lines) are in git: `git show f266ec3c:models/heal-recover/results/`.

Each claim is marked: *(checked)* by TLC on every reachable state of the stated bound, *(measured)* a count or a time from a run here, *(reasoned)* argued and not run.

## The question

The **home group** is a resource's group 0. Its log, the **home log**, holds the resource's records: the members, the slot table and each group's record (`home-records.1`). When a group has lost its majority for good, the operator's **recover command** restarts it on the copies that still answer (`recover.1` to `.3`). The group's **incarnation** goes up by one. A copy that sees a higher incarnation for its own group stops and comes back as a new copy (`meta-directory.3`). Every Raft frame names the incarnation, and a copy drops a frame of a lower one: the **fence**.

The voters the command dropped may only be cut off. Two of them are a majority of the old config. So they can still elect a leader and take writes under the old incarnation, until they learn of the recovery. That is the **window**. For the home group it is worse: the home group has no second log to learn the bump from (E-51). HEAL 2.15 says an old home copy learns from a **resource check**, which every member's ask carries with the home incarnation (`meta-directory.7`), or from a Raft frame of the new incarnation. And a client holds a group's incarnation from its check and refuses an answer from a lower one.

So: is the fence safe, so that no Raft message crosses incarnations? Does a client that holds the new incarnation ever take an answer from the old one? Is any write lost that the command did not list, and does the command ever drop a voter that answers? What ends the window, and does it end once a check or a frame reaches the old copies? And with every machine up and every link whole, does every old copy learn and come back, and does the recovered group take writes?

## In short

As HEAL 2.15 writes it, the fence is safe, but nothing ends the window, and clients are stranded:

1. **F1: an old home copy need never learn** (`meta-directory.7`, `.3`). A check rides only a resource's first ask on a link, the fence drops an old frame without a word, and the recovered group sends frames only to its own config. So the old group can go on leading and committing writes for good, with every machine up and every link whole (`asis-window`); and while machine 1 is cut off, D, which read the bump, has live links to the old copies and tells them nothing (`asis-old`, `asis-ask`, `asis-grow`) *(checked)*.
2. **F2: a client that checked before the recovery is stranded**. A check that fails on another incarnation is answered `wrong-cluster` with no incarnation in it, so the client never learns the new one and its write is never answered, even after a recovery that kept every copy (`asis`, `push`) *(checked)*.

Two changes close both. **Push**: a server whose home incarnation is above its link's check checks that link again, and a new link's first ask carries the check. **Tell**: a failed check names the server's home incarnation, and a client that holds a lower one takes it and opens new links. With both, every bound holds *(checked)*: no Raft message crosses incarnations, a client that holds the new incarnation takes no answer of the old one, no write is lost that the command did not list, the command drops no voter that answers, and at rest with every machine up every old copy has come back as a new copy, the recovered group takes writes and nothing is stuck. The window ends at the first check or frame that reaches an old copy (`EndsOnReach`), and every way to learn is reached. Either change alone fails (`push`, `tell`), and the answer to a dropped frame does not replace the push (`answer`). The mutant tool catches 27 of 27 (100 %, bar 85 %).

## The world

Four machines. Machines 1, 2 and 3 hold the home group, whose config is the three of them, at incarnation 1. Machine D (4) holds a copy of another group of the resource and no copy of the home group. It keeps the home records by a reader on the home log (`home-records.1`). One client writes `MaxW` writes. One recovery.

- **Raft, cut down** *(reasoned)*. Each incarnation's group has one log, a **lineage**: 1 for the old group, 2 for the recovered one. A copy holds a prefix of its lineage's log. The leader sends a follower its whole log in one step. The commit is the highest index a majority of the config holds. A group with no leader elects: a copy wins with the votes of a majority of the config, each up and linked to it and holding no more than it; entries past its log are dropped. A leader that does not hear a majority of its config's copies steps down (check quorum).
- **The command** runs on server `Op`. The operator asks for it at the start, so it is a step that must come once `Op` runs; when it runs is the world's pick. It keeps the copies of incarnation 1 that answer `Op` (`Op` itself, or a machine up and linked to it), restarts them as the new config at incarnation 2 from the longest log any of them holds, and puts a recover record at the end of the new log. Writes past that log's end may be lost; the command lists them.
- **Links.** A link between two machines lives while both run and no cut is on it. A crash or a cut ends it; a heal makes a new one. A **check** rides the first ask on a link that names the resource (SHAPES 7.5 field 4). It passes when both sides say the same home incarnation; a copy that hears a higher one stops and comes back as a new copy; a failed check is answered `wrong-cluster` with no incarnation in it. A server says its copy's incarnation, or, for D, its reader's.
- **The client** looks for a leader while it has a write to make: it checks a link, sends its write on it, and takes the answer once the write is committed. An answer may come late, on the same link, while the link lives. `CliSrv` says which servers it may reach.
- **Growth** (`Regrow`): healing may add machines to the recovered group as learners, up to three copies, its pick of which (D among them). A learner is born from the leader's first frame.
- **The world's steps** (`\* env`, and the `World` action, never fair): a crash and a restart (`CrashSet`, `MaxCrash`; the disk stays), a cut (`Cuts`, `MaxCut`; `Cut0` at the start), a heal of every cut at once, and an ask by a server in `Askers` on a link not yet checked.

**The fixes** (`Fix`). The design as HEAL 2.15 writes it has none. Three changes can be turned on:

- **`push`**: a server whose home incarnation is above the one its link's check passed at, or a server on a new link, makes the check again on that link. A new home copy or D then reaches every old copy it has a link to.
- **`tell`**: a failed check is answered with the server's home incarnation, and a client that holds a lower one takes it. The client then opens a new link to each server whose check gave it the lower one; the old link's answers go with the old link.
- **`answer`**: a copy that drops a frame of a lower incarnation answers it with its own, and the sender stops and comes back as a new copy.

## The rules

Each rule line in the spec ends `\* @rule <id>` with the ledger's id, or `line:<name>` for a line that is part of how a rule is carried out and has no id of its own.

| Action | What it does | Ids |
|---|---|---|
| `Recover` | refuses while a voter it would drop answers; restarts from the longest log a kept copy holds; lists every index past it; makes the kept copies the new config at incarnation 2; puts the bump in the home log itself | `recover.2`, `recover.3` (longest, config), `recover.1`, `meta-directory.2` (own log) |
| `Copy`, `Elect` | Raft's append and vote, behind the fence: only a copy of the same incarnation takes them | `line:fence-append`, `line:fence-vote` |
| `FrameUp` | a frame of a higher incarnation reaches a copy: it comes back as a new copy of that incarnation | `line:frame-higher`, `meta-directory.3` (new copy) |
| `Bounce` | with `answer`: the dropped frame's answer | `line:fence-answers`, `meta-directory.3` |
| `CPass` | the client's check passes: same incarnation, or its first contact; the link and the client hold it; with `tell`, a check made again is on a new link | `line:check-same`, `line:link-holds`, `line:client-holds`, `line:relink`, `line:recheck-lower` |
| `CUp` | the client names a higher incarnation than the copy holds: the copy comes back as a new copy | `meta-directory.3` (check higher, new copy) |
| `CDown` | with `tell`: the client takes a higher incarnation from a failed check | `line:tell-higher`, `line:client-takes-higher` |
| `SPass` | a server's check passes: same incarnation; the link remembers it | `line:check-same`, `line:check-once` |
| `SUp` | a server's check names a higher incarnation than the copy holds: the copy comes back as a new copy | `meta-directory.7`, `meta-directory.3` |
| `Read` | D's reader on the home log takes the incarnation of the copy it reads, never a lower one | `home-records.1`, `line:reader-no-lower` |
| `Take` | the client takes an answer only on a link whose check gave the incarnation it holds, or a higher one | `line:client-refuses-lower` |

`home-records.2` (any copy hands a client its last known home records) is `Hinc`, outside the region: D answers a client's check with its reader's incarnation, so the client can learn from D. Outside the region too: Raft's commit and check quorum, growth, the client's send and refusal, and the world.

## The properties

Each holds on every state, or every step, of every bound:

- `NoMix`, `NoCross` (HEAL 2.15, "Old and new copies never mix messages"): a copy holds only its own incarnation's log, and no step took a frame or a vote of another. Guards `line:fence-append`, `line:fence-vote`, `line:frame-higher`, `meta-directory.3`.
- `RaftKept`: a log never drops below its commit. The cut-down Raft's own safety.
- `LeadUp`: a leader runs and is a copy of its lineage (the frame).
- `ClientHolds`: the client holds at least the incarnation each of its links' checks gave. Guards `line:client-holds`.
- `NoGoBack` (action): the client's incarnation, and the one each server says on a check, never go down. Guards `line:check-same`, `line:reader-no-lower`, `meta-directory.7`, and the "higher" half of each way to learn.
- `ClientNoOld` (action): a client that holds the new incarnation takes no answer of the old one. Guards `line:client-refuses-lower`, `line:relink`.
- `NoLostUnlisted` (`recover.1`): a write committed at the recovery, at an index the list does not name, is in the recovered log; a write the client took from the recovered group stays committed there.
- `KeepsHeld` (`recover.3`): the recovered log holds everything any kept copy held.
- `NoDropAnswering` (action, `recover.2`): the command drops no voter that answers `Op`.

At rest, that is when no calm step can run (`Quiet`, `~ENABLED <<Calm>>_vars`), the bounds check `Rest`, four checks in one so that `Quiet` is found once a state:

- `NoStuck`, with every machine up and every link whole: the recovery has run; the group in force has a leader and has committed its log; no answer is in flight; and every machine says the incarnation in force on a check (D by its reader, `home-records.1`).
- `NoOldLeft`, with every machine up and every link whole: no copy of the old incarnation is left (`meta-directory.3`, `.7`).
- `ClientServed`, with every machine up and every link whole: each write is answered.
- `EndsOnReach`, whatever is down or cut: no machine that holds the new incarnation has a live link to an old copy. So the window ends once any informed machine reaches an old copy.

`Settles` (`<>[]Quiet`, under `FairSpec`): every fair run comes to rest. The variants also run `NoStuck`, `NoOldLeft`, `ClientServed` and `EndsOnReach` apart, so that a trace names the one that fails, and `asis-window` runs `WindowShut`: never at rest, every machine up and every link whole, while the old group has a leader and has committed a write since the recovery.

### Reach checks

Each says a goal is never reached; TLC must find it violated. Each runs `Spec` with the ghosts on (`Track`).

| cfg | Goal |
|---|---|
| `reach-recover` | the command runs |
| `reach-window` | the window: the old group commits a write after the recovery |
| `reach-new` | the recovered group takes a write and the client takes its answer |
| `reach-log` | D learns the new incarnation by its reader on the home log |
| `reach-member` | an old copy learns by a check from D, a member of another group (machine 1 may crash) |
| `reach-home` | an old copy learns by a check from a new home copy |
| `reach-client` | an old copy learns by a client's check |
| `reach-frame` | an old copy learns by a Raft frame of the new group (with growth) |
| `reach-reply` | an old copy learns by the answer to a frame it sent (`answer` on) |
| `reach-refused` | the client refuses an answer of the old incarnation |

An old home copy cannot learn by the home log itself: it is a copy of that log, and the old copies' log is the old lineage (E-51). What the home log gives is D's reader; from there D's check carries it on (`reach-log`, then `reach-member`).

## The reading

Written and committed before any mutant run (V5-62). It may get stricter after a run, never looser.

**The bounds.** Every property bound runs the fixed variant, `Fix = {"push", "tell"}`. One TLC worker, `-Xmx2g`.

| cfg | The world | Why |
|---|---|---|
| `window` | machine 1 cut off from 2 and 3 at the start, 2 leads the old group, the cut may heal; command on 1; no crash, no growth; one write | the window itself: the old group goes on and commits, the cut heals, the old copies learn, the client learns and is served (a mutant bound) |
| `crash` | no cut; 1 leads and may crash once; command on 2; one write; the client reaches the home copies only | the old leader falls and the old group elects again; the command drops a voter that is down, or keeps all three (a mutant bound) |
| `down` | as `window`, with 1 able to crash once, no client | the recovered copy goes down: D, which knows by its reader, ends the window alone (a mutant bound) |
| `live` | `window` under `FairSpec`, with `Settles` | every fair run comes to rest |
| `grow` | `window` with growth | healing's pick of learners, D among them |
| `big` | `grow` with a crash of 1 and D's own asks on links not yet checked | everything at once, under one hour |

`big` was first written with a crash of 1 or 2. That run passed 2.5 million states in 11 minutes with its queue still growing (807,000 states at depth 17), so it would not end inside the hour; it was stopped and cut to a crash of 1 alone, before any mutant run *(measured)*.

**The variants** run beside them, each with the answer it must give: `asis` (no fix, on `window`: violated), `asis-old` (no fix, no client: violated), `asis-ask` (no fix, no client, no link checked at the start and every server free to ask: violated), `asis-grow` (no fix, no client, with growth: violated), `asis-window` (no fix, with the ghosts and `WindowShut`: violated), `push` (the push alone: violated), `tell` (the tell alone: violated), `answer` (the answer and the tell, no push: violated). The reach checks are in the table above.

**The scored model** is the fixed variant. The mutant tool runs it on `window`, `crash` and `down`, in that order. These run `Spec` with no fairness: under `FairSpec` the same graph takes four times as long *(measured: 92 s against 22 s on `window`)*, and `Rest`, which every mutant bound checks, catches a step that is stuck. `live` checks `Settles` on the model.

**The tool's settings.** Cap: the tool's factor 10, per bound. Per-run limit: `--limit 600`. One worker (`--workers 1`), `JAVA_MEM=-Xmx2g`. The bar: 85 % on the whole score, strict as the tool counts it (V5-62, DEV-03, DEV-10 (c) and (d)).

**The tool's twelve choices** are as [models/tools/README.md](../tools/README.md) "Choices where V5-62 says nothing" gives them, with no change here: (1) a site whose drop is ill-formed or unbounded is not a rule; (2) a drop that ends tlc-failed or timeout is unfinished, and the line starts `FAIL`; (3) Java's and TLC's own failures are tlc-failed; (4) a rule's flip or swap that is ill-formed, unbounded, timed out or tlc-failed stays in the denominator, not caught; (5) a rule's own drop is one of its mutants, and the bar is read on the whole; (6) a `later` tag is accepted only if its drop is equivalent on every bound; (7) a mutant runs on each bound until one catches it; (8) equivalence compares first states, states and steps, stuttering left out; (9) swaps only inside one update's ordered list; (10) every kind of property failure counts as caught, but a temporal one in a run that hit the cap is unbounded; (11) a tag covers the sites that start on its line, and text no site covers is a note; (12) the cap is per bound, with one worker.

**The sites** (`mutants.py sites`, before any run): 30 to drop (16 guards, 14 updates), 69 `env`, no `later`, no notes.

**Lines tagged `env`, and why.** `Recover`'s world side: "not yet run", `Op` runs, `Op` is kept, the kept copies are copies of incarnation 1 that answer `Op`, the length is one a kept copy holds, and its updates of the commit, the old leader and the ghosts (the rules are the refusal, the longest log, the list, the config, the log and the copies). Raft's guards and updates in `Copy` and `Elect` (the cut-down Raft is the frame; the fence lines are the rules). `FrameUp`'s and `Bounce`'s leader, link and sender guards, their leader updates and ghosts, and `Bounce`'s switch. The client's checks' "it seeks a leader", "it may reach m", "m runs", `CUp`'s "m holds a copy", `CDown`'s switch and "it holds one". `SPass`'s and `SUp`'s link and "an ask is made" (when an ask is made is traffic: the world's, or a push), and `SUp`'s "b holds a copy". `Read`'s "D holds no copy", its link and "m holds a copy", and its ghost. `Take`'s "the answer is on its way" (sent, checked link, committed) and its updates. No line is tagged `later`: nothing here waits for another slice.

**What is not mutated, and why.** `Hinc`, `Usable`, `Seeks`, `Sends`, `PushNow`, `Asks`, `Answers`, `Ballot` and `Committed` are definitions outside the region, each part of an env guard above or of a rule's own text. Raft's commit and check quorum, growth, the client's send and refusal, the crashes, cuts and heals, and `Init` are outside the regions.

**Sites that may not be rules here, said before the run.**

- `Bounce`'s two: `answer` is off in the scored variant, so the drops are the model itself.
- The three "a check rides this ask" guards (`line:recheck-lower` in `CPass`, `CUp` and `CDown`) and `SPass`'s `line:check-once`: dropping one only adds checks, which no property forbids.
- `CUp`'s and `FrameUp`'s new-copy updates: with the push, a check from a new home copy or from D reaches the same old copies, so no property may need the client's path or the frame's on these bounds; and `FrameUp` to an old copy needs growth, which no mutant bound has. (`FrameUp`'s guard is still reached: the old leader's frame to a new copy.)
- Two flips that only add a stutter, so equivalent: `CDown`'s `cinc < Hinc(m)` to `<=`, and the reader's `Inc(m) >= rinc` to `>`.
- `FrameUp`'s `Inc(f) < i` to `<=` (a frame of a copy's own incarnation wipes it): caught only if a wiped copy then wins an election below the commit (`crash`), so it may survive.

Each is listed after the run with its class.

## The runs

One TLC worker, `-Xmx2g`, on the 4-core cloud box, sharing it with other runs; times are wall-clock *(measured)*. `results/runs.txt` keeps the lines of `./run.sh big`, and `results/traces/` the trace of each run that fails.

| cfg | Result | States (distinct) | Depth | Time |
|---|---|---|---|---|
| `window` | every property holds *(checked)* | 64,409 | 21 | 26 s |
| `crash` | every property holds *(checked)* | 104,097 | 20 | 39 s |
| `down` | every property holds *(checked)* | 491 | 12 | 1 s |
| `live` | every property holds, `Settles` too *(checked)* | 64,409 | 21 | 100 s |
| `grow` | every property holds *(checked)* | 518,966 | 26 | 176 s |
| `big` | every property holds *(checked)* | 3,960,843 | 30 | 1,310 s (22 min) |
| `asis` | `ClientServed` fails, 6 states (finding F2) | 347 | 6 | 1 s |
| `asis-old` | `EndsOnReach` fails, 4 states (F1) | 8 | 4 | 1 s |
| `asis-ask` | `EndsOnReach` fails, 4 states (F1) | 8 | 4 | 0 s |
| `asis-grow` | `EndsOnReach` fails, 6 states (F1) | 29 | 6 | 1 s |
| `asis-window` | `WindowShut` fails, 10 states (F1) | 1,711 | 10 | 2 s |
| `push` | `ClientServed` fails, 8 states (F2) | 2,870 | 8 | 3 s |
| `tell` | `EndsOnReach` fails, 8 states (F1) | 1,084 | 8 | 2 s |
| `answer` | `EndsOnReach` fails, 8 states (F1: the answer alone is not enough) | 1,191 | 8 | 2 s |

Every reach check is reached *(checked)*: `reach-recover` in 2 states, `reach-window` 6, `reach-new` 7, `reach-log` 3, `reach-member` 4, `reach-home` 4, `reach-client` 4, `reach-frame` 6, `reach-reply` 4, `reach-refused` 9; each in 3 s or less.

## The mutants

`./run.sh mutants`, on `window`, `crash` and `down`, with the settings of the reading; about 35 minutes *(measured)*. `results/mutants/mutants.md` gives every site and mutant, `mutants.json` every run with its TLC line, and `results/mutants-last-lines.txt` the tool's last line:

`ok mutants Recover: rules 22, made 29, equivalent 2, frame-dead 0, caught 27 of 27 (100.0 %), bar 85 %; flips and swaps 5 of 5 (100.0 %)`

- **The ablation.** 30 sites: 22 rules, each drop caught (most on `window`; `SPass`'s `Hinc(a) = Hinc(b)` on `crash`). The 8 that are not rules are the 8 the reading named before the run: `Bounce`'s guard and update and `FrameUp`'s new-copy update, equivalent (`answer` is off, and no mutant bound grows the group); `CUp`'s "a check rides this ask" guard, equivalent; the same guard in `CPass` and `CDown`, `SPass`'s `line:check-once` and `CUp`'s new-copy update, survived. Each of those only adds checks, or adds a path the push already covers; no property here wants fewer checks or a second path.
- **The flips.** 7 made. `Recover`'s `Hs(v) <= k` to `<` stops the command from ever running, caught by `Rest` (the recovery must have run at rest). `FrameUp`'s `Inc(f) < i` to `<=` wipes a copy of the frame's own incarnation, caught on `crash` by `RaftKept`, so the reading's fear that it might survive did not come true. `CUp`'s and `SUp`'s `>` to `>=` wipe a copy of the same incarnation, caught by `RaftKept`. `Take`'s `>=` to `>` stops every answer, caught by `Rest`. `CDown`'s `<` to `<=` and `Read`'s `>=` to `>` only add a stutter: equivalent, as the reading said.
- **Swaps**: none made; no update here has an ordered list.
- **Notes**: the tool printed none (`sites`: 0 notes), so there was nothing to decide.

## What the model found

**F1. As HEAL 2.15 writes it, an old home copy need never learn of the recovery, and the window can stay open with every machine up and every link whole** *(checked: `asis-old`, `asis-ask`, `asis-grow`, `asis-window`)*. HEAL 2.15's first paragraph says (`meta-directory.7`): "Every resource check carries the home group's incarnation, so an old home copy that returns learns of a recovery from any member that has read it." But a check rides only a resource's first `ASK` on a link (SHAPES 7.5 field 4), the fence drops an old frame without a word, and the recovered group sends frames only to its own config. Nothing in the design must reach an old copy.

- `asis-old` (4 states): the command keeps machine 1, cut off from 2 and 3; 1 leads the new group; D's reader takes incarnation 2 from 1's home log. The group is at rest. D holds 2 and has live links to the old copies 2 and 3, but those links were checked before the recovery, so nothing D sends carries the new incarnation.
- `asis-window` (10 states): the old copies take the client's write and commit it after the recovery; the client takes its answer; the cut heals. At rest, with every machine up and every link whole, 2 still leads the old group. Machine 1's config is itself alone, so it sends 2 and 3 no frame; 2's frames to 1 are dropped by the fence; the new links from 1 carry a check only if 1 ever asks 2 or 3 for something.
- `asis-ask`: the same, with no link checked at the start and every server free to ask: an ask is traffic, and no step the design must take makes one.
- `asis-grow` (6 states): healing grows the new group onto D, its pick, and the new group's frames never go to 2 or 3.

HEAL 2.15's second paragraph also says the old copies go on "until they read the bump, in the home log or on a resource check". The old copies are copies of the old home log, so they cannot read the bump there (E-51).

*What ends the window* *(checked)*. With the push (`Fix` `push`: a server whose home incarnation is above the one its link's check passed at checks that link again, and a new link's first ask carries the check), `EndsOnReach` holds on every bound: at rest, no machine that holds the new incarnation has a live link to an old copy. So the window ends at the first check or frame that reaches an old copy, and stays open only while none can: while every informed machine is cut off from the old copies or down. Each way is reached: a check from a new home copy (`reach-home`), from D, a member of another group, while machine 1 is down (`reach-member`), a client's check (`reach-client`), and a frame of the new group to a copy healing adds (`reach-frame`). The answer to a dropped frame (`answer`) is not enough alone: D, which knows by its reader, sends the old copies no Raft frame, so `answer` fails `EndsOnReach` while 1 is cut off from them.

*Suggestion* (a spec change, not made here): `meta-directory.7` should say that a server makes the check again on each live link when its home incarnation goes up, and that a new link's first ask carries it, whatever the resource's asks; HEAL 2.15's "in the home log or on a resource check" should say "on a resource check or a frame of the new incarnation".

**F2. As written, a client that checked before the recovery can never use the resource again** *(checked: `asis`, `push`)*. HEAL 2.15's last sentence: "A client holds a group's incarnation from its resource check (SHAPES 7.5 field 12) and refuses an answer from a lower one." But a check that fails on another incarnation is answered `wrong-cluster` with flag bit 1 clear (SHAPES 7.5 field 4), so with no field 12 and no incarnation, and the open or ask waiting on it ends (client/DESIGN 2.2, "A check on another link").

- `asis` (6 states): the client checks machine 1 at incarnation 1; the cut heals; the command keeps all three (it drops no voter, so `recover.2` lets it run); 2 leads at incarnation 2. Every check the client makes now fails with no incarnation in it, so it cannot tell whether the server is newer or older, and its write is never answered. With the push on as well, the same (`push`, 8 states).
- An open made again as a first contact (incarnation 0) would pass at whichever copy it reaches first, an old one too *(reasoned)*, so it is no way out.

*Suggestion*: the `wrong-cluster` answer to a failed check names the server's home incarnation (SHAPES 7.5 field 4, and HEAL 2.15's last sentence). A client that holds a lower one takes it and opens new links, so the answers on its old links are refused; a client that holds a higher one tells the server by its check, which already makes the server's copy come back as a new copy (`meta-directory.3`). With both suggestions (`Fix = {"push", "tell"}`) every bound holds *(checked)*.

**The fixed variant** *(checked on `window`, `crash`, `down`, `grow`, `big`)*: no Raft message crosses incarnations (`NoMix`, `NoCross`); a client that holds the new incarnation takes no answer of the old one (`ClientNoOld`); no write is lost that the command did not list (`NoLostUnlisted`), and the recovered log keeps what every kept copy held (`KeepsHeld`); the command drops no voter that answers (`NoDropAnswering`). At rest with every machine up and every link whole, every old copy has come back as a new copy, every machine says incarnation 2, the recovered group has a leader and has committed its log, and the client's write is answered. Every fair run comes to rest (`Settles`, on `live`).

## What it leaves out

- **Raft is cut down** *(reasoned)*: one log a lineage, a follower's copy a prefix of it, and a vote by length alone. So "the longest log any of them holds" (`recover.3`) is safe here by construction. In real Raft two answering copies can hold logs of the same length from different terms, or a longer log that is stale; the longest is then not the one with the latest term, and the command could drop a write the other copy holds. The command's list (`recover.1`) still names it, but Raft's own order (last term, then length) would be the safer pick. A model with terms is owed if the command is to pick by length.
- **One recovery, one client, one or no write, three home copies and one member of another group.** A second recovery while old copies of two incarnations are still about, more groups and more clients are not run.
- **Answers carry no incarnation**, as in the design; the client judges an answer by its link's check. With the tell, the model closes a link that was checked at the lower incarnation and opens a new one, so the answers of the old link go with it. A design could instead keep the link and check it again, if a copy that comes back as new never sends an answer of its old self *(reasoned)*; the model does not run that form.
- **The window's length** is not timed: the model shows what ends it and that it ends once a check or a frame reaches an old copy, not how long that takes.
- **How the operator learns of the list** (`recover.1`'s wording, its output) and the call's bytes (HEAL 3.3) are not modelled.
- **Growth** is healing's pick of a learner from the machines the leader reaches, with no promotion to voter; the hand-back, the watchdog and quiet groups are not here.

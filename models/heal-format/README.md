# A format raise with a copy down

The model [spec/HEAL.md](../../spec/HEAL.md) 5.2 item 10 owes: a resource's version or fold version raised while one copy is down, which then comes back on old code (HEAL 2.14; [NOTES](../../spec/NOTES.md) 40, slice 2). No product code. One TLA+ spec, [Format.tla](Format.tla), one `.cfg` a bound, [run.sh](run.sh), results in `results/`.

`results/` keeps a line for each run and a row for each mutant. The other files this page names there (traces, each run's JSON, the tools' last lines) are in git: `git show f266ec3c:models/heal-format/results/`.

Each claim is marked: *(checked)* by TLC on every reachable state of the stated bound, *(measured)* a count or a time from a run here, *(reasoned)* argued and not run.

## The question

A **roll** moves a resource's servers onto a new build, one at a time (HEAL 2.14). Two numbers can then go up. The **resource's version** is the format of its entries and frames; it lives in the home log, the log of the resource's group 0 (`cluster-version.2`). The **fold version** says how a copy turns entries into rows (`data`'s build and fero's way in); each group's log holds an entry that names the one in force from that index (`fold-version.1`). Each is raised only once every copy can run it, and never lowered (`cluster-version.5`). A copy that cannot run the version in force serves nothing (`fold-version.5`, `cluster-version.3`).

So: one copy is down while the roll raises a version, and then it comes back on the old build. Is it refused, so that it never folds an entry wrongly, never serves, and never stops the group taking writes on the others? Comes back on the new build, does it catch up and serve? How does the raise count a copy that is down: does it wait for it, skip it, or heal around it? And with every machine up on the new build, does the raise end?

## In short

HEAL 2.14 does not say how a raise counts a copy that is down, and the two plain readings both raise with a copy down. However the count is read, an old copy that comes back after a raise keeps its Raft part, can win an election, and then leads a group it cannot serve. And the resource's version, one entry in the home log, reaches a leader of another group only through that leader's own home copy, which can lag. Four changes close these, and a fifth lets a copy that missed the alter open on the new build. With all of them, every bound run here holds *(checked)*:

1. **`now`** (`cluster-version.2`, `fold-version.6`): a raise counts every copy of the group, each by a HELLO of the life it runs now; a copy that is down holds the raise. Counting the copies that answer now (`live`) or each copy's last word (`last`) raises with a copy down (`asis-live`, `asis-last`).
2. **`stand`** (`fold-version.5`, `cluster-version.3`): a copy that cannot run the fold version, or speak the resource version, that its own logs name does not stand for election. Without it the old copy wins and leads a group it cannot serve (`asis-old`), or, with a step-down, wins and steps down for ever (`no-stand`). A voter's check in its place is not enough (`vote-only`).
3. **`rtake`**, part one (`cluster-version.2`, `.3`): each group other than the home group takes a raised resource version up, by an entry in its own log, as it takes up the settings (`meta-catalog.5`); the version is in force in that group from that entry, and the raise is done once every group has it. Without it, an old copy that won another group's election before the raise committed judges a write there after it (`no-rtake`), even with the candidate's and the voter's checks.
4. **`rtake`**, part two: a leader that cannot run or speak what its own logs name steps down. Without it that copy leads the other group for good.
5. **`peerset`** (`meta-catalog.1`): a returning copy's open is checked against the settings record as a live peer hands it out. Checked against the copy's own record, a copy that was down when the alter added the new build's hash is refused on the new build (`asis-stale`).

With them, no copy folds an entry under another version than the one in force, two copies hold the same rows, a raise is written only while every copy can run it and never lowers a version, no write is judged by a leader that cannot run or speak the versions in force, the alter is answered only once every group took it up, and at rest every group has a leader that can take a write *(checked)*. Each goal is reached: a raise ends, an old copy after a raise is refused while a write commits on the others, and a copy down across the roll comes back on the new build and serves *(checked)*.

## The world

Three machines, `1`, `2` and `D` (machine 3), hold a copy of every group of one resource: the home group (group 0) and, with `NG = 2`, one more. Two builds: build 1 (old) runs fold version 1 and speaks resource version 1; build 2 (new) runs and speaks 1 and 2. A build here stands for the whole code identity: `data`'s build, fero's way in and the kernel (`fold-version.3`; NOTES 40's code hash).

- **Raft, cut down** *(reasoned)*. Each group has one log; each copy holds a prefix of it, the leader the whole of it. A leader sends a follower its whole log in one step, and the commit moves to the highest index a majority holds. A group with no leader elects: a copy that is up wins with a majority of the copies that are up and hold no more than it; entries past its log are dropped. No link is cut: a link is up while both ends run, and a HELLO on it says the build its sender runs. So a leader knows which copies run, and on which build.
- **A copy's fold.** Each copy keeps, for each group, what folding each committed entry gave, in this life; a stop loses it, and a start folds the copy's log again from the first entry under its build. Folding an entry under fold version `v` gives `v`, or 0 for a version the build cannot run, or 9 when the build folds version 1 differently (`Differs`).
- **The alter.** The operator adds build 2's code hash to the settings record by a home log entry (`meta-catalog.2`); each other group takes it up by an entry in its own log once the home log has committed it, and the alter is answered once every group has committed its take-up (`meta-catalog.5`). An alter whose entry a leader change dropped is made again. A start's open is refused unless the settings record allows the build's hash (`meta-catalog.1`).
- **The roll.** The operator starts it, unless the new build would fold a record differently (`fold-version.7`, "before any copy stops"). Once it runs, machines 1 and 2 start only on build 2; D starts on build 1 or 2. The raises are the leaders' own steps once the roll runs: the home group's leader raises the resource's version, each group's leader its fold version. `Raise` says which of the two a bound's roll makes.
- **The world's steps** (`\* env`, and the `World` action, never fair): a machine stops (a crash, or a roll's stop; `MaxStop` for machines 1 and 2 together, `MaxDown` for D) and starts again on a build the world picks; the alter; the roll's start; a client's write (`MaxW`).
- **Where a run starts** (`From`): `start`, every machine on build 1; `rolled`, every machine on build 2 with nothing raised; `raised`, the roll done and every raise committed and folded everywhere. `Lead` leads every group at the start (0: no leader yet). Without `Alter`, the alter was made and answered before the run.

## The rules

Each rule line in the spec ends `\* @rule <id>` with the ledger's id, or `line:<name>` for a line that is part of how a rule is carried out and has no id of its own.

| Action | What it does | Ids |
|---|---|---|
| `AlterAdd` | the alter that adds build 2's code hash is one home log entry | `meta-catalog.2` |
| `TakeUp` | a group takes the settings version up by an entry in its own log, once its leader's home copy has it committed, and only a newer one | `meta-catalog.5`, `line:take-once` |
| `AnswerAlter` | the alter is answered once every group has committed its take-up | `meta-catalog.5`, `line:answer-once` |
| `TakeRv` | with `rtake`: a group other than the home group takes a raised resource version up by an entry in its own log, once its leader's home copy has the raise committed, only a newer one, and only if its leader speaks it | `line:rv-take-after-home`, `line:rv-take-once`, `line:rv-take-speaks`, `line:rv-take-up` |
| `StepDown` | with `rtake`: a leader that cannot run or speak what its own logs name steps down | `line:unable-steps-down` (for `cluster-version.3`) |
| `RollStart` | a roll onto a build that would fold differently is refused before any copy stops | `fold-version.7` |
| `Start` | a start's open is refused unless the settings record allows the build (the opener's own record as written; the committed one with `peerset`) | `meta-catalog.1` |
| `RaiseRv` | the home group's leader raises the resource's version by a home log entry, only upward, once every copy is counted able (`Count`) | `cluster-version.2`, `.5` |
| `RaiseFv` | a group's leader raises its fold version by an entry in its own log, only upward, once every copy is counted able | `fold-version.1`, `.6`, `line:fold-version-up` |
| `Fold` | a copy folds its next committed entry under the fold version in force at that index, and only if its build can run it | `fold-all.1`, `fold-version.4`, `.5` |
| `Write` | a leader judges a write only if it can run the fold version at its log end and speak the resource version it goes by (its home copy's, as written; its own group's take-up, with `rtake`) | `fold-version.5`, `cluster-version.3` |
| `Elect` | with `stand`, a copy that cannot run or speak what its own logs name does not stand; with `vote`, a voter checks the candidate's build against its own logs | `line:unable-does-not-stand`, `line:vote-checks-versions` (for `fold-version.5`, `cluster-version.3`) |

`Count` is how a raise counts the copies: `live`, every copy that runs (one that is down is skipped); `last`, every copy's last word, kept while it is down; `now`, every copy, each running now (one that is down holds the raise). HEAL 2.14 says none of these (finding 1). `Fix` names the other changes a variant turns on.

## The properties

| Name | What it says | Rules it guards |
|---|---|---|
| `NoWrongFold` | every copy folded each entry under the fold version in force at its index (so never under one its build cannot run, and never differently) | `fold-version.4`, `.5`, `.7`, `fold-all.1` |
| `SameRows` | two copies that folded the same entries of a group hold the same rows | the same |
| `RaiseWhenAble` (action) | a raise entry is written only while every copy runs, on a build that can run it (a copy that is down runs none) | `cluster-version.2`, `fold-version.6` |
| `NoLower` (action) | the committed resource version, each committed fold version and each committed take-up never go down, and a raise entry names a version above the one in force at its log end | `cluster-version.5`, `line:fold-version-up` |
| `NoServeUnable` (action) | a write is judged only by a leader that can run the fold version at its log end and speak the resource version in force: the one the home log has committed, as written; with `rtake`, in another group, the one that group's log has taken up | `fold-version.5`, `cluster-version.3`, the stand check, `rtake` |
| `AnswerAfterAll` (action) | the alter is answered only once every group has committed its take-up | `meta-catalog.5` |
| `TakeAfterHome` (action) | a group takes a settings version, or a resource version, up only once the home log has committed it, and only a newer one; a resource version only under a leader that speaks it | `meta-catalog.5`, `rtake` |
| `RunsAllowed` | every machine that runs, runs a build the committed settings record allows | `meta-catalog.1`, `.2` |
| `LeadUp` | a leader runs | the frame |
| `NoStuck` | at rest (no calm step can change anything) with every machine up on one build: every group has a leader, has committed its log and is folded on every copy; an alter in the home log is answered; and on build 2 the raise has ended (each raise of `Raise` committed, and with `rtake` taken up in every group) | every rule whose loss leaves a raise, an alter or a fold waiting |
| `WritableOnOthers` | at rest with every machine up and machines 1 and 2 on build 2, whatever D runs: every group has a leader that can run its fold version and speak the resource version the home log has committed | the stand check and the step-down (`fold-version.5`, `cluster-version.3`) |
| `Settles` | every fair run comes to rest | every rule whose loss loops |

### Reach checks

Each says a goal is never reached; TLC must find it violated.

| Check | Goal | cfg |
|---|---|---|
| `NotRaised` | a raise ends: both versions committed in every group | `reach-raised` |
| `NotOldRefused` | D, back on build 1 after the raise, holds the raise and is refused (its fold stops before it), while a write after the raise commits on the others | `reach-old` |
| `NotBackServes` | D, down after the roll began and before the raise, comes back on build 2 after it and serves (its fold reaches every commit) | `reach-back` |
| `NotStaleBack` | D, down when the alter committed, opens on build 2 at once | `reach-stale` (and `asis-stale`, which must hold: finding 5) |
| `NotUnableLeads` | D, on build 1, leads the other group while its home copy has the raise committed: the window `rtake` closes, reached in the fixed model | `reach-split` |

## The reading

Written and committed before any mutant run (V5-62). It may get stricter after a run, never looser.

A first reading was committed with `stand`, `vote` and `peerset` as the fix. Before any mutant run, the two-group property bound failed on it (finding 4), so the model gained `rtake` and this reading replaces that one. It is no looser: the same bar, cap, limit and choices, one more mutant bound, and more properties.

**The bounds.** Every property bound runs the fixed variant: `Count = "now"`, `Fix = {"stand", "peerset", "rtake"}`. One TLC worker, `-Xmx2g`.

| cfg | The world | Why |
|---|---|---|
| `roll` | `start`, alter answered before, one group; 1 and 2 stop twice in all, D once; no write | the roll with D down: the count, the fold on a restart, the raises (a mutant bound) |
| `after` | `raised`, one group; 1 and 2 stop once in all, D once; one write | D back on build 1 after the raise: the fold's stop, the stand check, the judge (a mutant bound) |
| `lead` | `rolled`, D leads, one group; D stops once; no write | D raises, stops before the raise commits, and comes back on build 1: the stand check (a mutant bound) |
| `alter` | `start`, the alter in the run, two groups; D stops once; no write | the alter, its take-up and answer, the open of a copy that missed it (a mutant bound) |
| `differs` | `start`, a build that folds version 1 differently; 1 or 2 stops once | `fold-version.7` (a mutant bound) |
| `split` | `rolled`, no leader yet, two groups, the resource's raise alone; D stops once; no write | D wins the other group on build 1 before the raise commits: the take-up and the step-down (a mutant bound; safety and `NoStuck` only) |
| `after2` | as `after`, two groups | the after-raise checks across two groups |
| `full` | `start`, the alter in the run, one group; 1 and 2 stop twice, D once; one write | the whole story, small |
| `deep` | as `full`, with three stops of 1 and 2 and two of D | D back on build 2 then rolled back after the raise, and a leader's stop after it; safety and `NoStuck` only |
| `two` | `rolled`, no leader yet, two groups, the resource's raise alone; D stops twice, the others never; one write | `split` with D's second stop and a write; safety and `NoStuck` only |

The two-group bounds raise the resource's version alone (`Raise = {"rv"}`): with both raises the folds of six copies interleave past a few million states, and the fold version is a group's own, which the one-group bounds cover. `two` was first written with one stop of machines 1 and 2 as well; that run passed 6.8 million states in 21 minutes with its queue still growing, so it would not end inside the hour, and it was stopped and cut to the world above before any mutant run.

**The variants** run beside them, each with the answer it must give: `asis-live` (`Count = "live"`, no fix, on `roll`'s world: violated), `asis-last` (`Count = "last"`, no fix, `roll` with D stopping twice: violated), `asis-old` (`now` with `peerset` only, on `after`: violated), `vote-only` (the voter's check in place of the others, on `lead`: violated), `no-stand` (no candidate's check, on `lead`: violated), `no-rtake` (the candidate's and the voter's checks, no take-up, on `split` with one write: violated), `asis-stale` (no `peerset`, on `alter`, with `NotStaleBack`: holds). The reach checks are in the table above; each runs `Spec` with no fairness.

**The scored model** is the fixed variant. The mutant tool runs it on `roll`, `after`, `lead`, `alter`, `differs` and `split`, in that order: each takes seconds, and the tool runs TLC once a site and once a mutant on each bound, with graph dumps for the equivalence check. The bigger bounds are for the properties.

**The tool's settings.** Cap: the tool's factor 10, per bound. Per-run limit: `--limit 600`. One worker (`--workers 1`), `JAVA_MEM=-Xmx2g`. The bar: 85 % on the whole score, strict as the tool counts it (V5-62, DEV-03, DEV-10 (c) and (d)).

**The tool's twelve choices** are as [models/tools/README.md](../tools/README.md) "Choices where V5-62 says nothing" gives them, with no change here: (1) a site whose drop is ill-formed or unbounded is not a rule; (2) a drop that ends tlc-failed or timeout is unfinished, and the line starts `FAIL`; (3) Java's and TLC's own failures are tlc-failed; (4) a rule's flip or swap that is ill-formed, unbounded, timed out or tlc-failed stays in the denominator, not caught; (5) a rule's own drop is one of its mutants, and the bar is read on the whole; (6) a `later` tag is accepted only if its drop is equivalent on every bound; (7) a mutant runs on each bound until one catches it; (8) equivalence compares first states, states and steps, stuttering left out; (9) swaps only inside one update's ordered list; (10) every kind of property failure counts as caught, but a temporal one in a run that hit the cap is unbounded; (11) a tag covers the sites that start on its line, and text no site covers is a note; (12) the cap is per bound, with one worker.

**The sites** (`mutants.py sites`, before any run): 29 to drop (21 guards, 8 updates), 36 `env`, no `later`, no notes.

**Lines tagged `env`, and why.** The switches of a bound or a variant (`Alter`, `Raise`, `"rtake" \in Fix`); `AlterAdd`'s "no alter entry yet" (an alter a leader change dropped is made again by the operator) and its leader; `TakeUp`'s and `TakeRv`'s "another group" and leader; `StepDown`'s "has a leader" and its hand-back of the log it held (Raft's, as at a stop); `RollStart`'s "no roll yet" and its update (the operator's); `Start`'s "is down", the builds the world picks and its updates, the ghost `stale` among them; each raise's "the roll runs" (the operator asks for the raise by the roll) and its leader; `Fold`'s "runs"; `Write`'s budget, its leader, its entry and its count (a write is the world's; its refusals are rules); `Elect`'s Raft guards ("no leader", "runs", a majority that holds no more) and its updates. No line is tagged `later`: `fold-version.2` (slice 4) and `cluster-version.1` and `.4` (slice 1) have no line here.

**What is not mutated, and why.** `Counted`, `Fits`, `StandOK`, `VoteOK`, `RvSeen` and `OpenSet` are definitions outside the region: each is the whole of one guard (`Counted` of each raise's count, `StandOK` and `VoteOK` of the two election checks, `Fits` of the step-down, `RvSeen` of the judge's resource check, `OpenSet` of the open), and the tool drops that guard. Raft's copying, the commit, the stops and `Init` are outside the regions.

**Sites that may not be rules here, said before the run.** `Write`'s two guards (`fold-version.5`, `cluster-version.3` at the judge): with `now`, `stand` and `rtake`, a leader that cannot run or speak the versions its group's log names never wins, and so dropping either should break nothing on these bounds *(reasoned)*; they are a second wall, and they are what refuses an old leader in the variants. `Elect`'s voter's check (the fixed variant has no `vote`, so its drop is the model itself). `AnswerAlter`'s `~answered` (dropping it only answers again, a stutter). `AlterAdd`'s entry (dropping it leaves the alter undone, which no property asks for). Each is listed after the run with its class.

## The runs

One TLC worker, `-Xmx2g`, TLC 2026.12.16, on a shared cloud box; times are wall clock *(measured)*. The small set is one `./run.sh` (`results/runs-small.txt`); the two big bounds were run by name, `./run.sh two` and `./run.sh deep` (`results/runs-big.txt`). `./run.sh big` runs them all.

| cfg | Result | Distinct states | Depth | Time |
|---|---|---|---|---|
| `roll` | holds *(checked)* | 5,790 | 22 | 5 s |
| `after` | holds *(checked)* | 2,875 | 18 | 2 s |
| `lead` | holds *(checked)* | 3,863 | 16 | 3 s |
| `alter` | holds *(checked)* | 5,028 | 17 | 5 s |
| `differs` | holds *(checked)* | 14 | 5 | 1 s |
| `split` | holds *(checked)* | 52,790 | 21 | 14 s |
| `after2` | holds *(checked)* | 198,176 | 25 | 231 s |
| `full` | holds *(checked)* | 529,769 | 30 | 234 s |
| `two` | holds *(checked)* | 3,287,682 | 28 | 749 s |
| `deep` | holds *(checked)* | 5,355,100 | 35 | 830 s |
| `asis-live` | fails `RaiseWhenAble`, 8 states *(checked)* | 627 | 8 | 1 s |
| `asis-last` | fails `RaiseWhenAble`, 11 states *(checked)* | 2,232 | 11 | 2 s |
| `asis-old` | fails `WritableOnOthers`, 11 states *(checked)* | 1,742 | 11 | 1 s |
| `vote-only` | fails `WritableOnOthers`, 10 states *(checked)* | 2,256 | 10 | 3 s |
| `no-stand` | fails `Settles`, a loop after 11 states *(checked)* | 4,536 | 16 | 2 s |
| `no-rtake` | fails `NoServeUnable`, 8 states *(checked)* | 3,675 | 8 | 2 s |
| `asis-stale` | holds `NotStaleBack` *(checked)* | 4,212 | 17 | 1 s |
| `reach-raised` | reached, 12 states *(checked)* | 1,536 | 12 | 1 s |
| `reach-old` | reached, 5 states *(checked)* | 93 | 5 | 1 s |
| `reach-back` | reached, 15 states *(checked)* | 3,375 | 15 | 1 s |
| `reach-stale` | reached, 6 states *(checked)* | 79 | 6 | 1 s |
| `reach-split` | reached, 7 states *(checked)* | 449 | 7 | 1 s |

A "fails" or "reached" run stops at its first trace, so its count is what TLC had seen by then. Each trace is in `results/traces/`.

## The mutants

The tool's last line (`results/mutants-last-lines.txt`; the whole run in `results/mutants/`):

```
ok mutants Format: rules 23, made 30, equivalent 0, frame-dead 0, caught 30 of 30 (100.0 %), bar 85 %; flips and swaps 7 of 7 (100.0 %)
```

The bar is met *(checked)*: 30 of 30 on the whole, strict. Flips and swaps alone: 7 of 7, all flips (no update here has an ordered list to swap). The 23 drops are caught by construction. The 7 flips are the comparisons of the settings take-up (`<=` and `<`), the answer (`>=`), the resource take-up (`<=` and `<`) and the two raises' "only upward" (`>`). Each was caught: by `NoStuck` (a take-up or an answer that waits for good), by `TakeAfterHome` (a take-up made twice) or by `NoLower` (a raise to the version in force).

The tool printed no notes. The 29 sites, by class:

- **Rules, caught** (23): the take-ups, the answer, `TakeRv`'s four lines and both of `StepDown`'s, the roll's refusal of a build that folds differently, the open's check, both raises' three lines, the fold's version, its build check and its update, and the candidate's check. Each property that caught a drop is in `results/mutants/mutants.md`; every property but `SameRows`, `LeadUp` and `NoServeUnable` caught at least one.
- **Not rules, said so in the reading** (5): `AlterAdd`'s entry (survived: no property asks that an alter be made); `AnswerAlter`'s `~answered` (equivalent: a second answer changes nothing); `Write`'s two checks (equivalent: in the fixed model no leader that cannot run or speak its group's versions ever wins, so the judge's own check never refuses; it is a second wall); `Elect`'s voter's check (equivalent: the fixed variant has none).
- **Not a rule, not foreseen** (1): `Fold`'s "only what is committed and held" (`fold-all.1`). Dropped, the fold reads past the log's end and TLC stops with an error, so the tool counts it ill-formed (choice 1). The line is a rule in the plain sense, but its loss cannot be run here.

The 36 `env` lines were not mutated; the reading lists each and why.

## What the model found

Five findings against the design as HEAL 2.14 writes it. Each has a trace in `results/traces/` and a change the model runs as a named variant; the fixed variant holds on every bound. The changes are suggestions; HEAL.md is not changed here.

**1. A raise does not say how it counts a copy that is down** (HEAL 2.14, "Versions" and "Fold version"; `cluster-version.2`, `fold-version.6`) *(checked)*. The page says a raise waits until "every copy" runs a kernel that can speak the version, and until "every copy said it can run it". A copy that is down says nothing. The two plain readings both raise with a copy down. Counting the copies that answer now (`asis-live`, `RaiseWhenAble`, 8 states): machines 1 and 2 stop, 1 comes back on build 2 and is elected with D's vote, D stops, and 1 raises the resource's version with both others down, the others still on build 1. Counting each copy's last word (`asis-last`, 11 states): D comes back on build 2, says so, and stops; the raise counts it as able, and D may come back on build 1. *Suggested* (`now`): a raise counts every copy in the group's config, voters and learners, each by a HELLO of the life it runs now; a copy that is down holds the raise. So the raise **waits** for a copy that is down. It does not skip it, and it heals around it only as healing already does: a copy gone past `evict.after` is replaced by a spare (HEAL 2.5), and the raise then counts the spare. With three machines and no spare, a copy that is down for good stays in the config, absent (HEAL 2.7), and the raise waits for good *(reasoned)*; the page should say so, and say what the operator does then.

**2. An old copy that comes back after a raise keeps its Raft part, and can lead** (HEAL 2.14, "Fold version" and "Versions"; `fold-version.5`, `cluster-version.3`; LAYERS 8.5 steps 6 and 7) *(checked)*. The page says a copy that cannot run the version in force refuses to serve, and that a server that cannot speak the version is refused as a copy "when it joins and at the resource check". A copy that comes back does not join, and a member's votes and appends are not a resource check (LAYERS 7 rides it on a `SUB` or an `ASK`). So the copy still takes the log, votes and stands. `asis-old` (`WritableOnOthers`, 11 states): after the raise, the leader (machine 1) stops; D stops and comes back on build 1, and its fold stops at the fold version entry, as it should. D then wins with machine 2's vote, its log as long as machine 2's, and machine 1 comes back on build 2. Every machine is up, and the group rests under a leader that cannot run its fold version: it takes no write, and nothing moves it. *Suggested* (`stand`): a copy that cannot run the fold version, or speak the resource version, that its own logs name does not stand for election.

**3. A step-down or a voter's check does not replace the candidate's own check** (the same lines) *(checked)*. With a step-down but no `stand` (`no-stand`, `Settles`, a loop after 11 states), D on build 1 holds the raise, stands, wins, sees it cannot serve, steps down, and stands again, for ever. With a voter's check in place of `stand` (`vote-only`, `WritableOnOthers`, 10 states): D leads on build 2 and raises the fold version; before the raise commits, D stops and comes back on build 1, a roll undone. The others do not hold the raise yet, so their votes pass, and D wins; the raise then commits under a leader that cannot run it.

**4. A raise of the resource's version reaches another group's leader late** (HEAL 2.14, "Versions"; `cluster-version.2`, `.3`) *(checked)*. The resource's version is one entry in the home log, but it governs every group. A leader of another group learns of it only through its own copy of the home log, which can lag. `no-rtake` (`NoServeUnable`, 8 states), with both the candidate's and the voter's checks: the home leader writes the raise while every copy runs build 2; D stops and comes back on build 1 before it has the raise; no copy's home log has it committed yet, so D stands in the other group and wins. Then the raise commits at home, and D, its home copy still behind, judges a write in the other group under the old version. *Suggested* (`rtake`): each group other than the home group takes a raised resource version up by an entry in its own log, once the home log has committed it and only under a leader that speaks it, as it takes up the settings (`meta-catalog.5`); the version is in force in that group from that entry, and the raise is done once every group has taken it up. And a leader that cannot run or speak what its own logs name steps down. `reach-split` shows the window is still reached in the fixed model (7 states); `split` and `two` show it closes. The page should say from which index of each group's log a raised resource version is in force.

**5. A copy down across the alter is refused on the new build** (HEAL 2.14, "Settings"; `meta-catalog.1`, `.2`) *(checked)*. The page does not say which settings record a returning copy's open is checked against. Read as the copy's own (the home log its journal holds), a copy that was down when the alter adding the new build's hash committed still reads "old hash only", and its open on the new build is refused: `asis-stale` holds `NotStaleBack` on every state. It must come back on the old build, catch up, stop and start again. *Suggested* (`peerset`): check a returning copy's open against the settings record a live peer's resource check hands out (`home-records.2`); then it comes back on the new build at once (`reach-stale`, 6 states).

## What it leaves out

- **Healing and spares.** Three machines and a fixed config: no learner, no spare, no copy added or removed, so `meta-catalog.3` (a copy only if it can run an allowed hash, checked at a join and by healing) has no line. A fourth machine would let healing replace a copy down for good, and the raise go on (finding 1) *(reasoned)*.
- **Link cuts and late messages.** A link is up while both ends run, a HELLO is heard at once, and a leader sends a follower its whole log in one step. A late copy is still in the model: a copy's own logs lag until a leader sends to it, and findings 3 and 4 come from that lag. A cut link that hides a copy that runs is not run *(reasoned)*.
- **Both raises across two groups.** The two-group bounds raise the resource's version alone (see the reading); the fold version, a group's own, is raised in the one-group bounds.
- **Snapshots.** A copy catches up by the log alone; a snapshot made under one fold version and loaded by a copy on another build is not run.
- **The old hash's removal** (`meta-catalog.2`, "removes the old one only after the roll") and the write gate (`meta-catalog.4`): not needed for a raise. The removal would read "after the roll" with the same question as finding 1.
- **`fold-version.2`** (the fold version names `data`'s exact build: slice 4), **`fold-version.3`** (what the fold version names: the model's build stands for all of it), **`cluster-version.1`** and **`.4`** (slice 1: the frames' version, and the format copies write in), and the refusal's text (`fold-version.7`'s "names the pair").
- **Reads.** A read is served from a copy's fold at the commit (LAYERS 8.5 step 9), so a copy whose fold stops before a raise never reaches the commit and serves no read; the model reads this off `NoWrongFold` and the fold's stop, with no read step *(reasoned)*.
- **Derivers and methods during a roll** (HEAL 2.14; the owner's point 7.3 item 4), and the lease wait after a crash.

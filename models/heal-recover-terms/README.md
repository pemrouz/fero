# The recover command's log order, with terms

[RecoverTerms.tla](RecoverTerms.tla) checks which log the operator's recover command should restart a group from: spec/HEAL.md 2.15, 7.2 items 10 and 12, 7.3 item 2. It is the model 7.2 item 10 asks for before G14's code.

`results/` keeps a line for each run and a row for each mutant. The other files this page names there (traces, each run's JSON, the tools' last lines) are in git: `git show f266ec3c:models/heal-recover-terms/results/`.

## The question

HEAL 2.15 has the recover command restart a group that lost its majority "from the longest log any of them holds" (`recover.3`), after it lists the writes that may be lost (`recover.1`) and refuses while a voter it would drop still answers (`recover.2`). The recovery model (models/heal-recover, model 9) has no terms, so it could not tell a long log from a stale one. In Raft a longer log can be the staler one: an old term's tail that was never committed. The page reads the words as Raft's own order: the last entry's term, then the length. This model checks both orders, with terms, and says what is safe.

## In short

- **The words as written are not safe.** On four voters, the longest log can be the stale one, and the restart then loses an acknowledged write: two copies answer with logs of the same length, one from the term that committed a write and one from a term that lost, and "the longest" may pick the loser (`long-ack`, 11 states) *(checked)*. It can also drop an entry an answering copy knows is committed (`long-known`, 9 states) *(checked)*.
- **The page's reading, Raft's order, holds while the copies that answer meet every majority of the old config**: on four voters, where two copies answer, every property holds (`raft-four`) *(checked)*; on three, one copy answers and every order picks its log (`three`, `three-long`) *(checked)*. **It is not enough on five voters with three dead.** The two copies that answer need not meet the majority that committed a write, and Raft's order can pick a log from a term that lost: it loses an acknowledged write an answering copy holds (`raft-five-ack`, 13 states), and an entry an answering copy knows is committed (`raft-five-known`, 13 states) *(checked)*.
- **No order can keep every acknowledged write there.** Two pasts leave the two answering copies in the very same state, with write 1 acknowledged in one and write 2 in the other (the sight pair, `reach-sight-one` and `reach-sight-two`) *(checked)*. Whichever log the command picks, one past loses an acknowledged write.
- **What is safe** is the known order with a full listing. Among the logs that hold every entry an answering copy knows is committed, pick the highest last entry's term, then the longest. List every write an answering copy holds that the pick lacks, and say that any write acknowledged past the highest commit an answering copy knows may be lost. Every property but `NoAckLost` on five holds on every bound, up to 450,068 states; the known order is never worse than Raft's (`RaftKept`) and is the same on four voters *(checked)*. The listing is right for every order (`long-list`, `raft-five`) *(checked)*.
- The mutant tool on the known order: `ok mutants RecoverTerms: rules 12, made 14, equivalent 0, frame-dead 0, caught 14 of 14 (100.0 %), bar 85 %; flips and swaps 2 of 2 (100.0 %)`. One catch came from the world's half of a line, not the design's (The mutants, below).

## The world

One group of 3, 4 or 5 voters runs a small Raft with terms:

- **Elections** by Raft's vote rule: a voter votes only for a log at least as up to date as its own (the last entry's term, then the length). An election is one step: every voter that runs, is not cut off, and is of the candidate's incarnation hears the ask and takes the new term; a majority of the config must vote. The new leader appends an empty entry, as etcd's does.
- **Appends** with the log matching check: the leader sends its whole log, or a heartbeat up to what the follower agrees with. The follower drops each entry whose term differs from the leader's at that index, and all after it, and takes the leader's. Its commit rises to the leader's, but not past what it was sent. A message cut short by its size, or lost, is not drawn: either is the same as a whole send earlier and a heartbeat later.
- **Commits** by a majority of an entry of the leader's own term (a voter that died since counts: it answered before). A write is acknowledged to the client once it is committed. The client sends writes 1..W in order, each once.
- **Check quorum**: a leader that hears no majority steps down; a leader that hears a higher term steps down.
- **The world's steps** (`\* env`, or outside the regions): a leader loses its lead (a crash and a restart with its disk whole, or a cut that heals), at most `MaxLose` times, before the fall; `NDie` voters die for good, all at once, once (a voter that dies earlier is one that takes no part from then on, which the steps already allow); a copy is cut off from every other machine, at most `MaxCut` times; every cut heals at once.
- **The recovery.** Once the voters left alive are no majority, the operator's recover command may run, once. It runs on the copies that answer (each runs and is not cut off). It picks one answering copy's log by the order under test, lists the writes that may be lost, and restarts the group on the answering copies from that log, with the recover record at its end, as a new config of incarnation 2 (the fence: a copy takes no Raft message of another incarnation). The recovered group then elects and commits like the old one.

To keep the graph small, the recovery forgets what the dead copies held (their log, term and commit) and, when no old copy lives, the old group's committed log. Nothing reads them after the recovery: the dead never return, and every property that reads the old commits reads them on the recovery's own step.

`Order` picks the variant:

| `Order` | Which log the command restarts from |
|---|---|
| `long` | the words as written: a longest log (any of the longest) |
| `raft` | the page's reading: the highest last entry's term, then the longest |
| `known` | the fix this page names: among the logs that hold every entry an answering copy knows is committed (each copy's log up to its own commit), the highest last entry's term, then the longest |

## The rules

The design's own lines are inside `MUTATE-BEGIN`/`MUTATE-END`, one condition a line, each marked `\* @rule <id>` (a ledger rule) or `line:` (part of how a rule is carried out). Raft's own steps inside the region are tagged `\* env`: Raft is the frame, not the design under test.

| Line | Rule | What it says |
|---|---|---|
| 127 | `line:fence-vote` | a vote of another incarnation is dropped (2.15, "Old and new copies never mix messages") |
| 145 | `line:fence-append` | an append of another incarnation is dropped (2.15, the same) |
| 166 | `recover.3` one-of-them | the log is one answering copy's |
| 167 | `recover.2` | the command refuses while any voter it would drop answers |
| 168 | `recover.3` longest | `long`: no answering copy holds a longer log |
| 169 | `line:known-commit` | `known`: the log holds every entry an answering copy knows is committed |
| 170 | `recover.3` last-term | `raft`, `known`: no (eligible) answering copy's last entry has a higher term |
| 171 | `recover.3` then-length | `raft`, `known`: of those with the same last term, none is longer |
| 172 | `recover.1` | the listing names every write an answering copy holds that the picked log lacks |
| 173 | `recover.1` past | and says that any write acknowledged past the highest commit an answering copy knows may be lost |
| 174 | `recover.3` config | the new config is the answering copies |
| 175 | `recover.3` restart | each answering copy's log becomes the picked log, with the recover record at its end |
| 176 | `meta-directory.2` | the incarnation goes up on each answering copy |
| 177 | `line:restart-commit` | the restarted log, with the recover record, is committed on each answering copy |

## The properties

Invariants, on every reachable state:

- `LogMatch`: in each incarnation, two entries at the same index with the same term are the same, and so is all before them.
- `OneLeader`: one leader a term, in each incarnation.
- `NoLostCommit`: no commit is lost or changed, in each incarnation.
- `Applied`: each copy's log up to its commit is its incarnation's committed log. After the recovery this says every copy of the new group holds the restarted log (`recover.3` restart, `line:restart-commit`, the fences).
- `NoStuck`: at rest, with every machine that lives up and no cut, if the voters left alive are no majority, the recovery has run; the group in force has a leader, which has committed its whole log; and the client has sent every write (every rule; the command is never stuck).

Action properties, on the recovery's step:

- `NoAckLost` (`recover.3`): no acknowledged write that an answering copy held is lost: the restarted log holds it, at its index.
- `KnownKept` (`recover.3`, `line:known-commit`): every entry an answering copy knew was committed is in the restarted log, at its index.
- `RaftKept` (`known` against `raft`): every committed entry that a log Raft's order would pick holds is in the restarted log: the known order is never worse than the page's reading.
- `OneHistory` (`recover.3` one-of-them): the restarted log is a log some answering copy held.
- `ListCovers` (`recover.1`, `recover.1` past): every acknowledged write the restart does not keep is in the listing: named, or past the index it gives.
- `ListHeld` (`recover.1`): every write an answering copy held that the restart does not keep is named.
- `ListExact` (`recover.1`): the listing names no write the restart keeps.
- `NoDropAnswering` (`recover.2`, `recover.3` config): the new config drops no voter that answers.
- `NotKnownDiffer`, on four voters only: the known order and the page's reading pick the same log there (the answering copies meet every majority).

### Reach checks

Each says a goal is never reached; TLC must find it broken.

| cfg | Property | The goal |
|---|---|---|
| `reach-recover` | `NotRecovered` | a recovery runs |
| `reach-one` | `NotOneHeld` | the recovery keeps an acknowledged write that only one of two answering copies held |
| `reach-differ` | `NotDiffer` | the longest log and the page's reading pick different logs |
| `reach-known` | `NotKnownDiffer` | the known order and the page's reading pick different logs (five voters) |
| `reach-new` | `NotNewWrite` | the recovered group commits a client's write |
| `reach-back` | `NotBack` | an old copy answers after the recovery (the fence has frames to drop) |
| `reach-unheld` | `NotUnheld` | the recovery runs while an acknowledged write is held by no answering copy (the listing's "past" is needed) |
| `reach-sight-one`, `reach-sight-two` | `NotSightOne`, `NotSightTwo` | the sight pair: one state of the answering copies, reached from a past where write 1 was acknowledged and from one where write 2 was |

## The reading

Written and committed before any mutant run (V5-62). It may get stricter after a run, never looser.

**The bounds.** One TLC worker, `-Xmx2g`, the voters a symmetry set. The property bounds run the known order, the fixed variant.

| cfg | The world | Why |
|---|---|---|
| `three` | 3 voters, 2 die; 2 writes, 1 lead lost | one copy answers: every order is the same (a check that the frame holds) |
| `four` | 4 voters, 2 die; 1 write, 1 lead lost | two copies answer, and they meet every majority of four (a mutant bound) |
| `four-cut` | `four`, with one cut | a copy cut off at the recovery comes back after it: the fence, and the listing's "past" when only one copy answers (a mutant bound) |
| `four-two` | `four`, with 2 writes | a tie of two logs of the same length |
| `five-small` | 5 voters, 3 die; no write, 2 leads lost | two copies answer and need not meet a majority; the known order and the page's reading part (a mutant bound: `five` is too big to run each mutant on) |
| `five` | `five-small`, with 1 write | the same with a write; every property but `NoAckLost` (see the sight pair) |

**The variants** run beside them, each with the answer it must give:

| cfg | Order, bound | Must end |
|---|---|---|
| `long-ack` | `long`, `four-two` | `NoAckLost` violated |
| `long-known` | `long`, `four` | `KnownKept` violated |
| `long-list` | `long`, `four-two` | the listing and the frame hold |
| `three-long` | `long`, `three` | `NoAckLost` and `KnownKept` hold |
| `raft-four` | `raft`, `four-two` | every property holds |
| `raft-five` | `raft`, `five` | the listing and the frame hold |
| `raft-five-ack` | `raft`, `five` | `NoAckLost` violated |
| `raft-five-known` | `raft`, `five` | `KnownKept` violated |
| `raft-small` | `raft`, `five-small` | `KnownKept` violated (so `five-small` reaches where the orders part) |
| `five-ack` | `known`, `five` | `NoAckLost` violated: no order keeps it on five voters |

`NoAckLost` is left out of `five` on purpose, before the runs: on five voters with three dead, the two answering copies need not meet the majority that committed a write, and the sight pair shows two pasts that leave the answering copies in the same state with a different write acknowledged in each. No order over what they hold can keep both. `five-ack` keeps the known order's trace.

**The sizes** were measured before this reading, on the property bounds only: `four` 8,426 states, `four-cut` 295,467, `four-two` 52,376, `five-small` 23,699, `five` 450,068 (5.5 minutes). A first world with a death a step and an election by any majority took over ten minutes on four voters; it was cut to one fall and one election a step before any of these runs *(measured)*.

**The scored model** is the known variant. The mutant tool runs it on `four`, `four-cut` and `five-small`, in that order.

**The tool's settings.** Cap: the tool's factor 10, per bound. Per-run limit: `--limit 1500`. One worker (`--workers 1`), `JAVA_MEM=-Xmx2g`. The bar: 85 % on the whole score, strict as the tool counts it (V5-62, DEV-03, DEV-10 (c) and (d)).

**The tool's twelve choices** are as [models/tools/README.md](../tools/README.md) "Choices where V5-62 says nothing" gives them, with no change here: (1) a site whose drop is ill-formed or unbounded is not a rule; (2) a drop that ends tlc-failed or timeout is unfinished, and the line starts `FAIL`; (3) Java's and TLC's own failures are tlc-failed; (4) a rule's flip or swap that is ill-formed, unbounded, timed out or tlc-failed stays in the denominator, not caught; (5) a rule's own drop is one of its mutants, and the bar is read on the whole; (6) a `later` tag is accepted only if its drop is equivalent on every bound; (7) a mutant runs on each bound until one catches it; (8) equivalence compares first states, states and steps, stuttering left out; (9) swaps only inside one update's ordered list; (10) every kind of property failure counts as caught, but a temporal one in a run that hit the cap is unbounded; (11) a tag covers the sites that start on its line, and text no site covers is a note; (12) the cap is per bound, with one worker.

**The sites** (`mutants.py sites`, before any run): 14 to drop (8 guards, 6 updates), 24 `env`, no `later`, no notes.

**Lines tagged `env`, and why.** In `Elect`: the candidate runs and is a voter of its config, no leader of its incarnation leads, Raft's majority of votes, and the new term, lead and empty entry (Raft's election). In `Copy`: the leader leads and runs, the follower is a live copy of its config, Raft's term check, the step changes something, and the follower's log, commit, term and lead (Raft's append). In `Recover`: "not yet run", "no majority left" (the operator's call), "some copy answers", "the kept copies answer", and its updates of the term, the lead, "it ran" and the ghosts. No line is tagged `later`: nothing here waits for another slice.

**What is not mutated, and why.** `Hear`, `NT`, `Ballot`, `Conflict`, `NewLog`, `NewCmt`, `Agree`, `Knows`, `Elig` and `T0` are definitions outside the region, each part of an env line or of a rule's own text. Raft's commit, check quorum and stale leader, the client's writes, the losses, the fall, the cuts and heals, and `Init` are outside the regions.

**Sites that may not be rules here, said before the run.**

- Line 168 (`recover.3` longest): it holds only for `Order = "long"`, so in the scored variant its drop is the model itself (equivalent).
- Line 127 (`line:fence-vote`): an old copy cannot win an old election after the fall, with or without the fence: the old config's live voters are no majority. Equivalent.
- Line 177 (`line:restart-commit`): without it the answering copies keep their old commits, which are a prefix of the restarted log under the known order; the new leader then commits the restarted log anyway. It may survive.
- Line 169 (`line:known-commit`) is caught only on `five-small`, and line 173 (`recover.1` past) only on `four-cut`: on two answering copies of four, the known order is Raft's and keeps every acknowledged write.

Each is listed after the run with its class.

## The runs

One TLC worker, `-Xmx2g`, the voters a symmetry set, on the 4-core cloud box shared with other work; times are wall-clock *(measured)*. `results/runs.txt` keeps the lines of `./run.sh big`, and `results/traces/` the trace of each run that fails.

| cfg | Result | States (distinct) | Depth | Time |
|---|---|---|---|---|
| `three` | every property holds *(checked)* | 10,157 | 15 | 5 s |
| `four` | every property holds *(checked)* | 8,426 | 17 | 6 s |
| `four-cut` | every property holds *(checked)* | 295,467 | 22 | 132 s |
| `four-two` | every property holds *(checked)* | 52,376 | 19 | 31 s |
| `five-small` | every property holds *(checked)* | 23,699 | 21 | 23 s |
| `five` | every property holds (`NoAckLost` left out) *(checked)* | 450,068 | 23 | 449 s |
| `five-ack` | `NoAckLost` fails, 13 states (F3) | 75,159 | 13 | 28 s |
| `long-ack` | `NoAckLost` fails, 11 states (F1) | 11,483 | 11 | 4 s |
| `long-known` | `KnownKept` fails, 9 states (F1) | 1,592 | 9 | 2 s |
| `long-list` | the listing and the frame hold *(checked)* | 52,326 | 19 | 27 s |
| `three-long` | `NoAckLost` and `KnownKept` hold *(checked)* | 10,157 | 15 | 3 s |
| `raft-four` | every property holds *(checked)* | 52,376 | 19 | 31 s |
| `raft-five` | the listing and the frame hold *(checked)* | 450,068 | 23 | 331 s |
| `raft-five-ack` | `NoAckLost` fails, 13 states (F2) | 75,159 | 13 | 22 s |
| `raft-five-known` | `KnownKept` fails, 13 states (F2) | 71,468 | 13 | 22 s |
| `raft-small` | `KnownKept` fails, 13 states | 10,461 | 13 | 6 s |

Every reach check is reached *(checked)*: `reach-recover` in 3 states, `reach-one` 8, `reach-differ` 7, `reach-new` 7, `reach-back` 5, `reach-unheld` 9, `reach-known` 13, `reach-sight-one` 13 and `reach-sight-two` 12; each in 64 s or less. `./run.sh big` took about 22 minutes.

## The mutants

`./run.sh mutants`, on `four`, `four-cut` and `five-small`, with the settings of the reading; about 11 minutes *(measured)*. `results/mutants/mutants.md` gives every site and mutant, `mutants.json` every run with its TLC line, and `results/mutants-last-lines.txt` the tool's last line:

`ok mutants RecoverTerms: rules 12, made 14, equivalent 0, frame-dead 0, caught 14 of 14 (100.0 %), bar 85 %; flips and swaps 2 of 2 (100.0 %)`

- **The ablation.** 14 sites: 12 rules, each drop caught. On `four`: `recover.3` one-of-them (`OneHistory`), `recover.2` (`NoDropAnswering`), last-term (`RaftKept`), then-length (`NoAckLost`), `recover.1` (`ListHeld`), config (`NoStuck`), restart, `meta-directory.2` and `line:restart-commit` (`Applied`). On `four-cut`: `line:fence-append` (`Applied`) and `recover.1` past (`ListCovers`). On `five-small`: `line:known-commit` (`KnownKept`). The 2 that are not rules, both equivalent, are 2 the reading named: line 168 (the longest, off in this variant) and line 127 (`line:fence-vote`).
- **The flips.** Two, both caught by `NoStuck` on `four`: last-term's and then-length's `<=` to `<` leave no log to pick, so the command never runs.
- **The frame was wrong on one line, and this says so (the score stands).** The reading said line 177 (`line:restart-commit`) may survive. Its drop was caught, but by the world's half of the line: the same update also forgets the dead copies' commits, and its drop leaves a dead copy with an empty log and a commit above it, which `Applied` refuses. The design's half alone, the answering copies keeping their old commits, was run by hand beside the score on the three mutant bounds and every property held (8,620, 298,595 and 23,819 states, against 8,426, 295,467 and 23,699) *(checked)*: the new leader commits the restarted log anyway. So the restart's own commit is not needed for safety. The rule is not loosened here; a later model should keep the forgetting on a line of its own.
- **Notes.** The tool printed no notes. Every line it printed is in `mutants.md`.

## What the model found

**F1. The words as written lose an acknowledged write** (HEAL 2.15, `recover.3`: "from the longest log any of them holds"). `long-ack`, four voters: v1 leads term 1 and appends write 1, which only it holds; it loses its lead; v2 wins term 2 with v3 and v4, appends write 2, copies it to both and commits it, so write 2 is acknowledged; v2 and v3 die. v1 holds `[term 1, write 1]` and v4 `[term 2, write 2]`: two logs of length 2. "The longest" may pick v1's, and write 2 is lost. A longer stale tail does the same with more writes. `long-known`: the same shape with no write drops the committed empty entry v2 knew of. The listing still names the lost write (`long-list`), so the operator is told, but the loss is avoidable.

**F2. The page's reading is not enough on five voters** (HEAL 2.15, "One point the model could not show"; 7.2 item 10; 7.3 item 2; `recover.3`). `raft-five-ack`, Raft's Figure 8 shape: v1 leads term 1 and puts write 1 on v2; v3 wins term 2 with an empty log of its own and loses its lead; v1 wins term 3, copies its log to v4 and v5 and commits, so write 1 is acknowledged; v1, v4 and v5 die. v2 holds `[term 1, write 1]` and v3 `[term 2]`. Raft's order picks v3's log, the higher last term, and write 1 is lost though v2 holds it. `raft-five-known` is the same shape, where a heartbeat has told v2 that its entry is committed: Raft's order still drops it. There the entry is a leader's empty entry; with a write in it, the write goes the same way *(reasoned)*. Raft's own rule is safe only because a leader needs a majority's votes, and a majority meets every commit; the copies that answer a recovery are no majority, so they meet every commit only when the group is even and half of it answers (two of four).

**F3. No order is safe when the answering copies miss a majority** (HEAL 2.15, `recover.3` and `recover.1`). The sight pair: in one past (`reach-sight-one`) write 1 is acknowledged and write 2 is not; in the other (`reach-sight-two`) write 2 is acknowledged and write 1 is not; both end with the two answering copies holding `[term 1, write 1]` and `[term 2, write 2]`, both at term 3, neither knowing any commit. The command sees the same thing in both, and the two logs conflict, so it loses an acknowledged write in one of them. On five voters with three dead this is always the case: two copies never meet every majority of three. What can be kept is what the answering copies know is committed, and the rest must be listed.

**F4. The fix: the known order, and a listing with a bound** (`recover.3`, `recover.1`). Pick, among the answering copies' logs that hold every entry any of them knows is committed, the one whose last entry has the highest term, and of those the longest. It keeps every entry an answering copy knows is committed (`KnownKept`), every committed entry Raft's order would keep (`RaftKept`), and it is Raft's order where the answering copies meet every majority (`NotKnownDiffer` holds on four voters). By log matching, a log holds the known prefix if its entry at the highest known commit has the same term as the copy that knows it *(reasoned)*. The listing names every write an answering copy holds that the picked log lacks, and says that any write acknowledged past the highest known commit may be lost (`ListCovers`, `ListHeld`, `ListExact`); the second part is needed whenever no answering copy holds a committed write (`reach-unheld`).

**The words this page would use** (a design page change, not made here):

- `recover.3`: "The recover command restarts the group on the copies that answer, as a new config, from one of their logs: of the logs that hold every entry any of them knows is committed, the one whose last entry has the highest term, and of those the longest."
- `recover.1`: "The operator's recover command, for a group that has lost its majority, lists the writes that may be lost before it changes anything: each write a copy that answers holds that the log it restarts from lacks, and any write acknowledged past the highest commit a copy that answers knows."
- HEAL 2.15, in place of "One point the model could not show": "**Which log** (models/heal-recover-terms) *(checked)*: the longest log can be the staler one, and Raft's own order, the last entry's term and then the length, is safe only while the copies that answer meet every majority of the old config (half of an even group). On five voters with three dead no order keeps every acknowledged write: two pasts leave the answering copies the same with a different write acknowledged in each. So the command restarts from the highest last term, then the longest, among the logs that hold every entry an answering copy knows is committed, and its listing says that any write acknowledged past that commit may be lost."

**For G14's code and 7.2 item 12.** The listing's ask of each copy must return more than its log end: its commit index, its last entry's index and term, the term of its entry at any index the command names (the highest known commit), and the writes it holds past the point where it parts from the picked log, so the listing can name them. A copy's term runs (the first index of each term) are enough for the order and the check, and are short. The config a recovery forces (`ASK` kind 4) must also bring each kept copy to the picked log: drop its entries past the point where it agrees, take the rest from the copy that holds it, then the recover record; the model does this in one step. The recover record need not be committed by the command itself: the new leader commits it (The mutants). The fence and the new group's terms (2.15, "Old and new copies never mix messages") held: the terms start at the highest an answering copy holds, not above, and every property holds with a copy that comes back (`four-cut`, `reach-back`). Nothing else in 2.15 or item 12 changes. 7.3 item 2 should ask the owner for these words and for what the listing tells users on five voters: that acknowledged writes past a point may be lost and cannot be named.

## What it leaves out

- Groups above five voters, and more than two writes: the argument for F2 to F4 does not depend on the size *(reasoned)*.
- Learners, config changes, snapshots and the trim. With a snapshot, the term at the highest known commit may sit in a copy's snapshot; the check then reads the snapshot's last term *(reasoned)*.
- Pre-vote, the leader transfer, a message cut short or lost (each is a whole send earlier and a heartbeat later), and a client that sends a write again.
- A second recovery, and the old copies' recovery window, which model 9 covers.
- The listing's and the forced config's messages: the restart is one step on every answering copy here; G14 draws the bytes and the order of the steps.

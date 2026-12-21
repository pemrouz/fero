# A bad batch, and repair from a peer

The model [spec/HEAL.md](../../spec/HEAL.md) 5.2 item 7 owes: `par` on batches (LAYERS 1.6 on the `design` branch), with a damaged header, a voter change during a repair, one journal a process, and `REPAIR` and `REPAIRED` lost, late or doubled. The design is HEAL 2.12: `disk-incarnation.1` and `par-repair.1` to `.6`. No product code. One TLA+ spec, [Repair.tla](Repair.tla), one `.cfg` a bound, [run.sh](run.sh), results in `results/`.

Each claim is marked: *(checked)* by TLC on every reachable state of the stated bound, *(measured)* a count or a time from a run here, *(reasoned)* argued and not run.

## The question

A copy keeps its group's log in the one journal of its process. Each entry is a row: a **head** (the group, the index and the term, under the head's own checksum) and, for a client's write, the **batch** under the batch's own checksum (SHAPES 5.3, 6.3). Bytes on a disk can go bad after they were flushed. Boot reads every row again (SHELL 2.5): a bad row at the very end is cut as a torn end (`journal.5`); a row that cannot be read, with whole rows after it, taints the group and the process stops (`journal.16`).

HEAL 2.12 adds repair. A copy that reads a batch whose checksum fails below the tail marks it bad, in the group's `bad` file, flushed (`disk-incarnation.1`). A copy with a bad batch grants no vote and does not stand (`par-repair.1`, `.2`). It repairs the batch only from a peer whose commit covers it and whose own copy is good (`.3`, `.4`), checks the batch's checksum before it keeps it, whether the answer comes once, late or twice (`.5`), and clears the mark only after the good batch is written and flushed (`.6`). The messages are `REPAIR` (the bad batch's offset) and `REPAIRED` (the batch) (SHAPES 7.4).

So: is a committed batch ever lost or changed? Does every copy that applies an index apply the same batch? Does a bad copy ever vote or stand, or pass as good, a damaged head included? Is a repair kept only from a good peer and only after its checks, and is the mark kept across a crash before the flush? And with every machine up, does a group with one bad copy get back to good, through a voter change too? What happens when two copies of three hold the same batch bad?

## In short

*To be written with the runs.*

## The world

Three voters, 1 to 3; with a voter change, machine 4 is a spare. One group. Machine 1 leads at term 1, and every log starts with Raft's empty entry of term 1, committed. The client has one batch (`Vals = {1}`).

- **Raft, cut down** *(reasoned)*. A group with no leader elects in one step: a voter stands and a majority of the voters, up, vote for it at a new term, each holding no more than it (Raft's up-to-date rule); every voter that is up takes the new term, whether it votes or not, and writes it in a row; the winner appends Raft's empty entry (a row with no batch). The leader sends a follower what it lacks in one step: the follower keeps the entries that match by term and takes the rest, and takes the leader's commit up to what was sent. The leader commits an index of its own term once a majority of the voters hold that entry. A leader that hears no majority steps down (check quorum). A leader sends only up to its first batch it cannot read: a batch with bad bytes does not pass the follower's checksum.
- **One journal a process.** A copy's log is its rows. A row may go bad on disk: its batch (`body`) or its head (`head`). The world's `Rot` does it to a row of a machine in `DmgOn`, at most `MaxDmg` rows in all; with `SameRow`, two copies may go bad at the same index. `after[i]` says a row follows the copy's last entry row: a later entry, a commit or term row, or another group's row (`Other`, one journal a process). So a bad last entry row with nothing after it is the journal's end.
- **Boot** (`Restart`) is slice 1's: a bad row at the end is cut as a torn end (`journal.5`); a bad head with a row after it taints, and the process stops for good (`Stop`, `journal.16`). It marks each bad batch below the tail and the marks in the `bad` file (`disk-incarnation.1`).
- **A read-back** (`ReadBack`, when `RB`) finds a bad batch while the copy runs and marks it, in the `bad` file too. When one comes is the world's.
- **Messages.** A `REPAIR` names the index (and, below, the term). A `REPAIRED` carries the batch as the peer's disk holds it. A message stays in the network until it is lost or the copy drops it, so it may come late or twice; `Lose` loses one (`MaxLose`), `Garble` damages a `REPAIRED` on the way (`MaxGarble`), and the whole one may still come too.
- **A repair**: `Ask` (a copy sends `REPAIR` for a batch it holds marked to all the group's other copies at once, voters and learner, and again once none of those is on its way), `Answer` (a peer answers when it can, so an ask may wait there; the `REPAIRED` carries the batch as the peer's disk holds it, so a peer whose disk went bad there, unread, sends bad bytes), `Keep` (the copy checks and writes the batch; io flushes it later, `Flush`), `Drop` (a `REPAIRED` it will not keep), `Clear` (the mark goes). The flushed batch is a new row after the copy's last row (one journal a process); boot reads it in place of the bad one *(reasoned: where it lands is the page's to say, finding F6)*.
- **Healing** (2.5), when `Spare` is set: a voter that is down is replaced by the spare, one change at a time, by the leader: the spare is added as a learner; it is promoted once it holds the leader's commit (`learners.3`); the voter it replaces is removed. A promotion or a removal is a Raft entry (an empty entry here): the leader starts one only when all it holds is committed in its own term, so the last change is done.
- **The world's steps** (`World`, never fair): a crash (`CrashSet`, `MaxCrash`: what memory held goes, the disk stays) and the restart of a machine in `Back` (one outside it never comes back), a row going bad, another group's row, a read-back, a message lost or damaged.

**The fixes** (`Fix`). The design as HEAL 2.12 writes it has none. Four changes can be turned on, one a finding:

- **`end`** (F1): boot still cuts a bad end, but marks the copy unsure (a flushed mark, like the `bad` file's). An unsure copy grants no vote and does not stand until a leader's append gives it the leader's whole log.
- **`term`** (F2): a copy keeps a `REPAIRED` only if the batch's term is the term its row's head names.
- **`step`** (F3): a leader that holds a bad mark steps down.
- **`known`** (F4): a `REPAIR` names the index and the term the row's head holds, and a peer answers when its commit covers the index, or when its own entry there has that term.

## The rules

Each rule line in the spec ends `\* @rule <id>` with the ledger's id, or `line:<name>` for a line that is part of how a rule is carried out and has no id of its own.

| Action | What it does | Ids |
|---|---|---|
| `Restart` | boot marks each bad batch below the tail, with the `bad` file's marks, and writes the file again; with `end`, a bad end it cut marks the copy unsure | `disk-incarnation.1` (mark, `bad-file`), `line:end-mark` |
| `ReadBack` | a read-back marks a bad batch, in the `bad` file too | `disk-incarnation.1` (`read-back`, `read-back-file`) |
| `Resign` | with `step`: a leader with a bad mark steps down | `line:step-down` |
| `Elect` | a copy with a bad batch does not stand and grants no vote; with `end`, nor does an unsure copy | `par-repair.2`, `par-repair.1`, `line:end-nostand`, `line:end-novote` |
| `Send` | an append that replaces an entry takes its mark with it; with `end`, an append that gives the copy the leader's whole log clears its unsure mark | `line:cut-clears` (and `file`), `line:end-clears` |
| `Ask` | a copy asks for a batch it holds marked | `line:ask` |
| `Answer` | a peer answers only for a batch its commit covers (with `known`, or whose term it holds there), and only when its own copy is not marked | `par-repair.3`, `par-repair.4`, `line:answer` |
| `Keep` | the copy keeps only an answer for a batch it holds marked, whose checksum passes (with `term`, whose term is its row's), and writes it | `line:wants`, `par-repair.5` (and `write`, `kept`), `line:repaired-term` |
| `Clear` | the mark clears only once a good batch was kept and its write is flushed; the `bad` file is written again | `par-repair.6` (`kept`, `flushed`, the mark, `bad-file`) |

Outside the region: Raft's commit, the client's write, check quorum, io's flush, the drop of an answer the copy will not keep, healing, boot's taint, the world and `Init`.

## The properties

Safety, on every reachable state:

- `NoLostCommit`: every commit extends the ones before it (a ghost log of committed entries).
- `LeaderHasAll`: a leader's log holds every committed entry, index and term and batch.
- `ApplySame`: every copy that applies an index applies the committed batch there. A copy applies what it reads at each index its commit covers and does not hold marked; that must read good and be the committed entry. So a bad copy that passes as good, a damaged head's included, fails here.
- `LogMatch`: Raft's log matching on the logs the disks hold: two entries with the same index and term are the same, and so is everything before them.

Liveness, as a safety check on the states where nothing more can happen:

- `NoStuck`: at rest (no calm step can run) with every machine up but those stopped for good and those that never come back, unless a committed batch has no good copy on a machine alive (`Lost`) or the group is at the edge (`Blocked`, below): the group has a leader among its voters; the client's batch is committed; no copy of the group holds a bad mark or an unsure mark; and, with a spare, every voter is up. Messages are delivered while they last, so at rest every message still in the network is one no step takes.

The edge, `Blocked`: the voters alive (not stopped for good, and up or coming back) with no mark are too few for a majority, and a voter holds a batch marked that no copy alive holds good, committed or not. `Edge` is that state at rest, every machine up and no leader. No repair can come then, since repair needs a good copy; what the design does there is the question of the edge (finding F5).

### Reach checks

Each says a goal is never reached; TLC must find it violated (the ghost `ways`, kept only with `Track`).

| Check | The goal |
|---|---|
| `reach-repair` (`NotRepaired`) | a repair completes: the mark clears after the good batch is flushed |
| `reach-across` (`NotAcross`) | a repair across a voter change: the kept batch came from a learner or a removed voter, or while healing replaced a voter |
| `reach-outside` (`NotOutside`) | a repair from a learner, or from a voter healing removed |
| `reach-checksum` (`NotChecksum`) | a `REPAIRED` damaged on the way is refused by its checksum |
| `reach-ignored` (`NotIgnored`) | a late or doubled `REPAIRED` is ignored |
| `reach-crashkept` (`NotCrashKept`) | a crash between a repair's write and its flush keeps the mark |
| `reach-taint` (`NotTaint`) | a bad head with a row after it stops the copy |
| `reach-cut` (`NotCut`) | boot cuts a bad end |
| `reach-edge` (`NotEdge`) | the edge is reached |

## The reading

Written and committed before any mutant run (V5-62). It may get stricter after a run, never looser.

**The bounds.** Every property bound runs the fixed variant, `Fix = {"end", "term", "step", "known"}`. One TLC worker, `-Xmx2g`. The size of each was measured before this reading (below, "The runs").

| cfg | The world | Why |
|---|---|---|
| `calm` | three voters; one batch goes bad on any copy, found by a read-back or at boot; one crash; no message lost | the plain repair, the leader's own bad batch, a crash between the write and the flush (a mutant bound) |
| `small` | a batch on machine 1 or 2 goes bad and only boot reads it; 1 and 2 may crash, twice in all; other groups' rows | boot's paths: the bad end (F1), a batch below the tail, a repair of another term (F2) (a mutant bound) |
| `wire` | a batch on machine 1 or 2 goes bad, found by a read-back; no crash; one message lost and one `REPAIRED` damaged | `REPAIR` and `REPAIRED` lost, late, doubled and damaged (a mutant bound) |
| `voter` | four machines: machine 1, the first leader, may crash and never come back, and healing may add machine 4 in its place; a batch on 2 goes bad | a voter change during a repair: the answering peer removed, a learner that holds the batch |
| `edge` | two batches go bad, the second the same batch on another copy, on machines 1 and 2; no crash | the edge: two copies of three hold the same batch bad |
| `boot` | `small` with bad heads too | a damaged head: the taint, and a bad end's head |
| `loss` | `calm` with one message lost and one damaged | everything on the wire with a crash |

**The variants** run beside them, each with the answer it must give: `asis` (no fix, on `boot`'s world: violated), `no-end` (every fix but `end`, same world: violated), `no-term` (every fix but `term`, same world: violated), `no-step` (every fix but `step`, on `calm`'s world: violated), `no-known` (every fix but `known`, on `edge`'s world: violated). The reach checks are in the table above.

**The frame was changed five times before this reading, each by a run** *(measured)*:

1. The first voter bound let healing change the config in one step, with no Raft entry. It lost a committed batch in 14 states: the leader promoted a learner that held only what the leader's stale commit covered, and removed the one other good copy. Raft forbids that: a change is an entry, and the leader starts one only when the last is committed in its own term. The model's healing now does the same.
2. The first edge run failed `NoStuck` in 12 states: a batch two copies of three held, never committed, went bad on both, and no copy held it good. `NoStuck` had set aside only a committed batch with no good copy. This is the edge itself, in a form the frame had not named, so the frame names it: `Blocked`, a batch no copy holds good, committed or not, held marked by voters too many for a majority without them. The trace is kept, `results/traces/edge-first.txt`, and finding F5 says what the design lacks there.
3. A bound on the messages in flight (a TLC state constraint) made the edge bound small, but `no-known` then passed: the stuck state needs more messages in flight than the bound let in, so TLC never reached it. The bound was dropped. Instead a copy asks all the group's other copies in one step, which cuts the interleavings of single asks.
4. The voter bound with damage on any of the first three machines and a crash of any did not end in 10 minutes (2 million states, its queue still growing). It was cut to damage on machine 2 and a crash of machine 1, and still grew past 900,000 states in 8 minutes. In the election only the voters that voted took the new term, so each set of voters made a state of its own. Raft moves every voter that hears the ask to its term, whether it votes or not, and the model has no cut links, so every voter that is up now takes it. The bound still grew past 2.4 million states in 17 minutes, its queue growing, so machine 1, once it crashes, now never comes back (`Back`): healing must replace it, which is the voter change this bound is for. It then ends in under 3 minutes.
5. The voter bound with machine 1 never coming back (`Back = {}`) failed `NoStuck` in 7 states: 1 sends a batch to 2 and is lost for good; 2's copy goes bad. The only good copy is on a machine that never comes back, 3 does not hold the batch, and 2 may not vote, so no leader can be elected and healing cannot start. That is the edge again, reached through a voter change: a good copy on a machine that never comes back is no good copy. So the edge counts only machines alive, and so does `Lost`. The trace is kept, `results/traces/voter-first.txt` (F5).

**The scored model** is the fixed variant. The mutant tool runs it on `calm`, `small` and `wire`, in that order. They run `Spec`, with no fairness; `NoStuck` catches a step that is stuck at rest.

**The tool's settings.** Cap: the tool's factor 10, per bound. Per-run limit: `--limit 600`. One worker (`--workers 1`), `JAVA_MEM=-Xmx2g`. The bar: 85 % on the whole score, strict as the tool counts it (V5-62, DEV-03, DEV-10 (c) and (d)).

**The tool's twelve choices** are as [models/tools/README.md](../tools/README.md) "Choices where V5-62 says nothing" gives them, with no change here: (1) a site whose drop is ill-formed or unbounded is not a rule; (2) a drop that ends tlc-failed or timeout is unfinished, and the line starts `FAIL`; (3) Java's and TLC's own failures are tlc-failed; (4) a rule's flip or swap that is ill-formed, unbounded, timed out or tlc-failed stays in the denominator, not caught; (5) a rule's own drop is one of its mutants, and the bar is read on the whole; (6) a `later` tag is accepted only if its drop is equivalent on every bound; (7) a mutant runs on each bound until one catches it; (8) equivalence compares first states, states and steps, stuttering left out; (9) swaps only inside one update's ordered list; (10) every kind of property failure counts as caught, but a temporal one in a run that hit the cap is unbounded; (11) a tag covers the sites that start on its line, and text no site covers is a note; (12) the cap is per bound, with one worker.

**The sites** (`mutants.py sites`, before any run): 28 to drop (13 guards, 15 updates), 60 `env`, no `later`, no notes.

**Lines tagged `env`, and why.** Boot's read in `Restart` is slice 1's (who may restart, the cut, the taint, what memory reads back), so its guards and those updates are the frame; the rules are the marks. `ReadBack`'s guards and its memory update: when a read-back comes is the world's. `Resign`'s "the fix is on" and "it leads". Raft's guards and updates in `Elect` and `Send`, and `Send`'s updates of the disk and the repair's state for an entry the append replaces (the rules there are the marks). `Ask`'s "the copy runs" and "no ask of this batch is on its way" (when a copy asks again is traffic). `Answer`'s "the message is a `REPAIR` to p", "p runs", "p holds the index". `Keep`'s "the message is a `REPAIRED` to f", "f runs", its memory update (memory holds what was kept) and its ghost. `Clear`'s "f runs", "k is marked", its `done` update and its ghost. No line is tagged `later`: nothing here waits for another slice.

**What is not mutated, and why.** `Read`, `Serve`, `EndBad`, `Kept`, `Taints`, `Below`, `BootMarks`, `Upto`, `Sent`, `NewLog`, `NewCmt`, `TermAt`, `Req` and `Rep` are definitions outside the region, each part of an env line or of a rule's own text. Raft's commit, the client's write, check quorum, io's flush, the drop of an answer, healing, the taint's stop, the world and `Init` are outside the regions.

**Sites that may not be rules here, said before the run.** 13 of the 28:

- The four writes of the `bad` file (`s12` boot's, `s21` the read-back's, `s56` the cut's, `s86` the clear's) and `s84`, `.6`'s "flushed": boot reads every batch again (SHELL 2.5), so a mark lost in a crash comes back from the bytes, and so does one cleared before its flush. The `bad` file would matter for bytes boot does not read again (group segments, not here).
- `s77`, `.5`'s write: without it the bad bytes stay on disk while memory holds the good batch; a crash or a read-back brings the mark back.
- `s33` (`.2`) and `s35` (`.1`): the row's head keeps the index and the term, so a copy's vote and its standing are sound with a bad batch; with `step`, a marked leader steps down at once. Only the unsure end (F1) needs a copy kept out of votes. They serve liveness, which `NoStuck` sees only at rest.
- `s67` (`.3`): with `term` and `known`, the term check makes any answer safe.
- `s68` (`.4`): a marked peer's bad bytes fail the checksum (`.5`).
- `s59`, `Ask`'s guard: an ask for a batch not marked only adds traffic.
- `s74`, `line:wants`: with `term`, an answer kept for a batch not marked writes the same entry again.
- `s55`, `line:cut-clears`: a mark left on an entry the leader's append replaced is repaired again from the new entry's holders (with `known`).

The other 15 should be caught: the marks at boot and at a read-back (`s11`, `s20`, by `ApplySame`), the unsure end (`s13`, `s34`, `s36`, `s57`, on `small`), the step-down (`s24`, `s25`, by `NoStuck` on `calm`), the ask and the answer (`s61`, `s69`, by `NoStuck`), the checksum (`s75`, on `wire`, by a damaged `REPAIRED`), the term check (`s76`, F2's path, on `small`), and the clear's three (`s78`, `s83`, `s85`). No flip or swap is made unless its site is a rule: the two comparisons are in `s12` and `s67`.

Each is listed after the run with its class.

## The runs

*To be written with the runs.*

## The mutants

*To be written with the mutant run.*

## What the model found

**F1. A batch a flush covered, at the very end of the journal, that goes bad later, is cut as a torn end, and the copy then votes with a shorter log: a committed batch is lost** *(checked: `asis` and `no-end`, `LeaderHasAll` fails in 9 states)*. Machine 1 writes a batch and sends it to 2; 1 and 2 hold it, a majority, so 1 commits it and the client is told. 1 and 2 crash. On 2's disk the batch's row, its last, goes bad; no row follows it. 2's boot cuts it as a torn end (`journal.5`), so 2 comes back without it, with no mark. 2 and 3 elect 2, and the committed batch is gone.

`journal.5`'s reason is that "no fsync covered it and nobody was told it committed". That is true of a row torn by a crash, but not of a row a flush covered that went bad later, and boot cannot tell the two apart. HEAL 2.12 marks a bad batch only "below the tail" (`disk-incarnation.1`), so `par-repair.1` and `.2` never apply to it. This is the design branch's E-37 (`cut1-obs`) on fero's rows. A bad head at the end is cut the same way.

*Suggestion* (a spec change, not made here): boot still cuts a bad end, but marks the copy **unsure**, flushed (as the `bad` file is); an unsure copy grants no vote and does not stand until a leader's append has given it the leader's whole log (`Fix` `end`). HEAL 2.12 and `disk-incarnation.1` would say "a bad batch below the tail, or a bad row at the end"; SHELL 2.5's "torn end" paragraph would say why the cut is not enough.

**F2. The checksum does not tie the batch to the row: a `REPAIRED` of another term passes, and the copy's log mixes two histories** *(checked: `no-term`, `LogMatch` fails in 17 states)*. Machine 2 holds at index 3 a batch of term 2 that was never committed, with a row after it. Machine 1, leader at term 3, commits its own entry at index 3. 2's batch goes bad; its boot marks it. 2 asks; 1's commit covers index 3 and its copy is good (`par-repair.3`, `.4`), so it answers with its entry of term 3, which is Raft's empty entry, with no batch at all. Its checksum passes (`.5`), and 2 keeps it: 2 now holds 1's index 3 after its own index 2 of term 2, so two logs hold the same entry at index 3 and differ before it.

*Suggestion*: a copy keeps a `REPAIRED` only if the batch's term is the term its row's head names (`Fix` `term`; `par-repair.5`). And SHAPES 7.4's `REPAIR` names "offset `u64` of the bad batch", the batch's own record offset (SHAPES 5.3), which the copy would read from the bad bytes. It should name the index and the term from the row's head, and `REPAIRED` should name them too.

**F3. A leader that marks its own batch goes on leading, and the group is stuck** *(checked: `no-step`, `NoStuck` fails in 5 states)*. Machine 1, the leader, writes a batch; it goes bad before 1 sends it, and a read-back marks it. 1 cannot send it, since its bytes are bad; no peer holds it, and no commit covers it, so no repair can come. 1 goes on leading, and nothing after the batch can ever commit. HEAL 2.12 says a copy with a bad batch "does not stand" (`par-repair.2`) but says nothing of a copy that already leads.

*Suggestion*: a leader that holds a bad mark steps down (`Fix` `step`). Another copy is elected; a batch it never held was never committed, and the client sends it again.

**F4. "Commit covers it" refuses the one good copy, and the group cannot elect** *(checked: `no-known`, `NoStuck` fails in 11 states)*. Machine 1 writes a batch and sends it to 2 and 3. It goes bad on 1 and on 2, before any commit is known; 1 steps down (F3's fix). Machine 3 holds the batch good, but its commit does not cover it, so `par-repair.3` forbids it to answer. 1 and 2 may not vote (`.1`), so no majority can form: the group cannot elect, for good, though a good copy is there. The same holds when 1 had committed the batch and 3 had not yet heard *(reasoned)*.

*Suggestion*: `REPAIR` names the index and the term from the row's head, and a peer answers when its commit covers the index or when its own entry there has that term (`Fix` `known`; `par-repair.3`). With F2's check, Raft's log matching makes such an entry the same batch, so the answer is safe; every property holds with it on every bound *(checked)*. `.3`'s reason, "so the peer knows the batch committed", is not needed once the term is checked.

**F5. The edge: no good copy anywhere, and HEAL 2.12 does not say what then** *(checked: `reach-edge`, 10 states; the first edge run's trace, `results/traces/edge-first.txt`, 12 states)*. With every fix on, the group still cannot elect when voters too many for a majority hold the same batch marked and no copy holds it good: two copies of three hold the batch bad, and the third does not hold it. It is safe: no marked copy votes or stands, so no leader can lose a committed batch, and nothing commits after it (`edge`, every property holds). But the page does not say what happens next. Healing (2.5) needs a leader. The recover command (2.15) refuses while a voter it would drop still answers (`recover.2`), and restarts from the longest log a copy holds (`recover.3`), which holds the bad batch.

*Suggestion*: HEAL 2.12 names the edge. Health names the batch and the copies that hold it bad. Whether the group waits for the operator, or the recover command takes the batch as lost (listed first, `recover.1`) and restarts from the copies cut before it, is the owner's call, since it may lose a write a user was told was done.

**F6. Where a repaired batch lands in the journal is not said** *(reasoned)*. With one journal a process, a repaired batch is a new row at the journal's end, not a write in place (`dir-lease.18`: files are never cut). Boot then meets two rows for one index: the bad one and, later, the good one. Boot's check that each group's log chains through its cut rows (`journal.8`) would read a row at an old index after later rows as a log going back, and a bad row in an older segment with rows after it taints the group (`journal.16`) before any mark is read. *Suggestion*: a repair row is a row kind of its own that names the index and the term it replaces; boot takes it in place of the bad row, and the chain check reads through it. The model takes the repaired batch in place (`Flush`).

## What it leaves out

- **Rows other than entries at the end.** A term or vote row a flush covered that goes bad at the end is cut the same way, and a copy could then vote twice in one term *(reasoned, not modelled)*. F1's unsure mark covers it if any bad row at the end makes the copy unsure.
- **Group segments and snapshots.** The model reads every batch from the journal. For bytes boot does not read again, the `bad` file is what keeps a mark across a crash; here it adds nothing (the mutants, above).
- **One group, one client batch, one or two bad rows.** A second group's rows are only rows after the end (`Other`). Raft is cut down: one leader at a time, one-step elections and appends, no cut links, no leases.
- **A tainted copy.** A bad head with rows after it stops the copy for good (`Stop`); healing replaces it when there is a spare. Making a tainted copy heal like a wiped one is the owner's point (HEAL 7.3 item 10).
- **Liveness under fairness.** `NoStuck` is checked at rest only; a loop that never comes to rest (a copy that stands, wins and steps down again) is not caught.

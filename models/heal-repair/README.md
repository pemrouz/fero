# A bad batch, and repair from a peer

The model [spec/HEAL.md](../../spec/HEAL.md) 5.2 item 7 owes: `par` on batches (LAYERS 1.6 on the `design` branch), with a damaged header, a voter change during a repair, one journal a process, and `REPAIR` and `REPAIRED` lost, late or doubled. The design is HEAL 2.12: `disk-incarnation.1` and `par-repair.1` to `.6`. No product code. One TLA+ spec, [Repair.tla](Repair.tla), one `.cfg` a bound, [run.sh](run.sh), results in `results/`.

`results/` keeps a line for each run and a row for each mutant. The other files this page names there (traces, each run's JSON, the tools' last lines, earlier readings) are in git: `git show f266ec3c:models/heal-repair/results/`.

The model has two readings, each written before its runs. The first found F1 to F6, and HEAL 2.12 took their changes as its items 1 to 5 and "The edge". The second reading bounds terms and messages so every mutant ends, checks that a bad mark clears, and adds a power cut of the whole box (HEAL 7.2 item 13); it found F7.

Each claim is marked: *(checked)* by TLC on every reachable state of the stated bound, *(measured)* a count or a time from a run here, *(reasoned)* argued and not run.

## The question

A copy keeps its group's log in the one journal of its process. Each entry is a row: a **head** (the group, the index and the term, under the head's own checksum) and, for a client's write, the **batch** under the batch's own checksum (SHAPES 5.3, 6.3). Bytes on a disk can go bad after they were flushed. Boot reads every row again (SHELL 2.5): a bad row at the very end is cut as a torn end (`journal.5`); a row that cannot be read, with whole rows after it, taints the group and the process stops (`journal.16`).

HEAL 2.12 adds repair. A copy that reads a batch whose checksum fails below the tail marks it bad, in the group's `bad` file, flushed (`disk-incarnation.1`). A copy with a bad batch grants no vote and does not stand (`par-repair.1`, `.2`). It repairs the batch only from a peer whose commit covers it and whose own copy is good (`.3`, `.4`), checks the batch's checksum before it keeps it, whether the answer comes once, late or twice (`.5`), and clears the mark only after the good batch is written and flushed (`.6`). The messages are `REPAIR` (the bad batch's offset) and `REPAIRED` (the batch) (SHAPES 7.4).

So: is a committed batch ever lost or changed? Does every copy that applies an index apply the same batch? Does a bad copy ever vote or stand, or pass as good, a damaged head included? Is a repair kept only from a good peer and only after its checks, and is the mark kept across a crash before the flush? And with every machine up, does a group with one bad copy get back to good, through a voter change too? What happens when two copies of three hold the same batch bad?

The second reading asks three more things. Does every mutant's run end, so the mutant score is whole? Does a bad mark always clear once a good copy is within reach? And when a power cut stops every copy of a group at once and tears the end of each journal, does the group elect again, with HEAL 2.12 item 1's unsure mark as written?

## In short

**F7, new: a power cut of the whole box can leave a group that lost nothing unable to elect, for good** (HEAL 2.12 item 1, 7.2 item 13; `power`, `NoStuck` fails in 9 states *(checked)*). The leader writes a batch and sends it to a second copy; neither has flushed it; the power goes. Both come back with that row torn at the end of the journal. Boot cuts it and, by item 1, marks each copy unsure, since it cannot tell a torn row from a flushed row gone bad. Two of three copies may not vote, and only a leader could clear them. Safety holds (`power-safe`). Of the three fixes tried, only a **flushed-length mark** holds, on both power worlds *(checked)*: it tells a row no flush covered (cut, and sure) from a flushed row gone bad (unsure). It costs one more write and flush on the ack's path each round, or the ack held one round. `head` (vote by the rows' heads) and `swap` (unsure copies swap cut points) each still get stuck. Which to take is the owner's.

**The bounds hold the design as it was.** Every bound gives the same states as before, generated and distinct, with the new term and message bounds in place, so neither bound ever stops a step of the design *(checked)*. **`RepairEnds` holds** on `calm` and `wire` under fairness: no fair run waits on a repair for ever while a good copy is within reach *(checked)*.

**The mutant score is whole.** The tool's line is `ok`: of the 28 lines it may drop, 21 are rules and each drop is caught (21 of 21, bar 85 %), 6 survived and 1 is equivalent, and every drop ended within the limit ("The mutants"). In the first run five drops did not end and the line was `FAIL`. Five catches lean on the new world bounds or on when the model asks again; the lines that are not rules are, as before, the `bad` file's writes, `par-repair.1`, `.3`, `.4` and `line:wants`.

From the first reading, as HEAL 2.12 was first written, a committed batch could be lost, a copy's log could mix two histories, and a group with a good copy could be stuck for good. Six findings, F1 to F5 *(checked)* and F6 *(reasoned)*:

1. **F1: a bad end is cut, and a committed batch is lost** (`journal.5`, `disk-incarnation.1`, `par-repair.1`, `.2`). A batch a flush covered, at the journal's end, that goes bad later is cut at boot as a torn end; the copy votes with a shorter log and a leader without the batch is elected (`asis`, 9 states). This is E-37's `cut1-obs` on fero's rows.
2. **F2: the checksum does not tie the batch to the row** (`par-repair.5`, SHAPES 7.4). A `REPAIRED` of another term passes its checksum, and Raft's log matching breaks (`no-term`, 17 states).
3. **F3: a leader that marks its own batch goes on leading** (`par-repair.2`), and the group is stuck (`no-step`, 5 states).
4. **F4: "commit covers it" refuses the one good copy** (`par-repair.3`): two copies bad, the third good but not yet sure the batch committed, and no leader can ever be elected (`no-known`, 11 states).
5. **F5: the edge.** When no copy alive holds a batch good and the copies that hold it bad block every majority, the group cannot elect. That is safe, but HEAL 2.12 did not say what then; healing needs a leader, and the recover command does not fit. It is reached with two bad copies of three (`reach-edge`) and through a voter change: a voter lost for good and the one other copy bad (`results/traces/voter-first.txt`).
6. **F6: where a repaired batch lands in the one journal is not said**, and boot's chain check would trip on it *(reasoned)*.

Four changes close F1 to F4: **`end`** (a cut bad end marks the copy unsure: no vote, no stand, until a leader's append gives it the whole log), **`term`** (keep a `REPAIRED` only if its term is the row head's), **`step`** (a marked leader steps down) and **`known`** (`REPAIR` names the index and the term, and a peer answers when its commit covers the index or its entry there has that term). With all four, every property holds on every bound *(checked)*: no committed batch is lost or changed, every copy applies the committed batch at each index it applies, Raft's log matching holds on the disks, a bad copy never passes as good (a damaged head included), and at rest with the machines up the group has a leader, the client's batch is committed and no mark is left, through a voter change too, unless it is at the edge. Each goal is reached: a repair, a repair while healing replaces a voter and one from a learner, a damaged `REPAIRED` refused, a late or doubled one ignored, a crash between the write and the flush that keeps the mark.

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
- **Bounds of the world** (second reading). An election may not reach a term above `MaxTerm`, and a copy asks only if the messages in flight are then at most `MaxNet`. On the mutant bounds each is the most the design reaches there; elsewhere each is far above it.
- **A power cut of the whole box** (second reading, when `Power > 0`). io flushes the journal when it can (`LogSync`), and a row counts toward a commit only once a flush covers it, as Raft counts an append only once it is on disk; a crash of one process keeps rows no flush covered (the box's page cache holds them). `PowerCut` stops every machine at once: memory and the messages in flight go; term and vote rows stay, since Raft flushes them before any message that relies on them. Then `Tear`, for each copy with rows no flush covered: the rows a flush covered stay, and some more may stay; the rest are gone, but the next may be left torn, its batch bad or its head bad (`Torn`). With `RotEnd`, a flushed last row of a stopped copy may also go bad after the cut (F1's case). Boot reads the journal as before.

**The fixes** (`Fix`). The design as HEAL 2.12 was first written has none; HEAL 2.12 now carries all four (items 1 to 4). Four changes can be turned on, one for each finding F1 to F4:

- **`end`** (F1): boot still cuts a bad end, but marks the copy unsure (a flushed mark, like the `bad` file's). An unsure copy grants no vote and does not stand until a leader's append gives it the leader's whole log.
- **`term`** (F2): a copy keeps a `REPAIRED` only if the batch's term is the term its row's head names.
- **`step`** (F3): a leader that holds a bad mark steps down.
- **`known`** (F4): a `REPAIR` names the index and the term the row's head holds, and a peer answers when its commit covers the index, or when its own entry there has that term.

Three more, tried only on the power cut's worlds (F7), each beside the four:

- **`head`**: if a bad end row's head reads, boot keeps the row's index and term and marks its batch, as below the tail; a copy with a bad batch votes by its rows' heads (it still does not stand).
- **`swap`**: an unsure copy votes once every voter has told its kept log's end and, if unsure, its cut point, and only for a candidate whose log is as up to date as each kept log and reaches each cut point.
- **`flushed`**: a mark on disk of how far the journal's flushes reached. A bad end row past it was never flushed: boot cuts it, as `journal.5` says, and the copy is sure. A bad end row it covers makes the copy unsure, as item 1 says. The model keeps the mark exact and does not model its own write.

## The rules

Each rule line in the spec ends `\* @rule <id>` with the ledger's id, or `line:<name>` for a line that is part of how a rule is carried out and has no id of its own.

| Action | What it does | Ids |
|---|---|---|
| `Restart` | boot marks each bad batch below the tail, with the `bad` file's marks, and writes the file again; with `end`, a bad end it cut marks the copy unsure (with `head`, not when the head reads; with `flushed`, not past the flushed mark) | `disk-incarnation.1` (mark, `bad-file`), `line:end-mark` |
| `ReadBack` | a read-back marks a bad batch, in the `bad` file too | `disk-incarnation.1` (`read-back`, `read-back-file`) |
| `Resign` | with `step`: a leader with a bad mark steps down | `line:step-down` |
| `Elect` | a copy with a bad batch does not stand and grants no vote (with `head`, it votes by its rows' heads); with `end`, nor does an unsure copy (with `swap`, it votes for a candidate past every cut point) | `par-repair.2`, `par-repair.1`, `line:end-nostand`, `line:end-novote` |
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

Added by the second reading:

- `RepairEnds == []<>~(\E f \in M, k \in 1..8 : Waiting(f, k))`, under `FairSpec`: no fair run waits on a repair for ever. `Waiting(f, k)`: f runs and holds k marked, and a peer that runs holds the same entry (index, term and batch), good and not marked, within reach of f's ask (no ask of f's for k is on its way, so f asks again; or one is on its way to that peer). The fairness is weak on each copy's ask, answer, keep and flush, and strong on its clear (a doubled answer kept between the flush and the clear turns the clear off for a while). The world's steps and Raft's are not fair. Checked on `calm` and `wire`.
- `Elects`: at rest with every machine up, unless a committed batch has no good copy, a voter leads. It is `NoStuck`'s first line with no edge exception, for the power cut's worlds.
- `TermRoom`: no term reaches `MaxTerm`, so the bound never binds there.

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

Two more reach checks, on the power cut's world: `reach-torn` (`NotTorn`: boot cuts a torn row) and `reach-power` (`NotPowerBack`: after a power cut, a voter leads again with every machine up).

## The readings

Each reading was written and committed before its runs. Both are kept as written; what came after is named below them.

### The first reading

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
2. The first edge run failed `NoStuck` in 12 states: a batch two copies of three held, never committed, went bad on both, and no copy held it good. `NoStuck` had set aside only a committed batch with no good copy. This is the edge itself, in a form the frame had not named, so the frame names it: `Blocked`, a batch no copy holds good, committed or not, held marked by voters too many for a majority without them. The trace is kept, `results/traces/edge-first.txt` (made on the model as it was then, with one ask a peer), and finding F5 says what the design lacks there.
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

### The second reading

Written and committed before any run of its bounds and before the mutant tool (V5-62). The first reading, above, stays as it was, with its results below. This one only adds: two world bounds, a property, and a whole-box power cut. Nothing in it is looser than the first.

**Why a second reading.** The first run's line is `FAIL`: five drops let a step repeat with no end and ran past 600 s on `calm` and `wire`. HEAL 5.2 item 7 asks for a next reading that bounds terms and checks that a mark clears within bounded steps. HEAL 2.12 item 1 (finding F1's fix) also raises a new question: what a power cut of the whole box does to it.

#### 1. Bounds on terms and on messages

Two bounds of the world, each a guard tagged `\* env`:

- `MaxTerm`: an election may not reach a term above it (`Elect`: `NewTerm <= MaxTerm`).
- `MaxNet`: a copy sends an ask only if the messages in flight are then at most `MaxNet` (`Ask`).

On each mutant bound each is set at the most the design reaches there. That was measured on the model as it stood before this reading, by a probe that kept the highest value over every reachable state *(measured)*: `calm` term 3 and 4 messages; `small` term 3 and 4 messages; `wire` term 2 and 5 messages (the fifth is a damaged copy). The longest log is 4 entries on `calm` and `small`, 3 on `wire`. On every other bound they are set far above anything reached (`MaxTerm = 9`, `MaxNet = 20`).

So on the design neither bound ever stops a step: the reachable states must be the same, and each bound's run must give the first reading's state count (the table in "The runs"). A bound whose count changes has a changed frame; the README must then say so, and why it is still the same question.

Why it is the same question: on these worlds the design never needs more terms or more messages in flight than that. A mutant that needs more is stopped at the bound. If its group is then stuck at rest, `NoStuck` sees it: the mutant spent elections or messages the design does not need. This turns a loop that never ends (a leader that resigns again and again, a copy that asks for every index) into a state space that ends, which TLC can judge.

#### 2. RepairEnds: a bad mark clears

A liveness property under fairness (`FairSpec`):

`RepairEnds == []<>~(\E f \in M, k \in 1..8 : Waiting(f, k))`

`Waiting(f, k)`: f runs and holds k marked, and a peer that runs holds the same entry (index, term and batch), its bytes good and not marked, within reach of f's ask (no ask of f's for k is on its way, so f asks its group again; or one is on its way to that peer). The fairness: each copy asks, answers, keeps and flushes when it can for long enough (weak fairness), and clears once it can again and again (strong fairness: a doubled answer kept between the flush and the clear turns the clear off for a while). The world's steps and Raft's are not fair. The fairness is per copy, not per index: on the bounds that check it one row goes bad, so a copy holds one mark at most.

So no behaviour that is fair to the repair's steps waits on a repair for ever. The state space is finite, so "in the end" is within a bounded number of steps of such a schedule; the model does not name the number. It is checked on `calm` and `wire`, the two mutant bounds where a read-back finds a bad batch at any time (`calm` also crashes and boots), under `FairSpec`. Not on `small` and the big bounds: a liveness pass costs time there.

It guards `par-repair.6` and `.5`'s "kept" (with either dropped the mark never clears; the first run could not see it, since `NoStuck` is read only at rest) and the ask and the answer.

#### 3. A whole-box power cut

HEAL 2.12 item 1 makes a copy unsure when boot cuts a bad row at the very end, since boot cannot tell a torn row from a flushed row gone bad. An unsure copy grants no vote and does not stand until a leader's append gives it the leader's whole log. A power cut of a box that holds every copy of a group (a one-box project, as the first example runs) can tear the end row of every copy at once.

The world grows by these steps, outside the regions:

- **Flushed rows** (`fl`, `LogSync`). With `Power > 0`, io flushes the journal when it can, and a row counts toward a commit only once a flush covers it, as Raft counts an append only once it is on disk. A crash of the process keeps rows no flush covered (the box's page cache holds them). With `Power = 0` every row counts as flushed once written, as before.
- **The cut** (`PowerCut`). Every machine stops at once. What memory held goes, and so do the messages on their way. Term and vote rows stay: Raft flushes them before any message that relies on them.
- **The tear** (`Tear`). For each copy with rows no flush covered: some first rows stay whole (at least those a flush covered); the rest are gone, but the next may be left torn, its batch bad or its head bad (`Torn`). A commit row past what stayed is gone too. Boot then reads it as before (`Restart`).
- **A flushed row gone bad** (`RotEnd`): the last row of a stopped copy's journal, after the cut, one a flush covered, its batch or its head.

Two worlds, each three voters, one client batch, one power cut, no other crash, no message lost:

| cfg | The world | Why |
|---|---|---|
| `power` | torn rows; no flushed row goes bad | the plain power cut: the rows lost or torn were never flushed, so nothing committed is lost |
| `rot` | torn rows, and one flushed row gone bad at a copy's end | the power cut with F1's case on one copy: the unsure mark must still keep the batch |

The properties there: the four safety properties, `NoStuck`, `Elects` and `TermRoom`. `Elects` is `NoStuck`'s first line with no edge exception: at rest with every machine up, unless a committed batch has no good copy, a voter leads. On these worlds no index goes bad on two copies, so the edge (F5) cannot be reached, and any stuck state is new. `TermRoom` checks that `MaxTerm = 5` never binds there.

**The variants on both worlds.** The design as HEAL writes it (`power`, `rot`: `Fix = {"end", "term", "step", "known"}`), its safety alone (`power-safe`, `rot-safe`: the four safety properties and `TermRoom`, so a stuck state does not end the run), and five variants, each adding to the four changes:

- **`head`**: the row's head carries the batch's index and term (since F2's fix) and has its own checksum. If the bad end row's head reads, boot keeps the row's index and term and marks its batch, as below the tail; a copy with a bad batch votes by its rows' heads. It cannot serve the batch until repaired, and still does not stand (`par-repair.2`). Cost: none on disk. Words: it loosens `par-repair.1` ("a copy with a bad batch grants no vote") and item 1's cut. The owner's.
- **`swap`**: an unsure copy votes once every voter has told the others its kept log's end and, if unsure, its cut point (the index of the row boot cut), and only for a candidate whose log is as up to date as each kept log and reaches each cut point. Cost: one exchange before such an election, and every voter must answer, so one voter down keeps the group from electing. Words: it loosens item 1's "grants no vote". The owner's.
- **`flushed`**: a mark of the flushed length on disk tells a torn row (past the mark: no flush covered it, so `journal.5`'s cut is safe and the copy is not unsure) from a flushed row gone bad (unsure, as item 1 says). Cost: a write for each flush, and the mark must be on disk before the ack it covers, so a second write and flush in a round (or the ack held one round). Words: item 1 narrows to rows the mark covers; the mark is a new on-disk shape. The owner's.
- **`flushed-head`** and **`flushed-swap`**: `flushed` with each of the other two.

The answer each must give (the reading's own guess, written in `run.sh`; a run that differs is reported as it is, and the guess is not moved):

| world | as written | `-safe` | `head` | `swap` | `flushed` | `flushed-head` | `flushed-swap` |
|---|---|---|---|---|---|---|---|
| `power` | violated | pass | violated | violated | pass | pass | pass |
| `rot` | violated | pass | violated | violated | pass | pass | pass |

The guess for the design as written: after the cut two copies tear their last row, both are unsure, the third alone is no majority, and only a leader could clear them, so the group never elects again. If so, it is a finding (brief step 4): its trace is kept and the variants judged by the same properties. `head` fails when two copies tore the same new row and the third never had it; `swap` fails because a torn row's cut point may lie past every log.

New reach checks, on the `power` world: `reach-torn` (`NotTorn`: boot cuts a torn row) and `reach-power` (`NotPowerBack`: after a power cut, a voter leads again with every machine up). Each must be violated.

#### The scored model and the tool's settings, second reading

The scored model is still the fixed variant, `Fix = {"end", "term", "step", "known"}`. Its power-cut lines are off on its bounds (`Power = 0`), and `head`, `swap` and `flushed` are not in its `Fix`. The tool runs it on `calm`, `small` and `wire`, in that order. `calm` and `wire` now run `FairSpec` with `RepairEnds`; `small` runs `Spec`.

- Cap: the tool's factor 10, per bound.
- Per-run limit: `--limit 1800`. None may run past 30 minutes on this box; 600 s was too short for a run that reaches the cap and must still drain its queue (the first run's `s24` on `wire`).
- One worker (`--workers 1`), `JAVA_MEM=-Xmx2g`.
- The bar: 85 % on the whole score, strict as the tool counts it.
- The tool's twelve choices: as in the first reading, with no change.

**The sites** (`mutants.py sites`, before any run): 28 to drop (13 guards, 15 updates), 65 `env`, no `later`, no notes. The five new `env` lines: `Restart`'s `~tear[i]` and its `fl` update, `Elect`'s `NewTerm <= MaxTerm`, `Send`'s `fl` update and `Ask`'s `MaxNet` guard. They are the world's: its bounds and the disk's flushed length. The sites are numbered again:

| first | second | line |
|---|---|---|
| s11, s12, s13 | s12, s13, s14 | boot's mark, its `bad` file, `line:end-mark` |
| s20, s21 | s22, s23 | the read-back's mark and `bad` file |
| s24, s25 | s26, s27 | `line:step-down`, guard and update |
| s33, s34, s35, s36 | s36, s37, s38, s39 | `par-repair.2`, `line:end-nostand`, `par-repair.1`, `line:end-novote` |
| s55, s56, s57 | s58, s59, s60 | `line:cut-clears` and its file, `line:end-clears` |
| s59, s61 | s63, s66 | `Ask`'s guard and its send |
| s67, s68, s69 | s72, s73, s74 | `par-repair.3`, `.4`, the answer's send |
| s74 to s78 | s79 to s83 | `line:wants`, `.5`, `line:repaired-term`, `.5`'s write and "kept" |
| s83 to s86 | s88 to s91 | `.6`'s "kept", "flushed", the mark, the `bad` file |

Four rule lines read differently, with the same meaning on the scored bounds: `s14` reads `Unsure(i)` (with none of the new fixes it is `"end" \in Fix /\ EndBad(i)`, as before), `s38` adds `\/ "head" \in Fix`, `s39` adds `\/ Swap(c)` (false without `swap`), and `s66` sends `Asks(f, k)` (the same set). Each drop is the same as before.

**Sites that may not be rules, said before the run.** 13 of the 28:

- `s13`, `s23`, `s59`, `s91`, the writes of the `bad` file; `s38` (`.1`), `s72` (`.3`), `s73` (`.4`), `s79` (`line:wants`) and `s58` (`line:cut-clears`): as the first reading says, and as the first run found.
- `s63`, `Ask`'s guard: an ask for a batch not marked only adds traffic. Now it ends at `MaxNet`, as survived or unbounded.
- `s82` (`.5`'s write) and `s89` (`.6`'s "flushed"): boot and read-backs read every batch again, so a mark lost comes back. Each held on `small` in the first run. Each may survive, or be caught where it spends more terms than the design (`NoStuck` at the bound). Either class is finished.
- `s83` (`.5`'s "kept") and `s90` (`.6`'s mark update) survived in the first run. They should now be caught by `RepairEnds` on `calm`.

The other 15 should be caught: the twelve rules of the first run, by the same properties; `s26` (the step-down's guard: a leader that resigns at will spends the terms, then `NoStuck` at the bound); and `s36` (`.2`: a marked copy that stands and then resigns spends the terms). No flip or swap is made unless its site is a rule; the two comparisons are in `s13` and `s72`.

**What the tool must reach.** Every drop ends within the limit, so the line names no unfinished ablation, and the score is read against 85 %, strict. If a drop still times out, the line stays `FAIL` and the README says so. The limit is not raised after the run.

### After the second reading was written

Two changes came after the reading was committed, each named here *(measured)*:

1. **`Elect`'s `MaxTerm` guard moved down.** The reading put `NewTerm <= MaxTerm` first in `Elect`. On the power worlds every machine is down at once, and there `NewTerm` (one more than the highest term of the voters that are up) took the highest of an empty set, inside `NoStuck`'s check of what can still run; TLC stopped with an error. The guard now stands below "every voter in Q is up", where it means the same. No other line moved, and the sites keep their numbers. Every count below is on the model with this change.
2. **One run more, named as such:** `power-head-body`, `head` on the `power` world with only batches torn (`Torn = {"body"}`), to see the path the reading guessed for `head`. Its want (`violated`) was written before it ran.

## The runs

One TLC worker, `-Xmx2g`, on the 4-core cloud box, sharing it with another TLC run; times are wall-clock *(measured)*. `results/runs.txt` keeps the lines of `./run.sh big` (the second reading's), and `results/traces/` the trace of each run that fails.

### The bounds, first and second reading

The second reading's bounds of terms and messages are in place in every run of the second column. Each bound gives the same states as in the first, generated and distinct, so neither bound stops a step of the design *(checked)*. `calm` and `wire` now also check `RepairEnds` under `FairSpec`, which costs the extra time there.

| cfg | Result, second reading | States (distinct), first / second | Depth | Time, first / second |
|---|---|---|---|---|
| `calm` | every property holds, `RepairEnds` too *(checked)* | 275,663 / 275,663 | 27 | 116 s / 295 s |
| `small` | every property holds *(checked)* | 500,464 / 500,464 | 29 | 214 s / 249 s |
| `wire` | every property holds, `RepairEnds` too *(checked)* | 73,716 / 73,716 | 24 | 30 s / 88 s |
| `voter` | every property holds *(checked)* | 336,059 / 336,059 | 35 | 199 s / 226 s |
| `edge` | every property holds *(checked)* | 1,256,967 / 1,256,967 | 39 | 574 s / 704 s |
| `boot` | every property holds *(checked)* | 1,100,919 / 1,100,919 | 29 | 354 s / 461 s |
| `loss` | every property holds *(checked)* | 2,549,946 / 2,549,946 | 29 | 996 s / 1,219 s |
| `asis` | `LeaderHasAll` fails, 9 states (F1) | 17,837 / 17,837 | 9 | 3 s / 5 s |
| `no-end` | `LeaderHasAll` fails, 9 states (F1) | 17,837 / 17,837 | 9 | 5 s / 5 s |
| `no-term` | `LogMatch` fails, 17 states (F2) | 620,787 / 620,787 | 17 | 175 s / 211 s |
| `no-step` | `NoStuck` fails, 5 states (F3) | 105 / 105 | 5 | 0 s / 1 s |
| `no-known` | `NoStuck` fails, 11 states (F4) | 578 / 578 | 11 | 2 s / 1 s |

Every reach check is reached again, in the same states *(checked)*: `reach-repair` in 10 states, `reach-across` 11, `reach-outside` 11 (a learner answers), `reach-checksum` 9, `reach-ignored` 10 (an answer that comes after the copy's boot cut the batch), `reach-crashkept` 11, `reach-taint` 4, `reach-cut` 5, `reach-edge` 10; each in 3 s or less.

### The power cut

Three voters, one client batch, one power cut, no other crash, no message lost, `MaxTerm = 5`. `power`: torn rows only. `rot`: torn rows, and one flushed end row gone bad. Every run's result is the reading's guess *(checked)*.

| Variant | `power` | `rot` |
|---|---|---|
| as HEAL 2.12 writes it | `NoStuck` fails, 9 states (1,363 states, 2 s) | `NoStuck` fails, 9 states (2,121 states, 3 s) |
| its safety alone (`-safe`) | holds (12,725 states, depth 20, 4 s) | holds (23,888 states, depth 24, 7 s) |
| `head` | `NoStuck` fails, 9 states (1,635 states, 2 s) | `NoStuck` fails, 9 states (2,536 states, 2 s) |
| `swap` | `NoStuck` fails, 9 states (1,363 states, 2 s) | `NoStuck` fails, 9 states (2,121 states, 2 s) |
| `flushed` | holds (11,424 states, depth 20, 7 s) | holds (22,288 states, depth 24, 10 s) |
| `flushed` and `head` | holds (11,424 states, depth 20, 8 s) | holds (133,984 states, depth 31, 82 s) |
| `flushed` and `swap` | holds (11,424 states, depth 20, 6 s) | holds (22,288 states, depth 24, 14 s) |

`TermRoom` holds on every run that passes, so `MaxTerm = 5` never binds there. The run after the reading, `power-head-body` (`head`, only batches torn): `Elects` fails in 11 states (2,958 states, 2 s). The reach checks: `reach-torn` in 5 states, `reach-power` in 6 *(checked)*. On `power`, `flushed` with `head` reaches the same states as `flushed`: every bad end there is past the flushed mark, so `head` never applies. On `rot` it applies to the flushed row gone bad.

The nine-state traces (`results/traces/power.txt`, `rot.txt`, `power-head.txt`, `power-swap.txt`, `rot-head.txt`, `rot-swap.txt`) all take F7's path: on `rot` the flushed row gone bad is not needed, and with `head` the torn rows' heads are torn too.

## The mutants

### The second run, second reading

`./run.sh mutants`, on `calm`, `small` and `wire`, with the second reading's settings (limit 1800 s, one worker, cap factor 10; `calm` and `wire` under `FairSpec` with `RepairEnds`). The model itself: `calm` 290.7 s, `small` 234.6 s, `wire` 86.9 s. The whole run took 4 hours 12 minutes of wall clock; the box restarted twice during it, and `--resume` kept the runs already made, with nothing in the folder changed between *(measured)*. `results/mutants/mutants.md` gives every site and mutant, `mutants.json` every run with its TLC line, and `last-line.txt` the tool's last line:

`ok mutants Repair: rules 21, made 21, equivalent 0, frame-dead 0, caught 21 of 21 (100.0 %), bar 85 %; flips and swaps 0 of 0 (-)`

Every drop ended within the limit: no timeout, no unbounded run, no TLC failure. Of the 28 lines, 21 are rules, each drop caught; 6 survived and 1 is equivalent.

- **Rules, as the reading said** (16): boot's mark (`s12`, `ApplySame`) and the read-back's (`s22`, `NoStuck`); the unsure end (`s14`, `s39` on `small`, `LeaderHasAll`; `s37`, `s60` on `calm`, `NoStuck`); the step-down, guard and update (`s26`, `s27`); `par-repair.2` (`s36`); the ask's send and the answer's (`s66`, `s74`); the checksum (`s80`, on `wire`, `ApplySame`); the term check (`s81`, on `calm`, `LogMatch`); `.5`'s "kept" (`s83`) and `.6`'s mark update (`s90`), each by `RepairEnds`, which the first run could not see; and `.6`'s "kept" (`s88`). `s26` and `s36` timed out in the first run; with terms bounded, a leader that resigns at will, or a marked copy that stands, spends the terms and the group is stuck at the bound *(reasoned: the reading's guess, not traced here)*.
- **Rules where the reading said they might not be** (5), each read from its trace *(checked)*:
  - `s82` (`.5`'s write) and `s89` (`.6`'s "flushed"), by `NoStuck` on `calm`: the mark clears while the bad bytes are still on disk; the copy stands and wins, a read-back marks the batch again, and the copy steps down. That spends the terms up to `MaxTerm`, and the group is stuck at the bound. On an unbounded run each would loop; the bound is what makes the loop a failure.
  - `s63` (the ask's guard), by `RepairEnds`: copies ask for indexes they do not hold marked, or do not hold at all; no peer can answer those, so they stay in the network, full at `MaxNet`, and the copy with the real mark can never ask. This catch rests on the world's bound of messages.
  - `s58` (`line:cut-clears`) and `s59` (its `bad` file), by `RepairEnds`: a mark is left on an entry the leader's append replaced (by `s59`, from the `bad` file at the next boot). The copy's ask for the old entry names its old term, so no peer answers it, and the model's copy asks again only once no ask of that index is on its way: it waits for ever while a good copy is there. This catch rests on when the model asks again (below, "What it leaves out").
- **Not rules** (7): the three other writes of the `bad` file (`s13` at boot, `s23` at a read-back, `s91` at the clear), `par-repair.1` (`s38`), `.3` (`s72`) and `line:wants` (`s79`) survived, as the reading said; `par-repair.4` (`s73`) is equivalent on every bound, as in the first run.
- **Flips and swaps**: none made. The two comparisons (`k <= Kept(i)` in `s13`, `cmt[p] >= m.k` in `s72`) are in lines that are not rules, and no update has an ordered list.
- **Notes**: the tool printed none (`sites`: 0 notes).

*What this says.* With terms and messages bounded, every drop ends, and the score is whole: 21 of 21. Five of the 21 catches lean on a world bound or on the model's ask rule (`s82`, `s89` on `MaxTerm`; `s63` on `MaxNet`; `s58`, `s59` on asking again), and two more (`s26`, `s36`) on `MaxTerm` by the reading's reasoning; each is still a line whose loss makes the design spend steps it does not need. What the first run said still holds: the row's head keeps the index and the term, and boot reads every batch again, so the `bad` file, `par-repair.1`, `.3` and `.4` add nothing to safety on these bounds.

### The first run, first reading

`./run.sh mutants`, on `calm`, `small` and `wire`, with the settings of the reading; 4 hours 14 minutes *(measured)*. `results/mutants-first/mutants.md` gives every site and mutant, `mutants.json` every run with its TLC line, and `last-line.txt` the tool's last line (site numbers here are the first numbering; the second reading's table maps them):

`FAIL mutants Repair: rules 12, made 12, equivalent 0, frame-dead 0, caught 12 of 12 (100.0 %), bar 85 %; flips and swaps 0 of 0 (-); ablation unfinished: line 208 (timeout), line 224 (timeout), line 265 (timeout), line 297 (timeout), line 311 (timeout); run them again with more time or memory`

The score on what ended is 12 of 12, but the line is `FAIL`: five drops did not end. By the tool's choice (2) an unfinished drop is not "not a rule", so the line stays `FAIL` until they are run again with more time. They were not run again here: the reading set 600 s a run, and the frame does not move after a result.

- **The rules** (12, each drop caught): the marks at boot (`s11`, `ApplySame`) and at a read-back (`s20`, `NoStuck`); the unsure end (`s13`, `s36` on `small`, `LeaderHasAll`; `s34`, `s57` on `calm`, `NoStuck`); the step-down's update (`s25`); the ask's and the answer's sends (`s61`, `s69`); the checksum (`s75`, on `wire`, `ApplySame`: a damaged `REPAIRED` kept); the term check (`s76`, on `calm`, `LogMatch`: F2 shows on `calm` too); and the clear's "a good batch was kept" (`s83`).
- **Not rules** (11): the four writes of the `bad` file (`s12`, `s21`, `s56`, `s86`), `par-repair.1` (`s35`), `.3` (`s67`), `line:cut-clears` (`s55`) and `line:wants` (`s74`) survived, as the reading said. `par-repair.4` (`s68`) is equivalent: on these bounds only one row goes bad, so no peer asked for a batch holds it marked. Two the reading did not name survived: `.5`'s "kept" (`s78`) and the clear's mark update (`s85`). With either dropped the mark never clears, so the copy asks, keeps and flushes again and again and never comes to rest; `NoStuck` is checked only at rest, so it does not see a loop. Safety holds in both.
- **Unfinished** (5, each `timeout` on `calm` and `wire`; `s77` and `s84` held on `small`): the step-down's guard (`s24`; the reading said it would be caught), `par-repair.2` (`s33`), the ask's guard (`s59`), `.5`'s write (`s77`) and `.6`'s "flushed" (`s84`). Each drop lets a step repeat with no end: a leader that resigns at will or a marked copy that stands again and again (terms grow with no bound), asks for batches not marked, a repair that is never written or cleared before its flush (asked and kept again). `s24`'s run on `wire` was read before its folder was cleared: it reached the cap (737,160 states, 10 times the model's) and TLC was still draining its queue when 600 s stopped it *(measured)*; the other four are like it *(reasoned)*.
- **Flips and swaps**: none made. The two comparisons (`k <= Kept(i)` in `s12`, `cmt[p] >= m.k` in `s67`) are in sites that are not rules, and no update has an ordered list.
- **Notes**: the tool printed none (`sites`: 0 notes), so there was nothing to decide.

*What this says.* Half the design's lines that the model can drop are not needed on these bounds. The row's head keeps the index and the term, and boot reads every batch again, so the `bad` file, `par-repair.1`, `.3` and `.4` add nothing to safety here; `.2` and the step-down matter for coming to rest, which a check at rest sees only in part. A next reading could bound the terms (a world bound, so the five drops end as unbounded) and add a check that a mark, once its batch has a good copy alive, is cleared in a bounded number of steps. Both would be a new reading, before a new run.

## What the model found

F1 to F6 are the first reading's, on HEAL 2.12 as it was first written; the page has since taken their changes (items 1 to 5, and "The edge"). F7 is the second reading's, on the page as it is now.

**F1. A batch a flush covered, at the very end of the journal, that goes bad later, is cut as a torn end, and the copy then votes with a shorter log: a committed batch is lost** *(checked: `asis` and `no-end`, `LeaderHasAll` fails in 9 states)*. Machine 1 writes a batch and sends it to 2; 1 and 2 hold it, a majority, so 1 commits it and the client is told. 1 and 2 crash. On 2's disk the batch's row, its last, goes bad; no row follows it. 2's boot cuts it as a torn end (`journal.5`), so 2 comes back without it, with no mark. 2 and 3 elect 2, and the committed batch is gone.

`journal.5`'s reason is that "no fsync covered it and nobody was told it committed". That is true of a row torn by a crash, but not of a row a flush covered that went bad later, and boot cannot tell the two apart. HEAL 2.12 marks a bad batch only "below the tail" (`disk-incarnation.1`), so `par-repair.1` and `.2` never apply to it. This is the design branch's E-37 (`cut1-obs`) on fero's rows. A bad head at the end is cut the same way.

*Suggestion* (a spec change, not made here): boot still cuts a bad end, but marks the copy **unsure**, flushed (as the `bad` file is); an unsure copy grants no vote and does not stand until a leader's append has given it the leader's whole log (`Fix` `end`). HEAL 2.12 and `disk-incarnation.1` would say "a bad batch below the tail, or a bad row at the end"; SHELL 2.5's "torn end" paragraph would say why the cut is not enough.

**F2. The checksum does not tie the batch to the row: a `REPAIRED` of another term passes, and the copy's log mixes two histories** *(checked: `no-term`, `LogMatch` fails in 17 states)*. Machine 2 holds at index 3 a batch of term 2 that was never committed, with a row after it. Machine 1, leader at term 3, commits its own entry at index 3. 2's batch goes bad; its boot marks it. 2 asks; 1's commit covers index 3 and its copy is good (`par-repair.3`, `.4`), so it answers with its entry of term 3, which is Raft's empty entry, with no batch at all. Its checksum passes (`.5`), and 2 keeps it: 2 now holds 1's index 3 after its own index 2 of term 2, so two logs hold the same entry at index 3 and differ before it.

*Suggestion*: a copy keeps a `REPAIRED` only if the batch's term is the term its row's head names (`Fix` `term`; `par-repair.5`). And SHAPES 7.4's `REPAIR` names "offset `u64` of the bad batch", the batch's own record offset (SHAPES 5.3), which the copy would read from the bad bytes. It should name the index and the term from the row's head, and `REPAIRED` should name them too.

**F3. A leader that marks its own batch goes on leading, and the group is stuck** *(checked: `no-step`, `NoStuck` fails in 5 states)*. Machine 1, the leader, writes a batch; it goes bad before 1 sends it, and a read-back marks it. 1 cannot send it, since its bytes are bad; no peer holds it, and no commit covers it, so no repair can come. 1 goes on leading, and nothing after the batch can ever commit. HEAL 2.12 says a copy with a bad batch "does not stand" (`par-repair.2`) but says nothing of a copy that already leads.

*Suggestion*: a leader that holds a bad mark steps down (`Fix` `step`). Another copy is elected; a batch it never held was never committed, and the client sends it again.

**F4. "Commit covers it" refuses the one good copy, and the group cannot elect** *(checked: `no-known`, `NoStuck` fails in 11 states)*. Machine 1 writes a batch and sends it to 2 and 3. It goes bad on 1 and on 2, before any commit is known; 1 steps down (F3's fix). Machine 3 holds the batch good, but its commit does not cover it, so `par-repair.3` forbids it to answer. 1 and 2 may not vote (`.1`), so no majority can form: the group cannot elect, for good, though a good copy is there. The same holds when 1 had committed the batch and 3 had not yet heard *(reasoned)*.

*Suggestion*: `REPAIR` names the index and the term from the row's head, and a peer answers when its commit covers the index or when its own entry there has that term (`Fix` `known`; `par-repair.3`). With F2's check, Raft's log matching makes such an entry the same batch, so the answer is safe; every property holds with it on every bound *(checked)*. `.3`'s reason, "so the peer knows the batch committed", is not needed once the term is checked.

**F5. The edge: no good copy anywhere, and HEAL 2.12 does not say what then** *(checked: `reach-edge`, 10 states; the first edge run's trace, `results/traces/edge-first.txt`, 12 states)*. With every fix on, the group still cannot elect when voters too many for a majority hold the same batch marked and no copy holds it good: two copies of three hold the batch bad, and the third does not hold it. It is safe: no marked copy votes or stands, so no leader can lose a committed batch, and nothing commits after it (`edge`, 1,256,967 states, every property holds). But the page does not say what happens next. Healing (2.5) needs a leader. The recover command (2.15) refuses while a voter it would drop still answers (`recover.2`), and restarts from the longest log a copy holds (`recover.3`), which holds the bad batch.

*Suggestion*: HEAL 2.12 names the edge. Health names the batch and the copies that hold it bad. Whether the group waits for the operator, or the recover command takes the batch as lost (listed first, `recover.1`) and restarts from the copies cut before it, is the owner's call, since it may lose a write a user was told was done.

**F6. Where a repaired batch lands in the journal is not said** *(reasoned)*. With one journal a process, a repaired batch is a new row at the journal's end, not a write in place (`dir-lease.18`: files are never cut). Boot then meets two rows for one index: the bad one and, later, the good one. Boot's check that each group's log chains through its cut rows (`journal.8`) would read a row at an old index after later rows as a log going back, and a bad row in an older segment with rows after it taints the group (`journal.16`) before any mark is read. *Suggestion*: a repair row is a row kind of its own that names the index and the term it replaces; boot takes it in place of the bad row, and the chain check reads through it. The model takes the repaired batch in place (`Flush`).

**F7. A power cut of the whole box can leave a group that lost nothing unable to elect, for good** (HEAL 2.12 item 1, 7.2 item 13; `journal.5`, `disk-incarnation.1`) *(checked: `power`, `NoStuck` fails in 9 states; `rot` the same)*. Machine 1, the leader, writes the client's batch and sends it to machine 2. Neither has flushed it yet. The box loses power. Machines 1 and 2 each come back with that row torn at the end of the journal. Boot cuts it (`journal.5`) and, by item 1, marks the copy unsure, since it cannot tell a torn row from a flushed row gone bad. Two copies of three are now unsure: they grant no vote, and only a leader's append can clear them. Machine 3 alone is no majority. No leader can ever be elected. Yet nothing was lost: the row was never flushed, so it was never committed, and safety holds on every state (`power-safe`, 12,725 states).

This is not rare. A group whose copies share one box (the first example runs three servers on one machine) loses power on every copy at once, and the journal flushes only when a row asks, so the end of each journal is often a row no flush covered. And by item 1, a torn row whose head does not read makes every group copy of the dir unsure, so one cut can stop every group of the box *(reasoned)*. HEAL 7.2 item 13 says this could happen; the model shows it does, with heads that read too.

The fixes tried, each judged by the same properties on both worlds *(checked)*:

| Variant | `power` | `rot` | What it costs | Whose words |
|---|---|---|---|---|
| as HEAL writes it | stuck, 9 states | stuck, 9 states | | |
| `head`: a bad end row whose head reads is kept, its batch marked; a copy with a bad batch votes by its heads | stuck, 9 states (a torn head); with only batches torn, `Elects` fails in 11 states | stuck, 9 states | nothing on disk | loosens `par-repair.1` and item 1's cut |
| `swap`: an unsure copy votes once every voter has told its kept end and cut point, for a log as up to date as each and past each cut point | stuck, 9 states | stuck, 9 states | one exchange before such an election; every voter must answer | loosens item 1's "grants no vote" |
| `flushed`: a mark of the flushed length tells a torn row (cut, sure) from a flushed row gone bad (unsure) | holds, 11,424 states | holds, 22,288 states | one more write and flush each round, on the ack's path, or the ack held one round | narrows item 1; a new mark on disk (SHAPES 6) |
| `flushed` and `head` | holds, 11,424 states | holds, 133,984 states | both | both |
| `flushed` and `swap` | holds, 11,424 states | holds, 22,288 states | both | both |

*Why `head` fails.* When the torn row's head is torn too, it is the design as written. When only batches tear (`power-head-body`, the run after the reading), two copies keep the same row that was never flushed, marked, and the third never had it. No copy holds it good, the two are more up to date than the third, and neither may stand: the edge (F5), reached by a plain power cut.

*Why `swap` fails.* The torn row's cut point lies past every copy's log, so no candidate reaches it. `swap` cannot tell a torn row from a committed row lost on every copy that held it, so it must wait.

*Why `flushed` holds.* A row no flush covered was never counted toward a commit, so cutting it is safe, as `journal.5` says, and the copy need not be unsure. A flushed row gone bad is still F1's case, and the copy is unsure, as item 1 says. In `rot`, one copy's flushed end row goes bad as well as the torn rows: that copy is one of three unsure, the other two elect, and no committed batch is lost.

*Its cost.* The mark must say how far a flush reached, and it must be on disk before any ack that relies on it: otherwise a flushed and acked row gone bad past a stale mark would be cut as torn, and F1 is back. So each round of the journal needs one more write and one more flush after the data's flush, before the ack. Or each round's rows carry the mark of the round before, at no extra write, and an ack waits for the next round's flush, one round later. The model keeps the mark exact and does not model its own write *(reasoned)*.

*Suggestion* (the owner's: it changes item 1's words and adds bytes on disk): HEAL 2.12 item 1 says "a bad row at the very end that the flushed-length mark covers makes the copy unsure; one past the mark was never flushed, and is cut as `journal.5` says". The page should also say how the mark is written and flushed, which of the two costs it takes, and what a torn row whose head does not read means for the other groups of the dir: past the mark, it was never flushed for any group, so with one mark a journal no group need be unsure *(reasoned)*. 7.2 item 13 then closes.

## What it leaves out

- **Rows other than entries at the end.** A term or vote row a flush covered that goes bad at the end is cut the same way, and the copy comes back with the term and vote of the term row before it *(reasoned, not modelled)*. *Corrected at G13's review:* F1's unsure mark does not cover it. The mark stops the copy's votes, not the appends it takes, and a copy whose term fell below the one it lost takes a stale leader's append: a leader of the copy's old term commits through it, and the leader it voted for then replaces that batch, a committed batch lost (HEAL 7.2 item 14; shown on the kernel's repair world, a plain Raft stand-in with three voters, not in this model). A finding the model owes: a reading with term and vote rows that can go bad at the end, and a leader cut off at an old term, checked by `LeaderHasAll`. The kernel closes the half where the lost row came with entries of its term (an unsure copy takes nothing from a term below its log's last); a lone vote row is the owner's (HEAL 7.3 item 22).
- **Group segments and snapshots.** The model reads every batch from the journal. For bytes boot does not read again, the `bad` file is what keeps a mark across a crash; here it adds nothing (the mutants, above).
- **One group, one client batch, one or two bad rows.** A second group's rows are only rows after the end (`Other`). Raft is cut down: one leader at a time, one-step elections and appends, no cut links, no leases.
- **A tainted copy.** A bad head with rows after it stops the copy for good (`Stop`); healing replaces it when there is a spare. Making a tainted copy heal like a wiped one is the owner's point (HEAL 7.3 item 10).
- **The power cut, cut down.** One cut, three voters, no other crash and no message lost. A tear reaches only rows no flush covered, at each copy's end; term and vote rows always stay (Raft flushes them before a message relies on them). A torn row whose head does not read is modelled for the one group only, not as item 1's mark of every group of the dir. `flushed`'s mark is exact: its own write, and a cut between the data's flush and the mark's, are not modelled. A flushed row gone bad at the same index on two copies is the edge (F5), and is not run with a power cut.
- **When a copy asks again.** The model's copy asks its group again only once no ask of that index is on its way. An ask names the index and the term (F2, F4), so an ask that names a term no peer holds there, and that no commit covers, is never answered, and it would block a later ask for the same index. With the design's lines in place no mark is left on a replaced entry, so it does not happen on these bounds *(checked: `RepairEnds` holds)*; with a second bad row at the same index on the same copy it could *(reasoned, not run)*. HEAL 2.12 does not say when a copy asks again; asking again on a timer, or when the row's term changes, closes it.
- **How many steps a repair takes.** `RepairEnds` says a fair run clears the mark in the end, on a finite state space, so within some bounded number of steps; it does not name the number. Its fairness is per copy, not per index (one mark at a time on its bounds), and it is checked on `calm` and `wire` only. `NoStuck` is still read at rest, so a loop that never comes to rest is caught only where it spends the bounded terms or messages.

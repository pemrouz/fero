# Groups that heal: slice 2 on paper

Shape state: **draft**. Written 2026-12-20, before any of slice 2's code, while slice 1 waits for the laptop's numbers. Its bytes go into [SHAPES.md](SHAPES.md) first, as draft edits, and the code follows this page step by step (section 6). No step of section 6 writes code before the laptop has read PERF-08 and PERF-09's per-process half, BUILD 3.4's kill line (section 6, "When code may start").

Slice 2 is "groups that look after themselves" (BUILD 3.5; [slices.json](slices.json), slice 2). Slice 1 runs one resource, founded with two groups on three fixed servers, through a hard kill of a leader. Slice 2 lets the servers change under a running resource: a server dies and a spare takes its place, the dead one comes back and is handed its leadership again, a fourth server joins, a group grows from one voter, a server stops cleanly, a resource is founded by whichever server opens it first, the journal stops growing for ever, and a batch that went bad on one disk is copied again from a peer.

## Before you read

**Words used here.** Others are explained where they first come up. Slice 1's words (a life, Node, the kernel thread, the journal, a row, a dir, the line, the wake) are as [SHELL.md](SHELL.md) has them.
- **A machine**: one server process with its own dir. A **spare** is a machine that holds no copy of a group but could.
- **A copy**: one machine's copy of one group's log and rows. A **voter** decides commits; a **learner** receives every entry and does not vote.
- **The config**: a group's voters and learners, as its Raft log holds them. A **config entry** changes it by one machine at a time.
- **The placement**: the machines a group should be on, written in the group's own log by its leader (`healing-self.15`). **The preferred member**: the machine that should lead the group when it is healthy (the hand-back's target).
- **The home group**: group 0 of a resource. Its log, **the home log**, holds the resource's own records: its members, its settings, its slot table and a record of each group (SHAPES 8).
- **Gone**: a machine is gone to a leader when the leader's own link to it has been silent past `evict.after` (10 minutes by default), or a planner hint says so (`link-pings.3`, `planner-hints.2`).
- **Retiring**: a machine that says, in its pings, that it is leaving for good. **Draining**: one that says it is stopping for a while and will come back (`clean-stop.7`).
- **The soft directory**: a table of who holds which resource, held in memory by one server on each machine and by the seed machines, rebuilt from announcements, and never the authority on anything (`soft-directory.*`).
- **The store**: the shared place that decides which id a new resource gets. In the first build on one box, a local folder stands in for it (`store-calls.1`, `genesis-conditional-create.7`).
- **A snapshot**: a group's rows and its judging tables at one log index, in a file (SHAPES 9). **A group segment**: a group's own entries, copied out of the journal into files of that group's (`journal.9`). **The trim**: dropping log below a snapshot.

**How claims are marked**, as on the other pages: *(checked: where)*, read in a named source; *(reasoned)*; *(measured)*, which on the cloud box is provisional (V5-41); *(a guess)*.

**What is whose.** Every pick here is the builder's under V5-40, logged in STATUS.md's "Decided by the builder", unless it says "the owner's". Five owner points were due before this page; they are [card 0003](cards/0003-slice1-review.md), and this page is drafted on its recommended options until it is answered. Section 7.3 lists the owner points this page finds; they go to the owner at the step that needs each, not before.

**Read with it:** BUILD 3.2 and 3.5; LAYERS (on the `design` branch) 1, 2 and 8.2 to 8.5, 8.9; GROUPS 2.6 and 4.2; the design branch's E-29, E-37, E-49, E-51, E-52, E-53 and E-59; [SHELL.md](SHELL.md) 2.3 to 2.7; [crates/kernel/DESIGN.md](../crates/kernel/DESIGN.md) 2.10; [server/DESIGN.md](../server/DESIGN.md) 2.4; [ROWSTORE.md](ROWSTORE.md) parts 2, 3 and 5; SHAPES 6, 7.3, 7.4, 8, 9 and 11.

## 0. The picks, one line each

1. **Nothing slice 2 adds runs JavaScript.** Healing, growth, the hand-back, quiet groups, the watchdog's hand-over, snapshots, the trim and repair are all the kernel's or `io`'s. The main thread sees them only as health, as a leadership change in a take, and as the read-again item (`row-store.8`).
2. **Healing's decisions live in the kernel** (no I/O, replayable), as the leader's step of each group: what to place, add, promote and remove. `io` gives it facts (a link up or silent, a dial's answer, a snapshot written) and carries out its effects.
3. **A member's Raft peer id names its disk too.** In slice 1 it is half of the member's name (SHELL pick 14). In slice 2 it is half of a hash of the name and the dir's disk id (`disk-incarnation.2`), so a server whose dir was wiped comes back as a new peer and never votes as the copy it replaced (`raft-config.15`).
4. **Config entries change one machine at a time**, with Raft's simple change and never a joint one, as healing's rules are written (`healing-self.2`, `.5`, `.9`, `.13`): add a learner, promote it from three voters to four, remove a voter from four to three *(checked: the port's `confchange` holds both forms)*.
5. **The home group is group 0, and every copy of every group keeps its records** (`home-records.1`). A server that holds a resource's other groups but not its home group keeps a log-mode reader on the home log (2.2).
6. **Founding goes through the store**, a local folder on one box (2.3). The first opener writes a candidate id to its dir before it asks the store, so a crash never leaves a name stuck (`genesis-conditional-create.2`). Slice 1's id by hash of the project and the name goes.
7. **A new group starts at one voter and grows** (`growth.1` to `.5`), with learners first and both promotions back to back, so a group never rests at two voters while a third machine exists.
8. **Snapshots are made from the row store on the kernel thread, in bounded pieces a step**, from a cut at one log index (ROWSTORE part 3); `io`'s snapshot thread writes the pieces and flushes the file before the kernel may trim. No thread but the kernel's reads the row store in slice 2.
9. **Group segments come with snapshots**: `io` copies each group's entries out of flushed journal rows into its own files, and the journal is cut only below what every group's segments and snapshots cover (`journal.9`, `.10`). A quiet group never pins the journal.
10. **A snapshot goes to a copy that is behind** in chunks of 64 KiB or less, queued behind live frames under a byte rate (`bulk-rate-cap.1`), and a copy loads at most two at a time (`healing-self.18`).
11. **A bad batch is repaired from a peer** whose own copy is good and whose commit covers it (`par-repair.*`); until then the copy neither votes nor stands.
12. **The soft directory is a `no_std` crate of its own**, `directory`, with no I/O, like `flow`: `io` runs it on one server a machine, at the API's `rendezvous` address (`127.0.0.1:3376` by default), and the world runs the same code (2.13).
13. **Quiet groups stop ticking.** A leader whose group has had nothing to do sends `QUIET` and stops; Node stops ticking that copy's Raft; link pings stand in for heartbeats (`quiet-groups.*`, `raft-prevote-checkquorum.7`).
14. **The watchdog reads the line**: a main thread that has not taken for the watchdog's wait is unhealthy, and the kernel hands its groups' leadership away and refuses new leadership (`watchdog.*`).
15. **A clean stop drains**: say so in pings, hand every group away by a transfer, then stop (`clean-stop.7`); a leave also removes the machine from every group first (`clean-stop.2`).
16. **The recover command is a call on a server's handle**, not a command line tool, in slice 2; the command line tool is slice 7's (7.3 item 2).
17. **The world grows**: spares, a machine that joins late, a machine that dies for good, a wiped dir, gone and lead hints, a drain and a roll; monitors for each written before the code (5.1).
18. **The healing example**: `examples/02`, four servers and a client; `node examples/02/check.ts` kills a server for good, sees the spare take its place, brings a dead one back, sees leadership handed back, and ends `ok`.

## 1. Where it sits

### 1.1 What slice 2 adds, by mechanism

The ledger holds 137 slice-2 records; card 0003's question 1 would bring five more from slice 1 *(counted, 2026-12-20)*. By mechanism, with the section that designs each:

| Mechanism | Records | Layer | Section |
|---|---|---|---|
| Members as machines; the home group and its records | `home-records.1`, `.2`; `meta-directory.1`, `.4`; `raft-config.15`; `disk-incarnation.2`; `dir-lease.19` | L0, L1 | 2.1, 2.2 |
| Founding with a candidate id | `genesis-conditional-create.1` to `.8`; `store-calls.1` | L0, L1 | 2.3 |
| Growth from one voter | `growth.1` to `.5`; `learners.3` | L1 | 2.4 |
| Healing | `healing-self.1` to `.20`; `link-pings.2` to `.4`; `meta-members.1`, `.2`; `planner-hints.1`, `.2`, `.5` | L0, L1 | 2.5 |
| The hand-back and lead hints | `handback.1` to `.6`; `planner-hints.3`, `.4`, `.6` | L1 | 2.6 |
| A clean stop, a drain and a leave | `clean-stop.1` to `.7`; `open.7` | L1, L4 | 2.7 |
| The watchdog | `watchdog.1` to `.4`; `error-shape.4` | L1, L4 | 2.8 |
| Quiet groups and idle cost | `quiet-groups.1` to `.7`; `raft-prevote-checkquorum.7`; `small-project-timers.1` | L1 | 2.9 |
| Snapshots, group segments and the trim | `row-store.5`; `judging-state.1`; `journal.10`; `tier.8`, `.10`; `input-recorder.4`; `healing-self.18`; `bulk-rate-cap.1`; `subscribe.8`, `.9`, `.21`, `.22`; and by card 0003, `raft-snapshot.1`, `.4`, `.5`, `.8`, `journal.9` | L0 to L3 | 2.10 |
| The disk's reserve and a full disk | `journal.13` to `.15`, `.19` | L0 | 2.11 |
| A bad batch, and repair from a peer | `disk-incarnation.1`; `par-repair.1` to `.6` | L0 | 2.12 |
| The soft directory, and finding a resource | `soft-directory.1` to `.13` | L1 | 2.13 |
| Settings, versions and a roll | `meta-catalog.1` to `.5`; `cluster-version.2`, `.3`, `.5`; `fold-version.1`, `.3` to `.7` | L1, L2 | 2.14 |
| The recover command | `recover.1` to `.3`; `meta-directory.2`, `.3`, `.7` | L1 | 2.15 |
| The read-again item | `row-store.8` | L2 | 2.16 |

Health in full (OPS-02) has no record of its own: every mechanism above says what health shows for it (2.17).

Of the 137, 84 are known by a model, 51 are reasoned, one is measured and one is v4's code *(counted: the ledger's `known`)*. Slice 2's budget is 132, 138 with headroom; with card 0003's A it is 137, 143 with headroom, and it would hold 142. So slice 2 starts one record under its cap, and a rule this page finds it needs is a card (section 7.3).

### 1.2 Crates and files

No new outside crate. One new crate, `directory`. Each other change lands in a crate that exists.

| Crate | What slice 2 adds |
|---|---|
| `wire` | The bytes of section 3: the home log's records, the member change body, `SNAPSHOT`, `QUIET`, `REPAIR`, `REPAIRED`, the directory's messages, the snapshot file, the group segment, the boot record's disk id, the store's id object. Golden files by hand, as before. |
| `raft` | Nothing new is ported. Two seams it lacks, each a small change with etcd's 41 files still `ok` (2.9): a quiet copy's progress kept active from link pings, and a snapshot read through the storage in pieces. If either needs more than a seam, it is an owner point (7.3). |
| `kernel` | Node gains: the members (2.1); the home records and each group's record (2.2); founding's steps on Node's side (2.3); growth and healing as the leader's step (2.4, 2.5); the hand-back and hints (2.6); drain and leave (2.7); the watchdog (2.8); quiet copies (2.9); the snapshot cut and load, the trim floor (2.10); bad marks and repair (2.12); settings, version and fold version records (2.14); recover's kernel half (2.15); the read-again item (2.16). New files under `src/`: `members.rs`, `home.rs`, `heal.rs`, `snap.rs`, `repair.rs`, `quiet.rs`, `watch.rs`. The kernel stays `no_std`, with no I/O and no `unsafe`. |
| `directory` (new) | The soft directory's table and its rules, `no_std`, no I/O, on `wire` and `rule` only: announcements in, lookups answered, entries dropped with their links (2.13). |
| `io` | The store stand-in (`store.rs`); the snapshot thread and the group segment writer (`snapfile.rs`, `groupseg.rs`); the journal's cut and the reserve (`journal.rs`, `segment.rs`); the boot record's disk id (`dir.rs`); the directory host on its port (`dirhost.rs`); dials to spares and the gone timer's facts (`links.rs`); the byte rate on bulk sends and disk writes (`rate.rs`). |
| `node` | No new `unsafe`. Its calls gain the line's new calls (section 3.6). |
| `sim` | The world's machines become a set that changes: spares, joins, deaths for good, wiped dirs, hints, drains, rolls; the snapshot thread's and the store's stand-ins; the directory host; new monitors (5.1). |
| TypeScript | `server/`: founding's open (2.3), the drain on Ctrl-C (`open.7`), `recover` on a server's handle (2.15), health in full (2.17), the read-again item (2.16). `client/`: finding a resource through the directory and the resource check (2.13), `busy` (`error-shape.4`). `world/`: the new configurations and monitors (5.1). |
| `examples/02` | The healing example (2.18). |

### 1.3 Processes and files

A server is still one process with one dir (card 0003's question 4, option A: one project per process in the first build). Slice 2 adds to the dir:

```
<dir>/
  e<epoch>/
    ...                                   as slice 1 (SHELL 1.3)
    reserve-<epoch>                       the reserve segment, 1 MiB at least (2.11, `journal.13`)
    groups/<resource id>-<group>/         one folder a group copy (2.10)
      seg-<epoch>-<incarnation>-<first>   a group segment, from entry <first>, with its index (`journal.9`)
      snap-<epoch>-<incarnation>-<index>  a snapshot at <index> (SHAPES 9)
      part-<epoch>-<n>                    a snapshot or segment still being written or received; never read
      bad-<epoch>                         this copy's bad marks (2.12)
  retired-<epoch>/                        an earlier life's folder, as slice 1
  resource-<name hash>-<epoch>            as SHAPES 6.1: nothing, a candidate id, an adopted id (2.3)
```

**A group's files outlive a life by hard links.** Slice 1's rules hold unchanged: a holder writes only files whose names carry its own epoch (`dir-lease.14`), renames the old folder before it reads it (`.15`) and reads a retired folder read-only (`.17`). A snapshot must outlive the life that made it, or each restart would replay the whole journal. So boot, once it has read a retired folder, hard-links into its own `e<epoch>/groups/` the files of that folder its groups still need (each group's newest snapshot and the segments above it), under names that carry its own epoch, and flushes the folder. The link is the new life's own file; the bytes are the old life's, read-only, and checked by their checksums before they are loaded. A paused old holder that writes or unlinks in its folder after the rename touches only the retired folder's names, never the new links, as slice 1's paused holder touches only the retired folder (SHELL 7.3 item 14) *(reasoned; G2's frame holds it with the lease table, 7.2 item 1)*. A retired folder is deleted once nothing in it is named: no journal row a group segment does not cover, no file a group still needs, and nothing in the recorder's window (`tier.10`, `input-recorder.4`).

### 1.4 What slice 2 leaves out, by name

A call that needs a later slice ends with a code, never a fake that says yes (BUILD 3.2):
- **Slot moves and growth past the founding groups** (slice 3): the slot table stays as founding wrote it; `growth.5` makes only the groups the size hint names at founding.
- **The object store** (after the first build, V5-26): old segments and snapshot layers stay on local disks; `tier`'s uploads are not built. The store's stand-in decides ids on one box only (`genesis-conditional-create.7`); an `object` setting that names a store across machines is refused `config`, so founding across machines waits for the store. A machine may still join, across machines, a resource a box founded (`genesis-conditional-create.7`).
- **TLS and the door** (slice 7): member links stay on loopback unless the test setting opens them, as in slice 1.
- **Dormant groups and many projects in one process** (after the first build; card 0003's question 4).
- **Served views, the lens's read verbs, app rules and the hold** (slices 4 and 5).

## 2. How it works

### 2.1 Machines and members

**In slice 1** every server holds every group, the cluster is `hosts` (SHELL 2.7), a member's name is a hash of the project and its address, and its Raft peer id is the name's first eight bytes *(checked: crates/io/src/names.rs)*. Nothing checks a peer's disk.

**In slice 2** a resource's machines change, so three things change:
- **`hosts` stops being the whole cluster.** The API has two settings for it *(checked: API.md on the `design` branch, the config table and section 11)*: `rendezvous`, where the directory is asked (`127.0.0.1:3376` by default, or a list of a few addresses across machines), and `hosts`, a resource's members by hand when the directory is off. In slice 1 `hosts` lists every server and every server holds every group. In slice 2 a server links to the directory and to the machines it learns from it and from each resource's members record (2.2, 2.13); with the directory off, `hosts` names the machines it may use. A machine is never a member of a group until that group's log names it.
- **A peer id names its disk.** The peer id is the first eight bytes of a hash of the member name and the dir's disk id, SHAPES 6.2 field 6, which slice 1b draws once a dir *(checked: SHAPES 6.2)*. `HELLO` gains the disk id (3.2). A peer whose `HELLO` names an address the members record knows with another disk id is a new peer, and is never counted as the old one (`raft-config.15`, `disk-incarnation.2`). A dir of another project is refused at its open, naming both (`dir-lease.19`), as `wrong-project` does on a link.
- **The members record.** Each resource's home log holds its members: each peer id with its member name, its disk id and its address. A server's number, the one a `moved` or a `Dropped` target names (SHAPES 7.5), is its place in that record. The record only grows: a removed member keeps its place, marked gone, so a number never names two machines *(reasoned)*. A client learns the record with the resource check's answer and from the home log (2.13).

**Node's view.** `NodeOpts.members` becomes the machines the settings name (the `rendezvous` list, or `hosts`). Node keeps a table of the machines it knows (peer id, member name, disk id, address, link, and whether each said it is draining or retiring), fed by `HELLO`, the members records it applies and the directory's listings. A link to a machine that holds no group with this server is dialled only when a leader asks to reach it (2.5), and closed when no group needs it and no directory link rides it.

**Pings say who is leaving.** A ping gains two flags, draining and retiring (`meta-members.1`, `planner-hints.6`). Any frame from a peer is a sign of life, not only a ping (`link-pings.2`); a peer silent past `evict.after` is gone to this member (`link-pings.3`); the mark clears as soon as it answers again (`link-pings.4`). Gone is a fact Node keeps by peer, from the ticks and the frames it already sees; `io` adds nothing for it *(reasoned)*.

**Health.** Each machine Node knows, its link, when it was last heard from, gone or not, draining or retiring.

### 2.2 The home group and its records

**What it holds** (SHAPES 8, closed by section 3.3): the members record (2.1); the settings record (the first open's options, the allowed code hashes, the write gate); the slot table, fixed at founding in slice 2; one group record per group (its config as peer ids, its leader as a hint, its incarnation, its placement and its preferred member); the resource's version. Founding writes all of them in the home group's first entry (`genesis-conditional-create.4`; 2.3).

**Every copy of every group keeps them** (`home-records.1`). A server applies the home log's system records into a small table beside each resource, `home.rs`. A server that holds one of a resource's groups but no copy of its home group keeps a log-mode reader on the home log, as a deriver's reader is (server/DESIGN.md 2.11), from its last applied record; with three machines every server holds the home group, so the world's first configurations do not reach this path, and 5.1 adds one that does.

**Any copy hands a client its last known records, even while the home group is down** (`home-records.2`): the resource check's answer carries them from that table, and a stale one is corrected by a `moved` answer.

**A group record is written again until it matches** (`meta-directory.1`). After each config entry of its group commits, and at each tick while it differs, the group's leader compares its committed config with its group record in the home table, and proposes the record to the home group's leader when they differ (an own ask of call 1's kind, routed to the home group). The proposal can be lost; the comparing never stops while the leader leads. A removed copy deletes its group's files only once the group record shows the config without it (`meta-directory.4`).

**If the home group has no majority**, the other groups still heal and take writes; only their records wait *(reasoned; LAYERS 8.4)*.

**Health.** Each resource's home records as this server holds them, the index they stand at, and each group record that differs from its group's config, with how long.

### 2.3 Founding with a candidate id

LAYERS 8.2 has the steps; slice 2 builds them as written there, with the store a folder on one box (`store-calls.1`, `genesis-conditional-create.7`).

1. The opener checks the options (L4).
2. Its dir holds no id for the name, so it writes a candidate id, 16 random bytes, to `resource-<name hash>-<epoch>`, and flushes it (`genesis-conditional-create.2`).
3. It asks the store to create `(project, name) -> candidate`, only if absent (`.1`). The store is the API's `object` setting, `.fero/<project>/objects` on one box by default *(checked: API.md on the `design` branch, the config table)*. On one box it is a folder and the create is an exclusive file create, `O_CREAT | O_EXCL`, written whole and flushed, then the folder flushed (`store-calls.1`); an `object` naming a store across machines is refused `config` in slice 2 (1.4).
4. On the answer, or after a restart, it reads the stored id. If it is its candidate, it founds (`.3`). If not, it drops its candidate, adopts the stored id, keeps it in its dir and joins as a copy through healing (`.5`, `.6`).
5. The founder makes the home group with itself as the only voter. The first entry holds the id, the settings record, the seed rows, the slot table for every group the size hint asks for, and a first placement naming the founder alone (`.4`). Each other group the size hint asks for is made by a group record in that first entry, naming as first voter the listed machine that is first voter or preferred member of the fewest groups (`growth.5`); at founding that is the founder. Each such group opens only its own share of the slot table by an entry in its own log, which also applies the seed rows of those slots, before its first write (`.8`).
6. Growth takes it from one voter (2.4).

**Where each step runs.** Steps 2 to 4 touch the disk and the store, so they are `io`'s, done off the kernel thread by the store thread (a small thread of its own, `store.rs`); Node takes the answer as an input and does steps 5 and on. A server's open of a name it has no copy of is therefore a line call that may wait on the store; the main thread's `fero(name)` answers when the resource is open, as slice 1's open does.

**What changes from slice 1.** A resource's id is no longer a hash of the project and the name (`kernel::resource_id`), so two lives of a resource with one name have different ids. Slice 1's fixed founding of two groups on every server goes, and with it the world's fixed layout; `#sessions` is founded the same way, by the first server that needs it (the stand-in V5-61 allowed until the founding slice, STATUS Next item 1 (b), closes here).

**Health.** Each name being founded: which step it waits on, and how long.

### 2.4 Growth from one voter

LAYERS 8.2 step 9 and E-59, as the five `growth` rules say. A group whose stored placement names fewer than three machines writes a placement of three, or of every listed machine while fewer are listed, and writes it again as machines come, keeping its voters (`growth.1`). While it has one voter it adds the other placed machines as learners and stays at one voter while they catch up. Once both hold the commit index and answer now, the leader promotes them back to back (`growth.2`, `learners.3`): the group has two voters only for that moment. A group left at two voters with fewer than three live candidates, and neither retiring, makes one voter a learner again, unless the resource has only two machines (`growth.3`). A learner that is gone to the leader is dropped from the config (`growth.4`).

**Where it runs.** In the kernel, in `heal.rs`, as part of each group leader's step: after each committed config entry, at each tick, and at each fact about a machine (a link up, a link silent, a directory listing), the leader reads its group's state and proposes at most one config or placement entry, and none while one is in flight *(reasoned; one change in flight is Raft's own rule for simple changes)*.

**Answering now.** "Answers now" is a fact the leader's Raft copy already holds: a follower whose progress is recent-active and whose last answer came within one heartbeat interval *(reasoned; the port's `Progress::recent_active` is reset each election timeout, which is too coarse alone)*. The page's pick: an answer within two heartbeat intervals, counted by Node from the `APPENDED`s it steps in.

**Health.** Each group's voters, learners, placement and preferred member; for a learner, how far behind it is; any change in flight and since when.

### 2.5 Healing

LAYERS 8.4 has the steps; E-52's fixes 6 to 8 are rules here. Each group heals on its own, by its own leader, with nothing shared but the machines and the directory.

1. **A placed machine is gone to the leader, or said it is retiring** (`healing-self.15`, `meta-members.2`), or a planner's gone hint names it while the leader's own link to it is down (`planner-hints.1`, `.2`).
2. **The leader picks a machine** not already placed, among the quieter of the machines it knows from the directory, and only one its own link has reached within `evict.after` (`healing-self.16`, `.19`). To use a spare it first dials it (`.17`), and the spare's `HELLO` and pings must say it is not retiring and can run an allowed code hash (`meta-catalog.3`; 2.14).
3. **It writes the new placement into the group's log** before any add (`.15`). A place hint writes the same entry (`planner-hints.5`).
4. **It adds the machine as a learner** by a config entry (`.1`, `.2`).
5. **The learner catches up**: a snapshot and the tail, under the byte rate (2.10).
6. **It promotes the learner from three voters to four**, only once the learner holds the commit index and answers now (`.3`, `.4`, `.5`, `.14`, `learners.3`).
7. **It removes the gone voter from four to three** (`.6` to `.9`), or, for a surplus voter the placement leaves out, only once the voters left answer and hold the commit index (`.10` to `.13`).
8. **Its group record differs from its config, so it writes the record again** (`meta-directory.1`; 2.2).

A resource with two or more groups keeps no standbys (`healing-self.20`). A member loads at most two snapshots at a time and refuses a third with a named answer (`.18`; 2.10).

**Where it runs.** `heal.rs`, the same step as growth (2.4), with one change in flight at most. A dial (step 2) is an effect `io` carries out by its link threads; its answer is the link coming up, or not, within a dial's time, an input. A pick reads only what Node knows: the machines, their loads as their directory entries carry them (2.13), their links and their pings.

**Health.** Each group's heal: what it waits on (a pick, a dial, a learner catching up, a promotion's answer, a removal), the machine, and since when.

### 2.6 The hand-back and lead hints

LAYERS 8.5 step 11 and E-53, as the six `handback` rules say. Once a group's preferred member has been live and caught up for `settle.ms` (30 s by default), it asks the group's leader for the leadership, and the leader hands it over by a transfer (`handback.1`), only to a voter (`.2`). A member pulls back at most 4 at a time, busiest groups first by recent writes (`.3`); a transfer not won within `election.ms` plus jitter frees its place (`.4`). A group's preferred member is picked again only once it has left the group's stored placement (`.5`), and then it is the first voter the placement names (`.6`).

A lead hint moves leadership at once by a transfer and sets the preferred member, so the hand-back does not undo it (`planner-hints.3`, `.4`). No hand-over, hand-back or lead hint moves leadership to a machine that says it is draining or retiring (`planner-hints.6`).

**Where it runs.** The ask is the preferred member's, from its own Node, at a tick; the transfer is the leader's, in `heal.rs`. Slice 1 built the transfer for a test setting (`Dials.transfer`, SHELL 2.6); slice 2 uses the same path, and the test setting stays.

**Hints.** A hint (gone, lead, place) reaches a server as a line call from its main thread, `server.hint(...)` on the handle `fero.server` gives; the platform's agent calls it. Its name and shape are users' to read, so they are an owner point (7.3 item 3). Each server routes a hint to the leaders of the groups it names.

**Health.** Each group's preferred member, whether a hand-back is waiting or in flight, and the cap's count.

### 2.7 A clean stop, a drain and a leave

LAYERS 8.9. **A drain** is a stop that will come back (a roll, a restart): the server says draining in its pings, hands every group it leads to a caught-up voter by a transfer, stays a voter, and exits (`clean-stop.7`). A write caught in a hand-over is refused at once with the target's name, never dropped (slice 1's `moved`). **A leave** is for good: the server says retiring first, before anything else (`meta-members.1`); every group it is in heals around it (2.5); it exits only once, in every group, the voters left have the new config, can commit without it and hold every committed entry (`clean-stop.2`). At `leave.ms`, a leaver that nothing can carry a group without stops as a crash would and that group waits for its restart; otherwise it waits while a hand-over can still finish (`.3`). A retiring voter that no spare can replace stays in the config, absent, until a spare shows up (`.1`). An only voter that retires first promotes a caught-up learner, hands over, and is then removed from two voters (`.4`). A leave that cannot finish at `leave.ms` because a voter is dead has the group's leader remove the dead voter first (`.5`). A leader that has appended its own removal takes no new write (`.6`).

**What starts each.** Ctrl-C runs the same clean stop as `destroy()` on every handle, unless `signals` is false (`open.7`): on a server process that is a drain. `stop({ leave: true })` on the handle `fero.server` gives is a leave; its option's name is the owner's (7.3 item 3).

**Health.** A server draining or leaving: each group it still leads or is in, and what each waits on.

### 2.8 The watchdog

The kernel thread knows when the main thread last took: every take is a line call. A main thread that has not taken for the watchdog's wait (a dial, 2 s by default *(a guess, fixed at G12's frame)*) while a call, an app-rule write or its notices wait is unhealthy. Then:
- a leader hands each group it leads to a healthy follower that holds every entry, by a transfer, and leads on if there is none (`watchdog.1`);
- the server refuses every leadership: a transfer, an election and a hand-back (`.2`);
- its `APPENDED`s carry the bit that says so, so a leader knows which followers are healthy (`.3`);
- a deposed leader drops the results its main thread sends late (`.4`).

A plain write, judged in Rust, goes on through the stall; a call or a write with an app rule is answered `busy` when every server the client tried has a stalled main thread (`error-shape.4`).

**Where it runs.** `watch.rs` in the kernel, at each tick, from the line calls' times it sees. Refusing an election is a vote refused and a campaign not started; refusing a transfer is a `TIMEOUT-NOW` dropped. Both are Node's around the port, not changes in it *(reasoned)*.

**Health.** The main thread's last take, healthy or not, and the groups handed away for it.

### 2.9 Quiet groups and idle cost

A leader makes its group quiet only when no write, read or change is in flight and none came for two ticks, and only once every live voter holds its commit index (`quiet-groups.1`, `.2`). It sends `QUIET` with that index and stops sending for the group (`.3`). A follower told so stops its election timer only if it holds the index; if not, it asks the leader to wake the group (`.4`). Any write or read index wakes a quiet group before it is handled (`.5`). A quiet follower whose link to the leader is silent for `election.ms` wakes the group and may stand (`.6`). When a link comes back, each side reports its log ends for the groups the two share, and the leader wakes any group whose follower is behind (`.7`). On a quiet group, a voter counts as heard by the leader while its link pings answer (`raft-prevote-checkquorum.7`). A small or sleeping project's groups run a smaller `election.ms`, so it takes writes within 1.5 s of waking (`small-project-timers.1`; DEP-04).

**Where it runs.** `quiet.rs` in the kernel. A quiet copy is not ticked: Node skips its `RawNode::tick`, so it sends no heartbeat and runs no election timer. Waking ticks it again. Two seams in the port (1.2): the leader's check that a majority is active, which must count a quiet voter whose link pings answer, and a quiet follower's timer, which must start again from a fresh count on waking so it does not stand at once *(reasoned; both are fields the port already holds, set from Node)*. If either needs more than setting a field from outside, it is an owner point, since the port's mutant score rests on the port as etcd wrote it (7.3 item 6).

**PERF-12** is this section's pin: 2,000 idle groups in one process send nothing of their own and use at most 1 % of a core (5.3).

**Health.** Each group quiet or awake, and since when.

### 2.10 Snapshots, group segments and the trim

**Why now.** Slice 1 keeps every row of the journal for ever (SHAPES question 3), and a copy that restarts replays all of it. Slice 2 adds a new copy that must catch up from far behind (2.5), so it needs snapshots, and the journal must stop growing.

**Group segments** (`journal.9`, by card 0003). `io`'s group segment writer copies each group's entries out of journal rows a flush has covered into that group's own files, with an index by entry, and flushes them (`groupseg.rs`). The journal is cut short only once the group segments that cover the cut part are flushed (`journal.10`), and only past the recorder's window (`input-recorder.4`). So the journal holds only the recent rows of every group, a quiet group never holds the journal back, and a reader below the ring reads a group's segments, as Node's read-backs do now from the journal (SHELL 2.6).

**A snapshot is cut** at an index the copy has applied (`raft-snapshot.1`), from the kernel's row store, as key, version and bytes under a format id, never through `data` (`row-store.5`), with the group's judging state beside the rows: slot sequences, the stream tables (high marks, kept answers and floors), the fence table, caller keys and the last writer time (`judging-state.1`). The kernel walks the rows as of a cut at that index (ROWSTORE part 3), a bounded number of rows a step, and hands each piece out as an effect; `io`'s snapshot thread writes the pieces to a `.part` file, flushes it, renames it and flushes the folder, and tells the kernel, an input. **When.** A copy cuts a snapshot when its group's log since the last one passes a size (a dial, 64 MiB *(a guess)*), or when its group holds the journal back past a size, or when a learner needs one.

**The trim.** Only once the snapshot is on disk does the copy let Raft's storage drop log below it (`raft-snapshot.4`, `.5`), and only when the resource's history setting allows it (`tier.8`). A group segment or snapshot file is deleted only when no log entry, reader or pin still names it (`tier.10`). A reader below what a copy keeps is told so and never skipped ahead (`subscribe.8`): a copy that lacks the next record answers `END`, and only the leader of the group that holds the slot answers `expired` (`subscribe.9`); a reader treats its subscription as expired only when that answer came from a server (`subscribe.21`), and `expired` ends it (`subscribe.22`). Slice 1's client and deriver already read `END` and `expired` (client/DESIGN.md 2.10, server/derive/DESIGN.md); slice 2 makes a server send them for a trimmed log.

**Sending a snapshot.** A leader whose follower needs an entry it has dropped sends its newest snapshot (Raft's own rule, `raft-snapshot.6`, slice 1's). The port asks the storage for a snapshot; Node's storage answers with the snapshot's head (index, term, members) and `io` streams the file's bytes as `SNAPSHOT` chunks of 64 KiB or less on the member link, queued behind live frames under a byte rate (`bulk-rate-cap.1`). The follower writes the chunks to a `.part` file, checks the whole file's checksums, flushes and renames it, and only then hands it to Raft (`raft-snapshot.8`); the kernel loads it into the row store in bounded pieces a step, with its judging state, and resets its fold, config and commit from it (`raft-snapshot.10`, slice 1's). A member loads at most two snapshots at a time and refuses a third with a named answer (`healing-self.18`).

**Boot** loads each group's newest snapshot, then replays its group segments and the journal above it (LAYERS 8.5 steps 4 and 5).

**The byte rate.** One rate a process for bulk bytes, on the link and on the disk (`bulk-rate-cap.1`): a catch-up, a snapshot install, a roll's catch-up. Its number is a dial; LAYERS' owed run of a 4 MB catch-up beside live writes, with and without the cap, sets its default (5.3).

**Health.** Each group's newest snapshot and its index, the trim floor, the journal's size and what holds it back, snapshots in flight both ways.

### 2.11 The disk's reserve and a full disk

A reserve segment of at least 1 MiB is kept for removes, votes, member changes, hand-overs and retention marks; data never writes into it (`journal.13`). A segment opened from the reserve is marked, so data cannot ride in behind the record that opened it (`.14`). Data writes are refused `disk-full` while free space is below the reserve plus room for one snapshot, and are taken again as soon as space is freed, with no operator step (`.15`). At 80 % of a disk the process shows a health row and prints one line on its error stream that names the limit and the fix (`.19`).

**Where it runs.** `io`: the segment maker keeps the reserve made ahead, as it keeps the spare (SHELL 2.3); the journal thread reads free space once a round (`statvfs` through `nix`'s `fs` feature, which `io` already takes) and posts it to the kernel with the durable mark; the kernel refuses a data write while space is short, as `too-large` is refused now. `disk-full` is a refusal code SHAPES 11.7 has *(checked)*.

### 2.12 A bad batch, and repair from a peer

A copy that reads a batch whose checksum fails below the tail marks it bad and keeps the mark until the batch is repaired (`disk-incarnation.1`); the mark is in the group's `bad` file, flushed. A copy with a bad batch grants no vote and does not stand (`par-repair.1`, `.2`). It repairs a bad batch only from a peer whose commit covers it and whose own copy of it is good (`.3`, `.4`), copying the whole batch and checking its checksum before it keeps it, whether the answer comes once, late or twice (`.5`), and it clears the mark only after the good batch is written and flushed (`.6`). The messages are `REPAIR` and `REPAIRED` (SHAPES 7.4).

**Where it runs.** Boot finds bad batches in the journal and the group segments (slice 1b's boot already taints a bad row with whole rows after it, SHELL 2.5); a read-back that finds one later is an input too. The marks and the repair's steps are the kernel's (`repair.rs`); the write and its flush are `io`'s. The model owed is `par` on batches, with a damaged header, with a voter change, on one journal per process, with `REPAIR` and `REPAIRED` lost, late or doubled (LAYERS 1.6; 5.2).

**What it closes.** STATUS's open point that a zeroed hole inside the journal's unflushed tail taints a copy (Next, the point found at slice 1b's journal) closes with repair *(checked: STATUS Next)*.

### 2.13 The soft directory, and finding a resource

**What it is.** A table, kept in memory, of who holds which resource: each entry the project, the resource's name and an address, made by an announcement and dropped with the announcer's link (`soft-directory.1` to `.5`, `.11`, `.12`). It decides nothing: a client checks every address it is given against the resource itself (`.8`, `.13`).

**Who hosts it.** On each machine one server hosts the directory, at the box's `rendezvous` address; when it stops, the other servers on that machine try to host it after a short random delay, until one does (`.6`). Across machines every server links and announces to every directory the `rendezvous` list names, the seeds (`.7`). A server announces each resource it holds a copy of, and itself as a machine with its room and the code it can run (`.1`, `.2`), again on every new link to a directory (`.3`), and takes an entry back as soon as it stops holding that copy (`.5`). An entry lives only while its announcer's link lives, or until it is silent for 20 of the host's beats (`.4`).

**The crate.** `directory`, `no_std`, no I/O, on `wire` and `rule`: one table, its inputs (a link up and down, an announcement, a withdrawal, a lookup, a tick) and its outputs (an answer, a listing). `io`'s directory host runs it on a thread of its own, listening at the `rendezvous` address; the world runs it inside the simulator. A leader asks its local directory for machines (2.5) over the same messages a client uses.

**Finding.** A client reads its `rendezvous` setting, asks a directory for an address of `(project, name)`, asks again after a growing delay while nothing is found and never gives up (`.10`), dials the address, and keeps it only if the resource check names the same project and resource (`.8`). It takes the resource's id from its first check and holds every later link for that resource to it (`.13`). It learns the members, the slot table and the leaders from the resource itself, learns them again when they change, and asks the directory again only once every member it learned has failed, while still trying them (`.9`).

**What changes for slice 1's client.** It is given the project's `hosts` today (`fero.connect(project)`). In slice 2 it asks the directory at `rendezvous` by default; with the directory off, `hosts` still works, and a client given one server's address finds the others through the members record.

**Health.** The directory this server hosts, if any: its entries and links; this server's own announcements and which directories hold them.

### 2.14 Settings, versions and a roll

**Settings.** A later open whose options differ from the resource's settings record is refused, naming the difference, unless an alter in progress allows its code hash (`meta-catalog.1`). An alter changes the settings record online, by an entry in the home log; a roll adds the new code hash first and removes the old one only after the roll (`.2`). A server becomes a copy of a group only if it can run one of the allowed code hashes, checked when it joins and by healing (`.3`). While the write gate is read-only, every group refuses every write, with the reason (`.4`). Each group takes up a settings version only once the home log has committed it, by an entry in its own log, and an alter is answered only once that entry has committed in every group (`.5`).

**Versions.** A resource's version is raised, by a home log entry, only once every copy of its groups runs a kernel that can speak it (`cluster-version.2`); a server that cannot is refused as a copy, when it joins and at the resource check (`.3`); once raised past a format change, it is never lowered (`.5`).

**Fold version.** Each group's log holds a committed entry naming the fold version in force from that index (`fold-version.1`), which names fero's way in too: the kernel's apply, the fold library and the seam's repairs (`.3`). A copy never folds an entry under another version (`.4`), refuses to serve a group whose version it cannot run (`.5`), and a roll raises it only after every copy said it can run it (`.6`). A copy whose `data` or Node.js version would fold a record differently is refused before any copy stops, and the refusal names the pair (`.7`).

**A roll** (DEP-01, OPS-05): each server in turn drains (2.7), restarts on the new build, catches up, and is handed its leadership back (2.6). The test is J's four-roll test, three copies onto new code in 10 s or less, with no failed call, no lost or doubled write, and a client paused for at most one hand-over; and a roll across two kernel builds as a test of the mechanism (5.3).

**What a code hash is in slice 2.** The design record says a code identity hashes the whole bundle: the app's modules, the lockfile, Node.js's major version and `data`'s build (NOTES 40, slice 2) *(checked)*. Which files make the bundle is something users meet when a roll is refused, so it is an owner point (7.3 item 4).

### 2.15 The recover command

For a group that has lost its majority for good (F-12, V5-26). The command lists the writes that may be lost before it changes anything (`recover.1`); refuses while any voter it would drop still answers (`.2`); and restarts the group on the copies that answer, from the longest log any of them holds, as a new config (`.3`). It raises the group's incarnation in its record, and for the home group in its own log and in what its members say on a resource check (`meta-directory.2`). A copy that sees a higher incarnation for its own group stops and comes back as a new copy (`.3`). Every resource check carries the home group's incarnation, so an old home copy that returns learns of a recovery from any member that has read it (`.7`).

**Where it runs.** The listing and the refusal are the kernel's on the server the operator asks (a line call); the restart is a config forced on the copies that answer, by Node, from a recover record. In slice 2 it is a call on a server's handle, `server.recover(name, group, { list })`, with no command line tool (pick 16); its name and output are users' to read (7.3 item 2).

### 2.16 The read-again item

When a group's notices that the main thread has not taken pass a set number of bytes, the kernel drops that window's notices and its take gives one read-again item naming each row the window changed once, which `data` reads again (`row-store.8`). It replaces slice 1's one allowed stand-in, the kernel's pause past the set size of notices (STATUS Next item 1 (a); SHELL 2.8; ROWSTORE 5), which closes here. The item is a take kind of SHAPES 10.3 (3.6).

### 2.17 Health in full

OPS-02: this is the first slice where things fail, so every wait shows its reason, and what the native threads are doing is in health and on the tape (BUILD 3.5). Health (call 4, SHAPES 10.5) gains each mechanism's rows named in 2.1 to 2.14, and each of `io`'s threads: what it is doing, and how long it has waited on what. Each row is checked by a test that makes its wait happen and reads it back (5.1).

### 2.18 The healing example

`examples/02`: four servers on loopback and one client, each a terminal. `node examples/02/check.ts` starts three servers and the client, founds `orders` from the first open, starts a fourth server as a spare, kills one of the three for good (its dir wiped) and checks that the spare takes its place in every group, the client's total never slipping; then kills a leader, starts it again with its dir, and checks that its leadership is handed back after `settle.ms`; then drains a server (Ctrl-C) and starts it again, with no failed call. It ends `ok`. `settle.ms` and `evict.after` are short in the check, by its settings, so it runs in under a minute *(a guess)*.

## 3. Bytes

Every shape here goes into SHAPES first, as a draft edit at step G0 with its layout, and its golden files come with the step that first writes it (section 6). SHAPES is fixed for the build at slice 1's end with a list of fields left open (SHAPES 0); each below is on that list or is new. A change to a field slice 1 fixed is a card (BUILD 4, gate 3), and none below needs one *(reasoned; G0 checks each against the fixed list)*.

### 3.1 The dir (SHAPES 6)

- **The group's files** (1.3): a group segment (its rows as 6.3's, with an index by entry at its end), a snapshot (SHAPES 9), a part file, the bad marks. Each gets a file kind in 11.4. Closes SHAPES question 3's names.
- **The reserve segment**: a journal segment made as the spare is, named `reserve-<epoch>` (`journal.13`). Closes question 3's last name.
- **The boot record's field 4, the peer id**, is now made from the member name and the disk id (2.1). Closes question 5 for the dir.
- **The resource id file** (6.1): its bytes, a candidate or an adopted id and which (2.3). Closes question 16's part for it.
- **The store's id object**: one file a name in the `object` folder, the id and the project, written whole before it is named.

### 3.2 The link family (SHAPES 7.3)

- **`HELLO`** gains the disk id, after its member name.
- **`PING`** gains two flags: draining and retiring (2.1).
- **The directory's messages**: `ANNOUNCE` (a resource held, or a machine with its room and code hashes), `WITHDRAW`, `LOOKUP` (project and name, or machines), `LISTING` (the addresses found). They ride member links to a directory and a client's link to a `rendezvous` address. New verbs in 11.1.

### 3.3 The Raft family (SHAPES 7.4)

- **The peer ids** in every verb are 2.1's. Closes question 5.
- **`SNAPSHOT`**: the head (last index and term, the members at that index, the file's size) on the first chunk, then chunks of 64 KiB or less, each with its place in the file. Closes question 22's verb.
- **`QUIET`**, **`REPAIR`** and **`REPAIRED`**: as SHAPES 7.4 drafts them. Closes question 11 for them.
- **`APPENDED`** gains a flag bit: the follower's main thread is not healthy (`watchdog.3`; 2.8). Raft's own fields are unchanged.
- **A config entry**: Raft's own entry of type 2, a simple change, one peer added as a learner, promoted, or removed (the member change body of SHAPES 5.3). Closes question 11's body.

### 3.4 System records (SHAPES 8)

The home log's records (2.2) and every group's settings and fold version records (2.14), each a kind 4 record with its first body byte saying which (SHAPES 11.11): members, settings, slot table, group record (config, leader hint, incarnation, placement, preferred member), version, settings version taken up, fold version, recover. Closes question 13 but its move entries (slice 3).

### 3.5 A snapshot (SHAPES 9)

Field 8, L2's tables (`judging-state.1`): slot sequences, each stream's high mark, kept answers and floor, the fence table, caller keys, the last writer time, each a block with its own checksum as the rows' blocks. Closes question 22's tables. The rows are in key order within each slot, so two copies' snapshots of one index are byte for byte equal *(reasoned; the `snapshot-equal` monitor, 5.1, holds it)*.

### 3.6 Across the line (SHAPES 10)

- **Calls**: `hint` (2.6), `recover` (2.15), `stop` with a leave flag (2.7).
- **A take item**: the read-again item (`row-store.8`; 2.16).
- **Health** (10.5): each row of 2.1 to 2.17.
- **The tape** (10.4): each new input (a dial's answer, a snapshot written, a snapshot chunk received, free space, a store answer, a directory message) is a tape kind, so a real life replays as slice 1's do (RECORDER).

## 4. Rules

Each slice-2 record, its section here and its step, is a table this page gains at G0, as SHELL 4 has for slice 1b, checked by the ledger gate (every id a page names exists) and by `rule-scan` once code carries the markers. Three things the table must hold:
- **Every record has a step** of section 6, or is moved by a card.
- **Each record says where its code lives**: the kernel, `directory`, `io`, or the TypeScript, as 1.1 maps them.
- **Each record that can be switched off has a named test that turns red** (T4, BUILD 4.3), at 85 % for the slice.

## 5. Tests

### 5.1 The world

The full-stack world (slice 1's `sim` and `world/`) is where slice 2 is checked first, as slice 1 was. Each configuration and monitor below is written, and seen red on its planted mistake, before the code it checks (BUILD 3.2's "monitors first").

**What the world gains.** Machines become a set that changes: a machine may start late (a spare, or a joiner), die for good, have its dir wiped and start again as a new peer, drain and come back, or leave; the store's folder and the directory host are world services, the directory run by the `directory` crate's own code; snapshots, group segments and the trim run with a small size dial so they happen in every seed; hints come late, twice and out of order (DEP-17).

**New configurations** *(names a guess, fixed at each step's frame)*: `grow` (founding from one voter, machines arriving one by one), `heal` (four machines, one killed for good), `wipe` (a dir wiped and its machine started again), `hints` (gone, lead and place hints, stale, doubled and reordered), `drain` and `roll` (clean stops and a roll through every machine), `quiet` (idle groups going quiet and waking), `trim` (snapshots, installs and the trim in every seed), `repair` (a bad batch, with `Rot`, repaired while a voter changes), `homeless` (a machine holding a group but not the home group), `dirhost` (the directory's host dies). Every slice-1 configuration keeps running and green; their seed lines move at the steps that change founding and ids, and each move is named in its commit (gate 6).

**New monitors** *(the builder's list; each holds named records)*:
- `voters`: once calm, each group's config equals its placement, and a group rests at two voters only while its resource has two machines (`growth.*`, `healing-self.*`).
- `one-change`: at most one config or placement entry in flight a group.
- `promote-now`: a promoted learner held the commit index and answered within the window (`healing-self.14`, `learners.3`).
- F-02 and F-04 over every heal: every acknowledged write applied once on every copy, and nothing seen undone.
- `snapshot-equal`: a loaded snapshot's rows and tables equal the source copy's at its index, byte for byte.
- `trim-safe`: no log dropped above a flushed snapshot, and no file deleted that something names (`raft-snapshot.4`, `.5`, `tier.10`).
- `bad-batch`: a copy with a bad mark neither votes nor stands, and clears it only after the good batch is flushed (`par-repair.*`).
- `directory`: a client never takes another project's or resource's copy for its own, and finds a live copy whenever the directory lists one (E-51's D1 and fix 2).
- `record`: each group record equals its group's config within a bound once calm (`meta-directory.1`).
- `handback`: once settled, each group's preferred member leads it, with at most the cap's transfers in flight (`handback.*`).
- `quiet`: a quiet group sends nothing but pings, and a write wakes it before it is judged (`quiet-groups.*`).
- `watchdog`: a stalled main thread leads no group past the watchdog's wait plus a hand-over (`watchdog.*`).
- `incarnation`: no copy under an old incarnation serves after it saw a newer one (`meta-directory.3`).

**The sweep** (S8) gains the new configurations, 1,000 seeds each green, and the T4 tally gains slice 2's switched records.

### 5.2 Models

Before any slice-2 model's result, card 0003's question 5 says how DEV-03 counts. Each model's reading (bounds, mutants, the count) is written before its run. Owed by slices.json and BUILD 3.5:
1. **E-51, E-52 and E-59 as monitors on real code**: the world's `directory`, `voters`, `promote-now` and `record` monitors carry their properties (5.1).
2. **GROUPS 4.2 models 1 to 3**: models/founding already holds them at 90 % of its planted mistakes (slice 0) *(checked: slices.json, slice 2's models)*; slice 2 runs it again on the design as this page builds it, with the store's create and the candidate.
3. **Founding with the directory**: E-51 took founding as one atomic step and modelled no dials or hints; this model takes LAYERS 8.2 step 9 with the directory, the dials and the hints.
4. **A clean stop behind a partition**: `clean-stop.*` with a leaver cut off from part of its groups.
5. **Many elections at once after a crash**: a machine that leads many groups dies; every group elects, with the hand-back's cap and the watchdog.
6. **The row store's window mark** (moved here from slice 1 by V5-58), with its three planted mistakes, before any thread but the kernel's reads the row store. This page keeps every read on the kernel thread (pick 8), so the model gates no slice-2 code, and runs as placed.
7. **`par` on batches** (LAYERS 1.6, owed): a damaged header, a voter change during a repair, one journal a process, `REPAIR` and `REPAIRED` lost, late or doubled.

The models need TLC (`TLA_JAR`), which this box does not have yet; the first model step fetches it from the TLA+ tools' releases.

### 5.3 Pins

Every frame below is written before its first run, on this page at its step, and judged on the laptop; cloud numbers are provisional (V5-41, V5-47). Every earlier pin runs again at the slice's end.
- **PERF-12**: 2,000 idle groups in one process send nothing of their own and use at most 1 % of a core; idle frames at most one ping a member pair a `ping.ms`.
- **OPS-02**: a health test per failure (2.17).
- **OPS-05**: a roll across two kernel builds, as a test of the mechanism.
- **F-12**: the recover command (2.15).
- **Recorded, no bar id**: the time from a death to a healed group; restart time.
- **DEP-01**: three copies roll onto new code in 10 s or less, with no failed call, no lost or doubled write, and a client paused for at most one hand-over (J's four-roll test).
- **SC-11, as far as slice 2 reaches**: a quiet group sends nothing, and idle groups cost under 1 % of a core (PERF-12). Its project clauses wait on card 0003's question 4.
- **SC-13, as far as slice 2 reaches**: a resource created within C + 10 ms, a cold one opened within 5 ms, an idle one at 2 KB or less on each member that holds it, sending no frames of its own. Its drop and limit clauses wait on card 0003's question 2.
- **The byte rate's run** (LAYERS 1.6, owed): a 4 MB catch-up beside live writes, with and without the cap; it sets the cap's default.

### 5.4 Gates

The twelve gates of the project's instructions run as before, on every change. Slice 2 adds: the new configurations green on seeds 1 to 200, twice with the same lines; the `directory` crate's event table and its markers' bites; each model's run by its reading; `io`'s new tables (the store, snapshots and segments under the power-cut sweep, the reserve, repair).

## 6. Order of work

**When code may start.** Pages, bytes on paper and models may start now. Code waits for the laptop's reading of PERF-08 and PERF-09's per-process half: if either misses with the whole path in place, no later slice starts, and it goes to the owner as a card (BUILD 3.4, SHELL 5.5).

| Step | What | What turns green | Size *(a guess, lines with tests)* | Waits on |
|---|---|---|---|---|
| G0 | SHAPES's draft edits (section 3); section 4's table; the other pages' edits this page makes (7.4) | `ledger-gate`; `rule-scan` | pages | card 0003 |
| GM | The models of 5.2, each with its reading written first | each model's reading | models | card 0003 q5; TLC on the box |
| G1 | The world's frame: machines as a changing set; the new configurations and monitors written, each red on its plant | the monitors' plants red; every slice-1 configuration still green | 1,500 | G0; the laptop |
| G2 | Snapshots, group segments and the trim (2.10), local only: the cut, the file, the load at boot, the trim, the journal's cut, the hard links forward | the snapshot and segment tables under the power-cut sweep; `trim`'s local half; `snapshot-equal`, `trim-safe` | 2,500 | G1 |
| G3 | The reserve and a full disk (2.11) | the reserve's table | 500 | G2 |
| G4 | Members as machines: peer ids with the disk id, `HELLO`, pings' flags, gone, the members record (2.1) | `wipe`; `raft-config.15`'s plant | 1,500 | G1 |
| G5 | The home group and its records (2.2); founding through the store (2.3); growth from one voter (2.4) | `grow`; `record`; the store's table; models 2 and 3 | 2,500 | G4, GM |
| G6 | Sending a snapshot, the byte rate (2.10) | `trim` whole; the byte rate's run, recorded | 1,200 | G2, G4 |
| G7 | The soft directory (2.13): the crate, the host, announcements, finding | the crate's table; `dirhost`; `directory` | 1,500 | G4 |
| G8 | Healing (2.5) | `heal`, `hints`; `voters`, `one-change`, `promote-now`; E-52's properties | 2,000 | G5, G6, G7 |
| G9 | The hand-back and lead hints (2.6) | `handback`; E-53's | 800 | G8 |
| G10 | Drain, leave and a roll; settings, versions and the fold version (2.7, 2.14) | `drain`, `roll`; model 4; DEP-01 and OPS-05's frames | 1,500 | G9 |
| G11 | Quiet groups (2.9) | `quiet`; PERF-12's frame; etcd's 41 files still `ok` | 1,000 | G8 |
| G12 | The watchdog and the read-again item (2.8, 2.16) | `watchdog`; model 5 | 1,000 | G8 |
| G13 | A bad batch and repair (2.12) | `repair`; `bad-batch`; model 7 | 1,000 | G4 |
| G14 | The recover command (2.15) | its table; `incarnation`; F-12's frame | 800 | G8 |
| G15 | Health in full (2.17) | a health test per failure | 800 | G8 to G14 |
| G16 | The healing example, and the TypeScript (founding's open, finding, Ctrl-C, `busy`) | `node examples/02/check.ts` ends `ok` | 1,000 | G15 |
| G17 | The slice's end: stand-ins at 0, T4, the map, the simplify review, the pins on the laptop, every earlier pin again | BUILD 3.2's "a slice is done" | pages | all |

About 23,000 lines in all *(a guess; BUILD 3.5 guessed 4 to 8 weeks)*. G2 and G3 need no change to members, and G4 needs no snapshot, so G2 to G3 and G4 can run side by side; G7 and G13 can run beside G5 and G6.

## 7. Risks, open points and owner points

### 7.1 Risks

1. **The world's rewrite is the largest piece.** Slice 1's world holds its servers fixed; making them a set that changes touches every configuration. G1 keeps every slice-1 configuration green before any new mechanism lands, and names each seed line that moves.
2. **A snapshot cut could stall the kernel thread.** It is cut in bounded pieces a step (pick 8), with a counted pin on rows a step; the kernel's step at the 99th percentile while a snapshot is cut is recorded beside slice 1's (PERF-08's split).
3. **The port's two seams** for quiet groups (2.9) could break etcd's files or weaken the port's mutant score. Each is one field set from Node; if more is needed it goes to the owner first (7.3 item 6).
4. **Ids move.** Founding through the store gives each resource a random id, so every trace hash and seed line moves once, at G5. Slice 1's dirs (no user holds one) are refused `dir-version` by a slice-2 build *(reasoned; no release has shipped)*.
5. **Budget.** Slice 2 starts one record under its cap (1.1). A rule this page finds it needs is a card.

### 7.2 Open points (the builder's; each says when it closes)

1. **The hard links forward** (1.3): that a paused old holder cannot touch a linked file, held by the lease table's rows with a paused holder and a power cut at every disk call. Closes at G2's frame.
2. **"Answers now"** (2.4): two heartbeat intervals, read from the `APPENDED`s Node steps in. Closes at G5's frame, against E-52's 13-step trace.
3. **When a snapshot is cut** (2.10): the log's size since the last, the journal held back, a learner's need; the dials' first values. Closes at G2's frame.
4. **The watchdog's wait** (2.8): 2 s *(a guess)*. Closes at G12's frame; if users set it, its name is the owner's (7.3).
5. **A server holding a group but not the home group** (2.2): its log-mode reader on the home log. Closes at G5, with `homeless`.

### 7.3 Owner points

Each goes to the owner at the step that needs it, in plain words, not before:
1. **Card 0003's five questions** (open; before slice 2's code).
2. **The recover command's surface** (2.15): `server.recover(name, group, { list })` in slice 2, and what its listing says. Users read it. Before G14.
3. **The hint call and the leave option** (2.6, 2.7): `server.hint(...)` and `stop({ leave: true })`. Users, and the platform, call them. Before G8.
4. **What a code hash covers** (2.14): which files make the bundle a roll compares. Users meet it when a roll is refused. Before G10.
5. **Any rule this page finds it needs** (7.1 item 5): slice 2 is one under its cap.
6. **The port's seams** (2.9), if either needs more than a field set from Node. Before G11.

### 7.4 Edits to other pages

Made at G0, each with its reason: SHAPES (section 3); SYSTEM's slice line; server/DESIGN.md 2.4 (every server holds every group, in slice 1 only); SHELL 2.7 (member names and peer ids, slice 2's form) and 2.14 (what slice 1 leaves out, now built); client/DESIGN.md (finding through the directory); STATUS's Next (the stand-ins this slice closes: the notices' wait and `#sessions` opened by the start); CLAUDE.md's layout row.

## Sources

BUILD 3.2, 3.4 and 3.5; LAYERS 1, 2, 8.2 to 8.5 and 8.9; GROUPS 2.6 and 4.2; API.md's config table and sections 11 and 12; REQUIREMENTS (PERF-12, OPS-02, OPS-05, F-12, DEP-01, DEP-04, DEP-17, SC-11, SC-13); the design branch's E-29, E-37, E-49, E-51, E-52, E-53 and E-59; this branch's SHELL.md, SHAPES.md, ROWSTORE.md, crates/kernel/DESIGN.md 2.10, server/DESIGN.md 2.4, crates/io/src/names.rs and crates/kernel/src/consensus/mod.rs; the ledger's 137 slice-2 records.

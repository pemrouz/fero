# Groups that heal: slice 2 on paper

Shape state: **draft**. Written 2026-12-20, before any of slice 2's code, while slice 1 waits for the laptop's numbers. Its bytes go into [SHAPES.md](SHAPES.md) first, as draft edits, and the code follows this page step by step (section 6). No step of section 6 writes code until PERF-09's per-process half, which missed on the laptop, is read there again after its round of cuts (V5-63; section 6, "When code may start"). Revised the same day, before any code, with what slice 2's first two models found (models/heal-founding and models/quiet; 5.2) and with the hosting sketch's asks (spec/SHELL.md 7.2, "Found by the hosting sketch"): 2.2, 2.4, 2.7, 2.9, 2.10, 2.13, 2.14 and 7.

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

**What is whose.** Every pick here is the builder's under V5-40, logged in STATUS.md's "Decided by the builder", unless it says "the owner's". Five owner points were due before this page; they were [card 0003](cards/0003-slice1-review.md), answered on its recommended options (V5-62, V5-64). Section 7.3 lists the owner points this page finds; they go to the owner at the step that needs each, not before.

**Read with it:** BUILD 3.2 and 3.5; LAYERS (on the `design` branch) 1, 2 and 8.2 to 8.5, 8.9; GROUPS 2.6 and 4.2; the design branch's E-29, E-37, E-49, E-51, E-52, E-53 and E-59; [SHELL.md](SHELL.md) 2.3 to 2.7; [crates/kernel/DESIGN.md](../crates/kernel/DESIGN.md) 2.10; [server/DESIGN.md](../server/DESIGN.md) 2.4; [ROWSTORE.md](ROWSTORE.md) parts 2, 3 and 5; SHAPES 6, 7.3, 7.4, 8, 9 and 11.

## 0. The picks, one line each

1. **Nothing slice 2 adds runs JavaScript.** Healing, growth, the hand-back, quiet groups, the watchdog's hand-over, snapshots, the trim and repair are all the kernel's or `io`'s. The main thread sees them only as health, as a leadership change in a take, and as the read-again item (`row-store.8`).
2. **Healing's decisions live in the kernel** (no I/O, replayable), as the leader's step of each group: what to place, add, promote and remove. `io` gives it facts (a link up or silent, a dial's answer, a snapshot written) and carries out its effects.
3. **A member's Raft peer id names its disk too.** In slice 1 it is half of the member's name (SHELL pick 14). In slice 2 it is half of a hash of the name and the dir's disk id (`disk-incarnation.2`), so a server whose dir was wiped comes back as a new peer and never votes as the copy it replaced (`raft-config.15`).
4. **Config entries change one machine at a time**, with Raft's simple change and never a joint one, as healing's rules are written (`healing-self.2`, `.5`, `.9`, `.13`): add a learner, promote it from three voters to four, remove a voter from four to three *(checked: the port's `confchange` holds both forms)*.
5. **The home group is group 0, and every copy of every group keeps its records** (`home-records.1`). A server that holds a resource's other groups but not its home group keeps a log-mode reader on the home log (2.2).
6. **Founding goes through the store**, a local folder on one box (2.3). The first opener writes a candidate id to its dir before it asks the store, so a crash never leaves a name stuck (`genesis-conditional-create.2`). Slice 1's id by hash of the project and the name goes.
7. **A new group starts at one voter and grows** (`growth.1` to `.5`), with learners first and both promotions back to back, so a group never rests at two voters while a third machine exists; from one voter it promotes one learner alone only while the resource has two machines (2.4).
8. **Snapshots are made from the row store on the kernel thread, in bounded pieces a step**, from a cut at one log index (ROWSTORE part 3, which this page moves from the journal thread to the kernel's); `io`'s snapshot thread writes the pieces and flushes the file before the kernel may trim. No thread but the kernel's reads the row store in slice 2.
9. **Group segments come with snapshots**: `io` copies each group's own journal rows (its entries, its cut rows and its hard state rows, as they are) out of flushed journal rows into the group's own files, each new file starting with the group's newest hard state, and the journal is cut only below what every group's segments and snapshots cover (`journal.9`, `.10`). A quiet group never pins the journal, and no row the group needs at boot is lost with the journal's cut. A snapshot that a copy installs is a row of its own, flushed before Raft hears it is stored (2.10).
10. **A snapshot goes to a copy that is behind** in chunks of 64 KiB or less, queued behind live frames under a byte rate (`bulk-rate-cap.1`), and a copy loads at most two at a time (`healing-self.18`).
11. **A bad batch is repaired from a peer** whose own copy is good and whose commit covers it (`par-repair.*`); until then the copy neither votes nor stands.
12. **The soft directory is a `no_std` crate of its own**, `directory`, with no I/O, like `flow`: `io` runs it on one server a machine, at the API's `rendezvous` address (`127.0.0.1:3376` by default), and the world runs the same code (2.13). A server that hosts it listens on that address too, beside its member port, which `links.1`'s text does not allow: an owner point (7.3 item 7).
13. **Quiet groups stop ticking, with no change to the port.** A leader whose group has had nothing to do sends `QUIET` and stops; Node stops ticking that copy's Raft; link pings stand in for heartbeats, told to the leader's Raft as heartbeat answers that Node makes (`quiet-groups.*`, `raft-prevote-checkquorum.7`; 2.9). The quiet groups model found the first form stuck or deaf after one cut link; five fixes, all Node's, make it hold: a vote ask wakes a quiet copy, a wake keeps the group awake two ticks, a leader goes quiet only while a majority's pings answer and wakes when they stop, a follower told `QUIET` counts its election time from 0, and a quiet leader with entries to send wakes.
14. **The watchdog reads the line**: a main thread that has not taken for the watchdog's wait is unhealthy, and the kernel hands its groups' leadership away and takes no new leadership, while it still votes for others (`watchdog.*`; 2.8).
15. **A clean stop is the API's**: without `FERO_SUPERVISED` it is a leave (say retiring, hand every group away, let every group heal around the machine, then exit; `clean-stop.1` to `.6`); with it, a drain (say draining, hand every group away, stay a voter, exit; `clean-stop.7`). Ctrl-C runs it (`open.7`; 2.7). Either one first finishes the calls that went through it, and a drain with no undrained voter left to hand to does not wait for one, so a whole project drained together stops at once (2.7).
16. **The recover command is a call on a server's handle**, not a command line tool, in slice 2; the command line tool is slice 7's (7.3 item 2). A recovered group's Raft frames carry its new incarnation, and a copy drops any frame of an older one (2.15).
17. **A copy is born from a leader's first frame.** A server makes a copy of a group it does not hold only when a leader it has a link to sends that group an append or a snapshot; the copy starts with no config and takes its config from what the leader sends (2.5).
18. **Founding is on one box, joining on any.** An opener founds only when its settings name one box; on several, it finds the resource through the directory and adopts its id from a resource check, and while none is found it waits and never founds (2.3).
19. **The world grows**: spares, a machine that joins late, a machine that dies for good, a wiped dir, gone and lead hints, a drain, a leave and a roll; monitors for each written before the code (5.1).
20. **The healing example**: `examples/02`, four servers and a client. `node examples/02/check.ts` names each step in plain words as it happens: a server dies for good and the spare takes its place, the dead one returns and leadership is handed back, then a fourth server joins; it ends `ok`. Its README runs the same in terminals by hand, as slices.json's "the owner sees" says (2.18).

## 1. Where it sits

### 1.1 What slice 2 adds, by mechanism

The ledger holds 142 slice-2 records, five of them moved from slice 1 by V5-62 (card 0003's question 1) *(counted, 2026-12-20)*. By mechanism, with the section that designs each:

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
| Snapshots, group segments and the trim | `row-store.5`; `judging-state.1`; `journal.10`; `tier.8`, `.10`; `input-recorder.4`; `healing-self.18`; `bulk-rate-cap.1`; `subscribe.8`, `.9`, `.21`, `.22`; and by V5-62, `raft-snapshot.1`, `.4`, `.5`, `.8`, `journal.9` | L0 to L3 | 2.10 |
| The disk's reserve and a full disk | `journal.13` to `.15`, `.19` | L0 | 2.11 |
| A bad batch, and repair from a peer | `disk-incarnation.1`; `par-repair.1` to `.6` | L0 | 2.12 |
| The soft directory, and finding a resource | `soft-directory.1` to `.13` | L1 | 2.13 |
| Settings, versions and a roll | `meta-catalog.1` to `.5`; `cluster-version.2`, `.3`, `.5`; `fold-version.1`, `.3` to `.7` | L1, L2 | 2.14 |
| The recover command | `recover.1` to `.3`; `meta-directory.2`, `.3`, `.7` | L1 | 2.15 |
| The read-again item | `row-store.8` | L2 | 2.16 |

Health in full (OPS-02) has no record of its own: every mechanism above says what health shows for it (2.17).

Of the 137 that were slice 2's before V5-62, 84 are known by a model, 51 are reasoned, one is measured and one is v4's code; of the five V5-62 moved, four are known by the Raft paper's text and one is reasoned *(counted: the ledger's `known`)*. Slice 2's budget was 132, 138 with headroom; since V5-62 it is 137, 143 with headroom, and it holds 142. So slice 2 starts one record under its cap. This page finds one rule it needs from a later slice, `slot-move.22`, which would take that place (7.3 item 5); any other is a card too.

### 1.2 Crates and files

No new outside crate. One new crate, `directory`. Each other change lands in a crate that exists.

| Crate | What slice 2 adds |
|---|---|
| `wire` | The bytes of section 3: the home log's records, the member change body, `SNAPSHOT`, `QUIET`, `REPAIR`, `REPAIRED`, the directory's messages, the snapshot file, the group segment, the boot record's disk id, the store's id object. Golden files by hand, as before. |
| `raft` | No change. Everything slice 2 needs is the port's own calls, used from Node *(checked: crates/raft/src/rawnode.rs)*: `propose_conf_change` and `apply_conf_change` (simple changes), `transfer_leader`, `report_snapshot` (rawnode.rs:363), `tick_quiesced` (rawnode.rs:78, which moves the election count and never campaigns), and `step` for the heartbeat answers a quiet group's pings stand for (2.9). The storage's `snapshot()` answers a snapshot's head; its bytes move outside the port (2.10). Any change inside the port is an owner point, since the port's mutant score rests on the port as etcd wrote it (7.3 item 6). |
| `kernel` | Node gains: the members (2.1); the home records and each group's record (2.2); founding's steps on Node's side (2.3); growth and healing as the leader's step (2.4, 2.5); the hand-back and hints (2.6); drain and leave (2.7); the watchdog (2.8); quiet copies (2.9); the snapshot cut and load, the install row, the trim floor (2.10); a copy born from a leader's frame (2.5); bad marks and repair (2.12); settings, version and fold version records (2.14); recover's kernel half (2.15); the read-again item (2.16). New files under `src/`: `members.rs`, `home.rs`, `heal.rs`, `snap.rs`, `repair.rs`, `quiet.rs`, `watch.rs`. The kernel stays `no_std`, with no I/O and no `unsafe`. |
| `directory` (new) | The soft directory's table and its rules, `no_std`, no I/O, on `wire` and `rule` only: announcements in, lookups answered, entries dropped with their links (2.13). |
| `io` | The store stand-in and its thread (`store.rs`); the snapshot thread and the group segment writer (`snapfile.rs`, `groupseg.rs`); the journal's cut and the reserve (`journal.rs`, `segment.rs`); the boot record's disk id, and the hard links forward at boot (`dir.rs`, `boot.rs`); the directory host on the `rendezvous` address (`dirhost.rs`; 7.3 item 7); dials to machines the directory lists, from either side (`links.rs`, `names.rs`); the byte rate on bulk sends and disk writes (`rate.rs`). |
| `node` | No new `unsafe`. Its calls gain the line's new calls (section 3.6). |
| `sim` | The world's machines become a set that changes: spares, joins, deaths for good, wiped dirs, hints, drains, rolls; the snapshot thread's and the store's stand-ins; the directory host; new monitors (5.1). |
| TypeScript | `server/`: founding's open (2.3), the drain on Ctrl-C (`open.7`), `recover` on a server's handle (2.15), health in full (2.17), the read-again item (2.16). `client/`: finding a resource through the directory and the resource check (2.13), `busy` (`error-shape.4`). `world/`: the new configurations and monitors (5.1). |
| `examples/02` | The healing example (2.18). |

### 1.3 Processes and files

A server is still one process with one dir, and serves one project (V5-64: one project per process in the first build). Slice 2 adds to the dir:

```
<dir>/
  e<epoch>/
    ...                                   as slice 1 (SHELL 1.3)
    reserve-<epoch>                       the reserve segment, 1 MiB at least (2.11, `journal.13`)
    resource-<name hash>-<epoch>          a candidate id or an adopted id (2.3); SHAPES 6.1's file, moved in here
    groups/<resource id>-<group>/         one folder a group copy (2.10)
      seg-<epoch>-<incarnation>-<first>   a group segment: the group's rows from entry <first>, with its index (`journal.9`)
      snap-<epoch>-<incarnation>-<index>  a snapshot at <index> (SHAPES 9)
      part-<epoch>-<n>                    a snapshot or segment still being written or received; never read
      bad-<epoch>                         this copy's bad marks (2.12)
  retired-<epoch>/                        an earlier life's folder, as slice 1
```

**A group's files outlive a life by hard links.** Slice 1's rules hold unchanged: a holder writes only files whose names carry its own epoch (`dir-lease.14`), renames the old folder before it reads it (`.15`) and reads a retired folder read-only (`.17`). A snapshot must outlive the life that made it, or each restart would replay the whole journal. So boot, once it has read a retired folder, hard-links into its own `e<epoch>/` the files of that folder it still needs (each resource's id file, each group's newest snapshot and the segments above it), under names that carry its own epoch, and flushes the folders. The link is the new life's own file; the bytes are the old life's, read-only, and checked by their checksums before they are loaded.

**Why a paused old holder cannot touch a linked file** *(reasoned; G2's frame holds it, 7.2 item 1)*. Every group file and id file is **sealed**: written whole under a `part-` name, flushed, closed, and only then renamed to its own name and the folder flushed; `io` never opens a sealed file to write, and never writes a file it did not make in this life. So no process holds a sealed file open to write. A paused old holder, woken after the rename, can at most write a part file or unlink a name in the retired folder, which leaves the new link and its bytes as they were, as slice 1's paused holder touches only the retired folder (SHELL 7.3 item 14). G2's frame writes this down as tests in the lease table: a paused holder that wakes at every disk call of a boot that links, with a power cut at each.

**What reading a retired group file needs.** `dir-lease.17` bounds a read of a retired folder by its boot record's bound and the next folder's first chain number, which are journal words: they say nothing of a snapshot or a group segment. Reading those needs the rule's text to say that a sealed file of the folder is read whole and checked by its checksums. A text change is the owner's (7.3 item 8).

A retired folder is deleted once nothing in it is named: no journal row a group segment does not cover, no file a group still needs, and nothing in the recorder's window (`tier.10`, `input-recorder.4`).

### 1.4 What slice 2 leaves out, by name

A call that needs a later slice ends with a code, never a fake that says yes (BUILD 3.2):
- **Slot moves and growth past the founding groups** (slice 3): the slot table stays as founding wrote it; `growth.5` makes only the groups the size hint names at founding.
- **The object store** (after the first build, V5-26): old segments and snapshot layers stay on local disks; `tier`'s uploads are not built. The store's stand-in decides ids on one box only (`genesis-conditional-create.7`); an `object` setting that names a store across machines is refused `config`, so founding across machines waits for the store. A machine on another box may still join a resource a box founded, by finding it through the directory (`genesis-conditional-create.7`; 2.3, "Across boxes").
- **TLS and the door** (slice 7): member links stay on loopback unless the test setting opens them, as in slice 1.
- **Dormant groups and many projects in one process** (after the first build; V5-64).
- **Served views, the lens's read verbs, app rules and the hold** (slices 4 and 5).

## 2. How it works

### 2.1 Machines and members

**In slice 1** every server holds every group, the cluster is `hosts` (SHELL 2.7), a member's name is a hash of the project and its address, and its Raft peer id is the name's first eight bytes *(checked: crates/io/src/names.rs)*. Nothing checks a peer's disk.

**In slice 2** a resource's machines change, so three things change:
- **`hosts` stops being the whole cluster.** The API has two settings for it *(checked: API.md on the `design` branch, the config table and section 11)*: `rendezvous`, where the directory is asked (`127.0.0.1:3376` by default, or a list of a few addresses across machines), and `hosts`, a resource's members by hand when the directory is off. In slice 1 `hosts` lists every server and every server holds every group. In slice 2 a server links to the directory and to the machines it learns from it and from each resource's members record (2.2, 2.13); with the directory off, `hosts` names the machines it may use. A machine is never a member of a group until that group's log names it.
- **A peer id names its disk.** The peer id is the first eight bytes of a hash of the member name and the dir's disk id, SHAPES 6.2 field 6, which slice 1b draws once a dir *(checked: SHAPES 6.2)*. `HELLO` gains the disk id (3.2). A peer whose `HELLO` names an address the members record knows with another disk id is a new peer, and is never counted as the old one (`raft-config.15`, `disk-incarnation.2`). A dir of another project is refused at its open, naming both (`dir-lease.19`), as `wrong-project` does on a link.
- **The members record.** Each resource's home log holds its members: each peer id with its member name, its disk id and its address. A removed member stays in it, marked gone, so a peer id is never read as two machines *(reasoned)*. A client learns each group's members, with their addresses, from the resource check's answer (SHAPES 7.5 `ANSWER` field 12, which slice 1 already draws), and its leader as a place in that group's list of members (the leader hint, a `u8`); a `moved` answer names an address (field 7) *(checked: SHAPES 7.5)*.

**Node's view, and server numbers.** In slice 1 a server's number, the one a `Dropped` target and the tape's facts name, is its place in `NodeOpts.members`, which every server is given whole *(checked: crates/kernel/src/node.rs, `NodeOpts.members`)*. In slice 2 Node keeps a table of the machines it knows (peer id, member name, disk id, address, link, and whether each said it is draining, retiring or full), fed by `HELLO`, the members records it applies and the directory's listings; `NodeOpts.members` gives only its first rows, the machines `hosts` names (none when the directory is used). A server's number is its place in that table, which only grows within a life, so a number never names two machines in one life; it never leaves the process but on the tape. The `rendezvous` addresses are directories, not members, and are not in the table. A link to a machine that holds no group with this server is dialled only when a leader asks to reach it (2.5), and closed when no group needs it and no directory link rides it.

**Pings say who is leaving.** A ping carries four flags: draining and retiring (`meta-members.1`, `planner-hints.6`), drained, once a stopping server has no call left (2.7), and a disk too full to take entries (2.11). Any frame from a peer is a sign of life, not only a ping (`link-pings.2`); a peer silent past `evict.after` is gone to this member (`link-pings.3`); the mark clears as soon as it answers again (`link-pings.4`). Gone is a fact Node keeps by peer, from the ticks and the frames it already sees; `io` adds nothing for it *(reasoned)*.

**Health.** Each machine Node knows, its link, when it was last heard from, gone or not, draining or retiring.

### 2.2 The home group and its records

**What it holds** (SHAPES 8, closed by section 3.4): the members record (2.1); the settings record (the first open's options, the allowed code hashes, the write gate); the slot table, fixed at founding in slice 2; one group record per group (its config as peer ids, its leader as a hint, its incarnation, its placement and its preferred member, which may be none); the resource's version. Founding writes all of them in the home group's first entry (`genesis-conditional-create.4`; 2.3).

**Preferred members are spread, not all the founder's.** At founding the founder is the only machine listed, so every group's first voter is the founder (`growth.5`). If it were also every group's preferred member, the hand-back would pull every leadership back to it for good, since a preferred member is picked again only once it leaves the placement (`handback.5`). So a group made at one voter has **no preferred member** until its placement first names three machines (or every machine, while fewer are listed). Then the pick takes **the first machine that placement names**, and that placement lists the machine that is preferred member of the fewest groups first, ties broken by peer id *(the builder's pick; the `handback` monitor's spread, 5.1, holds it)*. That is `handback.6`'s "the first voter the stored placement names", read as the placement's first entry: a placement names the machines that are to be the group's voters. Read as the group's voters at that moment, it picks the founder in every group and the spread fails *(checked: the founding model's second finding, `Spread`, 37 states)*, since the founder is then often the only voter *(reasoned)*. Whether the text should say "first machine" is the owner's (7.3 item 9). The hand-back waits until the picked machine is a voter (`handback.2`). A pick that has not happened yet is not "picked again" (`handback.5`).

**The home group orders the placement and makes the pick.** Groups that place close together would read the same counts from home records that lag the picks, and pick the same machine *(checked: the founding model's third finding, `Spread`, 40 states)*. So a group's leader whose placement first reaches three machines (or every listed machine) proposes it to the home group as its group record, with no order and no pick; the home group's apply orders it by its own table as it stands at that entry, least preferred first, and picks the first. The apply is one entry at a time, so each pick counts every earlier one, a lead hint's included (it sets a preferred member through the same record, 2.6), and nothing is refused or tried again. The group's leader then writes the committed record's placement into its group's log before any add (`healing-self.15`); a leader that takes over before that finds the home record's placement ahead of its own log's and writes it *(reasoned; the founding model's fixed variant makes the read and the write one step, which the home apply gives, and its next run takes this form, 5.2)*.

**Every copy of every group keeps them** (`home-records.1`). A server applies the home log's system records into a small table beside each resource, `home.rs`. A server that holds one of a resource's groups but no copy of its home group keeps a log-mode reader on the home log, as a deriver's reader is (server/DESIGN.md 2.11), from its last applied record; with three machines every server holds the home group, so the world's first configurations do not reach this path, and 5.1 adds one that does.

**Any copy hands a client its last known records, even while the home group is down** (`home-records.2`): the resource check's answer carries them from that table, and a stale one is corrected by a `moved` answer.

**A group record is written again until it matches** (`meta-directory.1`). After each config entry of its group commits, and at each tick while it differs, the group's leader compares its committed config with its group record in the home table, and proposes the record to the home group's leader when they differ (an own ask of call 1's kind, routed to the home group). The proposal can be lost; the comparing never stops while the leader leads. A removed copy deletes its group's files only once the group record shows the config without it (`meta-directory.4`).

**If the home group has no majority**, the other groups still heal and take writes; only their records wait *(reasoned; LAYERS 8.4)*.

**Health.** Each resource's home records as this server holds them, the index they stand at, and each group record that differs from its group's config, with how long.

### 2.3 Founding with a candidate id

LAYERS 8.2 has the steps; slice 2 builds them as written there, with the store a folder on one box (`store-calls.1`, `genesis-conditional-create.7`).

1. The opener checks the options (L4).
2. Its dir holds no id for the name, so it writes a candidate id, 16 random bytes, to `e<epoch>/resource-<name hash>-<epoch>`, sealed (1.3) (`genesis-conditional-create.2`). It lives in the life's folder, so a later life carries it forward by a hard link and a paused old holder cannot write it after the rename.
3. It asks the store to create `(project, name) -> candidate`, only if absent (`.1`). The store is the API's `object` setting, `.fero/<project>/objects` on one box by default *(checked: API.md on the `design` branch, the config table)*. On one box it is a folder and the create is an exclusive file create, `O_CREAT | O_EXCL`, written whole and flushed, then the folder flushed (`store-calls.1`); an `object` naming a store across machines is refused `config` in slice 2 (1.4). The store thread looks at the lock before each create, as the journal thread does before it posts a durable mark (SHELL 2.5, "The look at the lock"); a holder paused between that look and the create is slice 1's paused holder, SHELL 7.3 item 14, an owner point already open, and this page adds the store's create to its list.
4. On the answer, or after a restart, it reads the stored id. If it is its candidate, it founds (`genesis-conditional-create.3`). If not, it drops its candidate, adopts the stored id, keeps it in its dir and joins as a copy through healing (`genesis-conditional-create.5`, `.6`).
5. The founder makes the home group with itself as the only voter. The first entry holds the id, the settings record, the seed rows, the slot table for every group the size hint asks for, and a first placement naming the founder alone (`genesis-conditional-create.4`). Each other group the size hint asks for is made by a group record in that first entry, naming as first voter the listed machine that is first voter or preferred member of the fewest groups (`growth.5`); at founding that is the founder, and the record names no preferred member yet (2.2). Each such group opens only its own share of the slot table by an entry in its own log, which also applies the seed rows of those slots, before its first write (`genesis-conditional-create.8`).
6. Growth takes it from one voter (2.4).

**Where each step runs.** Steps 2 to 4 touch the disk and the store, so they are `io`'s, done off the kernel thread by the store thread (a small thread of its own, `store.rs`); Node takes the answer as an input and does steps 5 and on. A server's open of a name it has no copy of is therefore a line call that may wait on the store; the main thread's `fero(name)` answers when the resource is open, as slice 1's open does.

**Across boxes** (`genesis-conditional-create.7`). The store's stand-in is a folder on one box, so two boxes would each find their own folder empty and found the same name twice. So an opener founds only when its settings name one box: every `rendezvous` address and every `hosts` address is a loopback address or one of this machine's own. Otherwise it never asks the store. It asks every directory the `rendezvous` list names for the name, dials an address it is given, and adopts the id that the resource check's answer names (SHAPES 7.5 field 12), which it keeps in its dir as at step 4; then it joins as a copy through healing. While no directory lists the name, it asks again after a growing delay (`soft-directory.10`), its open waits, and health says it waits for a holder; it never founds. So a project grows across boxes by founding on one, then starting servers on others whose `rendezvous` names the first box. An opener whose dir already holds an id for the name founds nothing, on any box (`.6`) *(reasoned; model 3, 5.2, takes it)*.

**What changes from slice 1.** A resource's id is no longer a hash of the project and the name (`kernel::resource_id`), so two lives of a resource with one name have different ids. Slice 1's fixed founding of two groups on every server goes, and with it the world's fixed layout; `#sessions` is founded the same way, by the first server that needs it (the stand-in V5-61 allowed until the founding slice, STATUS Next item 1 (b), closes here).

**Health.** Each name being founded: which step it waits on, and how long.

### 2.4 Growth from one voter

LAYERS 8.2 step 9 and E-59, as the five `growth` rules say. A group whose stored placement names fewer than three machines writes a placement of three, or of every listed machine while fewer are listed, and writes it again as machines come, keeping its voters (`growth.1`); the first time it names three, its order picks the preferred member (2.2). While it has one voter it adds the other placed machines as learners and stays at one voter while they catch up. Once both hold the commit index and answer now, the leader promotes them back to back (`growth.2`, `learners.3`): the group has two voters only for that moment. From one voter it promotes one learner alone only while the resource has two machines, counted as `growth.3` counts them; otherwise it waits for two. Without that, a third machine that is listed but gone, as when it crashed before the placement named it, makes `growth.2` promote and `growth.3` demote in turn, a config entry each time, until the directory drops the machine *(checked: the founding model's first finding, `NoChurn`, 30 states; the fixed form holds on every bound)*. This is `growth.2`'s own "healing rests a group at two voters only while the resource has two machines", applied to growth's first promotion. A group left at two voters with fewer than three live candidates, and neither retiring, makes one voter a learner again, unless the resource has only two machines (`growth.3`). A learner that is gone to the leader is dropped from the config (`growth.4`).

**Where it runs.** In the kernel, in `heal.rs`, as part of each group leader's step: after each committed config entry, at each tick, and at each fact about a machine (a link up, a link silent, a directory listing), the leader reads its group's state and proposes at most one config or placement entry, and none while one is in flight *(reasoned; one change in flight is Raft's own rule for simple changes)*.

**Answering now.** "Answers now" is a fact the leader's Raft copy already holds: a follower whose progress is recent-active and whose last answer came within one heartbeat interval *(reasoned; the port's `Progress::recent_active` is reset each election timeout, which is too coarse alone)*. The page's pick: an answer within two heartbeat intervals, counted by Node from the `APPENDED`s it steps in.

**Health.** Each group's voters, learners, placement and preferred member; for a learner, how far behind it is; any change in flight and since when.

### 2.5 Healing

LAYERS 8.4 has the steps; E-52's fixes 6 to 8 are rules here. Each group heals on its own, by its own leader, with nothing shared but the machines and the directory.

1. **A placed machine is gone to the leader, or said it is retiring** (`healing-self.15`, `meta-members.2`), or a planner's gone hint names it while the leader's own link to it is down (`planner-hints.1`, `.2`).
2. **The leader picks a machine** not already placed, among the quieter of the machines it knows from the directory, and only one its own link has reached within `evict.after` (`healing-self.16`, `.19`). To use a spare it first dials it (`.17`), and the spare's `HELLO` and pings must say it is not retiring and can run an allowed code hash (`meta-catalog.3`; 2.14).
3. **It writes the new placement into the group's log** before any add (`healing-self.15`). A place hint writes the same entry (`planner-hints.5`).
4. **It adds the machine as a learner** by a config entry (`.1`, `.2`).
5. **The learner catches up**: a snapshot and the tail, under the byte rate (2.10).
6. **It promotes the learner from three voters to four**, only once the learner holds the commit index and answers now (`healing-self.3`, `.4`, `.5`, `.14`, `learners.3`).
7. **It removes the gone voter from four to three** (`healing-self.6` to `.9`), or, for a surplus voter the placement leaves out, only once the voters left answer and hold the commit index (`.10` to `.13`).
8. **Its group record differs from its config, so it writes the record again** (`meta-directory.1`; 2.2).

A resource with two or more groups keeps no standbys (`healing-self.20`). A member loads at most two snapshots at a time and refuses a third with a named answer (`.18`; 2.10).

**Where it runs.** `heal.rs`, the same step as growth (2.4), with one change in flight at most. A dial (step 2) is an effect `io` carries out by its link threads; its answer is the link coming up, or not, within a dial's time, an input. A pick reads only what Node knows: the machines, their loads as their directory entries carry them (2.13), their links and their pings.

**Who dials.** In slice 1 only the lower of two member names dials, so each pair has one link (`links.1`; crates/io/src/names.rs). A leader must reach a spare whatever their names, so in slice 2 either side may dial a machine it learned from the directory or the members record, when it needs a link and has none. If both dial at once and two links meet, the one the lower name dialled stays and the other is closed once its `HELLO` is read, so a pair keeps one link *(reasoned; the links table gains the row, G4)*. Machines `hosts` names keep slice 1's rule.

**How a new copy is born** (step 4). The learner's server holds nothing of the group. It makes a copy only when a frame for that group comes from a peer it has a live link to, whose `HELLO` passed, and the frame is a leader's append or snapshot at a term above 0, for a resource the server announced room for (2.13); any other frame for a group it does not hold is dropped and counted in health. The new copy starts with an empty log and **no config**, so it neither votes nor stands, and takes its config from the entries or the snapshot the leader sends (`raft-snapshot.10`). Slice 1's consensus code makes each copy with the voters `NodeOpts` gives (`Log::new`, `restored`; crates/kernel/src/consensus/); slice 2 adds a copy made with none. This is Node's code, not the port's *(reasoned; etcd starts a joining node the same way, with no peers)*.

**Snapshots report back.** A leader tells its Raft how each snapshot send ended, done or failed, by `report_snapshot`, when `io`'s sender says so (an input), so Raft stops waiting on that follower and sends again when it should *(checked: rawnode.rs:363)*.

**Health.** Each group's heal: what it waits on (a pick, a dial, a learner catching up, a promotion's answer, a removal), the machine, and since when.

### 2.6 The hand-back and lead hints

LAYERS 8.5 step 11 and E-53, as the six `handback` rules say. Once a group's preferred member has been live and caught up for `settle.ms` (30 s by default), it asks the group's leader for the leadership, and the leader hands it over by a transfer (`handback.1`), only to a voter (`.2`). A member pulls back at most 4 at a time, busiest groups first by recent writes (`.3`); a transfer not won within `election.ms` plus jitter frees its place (`.4`). A group's preferred member is picked again only once it has left the group's stored placement (`.5`), and then it is the first voter the placement names (`.6`).

A lead hint moves leadership at once by a transfer and sets the preferred member, so the hand-back does not undo it (`planner-hints.3`, `.4`). No hand-over, hand-back or lead hint moves leadership to a machine that says it is draining or retiring (`planner-hints.6`).

**Where it runs.** The ask is the preferred member's, from its own Node, at a tick; the transfer is the leader's, in `heal.rs`. Slice 1 built the transfer for a test setting (`Dials.transfer`, SHELL 2.6); slice 2 uses the same path, and the test setting stays.

**Hints.** A hint (gone, lead, place) reaches a server as a line call from its main thread, `server.hint(...)` on the handle `fero.server` gives; the platform's agent calls it. Its name and shape are users' to read, so they are an owner point (7.3 item 3). Each server routes a hint to the leaders of the groups it names, by a `HINT` message (3.2).

**Health.** Each group's preferred member, whether a hand-back is waiting or in flight, and the cap's count.

### 2.7 A clean stop, a drain and a leave

LAYERS 8.9. **A drain** is a stop that will come back (a roll, a restart): the server says draining in its pings, hands every group it leads to a caught-up voter by a transfer, stays a voter, and exits (`clean-stop.7`). A write caught in a hand-over is refused at once with the target's name, never dropped (slice 1's `moved`). **A leave** is for good: the server says retiring first, before anything else (`meta-members.1`); every group it is in heals around it (2.5); it exits only once, in every group, the voters left have the new config, can commit without it and hold every committed entry (`clean-stop.2`). At `leave.ms`, a leaver that nothing can carry a group without stops as a crash would and that group waits for its restart; otherwise it waits while a hand-over can still finish (`.3`). A retiring voter that no spare can replace stays in the config, absent, until a spare shows up (`.1`). An only voter that retires first promotes a caught-up learner, hands over, and is then removed from two voters (`.4`). A leave that cannot finish at `leave.ms` because a voter is dead has the group's leader remove the dead voter first (`.5`). A leader that has appended its own removal takes no new write (`.6`).

**Calls are not cut off** (the hosting sketch's finding 2; spec/SHELL.md 7.2). A call a follower forwarded to its group's leader ends `unknown` if the follower stops before the answer comes back (`route-forward.3`, `stream-numbers.14`), and so does a call the stopping server was running as a leader, or one forwarded to it; writes go again by number and do not meet it. So a server that drains or leaves, once it has said so in its pings, takes no new ask from a client: it answers each `moved`, naming the group's leader or the hand-over's target, or `no-leader` while there is none, slice 1's codes, on which the client goes elsewhere at once (client/DESIGN.md 2.4). A leader that is stopping takes no new call, forwarded or not, in the same way. It exits only once every ask it forwarded has its answer and every call it runs or was forwarded has ended, and it hands a group away only once that group's calls at it have ended. Each wait ends at `leave.ms` at the latest; a call still out then ends `unknown`, as today *(the builder's pick; the `drain` and `leave` configurations check that no call through a stopping server ends `unknown` before `leave.ms`, 5.1)*.

**A whole project stops at once** (the hosting sketch's finding 10). A drain hands each group only to a voter that is not draining (`planner-hints.6`). When every other voter of a group says draining, there is no one to hand it to, so the drain hands nothing over for that group and does not wait for one. But its calls still need its followers to commit, so the followers must not leave first. So a stopping server says **drained** in its pings once it has no ask out and no call running (a fourth flag, 3.2), and a draining follower stays, as a voter, until each group's leader that also drains says drained or its link closes. Two servers that each lead a group the other follows each finish their own calls, say drained, and exit, so neither waits on the other. A server whose every group is so exits once these are done, at once when nothing is out, its lease released as in any clean stop. So a supervisor that stops every server of a project together, for a sleep or a move, gets about slice 1's quick stop, and the next start does not wait *(reasoned; the `drain` configuration gains a whole-project stop, and the clean-stop model takes it, 5.2)*. A stop by hand without `FERO_SUPERVISED` is a leave and still ends as below.

**What starts each.** Ctrl-C runs the same clean stop as `destroy()` on every handle, unless `signals` is false (`open.7`). As API.md has it, the last handle of a resource in a server process leaves, retiring first; under `FERO_SUPERVISED` it only drains, because a restart is coming (`clean-stop.7`) *(checked: API.md on the `design` branch, "Starting, stopping, finding, restoring"; LAYERS 8.9)*. So a server stopped by hand leaves its groups; one that a supervisor (systemd, a container's runner, a roll) will start again sets `FERO_SUPERVISED`. With three machines and no spare, a leave keeps the leaver in the config, absent, so a server stopped and started again by hand comes back as the same voter (`.1`). The server's handle's `stop()` does the same as Ctrl-C.

**What slice 1 does instead.** Slice 1 builds no leave and no drain, so its Ctrl-C stops a server cleanly but hands nothing over. The first example stops its four processes by Ctrl-C (SHELL 2.12); under slice 2, stopping all of a group's voters by hand one after another makes the last ones stop as a crash would, at `leave.ms`, since no live majority is left (`.3`). The example's check sets a short `leave.ms`.

**Health.** A server draining or leaving: each group it still leads or is in, and what each waits on.

### 2.8 The watchdog

The kernel thread knows when the main thread last took: every take is a line call, and the wake is the kernel's ping to it (SHAPES 10.7). A main thread that has not taken for the watchdog's wait W since a wake, while a call, an app-rule write or its notices wait, is unhealthy. W is a dial *(a guess: 2 s, fixed at G12's frame)*: E-63 used 500 ms, but W must sit above the main-thread pauses F-06 allows, a full collection of a big hold among them (0.9 to 1.3 s at 5e6 small rows, E-65), or such a pause becomes a hand-over (LAYERS 3.4). Then:
- a leader hands each group it leads to a healthy follower that holds every entry, by a transfer, and leads on if there is none (`watchdog.1`);
- the server takes no leadership: it starts no election, takes no transfer and asks for no hand-back (`.2`). **It still votes.** The rule refuses leadership to the stalled server, not its vote to others: a follower that would not vote could leave a group with no majority to elect anyone;
- its `APPENDED`s carry the bit that says so, so a leader knows which followers are healthy (`.3`);
- a deposed leader drops the results its main thread sends late (`.4`).

A plain write, judged in Rust, goes on through the stall; a call or a write with an app rule is answered `busy` when every server the client tried has a stalled main thread (`error-shape.4`).

**Where it runs.** `watch.rs` in the kernel, at each tick, from the line calls' times it sees. While unhealthy, Node ticks each copy it follows with the port's `tick_quiesced`, which moves the election count and never starts a campaign, so the copy votes and answers as before but never stands *(checked: rawnode.rs:78)*; it drops a `TIMEOUT-NOW` that reaches it and asks for no hand-back. A copy it leads ticks as usual, so it keeps its leadership until the transfer, or leads on. All of it is Node's, around the port, with no change in it. One edge, recorded: if every follower's main thread is stalled and the leader dies, no copy stands, so the group takes no writes until a main thread answers again *(reasoned)*.

**Health.** The main thread's last take, healthy or not, and the groups handed away for it.

### 2.9 Quiet groups and idle cost

A leader makes its group quiet only when no write, read or change is in flight and none came for two ticks since the group last woke, and only once every live voter holds its commit index and a majority of the voters' link pings answer (`quiet-groups.1`, `.2`). It sends `QUIET` with that index and stops sending for the group (`.3`). A follower told so stops its election timer only if it holds the index; if not, it asks the leader to wake the group (`.4`). Any write or read index wakes a quiet group before it is handled (`.5`). A quiet follower whose link to the leader is silent for `election.ms` wakes itself, sends the leader a wake, and may stand (`.6`). When a link comes back, each side reports its log ends, each group's last index and that entry's term, for the groups the two share, and the leader wakes any group whose follower is behind or ends at another term (`.7`). On a quiet group, a voter counts as heard by the leader while its link pings answer (`raft-prevote-checkquorum.7`). A small or sleeping project's groups run a smaller `election.ms`, so it takes writes within 1.5 s of waking (`small-project-timers.1`; DEP-04). That is a quiet group waking inside a running process; a whole project started again from its dirs is the hosted stage's, and its time is measured there (the hosting sketch's finding 7).

**What the quiet groups model found, and five fixes** (models/quiet; model 8 of 5.2) *(checked, on nine bounds, the largest 5,381,884 states; each bound is one group of three voters, with no learner, no config change and no transfer, which the model leaves out)*. Without the fixes, one cut link, one crash or one machine cut off is enough to break the first form: a copy that missed `QUIET` stands for ever against copies that went quiet inside their leader's lease, with every machine and link up; and a leader cut off from everyone goes quiet on an empty "every live voter" and leads at its old term for as long as the cut lasts. Each fix is needed, shown by a run with it alone left out, and with all five every property holds on those bounds. No fix is a new rule: each is a stricter guard on a rule or a line that carries one out, as named:
1. **A quiet copy asked for a pre-vote or a vote wakes** before it answers, and a quiet leader so woken stops stepping in made-up answers (a line of `quiet-groups.6`: a copy that may stand must be answered by copies that are awake).
2. **A wake starts the two idle ticks again** (`quiet-groups.1`, read strictly: "since the group last woke"), so a woken leader sends at least two heartbeats before it can go quiet again.
3. **A leader goes quiet only while a majority's pings answer** (`quiet-groups.2`, stricter), **and a quiet leader whose pings from a majority have been silent for `election.ms` wakes**, so Raft's own quorum check runs and it steps down (a line of `raft-prevote-checkquorum.7`: once no majority's pings answer, no majority counts as heard). The model checks it steps down within 5 ticks at `election.ms` = 2 ticks; in general that is `3E - 1` ticks, `E` being `election.ms` in ticks, against `2E - 1` for a leader that is ticking, the extra `E` being the wait for the pings to go silent *(reasoned)*.
4. **A follower that takes `QUIET` starts its election count again from 0** (a line of `quiet-groups.4`, how the timer stops). Node steps into its Raft an empty heartbeat from the leader, at the leader's term, with commit 0: Raft sets the count to 0 for any message from its leader, and commit 0 commits nothing *(reasoned: the port's `step` for a heartbeat)*. Without it, a follower that missed heartbeats just before the quiet keeps a count near its timeout and stands at its first tick after any wake, with the leader up.
5. **A quiet leader whose Raft has entries to send wakes the group** (a line of `quiet-groups.3`: a leader that sends is not quiet). A machine that restarts while its group is quiet, its log whole, is sent entries after the first made-up answer and wakes; the leader must wake too, or the follower stands `2E` ticks later.

The model's timings, at `E` = 2, each the least that holds: a stand comes at most `2E` ticks after the last fault, two linked machines have a leader within 7 ticks, a group is settled 9 ticks after the last fault or write, and a cut-off leader steps down within 5. Made-up answers from every voter, live or dead (7.1 item 3's plant), turn the deaf-leader property red, so it bites on that mistake *(checked)*. Two smaller points *(reasoned)*: a quiet follower's commit index may stay below the leader's while the group is quiet, since `QUIET` carries the index but the follower cannot tell that its entry there is the leader's; reads go through the leader, and any other read wakes the group (`.5`), so nothing reads the lag. And `.7`'s log ends carry the term so that a follower with a tail from an older term of the same length is woken too.

**Where it runs.** `quiet.rs` in the kernel. A quiet copy is not ticked: Node skips its `RawNode::tick`, so it sends no heartbeat and runs no election timer. Waking ticks it again. Two things must hold on waking, and both are done with the port's own calls, with no change in it *(reasoned; the port's `Progress` and its election count are not fields Node can set: `with_progress` lends copies, rawnode.rs:344, and the count is private)*:
- **A follower must not stand at once.** Its election count was set to 0 when it took `QUIET` (fix 4) and did not move while it was not ticked, and the leader's first append or heartbeat sets it to 0 again. So it stands only if `quiet-groups.6` says it may.
- **The leader must not step down at its first quorum check.** Raft's check counts a voter only if it answered since the last check, and during the quiet nothing was sent. So on waking, and while a group is quiet, Node steps into the leader's Raft one empty heartbeat answer from each voter whose link pings answered within `election.ms`; Raft marks that voter active and, if it is behind, sends it entries. That is `raft-prevote-checkquorum.7` built from outside: a voter counts as heard while its pings answer. The answer carries no read context, so it never confirms a read index *(reasoned; checked against the port's `step` for a heartbeat answer)*.

None of the five fixes needs a change in the port: each is Node's, around it. If one is needed after all, it is an owner point, since the port's mutant score rests on the port as etcd wrote it (7.3 item 6).

**PERF-12** is this section's pin: 2,000 idle groups in one process send nothing of their own and use at most 1 % of a core (5.3). The hosting sketch measured an idle slice-1 server, which has no quiet groups, at 4.6 to 6.9 % of a core *(measured on the cloud box, provisional)*, most of it the kernel thread's 5 ms tick and the main thread's 10 ms timer, and asked for a pin on what an idle process may cost. Whether PERF-12's 1 % counts the groups' own work or the whole process, ticks and timers included, is the owner's, since it is a bar (7.3 item 13). The page's lean is the whole process, since that is what a host pays. If so, G11 also stops the kernel thread from waking but when a timer is due (a ping, a directory beat, an awake copy's tick), and the main thread's timer from running but while it waits on something; that 1 % is then reachable is a guess until G11's frame reads it.

**Health.** Each group quiet or awake, and since when.

### 2.10 Snapshots, group segments and the trim

**Why now.** Slice 1 keeps every row of the journal for ever (SHAPES question 3), and a copy that restarts replays all of it. Slice 2 adds a new copy that must catch up from far behind (2.5), so it needs snapshots, and the journal must stop growing.

**Group segments** (`journal.9`, slice 2's since V5-62). `io`'s group segment writer copies each group's own journal rows, out of rows a flush has covered, into that group's own files, with an index by entry, and flushes them (`groupseg.rs`). It copies every row of the group as it is: its entries, its cut rows (the log from an index on is replaced) and its hard state rows (term, vote and commit) *(checked: crates/kernel/src/consensus/mod.rs, `RowBody`)*. Each new group segment starts with the group's newest hard state as of its first row, as etcd's log writes its state at the head of each new file, so a segment never needs an older one for its term and vote. Replaying a group's segments in order is then the same as replaying its rows in the journal. The journal is cut short only once the group segments that cover the cut part are flushed (`journal.10`), and only past the recorder's window (`input-recorder.4`). So the journal holds only the recent rows of every group, a quiet group never holds the journal back, no row a group needs at boot goes with the journal's cut, and a reader below the ring reads a group's segments, as Node's read-backs do now from the journal (SHELL 2.6).

**A snapshot is cut** at an index the copy has applied (`raft-snapshot.1`), from the kernel's row store, as key, version and bytes under a format id, never through `data` (`row-store.5`), with the group's judging state beside the rows: slot sequences, the stream tables (high marks, kept answers and floors), the fence table, caller keys and the last writer time (`judging-state.1`). The kernel walks the rows as of a cut at that index (ROWSTORE part 3), a bounded number of rows a step, and hands each piece out as an effect, the judging state cut at the same step as the rows; each piece goes into the tape's digest as an effect does. `io`'s snapshot thread writes the pieces to a `part-` file, flushes it, renames it, flushes the folder, and tells the kernel, an input on the tape. ROWSTORE part 3 has the journal thread read the cut; this page keeps every read of the row store on the kernel thread (pick 8), an edit to ROWSTORE (7.4). **When.** A copy cuts a snapshot when its group's log since the last one passes a size (a dial, 64 MiB *(a guess)*), or when its group holds the journal back past a size, or when a learner needs one.

**The trim.** Only once the snapshot is on disk does the copy let Raft's storage drop log below it (`raft-snapshot.4`, `.5`), and only when the resource's history setting allows it (`tier.8`). A group segment or snapshot file is deleted only when no log entry, reader or pin still names it (`tier.10`); the newest segment always holds a hard state, so a trim of older ones loses none. **The history window** (NOTES 40, slice 2): a copy keeps one snapshot at the start of its resource's history window, with a digest of its rows in its head, which the `past` reader starts from later (`past-reader.1`); and the history is split in two parts, a hard part the history setting promises and a soft part kept for replay and the recorder, so on a low disk the soft part goes first, with a health row and one line on the error stream *(the builder's reading of NOTES 40; its words for users are the owner's, 7.3 item 9)*. A reader below what a copy keeps is told so and never skipped ahead (`subscribe.8`): a copy that lacks the next record answers `END`, and only the leader of the group that holds the slot answers `expired` (`subscribe.9`); a reader treats its subscription as expired only when that answer came from a server (`subscribe.21`), and `expired` ends it (`subscribe.22`). Slice 1's client and deriver already read `END` and `expired` (client/DESIGN.md 2.10, server/derive/DESIGN.md); slice 2 makes a server send them for a trimmed log.

**Old lives' journals, and a small first segment** (the hosting sketch's finding 9). Each life keeps the last life's folder (`retired-<epoch>`, SHELL 1.3) and makes a new segment at full size, so a project that sleeps and wakes kept about 200 MB more at each wake in the sketch, 203 MB for 40 orders after one life *(measured on the cloud box)*. The page's lean is that the trim frees retired folders too: a retired folder is deleted whole, never changed, oldest first, once every row in it is in a flushed group segment or below a flushed snapshot (`journal.10`) and no boot record names it. But `dir-lease.17` says a retired folder is read only, and boot reads retired folders in epoch order, each up to the next one's first chain number (SHELL 2.5), so a delete is beside the rule's words: it joins 7.3 item 8, and G2's frame says how boot reads once a folder is gone. The next epoch is still above every deleted one, since the live life's folder, lock record and marker all carry a higher one *(reasoned)*. And a life's segments grow, which is the builder's: its first is small, each next one twice the last, up to 64 MiB (the first size a dial, 4 MiB *(a guess)*); each is still made at its full size before use (`journal.18`).

**Sending a snapshot.** A leader whose follower needs an entry it has dropped sends its newest snapshot (Raft's own rule, `raft-snapshot.6`, slice 1's). The port asks the storage for a snapshot; Node's storage answers with the snapshot's head (index, term, members) and `io` streams the file's bytes as `SNAPSHOT` chunks of 64 KiB or less on the member link, queued behind live frames under a byte rate (`bulk-rate-cap.1`). The follower writes the chunks to a `part-` file, checks the whole file's checksums, flushes and renames it, and only then steps the leader's snapshot message into Raft (`raft-snapshot.8`). The leader, told by `io` that the send ended, reports it to its Raft (2.5). A member loads at most two snapshots at a time and refuses a third with a named answer (`healing-self.18`).

**An install is a journal row.** When Raft hands the snapshot to Node's storage, Node writes an install row to the journal, flushed, before it tells Raft the snapshot is stored: the group, the snapshot's index and term, and whether the log after it is kept (`raft-snapshot.9`: kept only if the log holds the snapshot's last entry with the same index and term, else the whole log goes). Boot reads the row as "the group's log starts at this snapshot", so a crash after the install never brings back an old tail the install dropped. The row is copied into the group's segments like any other. Then the kernel loads the snapshot into a new region of the row store in bounded pieces a step, each piece an input on the tape, with its judging state, and resets its fold, config and commit from it (`raft-snapshot.10`, slice 1's); the main thread is given SHAPES 10.3's kind 4 item, "picture installed", and `data` reads the resource again, as ROWSTORE part 3 has it.

**Boot** loads each group's newest snapshot, then replays its group segments and the journal above it (LAYERS 8.5 steps 4 and 5).

**The byte rate.** One rate a process for bulk bytes, on the link and on the disk (`bulk-rate-cap.1`): a catch-up, a snapshot install, a roll's catch-up. Its number is a dial; LAYERS' owed run of a 4 MB catch-up beside live writes, with and without the cap, sets its default (5.3).

**Health.** Each group's newest snapshot and its index, the trim floor, the journal's size and what holds it back, snapshots in flight both ways.

### 2.11 The disk's reserve and a full disk

A reserve segment of at least 1 MiB is kept for removes, votes, member changes, hand-overs and retention marks; data never writes into it (`journal.13`). A segment opened from the reserve is marked, so data cannot ride in behind the record that opened it (`.14`). Data writes are refused `disk-full` while free space is below the reserve plus room for one snapshot, and are taken again as soon as space is freed, with no operator step (`.15`). At 80 % of a disk the process shows a health row and prints one line on its error stream that names the limit and the fix (`.19`).

**A full follower** (F-20). A follower whose disk cannot take the entries it is sent does not acknowledge them: with Raft's writes in the async form, an `APPENDED` goes only after its rows are flushed, so it never acknowledges bytes it did not sync *(checked: SHELL 2.6)*. It says so: its pings carry the full flag (2.1), its health names it, and a leader's health names each full follower. A leader does not count a full follower as answering now (2.4), so healing does not promote it, and it treats one full past `evict.after` as gone *(reasoned)*.

**Where it runs.** `io`: the segment maker keeps the reserve made ahead, as it keeps the spare (SHELL 2.3); the journal thread reads free space once a round (`statvfs` through `nix`'s `fs` feature, which `io` already takes) and posts it to the kernel with the durable mark; the kernel refuses a data write while space is short, as `too-large` is refused now. `disk-full` is a refusal code SHAPES 11.7 has *(checked)*.

### 2.12 A bad batch, and repair from a peer

A copy that reads a batch whose checksum fails below the tail marks it bad and keeps the mark until the batch is repaired (`disk-incarnation.1`); the mark is in the group's `bad` file, flushed. A copy with a bad batch grants no vote and does not stand (`par-repair.1`, `.2`). It repairs a bad batch only from a peer whose commit covers it and whose own copy of it is good (`.3`, `.4`), copying the whole batch and checking its checksum before it keeps it, whether the answer comes once, late or twice (`.5`), and it clears the mark only after the good batch is written and flushed (`.6`). The messages are `REPAIR` and `REPAIRED` (SHAPES 7.4).

**Where it runs.** Boot finds bad batches in the journal and the group segments (slice 1b's boot already taints a bad row with whole rows after it, SHELL 2.5); a read-back that finds one later is an input too. The marks and the repair's steps are the kernel's (`repair.rs`); the write and its flush are `io`'s. The model owed is `par` on batches, with a damaged header, with a voter change, on one journal per process, with `REPAIR` and `REPAIRED` lost, late or doubled (LAYERS 1.6; 5.2).

**What it does not close.** STATUS's open point that a power cut can leave a zeroed hole inside the journal's unflushed tail, which taints that copy (Next, "Open points found at H3's review"), said it closes with repair. It does not: repair copies a whole batch below the tail from a peer, while the hole sits in rows no flush covered, which may be hard state or cut rows rather than batches, and a damaged header stops the copy as `group-tainted` before any repair could run. What slice 2 can do is make a tainted group's copy heal like a wiped one: drop the copy's files and come back as a new copy, which healing replaces, instead of stopping the process. That changes what a user sees for `group-tainted` (a stop today), so it is the owner's (7.3 item 10); until then the point stays open, and STATUS's line is corrected at G0.

### 2.13 The soft directory, and finding a resource

**What it is.** A table, kept in memory, of who holds which resource: each entry the project, the resource's name and an address, made by an announcement and dropped with the announcer's link (`soft-directory.1` to `.5`, `.11`, `.12`). It decides nothing: a client checks every address it is given against the resource itself (`.8`, `.13`).

**Who hosts it.** On each machine one server hosts the directory, at the box's `rendezvous` address; when it stops, the other servers on that machine try to host it after a short random delay, until one does (`.6`). Across machines every server links and announces to every directory the `rendezvous` list names, the seeds (`.7`). A server announces each resource it holds a copy of, and itself as a machine with its room and the code it can run (`.1`, `.2`), again on every new link to a directory (`.3`), and takes an entry back as soon as it stops holding that copy (`.5`). An entry lives only while its announcer's link lives, or until it is silent for 20 of the host's beats (`.4`).

**The crate.** `directory`, `no_std`, no I/O, on `wire` and `rule`: one table, its inputs (a link up and down, an announcement, a withdrawal, a lookup, a tick) and its outputs (an answer, a listing). `io`'s directory host runs it on a thread of its own; the world runs it inside the simulator. A leader asks its local directory for machines (2.5) over the same messages a client uses.

**Its port.** The directory is found at a fixed address, `rendezvous`, while each server listens at its own member port, and whichever server of a machine takes the host's place must take that address too (`.6`). So a hosting server listens on two ports: its member port and the `rendezvous` address, the second for directory links only (a `HELLO` that names the directory's role). `links.1` says a process listens on one port, so this is the owner's (7.3 item 7). The other ways: the directory as a small process of its own that the first server starts and the others take over, which keeps `links.1` but adds a process users see; or the directory on each server's member port, found by a list of member ports in place of one address, which keeps `links.1` but changes the API's `rendezvous` setting. The page's lean is the second listener: it is what v4 did, and users see nothing new *(reasoned)*.

**Finding.** A client reads its `rendezvous` setting, asks a directory for an address of `(project, name)`, asks again after a growing delay while nothing is found and never gives up (`soft-directory.10`), dials the address, and keeps it only if the resource check names the same project and resource (`.8`). It takes the resource's id from its first check and holds every later link for that resource to it (`.13`). It learns the members, the slot table and the leaders from the resource itself, learns them again when they change, and asks the directory again only once every member it learned has failed, while still trying them (`.9`).

**An open that comes too early** (the hosting sketch's finding 6; spec/SHELL.md 7.2). A server's links are up before its app has opened its resources, and a resource check naming one it has not opened yet is answered `wrong-cluster`, which ends a slice-1 client's open for good (client/DESIGN.md 2.2). Through the directory it is not met: a server announces only the resources it holds a copy of (`soft-directory.1`), and an address whose check names another resource is dropped and the next tried (`soft-directory.8`). Through `hosts` it is. The page's lean: a server whose dir holds an id for the name but has not opened it yet answers `retry`, a not-now code, and `wrong-cluster` only for a name its dir does not hold; and a client treats a `wrong-cluster` from a `hosts` address as `soft-directory.8` treats any other, trying the next. That covers a server restarting, but not a name's first open, since no dir holds its id yet, and a client cannot tell an early `wrong-cluster` from a real one: with the lean, a name typed wrong waits for ever, as an open now waits for its servers. What a client sees while no server has opened the name is the owner's (7.3 item 11). Before G7.

**What changes for slice 1's client.** It is given the project's `hosts` today (`fero.connect(project)`). In slice 2 it asks the directory at `rendezvous` by default; with the directory off, `hosts` still works, and a client given one server's address finds the others through the members record.

**Health.** The directory this server hosts, if any: its entries and links; this server's own announcements and which directories hold them.

### 2.14 Settings, versions and a roll

**Settings.** A later open whose options differ from the resource's settings record is refused, naming the difference, unless an alter in progress allows its code hash (`meta-catalog.1`). An alter changes the settings record online, by an entry in the home log; a roll adds the new code hash first and removes the old one only after the roll (`.2`). A server becomes a copy of a group only if it can run one of the allowed code hashes, checked when it joins and by healing (`.3`). While the write gate is read-only, every group refuses every write, with the reason (`.4`). Each group takes up a settings version only once the home log has committed it, by an entry in its own log, and an alter is answered only once that entry has committed in every group (`.5`).

**Versions.** A resource's version is raised, by a home log entry, only once every copy of its groups runs a kernel that can speak it (`cluster-version.2`); a server that cannot is refused as a copy, when it joins and at the resource check (`.3`); once raised past a format change, it is never lowered (`.5`).

**Fold version.** Each group's log holds a committed entry naming the fold version in force from that index (`fold-version.1`), which names fero's way in too: the kernel's apply, the fold library and the seam's repairs (`.3`). A copy never folds an entry under another version (`.4`), refuses to serve a group whose version it cannot run (`.5`), and a roll raises it only after every copy said it can run it (`.6`). A copy whose `data` or Node.js version would fold a record differently is refused before any copy stops, and the refusal names the pair (`.7`).

**A roll** (DEP-01, OPS-05): each server in turn drains (2.7), restarts on the new build, catches up, and is handed its leadership back (2.6). The test is J's four-roll test, three copies onto new code in 10 s or less, with no failed call, no lost or doubled write, and a client paused for at most one hand-over; and a roll across two kernel builds as a test of the mechanism (5.3). Slice 1, with no drain, already rolls three servers by Ctrl-C in 2.1 to 2.7 s with no write refused, each server's pause about one election, 0.5 to 1.4 s *(measured by the hosting sketch on the cloud box, provisional)*; G10's frame writes the pause a drain must keep under as a number, against that.

**Derivers and methods during a roll** (the hosting sketch's finding 3). Each server runs the deriver, and whichever server leads answers a method, so while a roll changes app code, old and new code both derive and both answer calls, order by order, until the last old server stops: in the sketch the derived rows flipped between the builds dozens of times in one roll *(measured)*. `meta-catalog.2` allows that as written. Whether to accept it, to cut over once a deriver (once a life on the new code hash has run it, a life on an older one stops deriving), or to pause each deriver for the roll is the owner's, since users see it (7.3 item 4).

**A restart after a crash waits for the lease** (the hosting sketch's finding 4). A new life waits out a dead holder's lease even when its pid is seen dead (`dir-lease.6`), 9.3 s of the lease's 10 *(measured)*, so a supervisor that restarts a crashed server pays about 10 s a crash, which is DEP-01's bar for a whole roll. A shorter lease, or no wait for a holder whose pid is seen dead on this boot, each changes a rule's text or a dial users see: the owner's (7.3 item 12), before G10.

**What a code hash is in slice 2.** The design record says a code identity hashes the whole bundle: the app's modules, the lockfile, Node.js's major version and `data`'s build (NOTES 40, slice 2) *(checked)*. Which files make the bundle is something users meet when a roll is refused, so it is an owner point (7.3 item 4).

### 2.15 The recover command

For a group that has lost its majority for good (F-12, V5-26). The command lists the writes that may be lost before it changes anything (`recover.1`); refuses while any voter it would drop still answers (`.2`); and restarts the group on the copies that answer, from the longest log any of them holds, as a new config (`.3`). It raises the group's incarnation in its record, and for the home group in its own log and in what its members say on a resource check (`meta-directory.2`). A copy that sees a higher incarnation for its own group stops and comes back as a new copy (`.3`). Every resource check carries the home group's incarnation, so an old home copy that returns learns of a recovery from any member that has read it (`.7`).

**Old and new copies never mix messages.** A voter the command dropped may not be dead, only cut off; when it returns it still holds the old config and a term that may be above the new group's. If its Raft messages reached the recovered copies, a vote ask at a higher term would unseat their leader, and its appends could be taken as theirs. So every Raft frame names the group's incarnation beside the group (3.3), and a copy drops every Raft message of an incarnation below its own; a copy that gets one above its own stops and comes back as a new copy, the same as `meta-directory.3` by the home log, so the frame is a third way to learn of a recovery *(reasoned)*. With that fence, terms in two incarnations never meet, so the new group's terms need not start above the old ones. What the fence cannot stop: two old copies that are a majority of the old config, both cut off from the recovered one, can still elect each other and take writes under the old incarnation until they read the bump, in the home log or on a resource check. That is E-51's recovery window (LAYERS 8.4, fix 4), and the command says so before it runs. A client holds a group's incarnation from its resource check (SHAPES 7.5 field 12) and refuses an answer from a lower one *(reasoned; model 9, 5.2, takes the window with checks from other groups' members)*.

**Where it runs.** The listing and the refusal are the kernel's on the server the operator asks (a line call); the restart is a config forced on the copies that answer, by Node, from a recover record. In slice 2 it is a call on a server's handle, `server.recover(name, group, { list })`, with no command line tool (pick 16); its name and output are users' to read (7.3 item 2).

### 2.16 The read-again item

When a group's notices that the main thread has not taken pass a set number of bytes, the kernel drops that window's notices and its take gives one read-again item naming each row the window changed once, which `data` reads again (`row-store.8`). It replaces slice 1's one allowed stand-in, the kernel's pause past the set size of notices (STATUS Next item 1 (a); SHELL 2.8; ROWSTORE 5), which closes here. The item is SHAPES 10.3's kind 8, "read again", already drawn there for a listener that comes back (3.6).

### 2.17 Health in full

OPS-02: this is the first slice where things fail, so every wait shows its reason, and what the native threads are doing is in health and on the tape (BUILD 3.5). Health (call 4, SHAPES 10.5) gains each mechanism's rows named in 2.1 to 2.14, and each of `io`'s threads: what it is doing, and how long it has waited on what. Each row is checked by a test that makes its wait happen and reads it back (5.1).

### 2.18 The healing example

What the owner sees, as slices.json has it: a server dies, a spare is promoted, the dead one returns and leadership is handed back, each step named in plain words; then the same in terminals with a fourth server joining. The name is set here, at the slice's start: `examples/02`, run by `node examples/02/check.ts`.

`examples/02`: four servers on loopback and one client, each a terminal. `check.ts` starts three servers and the client, founds `orders` from the first open, and starts a fourth server as a spare. Then, printing one plain line as each step happens ("server 2 died", "server 4 is taking its place in group 0", "server 4 is a voter of every group", "server 2 is back", "server 2 leads group 1 again"):
1. it kills one of the three for good, its dir wiped, and checks that the spare takes its place in every group, the client's total never slipping;
2. it starts the dead one again, as a new machine since its dir was wiped, and then kills a leader with its dir kept, starts it again, and checks that its leadership is handed back after `settle.ms`;
3. it stops a server under `FERO_SUPERVISED` (a drain) and starts it again, with no failed call;
4. it stops all four by Ctrl-C and ends `ok`.

`settle.ms`, `evict.after` and `leave.ms` are short in the check, by its settings, so it runs in under a minute *(a guess)*. Its README runs the same by hand in four terminals, the fourth started last, so the owner sees it join; each server prints the same plain lines from its health.

## 3. Bytes

Every shape here goes into SHAPES first, as a draft edit at step G0 with its layout, and its golden files come with the step that first writes it (section 6). SHAPES is fixed for the build at slice 1's end with a list of fields left open (SHAPES 0); each below is on that list or is new. A change to a field slice 1 fixed is a card (BUILD 4, gate 3). G0 checks each below against the fixed list; two may touch fixed fields, the incarnation in the Raft verbs and the member change's place (7.1 item 6), and the rest are open or new *(reasoned)*.

### 3.1 The dir (SHAPES 6)

- **The group's files** (1.3): a group segment (its rows as 6.3's, all three kinds, a hard state row first, with an index by entry at its end), a snapshot (SHAPES 9), a part file, the bad marks. Each gets a file kind in 11.4. Closes SHAPES question 3's names.
- **The reserve segment**: a journal segment made as the spare is, named `reserve-<epoch>` (`journal.13`). Closes question 3's last name.
- **Two new journal rows** (6.3): the install row (the group, the snapshot's index and term, and whether the log after it is kept; 2.10), and the entry row's type, a normal entry or a member change, since a member change is not a batch (3.3). Row kinds are on 6.3's open list *(reasoned; G0 checks)*.
- **The boot record's field 4, the peer id**, is now made from the member name and the disk id (2.1). Closes question 5 for the dir.
- **The resource id file** (6.1): its bytes, a candidate or an adopted id and which (2.3), and its place, now inside the life's folder, sealed and carried forward (1.3). Closes question 16's part for it.
- **The store's id object**: one file a name in the `object` folder, the id and the project, written whole before it is named.

### 3.2 The link family (SHAPES 7.3)

- **`HELLO`** gains the disk id, after its member name, and the code hashes this machine can run (`meta-catalog.3`, checked when a machine joins and by healing; 2.14), and a role: a member, or a directory link (2.13).
- **`PING`** gains two flags beside draining and retiring, which SHAPES 7.2 field 2 already draws: disk full (2.1, 2.11) and drained (2.7).
- **The directory's messages**: `ANNOUNCE` (a resource held, or a machine with its room and code hashes), `WITHDRAW`, `LOOKUP` (project and name, or machines), `LISTING` (the addresses found). They ride member links to a directory and a client's link to a `rendezvous` address. New verbs in 11.1.
- **`HINT`**, a planner hint between servers: gone, lead or place, with its machine and groups (2.6). It needs its own verb: an `ASK` of kind 5 is already the hint that carries a resource check (SHAPES 7.5 field 4).

### 3.3 The Raft family (SHAPES 7.4)

- **The peer ids** in every verb are 2.1's. Closes question 5.
- **The group's incarnation** in every verb, after field 1's group, as a `varint` (2.15). Field 1 is marked "S" there, so G0 checks whether a field added after it is a change to a fixed field; if it is, it is a card.
- **`SNAPSHOT`**: the head (last index and term, the members at that index, the file's size) on the first chunk, then chunks of 64 KiB or less, each with its place in the file. Closes question 22's verb.
- **`QUIET`**, **`REPAIR`** and **`REPAIRED`**: as SHAPES 7.4 drafts them, with `QUIET` taking a kind byte for its three uses: "quiet at i" (`quiet-groups.3`), a follower's ask to wake the group (`.4`), and the log ends of the groups two servers share, each a last index and its term, sent when a link comes back (`.7`; 2.9). Closes question 11 for them.
- **`APPENDED`** gains a flag bit: the follower's main thread is not healthy (`watchdog.3`; 2.8). Raft's own fields are unchanged.
- **A member change** is Raft's own entry of the config change type, as etcd marks it, whose data is etcd's change: one peer added as a learner, promoted, or removed. Raft must know an entry is a member change to apply it, so it cannot ride inside a batch. SHAPES 5.3 field 7 drafts a member change as a batch of entry kind 1; G0 takes that kind out of use (its number is not reused), and SHAPES 9's members field keeps etcd's config state. Closes question 11's body.

### 3.4 System records (SHAPES 8)

The home log's records (2.2) and every group's settings and fold version records (2.14), each a kind 4 record with its first body byte saying which (SHAPES 11.11): members, settings, slot table, group record (config, leader hint, incarnation, placement, preferred member or none), version, settings version taken up, fold version, recover (the operator's command: the group, its new incarnation, the copies it kept). Closes question 13 but its move entries (slice 3). SHAPES 8 settles the group record's fields as its members, its leader hint and its incarnation (state S), so the placement and the preferred member are fields added to a settled record: G0 checks them against SHAPES 0's list of fields left open, and if they are not on it, they are a card (7.1 item 6).

### 3.5 A snapshot (SHAPES 9)

Field 8, L2's tables (`judging-state.1`): slot sequences, each stream's high mark, kept answers and floor, the fence table, caller keys, the last writer time, each a block with its own checksum as the rows' blocks. Closes question 22's tables. The head gains a digest of the rows, for the history window's snapshot (2.10). The rows are in key order within each slot, so two copies' snapshots of one index are byte for byte equal *(reasoned; the `snapshot-equal` monitor, 5.1, holds it)*.

### 3.6 Across the line (SHAPES 10)

- **Calls**: `hint` (2.6), `recover` (2.15), `stop` with a leave flag (2.7). Their bytes are drawn at the step that builds each, after the owner's answer on their names (7.3 items 2 and 3).
- **Take items**: kind 8, read again, for a stalled main thread (`row-store.8`; 2.16); kind 4, picture installed, after a snapshot's install (2.10). Both are drawn in 10.3 already.
- **Health** (10.5): each row of 2.1 to 2.17.
- **The tape** (10.4): each new input is a tape kind, so a real life replays as slice 1's do (RECORDER): a dial's answer, a snapshot written, a snapshot chunk received, a snapshot send ended, a snapshot piece loaded, free space, a store answer, a directory message. A snapshot's cut makes effects, folded into the digest, not inputs.

## 4. Rules

Each slice-2 record, its section here and its step, is a table this page gains at G0, as SHELL 4 has for slice 1b, checked by the ledger gate (every id a page names exists) and by `rule-scan` once code carries the markers. Three things the table must hold:
- **Every record has a step** of section 6, or is moved by a card.
- **Each record says where its code lives**: the kernel, `directory`, `io`, or the TypeScript, as 1.1 maps them.
- **Each record that can be switched off has a named test that turns red** (T4, BUILD 4.3), at 85 % for the slice.

## 5. Tests

### 5.1 The world

The full-stack world (slice 1's `sim` and `world/`) is where slice 2 is checked first, as slice 1 was. Each configuration and monitor below is written, and seen red on its planted mistake, before the code it checks (BUILD 3.2's "monitors first").

**What the world gains.** Machines become a set that changes: a machine may start late (a spare, or a joiner), die for good, have its dir wiped and start again as a new peer, drain and come back, or leave; the store's folder and the directory host are world services, the directory run by the `directory` crate's own code; snapshots, group segments and the trim run with a small size dial so they happen in every seed; hints come late, twice and out of order (DEP-17).

**New configurations** *(names a guess, fixed at each step's frame)*: `grow` (founding from one voter, machines arriving one by one), `heal` (four machines, one killed for good), `wipe` (a dir wiped and its machine started again), `hints` (gone, lead and place hints, stale, doubled and reordered), `drain`, `leave` and `roll` (clean stops, supervised and not, with calls forwarded through the stopping server, a whole project drained at once, and a roll through every machine), `quiet` (idle groups going quiet and waking, with links cut, machines crashed and a leader cut off while quiet: the quiet groups model's worlds), `stall` (a main thread stalled past the watchdog's wait), `trim` (snapshots, installs and the trim in every seed), `full` (a follower's disk full), `repair` (a bad batch, with `Rot`, repaired while a voter changes), `recover` (a group that lost its majority, recovered, with the dropped voters coming back), `homeless` (a machine holding a group but not the home group), `dirhost` (the directory's host dies), `boxes` (machines on two boxes, one founding and one joining). Every slice-1 configuration keeps running and green; their seed lines move at the steps that change founding and ids, and each move is named in its commit (gate 6).

**New monitors** *(the builder's list; each holds named records)*:
- `voters`: once calm, each group's config equals its placement, and a group rests at two voters only while its resource has two machines (`growth.*`, `healing-self.*`); no config entry undoes the one before it while no machine comes or goes (the founding model's `NoChurn`).
- `one-change`: at most one config or placement entry in flight a group.
- `promote-now`: a promoted learner held the commit index and answered within the window (`healing-self.14`, `learners.3`).
- F-02 and F-04 over every heal: every acknowledged write applied once on every copy, and nothing seen undone.
- `snapshot-equal`: a loaded snapshot's rows and tables equal the source copy's at its index, byte for byte.
- `trim-safe`: no log dropped above a flushed snapshot, and no file deleted that something names (`raft-snapshot.4`, `.5`, `tier.10`).
- `bad-batch`: a copy with a bad mark neither votes nor stands, and clears it only after the good batch is flushed (`par-repair.*`).
- `directory`: a client never takes another project's or resource's copy for its own, and finds a live copy whenever the directory lists one (E-51's D1 and fix 2).
- `record`: each group record equals its group's config within a bound once calm (`meta-directory.1`).
- `handback`: once settled, each group's preferred member leads it, with at most the cap's transfers in flight (`handback.*`); and preferred members are spread: once calm, no machine is preferred for more groups than an even share, rounded up, plus one (2.2).
- `quiet`: a quiet group sends nothing but pings, and a write wakes it before it is judged (`quiet-groups.*`); with every machine and link up, no copy stands again and again for ever, and a cut-off leader steps down within its bound (the quiet groups model's `NoStuck` and `NoDeafLeader`, 2.9).
- `stop-calls`: no call forwarded through, run by or forwarded to a draining or leaving server ends `unknown` before `leave.ms`, and a whole-project drain hands nothing over and ends once its calls have ended (2.7).
- `watchdog`: a stalled main thread leads no group past the watchdog's wait plus a hand-over, and its server still votes (`watchdog.*`).
- `incarnation`: no copy under an old incarnation serves after it saw a newer one, and no Raft message crosses incarnations (`meta-directory.3`; 2.15).
- `one-id`: no two copies of one name hold two ids; a box that does not found never asks the store (2.3).
- `born`: no copy is made but from a leader's append or snapshot, and a new copy neither votes nor stands until its config names it (2.5).
- `boot-same`: after a power cut at any disk call, each group's log, term and vote at boot equal what it had flushed, with the journal cut or not (2.10).

**The sweep** (S8) gains the new configurations, 1,000 seeds each green, and the T4 tally gains slice 2's switched records.

### 5.2 Models

DEV-03 counts the design record's way for slice 2's models (V5-62, card 0003's question 5): each guard and update dropped alone to find which are rules, those rules' mutants made by a script, an equivalent set aside only by a mechanical check, and a rule the slice's frame never reaches counted later; each model's reading, with those lists, is written before its mutants run. The script and its self test are built and reviewed ([models/tools](../models/tools/README.md)). Owed by slices.json and BUILD 3.5:
1. **E-51, E-52 and E-59 as monitors on real code**: the world's `directory`, `voters`, `promote-now` and `record` monitors carry their properties (5.1).
2. **GROUPS 4.2 models 1 to 3**: models/founding already holds them at 90 % of its planted mistakes (slice 0) *(checked: slices.json, slice 2's models)*; slice 2 runs it again on the design as this page builds it, with the store's create and the candidate.
3. **Founding with the directory**: E-51 took founding as one atomic step and modelled no dials or hints; this model takes LAYERS 8.2 step 9 with the directory, the dials and the hints. **Run** ([models/heal-founding](../models/heal-founding/README.md), two specs): the design as first written failed twice, growth's churn and the spread of preferred members, and three fixes (2.2, 2.4) hold on every bound, up to 6,523,155 states; mutants 67 of 68 and 41 of 41 against the bar of 85 % *(checked)*. It also found that `slot-move.22` does not keep a founding group from taking writes at one voter (7.3 item 5). Its next run takes the pick as the home group's apply makes it (2.2), before G5's code.
4. **A clean stop behind a partition**: `clean-stop.*` with a leaver cut off from part of its groups.
5. **Many elections at once after a crash**: a machine that leads many groups dies; every group elects, with the hand-back's cap and the watchdog.
6. **The row store's window mark** (moved here from slice 1 by V5-58), with its three planted mistakes, before any thread but the kernel's reads the row store. This page keeps every read on the kernel thread (pick 8), so the model gates no slice-2 code, and runs as placed.
7. **`par` on batches** (LAYERS 1.6, owed): a damaged header, a voter change during a repair, one journal a process, `REPAIR` and `REPAIRED` lost, late or doubled.
8. **Quiet groups with failure detection** (K-22, G-30; LAYERS' `quiet-groups` row): a leader dies or is cut off while its groups are quiet, the pings standing in for heartbeats, the wake ask and the log ends lost or late. Before G11's code. **Run** ([models/quiet](../models/quiet/README.md)): the first form failed, and five fixes hold on every bound (2.9) *(checked)*; its mutant score is owed, its run under way.
9. **The home group's recovery window** (LAYERS 8.4 fix 4, owed): after a recovery of the home group, old home copies that return, with resource checks from other groups' members carrying the incarnation (2.15). Before G14's code.
10. **A format raise with a copy down** (NOTES 40, slice 2): a resource's version or fold version raised while one copy is down, which comes back on old code (2.14). Before G10's code.

Each model the design record owes that this page does not take is the owner's to drop; this page drops none.

The models need TLC (`TLA_JAR`, the TLA+ tools' jar).

### 5.3 Pins

Every frame below is written before its first run, on this page at its step, and judged on the laptop; cloud numbers are provisional (V5-41, V5-47). Every earlier pin runs again at the slice's end.
- **PERF-12**: 2,000 idle groups in one process send nothing of their own and use at most 1 % of a core; idle frames at most one ping a member pair a `ping.ms`.
- **OPS-02**: a health test per failure (2.17).
- **OPS-05**: a roll across two kernel builds, as a test of the mechanism.
- **F-12**: the recover command (2.15).
- **Recorded, no bar id**: the time from a death to a healed group; restart time; the hand-back's pace and a group's idle memory, measured again in Rust (E-53 and E-36 measured them in the design's prototypes); many elections at once after a crash of a machine that leads a third of the groups (LAYERS' owed runs); the watchdog in a real group, its gap against E-63's 0.52 to 0.55 s.
- **A roll at 1,000 and at 10,000 resources a process** (LAYERS' owed runs): three copies, the time to roll and the client's pause, recorded beside DEP-01's run.
- **DEP-01**: three copies roll onto new code in 10 s or less, with no failed call, no lost or doubled write, and a client paused for at most one hand-over (J's four-roll test). G10's frame writes the pause as a number. Without a drain, slice 1 pauses 0.5 to 1.4 s for each server it rolls (2.14).
- **SC-11, as far as slice 2 reaches**: a quiet group sends nothing, and idle groups cost under 1 % of a core (PERF-12). Its project clauses are after the first build (V5-64: one project a process).
- **SC-13, as far as slice 2 reaches**: a resource created within C + 10 ms, a cold one opened within 5 ms, an idle one at 2 KB or less on each member that holds it, sending no frames of its own. Its drop and limit clauses wait on card 0003's question 2.
- **The byte rate's run** (LAYERS 1.6, owed): a 4 MB catch-up beside live writes, with and without the cap; it sets the cap's default.

### 5.4 Gates

The twelve gates of the project's instructions run as before, on every change. Slice 2 adds: the new configurations green on seeds 1 to 200, twice with the same lines; the `directory` crate's event table and its markers' bites; each model's run by its reading; `io`'s new tables (the store, snapshots and segments under the power-cut sweep, the reserve, repair).

## 6. Order of work

**When code may start.** Pages, bytes on paper and models go on now. Code waits: on the laptop PERF-08 passed and PERF-09's per-process half missed, 269,992 writes a second against 500,000, which is BUILD 3.4's kill line. So server 1's time under PERF-09 is measured, one round of cuts goes at its cause, and PERF-09 is read on the laptop again; slice 2's code starts only after that reading, and if it still misses, the cause and its cost go to the owner (V5-63, card 0020's question 1).

| Step | What | What turns green | Size *(a guess, lines with tests)* | Waits on |
|---|---|---|---|---|
| G0 | SHAPES's draft edits (section 3); section 4's table; the other pages' edits this page makes (7.4) | `ledger-gate`; `rule-scan` | pages | |
| GM | The mutant script and its self test; the models of 5.2, each with its reading written first | each model's reading | models | |
| G1 | The world's frame: machines as a changing set; the new configurations and monitors written, each red on its plant | the monitors' plants red; every slice-1 configuration still green | 1,500 | G0; the laptop |
| G2 | Snapshots, group segments and the trim (2.10), local only: the cut, the file, the load at boot, the install row, the trim, the journal's cut, the hard links forward with the paused holder's rows | the snapshot and segment tables under the power-cut sweep; `trim`'s local half; `snapshot-equal`, `trim-safe`, `boot-same` | 2,500 | G1 |
| G3 | The reserve and a full disk (2.11) | the reserve's table | 500 | G2 |
| G4 | Members as machines: peer ids with the disk id, `HELLO`, pings' flags, gone, the members record, the table of machines and server numbers (2.1); dials from either side (2.5) | `wipe`; `raft-config.15`'s plant; the links table's row for two links that meet | 1,500 | G1 |
| G5 | The home group and its records (2.2); founding through the store on one box (2.3); a copy born from a leader's frame (2.5); growth from one voter, and the preferred member's first pick (2.4) | `grow`; `record`; `one-id`, `born`; `handback`'s spread; the store's table; model 2 | 2,500 | G4, G6, GM |
| G6 | Sending a snapshot, the byte rate (2.10) | `trim` whole; the byte rate's run, recorded | 1,200 | G2, G4 |
| G7 | The soft directory (2.13): the crate, the host and its port, announcements, finding; joining across boxes (2.3) | the crate's table; `dirhost`, `boxes`; `directory`; model 3 | 1,500 | G4; the owner's answer on the host's port (7.3 item 7) |
| G8 | Healing (2.5) | `heal`, `hints`; `voters`, `one-change`, `promote-now`; E-52's properties | 2,000 | G5, G6, G7 |
| G9 | The hand-back and lead hints (2.6) | `handback`; E-53's | 800 | G8 |
| G10 | Drain, leave and a roll; settings, versions and the fold version (2.7, 2.14) | `drain`, `leave`, `roll`; models 4 and 10; DEP-01 and OPS-05's frames; the roll at 1,000 and 10,000 resources, recorded | 1,500 | G9 |
| G11 | Quiet groups (2.9) | `quiet`; model 8; PERF-12's frame; etcd's 41 files still `ok` | 1,000 | G8 |
| G12 | The watchdog and the read-again item (2.8, 2.16) | `stall`; `watchdog`; model 5; the watchdog's gap, recorded | 1,000 | G8 |
| G13 | A bad batch and repair (2.12); the full disk's follower (2.11) | `repair`, `full`; `bad-batch`; model 7 | 1,000 | G2, G4, G8 |
| G14 | The recover command and the incarnation in Raft frames (2.15) | its table; `recover`; `incarnation`; model 9; F-12's frame | 800 | G8 |
| G15 | Health in full (2.17) | a health test per failure | 800 | G8 to G14 |
| G16 | The healing example, and the TypeScript (founding's open, finding, Ctrl-C, `busy`) | `node examples/02/check.ts` ends `ok` | 1,000 | G15 |
| G17 | The slice's end: stand-ins at 0, T4, the map, the simplify review, the pins on the laptop, every earlier pin again | BUILD 3.2's "a slice is done" | pages | all |

About 23,000 lines in all *(a guess; BUILD 3.5 guessed 4 to 8 weeks)*. G2 and G3 need no change to members, and G4 needs no snapshot, so G2 to G3 and G4 can run side by side; G7 can run beside G5 and G6, and G13 beside G9 to G12.

## 7. Risks, open points and owner points

### 7.1 Risks

1. **The world's rewrite is the largest piece.** Slice 1's world holds its servers fixed; making them a set that changes touches every configuration. G1 keeps every slice-1 configuration green before any new mechanism lands, and names each seed line that moves.
2. **A snapshot cut could stall the kernel thread.** It is cut in bounded pieces a step (pick 8), with a counted pin on rows a step; the kernel's step at the 99th percentile while a snapshot is cut is recorded beside slice 1's (PERF-08's split).
3. **Heartbeat answers that Node makes** for quiet groups (2.9) use the port as it is, but they are answers no follower sent. The `quiet` configuration plants a leader that keeps a dead voter active this way. The quiet groups model checked failure detection with them: the first form failed, five fixes of Node's own hold, and the plant turns its deaf-leader property red (2.9). If they are not enough in code, a change in the port goes to the owner first (7.3 item 6).
4. **Ids move.** Founding through the store gives each resource a random id, so every trace hash and seed line moves once, at G5. Slice 1's dirs (no user holds one) are refused `dir-version` by a slice-2 build *(reasoned; no release has shipped)*.
5. **Budget.** Since V5-62, slice 2 holds 142 of its cap of 143 (1.1), and a rule that makes a first open wait (7.3 item 5) would take the last place. A further rule this page finds it needs is a card.
6. **Byte fields after slice 1 fixes SHAPES.** The incarnation in every Raft verb (3.3), the member change's place (3.3) and the group record's placement and preferred member (3.4) touch fields marked fixed. G0 checks each against SHAPES 0's open list; any that is fixed is a card before G0 ends.

### 7.2 Open points (the builder's; each says when it closes)

1. **The hard links forward** (1.3): that a paused old holder cannot touch a linked file, held by the lease table's rows with a paused holder at every disk call of a boot that links and a power cut at each. Closes at G2's frame.
2. **"Answers now"** (2.4): two heartbeat intervals, read from the `APPENDED`s Node steps in; a full follower never answers now. Closes at G5's frame, against E-52's 13-step trace.
3. **When a snapshot is cut** (2.10): the log's size since the last, the journal held back, a learner's need; the dials' first values. Closes at G2's frame.
4. **The watchdog's wait** (2.8): 2 s *(a guess)*, above F-06's pauses. Closes at G12's frame; if users set it, its name is the owner's (item 9 below).
5. **A server holding a group but not the home group** (2.2): its log-mode reader on the home log. Closes at G5, with `homeless`.
6. **The spread of preferred members** (2.2): the placement's order at its first three, made by the home group's apply, and the `handback` monitor's bound. That form is reasoned until the founding model's next run. Closes at G5's frame.
7. **Two links that meet** (2.5): which one stays. Closes at G4, with the links table's row.
8. **A client bound to the first id it checks** (`soft-directory.13`; the founding model's probe): a directory entry that names an old id of the name, met before the client holds one, binds the client to it, and it refuses the real resource. In slice 2 a name keeps one id for good (no drop), so it is not met. Closes with `fero.drop`'s rules (slice 4) or E-33's carry-over across boxes, whichever comes first.
9. **The calls a stopping server finishes** (2.7): the `moved` and `no-leader` answers, the waits up to `leave.ms`, and the drained flag of a whole-project stop. Closes at G10's frame, after the clean-stop model.

### 7.3 Owner points

Each goes to the owner at the step that needs it, in plain words, not before:
1. **Card 0003** is answered (V5-62, V5-64). Still open from slice 1: SHELL 7.3 item 14, the paused holder, whose list this page extends to the store's create (2.3).
2. **The recover command's surface** (2.15): `server.recover(name, group, { list })` in slice 2, and what its listing says. Users read it. Before G14.
3. **The hint call** (2.6): `server.hint(...)`, its name and its shape. Users, and the platform, call it. Before G8.
4. **What a code hash covers, and app code during a roll** (2.14): which files make the bundle a roll compares, which users meet when a roll is refused; and what derivers and methods do while old and new code run side by side. Accept the mix: nothing to build, but users cannot tell when new code took over, and old code can take back rows new code derived. Cut over once a deriver (a life on an older code hash stops deriving once a newer one has run it): a few rules, a code epoch in the deriver's claim row. Pause each deriver for the roll: simple, but derived rows lag for the roll's length. Before G10.
5. **A new resource's writes at one voter** (2.3, 2.4). A new resource takes writes at one voter until growth promotes two learners, so a disk lost in the founder's first seconds loses writes it answered (LAYERS 8.2's design). This page first asked whether `slot-move.22` (no slot opens in a group with too few voters, slice 3) should come into slice 2 to close it; the founding model shows it does not *(checked: on or off, a founding group takes writes at one voter while three machines hold the id, since the rule speaks of the open only, and at the open the founder is the only machine listed)*. To close it the first open would wait until growth's first promotion, about one catch-up, which users see as a first open that waits for other servers; a rule for it costs one record, and slice 2 would hold 143 of 143. The choice: keep LAYERS' design, with health naming a group that has one voter; or make the first open wait. `slot-move.22` stays in slice 3 either way. Before G5.
6. **A change inside the port** (2.9), only if the heartbeat answers Node makes are not enough; the quiet groups model's five fixes need none. Before G11.
7. **The directory host's second port** (2.13): `links.1` says a process listens on one port. Widen its text to allow the directory's port; or run the directory as its own small process; or put it on member ports, which changes `rendezvous`. Before G7.
8. **`dir-lease.17`'s text** (1.3, 2.10): a retired folder's sealed group files are read whole and checked by their checksums, beside its words for journal segments; and a retired folder may be deleted whole by the trim, once nothing in it is needed. Without the delete, every life of a project that sleeps and wakes keeps its journal, about 200 MB a wake in the sketch. Before G2.
9. **Names and defaults users see**: `bulk.rate`'s default, from the byte rate's run (before G6); the smaller `election.ms` of a small project, `small-project-timers.1` (before G11); the health rows' names, `cluster.health` among them (before G15); the answer's name when a member refuses a third snapshot, `healing-self.18` (before G6); `standbys`, which slice 2 does not build for a resource of one group, so it is refused by name or built (before G8); the history's soft part and its alarm (2.10; before G2); and `handback.6`'s "first voter the stored placement names", which the page reads as the placement's first machine (2.2), whose words could say so (before G5).
10. **A tainted copy that heals** (2.12): a copy whose group is tainted at boot drops its files and comes back as a new copy, in place of the `group-tainted` stop, which closes STATUS's zeroed-hole point. Before G13.
11. **An open that comes too early** (2.13): what a client sees when it opens a name before any server it can reach has opened it. The page's lean: a server whose dir holds the name answers `retry`, and a client tries its other addresses on `wrong-cluster`, so the open waits; the cost is that a name typed wrong waits for ever, and a name's first open is still refused. Or a server takes no client link until its app's first opens are done: every client waits for the app's start, and a server cannot know every name its app will open. Or as slice 1: the open ends `wrong-cluster` at once, so a client must start after its servers have opened, and a roll can end an open. Before G7.
12. **A restart after a crash** (2.14): today a new life waits out a dead holder's lease, about 10 s a crash. A shorter lease, a dial users see: each holder touches its lock more often, and a slow disk or a long pause can make a live holder look dead. No wait for a holder whose pid is seen dead on this boot (`dir-lease.6`'s text): the pid must be read in the same boot and process namespace, since a reused pid or a holder in another container would look alive or dead wrongly. Or as it is: 10 s a crash, DEP-01's whole roll. Before G10.
13. **PERF-12's 1 %** (2.9): the idle groups' own work, or the whole idle process, ticks and timers included. The page's lean is the whole process, what a host pays; it is stricter, and an idle slice-1 server is at 4.6 to 6.9 % today. Before G11.

### 7.4 Edits to other pages

Made at G0, each with its reason: SHAPES (section 3); SYSTEM's slice line; server/DESIGN.md 2.4 (every server holds every group, in slice 1 only); SHELL 2.7 (member names, peer ids and who dials, slice 2's form) and 2.14 (what slice 1 leaves out, now built); ROWSTORE part 3 (the snapshot's cut read on the kernel thread, not the journal thread); client/DESIGN.md (finding through the directory, a group's incarnation held from the resource check, and 2.2's early `wrong-cluster` as 7.3 item 11 is answered); spec/SHELL.md 7.2 (the hosting sketch's two open points, pointed at 2.7 and 2.13); STATUS's Next (the stand-ins this slice closes: the notices' wait and `#sessions` opened by the start; the zeroed-hole point's line corrected, 2.12); CLAUDE.md's layout row.

## Sources

BUILD 3.2, 3.4 and 3.5; LAYERS 1, 2, 8.2 to 8.5 and 8.9; GROUPS 2.6 and 4.2; API.md's config table and sections 11 and 12; REQUIREMENTS (PERF-12, OPS-02, OPS-05, F-12, DEP-01, DEP-04, DEP-17, SC-11, SC-13); the design branch's E-29, E-37, E-49, E-51, E-52, E-53 and E-59; this branch's SHELL.md, SHAPES.md, ROWSTORE.md, crates/kernel/DESIGN.md 2.10, server/DESIGN.md 2.4, crates/io/src/names.rs, crates/kernel/src/node.rs, crates/kernel/src/consensus/mod.rs and crates/raft/src/rawnode.rs; NOTES 40; the ledger's 137 slice-2 records.

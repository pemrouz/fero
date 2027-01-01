# kernel

A **group** is one Raft group's share of a resource. This crate is a group's state on one copy: its rows, the **judge** that decides each write at the leader, and the **apply** that folds committed batches into the rows. Above the groups it holds **Node**, one server's kernel state: its links, the routing of asks, its own Raft copies, the live link's server half and the recorder's tape. It has no I/O, no clock and no random source, makes no JavaScript value and runs no app code. A time or a random seed comes in as a number, and what must be sent or written goes out as bytes. So the same inputs give the same bytes, and any run can be replayed. The shell ([io](../io/README.md)) runs it on real threads, disks and sockets, and the simulator ([sim](../sim/README.md)) on seeded schedules.

The why is in [DESIGN.md](DESIGN.md). Code cites it by section, as "DESIGN 2.7".

## The files

Each file's head says how it works.

**A group** ([DESIGN.md](DESIGN.md) 2.2 to 2.7)

| File | Holds |
|---|---|
| `group.rs`, `input.rs`, `effect.rs` | the door: `Group::step`, what goes in, what comes out |
| `view.rs` | what a caller may read, some of it as of the last take |
| `chunks.rs`, `place.rs`, `big.rs` | the rows: chunks of places, one row's place, a long row's bytes kept apart |
| `index.rs` | the key index and its keyed hash |
| `overlay.rs`, `end.rs` | keys judged with no place yet; a key's facts at the log end |
| `streams.rs`, `seq.rs`, `time.rs` | each writer's mark and kept answers; slot sequences; writer time |
| `judge.rs` | the judge: every check, in its one order |
| `reckon.rs` | the most bytes an ask can add to the open batch |
| `end_value.rs`, `shape.rs` | a row's value at the log end, read when a check, an op or a touch needs it; the walk that folds it |
| `whole.rs` | what is taken all or none, a batch, a room write or a merge, and its undo |
| `calls.rs`, `run_stream.rs`, `step.rs` | the running calls; `retry` behind one; a step's questions |
| `lapse.rs`, `expiry.rs` | sessions that lapsed; rows with an end |
| `batch.rs` | the open batch, the record writer, the seal |
| `tail.rs` | records judged and not yet applied, and the answers that wait on them |
| `apply.rs`, `fold.rs` | a committed entry, from its tail rows or its bytes; one change into its place |
| `lead.rs` | leadership gained and lost, a dropped proposal, a cut log |
| `window.rs` | the notices since the last take, and the rows as that take left them |
| `tally.rs` | the counters (feature `tally`) |

**Node** ([server/DESIGN.md](../../server/DESIGN.md) 2.5, 2.6, 2.9, 2.11 to 2.13; [spec/SHELL.md](../../spec/SHELL.md) 2.6, 2.15)

| File | Holds |
|---|---|
| `node.rs` | Node's options, inputs, outputs and step; the seals; the wake |
| `link.rs`, `route.rs`, `relay.rs` | links and frames; asks in and answers out; asks forwarded to a leader |
| `machines.rs` | Node's table of machines (`members.rs`): fed by links, frames, pings and ticks; the copies' voters; health's machine rows |
| `line.rs` | the calls the main thread's JavaScript makes |
| `live.rs` | Node with [flow](../flow/README.md): subscriptions, and pictures walked from the rows |
| `retell.rs` | what a write sent again is told past its kept answer, read back from its log entry |
| `sessions.rs`, `fresh.rs` | the leases of `#sessions`; fresh points |
| `lost.rs` | a table another server start took, closed, asked for again and taken back ([DISK](../../spec/DISK.md) 2.6) |
| `tape.rs` | the recorder's tape, and the digest of each step's effects |
| `consensus/` | Node's Raft: the drive (`mod.rs`) and its dials (`dials.rs`), its servers and voters, the votes it drops and whether a copy may stand (`peers.rs`), its config entries (`config.rs`), its log and the rows it hands `io` (`rows.rs`), a restore's rows replayed (`replay.rs`), its verbs, the looks a fresh read waits for (`voice.rs`), the pings, its quiet copies (`hush.rs`) |
| `hush.rs` | quiet groups in Node: each member's ping time, the `QUIET`s sent, and when a thread may park |
| `hub.rs`, `hub/` | the line over several kernel threads, and which thread a group runs on (`seats.rs`) |
| `handoff.rs` | what one kernel thread hands another |
| `grow.rs` | growth in a running server: each led group's `Heal`, the steps Node makes it and its one change to Raft, the batch or the home group ([HEAL](../../spec/HEAL.md) 2.4) |
| `space.rs` | a thread's free space as `io` posts it, its share of the disk and the snapshot room; each group's level set from it |
| `announce.rs` | the soft directory's links (numbered with `DIRECTORY`): a resource's home thread announces it at its open and on each new link and withdraws it at its close; the front pings each link ([HEAL](../../spec/HEAL.md) 2.13) |

**Groups that heal** ([spec/HEAL.md](../../spec/HEAL.md)). Each is pure state with its own tests. Node feeds `full.rs` (`space.rs`, above), runs `quiet.rs` beside each copy (`hush.rs`, above) and keeps a table of `members.rs` (`machines.rs`), founds through `found.rs`'s opener, its first entry and `home.rs`'s apply (`opens.rs`), and grows each group from one voter by `heal/`'s step (`grow.rs`); it calls none of the others yet.

| File | Holds | HEAL |
|---|---|---|
| `members.rs` | the table of machines: who is known, who is gone | 2.1 |
| `home.rs` | the home table, and a group's own records | 2.2 |
| `found.rs` | founding a resource, and whether a leader's frame may make a copy | 2.3, 2.5 |
| `opens.rs` | Node's openers: each open's store asks and answers (tape kind 5), the ids held, the first entry and the keep, and each open that waits for a holder (kind 15) | 2.3 |
| `heal/` | growth, healing, the hand-back and lead hints: the leader's step (`mod.rs`), each machine's word (`words.rs`), the preferred member's ask (`pull.rs`), the front's count of places (`cap.rs`) | 2.4 to 2.6 |
| `stop.rs` | a clean stop, a drain and a leave | 2.7 |
| `watch.rs` | the watchdog: is the main thread stalled | 2.8 |
| `quiet.rs` | when a copy goes quiet, and when it wakes | 2.9 |
| `snap.rs` | a snapshot's cut, load and install, and the trim floor | 2.10 |
| `full.rs` | a full disk: free space and its two levels, data writes and calls refused, a full follower, a short leader | 2.11 |
| `repair.rs` | bad batches, and their repair from a peer | 2.12 |
| `version.rs` | the write gate, and the checks on settings and versions | 2.14 |
| `recover.rs` | the recover command: its asks of voters and learners, which log, the listing, the refusal, the restart; the incarnation fence and a copy's hold, the check, and the links to send the check on | 2.15 |

## Use it

It is a library with two ways in. Each takes one input at a time and fills buffers the caller owns.

- **`Node::step`** is a server's. The shell's kernel threads, the full-stack world and a replay call it, and carry out what it gives back.
- **`Group::step`** is one group's alone. `step_held` also lends the judge the sealed batches not applied yet. The runs beside the plain model, the event tables and the bench use them. DESIGN 2.4 lists each input and what the caller owes.

A mistake of the caller's, or a log that cannot be right, is a panic that names it, never an answer.

| Feature | Turns on |
|---|---|
| `switch` | one rule marker at a time can be switched off, to show that its tests bite |
| `tally` | the counters that the counted pins and the simulator read |
| `overlay` | another way to keep the log-end value, for one timed test |

None is on by default, and a build that ships has none. A workspace-wide run turns `switch` and `tally` on here, since the simulator asks for them, so run the crate alone too:

```sh
cargo test --release -p kernel                          # as it ships
cargo test --release -p kernel --features switch,tally  # with the bites and the counts
node tools/kernel-switch.mjs                            # must end `ok kernel-switch`
cargo run -q --release -p sim-run -- kernel-events      # the event tables, through the door
sh perf/kernel-vs-best/run.sh                           # timed, on a quiet box
```

`node tools/gates.mjs --list` prints every gate. DESIGN 5.4 says which ones a change here owes.

## How it is tested

An id that is switched off must turn a named row red. The switch is one for the whole process, so such a test runs in a process of its own. Files are in `tests/`.

| Test | Holds |
|---|---|
| `door.rs` | effects cleared first, a new group's views, a group's slots |
| `store.rs`, `index.rs` | places, long rows and the key index, beside plain models |
| `judge.rs` | the order of checks, repeats, refusals, the log-end read, a deriver's marks |
| `values.rs`, `batches.rs`, `expand.rs`, `now_push.rs` | field guards, `equals` and ops; all or none; merges and room writes; `now` and `push` |
| `ttl.rs`, `lapse.rs`, `cap.rs` | rows with an end; lapsed sessions; the seal at 1 MiB |
| `calls.rs`, `step.rs`, `step_end.rs`, `steps_alone.rs`, `run_stream.rs` | a call's take; a step's questions, its end, and 1,000 seeds of steps against their model; `retry` behind a live call |
| `tail.rs`, `apply.rs`, `runs.rs` | the seal, the commit and the apply from tail rows; the apply from bytes; a merge folded in one pass |
| `lead.rs`, `window.rs` | gains, losses, drops and cuts; the take, listening and the reads as of it |
| `node.rs`, `sessions.rs` | links, frames, routing, relays, the wake, the line and `flow`; the leases |
| `retell.rs` | a write sent again is told all its first answer said |
| `raft_door.rs` | Node's Raft: what waits for the disk, and a peer's verbs |
| `tape.rs` | each input on the tape as `wire`'s golden bytes, and the digest |
| `threads.rs`, `hub.rs` | Nodes of several threads, hand-offs carried by hand; the hub's merge, router and splits |
| `credit.rs`, `log.rs` | credits and pacing (spec/SURFACE.md 5.19); the log over a link: a read of the log by its link's number, a sub's own `CREDIT` to its thread (spec/LOG.md) |
| `alloc.rs` | no heap call a record in steady state (CP1) |
| `rules.rs` | the walls, below, a file each in `walls/` |

Each file or folder of healing has a set named after it. `<name>.rs` runs its rows, kept in a folder beside it (`machines/` for `members.rs`, else the plural), then switches each of its ids off in turn ([rule](../rule/src/plants.rs)); `PLANTS_SHOW=<id>` prints every row one id turns red. `<name>_room.rs` holds its hot path to no heap call. `<name>_speed.rs` is a timed reading. `version.rs` shares the last two with `stop.rs`.

The timed readings, `*_speed.rs` and `*_time.rs`, are ignored in the suite. Each one's head has its command.

A test shows that a rule bites by running itself again in a process of its own with the rule off ([copy](../rule/src/copy.rs)). `common::group` switches the rule off there, and a test that reaches a marker with no group calls `common::arm`. `common/peers.rs` plays a Node's Raft peers.

A test of one group builds its asks with `common/ask.rs` and gives them on the bench of `common/bench.rs`, which keeps the log beside the group and reads each answer into named fields. `common/notices.rs` is the plain model of a take, and `common/timing.rs` the loops of the timed readings.

From outside, `sim` runs the kernel beside a plain model and in the full-stack world, native and as WASM (DESIGN 5.2, 5.3), and [codec-guard](../codec-guard/src/main.rs) holds the apply's rows to the client's fold.

## The walls

`tests/rules.rs` reads the source and the manifest, and plants bad lines to show that it sees them. Each wall is a file of `tests/walls/`, whose head lists every ban with its reason (DESIGN 1.2).

- **Dependencies**: [wire](../wire/README.md), [rule](../rule/src/lib.rs), [flow](../flow/README.md) and [raft](../raft/README.md), no other, and no build script. Only `src/consensus/` names `raft`.
- **`no_std`** with `alloc`, and no `unsafe`.
- **Nothing that could make a replay differ**: no clock, random source, setting or file read while building, no `HashMap`, no float, no `usize`, no code picked by the target.
- **No shared state**: no `static`, lock, atomic or use of an address (CP7).
- **Counted sites**: a copy on the take's path (CP2), a hash or a record read on a leader's apply (CP4), a way to a stream's layers (PK7), and a read of a whole frame or ask (`links.8`) may stand only where the test lists it, with its reason.

`tests/alloc.rs` scans for words that make a heap block in the same way. Such a scan cannot see what the compiler infers. The backstop is the compare of the native and WASM builds (DESIGN 7.1, risk 10).

## Where the why is

- [DESIGN.md](DESIGN.md): the judge (2.5), the tail and the apply (2.6), dropped proposals (2.7), rules and plants (4), tests and pins (5), open points (7).
- [spec/SURFACE.md](../../spec/SURFACE.md): guards and ops (5.6), batches (5.8), merges and rooms (5.9), rows with an end (5.13).
- [spec/SHAPES.md](../../spec/SHAPES.md): every byte. [spec/ROWSTORE.md](../../spec/ROWSTORE.md): how the row store keeps its rows, and why.
- [server/derive/DESIGN.md](../../server/derive/DESIGN.md) 2.9: a deriver's marks. [spec/RECORDER.md](../../spec/RECORDER.md) 2: the tape. [spec/SHELL.md](../../spec/SHELL.md) 2.15: groups that share threads.

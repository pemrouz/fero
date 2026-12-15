# The recorder and its trace: the design for slice 1, before its code

The recorder of kernel inputs, its tape, and the one trace format simulated and real runs write: a design, not code. Code and commits cite it by section, as "RECORDER 2.4".

## Before you read

**What it designs.** The recorder: every kernel input on a tape, whole and in order, before the kernel steps on it; bulk bytes by a pointer into the journal; each line call recorded like a frame; a fault that stops only after the last inputs are written (`input-recorder.1`, `.2`, `.3`, `.5`, `.6`); in 1a in the simulator and 1b on real threads. One trace format (TEST-08). Replay of a tape as a failing seed (OPS-11(d), E-42) and of one method call (NOTES 40). TEST-02's lint and check. The viewer and the dashboard (BUILD 3.4).

**What it does not design.** Node, the world, its runner and seed line, the `Line`, time and ids: [the server page](../server/DESIGN.md). `client/src/world.ts` and the client's histories: [the client page](../client/DESIGN.md). The deriver: [the deriver page](../server/derive/DESIGN.md). The kernel's door and groups: [the kernel page](../crates/kernel/DESIGN.md). Slice 1b's journal, links and threads, past what the recorder needs. V5-4's timeline viewer (`timeline-merge.1`, `.2`, slice 7): this viewer follows one write by position and merges no timelines.

**Marks.** *(counted)*, *(checked: file)*, *(measured: where)*, *(reasoned)*, *(a guess)*: every size, dial and time is a guess. This page ran nothing, so *(measured)* names another's run. Line numbers as on 2026-12-07.

**Pages it cites.** BUILD, LAYERS, REQUIREMENTS: `docs/v5-space/*.md` on the `design` branch; **E-42**: `docs/v5-space/experiments/E42-recorder/README.md` there. SHAPES, NOTES, ROWSTORE, the ledger, slices.json: this folder. V5-n: [docs/DECISIONS.md](../docs/DECISIONS.md).

**Words.**
- **The kernel**, here: everything behind Node's one entry, `Node::step` (the server page 2.5): Node, its groups and the `flow::Links` Node owns and calls (its 2.11); from 1b, Raft too. It has no I/O, clock, thread or randomly ordered map (BUILD 2.4), so its effects are a function of its inputs.
- **An input**: one thing the kernel steps on: a frame, a tick, a line call, a Raft fact in 1a, an I/O completion in 1b. **The tape**: one life's inputs, in SHAPES 10.4's bytes; **an event**, one entry on it. **A life**: a process from start to stop or crash.
- **A journal pointer**: a first chain number and a count, naming journal rows. **The stand-in journal**: 1a's copy of a server's journal, as SHAPES 6.3's rows.
- **The effects digest**: a running hash of what the kernel handed out, on the tape for a replay to compare (2.4). **The trace**: a run's tapes, journals and, under a world, clients' histories (2.6). **Replay**: a fresh kernel fed a tape's inputs, its effects compared with the digests.

---

## 0. The picks, one line each

| # | Pick | Why |
|---|---|---|
| 1 | The recorder sits at the kernel's one way in, `Node::step`: it puts the input on a `Tape` the caller owns, then steps; a line call comes in as `NodeIn::Line` | One door (the kernel page pick 3); 1a and 1b run the same code (BUILD 3.2 guard 3) |
| 2 | "The kernel" is Node, its groups and `flow`, which Node calls in its step; Raft from 1b | A replay makes every effect again, `DELTA`s too *(reasoned)* |
| 3 | One trace format: the tape; a run's trace is its tapes, journals and, under a world, clients' histories; effects never stored | TEST-08; SHAPES 10.4 |
| 4 | The simulator's trace hash is a view: the seed line hashes the trace; the leader-path and P2 worlds keep theirs | The kernel page's gates 5, 6 |
| 5 | Raft's facts are a 1a-only tape kind (18), with `NodeIn::Raft`: the kernel page pick 1's exception, counted in slice 1's stand-in count, 0 at its end (BUILD 3.2 guard 3) | Raft sits outside Node in 1a (the server page pick 8) |
| 6 | Bulk bytes in 1a by pointer into a stand-in journal per server, as SHAPES 6.3's rows | `input-recorder.3` from 1a; final shapes first (BUILD 3.2) |
| 7 | A hand-in recorded whole | No journal holds it before the step; TE1 |
| 8 | Reads and the drain recorded, as `input-recorder.6` says; RC2 counts their share (NOTES 52); narrowing the rule is a card only if wanted | The rule as written |
| 9 | A digest every `every` inputs: 1 under a world, 1,024 live *(a guess)* | A replay compares, as in E-42 |
| 10 | The tape is the caller's, so a panic leaves every input on it, read even after a WASM trap | `input-recorder.5`; 1b's shell flushes the same buffer |
| 11 | In 1b the shell writes tape files, not JavaScript | No main-thread time (BUILD 2.2) |
| 12 | Call 5 kept: it copies the events since the last drain; no product caller in slice 1 | The world reads tapes by its exports |
| 13 | Replay: a `sim` world, one Node, no network, native and WASM | E-42's method |
| 14 | One call replayed under a world: the handler alone, fed by the replayed kernel | NOTES 40 |
| 15 | TEST-02's lint: one tool, `tools/clock-lint.mjs`; clock, random and timer names only in `client/src/world.ts` | BUILD 2.4 |
| 16 | TEST-02's check: two processes alike, and seeds A, B, A in one | A, B, A catches state left between seeds |
| 17, 18 | The viewer and dashboard: commands in `world/` that print lines and write one plain page each; a drawn timeline, or a page running a seed in the browser (about 1,000 more lines, *a guess*), is a card only if wanted | The least BUILD 3.4 asks |
| 19 | The tape's window: a size in bytes, a shell dial, no config key in slice 1 (TE7); a key is a card only if wanted | Question 23 as drafted |
| 20 | No client recorder: no slice-1 rule records one, so a real run's viewer runs from the ask's arrival to the `DELTA` leaving; one is a card only if wanted | The ledger as written |
| 21 | RC1's bar: tape and journal together at most 2 × the journal's bytes | E-42's threshold *(checked)* |

---

## 1. Where it sits

| Piece | 1a | 1b |
|---|---|---|
| The tape's bytes: header, framing, each kind's body, a strict reader, a running FNV-1a | `crates/wire/src/tape.rs` | the same |
| Recording and the digest: `Tape` | `crates/kernel/src/tape.rs`, called first in `node.rs`'s `step` | the same, on the kernel thread |
| The buffer's owner | the world (`crates/sim/src/full.rs`), drained after each outside step | the shell (2.12) |
| Bulk bytes | the stand-in journal, `crates/sim/src/full_journal.rs` | the journal |
| The fault path | `world/run.ts` | the shell's panic hook, in `io` |
| Replay | `crates/sim/src/replay.rs`, which joins `DRIVES_THE_KERNEL` at R5 *(checked: crates/sim/tests/rules.rs:435)*; an entry in `crates/wasm`; `world/replay.ts` | the same, with 1b's Node |
| One call replayed alone | `world/replay-call.ts` | a live tape's call: slice 4 (2.8) |
| TEST-02's lint and check | `tools/clock-lint.mjs`; `world/run.ts --again` | the same |
| The viewer, the dashboard | `world/view.ts`, `world/dash.ts` | the same, over a real run's dirs |

**Walls, each a test.**
1. `wire::tape` keeps `wire`'s rules (no dependency, `no_std`); `kernel::tape` the kernel's (no I/O, clock or `unsafe`).
2. The kernel never reads its tape: the event tables run each step with and without it and compare (5.2), so the recorder cannot change what it records, and RT1's on and off are like for like.
3. The recorder reads only the input it records and the effects the step handed out.
4. No product code reads a tape: a scan of `client/`, `server/` and `crates/kernel` finds no reader of `wire::tape` but `kernel::tape`'s writer.
5. No JavaScript on the recorder's path in 1b.

---

## 2. How it works

### 2.1 Recording at the door

```rust
// kernel/src/tape.rs
pub struct Tape { pub buf: Vec<u8>, inputs: u64, every: u32, digest: u64 }
impl Tape {
    pub fn new(every: u32) -> Tape;                       // every: inputs between two digest events
    fn put(&mut self, kind: u8, body: &dyn Fn(&mut Vec<u8>)); // kind u8, varint length, body (wire::tape)
    fn seen(&mut self, out: &NodeOut, filled: &[u8]);     // folds the step's effects and the bytes a line call filled; every `every` inputs, event 17
}
// kernel/src/node.rs: the server page's sketch (2.5); every input, a line call (NodeIn::Line) among them
impl Node { pub fn step(&mut self, i: NodeIn<'_>, tape: &mut Tape, out: &mut NodeOut); }
```

The order inside it, fixed:
1. **Record.** The input goes on the tape whole: its kind, its length, its body (2.2), for every input (`input-recorder.1`), and for every line call, a read and a drain among them, before Node chooses where the call goes (`input-recorder.6`). A read is a view in the kernel, not a door input (the kernel page 2.4), so `NodeIn::Line` is its one way in, and the only place a read can be recorded.
2. **Step.** Node's code takes the input: calls 1, 2, 7 and 8 go to the door, call 3 to `flow`, call 6 is served from the views. For call 5 nothing more: the caller copies the tape bytes since its last drain, since the tape is the caller's.
3. **Digest.** `seen` folds the effects into the digest (2.4): `out`, and for a line call the buffer it carried, filled up to `out.line` (the server page 2.5), since take items, read results and calls up go there, not into `out`.

The tape is a parameter, not Node's field: a panic in step 2 leaves the input on a buffer outside Node (2.5). `step` clears `out` and keeps its room, as the kernel's door does (the kernel page 2.4). The tape is in Node from its first commit (the server page's S3), so no Node code runs untaped.

**As built at R3**, before its first run, inside the server page's S3a:

```rust
// kernel/src/tape.rs, as built at R3
pub struct Tape { pub buf: Vec<u8>, /* the inputs so far, `every`, the running digest, whether it records */ }
impl Tape {
    pub fn new(header: &Header, every: u32) -> Tape; // puts the header first (wire::tape::Header); `every` of 0 panics
    pub fn off() -> Tape;                            // records and folds nothing: wall 2's test, and RT1's "off"
    pub fn inputs(&self) -> u64;                     // the steps so far
    pub fn digest(&self) -> u64;                     // the running digest
    pub fn stop(&mut self);                          // a clean stop: event 17 once more, if a step came since the last
}
```
- `put` and `seen` are the crate's own, so only Node writes a tape. Every event is put with `wire::tape::put_event`, in SHAPES 10.4's form, and the header with `put_header`; the kernel has no second writer of the tape's bytes.
- `input-recorder.1`'s marker is the record at the head of `step`. Off, the input is recorded after Node's code, so a step that panics leaves no record of its input (RP1). The record of a `NodeIn::Line` is inside `input-recorder.6`'s marker; off, the call is not recorded at all (RP4).
- A caller's fault that Node can see without stepping, a `Frame` whose bytes are not one frame by their length field, panics before the record, since the tape could not read that event (the server page 2.5, as built at S3a). Every other panic comes after the record.
- In 1a the tape is a buffer, with no file. The caller (the world's `Line`, call 5) copies `buf` from where it last drained, and may clear it; the tape keeps no mark of a drain, so a drain changes nothing in Node. The file, how it is synced and the cut of a zero tail are the shell's, at R10 (7.1 item 6).

### 2.2 What each input becomes

| Input | Half | Tape event (SHAPES 10.4 and 11.10, after stage 0's edits) |
|---|---|---|
| A frame from a client or member link: `PING`, `ASK`, `ANSWER`, `SUB`, `END`; from 1b the Raft verbs. A `HELLO` in a frame is a second one, which closes the link (the server page 2.11) | 1a, 1b | 1, frame received: the link and the whole frame; a frame's batches by pointer (2.3) |
| A link up or down (`NodeIn::LinkUp`, `LinkDown`); the peer's first `HELLO` comes in link up | 1a, 1b | 9, with the peer's `HELLO`, whose role is the link's member flag; 10 |
| A tick: the world's time in 1a, the steady and wall clocks in 1b | 1a, 1b | 3. In 1a the wall clock is world time (the server page 2.2), so writer time is on the tape; *as built at the server's S4a* (its 2.1, "Time"), the steady clock is the tick since the world began, in nanoseconds, not world time |
| A Raft fact: appended, committed, an entry to apply, gained with its tail, lost, dropped, cut, the leader known | 1a, a stand-in (pick 5) | 18, new (TE3): the entries by pointer |
| Bytes a link sent (`NodeIn::Sent`, for `flow`'s queue) | 1a; 1b by 7.2 item 2 | 20, new (TE2) |
| The log read below the ring: `LogFrom` and each `Past` Node feeds `flow` (the server page 2.11; V5-49 item 4) | 1a, 1b | 21, new (TE9): a `Past`'s batch by pointer |
| Call 1, hand in: runs' writes and own asks | 1a, 1b | 8: the buffer whole (TE1) |
| Call 2, take | 1a, 1b | 11 |
| Call 3, a local subscription's `SUB` or `END` (the server page's E9) | 1a, 1b | 19, new (TE2) |
| Call 5, drain the recorder | 1a (the world's `Line`), 1b | 15, new (TE2) |
| Call 6, read rows, in E6's five forms | 1a, 1b | 13 (TE8) |
| Call 7, listen | 1a, 1b | 12 |
| Call 8, open or close a resource (the server page's E5) | 1a, 1b | 14, new (TE2) |
| Call 4, read health | 1b | 16, new (TE2) |
| Fsync done, boot replay, bad batch found | 1b | 4, 6, 7 |

A tape file is one life's: SHAPES 6.2's header, file kind 3, with the life in the lease epoch's field under a world (TE6), then events. A row number on a read event is safe to replay, since a replay places rows the same way *(checked: SHAPES 10.1)*.

**As built at R3**, each `NodeIn` (the server page 2.5, as built at S3a) is one event, its fields as given:
- `Frame` is kind 1: the link and the bytes whole. `input-recorder.2`'s marker holds that; off, the frame goes on as two kind 1 events, its 12 header bytes, then the rest, and neither reads as one frame (RP2).
- `LinkUp` is kind 9, with the `HELLO` body as given, read or not; `LinkDown` kind 10; `Sent` kind 20; `Tick` kind 3.
- `Raft` is kind 18: the group, the fact's code, its index, term and target, its batches as one journal pointer from `first`, counting the entries whose bytes are not empty, and for a gain or a drop the tail's entries that hold no batch (`no_batch`). `input-recorder.3`'s marker holds the pointer. Off, the batches' bytes go whole into the event, after its pointer, so the event does not read (RP3).
- *As built at S3c* (the server page's 2.5, "The leader known"): `Raft` takes fact code 8, the leader known (TE3, SHAPES 10.4), and `wire::tape` writes and reads it. Its event holds index 0, the term Raft gives with it, and the target as the leader this copy now knows, the server's number plus one, 0 for none, at most 2^32, as a drop's target; its pointer has a count of 0 and a first chain number of 0, and no list of entries with no batch follows, as for the four other facts that name no batch (SHAPES 10.4 says "four", written before code 8; the leader known names none either). The strict read refuses by name (`Fact`) a fact 8 with an index other than 0, with a target past 2^32, or with a pointer of a count other than 0, and a code of 9 and up, as it refused 8 before. Golden files: `tape-raft-leader` and `tape-raft-leader-none`, and `bad-tape-raft-leader-index`, `-leader-target-wide`, `-leader-entries` and `bad-tape-raft-fact-9`, which is `bad-tape-raft-fact-8` with its code moved on.
- The calls: `HandIn` kind 8, the buffer whole; `Take` kind 11, its room the buffer's length; `Sub` kind 19; `Drain` kind 15; `Read` kind 13, its room the buffer's length; `Listen` kind 12; `Open` and `Close` kind 14. Node does not check a call's bytes: the line does, before the step (7.2 item 4).
- *As built at S3f*, on R1b's bytes (TE9; the server page's 2.11, "The log read"): `Log` is kind 21, a log read: the link, the sub number, then a form. `LogRead::From` is form 1: the log's first kept index, then the cut's positions as `(slot, sequence)` pairs, each slot once, rising, below 4,096. `LogRead::Past` is form 2: the entry's index and its batch as a journal pointer, count 1 from the batch's chain number, or count 0 and chain number 0 for an entry with no batch, Raft's own, whatever chain number the read gave. `input-recorder.3`'s second site holds the pointer: off, the batch's bytes go whole into the event after it, and the event does not read. A cut whose slots do not rise below 4,096 panics before its record, since the tape could not read it, as a `Frame` that is not one frame does; `wire`'s strict read refuses it `Bad::LogRead`, as it refuses a form other than 1 or 2 and an entry of two batches or more.

### 2.3 Bulk bytes by reference

Bulk bytes are batches (SHAPES 5.3) that the journal holds in arrival order (`input-recorder.3`). Everything else goes on the tape whole: an `ASK` is an input of a few hundred bytes and is not in the journal before the step *(reasoned)*.

- **1a.** The world keeps, per server, a stand-in journal: each batch Raft persists there, in order, as a SHAPES 6.3 row of kind 1 with its chain number and group (terms and votes stay Raft's). It survives a crash, as the memory disk does. A Raft fact's entries go on the tape as a journal pointer; the world persists an entry before it hands Node the fact, so a pointer names rows already written *(reasoned)*, which `tape-read` checks on every seed (R4; until then the world's `journal` monitor, below).
- **1b.** A follower's `APPEND` carries batches the journal writes after the step, so they are not there when recorded. The draft: the event names the chain numbers they get if written, and a batch the step does not write goes on the tape whole, right after (7.2 item 1).
- **As planned at S4a** (the server page 2.1, as built at S4a), before R4: `full_journal.rs` holds a plain row for each batch, its chain number from 1, its group, its index and its bytes, and keeps it across crashes. An `Apply` names its entry's row, 0 for Raft's own empty entry. A gain's or a drop's tail goes in again, side by side, before its fact (7.2 item 5). R4 writes the rows in SHAPES 6.3's form and checks every pointer (`tape-read`). *Built so at S4a*, but for R4's part: the rows are plain, and no check reads the tapes back yet. *Since S4a's review fixes* the world's `journal` monitor holds each pointer Node is given to its own batch's row, on every seed (the server page 2.1 and 5.2), and *since S4a's recheck fixes* it reads the pointer in the input Node takes, not the drive's fact before the world turns it into Node's. `tape-read`, R4's, will read each pointer back from the tape (6).
- **The window** (`input-recorder.4`, slice 2): the journal keeps what the tape points at. Slice 1 never cuts the journal (SHAPES question 3's draft), so every pointer holds in slice 1 *(reasoned)*.

### 2.4 The effects digest

- **What it folds**: every effect a step hands out, in order: answers, frames out, sealed batches, notices, take items, read results, calls up, the listener flag, `flow`'s frames. Bytes under a checksum the kernel made enter as that checksum *(reasoned; RT1 times it)*.
- **When**: every `every` inputs, event 17 holds the count of inputs so far and the digest so far; and once more at a clean stop. Under a world `every` is 1, so a replay names the first input whose effects differ.
- **The hash**: FNV-1a 64, which `wire` already has *(checked: crates/wire/src/slot.rs:32)* and the simulator's trace uses *(checked: crates/sim/src/trace.rs)*, made running.
- It is not a check against a torn file: the tape has no checksum of its own in slice 1 (TE7).
- **As built at R3**, after each step `seen` folds, in this order, each number as its bytes, low byte first: the count of `out.frames`, then each frame's link (`u32`) and its 12 header bytes, which hold its length and its checksum (SHAPES 7.1); the count of `out.closed`, then each link and code; the count of `out.proposals`, then each one's resource id, group (`u16`), the batch's length (`u64`) and its last 4 bytes, its checksum (SHAPES 5.3 field 10); `out.line` (`u64`); `out.wake` (one byte); and, for a take or a read, the caller's buffer up to `out.line`, whole, since take items and read results have no checksum of their own. A step with no effect still folds its counts of 0, so the digest moves at every input. `inputs` counts steps. After the step whose count is a multiple of `every`, event 17 holds the count and the digest. `Tape::off` folds nothing.

### 2.5 A fault

A kernel fault panics with its rule id in the text (the kernel page 2.4). By 2.1's order its input is already on the tape, and the tape is outside Node.

- **1a, native**: the panic unwinds, since the release profile sets no `panic = "abort"` *(checked: Cargo.toml)*. The runner catches it, writes the trace, prints the text, exits 1.
- **1a, WASM**: a panic traps the module; its memory stays readable. The table of tape pointers and lengths at an address fixed at reset (the server page 2.1) lets the runner read each tape's tail, write the trace, print the text and exit 1. The whole world stops, so a write surviving a fault is 1b's test (R11).
- **As planned at S4a**: the world keeps a tape a life, every life until the next reset. `full_tapes()` gives the table, fixed for the instance: for each server, its tape's pointer, its length before the step under way, and the end of the room kept for that step's record. Before each Node step the world keeps room for the record and the digest after it, filled with zeros, so the tape does not move in the step; after a trap the runner reads one more event there, or none when its first byte is 0. `full_tape(server, life)` gives a tape since its last read. *Built so at S4a*, the table kept at one address by moving it to the world of the configuration in use; a step whose record outgrows its room fails the world's `world` monitor. *At S4a's review fixes:* a restart points its server's row at the new life's tape at once, with an empty room (its length before the step and the end of its room both the tape's length, its header alone), so a trap before the new life's first step reads none of the old life's tape as the new one's; a runner reads one more event only when the room is not empty. A unit test holds that a row's length before the step is where the last step's record starts (its input's event, then the digest's, kind 17), and that a restart's row names the new tape with an empty room. *At S4a's recheck fixes:* a crash empties its server's room too. The row still names the last life's tape, whole, but its length before the step and the end of its room are both the tape's length, since no step is under way while the server is down. Before, a crashed server's row stayed on its last life's last step, with that step's room, until the restart, so a runner reading one more event after a trap read that finished step's record a second time; the tape itself was whole, so nothing was lost, but the extra event was not a step under way. A runner still reads one more event only when the room is not empty, and the unit test holds the row at a crash too. *Fixed at R5*, found by the first replay of the fault seed: a step done left its row on that step's room, so after a trap in another server's step, or in a monitor after a step, a runner read each such tape to where the step's record starts, then that record alone, and dropped the digest after it. Each such tape then ended in an input with no digest, and its replay said `no digest after it on the tape, and the replay went on`. Now a step done sets the row to the whole tape with an empty room, as a crash does, so only the step under way has a room. The unit tests hold the row after a step and before a crash, and the native fault seed holds every row after the trap: the server under way's room holds its record alone, every other row names its whole tape; that test fails on the code before the fix.
- **1b**: the shell's panic hook hands the recorder's buffer to the system in one write, with no fsync, then aborts with the text on stderr (`input-recorder.5`'s site). Raft's state on disk makes the stop safe (BUILD 4.3).
- **The test**, in both halves: an entry whose batch checksum is wrong reaches the apply, which faults naming `batch-checksum.1` (the kernel page 4.1). The tape's last event must be that input, and the replay must fault there with the same text: the crash arrives as a seed (BUILD 4.3).

### 2.6 One trace format

| Part | Simulated (1a) | Real (1b) |
|---|---|---|
| Each server life's tape | SHAPES 10.4, from the world's buffers | SHAPES 10.4 files, `tape-<epoch>-<first event number>` *(checked: SHAPES 6.1)* |
| The bulk bytes | the stand-in journal, SHAPES 6.3's rows | the journal's segments (SHAPES 6.6) |
| The clients' ends | the client harness's history lines (the client page 5.2) | none: no slice-1 rule records a client |
| The seed | the seed line (the server page 2.1) | none |

One reader reads both; a real dir is a trace as it stands. 1a's tapes hold kind 18 where 1b's hold member frames (7.1 item 2).

**The simulator's trace hash is a view of the trace.** Today it is an FNV-1a hash over every step's events, never stored *(checked: crates/sim/src/trace.rs, exec.rs)*; the leader-path and P2 worlds keep theirs (no Node; the kernel page's gates 5, 6, and its pick 26 stands). The full-stack seed line prints one hash over the executive's trace, then each server's tapes and stand-in journal, then each client's history, in endpoint order. So TEST-02's "same bytes" is "same hash", and a mismatch is found by comparing kept traces event by event. A trace is kept for a red seed or with `--keep`, else hashed and dropped.

### 2.7 Replay of a tape, as a failing seed

`crates/sim/src/replay.rs` is a world of one server and no network. It makes a fresh Node, hands it the tape's events in order through `Node::step`, reads each pointer's rows from the trace's journal, folds the effects into its own digest and compares at each event 17. It ends `same`, `differs at input n`, or `fault at input n` with the text. It runs native and as WASM; `world/replay.ts` runs it on a trace.

Three readings, fixed now:
1. **Fidelity**: every server tape of the 1,000-seed reading replays `same` (E-42: 18 of 18 *(measured: E-42)*).
2. **The check can fail**: on 100 tapes *(a guess)*, two neighbouring inputs swapped; at least one replay must differ, and the share is recorded. In E-42 an event a step late changed a follower's effects in 8 of 10 cases and the leader's in 0 to 2 *(measured: E-42)*.
3. **A fault** replays to the same input and text (2.5).

**As a failing seed.** A kept trace joins `world/seeds/` with a line saying what it shows (a fault and its text, or the red monitor). Every change replays each kept trace and wants that line; a fix's commit changes the line and says why, as the kernel page's gate 6 allows. The replay's speed is recorded (E-42: 75 to 115 times the run's *(measured: E-42)*).

**As built at R5, before its first run.** R5 is replay: of every tape the world makes, of a red seed's trace, and of the seeds kept in `world/seeds/`. Each line is a builder's pick (V5-40). What the first runs change is marked *(changed in the build)*. The checks and the plants each must meet are fixed here, before any run, and do not move after a result; a check may only get stricter after a run.

*What a replay feeds* (`crates/sim/src/replay.rs`, one function on bytes, so the runner calls it through WASM and a test natively).
- One server at a time: its tapes, a life each, in order, and its stand-in journal, in `full_trace`'s layout. Each life gets a fresh Node, made as the world makes it in that life: the project, the cluster of the configuration's size, the member id, the life's seed from the run's seed, the server and the life, and `flow`'s dials with the run's ring cap. One function in `full.rs` gives these, and both the world's life start and the replay call it, so the two cannot drift. Each life also gets a fresh tape with the recorded tape's header and the run's `every`.
- The rule a run switched off in the Rust half is switched off in its replay, before the first step, since a planted run's effects are the plant's.
- Each input event becomes the `NodeIn` it was: a frame, a link up or down, `Sent` and a tick as the event holds them; each call as its event holds it, a take's and a read's buffer `room` bytes of zeros; a Raft fact with its numbers, the leader known with its target less one, 0 for none; a log read's `From` with its cut, `Past` with its pointer's row, or no bytes for count 0. A fact's batches are the journal's rows from its pointer, in order. A tail is rebuilt from the fact's index, one entry an index: those `no_batch` names with their term and no bytes, the others the pointer's rows in order, each with the term its batch's head holds (the kernel checks the two are equal at a gain). A batch whose head does not read gets term 0: the kernel faults on its bytes before it reads the term.
- The journal is read as one segment a life, its rows kept by chain number. Their bodies are not read here: a kept fault seed holds a bad batch on purpose. A pointer to a row the journal does not hold ends the replay: `life <l>: input <n> names chain <c>, which the journal does not hold`.

*What it compares, and where it stops.*
- After each step, the bytes the replay's own tape gained must be the recorded tape's next bytes: the input's event (its record), then, after each `every` inputs, the digest (its effects). So with `every` 1 the replay names the very input whose effects differ, and it also checks that each event reads back into the input it was. The first difference stops the replay: `life <l>: differs at input <n> (event <e>, kind <k>): its record` or `: its effects`, `n` counting the life's inputs from 1 as the digest does, `e` the events from 0 after the header, as `same-bytes` counts them.
- A life ends `same` when the replay's tape has reached the recorded tape's end. A recorded tape whose last input has no digest after it, as a trap leaves it, wants the replay to fault on that input; when it does not: `life <l>: differs at input <n> (...): no digest after it on the tape, and the replay went on`.
- A replay gives `same` with the inputs it replayed, or the first difference's text.

*A fault* (2.5). `sim` has no `std`, so the replay does not catch a panic. Before each step it writes where it is into four `u64`s its caller owns, as the tape is the caller's: the life, the input, the event and its kind. After a native unwind or a WASM trap the caller reads them and names `fault at life <l> input <n> (event <e>, kind <k>): <text>`, the text without the place it was raised, as the runner prints a trap's. Natively a test catches the unwind; in WASM the four words sit at one address for the instance, which `full_replay_at()` gives, and the runner reads them after the trap with no call, as it reads the trap table, then makes a fresh instance.

*The WASM entry*, in a new file, `crates/wasm/src/replay.rs`: `full_replay(servers, seed_lo, seed_hi, server, every, ring_cap, lives, len) -> len`, on the input buffer's first `len` bytes in `full_trace`'s layout; 0 when `same`, with the inputs replayed, a `u64`, in the output buffer, else the length of the text it puts there. `ring_cap` 0 is `flow`'s own. The rule switched off is the instance's (`rule_off`). `full_replay_at() -> ptr`. `full.rs` gains only a helper that hands the new file its buffers and the rule switched off.

*The trace's run* (2.6). A replay of a kept trace needs what the run's Node was made with. R4's trace folder gains `run.txt`, one line: `config <c> seed <n> every <n> ring-cap <n|none> rule-off <id|none> rot <server|none>` (`rot` below). The runner's `Sim` remembers each dial it sets, and the recorder takes them at a seed's start, so `run.ts` does not change for it. `writeTrace` writes `run.txt` and `readTrace` reads it; a folder without one is refused by the replay, by name. *(changed after review)* `ring-cap` holds the cap each Node of the seed was made with, for every seed: the runner's dial (readers' 1), else the cap the config's Rust half makes its Nodes with (`behind`, `cut` and `cut-one`: 8 KB), else `none`, which is `flow`'s own. So a kept trace replays from its own files. An older `run.txt` with `none` for one of those configs is read as before: the replay takes the config's cap. *(changed at the client's C9c, client DESIGN 2.21 pick 9)* A replay takes the configuration, not its size: `full_replay(config, seed_lo, seed_hi, server, every, ring_cap, first, lives, len)`, and `full_replay_lines` and `full_replay_sent` the same way, each with the configuration's index in the world's table. Each life's Node is made with that configuration's `flow` dials (its ring, part cap, link queue cap and frame budget; `churn` has its own), with a ring cap the call names over its ring when not 0. `run.txt`'s `ring-cap` is the runner's dial, else the ring the module gives the configuration (`full_flow_dial`) when it is not `flow`'s own (`behind`, `cut` and `cut-one`: 8 KB; `churn`: 1 KB), else `none`; the world's TypeScript keeps no copy of it.

*The `replay` monitor* (5.1). On every seed, after `tape-calls` and `tape-read` passed each server's trace, each server's tapes are replayed: red `monitor: replay: server <s> <text>`, the trace kept as for any red seed. A replay that faults where the run did not is red the same way, and the runner's instance is made fresh. It runs wherever the tapes record, so on by default, and not with `--every off`; no new option. Its cost is read on the first runs and recorded, on the error stream beside the `tape` line: `replay <config>: <tapes> tapes, <inputs> inputs, <ms> ms a seed`. If gate 16's time with it goes past twice its time without, it moves behind an option and to a shard, as 5.5's gate 24 allows, marked as changed in the build.

*`world/replay.ts`*. `node world/replay.ts [<folder>...]` replays each trace folder, and with none, every kept trace under `world/seeds/`. One line a trace: `replay <folder>: server 0 same (<n> inputs, <l> lives); server 1 fault at life ...`. A folder that holds `want.txt` must give that line. It ends `ok replay: <n> traces`, else `FAIL replay <folder>: <line> / want <line>`.

*The fault seed* (2.5's test; 2.7's reading 3).
- What it is: `base` seed 1 with one batch gone bad on a disk. A new world dial, `rot`, names a server: the first `Apply` of a batch that server's copy takes while it does not lead has the batch's last byte, a byte of its checksum, flipped, in the entry Node is given and in its journal row, as a disk whose bytes changed after the write. That copy applies it from its bytes, and the kernel faults naming `batch-checksum.1`. A follower, so that no leader's `flow` reads the bad bytes first: a leader applies its own batches from its tail rows, and its `flow` alone would read them, which ends in the world's `flow` monitor, not in a kernel fault (the server page 2.11, as read at S3f's review). Switching `batch-checksum.1` off was weighed and left for that reason: every leader would seal bad batches, and its `flow` would find one first. `rot` is a dial of the world like the ring cap: the runner sets it through `full_rot(config, server)`, and `run.txt` names it. It is server 1 for the kept seed.
- Where it lives: `world/seeds/fault/base-1/`, the trace as `--keep` writes it, with `run.txt`, `seed.txt` (the run's red text) and `want.txt` (the replay's line: the server that faulted faults at its last tape's last input with the run's text, every other server `same`).
- `node world/replay.ts --fault [--keep <dir>]` makes it again in this tree, into a fresh folder of the system's temporary folder or `--keep`'s, and holds 2.5's test, in this order: the run is red by a trap whose text names `batch-checksum.1`; each server's tapes replay; exactly one server's replay faults, with the run's text, at its last tape's last input, which has no digest after it and is a Raft fact (kind 18); every other replay is `same`. It ends `ok replay fault: ...`, else `FAIL replay fault: <the first that fails>`, red as `the trace replays with no fault` when no replay faults. `node world/replay.ts --fault --keep world/seeds/fault` makes the kept seed, and `want.txt` with it.
- Every change replays the kept seed (`node world/replay.ts`, and a test in `world/test/`) and makes it again (`--fault`). A change that moves Node's effects moves the kept seed's line to `differs at ...`, and its commit makes the seed again and says why (2.7).
- `RULE_OFF=<id>:rust node world/replay.ts --fault --plant` runs the same with a rule off in the Rust half, and ends `ok plant <id>: red, <text>` when the check is red. With `input-recorder.1` off, RP1's second catch (5.3): the faulting input is not on the tape, so the trace replays with no fault.

*Native.* A test module in `replay.rs` replays every tape of seeds 1 to 20 of `base` and `solo`, and of `base` with readers, under the Rust driver, each `same`; makes the fault seed natively (`rot` on server 1 of `base` seed 1) and holds 2.5's test with the unwind caught; runs RP9 on 100 tapes; and holds each text by a row: a byte of an input's event changed (its record), a digest's byte changed (its effects), a tape cut after an input's event (went on), a pointer past the journal.

*The seed line's hash* (7.2 item 7). From R5 it is FNV-1a 64 over the executive's trace hash, then each server's trace digest (R4's: FNV-1a 64 over its tapes in life order, then its journal), each 8 bytes little-endian, in server order. It is folded in `full_client::finish`, so the native lines, the WASM build's and the runner's, with either clients, move alike. Every full-stack seed line moves once, in its own commit: only the hash, not the events or the counts. `tests/full_world.rs`'s three pinned lines move with it. Lines now move with `every` too, since a tape's digests are its bytes: R4's "with `every` above 1, no seed line moves" no longer holds, and the world keeps `every` 1. With `--every off` the tapes are empty and the journals still fold. The clients' histories are not folded yet (7.2 item 6).

*Plants*, fixed now, each counted only on a seed green with no plant:
- RP9, `node world/plant.ts RP9`: 100 tapes of `base` seeds 1 on with the TypeScript clients, taken as the runner reads them, each server's lives in order until there are 100. In each, two neighbouring inputs at a place drawn from the tape's number, their events swapped and its digests left where they are, then the tape replayed. At least one of the 100 must differ, a fault counting as a difference; the share is recorded (E-42: 8 of 10 on a follower, 0 to 2 on a leader). *(stricter after review)* At least 10 of the 100 must differ by `its effects` with no fault: the reading is 20, and a replay whose effects comparison is gone sees none of them, for the one difference the first rule asks for is then met by a fault or a record alone. It ends `ok plant RP9: <d> of 100 tapes differ (<f> by a fault, <e> by its effects)`. The native twin, in `replay.rs`'s tests, on 100 tapes of the Rust driver's `base` seeds.
- RP5's 1a twin, `node world/plant.ts RP5`: a copy of the tree in which `world/tape.ts`, reading a trace after a trap, drops the step under way's record from the room. The copy's `world/replay.ts --fault` must be red by `the trace replays with no fault`, and this tree's green. It ends `ok plant RP5: ...`.
- RP1's second catch: `RULE_OFF=input-recorder.1:rust node world/replay.ts --fault --plant` must end `ok plant input-recorder.1: red, ...` by `the trace replays with no fault`. Its first catch stays the kernel's fault table.
- R5 adds no rule id and moves none: `replay` is a check. Gate 17's spot checks of R4's ids run again with the replay on.

*What R5 leaves*: 2.7's reading 1 on the 1,000-seed reading (R5 reads gate 16's 400 seeds of each configuration); the replay's speed against the run's on the quiet machine; the replay of one call (R9); the clients' histories in a trace (7.2 item 6).

**R5's first runs** *(measured, provisional: this cloud box, two runs at once on its four shared cores)*. What the build changed from the picks above:
- `full_replay` takes one more word, `first`, the life of the buffer's first tape, so RP9 replays one tape alone, against its life's own journal segment: `full_replay(servers, seed_lo, seed_hi, server, every, ring_cap, first, lives, len)`. *(changed in the build)*
- A tape's header has its own checksum, so a changed header byte reads as `the tape does not read at byte 0: HeaderCrc` before any step; the replay compares no header. *(changed in the build)*
- The first `--fault` run found a bug in R4's trap table, fixed with its test (2.5, "Fixed at R5"): after a trap the runner read each tape but the one under way without its last digest. *(changed in the build)*
- The ring cap moves a replay only with the TypeScript clients, whose readers read past the ring; the runner's test of it runs them. *(changed in the build)*

What they read:
- **Gate 16**, with the replay on: 400 seeds each of `base`, `solo`, `methods`, `derive`, `crash` and `two` green, twice with the same lines; `--again` on `base` 1 to 100 ends `ok world: ..., again`. Every full-stack line moved once, in its hash alone, when the line's hash began to fold the servers' traces; nothing else moved a line.
- **The replay's cost**, a seed, beside the runner's whole seed: `base` 10.9 tapes, 7,520 inputs, 16.9 ms of 190 ms (9 %); `solo` 8.0, 1,163, 6.4 of 93 ms (7 %); `methods` 10.3, 23,425, 30.3 of 362 ms (8 %); `derive` 10.6, 10,164, 22.6 of 265 ms (9 %); `crash` 24.3, 11,280, 31.3 of 273 ms (11 %); `two` 10.8, 10,797, 23.4 of 267 ms (9 %). Far below twice the time without it, so it stays on by default.
- **The fault seed**: `node world/replay.ts --fault` ends ok. The run is red by `batch-checksum.1: entry 2 does not read as a batch: BadCrc`; server 1's replay faults at life 1 input 122 (event 242, kind 18) with the same text; servers 0 and 2 replay `same` (120 and 121 inputs). The kept trace is about 20 KB.
- **The plants**: RP9 `37 of 100 tapes differ (17 by a fault), from 10 seeds of base`; RP5's twin red by `the trace replays with no fault`, this tree green; RP1's second catch red the same way. The spot checks of R4's ids hold with the replay on: `input-recorder.6:rust` red on `base` seed 1 by `tape-calls`, `open.6:ts` red on `base` seed 1 by `open`; RP7 and RP8 end ok.

### 2.8 Replay of one method call

The question NOTES 40 leaves for slice 1: can one call be run again alone, from the recorder? Under a world, yes *(reasoned)*:

1. Replay the server's tape (2.7) to the take whose items hold the call (SHAPES 10.3 kind 2).
2. Make a fresh `data` Runtime whose backing reads the replayed kernel, and a `ctx` as the server page's run makes it (`methods.2`): `ctx.now()` is world time when called (the server page 2.2), so the replay sets it at each take it resumes from, from the tick before that take; `ctx.id()` comes from the life's seed and the call's link and ask number in its kind 2 item (`world.5`). The life's seed comes from the run seed, the server and the life, which the seed line and the tape's header give (TE6).
3. Run the app's handler, capturing each write and own ask it makes and its end as hand-in items (SHAPES 10.2, numbered as the server page's E1 and E2).
4. At each `await` of its own write, replay on to the take whose kind 9 item answers it, by the call's link, ask number and the write's number in the run; move `ctx.now()` to that take, resolve it and run on. Its reads are served by the replayed kernel, as of the last take replayed (`row-store.3`).
5. Compare the captured items, byte for byte, with that run's items in the tape's hand-in events, and its end with the recorded end.

It shows a handler is a function of its argument, its `ctx` and the rows as of its takes; one that keeps state between calls does not replay alone, and the replay names the first item that differs. The kernel's replay never needs JavaScript's clock: a live `fero.now()` reaches the kernel only inside a hand-in or an `ASK`, both recorded whole. Only this replay needs the ids, so a live tape's call waits for slice 4, where a method's ids come from the recorded input (NOTES 40).

**As built at R9, before its first run.** R9 is the replay of one method call: each call a `methods` seed ran, its handler run again alone, fed by the replayed kernel, and held to what the run handed down. Each line is a builder's pick (V5-40). The check and its plant are fixed here, before any run, and do not move after a result; a check may only get stricter after a run. What the first runs change is marked *(changed in the build)*. The steps above were written before S7b, when a run's own asks were to ride its hand-ins; as built, they go through the life's client (the server page 2.9, as built at S7b), so the picks below say how the replay meets them.

*What one call is.* A kind 2 item on a server's tape, in one life, named by its link and ask number, as its run is named (the server page 2.9). It is replayed from that item to the life's end: each take after it that holds an item for it (its writes' kind 9, its group's kind 3, its resource's close), each hand-in event that holds an entry of its run, and each own ask of its run's stream with the answers to it. A call whose resource the life closed before its kind 2 came starts no run, as in the main thread, and is not counted. A nested call (local link 0, bit 31 set) and a root call are calls like any other, each replayed alone; to the call that made it, a nested call is an own ask, answered as the record says.

*What the kernel gives.* The server's life replayed as R5 replays it (2.7), with one more output: for each line call, what Node gave the main thread, a take's bytes, an open's number, a hand-in's count. `replay.rs` gives it beside its own check, so the line view comes only from a life that replays `same`, and a new WASM export, `full_replay_lines`, in a new file `crates/wasm/src/calls.rs`, gives it for one life. The tape gives the rest: each hand-in event's bytes, each Tick's world time, each open's name.

*Steps.* The main thread's steps are not on the tape, but on `methods` their edges are: a turn begins with a take that gives bytes and its takes end with one that gives none (the `turn` monitor holds both), then come app code's calls in the macrotask, then at most one hand-in, `finish()`'s. A life's start is its calls before its first take. A step's world time is the wall time of the last Tick before it: a turn comes in a tick's last phase, after each live server's Tick (the executive's phases). A configuration whose main thread also steps in turns that take nothing (a reader's due, a deriver's pause: the deriver page's R4b pick 5) has steps no tape shows, so R9 runs on `methods` alone, which has none and is the one configuration with calls.

*What the replay feeds the handler.* For each call: a handler table made anew from the app (`world/server-app.ts` gives its `methods` table by an exported function, so the replay runs the same handlers, made fresh for the call) and a fresh `Run` of the product (`server/run.ts`), with the place the main thread gives it: the link and ask number, the resource's name and id (kind 10), its group and term (the last kind 3), its layout. The replay walks the life step by step, as the main thread does, with the call's own items alone: its kind 2 starts the run (or ends it at once, `no-such-method`); a kind 3 that loses its group, or gains it in a later term, ends it; a close of its resource ends it; its writes' kind 9 items end their handles. At each step's end, after one macrotask (the runner waits one before `finish()`), the run's `entries()` are its hand-ins for that step.

*Its own asks.* A run's own asks go through the life's client, which the whole life shares, so the replay gives each call a client of its own: the product's `Client`, on the line, made when the run makes its first own ask, and made as the life's stood then. Its clock is the life's client's: the world time of the life's step before this one, or this step's when the life made its client in this step (the life makes it in the step of its first `ASK` in a hand-in, which always leaves in that step). Its resend span is the life's, read from the life's write `ASK`s, whose time left (field 9) is that span. What the life's client had learned of the resource by then (an answer with a check, kind 9 to one of the life's asks), the call's client is told at once, as a `done` to its own hint with that check; what the life's client learned later, the call's client is told at the take it came in. Its stream is one of its own (`stream-numbers.15`). At each step's end, after the run's entries, it is ticked with the step's time and drained, as `finish()` does.

*Which recorded asks are the run's.* Each own ask in a hand-in carries its stream. The run's stream is the one whose first ask is in the hand-in of the step where the replay's run first sent one, that no earlier hand-in of the life holds, that no other call of the life took, and whose asks in that hand-in are the replay's, field for field but the three below. If two streams fit, the first in the hand-in is taken: the life's client sends its asks in the order made, and the replay runs a life's calls side by side, in the order they came, each with its own run and client. The run's later asks are that stream's.

*The answers it is fed.* Each answer the life's client took to an ask of the run's stream (kind 9, number 0) goes to the call's client at the same take, with the ask number the call's client gave that copy. The hand-ins' answers and the own asks' are the replayed kernel's; the replay makes up only the ask numbers and the `done` that tells the call's client the check the life's client had read.

*Reads.* A handler reads no row in slice 1a: `get` and `connect` in a handler are refused `bad-arg` until S6's backing, by the same code in the run and in the replay. Once built, each read is a line call on the tape (call 6) or a take's notices, and the replay serves it from the line view, as the replayed kernel gave it (`row-store.3`). `ctx.now()` and `ctx.id()` are not built (the server page's J12, open); once built they come from the step's time and the life's seed, as step 2 says.

*What `same` is, and how a difference is named.* At each step, the run's hand-in entries are the recorded entries of its call (verb 0, its link and ask number), in order, byte for byte; and its client's `ASK`s on its stream are the recorded ones on the run's stream, in order, byte for byte once three fields are set to the recorded ones: the ask number (the line link's count of all the life's asks), the stream id (drawn from the life's bytes) and the resource check (which the life's link sends once). Every other field is the run's own: its stream numbers, copy, call id, time left, path, and its item or call. A call replays `same` when every step to the life's end matches. Its first difference ends that call's replay, and the others go on. The text: `server <s> life <l> call <ask> on link <link> (<method> on <path>): differs at input <n> (event <e>): <item>`, `n` and `e` counted as 2.7 counts them, the item one of `hand-in <h>: its end`, `hand-in <h>: its write <k>`, `hand-in <h>: its head`, `hand-in <h>: one the run did not make`, `hand-in <h>: none where the run made one`, `own ask <c> copy <p>: its <field>`, `own ask <c> copy <p>: one the run did not make`, `own ask <c> copy <p>: none where the run made one`, or `its first own asks: no new stream of the step's hand-in`, `h` counting the run's hand-ins from 1 and `c` its own asks (their call id).

*Where the calls come from, and when.* Read in the run: the `call-replay` monitor runs on every seed of `methods` with tapes, last, after the client's monitors, so each other monitor's plant stays red by its own monitor first. Red: `monitor: call-replay: <text>`, the trace kept as for any red seed. Not with `--every off`. `node world/replay.ts --calls [<folder>...]` replays the calls of kept `methods` traces (`--keep`'s folders), a line a trace. A kept trace of a run with a TypeScript rule off replays with it off only when the same `RULE_OFF` is given. No `methods` trace is kept in `world/seeds/`: its tapes are some hundreds of KB *(a guess)*. Its cost is read on the first runs and printed beside R5's on the error stream, `call-replay methods: <calls> calls, <entries> hand-ins, <asks> own asks, <ms> ms a seed`; if gate 16's time on `methods` with it goes past twice its time without, it moves behind an option, marked as changed in the build. The 50 seeds of 6's R9 row are a guess, not a bar: R9 reads gate 16's 400 `methods` seeds, each call of each.

*RP11*, fixed now (5.3), counted only on seeds green with no plant: `node world/plant.ts RP11` makes a copy of the tree in which `stamp` counts its calls in a variable at module level and writes `(v + count) % 1000`, a whole number below 1,000, so no other monitor sees it; the copy's runner on `methods` seeds 1 to 3 must be red by `call-replay`, naming a `stamp` call and `its write 1` of a hand-in, and this tree's runner green on the same seeds. It ends `ok plant RP11: red, <text>`. A test in `world/test/` holds the item texts by rows, on one seed: a table whose `stamp` counts its calls names its write; one whose `boom` throws another text names its end; one whose `spread` writes another value names its own ask.

*Native.* `replay.rs`'s tests read the line view of every life of `base` seeds 1 to 5 under the Rust driver: one record a line call, in the tape's order, each take's bytes read whole as items, and each life `same`. The Rust driver makes no call, so the calls are the runner's alone.

*What R9 leaves*: a call on a live tape (slice 4, where a method's ids come from the recorded input, NOTES 40); a handler's reads (S6); `ctx.now()` and `ctx.id()` (J12); a call on a configuration whose main thread steps with no take (none has calls in slice 1a). R9 adds no rule id and moves none: `call-replay` is a check. No pick here changes a ledger rule's text, a budget, a speed bar, a fixed byte shape or what a user sees.

**R9's first runs** *(measured, provisional: this cloud box, its four cores shared with other runs)*. What the build changed from the picks above:
- A walk that cannot go on is red too, `monitor: call-replay: <why>`: a line view that is not the tape's, a hand-in or an answer for a call the life never ran, a call to a resource it never opened. The picks named only a difference; this is stricter. *(changed in the build)*
- When no new stream of the step's hand-in fits the run's first own asks whole, the one new stream whose asks have the run's kinds, call ids and copies, if there is one alone, is taken as the run's, so the compare names the field that differs (`own ask 1 copy 0: its item`) and not only `its first own asks: no new stream of the step's hand-in`. Red stays red: each of the run's asks must still be its stream's byte for byte. *(changed in the build)*
- The cost line reads `call-replay methods: <n> seeds; a seed: <calls> calls, <entries> hand-ins, <asks> own asks, <ms> ms (provisional)`, as R5's reads. The runner hands the replay its client maker and the world's bytes by `callFeed(tables)`, so a test gives its own tables. *(changed in the build)*

What they read:
- **Gate 16**, with `call-replay` on: 400 seeds each of `base`, `solo`, `methods` and `derive` green, twice with the same lines. No seed line moved: `base` and `methods` 1 to 400 give the lines they gave before R9.
- **Every call the same**: on `methods` 1 to 400, 54.2 calls a seed (21,680 in all, each kind 2 item of the run), held to 56.8 hand-ins and 72.6 own asks a seed, all `same`. So no call met a handler or a client that ran another way twice, and R9 found no bug.
- **Its cost**: 64.4 ms of a seed's 392.1 ms, one run alone (16 %); the same seeds before R9 took 310.1 ms a seed, so the runner takes 1.26 times its time without it, far below twice, and it stays on.
- **RP11**: `ok plant RP11: red, methods seed 1 at its end: monitor: call-replay: server 1 life 1 call 72 on link 2147483648 (stamp on totals.p4): differs at input 240 (event 478): hand-in 1: its write 1; this tree's green`. The first `stamp` call to differ is a nested one, on local link 0 with bit 31 set, made by a handler (`relay` or `fan`).
- **The test's rows** (`world/test/calls.test.ts`, `methods` seed 1): a `stamp` that counts its calls names `hand-in 1: its write 1`; a `boom` that throws another text, `hand-in 1: its end`; a `spread` that writes another value, `own ask 1 copy 0: its item`; with the world's tables the calls replay the same in the runner and again from the trace.
- **From kept traces**: `node world/replay.ts --calls` on `methods` seeds 1 and 2, kept by `--keep`, ends `ok calls: 2 traces, 76 calls`.
- **Native**: `replay.rs`'s line view test reads every life of `base` seeds 1 to 5, each `same`, one record a line call, each take read whole as items.

### 2.9 TEST-02: the lint and the check

**The lint**, `node tools/clock-lint.mjs`, ends `ok clock-lint`.
- It reads every file under `client/src/` and `server/` but `server/test/`: a `.ts`, `.mts`, `.cts`, `.js`, `.mjs` or `.cjs` file as code, and a `.json` file for its strings, since a `package.json`'s `imports` can name a module; a `.md` file is left alone; any other file fails, a `.tsx` or `.jsx` among them, since the lint cannot read JSX and Node runs a file of any ending once it is required. So no file steps around it by its ending; a linked folder is read like any other, a loop of links once. Comments are blanked and strings set apart by `rule-scan`'s `mask` *(checked: tools/rule-scan.mjs exports it)*, which reads the code inside a template's `${ }` as code; a `/` after a condition's `)` (`if`, `while`, `for`, `for await`, `with`) or a keyword such as `return` as a regex; and a `/` after `++`, `--` or TypeScript's non-null `!` as a division. A quoted string ends at its line, so a stray `'` or `"` hides at most the rest of its line; a stray backtick still hides up to the next one. The mask still misreads JSX text, and a `/` after `of`, `await` or `yield` used as a name, or after an object literal's `}`.
- Outside `client/src/world.ts` it fails on `Date`, `performance`, `hrtime`, `uptime`, `Math.random`, `crypto`, `getRandomValues`, `randomUUID`, `setTimeout`, `setInterval`, `setImmediate`, the modules `crypto`, `perf_hooks` and `timers` (with or without `node:`), `eval` and `Function(`. Each name counts anywhere in code: as a name, a property or a type. It also fails on what reads the same things by another road: names that hand out the time or wait on it (`DateTimeFormat`, `Temporal`, `requestAnimationFrame`, `requestIdleCallback`, `postTask`, `cpuUsage`, `resourceUsage`, `cpus`, `getReport`, an event's `timeStamp`, `timeline`, `waitAsync`, `Atomics`, `AbortSignal`, `PerformanceMark`, `PerformanceMeasure`, `PerformanceObserver`, a file's `mtime`, `atime`, `ctime` and `birthtime`, with or without `Ms`); names that are random (`createObjectURL`, a fresh id; `WeakRef` and `FinalizationRegistry`, the collector's timing); the name `random` anywhere in code, so `Math.random` however `Math` is reached; the name `Function` anywhere in code but after `instanceof`, as a type too, and a function's constructor called with text or through `call`, `apply` or `bind`, and `_compile` and the modules `vm`, `inspector` and `worker_threads`, which run text as code, and `child_process`, `cluster` and `wasi`, which run another program or a WebAssembly one that can read the clock; a string whose whole text, its escapes read, is one of the names, as in `Reflect.get(globalThis, 'D\x61te')`, or is `constructor` in brackets; a string whose whole text names one of the modules or is a `data:` URL, wherever it stands, so an import, `require()` or `getBuiltinModule()` of it, its subpaths (`timers/promises`) too; a `\u` escape in code, since `D\u0061te` is `Date`; and a relative path into `server/test/`, which it does not read, or to a file of an ending it does not read as code.
- The server page's wall 3 (its gate 14) and the client page's wall on `world.ts` call it; the client's ban on `net` stays its own.
- Its limits: a name built at run time (`globalThis['Da' + 'te']`), a function's constructor handed on and called later, a program started by another road, and code it does not read; `data` 5 reads `performance.now()` only in devtools hooks fero never installs *(checked: `data-5` kernel/runtime.ts:239, 263)*. The check is the net for both.
- `--selftest` plants each word, each road and each way the mask has read code wrong in a copy of a clean fixture, and wants red each time, named alone and at the planted line; reads that must stay green stay green, and so does the clean copy.

**The check**, on the full-stack world:
1. **Two processes**: `node world/run.ts --config <c> --seeds 1..200` twice gives the same seed lines (the server page's gate 16).
2. **A, B, A in one process**: `--again` runs each seed, the next, then the first again, and wants its two lines equal. Two processes running the same seeds in the same order make the same mistakes, so a counter at module level that a reset leaves alone passes check 1 *(reasoned)*; check 2 catches it.
3. **What makes it bite**: `base` and `methods` write `fero.now()` and `fero.id()` into some rows, and a handler writes `ctx.now()` and `ctx.id()` (the server page's J11, J12), so the values reach asks and hand-ins, so the tapes and the hash. Writer time is in every batch, from the ticks.
4. On a mismatch the runner names the first event that differs: process, life, number, kind.

### 2.10 The viewer

`node world/view.ts <trace> [--write <client>:<n>] [--html <file>]` replays each server's tape (2.7) and prints one write's hops (by default the first answered `done`), a line each: world time, time since the call, process, what happened, position. Every hop is found by an identity, never by time: the attempt (session, stream, number), the ask (link, ask number), the record's position (slot, epoch, sequence), the deriver's mark.

1. **The call**: the client's history line for the attempt (the client page 5.2).
2. **The ask arrives**: the leader's frame event whose `ASK` carries that stream and number, on that client's link.
3. **Judged and sealed**: the leader's replay seals a batch holding the record; its position is the write's.
4. **On the leader's disk**: 1a, the Raft fact "appended" for that batch; 1b, the fsync done that covers its row.
5. **At each follower**: 1a, that follower's Raft fact applying the entry; 1b, the `APPEND` received and its fsync done first.
6. **Committed**, then **folded** on each copy: the apply's notice at that position.
7. **The answer**: the `ANSWER` on the client's link with that ask number, whose version is the position; then the client's history line.
8. **The second client**: the `DELTA` whose run holds that position, from the server that serves its `SUB`; then its callback, from the client's line naming that position.
9. **The deriver**: on the server where it runs, the take whose kind 1 item holds the batch with that position (its local subscription, the server page's call 3; the deriver page's 2.1); the deriver's write going down, whose mark names the record's sequence (`srchi-marks.9`; the mark's bytes are the deriver page's); its record in `totals`, and its answer.

`--html` writes the same lines as one plain page with no outside files. A real run has no world, so there the viewer runs from hop 2 to the `DELTA` leaving.

**TEST-08's viewer test**, `world/test/view.test.ts`: on fixed `base` seeds, for each write answered `done`, it finds its input (a client's frame, or a hand-in or own ask), its ask (in a sealed batch, by stream and number), its records (one position, the same on every copy and in every `DELTA`) and its answer (whose version is that position), each once and in time order. It reads only tapes and journals, so it runs on a real run's dirs (R14).

**As built at R7, before its first run.** R7 is the viewer and TEST-08's test: `world/view.ts`, which follows one write through a kept trace hop by hop, and `world/test/view.test.ts`, which follows every write answered `done` on fixed `base` seeds. Each line is a builder's pick (V5-40). The checks and RP10's plant are fixed here, before any run, and do not move after a result; a check may only get stricter after a run. What the first runs change is marked *(changed in the build)*. The page's sizes and its three seeds are guesses, not bars.

*What the viewer reads.* A kept trace folder as R4 and R5 write it (`run.txt`, `seed.txt`, each server's tapes and journal segments), and from R7 the seed's history, `history.jsonl`: the same lines `--history` writes (the client page's 5.2), in the order the world made them. `--keep` writes it beside the tapes for each seed it keeps, and a red seed's trace holds it too, with the lines made up to the red. This closes 7.2 item 6, with one file a seed, not a file a client as its draft said: 5.2's history is one a seed, and its order across clients is the world's, which a file a client would lose. The seed line's hash does not fold the history yet: that would move every seed line run with the TypeScript clients, while other lanes compare lines across their changes, so it waits for a line move with another cause, as item 7 did (a new 7.2 item 9). A trace of the Rust stand-in clients has no history, and the viewer says so where a hop needs one.

*What the trace cannot give, and the one export R7 adds.* The tapes hold inputs. A write's seal, its `ANSWER` and its `DELTA`s are Node's effects, never stored (pick 3), and a replay makes them again (pick 2). So `sim`'s `replay.rs` gains the sent view of one replayed life, beside R9's line view and from the same walk: for each input, the frames Node handed out, each with its link, and the batches it proposed to a group's Raft, each with its group. A new WASM export, `full_replay_sent`, in a new file, gives it for one life, and only from a life that replays `same`. Everything else comes from what the trace holds: the tapes' events, the journals' rows, R9's line view (a take's items: kind 1's batches, kind 9's answers) and the history. Node and the world do not change.

*Time.* A hop's world time is the server's clock as its tape last told it: the wall time of the last Tick (kind 3) before the event on that tape, in milliseconds since the world's start, the unit of the history's `at`. An event before a life's first Tick takes that Tick's time. A history line's time is its `at`. So in 1a an input from a tick's early phases (a frame, a link's event, `Sent`, a Raft fact from a message just delivered) reads the tick before's time, at most one tick early; the network's least delay is one tick, so a hop on one server never reads earlier than the hop on another that caused it *(reasoned)*. Time is printed and checked for order, never used to find a hop.

*A write, and how `--write` names one.* A client's write is its attempt: its stream, slot and number, from its history `invoke` line, and its resource *(changed in the build: a client's writes to two resources can share a stream, slot and number, as 26 pairs of `orders` and `totals` writes do on `base` seed 1; the resource's id comes from the `ASK`, or from a hint's check name and its `ANSWER`)*. A server's own write (S5a) is an own ask in a hand-in (kind 8) of a server life: an `ASK` of kind write on a local link, with its stream, number and slot (its key's), and its link and ask number; it is named by its first hand-in, though a forward of it may be read first *(changed in the build: see R7's first runs)*. `--write <c>:<n>` is the `n`th write (from 1, a `cas` too) that the client of endpoint `c` (the history's `process`) invoked; `--write s<k>:<n>` is the `n`th own write of server `k`, in tape order over its lives. With no `--write`, the first client write the history answers `done`, else the first own write answered `done`. A handler's write is not followed: R7 waits on S5a, not on stage D.

*Each hop, by its identity* (2.10's nine, as 1a's trace holds them). Each server's lives are read in order, and a link is named within its life only, since link numbers start again at each life.
1. The call: the client's `invoke` line; for an own write, the hand-in event that holds its ask.
2. The ask arrives: each frame event, on every server's tapes, holding an `ASK` of kind write with the write's stream, number and slot. On a link whose up event's `HELLO` names a client it arrives, with its link, ask number and copy number; on a member's link it is a forward. A frame that does not read (a scripted bad frame) is passed over. A client link's endpoint is told by the stream its asks carry: a client link's first ask is a hint or a write with its session's id (SHAPES 7.5 field 4), and the history ties the session to its endpoint.
3. Judged and sealed: in each server's sent view, each batch proposed that holds a change record with the write's stream, number and slot. That record's position is the write's.
4. On the leader's disk: the sealing server's Raft fact `appended` (1) at that batch's index. A batch's index is the index of an apply fact (3) whose pointer's row holds the same bytes.
5. and 6. At each follower, committed, then folded on each copy. In 1a the world's Raft keeps a follower's entries outside Node, so the first a follower's tape shows of the write is its commit and its apply, as the leader's: each copy gets a `committed` line, its first commit fact (2) of the group at or past the index before its apply in that life, when one came, and a `folded` line, its apply fact at the index, whose pointer's row holds the batch. A copy that applies the index again in a later life is counted, not printed.
7. The answer: on the server that took the write's latest copy (its highest copy number) on a client's link, the `ANSWER` in its sent view on that link, in that life, whose ask number is that copy's; then the history's `ok` line. A forward's answer, the leader's `ANSWER` on the member's link, is printed too. For an own write, the kind 9 item in a take (R9's line view) on its local link with its ask number and run number 0.
8. The second client: for each client endpoint but the writer with a `SUB` of the write's resource (by id: the one the write's `ASK` names) whose selector covers the slot (the whole resource on the slot's group, or a partition whose key is on the slot; a one-time read is not followed), on the server and link where that `SUB` arrived: the first `DELTA` on that link and sub number in that server's sent view whose runs hold a record with the write's stream, number and slot, else the first `SNAP` on it holding the row at or past the position; then that client's first `commit` line naming the slot at or past the position. A commit line names no resource, so a client with subscriptions on two resources has callbacks the viewer cannot tell apart, and it says so.
9. The deriver: where the configuration runs one (its `derivers`) and the write is to its source, `orders`. On the deriver's server: the take whose kind 1 item (its call 3 sub) holds the batch with the write's record; the deriver's marked write going down, an own ask in a hand-in whose stream has bit 63 with the record's slot in bits 0 to 11 and whose number is the record's sequence × 256 plus its write number (`srchi-marks.9`); that write's record in `totals`, a change record with that stream and number in a batch some copy applied; and its answer, the kind 9 item on its local link with its ask number. Every life of that server is read, since a new life sends the same marks again.

*A hop it cannot find* prints its line with `none`, and why when it knows: `no deriver: <config> runs none`; `the write is to <resource>, not the deriver's source`; `no client but the writer has a SUB of the resource on the slot`; `no history in the trace (the Rust stand-in clients)`; `no copy applied it` for a sealed batch no copy committed (a dropped tail, which a later leader seals again).

*The lines and the page.* A head line names the trace (`run.txt`'s line), the write and its attempt; then a line a hop, in 2.10's order, each `<world time> ms  +<since the call> ms  <process>  <what>  <position>`, the process `client <endpoint>` or `server <k> life <l>`, the position `<slot>:<seq>` or `-`. `--html <file>` writes the same lines as one plain page, HTML-escaped, its style inline, with no script and no outside file. `node world/view.ts --check <trace>...` runs TEST-08's check (below) on kept traces, a line a trace, and ends `ok view: <n> traces, <w> writes`, else `FAIL view <folder>: <text>`: the means for 5.1's nightly over every `base` seed, which R7 does not build.

*TEST-08's test*, `world/test/view.test.ts`, in process, on `base` seeds 1, 2 and 3 with the TypeScript clients: the first three seeds of gate 16, taken before any run, not chosen for what they show. What they must show is counted over the three, each count at 1 or more, so the test cannot pass by reading nothing: writes answered `done`, client writes and own writes both; a forward; a write's latest copy whose ask number another link of the same server life also carried (RP10's ground); a write whose other client's `DELTA` holds it. If seeds 1 to 3 miss one, the test fails as empty, and the seeds move here, marked as changed in the build. For each write answered `done` (each client write whose history has an `ok`, and each own write whose last kind 9 answer is `done`):
- *its input, once*: its latest copy arrived exactly once: one frame on a client's link, or one hand-in for an own write;
- *its ask, in one sealed batch*: at least one batch proposed holds it, and exactly one of those is committed: its bytes are the batch some copy applied;
- *its record, once*: one change record with its stream, number and slot among the committed batches of its group, each index counted once, so one position; every apply of that index, on every copy and in every life, holds the same bytes; and every `DELTA` that carries a record with its stream, number and slot carries it at that position;
- *its answer, once*: exactly one `ANSWER` on its latest copy's link, in that life, with that copy's ask number (for an own write, exactly one kind 9 on its local link with its ask number), whose code is `done` and whose version is the record's position; and the history's `ok` version is that position;
- *in time order*: the call at or before its first arrival; an arrival on the sealing server (a client's frame, a forward or the hand-in) at or before the committed seal; the seal at or before the leader's `appended` and each copy's first apply of the index; the answer at or after the latest copy's arrival on its server and the seal; the history's `ok` at or after the answer; each `DELTA` that holds it at or after its server's apply, and each callback at or after its `DELTA`.
- *every write told done, checked* *(changed in the build, stricter)*: on each seed the test holds the viewer's count of client writes answered `done` to the runner's count of writes told `done`, and its own writes answered `done` to the runner's `own writes done`, so a write the viewer cannot find fails the test instead of passing unchecked.

A red names the trace, the write and the first check it fails: `view <trace>: <write>: <check>: <what>`.

*RP10*, fixed now (5.3): the viewer joins an answer to its ask by the ask number alone. `node world/plant.ts RP10` keeps the traces of `base` seeds 1 to 3 made by this tree's runner (`--keep`), then runs a copy of the tree whose `world/view.ts` joins hop 7 by the ask number alone, leaving out the link and the life: the copy's `node world/view.ts --check` on those traces must be red by `its answer`, and this tree's on the same traces green. It ends `ok plant RP10: red, <text>`. Why it bites: every link counts its asks from 0, so two links of one server life, two clients' or a client's and a member's, carry the same ask number, and RP10's ground count holds that the seeds have one. The test holds the same check by rows on what the viewer found: an answer met twice, an answer of another version, a history `ok` before its answer, each red by its name.

*Gate 25* is the test, with the other `world/` tests. *What R7 leaves*: a handler's write (stage D); the nightly over every `base` seed; a real run's dirs (R14); the history in the seed line's hash (7.2 item 9). The test reads `base`, which runs no deriver, so hop 9 is held by one row on `derive` seed 1: the viewer finds its four parts for one `orders` write. R7 adds no rule id and moves none. No pick changes a ledger rule's text, a budget, a speed bar, a fixed byte shape or what a user sees.

**R7's first runs.** What they read, and what they changed, each marked above:
- **TEST-08's test**: green on `base` seeds 1, 2 and 3: 288 writes answered `done`, 46 of them own writes; 83 forwarded; 241 whose latest copy's ask number another link of its server life also carried; 59 in another client's `DELTA`. So no seed moved. It takes about 3 s *(measured, provisional: this box)*.
- **A bug the first runs found in the viewer, fixed** (`0db92b39`): an own write was named by the first copy of it the viewer read, and taken as own only if that copy was its hand-in. The viewer reads servers in order, so an own write of server 2 forwarded to server 0 or 1 was met first as a forward and never followed: on `base` seed 1 it checked 12 own writes where the runner counts 14 told `done`. An own write is now named by its first hand-in, and the test holds the viewer's counts to the runner's on each seed (the pick marked above): red on the old code, 14 against 12.
- **Two writes with one attempt**: a client's writes to `orders` and `totals` can share a stream, slot and number (26 pairs on `base` seed 1), so a write is named with its resource (the pick marked above).
- **Wider, by `--check` on kept traces**: `base` 1 to 100, `ok view: 100 traces, 9742 writes`, 81.7 client writes and 15.7 own writes a seed, the runner's counts to the tenth; 3,270 forwarded, 2,018 in another client's `DELTA`; 5.8 s for the 100, about 58 ms a trace *(measured, provisional: this box)*. `derive` 1 to 20, 3,308 writes, its client writes the runner's 86.5 a seed; its own writes are more than the runner's (78.9 against 24.1 a seed), since the viewer also follows a server's own writes the scenario does not watch (40 on `derive` seed 1, to one slot of a resource no ask names), and each holds. `methods` 1 and 2, 173 writes (153 when first read, before the fix above).
- **Hop 9**, on `derive` seed 1: each of the 58 `orders` writes answered `done` has all four parts, the deriver's take, its marked write, that write's record in `totals` and its answer.
- **RP10**: `ok plant RP10: red, base-1: client 3's write 1, write totals/p4 = 886: its answer: 8 found to ask 4 on link 5 of server 1 life 3; this tree's green`. The test's fourteen rows, each a fault planted in what the viewer found (RP10's join among them), are each red by their name.
- **Gate 16**: 400 seeds each of `base`, `solo`, `methods` and `derive`, green twice with the same lines, and no seed line moved since R9: R7 changes no product code and no seed's run; a kept trace only gains a file.

**Changed after review (R7).** A review of R7 found no bug, but holes in the check: things it did not hold, so a deleted check could stay green. Each change below makes the check stricter. None makes it looser.
- *A row for each time-order check.* Seven order checks had no row: the call before its first arrival; some copy arrived on the sealing server before the seal; the seal before each copy's apply; the latest copy before its answer; the seal before its answer; a `DELTA` after its server's apply; a callback after its `DELTA`. Each now has a row that plants that order wrong on a path the viewer found and must be red by the check's name. Each row was shown to bite: with its check deleted in a scratch copy of the tree, the row goes red.
- *Whole positions.* A position is an epoch and a sequence, and both are compared wherever a position is compared: the answer's version, the history's version, each `DELTA`'s record (its epoch is the one its `touched` slot names), each picture row, and a callback "at or past" a position (the epoch first). A record in a batch holds no epoch (SHAPES question 8) and in slice 1 every slot's epoch is 0 (`row-version.1`), so the placed record's epoch is that 0, set in one place; the answer, which was held to a literal 0, is now held to the placed record's. A row changes only an epoch, for the answer, the history line and a `DELTA`.
- *No quiet skip of a `DELTA`.* A `DELTA` or `SNAP` whose `SUB` the viewer cannot find on its link, in its life, before it, is red by name, for the whole trace, and not given resource 0 and passed over. A row plants a viewer that finds no `SUB`.
- *A count `--check` holds.* A kept trace holds its own count: each client write its history shows answered `ok` (a `write` or `cas` line with a stream) must be one the viewer followed, else red by name. The runner's own counts are not in a kept trace, so `--check` holds a client write to the history's count, and an own write to nothing; own writes are held to the runner's count only by the in-process test. The viewer's usage text says so. A row removes a done write's `invoke` line.
- *What R7 still leaves.* TEST-08's check does not hold the deriver's marked writes answered `done`: they are left out of the own writes (`mark`), and hop 9's one row on `derive` seed 1 is the only thing that holds their four parts.

### 2.11 The dashboard

`node world/dash.ts <seed lines> [--html <file>]` reads a sweep's seed lines (their fields are the server page's 2.1). It prints, by configuration, the seeds run, green and red; the chaos in words, from the configuration's `Chaos` settings (a crash in 2 % of ticks for 3 to 12 ticks, and so on) and its scripted event (a leader killed, a partition, a retry landing twice); and each red seed's viewer command. `--html` writes the same as one plain page, with a box where a typed seed shows its line, its chaos and its viewer command.

### 2.12 1b, on real threads

Built in 1b; 1a fixes the bytes and the code at the door.
- **The writer.** The kernel thread fills the tape; a writer thread hands full buffers to the system as files, no fsync, as E-42 did, rolled at a size and kept to a window in bytes (TE7).
- **Whole frames.** The link threads hand the kernel only whole frames, and the recorder records at the door, so a socket chunk never reaches the tape (`input-recorder.2`). E-42's follower parser depended on chunk edges *(checked: E-42)*; R14 splits frames at every byte on a real socket.
- **Other threads.** Hand-ins, listens, opens and closes reach the kernel thread as inputs. A take and a read run on the main thread (ROWSTORE part 2), and `flow` moves onto the link threads (the client page 1). The draft: those reach the tape through one queue, in call order, each naming the take it reads as of (7.2 item 2).
- **Raft moves into Node** (the kernel and server pages' move): kind 18 retires, and member frames go on the tape as frames, batches by pointer. That needs SHAPES 7.4's bytes and question 11.

---

## 3. Bytes

**Read and written.** SHAPES 6.2, 6.3 (the stand-in), 7.1, 10.1, 10.2, 10.4, 11.4 (file kind 3), 11.10.

**Draft edits, stage 0 (R0.1)**, made before any code in SHAPES's form; a draft changes with no card (SHAPES 0).
- **TE1, 10.4 kind 8**: "writes handed in" is call 1's buffer as handed in (10.2's items and the server page's own asks, its E4), not a journal pointer: the batches do not exist before the kernel steps on them (`input-recorder.1`).
- **TE2, 10.4 and 11.10**: new kinds 14, an open or close of a resource (call 8's input, as the server page's E5 gives it); 15, a drain of the tape (the buffer's size); 16, a read of health (the buffer's size; built in 1b); 19, a local subscription (call 3's input: the link `u32`, then the `SUB` or `END` body, 7.6); 20, bytes sent on a link (the link `u32`, the count `varint`).
- **TE3, 10.4 and 11.10**: kind 18, a Raft fact, while Raft sits outside the kernel: the group (18 bytes), a fact code `u8` (1 appended, 2 committed, 3 an entry to apply, 4 gained, 5 lost, 6 dropped, 7 cut, 8 the leader known, its term and target, added at the server page's S3), its numbers (index, term, target) as `varint`s, then its entries as a journal pointer. Written in 1a only, a stand-in counted in slice 1's stand-in count; retired in 1b, and the number is not used again.
- **TE4, 10.4 and 11.10**: kind 17, the effects digest, not an input: the count of inputs so far `u64`, the digest `u64` (2.4); "the kernel's effects are not on the tape" gains "but their digest".
- **TE5, 10.4**: a journal pointer names only batches the journal holds; in 1a they are written before its event, and a batch the step does not write is never named by one (1b's form for a follower's `APPEND` stays open, 7.2 item 1).
- **TE6, 10.4**: a tape is one life's. Under a test world the header's lease epoch is the life and its member id the world's id for the server.
- **TE7, question 23, for slice 1**: the tape has no checksum of its own; a torn last event at a file's end is cut on read, as a torn journal row is (`journal.5`). The window is a size in bytes, a dial of the shell, with no config key in slice 1 (pick 19).
- **TE8, 10.4 "a read of rows"**: the body is the read's form `u8` (1 by key, 2 by row number, 3 a pass from a cursor with an optional partition, 4 a count, 5 marks by a reader's name part), then that form's input as the server page's E6 gives it.
- **TE9, 10.4 and 11.10** (V5-49 item 4): kind 21, a log read: the link `u32`, the sub number `varint`, then a form `u8`: 1, where the log starts, the log's first kept index and the cut's positions (slot `u16`, sequence `varint`, after a `varint` count); 2, an entry, its index `varint` and its batch as a journal pointer, count 0 for an entry with no batch. The entries come from outside the kernel (the world's Raft log in 1a, the journal in 1b), so they are inputs (`input-recorder.1`).

**Questions.** Closes 23 for slice 1 (TE7). Needs 11 (etcd's messages on the Raft verbs) only in 1b, when member frames reach the tape.

---

## 4. Rules

### 4.1 Ids held here

All are slice 1 in the ledger *(checked)*. Rust sites use `rule!` (the kernel page's form). This page has no TypeScript site; the TypeScript form is the server page's 4.1.

| Id | Site | Off form | Half |
|---|---|---|---|
| `input-recorder.1` | `kernel/src/node.rs`: `step`'s first act | value: the input put on the tape after the step | 1a |
| `input-recorder.2` | `kernel/src/tape.rs`: a frame's event | value: the frame put on as two events, its header, then its messages | 1a; 1b adds the split-socket test |
| `input-recorder.3` | `kernel/src/tape.rs`: a Raft fact's entries (1a); since S3f, a log read's entry, kind 21 (1a); a frame's batches (1b) | value: the bytes whole | 1a |
| `input-recorder.6` | `kernel/src/node.rs`: `step`'s record of a `NodeIn::Line` | block: the call not recorded | 1a |
| `input-recorder.5` | the shell's panic hook, in `io` | block: the process stops with no write | 1b. In 1a it is held by 2.1's order and the caller's buffer, and checked by the fault table (5.2) |

Five ids; four switch in 1a and five by 1b *(counted)*. T4's 85 % (BUILD 2.5) asks 4 of 4 at 1a and 5 of 5 at 1b *(arithmetic: 3.4 and 4.25, rounded up)*; the server page's 4.4 counts them in the slice's tally. `input-recorder.4` is slice 2's (2.3).

### 4.2 Ids leaned on, by owner

- **The server page**: `world.2` and `world.5` (its plants J11 and J12, which this page's `same-bytes` catches); `main-wake.1`; `methods.2`, `.10`; `writer-judging.10`'s half in JavaScript; `stream-numbers.15`.
- **The kernel page**: `batch-checksum.1` (the planted fault); `fold-all.3` (the fold reads no clock); `writer-time.3`; `row-store.3` (a read as of the last take, which is why it replays).
- **The deriver page**: `srchi-marks.9` (the mark the viewer follows).
- **1b's page**: `journal.1` (one stream, in order: why a pointer names arrival order); `journal.5`.

---

## 5. Tests

### 5.1 Monitors over the 1,000 full-stack seeds

The configurations, `still` among them, are the server page's one table (its 5.1), each run in the plant runner.

| Monitor | Checks | When | Catches |
|---|---|---|---|
| `tape-read` | every tape and stand-in journal reads strictly: the header; each event, with nothing after its body; each frame event one whole frame by SHAPES 7.1's length; a kind 18's entries only as a pointer; each pointer naming rows the journal holds, in 1a written before its event | every seed | `input-recorder.2`, `.3` |
| `tape-calls` | per server, the line calls the world's `Line` made, by number and in order, equal the tape's call events | every seed | `input-recorder.6` |
| `replay` | each server tape replays `same` (2.7; as built at R5, on every seed of gate 16) | every seed of the 1,000-seed reading; a shard in the loop | `input-recorder.1` at a fault; `.6` for a call that changes the kernel |
| `same-bytes` | TEST-02: two processes, and A, B, A (2.9) | gate 16's 200 seeds; the whole reading nightly | `world.2`, `world.5`, state left between seeds |
| the viewer test | TEST-08 (2.10) | fixed seeds in the loop; every `base` seed nightly | a line-up by time or by half an identity |

F-02, F-04, TEST-13, the total and the deriver's output are the other pages' monitors and read no tape; this page gives each red seed a trace to open and replay.

**As built at R4, before its first run.** R4 is the world's side of the recorder: the runner reads every tape back, the stand-in journal takes SHAPES's bytes, and TEST-02's check runs in both its forms. Each line is a builder's pick (V5-40). What the first runs change is marked *(changed in the build)*. The plants and the check each must meet are fixed here, before any run, and do not move after a result; a check may only get stricter after a run.

*The stand-in journal in SHAPES's bytes* (2.3, 2.6; 7.2 item 5).
- Each server's stand-in journal is one buffer of bytes: one SHAPES 6.6 segment a life, back to back. A segment is 6.2's header (file kind 2, format version 1, the life as its lease epoch, the server's member id), the first chain number (the next row's), the "from the reserve" byte 0, then each row Raft saves in that life, in 6.3's form: kind 1, a batch; its chain number, from 1 for the seed and rising across lives; its group, the resource id and the group number; the batch whole as its body. A life that saves nothing still has its segment, a header alone, as 1b makes segments ahead of use.
- 6.3 holds no entry index (SHAPES question 4), so the world keeps each row's index beside the bytes, as its own, for the `journal` monitor. The stand-in writes no row of kind 2 or 3: terms and votes stay the memory disk's.
- `wire::journal` writes and reads 6.3's rows and 6.6's segment strictly, with golden files made by hand, as `wire::tape` does for 10.4. A row's reserved bytes are zero; its header checksum covers fields 1 to 6, and the body too for kinds 2 and 3, whose bodies are 24 and 16 bytes; a kind other than 1 to 3 is refused. A segment's "from the reserve" byte is 0 or 1, and each row's chain number is one more than the last. A torn last row is cut and counted, as boot cuts it (`journal.5`); any other wrong byte refuses the segment. A batch's body is not read there: its damage is the batch checksum's to find (`batch-checksum`). 6.2's header has one writer and one reader for the tape and the journal (`wire::file`).
- No seed line moves for it: the journal's bytes enter no trace hash, and its chain numbers stay the same.

*The trap table and the exports* (2.5; the server page's 2.1, as built at S4a).
- The trap table gains a fourth `u64` a server: the address of two `u64`s the journal keeps up to date at each row it writes, its buffer's address and its length. So after a trap a runner reads each journal as it stood, whatever row the trap came in. The table is four `u64`s a server from here, not three.
- The runner reads a life's tape through `full_tape` at the next life's start, and every life's at the seed's end. After a trap the trace is the earlier lives' tapes it read, each server's last tape through the table (with the step under way's record when the room is not empty), and the journals through the table.
- New exports, in `crates/wasm/src/full.rs`: `full_journal(server) -> len`, the server's journal whole in the output buffer. `full_trace(server, lives, every, len) -> len`, `tape-read`'s check (below) on the input buffer, read as `lives` tapes, each a `u32` length then its bytes, then the journal: 0 when green, with 24 bytes in the output buffer (the trace digest, the rows read and the pointers checked, each a `u64`), else the length of the red text it puts there. `full_every(n)`: `every` for each tape begun after, in every world of the instance; 0 for a tape that records nothing (`Tape::off`).
- The trace digest is FNV-1a 64 over a server's tapes, in life order, then its journal.

*`tape-read`* (5.1). Its check is `crates/sim/src/full_trace.rs`, one function on bytes, which the runner calls through `full_trace` on every seed, after `finish`, on the tapes it read through `full_tape` and the journal it read through `full_journal`; a test in `crates/sim` runs the same function natively over every tape of a run of seeds. It is red, `monitor: tape-read: server <s> life <l>: <what>`, when:
1. a tape does not read whole and strictly by `wire::tape::read`: its header, each event with nothing after its body, each frame event one whole frame by 7.1's length, a kind 18's or 21's batches only as a pointer; or it ends in a torn event, which a 1a tape, a buffer, never does;
2. its header names another life or another member id than the server's;
3. it holds an event of a kind 1a never writes: 2, 4 to 7 or 16;
4. its digests do not follow its inputs: a kind 17 comes right after each input whose count is a multiple of `every`, and nowhere else, and holds the inputs so far. With `every` 1, so on every seed under the world, each input is one event and is followed by one digest: RC2's bar, one event an input, held on every seed, and a frame put on as two events is red even if both pieces read;
5. the journal does not read whole and strictly by `wire::journal` as one segment a life: as many segments as lives, each header naming its life and the member id, each first chain number one past the last row before it, "from the reserve" 0, rows of kind 1 alone, no torn row, and each body a batch that reads strictly (SHAPES 5.3, its checksum among it);
6. a pointer names a row the journal does not hold; or a row of another group than its own: for kind 18 the fact's group, for kind 21 the group of the `SUB` on this tape that made the reader, by its link and sub number; or a row first written in a later life than the tape's.

The live half, that a pointer names rows written before its event, stays the `journal` monitor's, at the door (the server page 5.2): a trace holds no time for a row.

*`tape-calls`* (5.1), in `world/tape.ts`. The runner keeps each line call it made through WASM, by server and life: its kind and its input's bytes, for each call that reached Node (not one refused before the step, nor one to a server down). After `finish`, and after `tape-read` passed the tape, the tape's call events (kinds 8, 11 to 15 and 19), in order, must be those calls: the same count, and each the same kind and body, byte for byte. Red: `monitor: tape-calls: server <s> life <l>: <the first that differs>`.

*RC3* (5.4) is `tape-calls`' counts, on every seed: line calls made equal the tape's call events, which `tape-calls` holds. The runner prints a line a configuration on its error stream, `tape <config>: ...`, with a seed's line calls, call events, tape events and bytes, and journal rows and bytes, beside S4b's drain line, not inside it.

*A seed's trace* (2.6). `--keep <dir>` writes each seed's trace to `<dir>`; a red seed's trace is always written, to `--keep`'s folder or else to `target/world/` in the repo, and the runner prints where on its error stream. A seed's trace is a folder `<config>-<seed>` with one folder a server, `s<k>`: each life's tape as `tape-<life>-0` (SHAPES 6.1's name: its epoch, then its first event's number, counting from 0) and each journal segment as `journal-<life>-<first chain number>`; and `seed.txt`, the seed's line or its red text. The clients' histories join the folder when the client page's C6 writes them, an open point for that merge (7.2 item 6). The runner's tests make no trace folder: only the command writes one.

*`same-bytes` with `--again`* (2.9).
- Check 2, A, B, A in one process. `--again` runs the seeds in the order a, a + 1, then a again, a + 2, then a + 1 again, and so on to b, then b − 1 again and b again; so each seed runs twice with another seed between. A range of one seed takes a + 1 as its B. Each second run must give the same line, and the same tapes and journals, byte for byte. Red: `monitor: same-bytes: <config> seed <s> ran A, B, A: <line> / <line>; <the first difference>`, the first difference being `server <k> life <l> event <n> kind <x>`, events counted from 0 after the header, or `server <k> journal byte <n>`, or "the tapes and journals are alike", when the difference is a client's.
- Check 1, two processes. `--again` also starts a second process at once, with the same options, `--again` off and `--digests` on, which makes it print `trace <config> <seed> <digest>` after each seed's line, the trace digests of its servers folded into one. At the end the first process compares the second's lines and digests with those of its own first runs. On a mismatch it names the seed and both lines, then runs that seed again here keeping its trace, runs a third process on that seed alone with `--keep` into a fresh folder of the system's temporary folder, and names the first difference as above.
- `--again` goes with neither `--plant` nor `--every off`; a plant's `same-bytes` stays S5's, A then A again. A green `--again` run ends `ok world: ..., again`.

*`every`* (7.1 risk 1, 7.2 item 3). `--every <n|off>` on the runner (`full_every`) and on `sim-run full`. With `every` above 1, no seed line moves: the running digest folds every step whatever `every` is, and the trace folds the running digest, not the tape (wall 2). `off` moves every hash and switches `tape-read` and `tape-calls` off, which the runner says on its error stream. How it is read, on this box, each run alone under the box's lock, the middle of three: `sim-run full solo 1 200` and `base 1 200` natively with `every` 1, 1,024 and `off`; the runner on 200 `solo` seeds with each clients, the same three ways; and a seed's tape bytes with `every` 1 and 1,024. Recorded in 7.1 risk 1 and in STATUS, provisional. The world keeps `every` 1 in slice 1a whatever the reading: R5's replay names the first input that differs only so. The reading is for RT1 and 1b's live `every`. *Changed at R5* (2.7, the seed line's hash): the line folds the tapes, so it moves with `every` above 1 too; the executive's trace still does not, which `full_trace`'s test holds.

*Plants* (5.3), fixed now, each counted only on a seed green with no plant:
- RP2, `RULE_OFF=input-recorder.2:rust`, `--plant base` and `--plant solo`: `tape-read` (a frame event that is not one frame).
- RP3, `RULE_OFF=input-recorder.3:rust`, `--plant base` and `--plant solo`: `tape-read` (a kind 18's batches whole after its pointer: the event does not read).
- RP4, `RULE_OFF=input-recorder.6:rust`, `--plant base` and `--plant solo`: `tape-calls` (a call the tape does not hold).
- RP8, `node world/plant.ts RP8`: a copy of the tree in the system's temporary folder in which `server/open.ts`'s handle writes each value its `set` is given as `{ v, id }`, `id` from a counter at module level that no reset clears. On seeds 1 to 3 of `base`, two processes of the copy's runner must give the same lines (check 1 is blind to it, which is why A, B, A exists), and the copy's runner with `--again` must be red by `same-bytes`, A, B, A. It ends `ok plant RP8: ...`.
- RP7, `node world/plant.ts RP7`: the same site writes `{ v, at }`, `at` read as `globalThis['Da' + 'te'].now()`, which the lint cannot see (2.9). Two processes of the copy's runner must give lines that differ (check 1), and `--again` must be red by `same-bytes`.
- J11 stays S5's (`world.2:ts`, `--plant`'s `same-bytes`); J12 waits on `ctx`, the server page's S7. RP1, RP5, RP6 and RP9 to RP11 are not R4's.

*What R4 leaves*: `replay` and its seeds (R5); RC1 and RC2 read on `still` (R6), though `tape-read` holds RC2's bar on every seed; the viewer (R7); the clients' histories in a trace (the client page's C6).

**R4's first runs** *(measured, provisional: this cloud box)*. What the build changed from the picks above:
- `tape-read`'s text names a life in every case: a journal with more segments than lives names the last life. Its native test lives in `full_trace.rs`'s own test module, not in `crates/sim/tests/`: `sim`'s wall that lists the files naming `wire` or `kernel` (`tests/rules.rs`) gains `full_journal.rs` and `full_trace.rs`, and keeps every test file out of `wire` but its two. *(changed in the build)*
- `sim`'s test of its plain codec, which reads every golden file of `wire`, leaves the journal's three forms to `wire`'s own reader, as it does the tape's. *(changed in the build)*
- `crates/wasm/full.mjs`, the compare's run by steps, reads the trap table's row of four words, holds the fourth to `full_journal`'s bytes and runs `full_trace` on every seed, so the compare holds R4's exports in the WASM build. *(changed in the build)*
- The runner refuses `--keep` and `--digests` with `--every off` too, since they read the tapes. A seed's trace digest is FNV-1a 64 over its servers' digests, each 8 bytes little-endian, in server order. With `--again` the drain and `tape` lines count each run, and the `ok` lines wait for the second process. The runner's tests keep any trace in a folder of the system's temporary folder. *(changed in the build)*

What they read:
- **Gate 16**: 200 `base` and 200 `solo` seeds green with `tape-read` and `tape-calls` on, twice the same, and the very lines of before R4: no seed line moved. With `--again`, both green, `ok world: ..., again`. With readers, 50 `base` and 50 `solo` seeds green; with the Rust clients, 50 of each, and 50 `base` with readers, give the lines of before R4.
- **RC3**, a seed: on `base`, 994.0 line calls and as many call events, 15,640.5 tape events of 348,302 bytes, 276.3 journal rows of 33,762 bytes and 1,492.7 pointers; on `solo`, 125.0 and 125.0, 2,236.3 events of 74,256 bytes, 29.5 rows of 3,800 bytes and 453.5 pointers.
- **The plants**: RP2 red on `base` and `solo` seed 1 by `tape-read` (`NotOneFrame`); RP3 the same (`Trailing`); RP8 and RP7 end `ok`, two processes giving the same lines for RP8 and other lines for RP7, and `--again` red A, B, A for both; J11 still ends `ok`. **RP4 is not met as fixed**: it is red on `base` and `solo` seed 1, but by `tape-read`'s item 4, not by `tape-calls`. With `input-recorder.6` off the call's record goes, but its digest still counts the input, so the tape reads `event 0, a digest of 1 inputs, after 0 inputs`, and `tape-calls`, which runs only on a tape `tape-read` passed, never sees it. The plant stays as fixed and counts as missed; 7.2 item 8 asks what it should be. `tape-calls` bites in its own tests: a call event taken away, changed or added, and a call made that the tape lacks.
- **After the run: RP4's catch** *(changed after the run)*. The flaw was the order of the two checks, not the plant. `tape-calls` ran only on a tape `tape-read` had passed, so with `input-recorder.6` off the strict read's item 4 was red first. `world/tape.ts` now runs `tape-calls` first, on the events the tape holds (its lenient walk), then `tape-read`. Which check must catch each plant did not move: RP4 is now red on `base` and `solo` seed 1 by `tape-calls` (`126 calls made and 0 on the tape: call 0, of kind 14, is not there` on `base`), RP2 and RP3 stay red by `tape-read`, and the seeds stay green with the same lines. The first run's reading above stands as it was.
- **`every`**, each run alone under the box's lock, the middle of three: natively a `solo` seed takes 4.32 ms with `every` 1, 4.37 ms with 1,024 and 4.19 ms off; a `base` seed 16.7, 17.1 and 16.5 ms. The runner on 200 `solo` seeds, the reads and checks included, takes 16.7, 16.4 and 15.6 ms a seed with the TypeScript clients, and 12.0, 12.0 and 11.0 ms with the Rust ones. A `solo` tape holds 74,256 bytes in 2,236 events with `every` 1 and 54,129 in 1,118 with 1,024 (the TypeScript clients), 77,170 and 48,630 (the Rust ones). So `every` above 1 saves a quarter to a third of the tape's bytes and no time this box can see: the cost is in recording every input and in reading the tapes back, about 1 % to 3 % of the Rust half natively and 7 % to 9 % of the runner's seed. The world keeps `every` 1.

### 5.2 Event tables

`crates/kernel/tests/tape.rs`, one input a row, with no world: the tape bytes wanted exactly, from `wire`'s golden files. Each `NodeIn` kind; each line call, a read and a drain among them; a Raft fact with entries (a pointer, never the bytes); with `every` 1 a digest after each input, and with `every` 3 one after each third; each step's effects equal with the tape and without (wall 2); and **the fault table**: an entry with a wrong batch checksum makes the apply fault, and the tape's last event is that input, whole. `crates/wire/golden/` gains the header and one file a kind, and `bad-` files: a frame event that is not one frame, a pointer with a count of 0, an unknown kind.

**As built at R3**: each `tape-*.txt` of an input Node takes (kinds 1, 3, 8 to 15, 18 to 20) is a row: a Node steps on the input its meaning names, and the tape after its header must be that file's bytes, byte for byte; a call Node does not take yet panics after its record, and its row checks the same bytes. Kinds 2, 4 to 7 and 16 are 1b's inputs, with no `NodeIn`. The header is a row of its own (`tape-header.txt`). The digest rows work each fold out in the test from the step's `NodeOut`, with `every` 1 and 3, and with `stop`. Wall 2 runs a list of inputs twice, with a tape and with `Tape::off`, and each step's `NodeOut` must be the same. Every tape a row writes must read whole with `wire::tape::read`. **The fault table at R3** holds the panics Node has at S3a: a `LinkUp` for a link that is up, a call not built yet and a Raft fact; after each, the tape's last event is that input, whole. The planted fault named above, an entry whose batch checksum is wrong, needs the Raft facts in groups, so its row comes with the server page's S3b. RP1 to RP4 each bite in a copy of the test binary with their marker off.

**As built at S3b**, before its first run: Node takes the Raft facts and calls 2, 6, 7 and 8 into groups (the server page's 2.5). Each golden row stays one input on a new Node. So the take and the open no longer panic; the reads, the listens, the close and the Raft facts name a resource the new Node has not opened, which is the caller's fault, and panic after their record, as `HandIn` and `Sub` do. A row of its own steps a read, a listen and a close on a resource it opened, and wants each on the tape as its event. **The fault table**'s take row becomes a call not built (`HandIn`), its Raft fact's row panics now for a resource not open, and it gains **its planted row**: a Node opens a resource, takes a `Committed` for its group 0, then an `Apply` whose entry holds a batch with one byte of its checksum flipped; the apply faults (`batch-checksum.1`), and the tape's last event is that fact, whole.

**As built at S3c**: the leader known (fact code 8, 2.2) is a row like the other facts: a Node steps on it, and the tape after its header must be `tape-raft-leader.txt`'s bytes, byte for byte.

**As built at S3f**, on R1b's kind 21 (2.2): the four `tape-log-*` golden files are rows of their own (`a_log_read_goes_on_the_tape_as_its_golden_file`): `tape-log-from`, a cut of two slots; `tape-log-from-uncut`, a cut of none; `tape-log-past`, an entry by its pointer alone; and `tape-log-past-empty`, Raft's own entry, count 0 and chain number 0 though the read gave 99. A new Node holds no feed, so it passes each over after its record, and the tape after its header must be the file's bytes, byte for byte, with no panic. With `input-recorder.3` off in a copy of the test binary the row fails, on `tape-log-past` alone (RP3 at its second site). A cut whose slots repeat, fall or pass 4,095 panics before its record and leaves nothing on the tape (`a_log_cut_out_of_order_panics_before_its_record`). In `wire`, R1b's 13 golden files, `tape-log-*` and `bad-tape-log-*`, hold the strict read of both forms and each refusal.

### 5.3 Planted mistakes, fixed now

A plant counts only on a seed that is green with no plant.

| Plant | What | Caught by |
|---|---|---|
| RP1 | `input-recorder.1` off: an input recorded after the step | the fault table; the fault seed's replay does not fault |
| RP2 | `.2` off: a frame recorded in chunks | `tape-read`; RC2 (two events for one input) |
| RP3 | `.3` off: bulk bytes copied whole | `tape-read`: a kind 18 event whose entries are not one pointer; RC1 on `still` |
| RP4 | `.6` off: a crossing not recorded | `tape-calls`; `replay` |
| RP5 | `.5` off: a fault that stops before the last write | 1b: R11's test (the tape ends before the faulting input). 1a's twin in `world/`: the runner drops the tail; the trace replays with no fault |
| RP6 | a clock read outside the one file: `Date.now()` in a fixture under `server/` | `clock-lint --selftest` |
| RP7 | a clock read the lint cannot see: `globalThis['Da' + 'te'].now()` written into a row by a scenario's server code | `same-bytes` |
| RP8 | a counter at module level in `server/`, not cleared by a reset, used in an id | `same-bytes`' A, B, A |
| RP9 | two neighbouring inputs of a tape swapped | `replay` differs on at least one of 100 tapes |
| RP10 | the viewer joins an answer to its ask by the ask number alone | the viewer test: two clients' ask numbers start alike |
| RP11 | a handler that counts its calls in a module variable | the replay of one call differs, and names the item |
| J11, J12 | the server page's `world.2`, `world.5` off | `same-bytes` |

### 5.4 Pins

**Counted, in 1a** (BUILD 2.3), on `still`: one client, no chaos, 10,000 whole-row sets with values of 100 B, then of 10 KB *(sizes a guess)*. A call of the recorder is one event put on the tape.
- **RC1, bytes a record** (OPS-11(d)'s counted pin, its bytes). Bars derived from the rules: a follower's tape bytes a batch do not change with its values' size (`input-recorder.3`); the leader's are its `ASK` frames' bytes and a part that does not grow with the values; and tape and journal together at most 2 × the journal's bytes (pick 21). The share is recorded (E-42: 0.15 % to 0.4 % *(measured: E-42)*).
- **RC2, events a record** (its calls). Bar derived: one event an input, plus one digest every `every` inputs. Read and recorded: the share of reads and drains, in events and bytes, beside a listener's first picture, a full pass of many reads: NOTES 52's count.
- **RC3**: on every seed, `tape-calls`' counts.

**Timed and recorded, in 1b**, on the quiet machine:
- **RT1** (the timed pin): commit p99 with the recorder on against off, A B A B, in PERF-08's frame. PERF-08 is judged with the recorder on, as it ships; the difference is recorded. A bar of its own is 7.3's owner point.
- **RT2** (the SHOULD half): 24 hours at a steady load: the recorder's share of a core (on against off), its bytes a day, and the disk budget stated (the tape's window and the journal kept for it). Recorded, not judged *(checked: slices.json)*. E-42 read 1.1 % to 1.7 % of a core at 50,000 appends a second *(measured: E-42)*.

### 5.5 Gates on every change

The kernel page's 1 to 12, the server page's 13 to 17 and the client page's 18 to 21, then (the deriver page's are 27 on):

22. `node tools/clock-lint.mjs` ends `ok clock-lint`, and `--selftest` passes; the walls gates of the server and client pages run it.
23. `cargo test`: `wire`'s tape goldens and the tape event tables.
24. From R4, on gate 16's 200 seeds: `tape-read`, `tape-calls` and `same-bytes`, both forms. From R5, `replay` on a shard: inside the 30-second loop if it fits, else nightly, as the kernel page's gate 8 says. From R9, `call-replay` on each `methods` seed of gate 16.
25. From R7, the viewer test on three fixed `base` seeds *(a guess)*: `base` seeds 1, 2 and 3, about 3 s with the other `world/` tests *(measured, provisional: this box)*.
26. Touched rules bite: `--off <id>` for each id of 4.1 whose marker a diff adds or moves (the kernel page's gate 10; the server page's gate 17 in the world).

---

## 6. Order of work

Small commits, each green on 5.5. Sizes are lines with tests, each a guess.

| Step | Commit | Green | Size | Waits on |
|---|---|---|---|---|
| R0.1 | SHAPES TE1 to TE8; TE9 at V5-49 | `ledger-gate` | text | nothing |
| R0.2 | STATUS lines (7.4) | `ledger-gate` | text | nothing |
| R1 | `wire::tape`: header, framing, each kind, the strict reader, a running FNV-1a; goldens | `wire`'s tests | 450 | nothing: starts now |
| R1b | `wire::tape`: kind 21, a log read, both forms, and its goldens (TE9); SHAPES 11.10's list gains 21 in the same change, since `wire`'s tests hold the list to the reader. *Built* (`920b1926`; the kernel's writer and its rows came with the server page's S3f) | `wire`'s tests | 100; built at 148 lines of source, 96 of tests and 13 golden files of 122 lines *(counted: `git show --numstat`, lines added)* | R1; before the server page's S3f records it |
| R2 | `tools/clock-lint.mjs` and `--selftest` | gate 22 | 150 | nothing: starts now; it reads what S1 and C1 write |
| R3 | `kernel::tape`; `Node::step` records every input, line calls among them; markers `.1`, `.2`, `.3`, `.6`; the digest; the event tables. It lands inside the server page's S3, so Node is taped from its first commit | the tables; RP1 to RP4 bite there | 600 | R1; with the server page's S3 |
| R4 | the world's side: tapes, the trap table, the stand-in journal, a red seed's trace, the hash; `tape-read`, `tape-calls`, `same-bytes` with `--again`. *Read at the server's S4a* (its 2.1, as built at S4a, and its fix rounds): the tapes (one a life, its header the life and the member id), the trap table (its room, its row moved at a restart), the stand-in journal (plain rows) and the trace's hash are built, in `crates/sim` and the WASM exports. What R4 keeps, each check with the half it waits on: `tape-read`, its Rust half built (a unit test reads each life's tape whole and holds the trap row to the last record; the world's `journal` monitor holds every pointer to its own batch's row on every seed), its runner half, reading each seed's tapes through `full_tape`, waits on S4b's `world/run.ts`, and the journal's rows in SHAPES 6.3's form are R4's own; `tape-calls` waits on S4b, whose `Line` makes the calls it counts; `same-bytes` with `--again` waits on S4b's runner, two processes and A, B, A; a red seed's trace waits on S4b's runner too (natively the red line names its tick since S4a's third fix round); what `every` above 1 saves is R4's (7.2 item 3). *Built* (`72b08ad0` to `1e02a258`, the picks before them in `fe51b7bf`): `wire::file` and `wire::journal`, the stand-in journal in their bytes, the trap table's fourth word, `tape-read` in `crates/sim` and its exports, `--every` in `sim-run`, and the runner's `world/tape.ts`, `world/again.ts` and `world/plant.ts`; what its first runs read is in 5.1, "R4's first runs" | 200 `base` and `solo` seeds green; RC3; RP8 | 500; built at about 2,390 lines with tests: `wire` 432 of source and 316 of tests, with 23 golden files of 349 lines; `sim` 546 and `wasm` 118, their tests among them; `sim-run` 23; `world` 720 of source and 234 of tests *(counted: `git show --numstat`, lines added)* | the server page's S4 (S4a built; S4b for the runner's half) |
| R5 | replay: `replay.rs`, its WASM entry, `world/replay.ts`, `world/seeds/`; the fault seed. *Built* (`b47fce42` to `d95ac5ce`, the picks before them in `67e5f7c1`): `sim`'s replay and its `rot` dial, the trap table's fix, the WASM entry, the `replay` monitor and `run.txt`, `world/replay.ts` and the kept fault seed, RP9 and RP5's twin, and the seed line's hash over the servers' traces; what its first runs read is in 2.7, "R5's first runs" | `replay` on every seed; RP9; RP5's 1a twin | 450; built at about 1,490 lines with tests: `sim` 451 of source and 330 of tests; `wasm` 128; `sim-run` 2; `world` 453 of source and 126 of tests; and the fault seed, three lines of text and six files of about 20 KB *(counted: `git show --numstat`, lines added)* | R3, R4 |
| R6 | RC1 and RC2 on `still`; NOTES 52's count | the pins read | 200 | R4; the server page's S6 for reads |
| R7 | the viewer and TEST-08's test. *Built* (`12621cb4` to `0db92b39`, the picks before them in `bbcccd86`): the seed's history in a kept trace, the sent view of a replayed life in `sim`'s `replay.rs` and its WASM export `full_replay_sent`, `world/view.ts` with `--write`, `--html` and `--check`, `world/test/view.test.ts`, and RP10; what its first runs read is in 2.10, "R7's first runs" | the test on fixed seeds; RP10 | 700; built at about 1,240 lines with tests: `sim` 84 of source and 66 of tests; `wasm` 61; `world` 845 of source and 186 of tests; and the fault seed's history, nine lines of about 130 KB *(counted: `git show --numstat`, lines added)* | R5; the client page's C6; the deriver; the server page's S3f (call 3, hop 9) and S5a (own asks, a server's write), not stage D |
| R8 | the dashboard | its page from the 1,000-seed sweep | 250 | the server page's S8 |
| R9 | the replay of one method call. *Built* (`8ae76e25` to `980b866d`, the picks before them in `2811ac94`): the line view of a replayed life in `sim`'s `replay.rs` and its WASM export `full_replay_lines`; `world/calls.ts`, each call replayed alone, the `call-replay` monitor on `methods` and `node world/replay.ts --calls`; the method table made by one function; RP11; what its first runs read is in 2.8, "R9's first runs" | every call of 50 `methods` seeds *(a guess)* replays `same`; RP11. Read on gate 16's 400 | 400; built at about 1,070 lines with tests: `sim` 60 of source and 61 of tests; `wasm` 59; `world` 830 of source (40 of them moved in `server-app.ts`) and 62 of tests *(counted: `git show --numstat`, lines added)* | the server page's S7; the kernel's D1 and D2 |
| R10 | 1b: the shell's recorder (2.12) | 1a's reader reads a real process's tapes | | 1b's shell |
| R11 | 1b: `input-recorder.5`'s hook; a planted fault, three processes, a hard kill; nothing acknowledged lost (BUILD 4.3) | RP5 | | R10 |
| R12 | 1b: member frames' batches by pointer; 7.2 item 1 | RC1 on real followers | | R10; Raft in Node |
| R13 | 1b: RT1 and RT2 | recorded | | the quiet machine |
| R14 | 1b: TEST-08 on a real run's dirs; a real tape replayed `same`; the split-socket test; 7.2 item 2 | | | R10 to R12 |

1a is about 3,650 lines *(a guess)*. R1 and R2 start now; R3 goes in with Node, R4 waits on the full-stack world, R7 on the client's link and the deriver, R9 on the method. The 1b steps are named, not sized: 1b's page sizes them.

---

## 7. Risks, open points and owner points

### 7.1 Risks

1. **The recorder's cost in the world.** A digest after every input may push TEST-01's 200 seeds past 1 s; P2 read 287 ms with no recorder *(measured, provisional: V5-31, the probe sheet)*. If so, the world raises `every`, and a replay names a stretch of inputs, not one. R4 measures it. *Read at the server's S4a review fixes* *(measured, provisional: this cloud box)*: with the digest after every input, the Rust half alone takes about 1.5 s for 200 `solo` seeds driven from JavaScript, 0.9 s natively (the server page 7.1 risk 1). So R4 reads what `every` above 1 saves, and S4b the whole drain with the TypeScript client; the bar is the owner's. *Read at R4* (5.1, "R4's first runs"): `every` 1,024 saves no time this box can see, natively or in the runner, only a quarter to a third of the tape's bytes; recording every input and reading the tapes back cost about 1 % to 3 % of the Rust half natively and 7 % to 9 % of the runner's seed. The world keeps `every` 1.
2. **TEST-08 is whole only in 1b.** 1a's tapes hold kind 18 where 1b's hold member frames; if Raft's move into Node slips, they differ by that kind, and the viewer reads both.
3. **The digest on 1b's kernel thread.** PK1 is already past its bar (STATUS, 2026-12-06). RT1 times the digest; its reach is the builder's dial (2.4).
4. **Reads on the tape.** A listener's first picture is many reads (NOTES 52); RC2 counts it.
5. **A WASM trap ends the whole seed** (2.5): R11 shows a write surviving a fault, in 1b.
6. **A tape cut too far, or not at all.** The tape has no checksum (TE7), so a length byte gone wrong near the end can make the whole events after it read as one torn event, and they are cut. A machine that stops before its disk holds the file's last blocks can leave them zero; a zero kind is refused, not cut, so such a tape needs its zero tail cut by hand before a replay. R3 writes how the recorder syncs its file, and whether the replay cuts a zero tail. *As built at R3:* the kernel's tape is a buffer with no file (2.1, as built at R3), so in 1a nothing is synced and no tail is zero; this point moves to R10, the shell's recorder.

### 7.2 Open points (the builder's, a line each in STATUS)

1. **A follower's `APPEND` whose batches the step does not write** (2.3): the draft is a pointer, then the bytes whole after the step. Closes at R12.
2. **The order of inputs from threads other than the kernel's** in 1b: the main thread's calls and `flow` on the link threads, `Sent` too (2.12). Closes at R14, beside ROWSTORE's mark model (slices.json, slice 1).
3. **`every` and the window's size**: dials, set from R4 and from RT1 and RT2. *Read at R4* (5.1): in 1a `every` above 1 saves tape bytes, not time, so the world keeps 1; RT1 and RT2 set 1b's.
4. **A line call whose bytes do not read.** Step 1 of 2.1 tapes every line call before Node takes it, and `wire::tape` refuses an event whose call input is not 10.1's bytes (a read's form 6, an open's options holding a float, a `SUB` whose verb is another). So one such call would leave a tape no replay can read. The draft: the line checks each call's input with the tape's own reader before `Node::step`, and refuses a bad one to its caller with a code; it never reaches Node and is not an input. Closes at R3, with the server page's S3. *Closed at R3, as drafted:* the world's line checks each call with the tape's reader before the step (the server page 2.6, as built at S1), and Node takes a `LineCall` as given and puts it on the tape whole. A frame is held the same way: the link layer gives Node only bytes it cut as one frame by their length field, and Node panics before the record on any other (the server page 2.5, as built at S3a).
5. **A tail's batches under one pointer** (2.3; found at R3). A gain's or a drop's tail can hold batches the world persisted at different times, with other groups' batches between them in the server's one stand-in journal, but kind 18 names its batches by one pointer, `first` and a count. The draft: the world puts a tail's batches in the journal again, side by side, before it hands Node the fact, and the pointer names those rows; else kind 18 takes a list of pointers, which is a SHAPES edit. Closes at R4, with the world's journal. *Taken at S4a:* the draft, in `full_journal.rs`; R4 checks it.
6. **The clients' histories in a seed's trace** (2.6; found at R4). R4's trace folder holds each server's tapes and journal segments; the client page's C6 writes the clients' histories (its `--history`) in another lane. The draft: at that merge the histories go in the same `<config>-<seed>` folder, a file a client, and `--keep` writes both. Closes when C6 and R4 meet on `v5`. *Closed at R7* (2.10, as built at R7): one file a seed, `history.jsonl`, not one a client, since 5.2's history is one a seed in the world's order; `--keep` writes it beside the tapes, and a red seed's trace holds it. Folding it into the seed line's hash is item 9.
7. **What the seed line's hash folds** (2.6; found at R4). 2.6 draws one hash over the executive's trace, then each server's tapes and journal, then each client's history. As built at S4a it folds the executive's trace alone, which already holds each Node step's running digest and the bytes of each line call. R4 keeps the line so, so that no seed line moves, and compares tapes and journals in `same-bytes` itself: byte for byte in A, B, A, and by their digest across two processes. The draft: fold them into the line when a line moves for another reason, at R5 at the latest. Closes at R5. *Taken at R5* (2.7, as built at R5): the line's hash folds each server's trace digest after the executive's hash, and every full-stack line moves once.
8. **What RP4 is caught by** (5.1, "R4's first runs"; found at R4). *Closed after the run*: the check's order was the flaw, and `world/tape.ts` now runs `tape-calls` first, on the events the tape holds, before the strict read; RP4 is red by `tape-calls` on `base` and `solo` seed 1, and RP2 and RP3 stay red by `tape-read`. The plant itself did not move. See 5.1, "R4's first runs".
9. **The clients' histories in the seed line's hash** (2.6; found at R7). From R7 a seed's trace holds its history (2.10, as built at R7), but the seed line's hash folds the executive's trace and the servers' traces only (2.7, as built at R5). The draft: fold each seed's history after the servers' traces, in the runner, with the TypeScript clients only, when every such line moves for another cause. Until then the client's monitors read the history, and `same-bytes` does not.

### 7.3 Owner points (V5-40)

1. **RT1's bar and OPS-11(d)'s number, due in 1b.** OPS-11(d)'s SHOULD half is on for 24 h at 3 % of a core or less within a stated disk budget; slices.json records it, not judges it *(checked)*. (A) No bar of its own: PERF-08 is judged with the recorder on, RT1's difference and RT2's share are recorded: no new speed bar, but a slow recorder shows only through PERF-08. (B) RT2's 3 % of a core becomes a judged bar in 1b: a speed bar, so the owner's; E-42 read 1.1 % to 1.7 % *(measured: E-42)*, so it would likely hold. (C) A bar on RT1's difference, such as commit p99 at most 5 % worse with the recorder on *(a guess)*: closest to what users feel, but a new number. This page leans to (A) until 1b's first reading.

### 7.4 The builder's lines to log in stage 0

Section 0's picks, a line each; TE1 to TE9; this page draws the 1a dashboard.

---

## Sources

BUILD 2.1 to 2.5, 3.2, 3.4, 4.3, 6.1; LAYERS 0.4, 4.4; REQUIREMENTS TEST-01, TEST-02, TEST-08, OPS-11, DEV-07, DEV-08; E-42; SHAPES 0, 6, 7, 10, 11, 12; ROWSTORE 2, 7; NOTES 40, 52; slices.json; the ledger; the server, client, kernel and deriver pages; `crates/sim`, `crates/wire`, `crates/wasm`; probe P2; `tools/rule-scan.mjs`; `data`'s `data-5`; STATUS.

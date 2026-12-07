# The recorder and its trace: the design for slice 1, before its code

This page designs the recorder of kernel inputs, its tape, and the one trace format that simulated and real runs write. It is a design, not code. Code and commits can cite it by section, as "RECORDER 2.4".

## Before you read

**What it designs.** The recorder: every kernel input on a tape, whole and in order, before the kernel steps on it, bulk bytes by a pointer into the journal, each call across the line recorded like a frame, and a kernel fault that stops only after the last inputs are written (`input-recorder.1`, `.2`, `.3`, `.5`, `.6`), in both halves: slice 1a in the simulator, 1b on real threads. One trace format for simulated and real runs (TEST-08). Replay: a tape replayed in the simulator byte for byte as a failing seed (OPS-11(d), E-42), and one method call replayed alone (NOTES 40). TEST-02's lint and check. The viewer and the dashboard the owner sees at 1a's end (BUILD 3.4). The pins, rules, tests, plants and order of work.

**What it does not design.** Node, the full-stack world, its runner and seed line, the `Line` interface, and how the world hands time and ids to TypeScript: [the server page](../server/DESIGN.md). The clock-and-random file, `client/src/world.ts`, and the client's histories: [the client page](../client/DESIGN.md). The deriver and its marks: the deriver page, `server/derive/DESIGN.md`. The kernel's door, its groups and their effects: [the kernel page](../crates/kernel/DESIGN.md). Slice 1b's journal, links and threads, past what the recorder needs of them. V5-4's timeline viewer, whose rules (`timeline-merge.1`, `.2`) are slice 7's: this page's viewer follows one write by position and merges no timelines.

**Marks.** *(counted)* counted from files. *(checked: file)* read there. *(measured: where)* a run gave it. *(reasoned)* argued, not run. *(a guess)* a guess; every size, dial and time is one. This page ran nothing of its own, so a *(measured)* mark names another's run. Line numbers are as the files stood on 2026-12-07.

**Pages it cites.** **BUILD**, **LAYERS** and **REQUIREMENTS** are `docs/v5-space/*.md` on the `design` branch; **E-42** is `docs/v5-space/experiments/E42-recorder/README.md` there. **SHAPES**, **NOTES**, **ROWSTORE**, **the ledger** and **slices.json** are in this folder. **The server page**, **the client page** and **the kernel page** are linked above; **the deriver page** is the one being written for the deriver. V5-n are in [docs/DECISIONS.md](../docs/DECISIONS.md).

**Words.**
- **The kernel**, on this page: everything behind Node's door (the server page 2.5): Node, its groups, and `flow` while Node calls it (the client page 1); from 1b, Raft too. It has no I/O, clock, thread or randomly ordered map (BUILD 2.4; the kernel page 1.2), so its effects are a function of its inputs.
- **An input**: one thing the kernel steps on: a frame, a tick, a call across the line, a Raft fact in 1a, an I/O completion in 1b.
- **The tape**: one process life's inputs, in SHAPES 10.4's bytes. **An event**: one entry on it. **A life**: a process from its start to its stop or crash; a restart is a new life (the server page 2.1).
- **A journal pointer**: a first chain number and a count, naming journal rows (SHAPES 10.4). **The stand-in journal**: the simulator's copy of a server's journal in 1a, written as SHAPES 6.3's rows.
- **The effects digest**: a running hash of everything the kernel handed out, put on the tape so a replay has something to compare with (2.4).
- **The trace**: what one run leaves behind to replay and to view: its tapes, its journals and, under a world, its clients' histories (2.6).
- **Replay**: a fresh kernel in the simulator, fed a tape's inputs in order, its effects compared with the digests.

---

## 0. The picks, one line each

| # | Question | Pick | Why |
|---|---|---|---|
| 1 | Where the recorder sits | At the kernel's two ways in, `Node::step` and `Node::line`: each puts the input on a `Tape` the caller owns, then steps | One place to record, as the kernel has one door (the kernel page pick 3); 1a's world and 1b's shell run the same code (BUILD 3.2 guard 3) |
| 2 | What "the kernel" covers | Node, its groups and `flow`; Raft from 1b | A replay must make every effect again, `DELTA`s too *(reasoned)* |
| 3 | One trace format | The tape. A run's trace is its tapes, journals and, under a world, its clients' histories; effects are never stored | TEST-08; SHAPES 10.4: "a replay makes them again and compares" |
| 4 | The simulator's trace hash | A view: the full-stack seed line hashes the trace; the leader-path and P2 worlds keep theirs | The kernel page's gates 5 and 6 |
| 5 | Raft in 1a | Its facts are a tape kind of 1a only (18), retired in 1b | Raft sits outside Node in 1a; its bytes come with 1b (the server page pick 8) |
| 6 | Bulk bytes in 1a | By pointer into a stand-in journal per server, in SHAPES 6.3's rows | `input-recorder.3` from 1a; final shapes from the first write (BUILD 3.2) |
| 7 | A hand-in | Recorded whole | Its writes are in no journal before the step (`input-recorder.1`); TE1 |
| 8 | Reads and the drain | Recorded, as the rule says; their share counted | `input-recorder.6`; NOTES 52 goes to the owner with the count (7.3) |
| 9 | Fidelity | An effects digest every `every` inputs: 1 under a world, 1,024 live *(a guess)* | A replay needs something to compare with, as in E-42 |
| 10 | A fault in 1a | The tape is the caller's, so a panic leaves every input on it, read out even after a WASM trap | `input-recorder.5`; 1b's shell flushes the same buffer |
| 11 | Who writes tape files in 1b | The shell, never JavaScript | No main-thread time (BUILD 2.2); one writer on the fault path |
| 12 | Call 5 | Kept; it copies the events since the caller's last drain; no product caller in slice 1 | The world reads tapes through its own exports, and 1b's shell writes the files |
| 13 | Replay | A world in `sim`: one Node, no network, native and as WASM | E-42's method |
| 14 | One call replayed | Under a world: the handler alone, fed by the replayed kernel | NOTES 40; the server page pick 6 |
| 15 | TEST-02's lint | One tool, `tools/clock-lint.mjs`; clock, random and timer names only in `client/src/world.ts` | BUILD 2.4; both pages' walls call it |
| 16 | TEST-02's check | Two processes alike, and seeds A, B, A in one process | The second catches state one seed leaves the next |
| 17, 18 | The viewer, the dashboard | Commands in `world/` that print lines and write one plain page each | The least; their look is the owner's (7.3) |

---

## 1. Where it sits

| Piece | 1a | 1b |
|---|---|---|
| The tape's bytes: header, framing, each kind's body, a strict reader, a running FNV-1a | `crates/wire/src/tape.rs` | the same |
| Recording and the digest: `Tape` | `crates/kernel/src/tape.rs`, called first in `node.rs`'s `step` and `line` | the same, on the kernel thread |
| The buffer's owner | the world (`crates/sim/src/full.rs`); the runner drains it after each outside step | the shell: the kernel thread fills, a writer thread hands full buffers to the system as files |
| Bulk bytes | the stand-in journal, `crates/sim/src/full_journal.rs` | the journal |
| The fault path | `world/run.ts` | the shell's panic hook, in `io` |
| Replay | `crates/sim/src/replay.rs`, an entry in `crates/wasm`, `world/replay.ts` | the same, with 1b's Node |
| One call replayed alone | `world/replay-call.ts` | a live tape's call: slice 4 (2.8) |
| TEST-02's lint and check | `tools/clock-lint.mjs`; `world/run.ts --again` | the same |
| The viewer, the dashboard | `world/view.ts`, `world/dash.ts` | the same, over a real run's dirs |

**Walls, each a test.**
1. `wire::tape` keeps `wire`'s rules: no dependency, `no_std`. `kernel::tape` keeps the kernel's: no I/O, no clock, no `unsafe` (the kernel page 1.2).
2. The kernel never reads its tape. A step gives the same effects with the tape and without it; the event tables run both ways and compare (5.2). So the recorder cannot change what it records, and RT1's on and off are like for like.
3. The recorder reads only the input it records and the effects the step handed out.
4. No product code reads a tape: only `world/` and the replay world do. A scan of `client/`, `server/` and `crates/kernel` finds no reader of `wire::tape` but `kernel::tape`'s writer.
5. No JavaScript on the recorder's path in 1b: the tape never waits on the main thread.

---

## 2. How it works

### 2.1 Recording at the door and at the line

```rust
// kernel/src/tape.rs
pub struct Tape { pub buf: Vec<u8>, inputs: u64, every: u32, digest: u64 }
impl Tape {
    pub fn new(every: u32) -> Tape;                       // every: inputs between two digest events
    fn put(&mut self, kind: u8, body: &dyn Fn(&mut Vec<u8>)); // kind u8, varint length, body (wire::tape)
    fn seen(&mut self, fx: &NodeFx);                      // folds the step's effects; every `every` inputs, event 17
}
// kernel/src/node.rs: the server page's sketch (2.5), with the tape added
impl Node {
    pub fn step(&mut self, i: NodeIn<'_>, tape: &mut Tape, fx: &mut NodeFx);          // frames, ticks, Raft facts (1a), completions (1b)
    pub fn line(&mut self, c: LineCall<'_>, tape: &mut Tape, out: &mut [u8]) -> u32;  // calls 1, 2, 4 to 8
}
```

The order inside both, fixed:
1. **Record.** The input goes on the tape whole: its kind, its length, its body (2.2). `step` does it for every input (`input-recorder.1`); `line` for every call, a read and a drain among them, before it chooses where the call goes (`input-recorder.6`). A read is a view in the kernel, not a door input (the kernel page 2.4), so `line` is its one way in, and the only place a read can be recorded.
2. **Step.** `step` hands the input to Node's code; `line` sends calls 1, 2, 7 and 8 to the door and serves call 6 from the views. For call 5 it does nothing more: the caller copies the tape bytes since its last drain, since the tape is the caller's.
3. **Digest.** `seen` folds the effects into the digest (2.4).

The tape is a parameter, not Node's field: a panic in step 2 leaves the input on a buffer outside Node (2.5). `step` clears `fx` and keeps its room, as the kernel's door does (the kernel page 2.4).

### 2.2 What each input becomes

| Input | Half | Tape event (SHAPES 10.4 and 11.10, after stage 0's edits) |
|---|---|---|
| A frame from a client or member link: `HELLO`, `PING`, `ASK`, `ANSWER`, `SUB`, `END`; from 1b the Raft verbs | 1a, 1b | 1, frame received: the link and the whole frame; a frame's batches by pointer (2.3) |
| A link up or down | 1a, 1b | 9, 10 |
| A tick: the world's time in 1a, the steady and wall clocks in 1b | 1a, 1b | 3. In 1a both clocks are world time (the server page 2.2), so writer time is on the tape |
| A Raft fact: appended, committed, an entry to apply, gained with its tail, lost, dropped, cut | 1a only | 18, new (TE3): the entries by pointer |
| Call 1, hand in: runs' writes and own asks | 1a, 1b | 8: the buffer whole (TE1) |
| Call 2, take | 1a, 1b | 11 |
| Call 5, drain the recorder | 1a (the world's `Line`), 1b | 15, new (TE2) |
| Call 6, read rows | 1a, 1b | 13 |
| Call 7, listen | 1a, 1b | 12 |
| Call 8, open or close a resource (the server page's E5) | 1a, 1b | 14, new (TE2) |
| Call 4, read health | 1b | 16, new (TE2) |
| Fsync done, boot replay, bad batch found | 1b | 4, 6, 7 |

Call 3 is slice 5's and gets its kind then. A tape file is one life's: SHAPES 6.2's header, file kind 3, with the life in the lease epoch's field under a world (TE6), then events. A row number on a read event is safe to replay, since a replay places rows the same way *(checked: SHAPES 10.1)*.

### 2.3 Bulk bytes by reference

Bulk bytes are batches (SHAPES 5.3) that the journal holds in arrival order (`input-recorder.3`). Everything else goes on the tape whole: an `ASK` is an input of a few hundred bytes and is not in the journal before the step *(reasoned)*.

- **1a.** The world keeps, per server, a stand-in journal: each batch Raft persists on that server, in the order persisted, as a SHAPES 6.3 row of kind 1 with its chain number and group. Terms and votes stay Raft's, outside Node, and are not written. It survives a crash, as the memory disk does. A Raft fact's entries go on the tape as a journal pointer. The world persists an entry before it hands Node the fact, so a pointer names rows already written *(reasoned)*; `tape-read` checks it on every seed (5.1).
- **1b.** A follower's `APPEND` carries batches that the journal writes after the kernel steps on the frame, so at the moment of recording they are not there yet. The draft: the event names the chain numbers they get if the step writes them, and a batch the step does not write goes on the tape whole, right after, before the next input. An open point (7.2 item 1).
- **The window** (`input-recorder.4`, slice 2): the journal keeps what the tape points at. Slice 1 never cuts the journal (SHAPES question 3's draft), so every pointer holds in slice 1 *(reasoned)*.

### 2.4 The effects digest

- **What it folds**: every effect a step hands out, in the order handed out: answers, frames out, sealed batches, notices, take items, read results, calls up, the listener flag, `flow`'s frames. Bytes already under a checksum the kernel made (a batch's records, a frame's batches) enter as that checksum, to keep 1b's cost down *(reasoned; RT1 times it)*.
- **When**: every `every` inputs, event 17 holds the count of inputs so far and the digest so far; and once more at a clean stop. Under a world `every` is 1, so a replay names the first input whose effects differ.
- **The hash**: FNV-1a 64, which `wire` already has *(checked: crates/wire/src/slot.rs:32)* and the simulator's trace uses *(checked: crates/sim/src/trace.rs)*, made running.
- It is not a check against a torn file: the tape has no checksum of its own in slice 1 (TE7).

### 2.5 A fault

A kernel fault panics with its rule id in the text (the kernel page 2.4). By 2.1's order its input is already on the tape, and the tape is outside Node.

- **1a, native**: the panic unwinds, since the release profile sets no `panic = "abort"` *(checked: Cargo.toml)*. The runner catches it, writes the trace, prints the text, exits 1.
- **1a, WASM**: a panic traps the module; its memory stays readable, but it is not called again. The world keeps each server's tape pointer and length in a small table at an address fixed at reset, so the runner reads each tape's tail from memory, writes the trace, prints the text and exits 1. The whole world stops with it, so an acknowledged write surviving a fault is 1b's test (R11).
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

**The simulator's trace hash is a view of the trace.** Today it is an FNV-1a hash over every step's events, never stored *(checked: crates/sim/src/trace.rs, exec.rs)*. The leader-path and P2 worlds keep theirs: they run no Node, and the kernel page's gates 5 and 6 pin them. The full-stack seed line prints one hash, over the executive's own trace, then each server's tapes and stand-in journal, then each client's history, in endpoint order. So TEST-02's "same bytes" is "same hash", and a mismatch is found by comparing kept traces event by event. A trace is kept for a red seed or with `--keep`; otherwise it is hashed and dropped. The kernel page's pick 26, no input log in the leader-path world, stands: that world runs no Node.

### 2.7 Replay of a tape, as a failing seed

`crates/sim/src/replay.rs` is a world of one server and no network. It makes a fresh Node, hands it the tape's events in order through `Node::step` and `Node::line`, reads each pointer's rows from the trace's journal, folds the effects into its own digest and compares at each event 17. It ends `same`, `differs at input n`, or `fault at input n` with the text. It runs native and as WASM; `world/replay.ts` runs it on a trace.

Three readings, fixed now:
1. **Fidelity**: every server tape of the 1,000-seed reading replays `same` (E-42: 18 of 18 *(measured: E-42)*).
2. **The check can fail**: on 100 tapes *(a guess)*, two neighbouring inputs swapped; at least one replay must differ, and the share is recorded. In E-42 an event a step late changed a follower's effects in 8 of 10 cases and the leader's in 0 to 2 *(measured: E-42)*.
3. **A fault** replays to the same input and text (2.5).

**As a failing seed.** A kept trace joins `world/seeds/` with a line saying what it shows: a fault and its text, or the monitor that went red. Every change replays each kept trace and wants that line; a fix's commit changes the line and says why, as the kernel page's gate 6 lets a commit move a hash. The replay's speed is recorded (E-42: 75 to 115 times the run's *(measured: E-42)*).

### 2.8 Replay of one method call

The question NOTES 40 leaves for slice 1: can one call be run again alone, from the recorder? Under a world, yes *(reasoned)*:

1. Replay the server's tape (2.7) to the take whose items hold the call (SHAPES 10.3 kind 2).
2. Make a fresh `data` Runtime whose backing reads the replayed kernel, and a `ctx` as the server page's run makes it (`methods.2`): `ctx.now()` is the world time of that take, from the tick before it; `ctx.id()` comes from the life's seed and the call's stream and number (`world.5`). The life's seed comes from the run seed, the server and the life, which the seed line and the tape's header give (TE6).
3. Run the app's handler, capturing each write and own ask it makes and its end as hand-in items (SHAPES 10.2, numbered as the server page's E1 and E2).
4. At each `await` of its own write, replay on to the take whose kind 9 item answers it, by the call's link, ask number and the write's number in the run; resolve it and run on. Its reads are served by the replayed kernel, as of the last take replayed (`row-store.3`).
5. Compare the captured items, byte for byte, with that run's items in the tape's hand-in events, and its end with the recorded end.

It shows that a handler is a function of its argument, its `ctx` and the rows as of its takes. A handler that keeps state between calls does not replay alone, and the replay names the first item that differs. The kernel's replay never needs JavaScript's clock: a live `fero.now()` reaches the kernel only inside a hand-in or an `ASK`, both recorded whole. Only this JavaScript replay needs the ids, so a live tape's call waits for slice 4, where a method's ids come from the recorded input (NOTES 40).

### 2.9 TEST-02: the lint and the check

**The lint**, `node tools/clock-lint.mjs`, ends `ok clock-lint`.
- It reads every `.ts`, `.mts`, `.js` and `.mjs` file under `client/src/` and `server/`, but `server/test/`, with comments and strings blanked by `rule-scan`'s own `mask` *(checked: tools/rule-scan.mjs exports it)*.
- Outside `client/src/world.ts` it fails on `Date`, `performance`, `hrtime`, `uptime`, `Math.random`, `crypto`, `getRandomValues`, `randomUUID`, `setTimeout`, `setInterval`, `setImmediate`, an import of `crypto`, `perf_hooks` or `timers` (with or without `node:`), and `eval` and `Function(`, which hide a name from any scan.
- The server page's wall 3 (its gate 14) and the client page's wall on `world.ts` call this one tool, so the list lives in one place; the client page's ban on `net` stays its own.
- Its limits: a name built at run time, such as `globalThis['Da' + 'te']`, and code it does not read. `data` 5 reads `performance.now()` only to time its devtools hooks *(checked: `data`'s branch `data-5`, kernel/runtime.ts:239 and 263)*, which fero never installs. The check is the net for both.
- `--selftest` plants each word in turn in a copy of a clean fixture and wants red each time, and `ok` on the clean copy.

**The check**, on the full-stack world:
1. **Two processes**: `node world/run.ts --config <c> --seeds 1..200` twice gives the same seed lines (the server page's gate 16).
2. **A, B, A in one process**: `--again` runs each seed, the next, then the first again, and wants its two lines equal. Two processes running the same seeds in the same order make the same mistakes, so a counter at module level that a reset leaves alone passes check 1 *(reasoned)*; check 2 catches it.
3. **What makes it bite**: `base` and `calls` always write `fero.now()` and `fero.id()` into some rows, and a handler writes `ctx.now()` and `ctx.id()` (an ask of the server page), so the values reach asks and hand-ins, so the tapes and the hash. Writer time is in every batch, from the ticks.
4. On a mismatch the runner names the first event that differs: process, life, number, kind.

### 2.10 The viewer

`node world/view.ts <trace> [--write <client>:<n>] [--html <file>]` replays each server's tape (2.7) and prints one write's hops, a line each: the world time in milliseconds, the time since the call, the process, what happened, and the position. With no `--write` it takes the first write answered `done`. Every hop is found by an identity, never by time: the attempt (its session, stream and number), the ask (its link and ask number), the record's position (slot, epoch, sequence), and the deriver's mark.

1. **The call**: the client's history line for the attempt (the client page 5.2).
2. **The ask arrives**: the leader's frame event whose `ASK` carries that stream and number, on that client's link.
3. **Judged and sealed**: the leader's replay seals a batch holding the record; its position is the write's.
4. **On the leader's disk**: 1a, the Raft fact "appended" for that batch; 1b, the fsync done that covers its row.
5. **At each follower**: 1a, that follower's Raft fact applying the entry; 1b, the `APPEND` received and its fsync done first.
6. **Committed**, then **folded** on each copy: the apply's notice at that position.
7. **The answer**: the `ANSWER` on the client's link with that ask number, whose version is the position; then the client's history line.
8. **The second client**: the `DELTA` whose run holds that position, from the server that serves its `SUB`; then its callback, from the client's line naming that position.
9. **The deriver**: the take whose notices hold that position, on the server where the deriver runs; the deriver's write going down, whose mark names the record's sequence (`srchi-marks.9`; the mark's bytes are the deriver page's); its record in `totals`, and its answer.

`--html` writes the same lines as one plain page with no outside files. A real run has no world, so there the viewer runs from hop 2 to the `DELTA` leaving.

**TEST-08's viewer test**, `world/test/view.test.ts`: on fixed `base` seeds, for each write answered `done`, it finds the write's input (the event that brought the ask: a client's frame, or a hand-in or own ask for a server's write), its ask (in a sealed batch, with its stream and number), its records (at one position, the same on every copy that applied it and in every `DELTA` that carried it) and its answer (whose version is that position), each once and in time order. It reads only tapes and journals, so it runs unchanged on a real run's dirs (R14).

### 2.11 The dashboard

`node world/dash.ts <seed lines> [--html <file>]` reads a sweep's seed lines, each carrying the configuration, the seed, `ok` or the first red monitor with its tick, the trace hash, and the chaos drawn: crashes, cuts, messages lost, leader changes (an ask of the server page, which owns the runner and its line). It prints, by configuration, the seeds run, green and red; the chaos in words, from the configuration's `Chaos` settings (a crash in 2 % of ticks for 3 to 12 ticks, and so on) and its scripted event (a leader killed, a partition, a retry landing twice); and each red seed's viewer command. `--html` writes the same as one plain page, with a box where a typed seed shows its line, its chaos and its viewer command. This closes the server page's open point on who draws the 1a dashboard.

### 2.12 1b, on real threads

Built in 1b; 1a fixes the bytes and the code at the door.
- **The writer.** The kernel thread fills the tape; a writer thread hands full buffers to the system as files, in the page cache with no fsync, as E-42 did, rolled at a size and kept to a window in bytes (dials; TE7).
- **Whole frames.** The link threads hand the kernel only whole frames, and the recorder records at the door, so a socket chunk never reaches the tape (`input-recorder.2`). E-42's follower parser depended on chunk edges *(checked: E-42)*; R14 splits frames at every byte on a real socket.
- **Other threads.** Hand-ins, listens, opens and closes reach the kernel thread as its inputs. A take and a read run on the main thread beside the kernel (ROWSTORE part 2), and `flow` moves onto the link threads (the client page 1). The draft: those reach the tape through one queue, in call order, each naming the take it reads as of, and the kernel records when it sees a take (7.2 item 2).
- **Raft moves into Node** (the kernel and server pages' move): kind 18 retires, and member frames go on the tape as frames, batches by pointer. That needs SHAPES 7.4's bytes and question 11.

---

## 3. Bytes

**Read and written.** SHAPES 6.2 (the file header), 6.3 (journal rows, for the stand-in), 7.1 (each frame event read as one whole frame), 10.1 and 10.2 (the calls' inputs, hand-ins whole), 10.4, 11.4 (file kind 3), 11.10.

**Draft edits, stage 0 (R0.1).** SHAPES 0 lets a draft change with no card *(checked)*; each is a builder's line, made before any code, in SHAPES's form and state letters.
- **TE1, 10.4 kind 8**: "writes handed in" is call 1's buffer as handed in (10.2's items and the server page's own asks, its E4), not a journal pointer: the batches do not exist before the kernel steps on them (`input-recorder.1`).
- **TE2, 10.4 and 11.10**: new kinds 14, an open or close of a resource (call 8's input, as the server page's E5 gives it); 15, a drain of the tape (the buffer's size); 16, a read of health (the buffer's size; built in 1b).
- **TE3, 10.4 and 11.10**: kind 18, a Raft fact, while Raft sits outside the kernel: the group (18 bytes), a fact code `u8` (1 appended, 2 committed, 3 an entry to apply, 4 gained, 5 lost, 6 dropped, 7 cut), its numbers (index, term, target) as `varint`s, then its entries as a journal pointer. Written in 1a, retired in 1b; the number is not used again.
- **TE4, 10.4 and 11.10**: kind 17, the effects digest, not an input: the count of inputs so far `u64` and the digest `u64` (2.4). The page's line "the kernel's effects are not on the tape" gains "but their digest".
- **TE5, 10.4**: a journal pointer names only batches the journal holds; in 1a they are written before its event, and a batch the step does not write is never named by one (1b's form for a follower's `APPEND` stays open, 7.2 item 1).
- **TE6, 10.4**: a tape is one life's. Under a test world the header's lease epoch is the life and its member id the world's id for the server.
- **TE7, question 23, for slice 1**: the tape has no checksum of its own; a torn last event at a file's end is cut on read, as a torn journal row is (`journal.5`). The window is a size in bytes, a dial of the shell, with no config key in slice 1 (7.3 item 6).

**Questions.** Closes 23 for slice 1 (TE7). Needs 11 (etcd's messages on the Raft verbs) only in 1b, when member frames reach the tape.

---

## 4. Rules

### 4.1 Ids held here

All are slice 1 in the ledger *(checked)*. Rust sites use `rule!` (the kernel page's form). This page has no TypeScript site; the TypeScript form is the server page's 4.1.

| Id | Site | Off form | Half |
|---|---|---|---|
| `input-recorder.1` | `kernel/src/node.rs`: `step`'s first act | value: the input put on the tape after the step | 1a |
| `input-recorder.2` | `kernel/src/tape.rs`: a frame's event | value: the frame put on as two events, its header, then its messages | 1a; 1b adds the split-socket test |
| `input-recorder.3` | `kernel/src/tape.rs`: a Raft fact's entries (1a); a frame's batches (1b) | value: the bytes whole | 1a |
| `input-recorder.6` | `kernel/src/node.rs`: `line`'s first act | block: the call not recorded | 1a |
| `input-recorder.5` | the shell's panic hook, in `io` | block: the process stops with no write | 1b. In 1a it is held by 2.1's order and the caller's buffer, and checked by the fault table (5.2) |

Five ids; four switch in 1a and five by 1b *(counted)*. T4's 85 % (BUILD 2.5) asks 4 of 4 at 1a and 5 of 5 at 1b *(arithmetic: 3.4 and 4.25, rounded up)*. `input-recorder.4` is slice 2's (2.3).

### 4.2 Ids leaned on, by owner

- **The server page**: `world.2` and `world.5` (its plants J11 and J12, which this page's check catches); `main-wake.1`; `methods.2`, `.10`; `writer-judging.10`'s sites in JavaScript; the run's stream, `stream-numbers.15`. The client page names this page for `world.2`; the server page holds it (its 4.2), and this page holds only the check that catches it.
- **The kernel page**: `batch-checksum.1` (the planted fault); `fold-all.3` (the fold reads no clock); `writer-time.3`; `row-store.3` (a read as of the last take, which is why it replays).
- **The deriver page**: `srchi-marks.9` (the mark the viewer follows).
- **1b's page**: `journal.1` (one stream, in order: why a pointer names arrival order); `journal.5`.

---

## 5. Tests

### 5.1 Monitors over the 1,000 full-stack seeds

| Monitor | Checks | When | Catches |
|---|---|---|---|
| `tape-read` | every tape and stand-in journal reads strictly: the header; each event; each frame event one whole frame by SHAPES 7.1's length; each pointer naming rows the journal holds, in 1a written before its event | every seed | `input-recorder.2`, `.3` |
| `tape-calls` | per server, the line calls the world's `Line` made, by number and in order, equal the tape's call events | every seed | `input-recorder.6` |
| `replay` | each server tape replays `same` (2.7) | every seed of the 1,000-seed reading; a shard in the loop | `input-recorder.1` at a fault; `.6` for a call that changes the kernel |
| `twice` | TEST-02: two processes, and A, B, A (2.9) | gate 16's 200 seeds; the whole reading nightly | `world.2`, `world.5`, state left between seeds |
| the viewer test | TEST-08 (2.10) | fixed seeds in the loop; every `base` seed nightly | a line-up by time or by half an identity |

F-02, F-04, TEST-13, the total and the deriver's output are the other pages' monitors and read no tape; this page gives each red seed a trace to open and replay.

### 5.2 Event tables

`crates/kernel/tests/tape.rs`, one input a row, with no world: the tape bytes wanted exactly, from `wire`'s golden files. Each `NodeIn` kind; each line call, a read and a drain among them; a Raft fact with entries (a pointer, never the bytes); with `every` 1 a digest after each input, and with `every` 3 one after each third; each step's effects equal with the tape and without (wall 2); and **the fault table**: an entry with a wrong batch checksum makes the apply fault, and the tape's last event is that input, whole. `crates/wire/golden/` gains the header and one file a kind, and `bad-` files: a frame event that is not one frame, a pointer with a count of 0, an unknown kind.

### 5.3 Planted mistakes, fixed now

A plant counts only on a seed that is green with no plant.

| Plant | What | Caught by |
|---|---|---|
| RP1 | `input-recorder.1` off: an input recorded after the step | the fault table; the fault seed's replay does not fault |
| RP2 | `.2` off: a frame recorded in chunks | `tape-read`; RC2 (two events for one input) |
| RP3 | `.3` off: bulk bytes copied whole | RC1: a follower's tape bytes a batch grow with its values |
| RP4 | `.6` off: a crossing not recorded | `tape-calls`; `replay` |
| RP5 | `.5` off: a fault that stops before the last write | 1b: R11's test, whose tape file ends before the faulting input. 1a's twin, a plant in `world/`: the runner writes what it drained and drops the tail; the kept trace then replays with no fault |
| RP6 | a clock read outside the one file: `Date.now()` in a fixture under `server/` | `clock-lint --selftest` |
| RP7 | a clock read the lint cannot see: `globalThis['Da' + 'te'].now()` written into a row by a scenario's server code | `twice` |
| RP8 | a counter at module level in `server/`, not cleared by a reset, used in an id | `twice`'s A, B, A |
| RP9 | two neighbouring inputs of a tape swapped | `replay` differs on at least one of 100 tapes |
| RP10 | the viewer joins an answer to its ask by the ask number alone | the viewer test: two clients' ask numbers start alike |
| RP11 | a handler that counts its calls in a module variable | the replay of one call differs, and names the item |
| J11, J12 | the server page's `world.2`, `world.5` off | `twice` |

### 5.4 Pins

**Counted, in 1a** (BUILD 2.3), on a `still` scenario: one client, no chaos, 10,000 whole-row sets with values of 100 B, then of 10 KB *(sizes a guess)*. A call of the recorder is one event put on the tape.
- **RC1, bytes a record** (OPS-11(d)'s counted pin, its bytes). Bars derived from the rules, not numbers: a follower's tape bytes a batch do not change with its values' size (`input-recorder.3`); the leader's are its `ASK` frames' bytes and a part that does not grow with the values. The numbers are read and recorded, and so is their share of the journal's bytes (E-42: 0.15 % to 0.4 % *(measured: E-42)*).
- **RC2, events a record** (its calls). Bar derived: one event an input, plus one digest every `every` inputs. Read and recorded: the share of reads and drains, in events and bytes, beside a listener's first picture, a full pass of many reads: NOTES 52's count.
- **RC3**: on every seed, `tape-calls`' counts.

**Timed and recorded, in 1b**, on the quiet machine:
- **RT1** (the timed pin): commit p99 with the recorder on against off, A B A B, in PERF-08's frame. PERF-08 is judged with the recorder on, as it ships; the difference is recorded. No bar of its own (7.3 item 5).
- **RT2** (the SHOULD half): 24 hours at a steady load: the recorder's share of a core (the process's CPU, on against off), its bytes a day, and the disk budget stated: the tape's window and the journal kept for it. Recorded, not judged *(checked: slices.json)*. E-42 read 1.1 % to 1.7 % of a core at 50,000 appends a second *(measured: E-42)*.

### 5.5 Gates on every change

The kernel page's twelve, the server page's and the client page's, and:
1. `node tools/clock-lint.mjs` ends `ok clock-lint`, and `--selftest` passes; the walls gates of the two pages run it.
2. `cargo test`: `wire`'s tape goldens and the tape event tables.
3. From R4, on gate 16's 200 seeds: `tape-read`, `tape-calls` and `twice`, both forms. From R5, `replay` on a shard: inside the 30-second loop if it fits, else nightly, as the kernel page's gate 8 says.
4. From R7, the viewer test on three fixed `base` seeds *(a guess)*.
5. Touched rules bite: `--off <id>` for each id of 4.1 whose marker a diff adds or moves (the kernel page's gate 10).

---

## 6. Order of work

Small commits, each green on 5.5. Sizes are lines with tests, each a guess.

| Step | Commit | Green | Size | Waits on |
|---|---|---|---|---|
| R0.1 | SHAPES TE1 to TE7 | `ledger-gate` | text | nothing |
| R0.2 | STATUS lines (7.4); the asks of 7.2 items 4 to 7 to the sibling pages | `ledger-gate` | text | nothing |
| R1 | `wire::tape`: header, framing, each kind, the strict reader, a running FNV-1a; goldens | `wire`'s tests | 450 | nothing: starts now |
| R2 | `tools/clock-lint.mjs` and `--selftest` | gate 1 | 150 | nothing: starts now; it reads what S1 and C1 write |
| R3 | `kernel::tape`; `Node::step` and `Node::line` record; markers `.1`, `.2`, `.3`, `.6`; the digest; the event tables | the tables; RP1 to RP4 bite there | 600 | the server page's S3 (Node) |
| R4 | the world's side: a tape per server life, the table for a trap, the stand-in journal, a red seed's trace, the seed line's hash; `tape-read`, `tape-calls`, `twice` with `--again` | 200 `base` and 200 `solo` seeds green on them; RC3; RP8 | 500 | the server page's S4 |
| R5 | replay: `replay.rs`, its WASM entry, `world/replay.ts`, `world/seeds/`; the fault seed | `replay` on every seed; RP9; RP5's 1a twin | 450 | R3, R4 |
| R6 | RC1 and RC2 on `still`; NOTES 52's count | the pins read | 200 | R4; the server page's S6 for reads |
| R7 | the viewer and TEST-08's test | the test on fixed seeds; RP10 | 700 | R5; the client page's C6; the deriver; the server page's S7 for a server's write |
| R8 | the dashboard | its page from the 1,000-seed sweep | 250 | the server page's S8 |
| R9 | the replay of one method call | every call of 50 `calls` seeds *(a guess)* replays `same`; RP11 | 400 | the server page's S7; the kernel's D1 and D2 |
| R10 | 1b: the shell's recorder: the kernel thread fills, a writer thread writes files, rolls them and keeps the window | a real process writes tapes 1a's reader reads | | 1b's shell |
| R11 | 1b: `input-recorder.5`'s hook; a planted fault with three processes and a hard kill; nothing acknowledged lost (BUILD 4.3) | RP5 | | R10 |
| R12 | 1b: member frames' batches by pointer; 7.2 item 1 | RC1 on real followers | | R10; the journal; Raft in Node |
| R13 | 1b: RT1 and RT2 | recorded | | the quiet machine |
| R14 | 1b: TEST-08 on a real run: the example's dirs through the viewer test; one real tape replayed in the simulator `same`; the split-socket test; 7.2 item 2 | | | R10 to R12 |

1a is about 3,650 lines *(a guess)*. R1 and R2 start now; R3 waits on Node, R4 on the full-stack world, R7 and R9 on the client's link, the deriver and the method. The 1b steps are named, not sized: 1b's page sizes them.

---

## 7. Risks, open points and owner points

### 7.1 Risks

1. **The recorder's cost in the world.** A digest after every input may push TEST-01's 200 seeds past 1 s; P2 read 303 ms with no recorder *(measured, provisional: P2)*. If so, the world raises `every`, and a replay names a stretch of inputs, not one. R4 measures it.
2. **TEST-08 is whole only in 1b.** 1a's tapes hold kind 18 where 1b's hold member frames. If Raft's move into Node slips, the two halves' tapes differ by that kind; the viewer reads both.
3. **The digest on 1b's kernel thread.** PK1 is already past its bar (STATUS, 2026-12-06). RT1 times the digest; its reach is the builder's dial (2.4), since it is a check, not a rule.
4. **Reads on the tape.** A listener's first picture is a full pass of many reads (NOTES 52). RC2 counts it.
5. **A WASM trap ends the whole seed** (2.5), so 1a cannot show an acknowledged write surviving a fault. R11 does, in 1b.

### 7.2 Open points (the builder's, a line each in STATUS)

1. **A follower's `APPEND` whose batches the step does not write** (2.3): the draft is a pointer, then the bytes whole after the step. Closes at R12.
2. **The order of inputs from threads other than the kernel's** in 1b: the main thread's calls and `flow` on the link threads (2.12). Closes at R14, beside ROWSTORE's mark model (slices.json, slice 1).
3. **`every` and the window's size**: dials, set from R4 and from RT1 and RT2.
4. **The seed line's fields** for the dashboard (2.11): an ask of the server page. Before R8.
5. **The client history**: the attempt's stream and number on each line, and a callback line naming its commit's position: an ask of the client page. Before R7.
6. **The world's tape exports**: each server's tape since the last read, and the table of 2.5 for a trap: an ask of the server page's S4. Before R4.
7. **Who holds `world.2`**: the client page's 4.3 names this page; the server page's 4.2 holds it. One line in the client page.

### 7.3 Owner points (V5-40)

1. **NOTES 52, reads on the tape.** (A) Keep reads and the drain on the tape, as `input-recorder.6` says: this page; the cost is RC2's count. (B) Narrow the rule to the crossings that change the kernel: a rule's text, so the owner's. RC2's count comes first.
2. **The viewer's look** (taste). (A) Lines in a terminal, and the same lines as one plain page: this page. (B) A drawn timeline, a lane a process. (C) Other hops or other words.
3. **The dashboard's look** (taste). (A) A page with the counts and a box that shows a typed seed's line and the viewer's command: this page. (B) A page that runs a typed seed in the browser, with the whole stack built for it: about 1,000 more lines *(a guess)*.
4. **A number for the counted pin.** The pages give none; this page holds two bars derived from the rules (RC1, RC2) and records the numbers. E-42's line, at most twice the journal's bytes, could be the owner's bar.
5. **RT1's bar.** None is given; this page judges PERF-08 with the recorder on and records the difference. A bar of its own is a speed bar.
6. **The tape's window as a config key** (question 23): none in slice 1. A key users set is a name users read.
7. **A client recorder.** No slice-1 rule records a client, so a real run's viewer runs from the ask's arrival to the `DELTA` leaving. Recording clients later is direction.

### 7.4 The builder's lines to log in stage 0

Section 0's picks, a line each; TE1 to TE7; this page draws the 1a dashboard.

---

## Sources

BUILD 2.1 to 2.5, 3.2, 3.4, 4.3, 6.1; LAYERS 0.4, 4.4; REQUIREMENTS TEST-01, TEST-02, TEST-08, OPS-11, DEV-07, DEV-08; E-42, read whole; SHAPES 0, 6, 7, 10, 11, 12; ROWSTORE 2, 7; NOTES 40, 52; slices.json; the ledger; the server, client and kernel pages; `crates/sim`, `crates/wire`, `crates/wasm`; probe P2; `tools/rule-scan.mjs`; `data`'s `data-5`; STATUS.

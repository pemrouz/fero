# The server in slice 1a: its design, before its code

## Before you read

**What it designs.** The server in slice 1a, the simulated half of slice 1 (BUILD 3.4), in four parts:

1. **The full-stack world**: how one seed runs the Rust half (the executive, the fake network, three servers, Raft per group, the kernel) and the TypeScript half (each server's main thread with `data`, the clients) as one run: BUILD 2.1's "one simulator, built twice".
2. **A server in slice 1**: two groups fixed at founding, three fixed voters, routing by a fixed slot table (BUILD 3.4's L1 row), as product code from 1a.
3. **The main thread**: the JavaScript side of the wake and the take, and fero's side of `data`'s backing.
4. **The method in its whole form** (V5-43 item 3): the JavaScript half of the kernel's stage D.

**What it does not design.** The kernel's judge, row store, apply and stage D: [crates/kernel/DESIGN.md](../crates/kernel/DESIGN.md). The client, its session, stream numbers, routing, resends, answers and errors, the live link both halves (`SUB`, the fan-out in Rust, positions) and the `#sessions` lease: [client/DESIGN.md](../client/DESIGN.md). The deriver, joined slots and stage M: [server/derive/DESIGN.md](derive/DESIGN.md). The recorder, the tape, the trace format, the viewer, TEST-08, TEST-02's lint and replay: [spec/RECORDER.md](../spec/RECORDER.md). `data` 5's side of the backing (`data-backing.1` to `.6`): `data`'s plan. Slice 1b's threads, journal, sockets and addon, except the room 1a leaves for them.

**Marks.** *(counted)* counted from files. *(checked: file)* read there. *(measured: where)* a run gave it. *(reasoned)* argued, not run. *(a guess)* a guess; a size or a time is always one. Line numbers are as the files stood on 2026-12-06.

**Pages it cites.** **BUILD**, **LAYERS**, **API** and **REQUIREMENTS**: `docs/v5-space/*.md` on the `design` branch. **SHAPES**, **ROWSTORE**, **NOTES**, **the ledger** (`ledger.json`) and **slices.json** are in [spec/](../spec/README.md); V5-n in [docs/DECISIONS.md](../docs/DECISIONS.md). **DESIGN**: the kernel's page. **The page**: [models/leader-path/README.md](../models/leader-path/README.md). **P2**, **P6**: [probes/](../probes/README.md) `p2/` and `p6/`. Where a seam is a sibling page's, this page says so in one line.

**Words.**
- **Seed**: one number that fixes every random choice of a run. **World**: what a seed runs. **Step**: one thing the executive does.
- **The leader-path world**: `crates/sim/src/lead*.rs`, where each copy runs a **path** through `trait Path` *(checked: lead.rs:613)*. **The full-stack world**: this page's new world, Rust and TypeScript in one seed.
- **Group**: one Raft log with one leader. **Slot**: one of 4,096 hash buckets a row's partition falls in (SHAPES 2). **Copy**: one server's replica of a group. **Layout**: a resource's groups, the slots each owns, and its voters.
- **Node**: a server's kernel state above its groups: resources, layouts, routing, relays, the wake flag, the line's calls. New, in `kernel`.
- **The line**: the boundary between Rust and JavaScript on a server; **`Line`**, the TypeScript interface of its short list of calls (SHAPES 10.1). **Take** (call 2) brings items up; **hand-in** (call 1) takes writes down; the **wake** starts a **turn**, one main-thread step (SHAPES 10.7).
- **Run**: one execution of a method's handler. **Own ask**: an ask a server process makes itself, from its code or a run, sent down the line.
- **Marker**: `rule!("id", ...)` in Rust, `rule('id', ...)` in TypeScript (4.1). Its **off form** runs when a test switches that id off. A **plant** is one id switched off, to see a test turn red.

---

## 0. The picks, one line each

| # | Question | Pick | Why |
|---|---|---|---|
| 1 | Two worlds or one | Two: the leader-path world stays native, the kernel's fast loop; the full-stack world is new, WASM under Node, over product code | BUILD 2.5's T2 and T3; the page's oracle and plants stay |
| 2 | Who drives a full-stack seed | JavaScript, through a **resumable executive**: `Exec::step` runs Rust until a step needs JavaScript, and returns it | Rust cannot wait on a promise inside a WASM call *(reasoned)* |
| 3 | When a JavaScript step ends | After one macrotask (`setImmediate`), in a step that started or resumed a run | Every microtask runs first, in the same order each run *(reasoned)* |
| 4 | Many processes in one heap | Each has its own state and `data` Runtime; the runner sets the **current process** before each step; a line call for another fails the seed | Three servers and the clients share one Node process |
| 5 | Time | A fixed start + tick × 1 ms (a dial); it moves only between steps | TEST-02; the executive's clock is in ticks *(checked: crates/sim/README.md)* |
| 6 | Ids | A seed per process life (run seed, endpoint, life); a run's ids from it and the call | One call replays alone (spec/RECORDER.md) |
| 7 | Where routing lives | Product code from 1a: `kernel::node` | BUILD 2.1 puts it in `kernel`; 1a tests what 1b ships |
| 8 | Raft in 1a | The world drives `raft::RawNode` and hands Node its facts (DESIGN pick 1); Raft messages are Rust values, asks and answers SHAPES frames | Raft's bytes come with 1b's links; client bytes are final from the first write (BUILD 3.2 guard 2) |
| 9 | Founding | Fixed at the open: group 0 holds slots 0 to 2,047, group 1 the rest; the world's three servers vote, or one with `listen: false` | BUILD 3.4's L1 row |
| 10 | System records | None logged in slice 1 (E7); a client learns the layout and leaders from the resource check's answer (E8) | The rules that write and read them (`home-records.1`, `meta-directory.1`, `soft-directory.9`) are slice 2's *(checked: the ledger)*; their bytes are question 13, due in slice 3 *(checked: SHAPES 12)* |
| 11 | A resource id with no store | A fixed hash of the project and the name | Three servers agree with no create (slice 2's) |
| 12 | The line in product code | `server/line.ts`, one interface: the world fills it in 1a, the addon in 1b | BUILD 3.2 guard 3 |
| 13 | A server's own asks | Down in call 1 beside hand-ins; answers up as a new kind 9 | `links.1`: the main thread has no socket of its own |
| 14 | Who numbers own asks | JavaScript, with the client's session and stream code over a line transport | One writer's code (`stream-numbers.1`), client/DESIGN.md's |
| 15 | Which of a run's writes are hand-ins | Those to a slot of the run's own group; the rest are own asks in its stream | `stream-numbers.12`, `.15` |
| 16 | Order in a turn | Leadership, notices, answers, new runs; the drain; one hand-in | Handlers read what listeners were told (`row-store.3`) |
| 17 | TEST-01 | Measured on the solo and the three-server world; the owner picks which judges (7.3 item 1) | REQUIREMENTS and P2 read it two ways |
| 18 | Walls | `server/` imports `client/` and `data`, never `world/`; `client/` never imports `server/` | A browser loads `client/` alone (BUILD 2.1) |

---

## 1. Where it sits

**In 1a** one Node process runs a seed: WASM holds the executive, the fake network, a Node per simulated server, its groups and Raft; TypeScript holds each server's main thread and each client; nothing touches a real clock, socket or disk. **In 1b** each server is the app's own Node process (LAYERS 0.4): `server/` on the main thread, Node on the kernel worker through the addon. Only the object behind `Line` differs.

| Path | Holds |
|---|---|
| `crates/kernel/src/node.rs`, `route.rs`, `relay.rs`, `line.rs` | Node, `no_std`. The kernel's crate, so DESIGN 2.2's module table lists them (S0.2) |
| `crates/sim/src/exec.rs` | gains `Exec::step` and outside steps |
| `crates/sim/src/full.rs`, `full_drive.rs`, `full_monitor.rs` | the full-stack world: Nodes, the Raft drive, frames on the fake network, Rust monitors |
| `crates/wasm/src/full.rs` | the world's exports: reset, step, each line call by server, client sends, monitor feeds |
| `server/line.ts`, `main.ts`, `items.ts`, `backing.ts`, `run.ts`, `open.ts` | the line, the turn, item codecs, the backing, runs, the role and the open |
| `world/` | test code, never shipped: the runner, `Line` over WASM, client sockets, scenarios, monitors |

**Walls, as tests.**
1. `server/` and `client/` never import `world/`; `client/` never imports `server/` (gate 14).
2. Only `server/line.ts` names the line; only `server/backing.ts` imports `data` (BUILD 2.1's seam files; gate 14).
3. Only the clock-and-random file reads `Date.now`, `performance.now` or `Math.random` (TEST-02's lint, spec/RECORDER.md's).
4. Only three product sites ask whether a world is on: that file, `Line`'s install, and the open's binding check (`world.1`).
5. `kernel::node` keeps the kernel's walls: no I/O, no `unsafe`, no `raft` dependency in 1a (DESIGN 1.2).
6. Only the files in `DRIVES_THE_KERNEL` drive the kernel from `sim` *(checked: crates/sim/tests/rules.rs:435)*; `full.rs` and `full_drive.rs` join at S4.
7. New WASM exports keep that crate's rule: `unsafe` only where an export or the import is named, with its reason *(checked: crates/wasm/README.md)*, the boundary CLAUDE.md allows.

---

## 2. How it works

### 2.1 One seed, both halves

The executive's tick has seven phases *(checked: crates/sim/README.md, "One tick")*. The full-stack world adds an eighth: each server woken this tick gets one turn. JavaScript steps are **outside steps**: a server's turn, a message handed to a client, a client's tick.

```rust
// crates/sim/src/exec.rs
pub enum Outside { Turn { server: u32 }, Deliver { client: u32 }, ClientTick { client: u32 }, End }
pub fn step(&mut self) -> Outside;                        // Rust steps until an outside one; keeps its place in the tick
pub fn run(&mut self) { while self.step() != Outside::End {} }  // a world with no outside steps: today's loop
```

```ts
// world/run.ts (test code)
for (let ev = wasm.step(); ev.kind !== END; ev = wasm.step()) {
  const p = procs[ev.endpoint]                  // its Runtime, its runs, its client state
  setCurrent(p)                                 // fero.now(), fero.id() and the line read it
  if (ev.kind === TURN) p.server.turn(); else p.client.step(ev)   // the client's half is client/DESIGN.md's
  if (p.started()) await nextMacrotask()        // every microtask of this step runs now
  p.finish()                                    // a server hands in once; a client sends its frames
  setCurrent(null)
}
```

- **A world with no outside step** never returns one, so P2's and the leader-path world's bytes must not move (gates 5, 6).
- **One instance, reset in place**, as P2 found: a new instance per world sat on the 5 ms line at p99, a reset in place at 0.25 ms *(measured, provisional: P2)*.
- **A crash** falls in phase 1, between steps, so no JavaScript step is half done; the runner drops the process object. A restart is a new life: a new life seed, a new session (`client-sessions.2`), the role run again. Raft's memory disk survives; Node and its rows are made again from the committed entries (the page's E12).
- **1,000 seeds** run as `node world/run.ts --config <c> --seeds <a>..<b> --shard <i>/<n>`, on several cores (V5-32), one line a seed with its trace hash.

### 2.2 Time and ids

- **World time** is `START + tick × TICK_MS` (`TICK_MS = 1`, a dial; `START` fixed per configuration). Node's writer time is the same number, given at each `Seal { clock }` *(checked: DESIGN 2.4)*.
- **`fero.now()`, `fero.id()`** give world time and draws from the life seed under a world (`world.2`); **`ctx.now()`, `ctx.id()`** the same, with ids seeded by the life seed and the call's stream and number (`world.5`).
- **The clock and the random source are one file** (TEST-02's lint), in `client/` since both trees read it. spec/RECORDER.md owns the lint, client/DESIGN.md the file, this page the two ids' sites in it.
- **An unbound name** under a world is refused `unbound` (SHAPES 11.7, 127) before any frame leaves (`world.1`). The world binds the scenario's resources and the system resources.

### 2.3 Where the leader-path world stops

The leader-path world tests **one group's leader step** against the plain model, with Rust clients and a Rust stand-in main thread (the page's E13); it stops at `trait Path`. The full-stack world starts at **the process**: Node over both groups, TypeScript main threads and clients, `data`. They share the executive, the fake network, the plain model and monitor functions (5.2); the Raft drive is open (7.2).

### 2.4 A server in slice 1: founding and the slot table

**Founding, as slice 1 builds it.** A resource's layout is fixed at its open: groups 0 and 1, split at slot 2,048; every server of the world votes (in 1b, the three its config names), or the one server with `listen: false` (`open.8`). The slot is FNV-1a 64 of the partition, low 12 bits (SHAPES 2), as the kernel already masks it *(checked: DESIGN pick 18)*. Every server opens the scenario's resources with the same options, so all three make the same layout with no message *(reasoned)*.

**What a client learns.** The answer to a resource check (SHAPES 7.5 `ANSWER` field 12, open under question 26) carries the layout as slot runs and each group's leader as this server knows it (E8). That meets `open.2`'s client half with no home-log record; a later leader comes from `moved` (`route-smart.1`).

**System resources.** `#sessions` and `#groups` open through the same code and layout as any resource, when a server first needs them (`system-resources.1`). Slice 1 heals nothing, so "healed like any other" holds trivially.

**Each group** is a `kernel::Group` with `GroupOpts { slots: 4096 }`. A resource's two groups share one `Chunks` (DESIGN pick 12 plans it for 1b; Node does it from 1a), so a server keeps one store fed by every group (`whole-hold.1`). `slot-table.1` is the kernel's: a group answers `moved` for a slot it does not hold open. Today every slot is open in every group *(checked: DESIGN 4.3)*, so `GroupOpts` must name the slots a group holds (an ask of DESIGN, S0.2).

**Named refusals.** What BUILD 3.4 leaves out of L1 (healing, learners, growth, the slot move and the rest) has no call or option in slice 1 *(reasoned)*. What can be asked for and is left out: `copies` or `standbys` unlike the world's, and a `data` seed at a server's open (no slice-1 rule applies a seed once); their code is the owner's (7.3 item 2).

### 2.5 Node: routing, relays, refusals, the wake

```rust
// kernel/src/node.rs: a sketch; DESIGN reviews the types
pub enum NodeIn<'a> {
    Frame { link: u32, member: bool, bytes: &'a [u8] }, // ASK or ANSWER
    Raft { res: u32, group: u16, fact: Fact<'a> },        // 1a: from the world's RawNode, mapped to Group inputs
    Tick { now: u64 },                                    // relay deadlines; the seal's clock
    Line(LineCall<'a>),                                   // calls 1, 2, 6, 7, 8
}
```

**An ask**, from a client link, a member link or the line:
1. Decode the head; find the slot, then the group.
2. **This copy leads**: `Group::step(Asks)`. Answers leave as `ANSWER` frames, or as kind 9 items for own asks; a refusal leaves as an answer too (`slot-table.3`).
3. **Another leads, and the copy came from a client or the line**: forward it once on the member link (`client-sessions.14`), with a new link ask number and the time left less the time held (SHAPES 7.5 fields 1, 9); keep a relay entry.
4. **Its answer** goes back to the origin. A `moved` keeps its `where` (`route-forward.2`'s second branch; a fixed table has no home records).
5. **No answer by the deadline**: `unknown` (`route-forward.3`).
6. **No leader known, or a copy from a member link this copy does not lead**: refuse at once, `no-leader` or `moved` naming the leader it knows (`route-forward.1`). A link knows its kind (SHAPES 7.2), so a relayed copy needs no field *(reasoned)*.

**Frames** carry Node's protocol version (`cluster-version.1`). The build has one format, so nothing else is ever written (`cluster-version.4`).

**Calls for the take.** `CallUp` carries a reply token and a term, not the ask *(checked: crates/kernel/src/effect.rs:97)*. Node keeps each judged call's `ASK` bytes by token for the take's kind 2 item, as `KernelPath` keeps its map *(checked: DESIGN 2.9)*.

**The wake** (`main-wake.1`, the kernel's half): Node sets `wake` when it holds an item and the main thread has taken since the last wake. The world makes it one turn in the same tick, so at most one a tick; SHAPES 10.7's coalescing dial (200 µs) is under a tick, so 1a leaves it off *(reasoned)*.

**`SUB` and `DELTA`** go to the client page's `flow`; Node routes them by resource.

### 2.6 The line

```ts
// server/line.ts: the one checked file (SHAPES 10.1, as edited at stage 0)
export interface Line {
  handIn(buf: Uint8Array, len: number): number                      // 1: hand-ins and own asks
  take(buf: Uint8Array): number                                     // 2: bytes of items; 0 when nothing is new
  drainTape(buf: Uint8Array): number                                // 5: spec/RECORDER.md's
  read(res: number, q: ReadQuery, buf: Uint8Array): number          // 6: keys, row numbers, or a pass from a cursor
  listen(res: number, on: boolean, fields: FieldList | null): void  // 7
  open(name: string, opts: Uint8Array): number; close(res: number): void  // 8; "opened" comes up as kind 10
}
export function installLine(l: Line): void                          // the world in 1a; the addon in 1b
```

| # | Call | In 1a | Why |
|---|---|---|---|
| 1 | hand in | yes | runs' writes and ends; own asks (E2 to E4) |
| 2 | take | yes | notices, calls, leadership, answers, opened (E1, E5) |
| 3 | open or close a subscription | no | every server holds every group it serves in slice 1 (NOTES 51); a served view's `SUB` is slice 5 |
| 4 | read health | no | slice 1's least health (SHAPES question 25) comes with 1b's threads *(reasoned)* |
| 5 | drain the recorder | yes | 1a ends with the recorder across the line (BUILD 3.4) |
| 6 | read rows | yes | every read on a server (`data-backing.1`) |
| 7 | listen | yes | `row-store.4`, `data-backing.3` |
| 8 | open or close a resource | yes, new | a server must tell Node what it serves; the list has no call for it (E5) |

**How the world stands in for the addon.** In 1a `world/` installs a `Line` that calls the WASM exports for the current process's server, copying to and from the caller's buffer; in 1b `server/line.ts` installs the addon's. Product code has no branch and no fake; the stand-in lives in test code, as BUILD 3.2 guard 3 allows *(checked: BUILD 3.2)*. Each call is a kernel input, so the recorder records it (`input-recorder.6`).

### 2.7 The main thread's turn

```ts
// server/main.ts
turn(): void { this.takeAll() }                        // only from a wake: the world's turn, the addon's wake in 1b
takeAll(): void {
  for (let n = line.take(buf); n > 0; n = line.take(buf))   // stop at the first take that finds nothing
    for (const it of items(buf, n)) switch (it.kind) {
      case LEADERSHIP: this.leadership(it); break      // a loss ends that group's runs
      case NOTICES:    this.backing.tell(it); break    // only while something listens (2.8)
      case ANSWERS:    this.answers(it); break         // kind 9: own asks, runs' writes
      case CALL:       this.runs.start(it); break      // 2.9
      case OPENED:     this.opened(it); break          // kind 10 (open.2)
    }
}
finish(): void {
  if (this.out.len > 0) line.handIn(this.out.buf, this.out.len)    // one crossing a turn
  if (rule('main-wake.1', () => false, true)) this.takeAll()       // off: a poll after the hand-in
}
```

- **Item order** in a take: leadership, notices (by resource and group), answers, calls, opened *(a pick: listeners hear of a change before a handler reads it, and awaited answers land before new runs start)*.
- **Faults**: each listener callback and view runs inside a boundary; what app code throws goes to the fault printer (in `client/`, shared) as one stderr line per bug, never up into the turn (`fault.1`). A handler's throw is no fault: it answers `threw`.
- **A plain write** never crosses: the main thread hears of it as a notice (SHAPES 10); `turn` counts it.

### 2.8 The seam to `data`'s backing

`server/backing.ts` is fero's side of `data` 5's backing; the interface's final shape is `data`'s. What fero hands `data`, and when:

| When | fero | Rule |
|---|---|---|
| The open resolves | mounts the backing on this server's Runtime; `data` keys rows by row number inside | `data-backing.2` |
| `data` reads a row | call 6 by key or row number: a frozen value made from the bytes, as of the last take | `row-store.3`, `data-backing.6` |
| A listener's first picture | call 6's pass, from a cursor, page by page (E6) | `row-store.3` |
| A first listener comes, the last leaves, the fields change | call 7 in the same turn; the kernel switches at the next take | `data-backing.3`, `row-store.4`; NOTES 42 |
| A take brings notices, something listens | one `data` commit per resource per take; a notice's bytes live until the turn ends | `data-backing.4`; SHAPES 10.6 |
| A take brings notices, nothing listens | nothing per row | `row-store.4` |

- **One Runtime per server process.** `data` has a module-level default Runtime *(checked: `data` branch `data-5`, api/index.ts:60)*; three servers share one heap in a world, so fero passes its own to every `data` call *(reasoned)*, as `mount(runtime, backing)` already allows *(checked: seam/index.ts:764 there)*.
- **A server app's `connect()`** listens to the local source with no `SUB` (`hold.1`'s server half): first from reads, then one call per take that changed it. Its commit object is client/DESIGN.md's.
- **User code sees the text key**, never a row number (`data-backing.5`, ROWSTORE part 7); `text key` checks it.
- **Flag bit 2, the bytes before**, is not built *(checked: DESIGN 2.4, `Take`)*, so a server listener has no `prev` (7.2).

### 2.9 The method, whole

A method is an awaited handler, not a transaction (V5-43 item 3; NOTES E). The client's half is client/DESIGN.md's (`methods.1`). The server's:

1. **Up.** The leader takes a call and makes its take record (`stream-numbers.5`); at the next take the kernel hands up `CallUp` (D1) and Node adds the `ASK` bytes: kind 2.
2. **Start.** `handler(arg, ctx)`, `ctx.at` the lens of the call's path, `ctx.data` this server's root lens (`methods.2`); the run gets its own stream (`stream-numbers.15`) and id source (`world.5`).
3. **Writes.** A write through `ctx` to a slot of the run's own group joins its next hand-in (SHAPES 10.2), an ordinary write with only its author's guard (`writer-judging.9`, the kernel's). Any other write or call is an own ask in the run's stream (`stream-numbers.12`).
4. **Yield.** At each `await` the run's writes so far go down in the turn's one hand-in, outcome 0, each with its number in the run; each answer comes up as kind 9 (E1, E2), so `await ctx.at.set(v)` gets that write's result.
5. **End.** On return the run waits for every own ask it made to be answered, then its end goes down, outcome 1 with the value (`writer-judging.10`, this page's site); the kernel answers the caller once the run's hand-ins commit (its site, `calls.rs`).
6. **Throw.** Outcome 2, `threw`, the message, and the writes since the last yield; earlier ones stay (`methods.10`). A `FeroError` from a write inside reaches the caller as itself.
7. **Loss.** On a kind 3 loss for its group, the run's waiting writes reject `unknown` and nothing more goes down; the kernel drops a late hand-in (`stream-numbers.13`) and answers the caller (`writer-judging.3`, `.11`).
8. **A root call** (`methods.1`'s root action) has no group: Node hands it up with no take record; all its writes are own asks; its end carries no group, and Node answers it on that end (E3).

| Stage D step (DESIGN 6) | Kernel gives | Kernel takes | JavaScript here |
|---|---|---|---|
| D1 `calls.rs` | `CallUp` at a take; the call's answer after its end and writes commit | the end, outcome 1 or 2 | start, end, throw |
| D2 `hand.rs`, `wire::hand` | an answer per handed-in write, as the model already gives *(checked: lead_path.rs:1524)*; its item is E1 | SHAPES 10.2's bytes | the hand-in encoder; kind 9 |
| D3 `run_stream.rs` | `retry` for a writer's later ask while its run is live (`stream-numbers.16`) | nothing new | none: the writer resends (`route-smart.2`) |

**What waits on card 0009's call 1**: nothing in JavaScript. Whether a second copy of a live call waits in a table or is answered from the take record is inside D1; the call comes up once, at its take, either way *(reasoned)*.

### 2.10 Open, destroy, spawn

- **The role** (`open.1`): a server marker (`server: true`, `listen`, `dir`, a `data` seed, `methods` or another code key) opens a server; a bare name a client; per resource.
- **A server's open** (`open.2`) makes call 8, then resolves on kind 10, which Node sends once both groups are held and their committed entries applied: at once in a fresh world, after its persisted entries on a restart.
- **`destroy()`** (`open.6`): the handle's links end, its writes in flight answer `destroyed`. The last handle of a resource on a server starts its clean stop: Node transfers each group it leads (`raft-leader-transfer.1`, `.2`), then closes its copies (call 8). A clean leave that removes the member is slice 2's.
- **`fero.spawn`** (`spawn.1`) is 1b's, for the example's roles; 1a runs roles as steps.

---

## 3. Bytes

**Read and written.** SHAPES 2 (the slot's hash; the resource id), 7.1 and 7.2 (every frame in and out, the version written), 7.5 (the `ASK` head to route, fields 1 and 9 rewritten to forward; answers), 10.1 to 10.3, 10.6 and 10.7 (items, notices, hand-ins, own asks). Section 8: none (E7).

**Draft edits, stage 0 (S0.1).** They are made before any code, as DESIGN's stage 0 edited SHAPES, keeping its form and state marks.
- **E1, 10.3 kind 9 "answers"**: per answer, the link and ask number of an own ask, or the call's link and ask number and the write's number in the run; then an `ANSWER` body (7.5). Without it a handler cannot await its own write.
- **E2, 10.2**: each change carries its number in the run, a `varint` from 1.
- **E3, 10.2**: a root call's end carries group "none", 18 zero bytes, and Node answers it at once.
- **E4, 10.1 call 1 and 10.2**: call 1's buffer holds two item kinds, a hand-in (10.2's table) and an own ask (a local link number, then an `ASK` body).
- **E5, 10.1 call 8 "open or close a resource"**, and 10.3 kind 10 "opened": the resource number, its id, its layout as slot runs, its row count. The options it carries follow API's open options.
- **E6, 10.1 call 6**: by row number it gives the version and bytes beside the key; and a pass, "every row from a cursor", which fills the buffer and gives the cursor to go on.
- **E7, section 8**: the settings, slot table and group record rows move from slice 1 to slice 2, with founding from the store; slice 1's home log holds no system record. 7.3 item 3 gives the other way's cost.
- **E8, 7.5 `ANSWER` field 12**: the resource check's answer adds the layout as slot runs and each group's leader hint.

**Open questions.** Question 26 (the resource check and the method table): Node answers the check on a resource's first `ASK` on a link, with the method table from call 8. It closes with the client model's run of two resources on one link (slices.json); if that moves the check, only Node's answer site and call 8's payload move. No other question is closed or needed here.

---

## 4. Rules

### 4.1 The marker in TypeScript

P6's form, three overloads *(checked: probes/p6/rule.ts)*:

```ts
rule('open.6', () => { answerDestroyed(inFlight) })                     // block: off skips it
if (!rule('world.1', () => bound(name), true)) throw unbound(name)      // guard: off lets all through
const s = rule('stream-numbers.15', () => runs.newStream(), life.stream) // value: off gives the plain one
```

The file moves from `probes/p6/` into `client/`, since both trees read it; P6 says it moves at slice 1 *(checked: probes/p6/rule.ts, header)*. `RULE_OFF` switches one id, as P6's `rule-env.ts` does. An id with sites in both languages (`main-wake.1`, `writer-judging.10`) is switched in both by the plant runner, through a `rule_off` export and `switchOff`. `tools/rule-scan.mjs` already reads `.ts` *(checked: tools/rule-scan.mjs:88)*.

### 4.2 Ids held, with a switch

| Id | Site | Off form | Plant |
|---|---|---|---|
| `route-forward.1` | `relay.rs`: no leader, or a relayed copy | guard: the copy is dropped, not refused | N1 |
| `route-forward.2` | `relay.rs`: a `moved` passed back | value: `where` cleared | N2 |
| `route-forward.3` | `relay.rs`: a deadline | value: `retry`, not `unknown` | N3 (the page's s17) |
| `client-sessions.14` | `route.rs`: a forward | guard: a relayed copy is forwarded again | N4 |
| `slot-table.3` | `route.rs`: a leader's refusal | block: not sent | N5 |
| `cluster-version.1` | `node.rs`: frame egress | value: version 0 | N6 |
| `main-wake.1` | `node.rs`: the wake flag; `server/main.ts`: `finish` | Rust: a wake with no take since; TypeScript: a take after the hand-in, with no wake | N7 |
| `methods.2` | `server/run.ts`: `ctx` | value: `ctx.at` is the root lens | J1 |
| `methods.10` | `server/run.ts`: a throw | value: the writes since the last yield dropped | J2 |
| `writer-judging.10` (this page's site) | `server/run.ts`: the end | guard: the end goes before the run's own asks are answered | J3 |
| `stream-numbers.15` | `server/run.ts`: a run's stream | value: the server life's own stream | J4 (the page's s13) |
| `open.1` | `server/open.ts`: the role | value: client, whatever the options | J5 |
| `open.2` | `server/open.ts`: the open's promise | value: resolves at call 8's return | J6 |
| `open.6` | `server/open.ts`: `destroy()` | block: writes in flight left waiting | J7 |
| `open.8` | `server/open.ts`: the solo layout | value: the world's three voters | J8 |
| `fault.1` | `server/main.ts`: the listener boundary | value: the callback with no boundary | J9 |
| `world.1` | `server/open.ts` (the client's open is client/DESIGN.md's) | guard: an unbound name opens as live | J10 |
| `world.2` | the clock-and-random file | value: the wall clock and `Math.random` | J11 |
| `world.5` | `server/run.ts`: `ctx.now()`, `ctx.id()` | value: the same | J12 |

18 switchable ids, plus a third site of the kernel's `writer-judging.10` *(counted)*. T4's 85 % (BUILD 2.5) asks 16 of the 18 caught *(arithmetic: 15.3, rounded up)*.

### 4.3 Ids held without a switch

- `system-resources.1`: one open path for system and user resources (2.4).
- `cluster-version.4`: one format in the build; the version record is slice 2's (SHAPES 8).
- `whole-hold.1`, the server half: one `Chunks` a resource, fed by both groups (2.4).
- `hold.1`, the server half: every server holds every group in slice 1 (NOTES 51), so `connect()` only listens (2.8). The half that takes a group the server lacks comes with a fourth machine, in slice 2.
- `spawn.1`: 1b, at `server/spawn.ts`; its off form and plant are named on 1b's page.

### 4.4 Ids leaned on, by owner

- **DESIGN**: `slot-table.1`, `.2`; `writer-judging.2`, `.3`, `.9`, `.10` (its sites), `.11`; `stream-numbers.5`, `.8`, `.12`, `.13`, `.16`; `row-store.3`, `.4`; `raft-leader-transfer.1`, `.2`; `fold-all.1`.
- **`data` 5**: `data-backing.1` to `.6`.
- **client/DESIGN.md**: `methods.1`, `route-smart.1`, `.2`, `client-sessions.1`, `.2`, `.5`, `.7`, `.9`, `stream-numbers.1`, `.2`, `.14`, `presence-rows.1`, `connect.1` to `.3`, `.5`, `link-ends.4`, `links.1`, `error-shape.1`, `write-surface.1`; the client halves of `fault.1`, `world.1`, `whole-hold.1` and `hold.1`.
- **spec/RECORDER.md**: `input-recorder.1`, `.2`, `.3`, `.5`, `.6`.
- **server/derive/DESIGN.md**: `derive-loop.1` to `.9`, `joined-slots.1`, `.2`, `srchi-marks.6`, `.9` to `.12`, `.14`.

---

## 5. Tests

### 5.1 Configurations

| Config | What it runs |
|---|---|
| `base` | three servers; `orders`, `totals`, `#sessions`, `#groups`; two clients; the deriver; writes, a whole-resource link with a running total, a method |
| `leader`, `part`, `twice` | `base` with a leader killed; a partition; a retry that lands twice (a resend after `unknown`). BUILD 3.4's three *(checked: BUILD 3.4, "Gating models")* |
| `calls` | `base` with TEST-09's cases: a copy dying between ask and answer, two copies racing, a retry landing twice; nested calls; a root call |
| `solo` | one server, `listen: false`, app code on the same process: TEST-01's world |

### 5.2 Monitors

| Monitor | Where; when | It checks | Whose |
|---|---|---|---|
| F-02 | `sim` at each apply; `world/` at the seed's end | each attempt applies at most once; each acknowledged one applies; a refused one never commits later | here; client page's attempts |
| F-04 | `world/`; each callback and read | every reader's history is a prefix of the committed log | here, on the client page's histories |
| TEST-13 | `world/`, then Porcupine; the seed's end | per-partition histories are linearizable | here (Go is in CI for P1, BUILD 2.5 T1) |
| `total` | `world/`; each callback of a whole-resource link, each server listener call | the running total equals the oracle's sum over both groups at that cut | here |
| `deriver` | `world/`; the seed's end | the output equals a fold of the input | server/derive/DESIGN.md |
| `text key` | `world/`; each server app output | two servers' outputs byte-equal; unordered ones as sets | here (slices.json; ROWSTORE 7) |
| `frames` | `sim`; each frame | decodes; carries its sender's version; crosses at most one member hop | here |
| `turn` | `world/` with Node's counters; each turn | woken only after a take; no take without a wake; the last take empty; at most one hand-in | here |
| `open` | `world/`; each open | resolves after both groups are held and applied; role per resource | here |
| `world` | `sim`; each frame | nothing names an unbound resource | here |
| `raft`, `rows`, `positions` | `sim`, the page's, reused | as on the page | the page; DESIGN |
| `judge`, `answers`, `calls`, `streams`, `order` | `sim`, the plain model fed the same asks | as on the page; `calls` also reads the runs' log from `world/` | the page; reuse is open (7.2) |
| `finish` | both; the seed's end | every ask answered, every run ended, every promise settled, every copy at the same last index | here |

### 5.3 Event tables

One input a row, and the effects wanted. Node's, native, in `kernel/tests/node.rs`: **N-route** (slot ranges; led here or not; leader known or not; from a client, a member or the line), **N-relay** (a forward, its answer, `moved` with `where`, a late answer, a deadline, a relayed copy again), **N-refuse**, **N-wake**. TypeScript's, in `server/test/`, on hand-made items (a test stub, BUILD 3.2): **J-turn** (2.7's order, one hand-in, a throwing listener), **J-run** (`ctx`, both kinds of write, a yield, an end, a throw, a loss, a root call), **J-open** (each marker, solo, kind 10, `destroy()` mid-write).

### 5.4 Plants, fixed now

| Plant | Id | Config; scripted case | First catch |
|---|---|---|---|
| N1 | `route-forward.1` | `leader` | N-route; `finish` |
| N2 | `route-forward.2` | `leader`; a transfer mid-write | N-relay |
| N3 | `route-forward.3` | `calls`; the leader dies after a forward | `calls` |
| N4 | `client-sessions.14` | `part` | N-relay; `frames` |
| N5 | `slot-table.3` | `base`; a guard that fails | N-refuse; `finish` |
| N6 | `cluster-version.1` | `base` | `frames` |
| N7 | `main-wake.1` | `base` | `turn` |
| J1 | `methods.2` | `calls`; a path method | J-run; `calls` |
| J2 | `methods.10` | `calls`; a handler writes, then throws | J-run; `calls` |
| J3 | `writer-judging.10` (here) | `calls`; a handler writes to `totals` | `calls` |
| J4 | `stream-numbers.15` | `calls`; nested calls | `finish`; `order` |
| J5 | `open.1` | `base` | J-open |
| J6 | `open.2` | `leader`; a read right after a restart's open | J-open; `open` |
| J7 | `open.6` | `base`; `destroy()` mid-write | J-open; `finish` |
| J8 | `open.8` | `solo` | J-open; `finish` |
| J9 | `fault.1` | `base`; a listener that throws once | J-turn; `turn` |
| J10 | `world.1` | `base`; an open of an unbound name | `world` |
| J11 | `world.2` | `base`; a write of `fero.now()` and `fero.id()` | TEST-02 |
| J12 | `world.5` | `calls`; a handler writes `ctx.now()` and `ctx.id()` | TEST-02 |

A catch counts only on a seed that is green with no plant, as on the page *(checked: the page, "Every plant that applies is caught")*.

### 5.5 Pins

**Counted**, with the bars slices.json fixes *(checked: slices.json, slice 1 pins)*, read by `turn` over every seed: a plain write makes no crossing and runs no JavaScript; at most one wake a step, and after it the main thread stops at the first take that finds nothing; while nothing listens, a notice holds only its flags, row and version. With bars derived from BUILD 2.2 and SHAPES 10.7 *(reasoned)*: at most one hand-in a turn; no `SUB` from a server's own `connect()` in slice 1.

**Timed.** TEST-01's two numbers, as V5-31 reads them: a fresh world plus a scenario at p99 of warm worlds, at most 5 ms; 200 seeds in at most 1 s; the largest world and a process's first are recorded, not judged. Both run on `solo` and on `base` until the owner picks (7.3 item 1), with the drain's cost a step recorded beside them. P4's batch line and slice 1's other timed lines are 1b's, on the quiet machine. This page adds no bar.

### 5.6 Gates

DESIGN 5.4's twelve, and:

13. `node tools/line-check.mjs` ends `ok line-check`: `server/line.ts`'s calls are SHAPES 10.1's list, as edited; a new call fails until a layer page names it (SHAPES 10.1).
14. `node tools/walls.mjs` ends `ok walls`: walls 1 to 4 of section 1.
15. A strict type check of `server/` and `world/`; the tool is S1's pick, with client/DESIGN.md (P6 ran none, *checked: probes/p6/README.md*).
16. From S4: `node world/run.ts --config base --seeds 1..200` ends `ok world`, and a second run gives the same trace hashes (TEST-02). Inside the 30-second loop if it fits; if not, S4 says what moves out, as gate 8 does.
17. From S4, gate 10 reaches `world/`: `RULE_OFF=<id> node world/run.ts --plant <config>` turns red at the plant's first catch.

---

## 6. Order of work

| Step | Commit | Green | Size *(a guess)* | Waits on |
|---|---|---|---|---|
| S0.1 | SHAPES draft edits E1 to E7 | `ledger-gate` | text | nothing |
| S0.2 | DESIGN's asks: Node's modules in 2.2; `GroupOpts` names its open slots; a read by row number with version and bytes; an answer per handed-in write in D2; `slot-table.2`'s site named. STATUS lines for 7.2 | nothing yet | text | nothing |
| S1 | `server/`, `world/`, the shared marker; `Line`; gates 13 to 15 | gates 13 to 15; `rule-scan` reads TypeScript markers | 300 | nothing: starts now |
| S2 | `Exec::step`, outside steps | gates 5, 6 unchanged; a toy world with an outside step | 250 | nothing: starts now |
| S3 | `kernel::node`: layout, routing, relays, refusals, version, wake, calls 2, 6, 7, 8; N1 to N7 | N-route, N-relay, N-refuse, N-wake; N1 to N7 bite there | 1,100 | B8's door (built); S0.2 |
| S4 | the full-stack world, writes only: `full*.rs`, the WASM exports, the runner, `Line` over WASM, time and ids, `solo` | 200 `base` and 200 `solo` seeds green on `frames`, `raft`, `rows`, `world`, `finish`; TEST-02; gates 16, 17 | 1,500 | S2, S3; client/DESIGN.md's codec, for a scripted writer |
| S5 | the turn and the open: `main.ts`, `items.ts`, `open.ts`, the fault boundary; J5 to J11 | J-turn, J-open; `turn`, `open`; the counted pins | 700 | S4 |
| S6 | the backing: `backing.ts`, calls 6 and 7, a server's `connect()` | `text key`; `total` on a server listener; `rows` read through `data` | 600 | `data` 5's pre-release with `data-backing.1` to `.3`, `.5`, `.6` |
| S7 | the method: `run.ts`, hand-ins, kind 9, own asks, run streams, ends; J1 to J4, J12 | J-run; `calls`, `streams`, `order`, `answers` on `calls`; TEST-09's cases | 900 | kernel D1, D2 (D3 for `order`); card 0009's call 1 before D1; client/DESIGN.md's session code |
| S8 | 1,000 seeds a configuration with the client's link and the deriver; F-02, F-04, TEST-13, `total`, `deriver`; all plants; TEST-01 both ways | all green; 16 of 18 plants caught at least; TEST-01 recorded | 700 | the client's link, the deriver, spec/RECORDER.md's trace |

In all about 6,000 lines *(a guess: 1,100 Rust in `kernel`, 1,750 in `sim` and `wasm`, 3,150 TypeScript with tests)*. S1 to S3 can start now; S4 and S5 need only the client's codec from another page; S6 waits on `data` 5, S7 on stage D, S8 on the sibling pages' code. 1b adds `spawn.1`, the addon's `Line`, and the clean stop on real threads.

---

## 7. Risks, open points and owner points

### 7.1 Risks

1. **The drain costs too much**: a few microseconds a step *(a guess)*, hundreds of steps a seed. If TEST-01 misses, the drain is skipped where every run waits on a fero promise; S4 measures it.
2. **App code awaits something not fero's**, such as its own timer: the continuation runs in a step Node's loop picks, and the seed stops replaying. `finish` and TEST-02 see it.
3. **A promise crosses processes** in scenario code and runs under the wrong current process; the line's process check fails the seed.
4. **The resumable executive moves P2's or the page's bytes**: gates 5 and 6 catch it.
5. **Two pages share `client/`** (the marker, the clock, the fault printer, the session code). Gate 14 and the J tables run on a change to either tree.

### 7.2 Open points

- **The Raft drive**: share `lead.rs`'s or copy it into `full_drive.rs`. Closes at S4 with DESIGN's builder, since `lead.rs` is theirs.
- **The plain model in the full-stack world**, fed the asks Node hands each group. Closes at S4; if too dear, `judge` stays in the leader-path world.
- **The names of the shared files in `client/`** (marker, clock, fault printer): agreed with client/DESIGN.md at S1.
- **A client-role resource in a server process**: over the line (calls 1, 3) or its own socket; `links.1` decides. Off slice 1's path. Closes with client/DESIGN.md at S5.
- **A run stream and `#sessions`**: `client-sessions.5` applies an attempt while "its session" lives, and a run's stream is not a session. Which lease covers a run's asks is client/DESIGN.md's and DESIGN's, and may need a field. Closes before S7.
- **Flag bit 2**: whether a server listener needs `prev` in slice 1. `data`'s and DESIGN's; closes at S6.
- **A server's open outside a world** throws in 1a, until 1b's addon fills `Line`. Closes at 1b.
- **Who draws the 1a dashboard** from the seed lines: `world/` or spec/RECORDER.md's viewer. Closes at S8.
- **How a client learns the layout.** client/DESIGN.md 2.2 subscribes to the home group's records (selector kind 9) and asks this page for their bytes; this page logs none (E7) and answers the resource check with them (E8). The two pages agree before S0.1; if the client's form stays, 7.3 item 3's (B) applies.

### 7.3 Owner points (V5-40)

1. **Which world TEST-01 is read on.** REQUIREMENTS says "a socketless solo node with the whole stack in one process"; P2 and V5-31 read it on three servers and two groups *(checked: REQUIREMENTS TEST-01; P2)*. (A) Solo, as written: cheaper; the three-server number recorded. (B) Three servers, as P2 measured: more JavaScript a seed, so it may miss 1 s *(a guess)*. (C) Both judged: the strictest; a miss on either is a card. Until the owner picks, both are measured.
2. **The codes for what slice 1 leaves out at a server's open**: `copies` or `standbys` unlike the world's, and a `data` seed. Users read these codes. (A) Refuse `config` (SHAPES 11.7, 120), naming the key, with a hint that names the slice that adds it: no new code. (B) Apply a seed with a first-leadership batch: about 200 lines *(a guess)*, and a rule the ledger does not hold, so a card for its id and budget. (C) Another code from 11.7 the owner names.
3. **Whether slice 1 logs the home records** (E7). (A) As this page: none until slice 2; clients learn the layout and leaders from the resource check (E8). (B) As SHAPES 8 drafts it and client/DESIGN.md reads it: settings, slot table and group records at founding. Question 13's bytes are then needed in slice 1, not slice 3; about 300 lines *(a guess)*; and leader hints stay fresh only with `meta-directory.1`, a slice-2 rule, so moving it is the owner's. BUILD 3.2's "final shapes from the first write" leans to (B); the ledger's slicing to (A).

---

## Sources

BUILD, LAYERS, API, REQUIREMENTS (the `design` branch); SHAPES; ROWSTORE; NOTES 40 to 56 and E; slices.json; the ledger; cards 0007, 0009; V5-31, V5-32, V5-42 to V5-44; DESIGN; crates/kernel/src; crates/sim; crates/wasm; P2; P6; tools/rule-scan.mjs; the page; models/founding; client/DESIGN.md 2.2; `data`'s branch `data-5`.

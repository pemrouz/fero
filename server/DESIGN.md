# The server in slice 1a: its design, before its code

## Before you read

**What it designs.** Slice 1a's server (BUILD 3.4): (1) **the full-stack world**: one seed running the Rust half (executive, network, Raft, the kernel) and the TypeScript half (main threads with `data`, clients), BUILD 2.1's "one simulator, built twice", with its runner and the one table of configurations; (2) **a slice-1 server**: two groups, three voters, a fixed slot table; (3) **Node**, above the groups: links, frames, routing, relays, the calls into `flow`, the `#sessions` leader's half; (4) **the main thread**: wake, take, backing, the method (V5-43 item 3); (5) **T4's tally** (4.4).

**Not here.** The judge, row store, apply, stage D: [the kernel's page](../crates/kernel/DESIGN.md), **DESIGN**. The client, sessions, `flow`, F-02, F-04, TEST-13, the total: [the client page](../client/DESIGN.md). The deriver: [the deriver page](derive/DESIGN.md). The tape, trace, replay, viewer, clock lint: [the recorder page](../spec/RECORDER.md). `data`'s side of the backing: its BACKING.md. Slice 1b.

**Marks.** *(counted)*, *(checked: file)*, *(measured: where)*, *(reasoned)*, *(a guess)*: every size or time is a guess. Line numbers as on 2026-12-07.

**Pages it cites.** BUILD, LAYERS, API, REQUIREMENTS: `docs/v5-space/` on the `design` branch. SHAPES, ROWSTORE, NOTES, the ledger, slices.json: [spec/](../spec/README.md). V5-n: [docs/DECISIONS.md](../docs/DECISIONS.md). **The model**: [models/leader-path/README.md](../models/leader-path/README.md). P2, P6: [probes/](../probes/README.md). **BACKING**: `git show origin/data-5:BACKING.md` in `data`.

**Words.** Seed, world, step: as in `crates/sim`; a **life** is a process from start to stop or crash. Group, slot, copy: as in DESIGN; a **layout** is a resource's groups, their slots and voters. **Node**: a server's kernel state above its groups. **`flow`**: the crate that moves committed bytes to subscribers. **Link**: one connection between two machines, for every resource they share. **The line**: the Rust-to-JavaScript boundary on a server, its interface **`Line`** (SHAPES 10.1): **take** brings items up, **hand-in** takes writes down, a **wake** starts a **turn**. **Run**: one execution of a method. **Own ask**: an ask a server process makes, down the line. **Lapse**: a session's lease ending, written in `#sessions`. A **plant** switches one rule id's marker off; a **half** is an id's sites in one language or on one page.

---

## 0. The picks, one line each

| # | Pick | Why |
|---|---|---|
| 1 | Two worlds: the leader-path world stays native; the full-stack world is new, WASM under Node | BUILD 2.5's T2, T3 |
| 2 | JavaScript drives a seed, through a resumable `Exec::step` | Rust cannot wait on a promise in a WASM call *(reasoned)* |
| 3 | A JavaScript step ends after one macrotask | Microtasks run first *(reasoned)* |
| 4 | Each process its own state and `data` Runtime; the runner sets the current one | One heap for all |
| 5 | Time: a fixed start + tick × 1 ms, moving only between steps | TEST-02 |
| 6 | Ids: a seed per life; a run's from it and the call's link and ask number | No two calls share one (2.2) |
| 7 | Routing is product code from 1a, in `kernel::node` | BUILD 2.1; 1a tests what 1b ships |
| 8 | In 1a the world drives `raft::RawNode` and hands Node its facts | DESIGN pick 1; a counted stand-in (7.1) |
| 9 | Founding fixed: group 0 slots 0 to 2,047, group 1 the rest; three voters, or one with `listen: false` | BUILD 3.4's L1 row |
| 10 | No system record logged in slice 1 (E7); the layout and leaders ride the open's check answer (E8) | Their rules are slice 2's *(checked: the ledger)* |
| 11 | A resource id is a fixed hash of project and name | No create yet |
| 12 | `server/line.ts`, one interface: the world fills it in 1a, the addon in 1b | BUILD 3.2 guard 3 |
| 13 | Own asks go down in call 1 beside hand-ins; answers come up as a new kind 9 | `links.1`: the main thread has no socket |
| 14 | Own asks use the client's session and stream code; a life registers and renews its session like a client | "Each process has one session" *(checked: API 7)* |
| 15 | A run's writes to its own group's slots are hand-ins; the rest own asks | `stream-numbers.12`, `.15` |
| 16 | A turn: leadership, notices, answers, log items, calls, opened; the drain; one hand-in | Handlers read what listeners were told (`row-store.3`) |
| 17 | TEST-01's world is `solo`, as REQUIREMENTS words it; `base`'s numbers recorded beside | P2 read three servers |
| 18 | `server/` imports `client/` and `data`, never `world/`; `client/` never imports `server/` | A browser loads `client/` alone |
| 19 | Node owns one `flow::Links` and calls it inside `Node::step`; `kernel` gains the edge to `flow` | Every input `flow` reads is then on the tape (`input-recorder.1`) |
| 20 | Call 3 in 1a: a local `SUB` in log mode, for the deriver | No main-thread socket (`links.1`) |
| 21 | The lapse writer is Rust, in Node | Its table and clock are Node's (2.12) |
| 22 | A server open with `copies` or `standbys` unlike the world's, or a `data` seed: refused `config` (SHAPES 11.7, 120), naming the key and the slice | SHAPES 11.7 owes the names to this page |
| 23 | An id with halves: a plant a half; caught when every half is | A joint switch hides a half |
| 24 | A take something listens to, whose window had nothing listening at any moment since the take before, gives kind 8 items from the window's saved copies, not lean notices: the take that turns listening on, or one after listening went off and came back | `row-store.4` asks bytes from that take; no rule moves (2.8) |
| 25 | An `ASK` in a form with one meaning is encoded again; one with no single meaning closes the link | `links.5`'s and `links.3`'s words, by SHAPES 1 and 4 (2.11) |

---

## 1. Where it sits

**In 1a** one Node process runs a seed: WASM holds the executive, network and each server's Node, groups, `flow` and Raft; TypeScript the main threads and clients; no real clock, socket or disk. **In 1b** each server is the app's process (LAYERS 0.4); only the object behind `Line` differs.

| Path | Holds |
|---|---|
| `crates/kernel/src/node.rs`, `route.rs`, `relay.rs`, `link.rs`, `sessions.rs`, `line.rs` | Node, `no_std` |
| `crates/sim/src/exec.rs`, `full*.rs`; `crates/wasm/src/full.rs` | `Exec::step`; the world, its Raft drive, monitors; its exports |
| `server/line.ts`, `main.ts`, `items.ts`, `backing.ts`, `run.ts`, `open.ts` | the line, turn, items, backing, runs, open |
| `world/` | test code: runner, `Line` over WASM, client sockets, scenarios, monitors |

**Walls**, as tests: (1) `server/`, `client/` never import `world/`; `client/` never imports `server/`; (2) only `server/line.ts` names the line, only `server/backing.ts` imports `data`; (3) only `client/src/world.ts` reads a clock, random source or timer (the recorder page's clock lint); (4) only three sites ask whether a world is on: that file, `Line`'s install, the open's binding check (`world.1`): all gate 14. (5) `kernel::node` keeps the kernel's walls; its one new edge is `flow` (DESIGN 1.2). (6) `full.rs` and `full_drive.rs` join `DRIVES_THE_KERNEL` at S4 *(checked: crates/sim/tests/rules.rs:435)*. (7) WASM exports keep that crate's `unsafe` rule.

---

## 2. How it works

### 2.1 One seed, both halves

The world adds an eighth phase to the tick's seven *(checked: crates/sim/README.md)*: each server woken this tick gets a turn.

```rust
pub enum Outside { Start { server: u32 }, Turn { server: u32 }, Deliver { client: u32 }, ClientTick { client: u32 }, End }
pub fn step(&mut self) -> Outside;                               // Rust steps until an outside one
pub fn run(&mut self) { while self.step() != Outside::End {} }   // today's loop
```

```ts
// world/run.ts
for (let ev = wasm.step(); ev.kind !== END; ev = wasm.step()) {
  const p = procs[ev.endpoint]; setCurrent(p)    // fero.now(), fero.id() and the line read it
  if (ev.kind === START) p.start(); else if (ev.kind === TURN) p.server.turn(); else p.client.step(ev)
  if (p.started()) await nextMacrotask()
  p.finish(); setCurrent(null)                   // a server hands in once; a client sends
}
```

- **`Start`** runs a life's app code (opens, `derive()`s, `connect()`s) at reset and after each restart (phase 3).
- A world with no outside step returns none: P2's and the model's bytes stay (gates 5, 6). One instance, reset in place, 0.21 ms at p99 *(measured, provisional: V5-31)*.
- **A crash** falls between steps. A restart is a new life, seed and session (`client-sessions.2`); Node, rows and `flow`'s ring are remade from committed entries (2.11).
- **The seed line**: configuration, seed, `ok` or the first red monitor and its tick, the trace hash, and the chaos drawn (crashes, cuts, messages lost, leader changes).
- **Tape exports**: each server's tape since the last read; each tape's pointer and length at an address fixed at reset, for a trap (the recorder page's 2.5).
- **1,000 seeds**: `node world/run.ts --config <c> --seeds <a>..<b> --shard <i>/<n>` (V5-32).

**As built at S2**, before its first run. `Outside` holds `Start` and `End`; `Turn`, `Deliver` and `ClientTick` come with the steps that make them (S4). A world says whether a life's start runs outside: `World::starts_outside`, false unless it says so, and false for P2's world and the model's. In a world that says so:

1. `step` gives a `Start` for each server, 0 up, after `begin` and before tick 0's phase 1.
2. In phase 3 it gives a server's `Start` right after that server's restart, before the next server's restart is looked at, so a life's app code runs before Rust does anything more: the next restart, or the tick's messages.
3. A restart made between steps (`restart_now`, `heal`) gives its `Start` at the next `step`, before the run moves on. Such restarts are the caller's and run whole at once, so several give their starts after them, in their order. A crash between steps takes back a `Start` not yet given for that server alone: the life it was for is gone.
4. A crash made from a phase-3 start (`crash_now`) that ends in this tick keeps a server phase 3 has looked at down until `restart_now`, as a crash that ends in a tick already past does; a server still to come restarts in this tick, with its own start.
5. A `Start` puts its own tag (`0x0e`) and the server into the trace when `step` gives it, not before, so a start taken back leaves no trace. It is not an event: the events count calls into a replica, and the app code's calls count themselves. The app code acts on the world between steps through `act`, as a script does.
6. The world's answer is read again at each `begin`, and `begin` drops what a run left: starts not given, and a tick half run.

In every world, `step` looks for the end only between ticks. `End` comes when the tick about to run has reached the chaos's `ticks`, read as a tick counted from `begin`. It puts nothing into the trace, and `end` stays the caller's. A `step` after `End` gives `End` again, unless a restart or a new chaos came between. So a caller that acts between ticks (a script, a heal, the `finish` settle) sets `ticks` to the tick it wants to stop at, with `set_chaos`, and steps on. A new chaos counts at once: mid-tick, for the rest of the tick that is running. `run` is `step` until `End`, and `run_seed` is `begin`, `run`, `end`. `tick` runs one tick through the same code. `tick`, `run` and `run_seed` refuse by name a world whose starts run outside, which only `step` can drive. So P2's seeds, through `run_seed`, and the model's seeds, which tick, run through the new code, and gates 5 and 6 hold it to their bytes; a test in `p2.rs` pins P2's first seeds' lines too. A world with no outside step never holds a start, whatever restarts it is given. The toy outside step is a world in `exec.rs`'s tests whose starts run outside and send a message through `act`. Its tests hold each sentence above, the trace's bytes for a start built by hand among them, and the same hash for the same seed. The WASM export comes with the world (S4).

### 2.2 Time and ids

**World time** is `START + tick × 1 ms`; Node's writer time is the same, given at each `Seal { clock }` *(checked: DESIGN 2.4)*. **`fero.now()`, `fero.id()`**: world time and the life's seed (`world.2`). **`ctx.now()`**: world time when called, so it moves across awaits. **`ctx.id()`**: a seed of the life's seed and the call's link and ask number, from its kind 2 item (`world.5`); links are numbered once a life and ask numbers rise, so no two calls share a seed, root calls included *(reasoned)*. The clock and random source are `client/src/world.ts` (the client page's file; `world.2`'s and `world.5`'s sites are here). An unbound name under a world is refused `unbound` (127) before any frame leaves (`world.1`).

### 2.3 Where the leader-path world stops

At one group's leader step, `trait Path` *(checked: lead.rs:613)*; this world starts at the process. Both share the executive, network, plain model and monitors.

### 2.4 Founding and the slot table

A layout is fixed at the open: groups 0 and 1, split at slot 2,048; every world server votes, or the one with `listen: false` (`open.8`). The slot is FNV-1a 64 of the partition, low 12 bits *(checked: DESIGN pick 18)*. Same options give the same layout with no message *(reasoned)*. `#sessions` and `#groups` open through the same code when first needed (`system-resources.1`). A resource's groups share one `Chunks` (DESIGN pick 12; from 1a here), one store for both (`whole-hold.1`). `GroupOpts` gives the slot count but names no slot the group holds *(checked: crates/kernel/src/input.rs:15-24)*; it must, for `slot-table.1`'s `moved` (S0.2). Every server group's count is SHAPES 2's 4,096: the kernel's `GroupOpts` takes a power of two up to 65,536, and `flow`'s `Links::group` refuses one past 4,096, the wire's, so Node passes both the same 4,096 and only the simulator's worlds use fewer (2 slots) *(checked: group.rs:83-88; `flow` at f5f7ad50)*.

**As built at S3b**, before its first run. `GroupOpts` gains `held`, the one run of slots the group's log holds open, as its first slot and its count: group 0 holds slots 0 to 2,047, group 1 slots 2,048 to 4,095. `Group::new` panics on a run that is empty or passes `slots`. The judge finds the slot as before and then, before the stream check, answers a slot outside the run `moved` at once, with no record, no change to the log end and no server named, as it answers `gap` (`slot-table.1`, held without a switch: a unit test, as the kernel page's 4.3 says). No slot moves in slice 1, so no ask meets `retry` for a move. Node routes each write to the group its layout names (2.5), so in slice 1 the judge never meets such a slot, and a `moved` that names no server is one Node answers as `no-leader`. Every other caller of `GroupOpts` (the simulator's worlds, the bench, the tests) names one group that holds every slot.

### 2.5 Node: the step, routing, relays, the wake

```rust
// kernel/src/node.rs, a sketch; DESIGN reviews the types
pub enum NodeIn<'a> {
    LinkUp   { link: u32, hello: &'a [u8] },            // tape 9; HELLO's role is the member flag
    LinkDown { link: u32 },                             // tape 10
    Frame    { link: u32, bytes: &'a [u8] },            // tape 1
    Sent     { link: u32, bytes: u32 },                 // tape 20: the network took this much
    Tick     { now: u64 },                              // tape 3
    Raft     { res: u32, group: u16, fact: Fact<'a> },  // tape 18: 1a only, a stand-in
    Line(LineCall<'a>),                                 // calls 1, 2, 3, 5 to 8: tape 8, 11 to 15, 19
}
pub struct NodeOut { pub frames: Vec<(u32, Vec<u8>)>, pub closed: Vec<(u32, u8)>,
                     pub proposals: Vec<(u32, u16, Vec<u8>)>, pub line: u32, pub wake: bool }
impl Node { pub fn step(&mut self, i: NodeIn<'_>, tape: &mut Tape, out: &mut NodeOut); }
```

Every input goes through `step`, which tapes it first; a call that fills a buffer carries it in its `LineCall`, `out.line` its result. `proposals` go to the world's `RawNode` until Raft moves into Node in 1b.

**An ask**, from a client, a member or the line:
1. **Slot**: a write's from its partition; a bare mark's is the `u16` it carries (the deriver page's E5); a path call's from field 12. A root call and the open's hint have none: Node takes them.
2. **This copy leads**: `Group::step(Asks)`; answers go as `ANSWER`s, or kind 9 for own asks; refusals too (`slot-table.3`).
3. **Another leads, from a client or the line**: forward once on the member link (`client-sessions.14`), new ask number, time left less time held (7.5 fields 1, 9); keep a relay entry.
4. Its **answer** goes back; a `moved` keeps `where` (`route-forward.2`).
5. **No answer by the deadline**: `unknown` (`route-forward.3`).
6. **No leader known, or a relayed copy not led here**: refuse at once, `no-leader` or `moved` naming the leader known (`route-forward.1`); a link's kind is its `HELLO`'s role.
7. **A resource check** (field 4), on an `ASK` only: checked at the frame read; a pass puts field 12 on the answer this link gets, relayed or not; a failure answers `wrong-cluster` (E8).

`CallUp` holds a token and a term *(checked: effect.rs:97)*; Node keeps each call's `ASK` by token for kind 2. **The wake** (`main-wake.1`, Rust half): `wake` is set when Node holds an item and the main thread has taken since the last wake; the world gives one turn that tick. SHAPES 10.7's 200 µs coalescing is under a tick, so off in 1a *(reasoned)*.

**As built at S3a**, before its first run. S3 is built in two parts (6): S3a is Node's types, the tape at its door (the recorder page's R3), links, frames and `wire`'s read that encodes again, with N6 and N8 to N11; S3b is the routing and the relays above, the wake, calls 2, 6, 7 and 8 into groups, `GroupOpts`' slots and the Raft facts into groups, with N1 to N5 and N7. The types as built:

```rust
// kernel/src/node.rs and line.rs, as built at S3a
pub struct NodeOpts<'a> { pub project: &'a str, pub member: [u8; 16], pub seed: [u8; 16] }
pub enum NodeIn<'a> {
    LinkUp   { link: u32, hello: &'a [u8] },                     // tape 9: the peer's HELLO body
    LinkDown { link: u32 },                                      // tape 10
    Frame    { link: u32, bytes: &'a [u8] },                     // tape 1: one frame by its length field
    Sent     { link: u32, count: u64 },                          // tape 20
    Tick     { steady_ns: u64, wall_ms: u64 },                   // tape 3
    Raft     { resource: [u8; 16], group: u16, fact: Fact<'a> }, // tape 18: 1a only
    Line(LineCall<'a>),                                          // tape 8, 11 to 15, 19
}
pub enum Fact<'a> {
    Appended { index: u64, term: u64 }, Committed { index: u64 }, Apply { entry: Entry<'a>, first: u64 },
    Gained { term: u64, tail: &'a [Entry<'a>], first: u64 }, Lost,
    Dropped { target: Option<u32>, tail: &'a [Entry<'a>], first: u64 }, Cut { from: u64 },
}
pub enum LineCall<'a> {
    HandIn(&'a [u8]), Take(&'a mut [u8]), Sub { link: u32, message: &'a [u8] }, Drain { room: u64 },
    Read { resource: u64, form: u8, operands: &'a [u8], buf: &'a mut [u8] },
    Listen { resource: u64, on: bool, fields: &'a [u8] },
    Open { name: &'a str, options: &'a [u8] }, Close { resource: u64 },
}
pub struct NodeOut { pub frames: Vec<(u32, Vec<u8>)>, pub closed: Vec<(u32, u8)>,
                     pub proposals: Vec<([u8; 16], u16, Vec<u8>)>, pub line: u64, pub wake: bool }
impl Node {
    pub fn new(o: &NodeOpts<'_>) -> Node;
    pub fn step(&mut self, i: NodeIn<'_>, tape: &mut Tape, out: &mut NodeOut);
    pub fn hello(&self, link: u32, out: &mut Vec<u8>);  // a view: Node's HELLO frame for one link
    pub fn asks(&self) -> Asks<'_>;                     // a view: the last step's asks, in their legal form
}
```

Where it differs from the sketch, and why:
- `Sent`'s count and `line` are `u64`, as the tape's `varint`s and `wire`'s lengths are. `Tick` carries both clocks, as tape kind 3 does; in 1a both are world time (2.2).
- `Raft` and `proposals` name a group by its resource id and number, as the tape's group does (SHAPES 10.4): Raft knows ids, and the resource numbers are the line's (SHAPES 10.1).
- A `Fact`'s entries are the door's `Entry`s. An entry whose bytes are not empty holds a batch; an empty one is Raft's own entry at a new term. `first` is the stand-in journal's chain number of the fact's first batch (the recorder page's 2.3), which the world knows, since it persists each batch before it hands Node the fact; the fact's batches are the rows from `first` on, in order, and a fact with none has `first` 0. The tape's index for `Gained` and `Dropped` is the tail's first entry's, and 0 for an empty tail; `Dropped`'s target is the server's number plus one, 0 for none (SHAPES 10.4).
- A read's buffer is the caller's, as a take's is, so `Read` carries it; the tape's `room` is its length.
- `NodeOpts.seed` is 16 bytes the caller gives each life, for the `HELLO` nonce (2.11): under a world the life's seed (`world.2`); in 1b random bytes the shell reads once a life.
- `hello` and `asks` are views, not inputs: they change nothing and are not on the tape.

What a step does at S3a:
1. `out` is cleared, the input is put on the tape whole, then Node's code runs, then the effects are folded into the digest (the recorder page's 2.1, as built at R3).
2. A caller's fault panics. A `LinkUp` for a link that is up panics after its record, so the tape's last event is that input. A `Frame` whose bytes are not one frame by their length field (SHAPES 7.1 field 4) panics before it, since the tape could not read that event: a link layer cuts a stream into frames by that field, so it never hands Node such bytes, and bytes it cannot cut never reach Node (the recorder page 7.2 item 4, for a frame).
3. `LinkUp`, `LinkDown` and `Frame` are 2.11's. `Sent` and `Tick` change nothing yet: `flow` takes `Sent` at S3f, the relays' deadlines read the time at S3b. A `LinkDown`, `Frame` or `Sent` for a link that is not up changes nothing, since a frame can arrive after its link closed.
4. `Raft` panics after its record, naming S3b. Of the calls, `Drain` does nothing in Node and gives `line` 0, since the caller copies the tape; `Sub` panics naming S3f, `HandIn` naming S5a, and `Take`, `Read`, `Listen`, `Open` and `Close` naming S3b. A panic names its input and its step, as the door's does (the kernel page 2.4).

**As built at S3b**, before its first run: the routing and the relays (the seven steps above), the wake, calls 2, 6, 7 and 8 into groups and the Raft facts into groups, in `route.rs`, `relay.rs`, `node.rs` and `line.rs`. Each line below is a builder's pick (V5-40) unless it says it is open (7.2).

*The cluster.* `NodeOpts` gains `members`: the cluster's servers, in the order of their server numbers, each its peer id, member id and address (`wire::answer::Member`). A server's number is its place in the list, the number the kernel's `moved` and a `Dropped` fact's target name. This Node's member id must be in it, and no member id or peer id twice, or `Node::new` panics. In 1a the world gives every server the same list, and every server holds every group of every resource (2.4); in 1b the list comes from the dir. Like the rest of `NodeOpts` it is not on the tape: a replay is given the same options.

*Call 8, an open.* It makes the resource the first time its name is opened: its number, from 1 in the order of first opens, never used again in a life; its id, `node::resource_id(project, name)`, FNV-1a 64 over the project's UTF-8, the byte 0, the name's UTF-8 and the byte 0, then over the same bytes with that last byte 1, the two hashes written low byte first (`shop` and `orders` give `8e f0 e4 e1 2b 41 21 a6 41 f2 e4 e1 2b 42 21 a6`, which a unit test pins) (pick 11: no create yet, so the same project and name give the same id on every server and in every life); and its two groups, `GroupOpts { resource: id, group, slots: 4096, held }` with 2.4's runs, over one `Chunks`. `out.line` is the number. An open of a name already open gives its number again and makes nothing. Node reads nothing in the options at S3b: the voters are the cluster, and pick 22's refusal is `open.ts`'s, before call 8. *Held and applied* (`open.2`'s Rust half, no marker: J6's site is `open.ts`): a group is held once a `Committed` fact has given it a commit index, and applied once its applied index reaches the last one given. Once both groups are, a kind 10 item waits for the next take: the number, the id, the layout's two runs (a run as SHAPES 7.5 field 12 writes it), and the count of rows there as of that take. So a restart's open resolves only after its replay, if the world gives each group its commit index before the take that would end it (S4's to keep).

*Call 8, a close.* The resource and its groups go, with what waits on them: a relay entry for it is dropped, and an answer the groups owe goes nowhere. A later Raft fact for its id panics (the next line).

*A caller's fault*, each a panic after the record: a `Read`, `Listen` or `Close` that names a resource number not open; a Raft fact for a resource id not open, or a group other than 0 and 1, or a `Dropped` whose target is past the cluster's list; *since S3c*, a fact 8 (the leader known, below) naming a server past the cluster's list, or whose term is below the last term given for its group; a `Read` whose operands do not read, or of no form from 1 to 5 (the tape then holds an event its reader refuses, so the line checks each call with that reader before the step and only a caller past the line meets it: the recorder page 7.2 item 4); a `Read` of form 3 or 4 (a pass from a cursor, a count: the kernel's views come at S6) or 5 (marks: stage M), which panics naming its step; a take whose buffer cannot hold the first item waiting, though empty. The kernel's own faults stay its own: `Appended` with no batch waiting for its place, and the apply of a batch whose checksum is wrong (`batch-checksum.1`), which is the recorder page's fault table row.

*Raft facts into groups.* A fact goes to its group's `Group::step`, the door's input of the same name (`Appended`, `Committed`, `Apply`, `Gained`, `Lost`, `Dropped`, `Cut`); the answers each gives go out (below). Node keeps, a group: whether it leads, and in which term (from `Gained` to `Lost`); whether a sealed batch waits for its `Appended`; the last commit index given; whether an apply made a notice since the last take (`Effects::made`); and the leader known. `Gained` and `Lost` each queue a kind 3 item. `Dropped` with a target notes the target, so the `Lost` that follows makes it the leader known: the kernel's own word that the target leads next (2.7 of the kernel page).

*The seal.* At the end of every step, for each group this copy leads whose sealed batch does not wait for its `Appended`, Node steps `Seal { clock }` with the last `Tick`'s wall clock (writer time, SHAPES 5.3 field 6; 0 before the first tick). A seal of no record gives no batch; one that gives a batch puts it in `out.proposals` and the group then waits for its `Appended`, as the door asks (the kernel page 2.4). So a batch holds every record judged since the last seal, and the next seal comes once Raft has placed the last.

*The leader known*, a group: this server from `Gained` to `Lost`; at that `Lost`, the target of a `Dropped` since the gain, else none. *Picked at S3's review:* the last target named since the gain, so a `Dropped` with no target leaves an earlier target as it was: Raft names no target when it drops a batch for another reason, which says nothing new of who leads next. A wrong guess costs one hop: the copy goes to the old target, which answers `moved` or `no-leader`, and the relay takes that word (below). Clearing it would cost a `no-leader` while the target may lead, and the client then tries the next member; both are safe, and the code keeps the target (a row pins it); the server a relayed `moved` names; none after any relayed `no-leader` while this copy does not lead (before the group's first fact 8; 3 below). Until S3c nothing else told a follower who leads in 1a, since SHAPES 10.4's Raft facts were about this copy alone, so a follower forwarded only after a transfer it saw or a `moved` it relayed.

*As built at S3c: Raft's word, fact 8.* SHAPES 10.4's Raft fact code 8, the leader known, gives the leader this copy's Raft now knows, and the term, whenever either changes: in 1a from the world's `RawNode` (its soft state's leader, its hard state's term), and in 1b from Node's own Raft, with no tape event. Node's `Fact` gains `Leader { term, leader }`, the leader by its server number, `None` for none; on the tape it is kind 18's code 8 (the recorder page 2.2). It stays in Node, since no group's door takes it, and Node takes it so; each is a builder's pick (V5-40).
1. *While this copy leads* (from `Gained` to `Lost`), the leader known stays this server: its judge takes the group's asks until the `Lost`, and field 12's hint names this server while it does. A fact 8 naming another server, or none, is kept as who leads next, in the place a `Dropped`'s target is kept, and the later of the two words wins, so at the `Lost` the leader known is the last one given since the gain. A fact 8 of none clears a target where a `Dropped` of none keeps it: Raft names no target when it drops a batch for another reason, which says nothing of who leads next, but a fact 8 of none says Raft knows no leader. A fact 8 naming this server clears it too: the later word says this copy leads, so no earlier word of who leads next stands.
2. *Otherwise* the leader known is the server fact 8 names, or none. One naming this server before its `Gained` makes it this server, which step 7 and field 12 read as none, as they read a relayed `moved` naming this server (r21).
3. *Raft's word wins over a relayed one.* From the first fact 8 for a group since the group's open (a reopened group starts with no word, so S4's world gives fact 8 when a group's copy starts), a relayed `moved` or `no-leader` goes back to the client as before and leaves the leader known as Raft named it. Why: Raft speaks of this copy's own state and speaks again at every change of the leader or the term, so its word is wrong only while this copy's Raft lags, and a lag costs one hop a copy: the server it names answers `moved` or `no-leader`, which goes back, and the client sends its next copy itself (`client-sessions.14`). A relayed word is another server's at the time it answered and carries no term, so Node cannot tell whether it is older than Raft's; and once it says none, this copy forwards no more copies, so no later relayed word comes to set it right, only Raft's next change. Before the first fact 8 a relayed word sets the leader known as at S3b, so a table or a world that gives no fact 8 runs as S3b built it.
4. *A caller's fault*, a panic after the record: a fact 8 naming a server past the cluster's list, as for a `Dropped`'s target, or one whose term is below the last term Node was given for the group, by a `Gained` or a fact 8, since Raft's term never falls.

So a follower forwards a client's copy to the leader its Raft knows (step 6), with no transfer it saw; `route-forward.1`'s redirect names that leader when its member link is down; and a follower's field 12 names it, so a client learns both leaders from one hint (`open.2`'s client half). The world gives fact 8 from S4 on, whenever a copy's leader or term changes (SHAPES 10.4); that is S4's to keep, and N3's and N4's seeded catches rest on it (4.2).

*An ask*, from a frame, in the order its messages came; the frame is read whole first (2.11). Each is read strictly again (`wire::ask::ask`), as `links.5` left it.
1. **The resource check** (step 7, E8): with flag bit 0, the resource is the one the check names. It fails, and the ask is answered `wrong-cluster` at once with flag bit 1 clear and goes no further, when no resource of that name is open here, the version is not 1, the incarnation is not 0, or field 3 is neither zero nor that resource's id. It passes otherwise, and the answer this link gets carries field 12 for that resource, relayed or not: the resource's id, version 1, incarnation 0, the layout's two runs, and groups 0 and 1, each of incarnation 0 with every server of the cluster as a member, in rising peer id, and as its leader hint the leader known's place in that list, or 255. *Since S3's review*, the hint names this server only while this copy leads: a relayed `moved` can name this server before its `Gained` comes (the old leader hands the group here), and step 7 then answers `no-leader`, so a hint naming this server would say it leads while it refuses as if none did. Such a hint is 255. Without a check the resource is field 3's id, and one not open here is answered `wrong-cluster` too (API 8: "a peer ... of another resource's id").
2. **A hint** (kind 5) is answered at once: done, with field 12.
3. **A call** (kind 2) and **a bare mark** are read and dropped, with no answer, until S7 and the deriver's M2 build them, as S3a drops a `SUB` until S3f: no world sends either before those steps, the judge takes neither, and a frame from a peer is never a reason for the server to stop. A marked write goes to the judge, which leaves it out.
4. **The slot**: a write's from its partition (SHAPES 2's hash, low 12 bits); **the group**: the layout's, group 0 below slot 2,048, else group 1 (2.4).
5. **This copy leads the group**: the ask joins the step's asks for that group, with a `Reply` of its link, its ask number (field 1), its stream as the session, and a tag whose bit 0 says to put field 12 on the answer. After the frame's last message each group with asks takes them in one `Group::step(Asks)`, in the order they came (the judge's warming, the kernel page's 0 pick 3).
6. **Another leads, known, and the ask came on a client link** (`client-sessions.14`, `route-forward.2`): if the leader's member link is up, Node forwards the ask on it: an `ASK` with Node's next ask number on that link (from 0), no check (flag bit 0 clear, field 3 the resource's id), field 9 as it came, since Node forwards in the step it reads the ask, so it held it no time, and every other field as it came. It keeps a relay entry by that link and number: the client's link and ask number, whether field 12 is owed, and the deadline, `now + field 9`, `now` being the last `Tick`'s steady clock in milliseconds. A copy is forwarded once, here, and never again. *Since S3's review:* a copy whose forwarded message would pass the frame's cap (SHAPES 7.1, 2^22 bytes of body) is not forwarded, and goes to step 7. The copy drops the check, but Node's ask number on the member link counts from 0 and can take more `varint` bytes than the client's, so a client's write alone in a frame at the cap could come out past it; the leader's frame read would refuse that frame `TooBig` and close the member link `bad-shape` (`links.3`), and every relay entry on it would wait for its deadline. Refused at once, the client sends the copy to the leader itself, under its own ask number, in a frame that fits. Such a copy takes no ask number on the member link and leaves no entry. *Field 19, the call id* (SHAPES 7.5, V5-49 item 2; the client page's W2). Before v5 gave `wire` field 19, no forward carried it. *As built at S3c* (S3 on v5, 6): the forward puts the copy's field 19 as it came, as it puts fields 5 to 11, since the call id is the same on every copy and the leader's tape keeps it with the frame; and `wire`'s read that encodes an `ASK` again in its legal form (`again.rs`, 2.11) reads it, so a client's copy that carries it in a long form is written in its legal form, not refused `bad-shape` nor stripped of it on the way in. Row r01 holds the forwarded copy byte for byte, with a call id of two bytes, so a forward that drops field 19, writes it in another form or puts another number there fails it (5.3).
7. **Otherwise** (no leader known; the leader's link down; a copy too big to forward (step 6); or the ask came on a member link, a relayed copy, and this copy does not lead): refused at once (`route-forward.1`): `moved` naming the leader known's address when one is known and is not this server, else `no-leader`. So a copy makes one member hop at most.

*Answers out.* Each answer a group gives, at the step that judged it or a later one (`Committed`, `Lost`, `Dropped`), goes as an `ANSWER` on its reply's link, if that link is still up; one on a link gone goes nowhere. Field 1 is the reply's ask number, field 11 is 0, and field 12 follows when the tag says. Retry-after (field 6) is 0 for every code that carries it, since Node knows no better time (a dial). A `moved` naming a server carries that server's address as `where`; a `moved` naming none is answered `no-leader`. **The left-out code**: the kernel's `LEFT_OUT` (255), which no `ANSWER` carries, goes as `bad-shape` (5), on every copy; see the client lane's first question below. *At S3c* it stays so while the code for a field write below bytes is with the owner (the kernel page's 7.3 item 15). Every other code goes as the kernel gave it. `slot-table.3` holds the site where a refusal leaves as an answer.

*The relays* (`relay.rs`). An `ANSWER` on a member link (2.11 item 4) goes to the relay entry of that link and ask number, which it ends: an answer with no entry, late or unknown, is dropped. The client's `ANSWER` is the leader's with the client's ask number, and field 12 when owed. A `moved` keeps its `where` (`route-forward.2`), and the server of that address in the cluster's list becomes the leader known of the entry's group (none when no server has it); a `no-leader` clears it. Neither is forwarded again (`client-sessions.14`): the client sends its next copy itself. At each `Tick`, each entry whose deadline is at or before `now` is answered `unknown` and ends (`route-forward.3`): the leader may have taken the copy. An entry whose client link went down ends with no answer; one whose member link went down waits for its deadline. *Since S3's review:* before the first `Tick` of a life Node has read no clock, and `now` is 0, so a deadline made then counted from 0 and the first tick, at any time, answered every such entry `unknown` though its copy had had no time. Now a deadline made before the first `Tick` counts from that tick: at it, each entry's deadline moves on by the tick's `now`. So an entry never answers before its copy's time is up, only later than it at worst, by the time between the forward and the first tick, which Node cannot know. A late `unknown` is never wrong (`error-shape.1`), and an early one tells the client less than the leader's answer would have; the cost is an entry kept a little longer. The narrower form, holding a forward until the first tick, would hold the copy, which `route-forward.1`'s "never holds" forbids, so it is not taken.

*Frames out.* A step's messages to one link go out in one frame, sealed by `link.rs`'s one sealer (`cluster-version.1`), or in more frames when they pass the frame's cap. *Since S3's review:* a message that alone passes the cap is never sealed. Its caller checks first, and the one place that puts a message in a frame panics on one as a fault of the kernel's own, so no frame Node makes ever passes the cap. Two kinds of message can be that long. A forwarded copy is refused at once instead (step 6). A relayed answer is the leader's `ANSWER`, which came in a frame under the cap, with the client's ask number and field 12 put on it, so it can pass the cap only when the leader wrote a long `where`, reason or result; a conforming leader's answer to a write is short. One that would pass goes back as `unknown`, with field 12 when owed: the copy may have been taken, and `unknown` is never wrong then (`error-shape.1`).

*Call 2, a take* (pick 16's order). When Node holds no item from an earlier take, a take first gathers: the kind 3 items queued since the last gathering; then each open group's `Group::step(Take)`, in resource number and group order, each window's notices as one kind 7 item; then the kind 10 items of resources held and applied since. A take copies whole items, in order, into its buffer, as many as fit, and the rest wait for the next take, which gathers nothing new before they are gone. `out.line` is the bytes it filled: 0 when nothing is new. The items' bodies, in SHAPES' own encodings of their parts (SHAPES 10.3 draws them in words): kind 3, the group (18 bytes), `u8` 1 for gained or 0 for lost, then the term as a `varint` (on a loss, the term the copy led in); kind 7, the group, then each notice as SHAPES 10.6, fields 1 to 4 (field 4 when the kernel gave the bytes; bit 2 and field 5 come at S6); kind 10 as SHAPES 10.3 draws it.

*Call 6, a read*, in the forms the kernel has today, as of the last take (`row-store.3`). Form 1, by key: per key, `u8` 1, then its row number as a `varint`, its version (a position) and its bytes (a value); or `u8` 0 when no row was there. The row number comes from a view the kernel gains here, `Group::read_row`, the kernel's `read` with the place it already finds. Form 2, by number: per number, the place's key as SHAPES 5.1's row-key list (a count of 0 when the number names no place as of that take, as a number past a `u32` never does), then `u8` 1 with the version and bytes, or `u8` 0 when no row is there: `Group::key_at`, then the read by that key. A read that does not fit its buffer fills nothing and gives `line` 0, so the caller reads again with more room; a read changes nothing. Forms 3 to 5 are faults until S6 and M2 build their views (above).

*Call 7, a listen*: `Group::step(Listen(on))` on both groups of the resource; the fields are not read until bit 4 is built. `out.line` is 0.

*Views.* Node gains `resource(name)`, an open resource's number, and `group(number, group)`, a group and its `Chunks`, for tests and the world's monitors; `kernel::resource_id` is public, so a world names a group's id as Node does. Like `hello` and `asks`, they change nothing and are not on the tape.

*The wake* (`main-wake.1`, Rust half). Node holds an item when an item waits from a take, a kind 3 or kind 10 item is queued, or an apply made a notice since the last take. At the end of every step but a take, if Node holds an item and the main thread has taken since the last wake, `out.wake` is set; a take marks that the main thread has taken, and never wakes, since the main thread is in its turn and takes on until a take gives 0. Node starts as if it had taken. Off (N7), the second condition is dropped: a wake at every step that holds an item.

*The plants.* N1, `route-forward.1`, in `route.rs`: off, step 7's ask is dropped with no answer. N2, `route-forward.2`, in `relay.rs`: off, a relayed `moved` loses its `where` (an empty text). N3, `route-forward.3`, in `relay.rs`: off, a relay's deadline answers `retry`. N4, `client-sessions.14`, in `relay.rs`: off, a relayed `moved` or `no-leader` sends the same copy again, to the server `moved` names or to the same leader, and keeps the entry, in place of passing the answer back. N5, `slot-table.3`, in `route.rs`: off, a refusal the kernel gives is not sent. N7, `main-wake.1`, in `node.rs`, as above. Each bites in a copy of `tests/node.rs`'s binary, as S3a's do.

**Two questions from the client's lane, answered here.** They come from the client lane's review draft of its step C4, which is not merged on this branch, so they are named here by subject, not by that draft's section numbers: which code Node answers for the kernel's left-out code, and on which copies; and what a not-now refusal (70 to 89) of a later copy does to the stream and to the outcome.

*1. The code Node answers for the kernel's `LEFT_OUT`.* `bad-shape` (5), on every copy. Of 11.7's words, API 8 gives `bad-shape` to this very fault: "a step on an array that is not an index (a named field, `length`)"; and a left-out write a client can send since B11 is that fault on bytes, a field write below bytes by a name that is not an index or `length`. *Corrected at S3's review:* that is not the only one. Under the kernel page's 7.3 item 14 (then with the owner), B11's judge also left out a legal field write beside bytes judged and not yet applied, so Node answered that write `bad-shape` too: `refused` on a first copy and `unknown` on a later one, with a hole either way, though the write is legal and is taken when sent again after the apply. *Moot since V5-48* (read again at S3c): the owner took item 14's option A, built at the kernel's step B11b, so the judge refuses a field write below bytes exactly where the log end does and takes every legal write beside bytes. That case is gone, and the one left-out write a conforming client can send is a field write below bytes by a name. Its block, 1 to 49, "fix the call", also fits each other thing the judge leaves out (a guard past `version`, a count not 1, an insert or `at`, an inherited name, a value past 60 deep, a mark before M2), as a word for the class, not the case. Node reads only the kernel's code, so one list, the judge's, says what is left out; a word for each would need the kernel to name its case. Picking a word of 11.7 is the builder's (the kernel page's 7.3 item 6); a new word would be the owner's.

**Where `bad-shape` fits the case less well, and why it stands** *(written at S3's review)*:
- *A value nested past 60.* API 8 and the client page name it `unencodable`. The client's codec refuses it where the write is issued (the client page's 2.3), so a conforming client never sends it and never meets the server's word; only another client sees `bad-shape` for it.
- *An inherited name* (`Object.prototype`'s twelve). The client refuses it where it is issued, as `invalid-key` (the client page's 2.3); `shape-rule.2`'s `bad-key`, which names only `__proto__`, is slice 4's. Again only another client meets `bad-shape`.
- *A guard past `version`, a count not 1, an insert or `at`, a mark before M2.* SHAPES 7.5 field 15 has slice 1 refuse the other guards by name, and no slice-1 client form sends these (S3b's reading: one write an ask, a `version` guard at most, and marks only from the deriver, from M2), so only another client meets the word, and "fix the call" is true for it.
- *A legal write beside bytes not yet applied.* At S3's review the word was wrong here, and a conforming client met it: one that writes a `Uint8Array` to a field and at once a legal write to another. *Moot since V5-48:* the owner took the kernel page's 7.3 item 14's option A, built at B11b, so the judge takes such a write and Node never answers it.
So one word stands, and every case but one is one a conforming client never sends. That one, a field write below bytes by a name, is the case the word fits best, yet no word of SHAPES 11.7 fits it exactly: `shape-rule.2`, `bad-shape`'s rule, never names bytes. *As built at S3c:* which code Node answers for it is with the owner as a card (the kernel page's 7.3 item 15: `bad-shape` with `shape-rule.2` widened to bytes, a new word, or no code for now). Until that answer Node keeps `bad-shape` for every `LEFT_OUT`, as built at S3b, and the client reads a later copy's `bad-shape` as `unknown` (below). A new word, or none, would change only `route.rs`'s one line that maps the code and its row in N-refuse.

*After the owner's answer (V5-50; since the kernel's B11c fixes).* The kernel answers a field write below bytes `bad-shape` (5) itself, and logs a resend's (`shape-rule.3`), so Node passes the kernel's 5 on as 5, as it does any code. The client now reads `bad-shape` as logged on a resend, and a marked write's as logged on every copy (`srchi-marks.6`). So Node no longer answers the kernel's `LEFT_OUT`, which is never logged, as `bad-shape` where the client would read it as logged: that copy would leave no hole, and the stream's next write would meet `gap` for ever (`stream-numbers.2`). No page names the code `LEFT_OUT` takes after the answer, and a code users read is the owner's, so Node takes the strictest reading the pages allow. It answers `LEFT_OUT` as `bad-shape` only on a first send (copy 0) of an ask on a session's stream: there the client reads `bad-shape` as left out (a hole) and final, and both are true, since what slice 1 still leaves out turns on the ask's bytes alone, so no copy of it is ever taken. On a resend (copy 1 and up), and on any copy of an ask on a deriver's stream (bit 63, so a marked write, which the judge leaves out until M2), Node sends no answer, as it sends none for a call or a bare mark until S7 and M2; the client holds that copy and sends it again, and never reads it as logged. A conforming client meets neither case: it refuses at issue all the judge leaves out (the client page's 2.11), and a marked write comes only from the deriver, whose asks go down call 1 from S5a. The cost, for those asks alone: `slot-table.3`, a refusal a leader gives goes out as an answer, is not met, and the asker sends again until its own end (a relayed copy gets `unknown` at the follower's deadline, `route-forward.3`). Which code `LEFT_OUT` takes is the owner's (the kernel page's 7.3 item 6; 7.2 here).

And yes: on a later copy the client should give `unknown`, as for a not-now code, and make a hole on every copy. The judge leaves the write out with no record on any copy (the kernel page's 2.5), so the stream's mark does not move. An earlier copy that left and got no answer saying it was not taken (in a relay, on a link that closed, read but not yet judged) may still be judged after the later copy's refusal, on a row whose state has turned, and taken. So the write may commit after a later copy is refused, and `error-shape.1` asks `unknown` for that. On copy 0 there is no earlier copy and the refusal is final: `refused`. The hole is sound by question 2's argument. Two things beside it go to the kernel's page (7.2, written there at S3's review): the judge leaves this refusal out of the log on a resend too, where `client-sessions.7` logs a refusal for every copy but the first, so that a late copy gets the same answer (SHAPES 5.2 field 11's outcome 1); and the owner's answer to that page's 7.3 item 14 (option A, built since B11b) makes this refusal one by the row at the log end. If the kernel then logs it on a resend, a later copy's `bad-shape` is final, and the client's `unknown` for it can go. Until then the client reads every later copy's `bad-shape` as `unknown`: less exact, never wrong.

*2. A not-now refusal (70 to 89) of a later copy.* The client makes the hole; Node never logs a not-now refusal. Four reasons.
1. In slice 1 Node answers no ask with a not-now code: their rules are slice 2's or later (`journal.15`'s `disk-full`, `meta-catalog.4`'s `read-only`, `error-shape.4`'s `busy`) or a client's own (`admission-credits.4`, `write-surface.12`'s `backpressure`) *(checked: spec/ledger.json)*. So this fixes the form before one comes, and no slice-1 code turns on it.
2. Logged, a refusal is its number's answer for good: never judged again, and the same answer for every later copy (`stream-numbers.7`, `.8`). A not-now code says "send again after retry-after": SHAPES 7.5 field 6 carries retry-after with these codes and with `no-leader`, `moved` and `retry`, and with no other. `journal.15` has a `disk-full` write taken again once space is freed, which a logged refusal would forbid, and a leader that is `read-only` or `disk-full` may not be able to log at all. So a not-now refusal is of the class `writer-judging.2` names for `gap` and `retry`: not final, sent at once, logged nowhere, given before the stream table is read (the client lane's draft pick on a refusal's outcome, not merged yet).
3. The hole is sound. `stream-numbers.2` names as a write's number before the last number its writer made "that was not refused outside the log". A writer that gives an attempt up on a not-now refusal ("fero already retried", API 8) leaves that number out of its chain. If an earlier copy of it was taken, the stream's mark is at or above the number, so the next write, which names a lower number before, is still taken (`stream-numbers.4`: the mark at or above the number before and below the write's own). If none was, the mark sits at the lower number, which the next write names. If an earlier copy lands after the next write was taken, it is at or below the mark: a repeat, never judged again, answered `skipped` since no answer is kept for it, and never applied (`stream-numbers.7`, `.8`), so what commits keeps the order it was made in. This is the hole `stream-numbers.14` makes for a call's `unknown`, which models/call-stream checked (`new:number.rechain`; plants s01 and s02 caught by NoStuck and NoFalseSkip). *(reasoned; marked so at S3's review)* That check is a likeness, not a run of this case: neither P5 nor models/call-stream runs a refusal outside the log of a resend while an earlier copy is in flight, since both let a copy arrive twice only when no refusal is outside the log (P5's `forward.once`; call-stream's `MaxDup`). P5's plant k02, a resend refused outside the log, breaks `DoorTrue` when the client is told `refused`; here a later copy's refusal is read as `unknown`, so `DoorTrue`'s premise never arises. A P5 bound with that case (a resend refused outside the log and told `unknown`, an earlier copy in flight, the hole after it) is owed before S8, the slice's run of every plant.
4. The outcome is `refused` when no earlier copy may have been taken, else `unknown` (`error-shape.1`), as the client lane's draft pick on a refusal's outcome has it.
So the client's "Holes" paragraph (its 2.4) gains: an attempt ended by a not-now refusal, on any copy. That is the client page's to write.

### 2.6 The line

```ts
// server/line.ts: SHAPES 10.1, as edited at stage 0
export interface Line {
  handIn(buf: Uint8Array, len: number): number                      // 1: hand-ins, own asks (E4)
  take(buf: Uint8Array): number                                     // 2: 0 when nothing is new
  sub(body: Uint8Array): number                                     // 3: a local SUB or END (E9)
  drainTape(buf: Uint8Array): number                                // 5
  read(res: number, q: ReadQuery, buf: Uint8Array): number          // 6: E6's five forms
  listen(res: number, on: boolean, fields: FieldList | null): void  // 7
  open(name: string, opts: Uint8Array): number; close(res: number): void  // 8 (E5)
}
export function installLine(l: Line): void                          // the world in 1a, the addon in 1b
```

Every call but 4 (read health, with 1b's threads, SHAPES question 25) is in 1a. `world/` installs a `Line` over the WASM exports; product code has no branch. Each call is a Node input, on the tape (`input-recorder.6`). As built at S1: a row key and a field path cross as SHAPES 5.1's bytes (`RowKey`, `FieldPath`), made by the client's codec; `ReadQuery` is a form name with its operands; `line()` gives the line to product code, and `uninstallLine` takes it away between seeds; the install throws outside a world. `world/line.ts` writes each call's input in 10.1's bytes, the tape's body for it, and refuses one it cannot write before it is an input (spec/RECORDER.md 7.2 item 4). It reads each key, field path and options value it is given whole and strictly, one by one, so a key cannot run into the next; since B11 a float in an options value reads as `wire` reads it, taken in its one form and refused `IntAsFloat` or `OtherNan` in another, since the line writes the tape and does not encode again; then it reads the input it wrote as the tape's reader reads that event (`world/bytes.ts`). The test holds that reader to wire's golden files: every value, text and varint file, and every tape event of the line's kinds, good or bad, with the same answer and the same refusal.

### 2.7 The main thread's turn

```ts
// server/main.ts
turn(): void { this.takeAll() }                       // only from a wake
takeAll(): void {
  for (let n = line.take(buf); n > 0; n = line.take(buf))
    for (const it of items(buf, n)) switch (it.kind) {
      case LEADERSHIP: this.leadership(it); break     // 3: a loss ends its runs
      case NOTICES:    this.backing.tell(it); break   // 7 (2.8)
      case ANSWERS:    this.answers(it); break        // 9
      case BATCHES:    this.subs.batch(it); break     // 1 (E9)
      case ENDED:      this.subs.end(it); break       // 11 (E9)
      case CALL:       this.runs.start(it); break     // 2 (2.9)
      case OPENED:     this.opened(it); break         // 10
    }
}
finish(): void {
  if (this.out.len > 0) line.handIn(this.out.buf, this.out.len)   // one crossing a turn
  if (rule('main-wake.1', () => false, true)) this.takeAll()      // off: a poll after the hand-in
}
```

Items come in pick 16's order. Each listener and view runs in a fault boundary: a throw is one stderr line from the fault printer (`client/`), never into the turn (`fault.1`'s server half); a handler's throw answers `threw`. The fold is the kernel's and runs no user code (`fold-all.4`'s server half). A plain write never crosses.

### 2.8 The seam to `data`'s backing

`server/backing.ts` implements `data`'s `RowBacking` (`bind`, `size`, `find`, `read`, `numOf`, `keyOf`, `pass`, `listen`) and drives its `Teller` (`begin`, `notice`, `again`, `end`) *(checked: BACKING 3)*; the open calls `backed(backing)` after kind 10. Where this page meets BACKING, nine points; BACKING 13's four asks are rows 3 to 6, all answered:

| # | Item | Answer, or ask |
|---|---|---|
| 1 | Names | `backed()`, `RowBacking`, `Teller`; not `data` 4's `mount` |
| 2 | Runtime | A world puts three servers and the clients in one heap, with backed sources and the clients' `lane()` stores, so every source a process makes sits on a Runtime the caller passes. **Built in `data` 5** (its steps 1 to 3, `data-5` at ba7a827): `backed(backing, { runtime })` and `$(value, { runtime, name })`, whose options must be a plain object, never a Runtime in their place; `lane()`, `ingest()` and `mount()` commit on their target's Runtime. The module-level `batch()` and `runtime()` stay on `data`'s default Runtime, so code on another calls `rt.batch(fn)` |
| 3 | B4, row before | **Asked of the kernel**: notice flag bit 2 with field 5 on a row's first notice in a take while something listens; zero bytes for no row, `plen` 0 (E10). No bit 2 today *(checked: effect.rs:55)*; `commit-object.2`'s `prev` needs it |
| 4 | B5 | Pick 24: that take gives one kind 8 item a row the window changed, with its saved copy's bytes or no row (E12). `row-store.4`'s words ask bytes from the first take after a listener comes, and `Take` switches only for the window after *(checked: DESIGN 2.4; window.rs:18, :25)*. **Asked of the kernel**. Since its step 3's review `data` asks more, and the kernel takes it (its 2.10): kind 8 comes at any take something listens to whose window had nothing listening at any moment since the take before, not only the take that turns listening on, with a flag beside the listen flag that says listening was off since the last take. Pick 24 says so. `row-store.8`, the drop past a set size, stays slice 2's |
| 5 | `numOf`, `keyOf` | Call 6 by key gives the number (asked: `read` gives none, *checked: view.rs:209*); by number, the key of a place there or not, as `key_at` does *(checked: view.rs:247)*, for B6: `keyOf` of a removed row answers until the take that tells its remove has ended. Since `data`'s step 3, B6's converse holds too, and the kernel takes it (its 2.10): a key removed and added again within one take keeps its row number. In slice 1 a removed row keeps its place and key for good (spec/ROWSTORE.md part 6) |
| 6 | B2 | Per resource and take with notices while listened: `begin`, a `notice` per record of both groups' kind 7 in take order (an `again` per kind 8 row, pick 24), `end` (`data-backing.4`): one commit with both groups' items. A lean take, with nothing listening, may be told with `begin` and `end` only, or not at all (B7) |
| 7 | B1 | Call 6's pass gives a cursor; only `takeAll` takes, never inside a `data` call *(reasoned)* |
| 8 | `size()` | Call 6's count, summed over groups (asked) |
| 9 | Keys | A text key is one key step of tag 1 (SHAPES 5.1); `#groups` (depth 2, `data-store.6` slice 4) is not backed; the deriver reads it by call 6 |

Reads are frozen values as of the last take (`row-store.3`, `data-backing.6`), keyed by number inside (`data-backing.2`); a number keeps its key in slice 1 (B6, *checked: NOTES 41*). A change in listening makes call 7 in the same turn, switched at the next take (`data-backing.3`, `row-store.4`). A server app's `connect()` listens locally, no `SUB` (`hold.1`'s server half, NOTES 51). User code sees text keys (`data-backing.5`); fero keeps no row (`fold-all.6`). Every output over a backing comes in text key order, unordered views included, and `data` refuses a DOM list over an unordered backed view *(checked: `data-5` at ba7a827)*.

### 2.9 The method, whole

The client's half is the client page's (`methods.1`). The server's:
1. **Up**: the leader takes the call (`stream-numbers.5`); Node hands up `CallUp` (D1) with the `ASK` as kind 2.
2. **Start**: `handler(arg, ctx)`, `ctx.at` the call's path, `ctx.data` the root (`methods.2`); its own stream (`stream-numbers.15`), an id `run.ts` makes with bit 63 clear, and its id seed.
3. **Writes** to the run's group's slots join its next hand-in with only the author's guard (`writer-judging.9`); others are own asks in its stream (`stream-numbers.12`).
4. **Yield**: at each `await` its writes go down in the turn's hand-in, outcome 0, numbered (E2); answers come as kind 9 (E1).
5. **End**: once every own ask is answered, outcome 1 with the value (`writer-judging.10`'s half here); the kernel answers once the hand-ins commit.
6. **Throw**: outcome 2, `threw`, and the writes since the last yield (`methods.10`).
7. **Loss** (kind 3): waiting writes reject `unknown`, nothing more goes down (`stream-numbers.13`, `writer-judging.3`, `.11`).
8. **A root call**: no group, every write an own ask, its end with group "none" (E3).

D1 to D3 are DESIGN 6's stage D table; D2 must answer each handed-in write, as the model does *(checked: lead_path.rs:1524)*. Card 0009's choice inside D1 changes nothing here *(reasoned)*.

### 2.10 Open, destroy, spawn

`fero(name)` on Node is `server/open.ts`'s: a server marker (`server: true`, `listen`, `dir`, a `data` seed, `methods`) opens a server, else a client (`open.1`); a browser's is the client's. A server's open makes call 8 and resolves on kind 10, sent once both groups are held and applied (`open.2`); pick 22 first. `destroy()` ends links, answers writes in flight `destroyed` (`open.6`); the last handle transfers each group it leads (`raft-leader-transfer.2`, 1b's; `.1` is the Raft port's, run by the world) and closes its copies. `fero.spawn` (`spawn.1`) is 1b's.

### 2.11 Links, frames and `flow`

Node owns one `flow::Links` (the client page 2.10) and calls it inside `step`, so a replay makes every `DELTA` again *(reasoned)*.

**Links** (`links.1`): one a peer, keyed by peer. `LinkUp` holds the peer's `HELLO` (SHAPES 7.3): another project is refused `wrong-project` and closed; Node sends its own `HELLO` once (`links.2`'s server half). The role (1 member, 2 client) is the link's kind. The world opens member links at a start and when a cut heals.

**A frame**:
1. The header (7.1): magic, version, length, header checksum. A failure or bad decode closes the link `bad-shape` (5); none of it goes on (`links.3`'s server half).
2. An unknown verb, a second `HELLO`, a Raft verb, a `SNAP` or `DELTA` closes the link.
3. An `ASK` goes through `wire`'s strict read (`links.5`, pick 25). A form with one meaning that is not the legal one is encoded again before the kernel sees it: a long `varint` (SHAPES 1); from B11 a float holding a whole `i32` other than -0, and a NaN in other bits than its one form, `0x7FF8000000000000` (SHAPES 4). Bytes SHAPES gives no single meaning do not decode and close the link `bad-shape` (`links.3`), with no answer: a key named twice, which SHAPES 4 never draws and JavaScript reads as one of the two *(checked: value.rs:34-35)*; a tag 5 past ±2^31, outside what SHAPES 4 gives tag 5; an unknown tag, kind or guard (7.5 field 15); every other strict-read refusal but a float before B11, which no client writes then (the client page 3.1) and which gets the judge's internal left-out code, as tags 9 and 10 do (DESIGN 2.5), since SHAPES 4 gives it a meaning. `wire` has only the strict read *(checked: change.rs:35)*: the re-encoding read is asked (S0.2); E11 puts this in SHAPES.
4. An `ANSWER` on a member link goes to its relay entry.
5. `SUB`, `END` go to `flow` once Node holds the group. No check rides a `SUB` in slice 1 (E8): the client sends the hint `ASK` first on a new link (the client page 2.2).

| When, in Node | `flow` input |
|---|---|
| Committed entries applied, at the open or a restart | `Loaded`, slot sequences from `Group::table` |
| After each `Group::step(Apply)`, replay included | `Applied`: batch and offset |
| A client's `SUB`/`END`; call 3 on local link 0 | `Sub`, `End` |
| `Sent`; `LinkDown` or a close | `Sent`; `Down` |
| `NeedLog` was given for a local log reader: at once, from the log's storage | `LogFrom`: the log's first kept index and the cut's slot positions |
| Then each later `step` until the feed reaches the latest `NeedLog`'s `to` | `Past`: the next committed entries, oldest first, under `flow`'s byte cap a step |
| The log was cut past the next index the feed gives | `LogFrom` again, then `Past` from its first kept index |

`NeedPicture`: Node walks `Group::rows` into `flow`'s picture writer in the same `step` *(reasoned: no apply inside a picture)*; for a partition's `SUB` (selector 2, V5-49 item 3) it walks the one partition, as for a one-time read. **The log read** (V5-49 item 4): on `NeedLog { link, sub, group, to }` Node reads the group's committed entries from the log's first kept entry up to `to`, the ring's first, a few each `step` under `flow`'s cap, and feeds them as `Past`; in 1a from the world's Raft log, through the storage the world's Raft node keeps, and in 1b from the journal. `LogFrom` and each `Past` come into Node from outside the kernel, from the world's Raft log in 1a and the journal in 1b, so each is on the tape as kind 21, a log read, a `Past`'s batch by journal pointer (SHAPES 10.4; spec/RECORDER.md TE9), and a replay feeds `flow` the same (pick 19). The log's first kept index and, where the log was cut, the cut's slot positions go first, as `LogFrom`, so `flow` can tell a place the log no longer holds (`END expired`) even when the log holds no entry below `to`; a `Past` effect hands a fed batch up whole, which Node copies into a kind 1 item as for `Batch`, and a second `NeedLog` for the same reader moves the feed's end (the client page 2.10, F2's picks). Node keeps one feed for each local reader, by its sub number, and drops it when it passes a `SUB`, an `END` or a `Down` for that number, so a number used again starts a fresh feed. A `NeedLog` can come from any `step`, an `Applied` among them, and `step` clears the effects first, so Node reads all of a step's effects before it answers a `NeedLog` with `LogFrom`. A `Fault` after a `LogFrom` or a `Past` means Node's own log gave what `flow` cannot read (a cut's slots and sequences of two lengths or past a version's, or an entry that does not read): that reader alone ended `retry`, and Node logs it as a fault of its log. Node feeds `Applied` for every committed index, in order, Raft's own empty entries as empty bytes, so `flow`'s ring has no hole; a `Fault` after an `Applied` (an index past the next, or a batch that does not read) ended every subscription of the group, which serves no more, and Node logs it as its own bug. The world cuts a group's log only in the `cut` scripts, below every copy's applied index, so no copy needs a picture to catch up *(reasoned)*. **The link step**, `seal`, ends each `step`: per link, `flow`'s messages and Node's make one frame; Node writes its header with its version (`cluster-version.1`) and the combined checksum. `flow`'s `Close` closes the link `backpressure`. **Local link 0**: log mode; a `Batch` effect names a ring entry, which a small ring can drop before the main thread takes, so Node copies the batch into its kind 1 item when the effect comes; an `END` goes up as kind 11 (E9). **A restart** feeds `Applied` per replayed entry, then `Loaded`, so the ring refills *(reasoned)*; `flow` serves no subscriber before `Loaded` (`subscribe.4`, the client page 2.10).

**As built at S3a**, before its first run, in `kernel/src/link.rs`. `flow` is not in Node yet: it comes at S3f.
- **The links' table** (`links.1`). A link that is up has its number, its kind (its `HELLO`'s role) and, for a member, its member id. Node keys a member's link by its member id: a `LinkUp` from a member that already has a link up closes the old link `ended` (102), so two machines keep one link. Each client link is a peer of its own, since a client's member id is zero. Two servers that dial each other at once would each close a different link. In 1a the world opens one link a pair, so that cannot happen; 1b's shell settles who dials (7.2). Off (N8), the old link stays beside the new one: two links to one peer, which is the mistake "a link per resource" at its first chance.
- **The peer's `HELLO`** (`links.2`). `LinkUp` reads it strictly (`wire::link::hello`). Bytes that do not read, or a version other than 1, close the link `bad-shape` (5). Another project closes it `wrong-project` (123). Its lowest version is not read, since slice 1 has one version. Off (N9), another project's `HELLO` is taken.
- **Node's own `HELLO`** (`links.2`'s server half) is a view, `Node::hello(link, out)`: one whole frame that holds Node's project, version 1, lowest 1, role member, its member id and the link's nonce. The link layer sends it once, first, at each end of a link, as soon as the link opens and before it hands Node the `LinkUp`. It cannot be an effect of `LinkUp`: that input holds the peer's `HELLO`, so two servers would each wait for the other's. A view is not on the tape, and a replay makes the same bytes from the same options. The nonce is FNV-1a 64 over the seed, the link's number as a `u32` and the byte 0, then the same with the byte 1, the two hashes written as `u64`s. It is fresh for each link of a life, since a caller never gives two links of one life the same number, and the kernel reads no random source. Slice 7's door may want the nonce as an input; the tape takes it then.
- **A frame** (items 1 and 2; `links.3`) is read whole before any of it goes on: `wire::frame::read` under the cap of 2^22 bytes (magic, the reserved field, the length, the checksum, then each message's verb and flags); then its version must be 1; then each message's body is read strictly by its verb's reader. One marker holds the whole read. Any failure closes the link `bad-shape`, and no message of the frame goes on. A failure is: a refusal of the frame read, an unknown verb and a Raft verb among them (`BadVerb`, `VerbNotYet`); a version other than 1; a `HELLO`, which is a second one, since the first came in `LinkUp`; a `SNAP` or a `DELTA`, which a server never takes; an `ANSWER` on a client link; or a body its reader refuses. Off (N10), the frame goes on and the link stays up.
- **An `ASK`** (item 3; `links.5`) is read strictly first. Only when that read refuses `LongVarint`, `IntAsFloat` or `OtherNan` does Node read the body with `wire::again::ask`, which writes its legal bytes, and then read those strictly. So a body in its legal form costs one read. The read that encodes again changes only the forms with one meaning, and every other fault stays in the bytes it writes, so this order can change which name a refusal has, never whether the link closes *(reasoned)*. Off (N11), the body is kept as sent: its strict read refuses it, and the link closes `bad-shape`.
- **`wire::again::ask(flags, body, out)`** walks an `ASK`'s body in SHAPES 7.5's field order (fields 1 to 8, then 19, then 9 to 13, as the strict read reads them, since S3c) and writes its legal form into `out`: each `varint`, in any form of 1 to 10 bytes that says a number below 2^64, as its shortest form; each `text` and `bytes` with its length so; a float (tag 6) that holds a whole number of `i32` other than -0 as tag 5 with that number; a NaN in any bits as `0x7FF8000000000000`; every other byte as it stands. It refuses by name, as the strict read names it, what has no single meaning: a `varint` of 2^64 or more, or longer than 10 bytes (`BigVarint`); a tag 5 past `i32` (`IntTooBig`); value tag 0 (`BadTag`), and a value tag of 11 and up whose body is there (`MustUnderstand`, as SHAPES 11.2 has `wire`'s strict read name it, its length read in any form and its body's bytes past the end `PastEnd`); an unknown ask kind (`BadCode`), item kind (`BadKind`, or `MustUnderstand` for change type 3), guard (`BadGuard`) or step tag (`BadStep`); a value nested deeper than 60 (`TooDeep`), so its walk's depth is bounded; and bytes that end too soon (`PastEnd`). A key named twice is found by the strict read of what it writes, which compares keys in their legal form, so a key written twice with a long length is found too. Every other fault (a count, a field that must be 0, a text that is not UTF-8, bytes after the end) stays in what it writes, for the strict read to refuse. A body in its legal form comes out the same, byte for byte, and what comes out is never longer than what went in. *As built at S3c:* field 19, the call id, is read as every `varint` is, in any form of 1 to 10 bytes below 2^64, and written in its shortest form, in every ask kind; a call id of 2^64 or more is `BigVarint`, as for any field. A call id the strict read refuses by its value (0 on a write or a call, `BadCount`; not 0 on a hint, `NotZero`) stays in what it writes, as a count does, for the strict read to name. Its golden files are `again-*.txt` and `bad-again-*.txt` in `crates/wire/golden/`, read by `crates/wire/tests/again.rs`; each that holds an `ASK` holds its field 19, and `again-long-call-id*` and `bad-again-call-id-*` hold a long call id and one too big.
- **What goes on at S3a.** An `ASK`'s legal body is kept for the step: `route.rs` takes it at S3b, and `Node::asks` shows it to the tables. An `ANSWER` on a member link is read and left for `relay.rs` (S3b). A `PING` changes nothing yet. `SUB` and `END` are read strictly and then dropped: they are held for S3f, which hands them to `flow`, and no world sends one before S4.
- **A close.** `out.closed` gets the link and its code, and the link leaves Node's table. Slice 1 has no message that carries the code to the peer (SHAPES 7.3 draws none), so the caller ends the link and keeps the code for its log. The codes are SHAPES 11.7's: `bad-shape` 5, `ended` 102, `wrong-project` 123.
- **The frame sealer** (`cluster-version.1`): one function in `link.rs` seals every frame Node makes, with Node's version, 1, in its header. At S3a its one caller is `Node::hello`. Off (N6), it writes version 0.

**As built at S3f**, before its code and before its first run, in `kernel/src/live.rs`, with changes in `node.rs`, `line.rs`, `link.rs`, `route.rs` and `tape.rs`. Each line is a builder's pick (V5-40) unless it says it is open (7.2). Where this page and `flow`'s door as built disagree, the door is followed, since it is the code `flow`'s reviews held; each such place is named.
- **One `flow::Links`** (pick 19). Node makes it in `Node::new`, with `NodeOpts::dials`, a new field: the world gives `flow::Dials::default()`, and a test gives a small ring, queue or part cap to reach a drop or a close in a few rows. The kernel crate gains `flow` as its third dependency (crates/kernel/DESIGN.md 1.2). Each group of a resource Node opens is a `flow` group at the open: `GroupNo { res: the resource's number, group }`, its slots 4,096 and its resource the resource's id. A life opens fewer than 2^32 resources, and Node panics past that. A close leaves the two `flow` groups as they are, since `flow`'s door has no input that drops a group: their subscriptions stay until their links go down, and their rings keep their bytes (7.2). No later `Applied` comes for them, and a number is never used twice in a life, so a later open of the same name makes new groups.
- **`Applied`.** After each `Fact::Apply` is applied by its group, Node gives `flow` `Applied { batch: the entry's bytes, applied: its index, checked: None }`, Raft's own entries too, as empty bytes. The kernel's apply does not hand out the mark of its strict read, so `flow` reads each batch again: a cost, not a result, and a later cut (1b).
- **`Loaded`** (`subscribe.4`'s Node half, N17). Node gives it once a life for each group, once the group has applied the index the life's first `Committed` for it named: at the open and at a restart, the entries committed before it. A group whose log is empty is loaded at its first `Committed { index: 0 }`. The first `Committed`, and not the last, so a busy group whose commit runs ahead is loaded all the same. Its slots are the group's half (2.4), each with its sequence from `Group::table`. Off (N17), `Loaded` goes at the open, before any entry is applied, so a `SUB` is served from a fold that has not loaded.
- **A `SUB` or an `END` on a link** (2.11 item 5). `link.rs` keeps them, read strictly, among the asks in the frame's order, and `route.rs` hands each to `flow` where it comes: a `SUB` with `GroupNo { res: the number of the resource its field 2 names, group: its field 5 }`, and a resource not open as number 0, which names no `flow` group, so `flow` ends the `SUB` `retry`. A `SUB` naming group 2 or higher of an open resource names no `flow` group either, since each resource has groups 0 and 1 alone, so it ends `retry` too. A member link's `SUB` goes so too. The link is `LinkId { no: the link's number, local: false }`.
- **Call 3, a local subscription** (E9, pick 20). Its message is read strictly by its verb (`wire::flow::sub` or `wire::flow::end`); one that does not read is the caller's fault, a panic after its record, as call 6's operands. One that is not one `SUB` or `END` message by its length (SHAPES 7.2's length field) panics before its record, since the tape could not read it, as a `Frame` that is not one frame does. It goes to `flow` on `LinkId { no: 0, local: true }`. The call carries its link (SHAPES 10.1, TE2's kind 19), and Node takes local link 0 alone, as SHAPES 10.1 says of slice 1 and the table above draws: a call 3 that names any other link is the caller's fault, a panic after its record, as a message that does not read, since the tape reads any link. *Since S3f's review*, this stricter reading: an item of kind 1 or 11 (SHAPES 10.3) carries the sub number and no link, so readers on two local links with one sub number would get items the main thread could not tell apart (7.2). As first built at S3f, Node took any link here. `out.line` is 0: what the call comes to comes up as items at the next take, a refusal as kind 11. SHAPES 10.1 says the call comes out as "a sub number, or a code"; this reads both as coming up as items (asked of the design lane, 7.2).
- **Items 1 and 11** (E9; SHAPES 10.3). A `Batch` effect: Node copies the batch at once, by `Links::batch`, into a kind 1 item, one batch an item: the sub number `varint`, the group (18 bytes), then the batch's bytes (SHAPES 5.3). A `Past` effect: the bytes that `Past` fed, so. An `Ended` effect: a kind 11 item, the sub number `varint`, then the `END` body (`wire::flow::put_end` less its 6-byte head, with field 4's places for `expired`). They wait in the order they came, and a take gathers them after the notices (kind 7) and before the kind 10 items (pick 16; the answers, kind 9, come before them with S5a). They wake the main thread as other items do. `subscribe.6`'s Node half (N18): off, Node keeps the ring's place and copies the batch at the take, so a batch the ring dropped meanwhile is lost.
- **Pictures** (`NeedPicture`). Node walks `Group::rows` of the group into `Links::picture` in the same step, until a row says the picture takes no more, then ends it. For a partition's `SUB` and a one-time read it walks the whole group, and `flow` keeps the partition's rows (`Picture::row`): the same picture, at the cost of a walk of the group, where the table above says one partition; a walk of one partition comes with S6's read form 3 (7.2).
- **The log read** (V5-49 item 4). In 1a the log is outside the kernel, in the world's Raft node (in 1b the journal, which the shell reads), so Node cannot read it inside a step. A new input brings it: `NodeIn::Log { link, sub, read }`, `read` being `LogRead::From { first, cut }`, the log's first kept index and each slot's position at the cut as `(slot, sequence)` pairs, or `LogRead::Past { index, batch, chain }`, one committed entry, its bytes (empty for Raft's own) and its batch's chain number in the stand-in journal. Each goes on the tape as kind 21 before Node steps on it, a `Past`'s batch by journal pointer, count 1, or count 0 with a first chain number of 0 for an entry with no batch: `input-recorder.3`'s second site, which off puts the bytes whole after the pointer, as the first. A cut whose slots do not rise or pass 4,095 panics before its record, since the tape could not read it (R1b), as a `Frame` that is not one frame does. Then it goes to `flow` on the local link as `LogFrom` or `Past`.
- **The feeds.** Node keeps a feed for each local reader `flow` needs the log for, by its link and sub number: its resource and group, `to`, the next index `flow` takes (none before a `LogFrom`), and whether a `LogFrom` is owed. It follows `flow`'s own feed as the client page's 2.10 (F2's picks 4, 5 and 7) draws it: a `NeedLog` makes the feed, or raises its `to`, and owes a `LogFrom`; a `LogFrom` pays it, and sets the next index to `first` when none is set or `first` is past it; a `Past` at the next index moves it on by one; the feed ends when the next index reaches `to` (`flow`'s join), at an `Ended` for its number, at a `SUB` or `END` for its number, and at its resource's close. `Node::feeds()`, a view, gives each feed, so the world gives a `LogFrom` when one is owed, and else each `Past` from the next index up to `to`. The table above says Node answers a `NeedLog` "at once"; in 1a that is read as: the world answers it with its next inputs to that Node, before any other. A `NeedLog` comes from any step, and the world reads the view after the step, so every effect of the step is read before the answer, as above. Pacing the `Past`s under `Dials::past_cap` is the world's in 1a, since one `Past` is one step: the world gives at most `past_cap` bytes of `Past` in a row before it gives any other input (S4). A `LogFrom` or `Past` for a feed Node does not hold is passed over after its record and never reaches `flow`, so a resource's feeds end at its close.
- **Faults.** `flow`'s `Fault` effect is kept in a view, `Node::faults()`: the group, the cause, and whether it came after an `Applied`, Node's own bug, the group serving no more, or after a `LogFrom` or `Past`, a fault of the log, that reader alone ended `retry` with its kind 11 item up. Node does not panic on it: what `flow` ended is ended, and the world's monitor reads the view (S4). *Found at S3f's review:* a fault after an `Applied` is reachable, not only Node's own bug. A leader applies its own batches from its tail rows (crates/kernel/DESIGN.md 2.6, `apply(e)`) and does not read the bytes Raft hands back, where a follower reads them in its apply and a wrong checksum faults the kernel first (`batch-checksum.1`). So on a leader `flow`'s strict read is the only check of the applied bytes. An entry whose bytes differ from what the leader sealed (damaged on the way through the world's Raft log or its storage) applies in the kernel from its rows and faults in `flow`: every subscription of the group ends `retry`, the group serves no more in this life, and the kernel goes on applying. Node keeps the fault in `Node::faults()`, not as one of the log, and does not panic; from S4 the world's monitor fails the seed on it. The table above says Node "logs" it; the kernel has no log, and the view is its log. No field of `NodeOut` changes, so the digest's fold stays RECORDER 2.4's (as built at R3).
- **Frames.** At the step's end Node calls `Links::seal`. For each `Frame` effect on a link that is up, `flow`'s pieces go after Node's own messages in that link's frame (`Effects::put_frame`), or in a new frame of their own when the two would pass the frame's cap of 2^22 bytes of body. The one sealer still seals every frame Node makes (`link::seal`, `cluster-version.1`), now with `flow`'s splices, so the frame's checksum takes each shared part at its place. `NodeOut::frames` holds whole frames, so Node then copies each shared part into its gap: a copy in 1a, where 1b's link threads write the parts in place. A `Frame` effect on a link no longer up is dropped. S3f's review found this guard changes no answer: every close gives `flow` `Down` before the seal (a `LinkDown` at once, Node's own closes at the top of the flush, `flow`'s `Close` after the frames), so `flow` holds no frame for a link Node has closed. The guard stays, so a later close that forgot its `Down` would send nothing on a link that is gone.
- **`Close`** (`subscribe.31`'s Node half). `flow`'s `Close` closes the link `backpressure` (72): it leaves Node's table, `out.closed` gets it, and `flow` gets `Down`. The frame `flow` gave before it, which holds each `END backpressure`, is in `out.frames` of the same step, so the caller sends a step's frames before it closes the step's links. Every other close of Node's (`bad-shape`, `ended`, `wrong-project`) and each `LinkDown` gives `flow` `Down` too. The relays of a closed client link end after the flush (`Relays::ended`, which ran before the frames went out until S3f), so a link `flow`'s `Close` closes in the flush ends its relay entries in the same step, as every other close does. This half has no switch: `flow`'s two sites of `subscribe.31` share its id, and switched off together they never close a link, so a switch would hide this half (pick 23). N-flow's row holds it (4.3).
- **`Sent`.** `NodeIn::Sent`'s count is of the bytes of `NodeOut::frames` on that link, in the order handed out; Node's `HELLO`, which the link layer sends from the view, is not among them. Node keeps, for each link, where `flow`'s bytes lie in that run of bytes, and gives `flow` `Sent` with the share of the count that falls on them, so `flow` counts only its own (`Effects::frame_len`). The part of a count past what was handed out is passed over: the count is cut at what was handed, so the next frame's bytes are counted from its own start.
- **`subscribe.4`, `.6` and `.31` are the client page's ids** (its 4.2). N17 and N18 are Node's halves of the first two (pick 23), each caught when `flow`'s half is too; switched off, an id turns off both crates' sites at once, so each bite test reaches only Node's site: N17's a state-mode `SUB`, where `flow`'s site of `subscribe.4` is the log mode's, and N18's a reader that is its group's first member, where `flow`'s site of `subscribe.6` skips the last.

### 2.12 `#sessions`: the leader's half

The client registers and renews its lease row (the client page 2.7, `presence-rows.1`); a server life does too (pick 14). Node's half, `sessions.rs`:
1. **Lease table**: per `#sessions` group held, per lease row, its version and the writer time of the batch that last wrote it (SHAPES 5.3 field 6); rebuilt by replay.
2. **End**: that writer time + `session.ms` (10 s, *checked: API 9*); it lapses once the writer time this copy would stamp passes it (`writer-time.6`).
3. **Lapse writer** (`presence-rows.2`): at each `Tick`, a copy leading a `#sessions` group writes each due lapse as an entry, a remove guarded at the version held, so a renew committed first wins *(reasoned)*. A new leader lapses nothing until `election.ms` after its gain (`presence-rows.3`).
4. **Its stream**: an id given at start, bit 63 clear, never registered; numbers from 1 a slot, the number before the highest answered, so never past the high mark (`stream-numbers.4`); an unanswered remove is made again while due *(reasoned)*.
5. **A lapse commits** (`client-sessions.5`, `.9`): on applying a lease row's remove, Node feeds every other group it holds a door input naming the session; that group's judge then answers its attempts `unknown`. Fed only from an applied entry. `#sessions`' own groups need none: after its register a session's only attempt there is a renew guarded at a version, which meets `conflict` once the lapse removed the row, and a copy of the register is a repeat, never applied again (`stream-numbers.7`, `.8`) *(reasoned)*. Bit-63 streams have no lease and skip the check *(reasoned)*.
6. **Run streams and the slot leader's stream** (`stream-numbers.15`, `.12`) are neither a session nor bit 63. `client-sessions.5` binds an attempt to "its session", and `stream-numbers.1` counts a run and a server's own code as writers beside a session, so which lease binds them is open (7.2).

The door input and the judge's check are a kernel step (S0.2). **Gates**: the owed client model and `#sessions` majority model (slices.json); if the first fails, a leader waits for `#sessions`' commit (a kernel change); if the second, only the client's send changes.

---

## 3. Bytes

**Read and written**: SHAPES 1, 2, 4, 5.3, 7.1 to 7.3, 7.5, 7.6, 10.1 to 10.3, 10.6, 10.7; section 8 none (E7).

**Draft edits, stage 0 (S0.1)**; a draft changes with no card (SHAPES 0).
- **E1, 10.3 kind 9 "answers"**: an own ask's link and ask number, or a call's and the write's number in the run; then an `ANSWER` body.
- **E2, 10.2**: each change carries its number in the run, a `varint` from 1.
- **E3, 10.2**: a root call's end has group "none", 18 zero bytes; Node answers it at once.
- **E4, 10.1 call 1**: its buffer holds hand-ins and own asks (a local link number, an `ASK` body).
- **E5, call 8 "open or close a resource"; kind 10 "opened"**: resource number, id, layout as slot runs, row count.
- **E6, call 6, five forms**: (1) by key: row number, version, bytes; (2) by number: the place's key, there or not, then version and bytes if there; (3) a pass from a cursor, optionally one partition, giving the next cursor; (4) a count; (5) marks: a reader's 51-bit name part in, its streams out as (output slot, stream, applied mark), the deriver page's form, each mark as it stands at the call, not as of the last take.
- **E7, section 8 and 11.8**: settings, slot table and group record rows move to slice 2; selector kind 9 "first slice 2".
- **E8, 7.5 kind 5 and field 12, the open's check.** *Ask*: kind 5 (a hint), flag bit 0, field 4 (name, protocol version, incarnation 0 at first contact); fields 3, 6, 7, 10, 13 zero; field 5 the session; field 12 two counts of 0. *Answer*: done, flag bit 1, field 12: (1) resource id `id16`; (2) protocol version `u8`; (3) home group incarnation `varint`; (4) methods: a `varint` count, 0 until `methods.6` (slice 4); (5) layout: `varint` count of runs, each a section 8 slot table run (first slot `u16`, length `varint`, group `u16`, the slot's version as four zero bytes until question 13); (6) groups: `varint` count, each as section 8's group record (group `u16`, incarnation `varint`, `varint` member count, each peer id `u64`, member id `id16`, address `text`), then the leader hint, a member index `u8`, 255 none. Only an `ANSWER` carries it, to a hint or a write that carried the check: no check rides a `SUB` in slice 1, and a `SUB` with one does not decode (`links.3`). *A failed check* (a name not held, a version not spoken, another incarnation) answers `wrong-cluster` (124; API 8: a peer of another resource), bit 1 clear, and the ask goes no further; in slice 1, with one version and no incarnation raised (`meta-directory.2` is slice 2's), only a script fails one *(reasoned)*. About 250 bytes for two groups of three *(arithmetic, 8-byte addresses)*, once a link a resource; it stays after slice 2 (BUILD 3.2 guard 2).
- **E9, call 3; 10.3**: call 3 is slice 1's for a local subscriber: `SUB` mode 2, selector 1, from a cursor, on local link 0. Kind 1 gains the sub number first; new kind 11 "a subscription ended": sub number, `END` body. No rule's slice changes.
- **E10, 10.6 field 5**: with bit 2, zero bytes say the row was not there.
- **E11, 1 and 4, the one legal form** (`links.5`, `links.3`): a long `varint`, and from B11 a float holding a whole `i32` other than -0 and a NaN in other bits than its one form, have one meaning in a form not legal: a leader encodes them again. An object naming a key twice and a tag 5 past ±2^31 have none: they do not decode.
- **E12, 10.3 kind 8**: also in slice 1, at a take something listens to whose window had nothing listening at any moment since the take before, in place of that window's notices (pick 24); the drop past a set size stays slice 2's (`row-store.8`).

**Open questions**: 26 closes with the client model's two resources on one link (only Node's answer site could move); 13 touches only E8's slot version.

---

## 4. Rules

### 4.1 The marker in TypeScript

One file, `client/src/rule.ts`, P6's form: two overload signatures *(checked: probes/p6/rule.ts:24-25)*, written three ways:

```ts
rule('open.6', () => { answerDestroyed(inFlight) })                     // block: off skips it
if (!rule('world.1', () => bound(name), true)) throw unbound(name)      // guard: off lets all through
const s = rule('stream-numbers.15', () => runs.newStream(), life.stream) // value: off gives the plain one
```

P6's header says `server/` *(checked: lines 18-19)*; it goes to `client/`, which both trees can import. `RULE_OFF` switches one id; `tools/rule-scan.mjs` reads `.ts` *(checked: line 88)*. A Rust half is planted through the WASM export `rule_off`, a TypeScript half through `switchOff`, each its own row (as DESIGN 4.4 joins plants); T4 counts the id once.

### 4.2 Ids held, with a switch, and their plants

A catch counts only on a seed green with no plant *(checked: the model's page)*. Rust sites in `kernel/src/`, TypeScript in `server/`.

| Plant | Id | Site: off form | Config, case | Table; seeded catch |
|---|---|---|---|---|
| N1 | `route-forward.1` | `route.rs`: dropped, not refused | `leader` | N-route; `node-asks` |
| N2 | `route-forward.2` | `relay.rs`: `where` cleared | `leader`, transfer mid-write | N-relay; `frames` if reached |
| N3 | `route-forward.3` | `relay.rs`: `retry` | `methods`, leader dies after a forward | N-relay; none sure (reached since S3c's leader fact, 2.5) |
| N4 | `client-sessions.14` | `relay.rs`: forwarded again | `part` | N-relay; `frames` (sure since S3c's leader fact, 2.5) |
| N5 | `slot-table.3` | `route.rs`: refusal not sent | `base`, a failed guard | N-refuse; `node-asks` |
| N6 | `cluster-version.1` | `link.rs`: version 0 | `base` | N-frame; `frames` |
| N7, J13 | `main-wake.1` | `node.rs`: a wake with no take; `main.ts`: a take after hand-in | `base` | N-wake, J-turn; `turn` |
| N8 | `links.1` | `link.rs`: a link per resource | `base` | N-link; `frames` |
| N9 | `links.2` | `link.rs`: other project's `HELLO` taken | `base`, scripted | N-link; `world` |
| N10 | `links.3` | `link.rs`: a failed frame goes on | `base`, flipped byte | N-frame; `frames` |
| N11 | `links.5` | `link.rs`: a form with one meaning kept as sent | `base`, a long `varint`; from B11 a whole `i32` as a float, and a NaN in another form | N-frame; `frames` |
| N12 | `client-sessions.5` | the judge (asked), `sessions.rs`: attempt taken | `lapse` | N-sessions; `after-lapse` |
| N13 | `client-sessions.9` | `sessions.rs`: fed at the lease's end | `lapse` | N-sessions; `after-lapse` |
| N14 | `presence-rows.2` | `sessions.rs`: fed with no entry | `lapse` | N-sessions; `lapse-writer` |
| N15 | `presence-rows.3` | `sessions.rs`: no wait | `leader`, `#sessions`' | N-sessions; M-lease if reached |
| N16 | `writer-time.6` | `sessions.rs`: no end | `lapse` | N-sessions; `lapse-writer` |
| N17 | `subscribe.4` (Node's half) | `live.rs`: `Loaded` at the open | `base`, a `SUB` before the replay ends | N-flow; none sure (the deriver's call 3 subscribes from R4 on, but a `SUB` before the replay ends needs a restart, `crash`, so if reached *(reasoned)*) |
| N18 | `subscribe.6` (Node's half) | `live.rs`: the batch copied at the take | `base`, a small ring | N-flow; none sure (the deriver's call 3 reaches its site from R4 on, and with a small ring, `cut`, `cut-one` or `behind`, a batch the ring drops before the take can be lost, so if reached *(reasoned)*) |
| J1 | `methods.2` | `run.ts`: `ctx.at` the root | `methods`, path method | J-run; none sure |
| J2 | `methods.10` | `run.ts`: last writes dropped | `methods`, a throw | J-run; `run-writes` |
| J4 | `stream-numbers.15` | `run.ts`: the life's stream | `methods`, nested | J-run; `finish` (s13, `kag-c0`) |
| J5 | `open.1` | `open.ts`: always client | `base` | J-open; `finish` |
| J6 | `open.2` | `open.ts`: resolves at call 8 | `leader`, read after restart | J-open; `open` |
| J7 | `open.6` | `open.ts`: writes left waiting | `base`, `destroy()` | J-open; `finish` |
| J8 | `open.8` | `open.ts`: three voters | `solo` | J-open; `finish` |
| J10 | `world.1` | `open.ts`: unbound opens | `base` | J-open; `world` |
| J11 | `world.2` | `client/src/world.ts`: wall clock, `Math.random` | `base` | `same-bytes` (recorder) |
| J12 | `world.5` | `run.ts`: the same | `methods` | `same-bytes` |
| J3 | `writer-judging.10` (kernel's id) | `run.ts`: end before own asks answer | `methods`, `totals` | J-run; `run-writes` |
| J9 | `fault.1` (client's id) | `main.ts`: no boundary | `base`, a throw | J-turn; `turn` |

`links.2`, `.3`, `open.1`, `.2`, `.6`, `world.1`: this page's halves. **The 85 % line** *(counted)*: 26 switched ids, all with a table catch, 22 with a sure seeded catch and 2 if reached (N2, N15). A table counts as a named test (BUILD 2.5), as the deriver page counts. 85 % of 26 is 22.1: 23 *(arithmetic)*. At risk: N3 (s17 is K-b's alone, *checked: lead.rs:1097*) and J1. *Since S3's review* *(counted)*: until the fact that names the leader lands (2.5, asked of the design lane, needed before S4), no planned world forwards but after a scripted transfer, so N4's catch on `part` is not sure and N3's after a forward cannot be reached. So 21 have a sure seeded catch, 3 one if reached (N2, N4, N15) and 2 none sure (N3, J1): the line still holds by the tables, 26 of 26, but by seeded catches alone it needs two of the three reached. With the leader fact, N4's is sure again and the count is 22 as before. *Since S3c* *(counted; the seeded half reasoned)*: the leader fact is built (2.5, "The leader known"), so a follower whose Raft knows the leader forwards a client's copy with no transfer, and a planned world forwards on every config where clients write to followers, once S4's world gives fact 8 as SHAPES 10.4 says. So N4's catch on `part` is sure again, and N3's after a forward can be reached, though not sure, s17 being K-b's alone: 22 have a sure seeded catch, 2 one if reached (N2, N15) and 2 none sure (N3, J1), as before S3's review. The line holds by the tables, 26 of 26, and by seeded catches it needs one of the two reached.

*Since S3f* (2.11, as built at S3f): N17 and N18 are Node's halves of two of the client page's ids (pick 23), so they add no id to this page's 26 and none to the line above; each of `subscribe.4` and `subscribe.6` is caught when both its halves are. N17's site, where `Loaded` is given, is Node's half of `subscribe.1`, `.2`, `.4` and `.5` alike: no picture and no record goes before the fold is loaded, which `flow`'s own sites of those four ids lean on. It carries `.4`'s id alone, so switched off it turns off `flow`'s `.4` site too, and N17's bite reaches it by a state-mode `SUB` (2.11) *(found at S3f's review)*. `subscribe.31`'s Node half, the close on `flow`'s `Close`, has no switch (4.3).

### 4.3 Ids held without a switch

`system-resources.1` (2.4); `cluster-version.4` (one format; the version record is slice 2's); `fold-all.6` (wall 2; J-backing reads a row twice, wants two objects); `spawn.1` (1b). Halves of the client page's: `whole-hold.1`, `hold.1`, `fold-all.4`; since S3f `subscribe.31`'s, the close on `flow`'s `Close`, held by N-flow's row with no switch, since a switch of the id turns off `flow`'s two sites too and no close comes at all (2.11, as built at S3f).

### 4.4 The slice's T4 tally

Every slice-1 id once, with its counting page; split ids count where listed, caught when every half is.

| Page | Ids | Switched |
|---|---|---|
| Kernel (DESIGN 4) | `batch-checksum.1`; `client-sessions.7`; `fold-all.1` to `.3`; `judged-writes.1`, `.4`, `.6`; `record-key.1`; `row-store.1` to `.4`, `.9`; `row-version.1`; `shape-rule.3` (V5-50); `slot-sequence.1`; `slot-table.1`, `.2`; `stream-numbers.4` to `.9`, `.12`, `.13`, `.16`; `writer-judging.1` to `.5`, `.7`, `.9` to `.11`; `writer-time.3`; with no switch, 1b's (its 4.3): `raft-leader-transfer.2`, `writer-time.1`, `.2` (41) | 33 |
| This page | `client-sessions.5`, `.9`, `.14`; `cluster-version.1`, `.4`; `fold-all.6`; `links.1` to `.3`, `.5`; `main-wake.1`; `methods.2`, `.10`; `open.1`, `.2`, `.6`, `.8`; `presence-rows.2`, `.3`; `route-forward.1` to `.3`; `slot-table.3`; `spawn.1` (1b's, 4.3); `stream-numbers.15`; `system-resources.1`; `world.1`, `.2`, `.5`; `writer-time.6` (30) | 26 |
| Client (its 4.2) | `client-sessions.1`, `.2`; `commit-object.1`, `.2`; `connect.1` to `.3`, `.5`; `error-shape.1`, `.3`; `fault.1`; `fold-all.4`; `get.1`, `.2`; `hold.1`; `lens.1` to `.3`; `link-ends.1`, `.4`; `methods.1`; `positions.1`, `.2`; `presence-rows.1`; `route-smart.1`, `.2`; `selection.1` to `.5`; `stream-numbers.1` to `.3`, `.14`; every slice-1 `subscribe.*` id (26); `whole-hold.1`; `write-surface.1` to `.3`, `.10`, `.13` (67) | 56 (11 with none) |
| Deriver (its 4.1) | `derive-loop.1` to `.9`; `joined-slots.1`, `.2`; `srchi-marks.6`, `.9` to `.12`, `.14` (17) | 17 |
| Recorder (its 4.1) | `input-recorder.1` to `.3`, `.5` (1b's), `.6` (5) | 4 (5 by 1b) |
| `data` 5 | `data-backing.1` to `.6`; `data-lane.1` to `.3`; `data-store.2`, `.5` (11) | its suite |
| Slice 1b's page | `dir-lease.1` to `.18`; `journal.1` to `.9`, `.11`, `.12`, `.16` to `.18`; `link-pings.1`; `links.4`, `.6` to `.8` (37) | its own |
| Raft port | every slice-1 `raft-*` id but `raft-leader-transfer.2`; `learners.1`, `.2` (74) | etcd's tests |

282 ids *(counted: spec/ledger.json, slice 1; 278 before V5-49 moved `error-shape.3`, `selection.4` and `.5` here, and 281 before V5-50 added `shape-rule.3`)*. The slice's line, at S8: 85 % of the first five rows' switched ids, 116 of 136 *(arithmetic: 0.85 × 136 = 115.6; 115 of 135 before V5-50)*; each page also holds 85 % of its own.

---

## 5. Tests

### 5.1 Configurations: the one table

Every page's configurations; names unique, none a monitor's; all in the plant runner (gate 17).

| Config | What it adds | Page |
|---|---|---|
| `base` | Three servers; `orders`, `totals`, `#sessions`, `#groups`; two clients; the deriver; writes, a whole-resource link with a total, a method. Scripted once a seed: a flipped byte, another project's `HELLO`, a long `varint`, a key named twice, from B11 a whole `i32` as a float and a NaN in another form | here |
| `leader`, `part`, `twice` | A leader killed; a partition; a resend after `unknown` landing twice (BUILD 3.4) | here |
| `methods` | TEST-09's cases; nested calls; a root call | here |
| `solo` | One server, `listen: false`, app code in it: TEST-01's world | here |
| `slow`, `lapse` | A client stops reading; a client paused past `session.ms` | the client page 5.1 |
| `crash`, `two`, `cut`; scripts `tail-restart`, `many` | The deriver's server dies; two derivers; a small ring and a log cut past a paused deriver; K14; 257 writes | the deriver page 5.1 |
| `cut-one` | One deriver, the small ring and the log cut past it while it is paused: no twin's marks to jump to, so `derive-loop.8`'s stop is reached and its plant runs here | the deriver page 5.1 |
| `behind` | One deriver, the small ring, paused past the ring but not past the log: it reads the log and goes on with no stop (V5-49 item 4) | the deriver page 5.1 |
| `still` | One client, no chaos, 10,000 whole-row sets | the recorder page 5.4 |

### 5.2 Monitors

F-02, F-04, TEST-13 and the total are the client page's (5.1, 5.2); the deriver's and the tape's are on their pages. Every seed runs all. This page's:

| Monitor | Checks |
|---|---|
| `frames` | each frame decodes, passes its checksum, carries its sender's version, or its link closes; one member hop at most; one link a pair; `moved` has `where`; batches' records canonical |
| `node-asks` | each ask Node reads leaves as one answer or forward, answered back by the deadline |
| `turn` | a turn only after a take; no take without a wake; the last take empty; one hand-in |
| `open` | resolves after both groups are held and applied; role per resource |
| `world` | no unbound resource named; no other project served |
| `text-key` | two servers' app outputs byte-equal, unordered ones as sets (ROWSTORE 7) |
| `run-writes` | every write a run made committed once before `done` or `threw` |
| `after-lapse` | no attempt commits after its session's lapse; `unknown` for it only after |
| `lapse-writer` | each lapse one entry; a session paused past `session.ms` + `election.ms` lapses |
| `finish` | at the end: asks answered, runs ended, promises settled, copies at one index |
| reused | the model's `raft`, `rows`, `positions`; `judge`, `answers`, `calls`, `streams`, `order` if fed (7.2), never a plant's only catch |

### 5.3 Event tables

`kernel/tests/node.rs`: N-route, N-relay, N-refuse, N-wake, N-link, N-frame, N-flow (2.11), N-sessions (2.12, a renew racing a lapse). `server/test/`: J-turn, J-run, J-open (pick 22 too), J-backing (2.8 on a stub `Line`). The plants are 4.2's table.

As built at S3a: N-link and N-frame are in `kernel/tests/node.rs`, one input a row, with no world. N-frame takes its frames from `wire`'s golden files: each good link message and each refused one, put in a frame, on a client link and on a member link, and each frame file whole. Each of N6 and N8 to N11 is switched off in a copy of the test binary, which must fail (the kernel page's gate 10). The tape's tables are the recorder page's (its 5.2).

As built at S3b, before its first run: N-route, N-relay, N-refuse and N-wake are in `kernel/tests/node.rs`, one input a row, with no world, on a Node of three servers whose Raft facts the row hands in. N-route: a hint and a write with a passed check get field 12, a failed check gets `wrong-cluster` alone, a write at the leader is answered at its commit with its batch proposed once its step ends, writes to both groups, a call dropped. N-relay: a client's write forwarded once with Node's own ask number and the deadline kept, the leader's answer back with the client's ask number, a relayed `moved` keeping its `where`, an entry's deadline answered `unknown`, a relayed refusal passed back and never forwarded again, a late answer dropped, a client link gone. N-refuse: no leader known gives `no-leader` at once, a relayed copy not led here gives `moved` or `no-leader`, a `conflict` and an `absent-row` sent, the left-out write sent as `bad-shape` (*since B11c's fixes:* on a session's first send only; a resend's and a marked write's get no answer, and the kernel's own `bad-shape` below bytes goes out as itself), a `gap`, a loss's `unknown` and a drop's `moved` to the target. N-wake: a wake when an item waits and the main thread has taken, none again before a take, none at a take, the take's order (kind 3, then 7, then 10), an empty take, a buffer too small for the next item; and the calls: reads by key and by number as of the last take, a read too big for its buffer, a listen's bytes at the take after the next, an open's number and a close's, and their caller's faults. Each of N1 to N5 and N7 is switched off in a copy of the test binary, which must fail.

Two Nodes, each with its own tape, carry a relayed write and its answer end to end in their own bytes: a client's write to the one that does not lead is forwarded on its member link to the one that does, judged and committed there, and its answer comes back to the client under the client's own ask number (`n_relay_two_nodes_carry_a_write_and_its_answer_end_to_end`, after S3b's first commit). It is the one row with more than one Node until the world (S4).

*Added at S3's review* (r01 to r21, in the same file, each failing with its plant): the forwarded copy byte for byte but fields 1, 3 and 4 (r01; since S3c with a call id of two bytes in field 19, which goes on as it came); a close drops its relays with no answer (r02); the leader known after a relayed `moved` that follows a gain (r03), one naming this server before its gain (r21), one naming no server of the cluster (r17), and a drop naming no target after one that named it (r14); an answer ends only its own link's entry (r04); slots 2,047 and 2,048 go to groups 0 and 1 (r05); a relayed `wrong-cluster` back without field 12 (r06); a batch carries the last tick's wall clock (r07); an apply's notice (r08), a loss's kind 3 item with the term it led in (r09) and a resource held and applied alone (r13) each wake the main thread; a row of group 1 read by key and by number (r10), a read that just fits (r11), a listen switching both groups (r18); answers past the frame's cap in more frames (r15); a copy too big to forward refused at once (r19), the leader's member link kept up (r19b), a relayed answer too big to pass back sent as `unknown` (r19c); a deadline made before the first tick (r20). N-wake gains a row of the calls' caller's faults, each a panic after its record, and the tape's tables one of the digest's folds of frames, proposals and filled bytes.

*Added at S3c* (r22 to r28, in the same file, each failing with a plant of the code it covers): a follower forwards a client's copy to the leader fact 8 names, with no transfer (r22); fact 8 with none answers `no-leader` (r23); fact 8 naming this server, before its gain and while it leads (r24); fact 8, then a relayed `moved`, which goes back and leaves Raft's leader (r25); a follower's field 12 names the leader fact 8 names (r26); while this copy leads, fact 8 naming another server is the leader known after the `Lost`, and a later one of none clears it (r27); and fact 8's two faults, each a panic after its record (r28). The tape's table gains `tape-raft-leader`'s row (the recorder page 5.2).

*As built at S3f*, before its first run: N-flow is in `kernel/tests/node.rs`, one input a row, with no world, on the cluster of three, each group fed its facts by the row. Its rows: a client's whole `SUB` before the group is loaded ends `retry` (N17's row), and after it gets its picture, then each applied batch as a `DELTA`, in frames of version 1 whose checksum holds with `flow`'s shared parts in place, beside Node's own answers in one frame; a `SUB` of a resource not open ends `retry`; an `END` stops the `DELTA`s; a partition's picture holds only its partition's rows, and a one-time read ends `ended` after its picture; a link down drops its subscriptions; a queue past its cap closes the link `backpressure` after the frame that holds each `END backpressure` (`subscribe.31`'s Node half); `Sent` gives `flow` only its share of the bytes. On the local link (call 3): a log reader from now gets each later batch as a kind 1 item, whole and in order, and Raft's own empty entry gives none; a reader that is its group's first member gets every batch though a small ring drops them before the take (N18's row); an `END` stops them, and a call 3 that does not read panics after its record. Below the ring: a reader is fed the log through `Node::feeds()`, `LogFrom` then each `Past`, its batches up as kind 1 items, and then joins the ring; a log cut past the reader's place ends it `expired` as kind 11; a `Past` past the next index ends it `retry`; a `Past` that does not read is a fault of the log in `Node::faults()`, the reader ended `retry`. Each of N17 and N18 is switched off in a copy of the test binary, which must fail, and N6's copy is run again, since the sealer now takes splices. The tape's table gains the four rows of kind 21 (`tape-log-*`), a `Past`'s batch by pointer, with `input-recorder.3` switched off in a copy that must fail on them, and a cut out of order panics before its record.

### 5.4 Pins

**Counted** (slices.json's bars *(checked)*, read by `turn`): a plain write makes no crossing; one wake a step at most, takes stop at the first empty one; unlistened notices hold flags, row and version only; and *(reasoned)* one hand-in a turn, no `SUB` from a server's `connect()`, no JavaScript for a lapse. **Timed**: TEST-01 on `solo` as V5-31 reads it (a fresh world at most 5 ms at p99; 200 seeds at most 1 s); `base`'s recorded.

### 5.5 Gates

DESIGN 5.4's twelve; the client page's are 18 to 21, the recorder page's 22 to 26, the deriver page's 27 on.

13. `node tools/line-check.mjs` ends `ok line-check`: `server/line.ts`'s calls are SHAPES 10.1's, as 2.6's sketch draws them. The file declares `Line` once, in code, as `export interface Line {` with no `extends`; each method stands alone on its line, with no comment after it, tagged `// N: <the call's name in 10.1>:` above it; the methods are 2.6's, each with 2.6's number and the same signature, one a line in the sketch too; every call of 10.1 is a method but call 4, left to 1b, whose name in 10.1 the check also holds; every row of 10.1's table starts with a plain number; `ReadQuery`'s forms are call 6's five, in its order. The file asks the type check to hold the rest: `Line`'s keys are those methods wherever an interface adds to it, `installLine` takes a `Line` and `line()` gives one, nothing more. Its `--selftest` ends ok, and each plant fails for its own reason; forms that differ only in spacing or case pass.
14. `node tools/walls.mjs` ends `ok walls`: walls 1 to 4, wall 3 by the `clock-lint`. Its `--selftest` ends ok. What it reads: every file of `server/` and `client/`. Each is `.ts`, `.json` or `.md`; none is a link, hidden or in a `node_modules` folder (in `world/` too, so the type check and the tests miss nothing). Each import names one plain string: a relative path with no `\`, `%`, `?` or `#` that lands in `server/` or `client/`, a Node built-in, or `data`; only wall 2's exceptions land elsewhere. No `import()` or `require()` takes a path made at run time. No file but `line.ts` names a loader (`Worker`, `SharedWorker`, `importScripts`, `createRequire`, `getBuiltinModule`, `dlopen`, or `process`'s `binding`, `_linkedBinding` and `mainModule`); `globalThis`, `global`, `self`, `window` and `process` are used only as `X.<name>`, and a built-in taken whole or by default only so. A name taken in an import counts as a name named. In `server/` but its `test/` folders these are wall 2's, elsewhere what it reads. Wall 1 also holds that no file but a test imports a `test/` folder: tests are the world's own. Wall 2 is read so: in `server/` but its `test/` folders, no file but `line.ts` puts a line in place (`installLine`, `uninstallLine`, by name or by taking `line.ts` whole) or loads native code (a `.node` or `.wasm` file, a path into `crates/`, a loader), and no file but `backing.ts` imports `data`: the package, a path that leaves the repo, or a client file that re-exports a name of `data`'s the server file takes (by `export ... from`, `export *`, an export list or `export default`). Wall 4 is read so: no other file names `worldOn`, and in the three that may it is only called or imported; `binds`, the open's binding check, is named only in `world.ts` and `server/open.ts`; no file takes `world.ts` whole (`import * as`, `import()`, `export *`, as types too) or takes its `install` or `uninstall`, the three that ask included; `world/` and every `test/` folder are left out.
15. `node tools/typecheck.mjs server world` ends `ok typecheck`: the client page's tool (its gate 18), strict, each folder by its own `tsconfig.json`, every `.ts` file in it, sub-folders too. With it, `node --test --experimental-strip-types 'server/**/*.test.ts' 'world/**/*.test.ts'` ends with no failure.
16. From S4: `node world/run.ts --config base --seeds 1..200` ends `ok world`, and again with the same trace hashes (TEST-02).
17. From S4: `RULE_OFF=<id>[:rust|:ts] node world/run.ts --plant <config>` turns red at the first catch, for each id or half a diff adds or moves.

---

## 6. Order of work

| Step | Commit | Green | Lines *(a guess)* | Waits on |
|---|---|---|---|---|
| S0.1 | SHAPES E1 to E12 | `ledger-gate` | text | nothing |
| S0.2 | Asks of DESIGN before S3: Node's shape and files, the `flow` edge, `GroupOpts`' slots, call 6, bit 2, the lapse step, D2, `slot-table.2`'s site, `wire`'s re-encoding read (2.11), kind 8 at a take whose window had nothing listening at any moment (pick 24). S3, S3f, S5b, S6 keep DESIGN's gates 1 to 12 | nothing yet | text | nothing |
| S1 | `server/`, `world/`, `Line` | gates 13 to 15 | 300 | the client page's C1; the recorder page's R2 (gate 14's clock lint) |
| S2 | `Exec::step` with `Start` | gates 5, 6; a toy outside step | 250 | nothing |
| S3 | Node: the tape from its first write, links, frames, routing, relays, wake, calls 2, 6, 7, 8; N1 to N11 | N-route to N-frame | 1,300 | S0.2; the recorder page's R1 |
| S3f | Node with `flow`, call 3, kinds 1, 11; a partition's picture and the log feed (`NeedLog`, `Past`; V5-49 items 3, 4) | N-flow | 550 | S3; the client page's F1, F2 |
| S4 | The world, writes only; `solo` | 200 `base`, `solo` seeds green; gates 16, 17 | 1,500 | S2, S3 |
| S5 | The turn and the open; J5 to J11, J13 | J-turn, J-open; counted pins | 700 | S4 |
| S5a | Own asks, kind 9 (E1, E4), on the life's session id | own asks on `base` | 300 | S5; the client page's C4 (an id, not a committed lease: its pick 13) |
| S5b | `#sessions`' leader half; a life's register and renew (pick 14); N12 to N16 | N-sessions; `lapse` | 400 | S5a; the client page's C7; the kernel's lapse step; the two owed models |
| S6 | The backing, calls 6, 7 | J-backing; `text-key` | 600 | `data` 5 on a passed Runtime; the kernel's kind 8 (pick 24) |
| S7 | The method; J1 to J4, J12 | J-run; `methods` | 800 | S5a; D1, D2 (D3); card 0009 |
| S8 | 1,000 seeds a config, every page's monitors and plants; T4; TEST-01 | all green; 23 of 26 | 700 | the sibling pages |

About 7,400 lines *(a guess)*. S2 is built (2.1). S5a frees the deriver page's R4 and the recorder page's R7 from stage D.

S3 is built in two parts (2.5, as built at S3a). **S3a**: Node's types, the tape at its door (the recorder page's R3), links, frames and `wire`'s read that encodes again; N6, N8 to N11; N-link, N-frame and the tape's tables. **S3b**: routing, relays, the wake, calls 2, 6, 7 and 8 into groups, `GroupOpts`' slots and the Raft facts into groups; N1 to N5, N7; N-route, N-relay, N-refuse, N-wake. S3b waits on S3a. *Both are built* *(counted: `git show --numstat`, lines added)*. S3a, in three commits (`d8ad2ac`, `e89c02e`, `aa19c8d`): 1,190 lines of Rust source, 1,257 of tests and 1,175 of golden files. S3b, in three (`3cd6f92`, `6d74e2f`, `2ff2811`): 1,267 of source and 1,118 of tests. So S3 is about 2,460 lines of source and 2,375 of tests, against the guess of 1,300: about twice the guess in source alone. S3's review fixes add about 80 lines in source files (one unit test among them), 580 of tests and 87 of golden files. The guesses of the steps after S3 are not changed here; S4's count is read against them.

**S3c** brings S3 to v5 at `5bed1625`, merged in `c4dc5a7d`, which gave `wire` the ask's field 19 (the call id, V5-49 item 2), SHAPES 10.4 the Raft fact code 8 (the leader known) and the kernel the exact below-bytes refusal (V5-48). Its picks go on this page and the recorder page, each before its code and each "as built at S3c": Node's forward carries field 19 as it came, and `wire::again` reads it (2.5 step 6, 2.11); `wire::tape` reads and writes fact 8, and Node takes it, setting each group's leader known from it, so a follower forwards to the leader without a transfer it saw (2.5, "The leader known"; the recorder page 2.2); and the code Node answers for the kernel's `LEFT_OUT` stays `bad-shape` while the kernel page's 7.3 item 15 is with the owner (2.5, question 1). It waits on nothing but the merge.

---

## 7. Risks, open points and owner points

### 7.1 Risks

1. **The drain costs too much** (µs a step, *a guess*): skip it where every run waits on a fero promise; S4 measures.
2. **App code awaits something not fero's**: replay breaks; `finish` and TEST-02 see it.
3. **`Exec::step` moves P2's or the model's bytes**: gates 5, 6. **Two pages share `client/`**: gate 14 and the J tables run on a change to either.
4. **Stand-ins**: `NodeIn::Raft` and tape kind 18, DESIGN pick 1's exception, count in slice 1's stand-in count, 0 at its end (BUILD 3.2 guard 3).
5. **A lapse applied late on a restart**: the owed client model judges it (2.12).

### 7.2 Open points (the builder's, a line each in STATUS)

- The Raft drive: share `lead.rs`'s or copy it; S4, with DESIGN's builder.
- The plain model in this world: S4; if too dear, `judge` stays in the leader-path world.
- App code's client-role resource in a server process, over the line or a socket (`links.1`): with the client page by S5.
- A server's open outside a world throws until 1b.
- Lives (2.1, as built at S2): the world counts a life at each reset and restart it is told of, not by the starts given, since a crash between steps takes a start back after its restart ran. S4's `Start` export carries that life's number, for its seed (`world.2`) and the tape's header. A crash and its restart can fall inside one step, so the world keeps a tape a life. S4.
- Who dials a member link in 1b (2.11, as built at S3a): two servers that dial each other at once would each close a different link, since each keeps the newer. In 1a the world opens one link a pair. 1b's shell.
- Which lease binds a run stream and the slot leader's stream (2.12 item 6). Draft: the lease of the server life that runs them (API 7: a process has one session); a run stream's id must then name its life, since an `ASK` carries one id (7.5 field 5). Closes at S7, with stage D's D1 and D2.
- Who leads, as a follower learns it (2.5, as built at S3b). *Closed at S3c* (2.5, "The leader known"): SHAPES 10.4 gave tape kind 18 the fact code 8, the leader known, asked of the design lane on 2026-12-07 as a draft byte edit, the builder's (SHAPES 0; V5-40 item 5); `wire::tape` and Node take it, and a follower forwards to the leader its Raft knows, redirects to it and names it in field 12. Raft's word wins over a relayed `moved` or `no-leader` from the first fact 8 for a group in a life. What stays is S4's: its Raft drive gives fact 8 from `RawNode` whenever a copy's leader or term changes, without which a world forwards only after a scripted transfer, as at S3b.
- The bytes of the take's kind 3 and kind 7 items and of call 6's output (2.5, as built at S3b) are written from SHAPES 10.1's and 10.3's words in SHAPES' own encodings of their parts; SHAPES draws them in words only. They are a draft here until SHAPES takes them, with the world's reader at S4.
- The left-out write's code (2.5, as built at S3b). One word, `bad-shape`, for everything the judge leaves out, since Node reads only the kernel's code. And on a resend the judge leaves it out of the log, where `client-sessions.7` logs every refusal but a first send's: the kernel page's (its 7.2, open before slice 1's end; its 7.3 item 14's option A, built since B11b, leaves out no legal write, so only that log stays open). Until it closes the client reads a later copy's `bad-shape` as `unknown`. *Since S3c:* the code itself, for the one left-out write a conforming client sends, a field write below bytes by a name, is with the owner as the kernel page's 7.3 item 15, and Node keeps `bad-shape` until its answer. *Answered (V5-50), and read at the kernel's B11c fixes:* that write is no longer left out; the kernel answers it `bad-shape` and logs a resend's. What stays open is the code for what the judge still leaves out (2.5, "After the owner's answer"): no page names one, and a code users read is the owner's (the kernel page's 7.3 item 6). Until it is named, Node answers `LEFT_OUT` as `bad-shape` only on a session's first send, and gives a resend's and a marked write's no answer, so `slot-table.3` is not met for them. Closes with the owner's word on the code, before S5a sends the deriver's marked writes, or at M2, when the judge takes them.
- A call and a bare mark from a peer are read and dropped until S7 and M2 (2.5, as built at S3b), as a `SUB` is until S3f.
- A member link's `HELLO` is not checked against the cluster's list (2.11; found at S3's review): a peer that says it is a member is taken as one, by its member id, whether or not the list holds it. In 1a the world opens member links only between the servers it runs, so no seed meets it; 1b's shell checks the id against the dir's list before it hands Node the link.
- A closed resource's `flow` groups (2.11, as built at S3f): `flow`'s door has no input that drops a group, so at a close the two groups stay, with their subscriptions until their links go down and their rings' bytes, and a local reader of them waits until it ends. A later open of the name makes new groups, so nothing is served wrong. Asked of the link lane: an input that drops a group and ends each subscription of it, which Node gives at the close.
- What call 3 comes out as (2.11, as built at S3f): SHAPES 10.1 says "a sub number, or a code"; Node gives 0 and every outcome comes up as items (kind 1, kind 11). Asked of the design lane, with SHAPES 10.3's kind 1, which says "then batches" where Node puts one batch an item, and SHAPES 10.4's kind 21, which could say that a cut's slots rise, as `wire` reads them since R1b.
- Kinds 1 and 11 name no link (2.11, since S3f's review): an item carries the sub number alone, so Node takes call 3 on local link 0 alone, as SHAPES 10.1 says of slice 1, and any other link is the caller's fault. More than one local link would need the link in kinds 1 and 11 (SHAPES 10.3). Slice 1 needs one. Asked of the design lane, with the point above.
- A partition's picture walks the whole group (2.11, as built at S3f): `flow` keeps the partition's rows, so the picture is the same, but a walk costs the group's rows, not the partition's. Closes with S6's read form 3, a walk of one partition.
- The log read's pacing and "at once" (2.11, as built at S3f): in 1a the world answers a `NeedLog` with its next inputs and paces the `Past`s under `Dials::past_cap`, from `Node::feeds()`. S4 builds it; 1b's shell reads the journal so.

### 7.3 Owner points (V5-40)

None of this page's own. One of the kernel page's bears on Node: which code Node answers for the kernel's `LEFT_OUT`, a field write below bytes (crates/kernel/DESIGN.md 7.3 item 15). Node answers `bad-shape` until that card is answered (2.5); only `route.rs`'s one mapping line and its N-refuse row change then. *Answered (V5-50):* the kernel answers that write `bad-shape` itself. The code for what the judge still leaves out is the kernel page's 7.3 item 6, the owner's; until it is named Node reads it as 2.5 says, "After the owner's answer". B5 is pick 24 (2.8; about 150 kernel lines, *a guess*), since `row-store.4`'s words ask for it and NOTES 42's argument fails for the kernel as built. The other ways, `row-store.8` whole in slice 1 or a late listener refused, moved a rule or made a limit users meet, and are not taken.

---

## Sources

BUILD, LAYERS 0.4, API 7 to 9, REQUIREMENTS (the `design` branch); SHAPES; ROWSTORE; NOTES 40 to 56; slices.json; the ledger; cards 0007, 0009; V5-31, V5-32, V5-42 to V5-44; DESIGN; `crates/kernel`, `crates/wire`, `crates/sim`, `crates/wasm`; P2; P6; `tools/rule-scan.mjs`; the model's page; the client, deriver and recorder pages; `data`'s `data-5` (BACKING, api/index.ts).

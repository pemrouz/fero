# The server: its design

How it came to be: [the page before 2026-12-23](https://github.com/pemrouz/fero/blob/06104b4d/server/DESIGN.md).

This page is the design of a fero server above its groups, and of the test world that runs whole servers and clients from a seed. A server has two halves. **Node**, the kernel's top object, takes one input a step, routes asks, relays answers and drives the groups. **The main thread** is where app code opens resources, reads rows and runs methods. Between them is **the line**, the boundary from Rust to JavaScript. Code cites this page by section, as "server/DESIGN.md 2.5".

What sits beside it has its own page:

- one group's judge, row store and apply: [crates/kernel/DESIGN.md](../crates/kernel/DESIGN.md);
- the client, its sessions, its codec and `flow`: [client/DESIGN.md](../client/DESIGN.md);
- the deriver: [derive/DESIGN.md](derive/DESIGN.md);
- a live process, its journal, links, kernel threads and addon: [SHELL.md](../spec/SHELL.md);
- the tape, its replays and the viewer: [RECORDER.md](../spec/RECORDER.md);
- groups that heal: [HEAL.md](../spec/HEAL.md); the full API: [SURFACE.md](../spec/SURFACE.md);
- the bytes: [SHAPES.md](../spec/SHAPES.md). A decision, "V5-n", is in [DECISIONS.md](../docs/DECISIONS.md).

Words used throughout:

- **Seed**: one run of the test world, every draw made from its number. **Configuration**: a kind of world (5.1). **Drain**: letting every waiting promise run before the world's next step (2.1).
- **Life**: a server or client process from its start to its stop or crash.
- **Layout**: a resource's groups, the slots each holds and its voters. **Copy**: one server's replica of a group.
- **Take**: brings items up the line. **Hand-in**: takes writes down. **Wake**: starts a **turn** of the main thread.
- **Run**: one execution of a method's handler. **Own ask**: an ask a server process makes itself, sent down the line.
- **Lapse**: the end of a session's lease, written in `#sessions`.
- **Plant**: a rule's marker switched off, or a mistake put in, to see a check go red. N1 to N18 are Node's plants, J1 to J15 the main thread's (4.2). **Half**: an id's sites in one language.
- **Node** is the kernel's object; **Node.js** is the JavaScript runtime.

## 1. Where it sits

The same server code runs in two places. **In the test world** one Node process runs a whole seed: a WASM build of Rust holds the clock, the network, the disks and each server's kernel, and TypeScript runs the servers' main threads and the clients, with no real clock, socket or disk. **Live**, each server is one process of the app. `crates/io` gives the kernel its threads, disk and sockets, and `crates/node` is the addon that carries the line ([SHELL.md](../spec/SHELL.md)). Only the object behind `Line` differs: `world/line.ts` over the WASM, or the addon.

| Path | Holds |
|---|---|
| `crates/kernel/src/` | `node.rs`, Node's step; `route.rs`, an ask's way; `relay.rs`, forwards; `link.rs`, links and frames; `line.rs`, the line's calls; `live.rs`, `flow`; `fresh.rs`, fresh points; `sessions.rs`, leases; `handoff.rs` and `hub.rs`, several threads; `consensus/`, Raft |
| `crates/sim/src/` | `exec.rs`, the executive; `full*.rs`, the world, its disk, threads, stand-in clients and monitors; `replay*.rs`, replays |
| `crates/wasm/src/` | the world as WASM: `full.rs`, `replay.rs`, `views.rs` |
| `server/` | `line.ts` and `calls.ts`, the line; `main.ts`, the turn; `items.ts`, a take's reader; `open.ts`, `fero()`; `backing.ts`, the seam to `data`; `shell.ts`, the live main thread; `shared.ts`, what a process shares among its opens; `cluster.ts`, a handle's `f.cluster` ([CLUSTER](../spec/CLUSTER.md) pick 9); `folder.ts`, a server's place in its project's folder; `signals.ts`, Ctrl-C; `config.ts`; `index.ts`, the package's entry; `handler/`, a method's run: its table (`methods.ts`), the run, its reads, what it is given (`given.ts`) and its hand-in's bytes (`hand.ts`); `derive/` |
| `world/` | test code, never shipped: the runner, the line over WASM, the client endpoints, the apps, the monitors |

#### Walls

`tools/walls.mjs` holds the TypeScript ones, under these numbers:

1. `server/` and `client/` never import `world/`, and `client/` never imports `server/`. Only a test imports a `test/` folder.
2. Only `server/line.ts` puts a line in place or loads native code, and only `server/test-world/` puts a test world's server in the addon's place, or loads WebAssembly. Only `server/index.ts` imports that folder. Only `server/backing.ts` imports `data`.
3. Only `client/src/world.ts` reads a clock, a random source or a timer (`tools/clock-lint.mjs`; [RECORDER.md](../spec/RECORDER.md) 2.9). `server/test-world/clock.ts` names the ones it replaces for an app's test. The runner in `world/` times itself, so the lint leaves `world/` out.
4. Only `client/src/world.ts`, `server/line.ts`, `server/open.ts` and `server/test-world/world.ts` ask whether a world is on.
5. An example imports only `node:` built-ins, `server/index.ts` and its own folder.
6. What `client/src/index.ts` reaches names no `node:` module and has no top-level `await`: a browser loads it.
7. In `client/src/`, only `data.ts` imports `data`, only `node.ts` imports a built-in (and `rule-env.ts`, for a runner), only `world.ts` names a socket, and nothing is weak ([client DESIGN](../client/DESIGN.md) 1).

In Rust, each crate's `tests/rules.rs` does. The kernel has no `std`, `unsafe`, clock or `usize`. It depends on `wire`, `rule`, `flow` and `raft` only, and only `src/consensus/` names `raft`. In `sim` only the files listed in `DRIVES_THE_KERNEL` may name `kernel` or `wire`. `crates/wasm` keeps its `unsafe` at its exports, each with its reason.

## 2. How it works

### 2.1 One seed, both halves

Rust owns the seed's order: ticks, chaos, messages, disks. JavaScript drives it, because Rust cannot wait for a promise inside a WASM call. `Exec::step()` runs to the next **outside step**, a point where JavaScript must act, and says which:

```rust
pub enum Outside { Start { server: u32 }, Turn { server: u32 }, Deliver { client: u32 }, ClientTick { client: u32 }, End }
```

#### A tick

Eight phases, always in this order: maybe crash a server; maybe cut a server's links; restart servers whose downtime is over; hand over the messages that are due; one draw that nothing reads (every kept trace hangs on it); tick each live server; tick each client; give a turn to each live server whose main thread is owed one, by a wake or because the time `Main.due()` named has come.

- **Start** is given once a server life: after the seed begins, and right after that server's restart, before the next restart or any message. A crash between steps takes back only a start not yet given.
- **End** is looked for only between ticks. It comes again if `step` is called again, so the heal moves the end by `set_chaos`.

#### A server in the world

- Servers are endpoints 0 up, then the clients. Server `s` has peer id `s + 1` and address `s<s>`.
- A **life** is 1 at the seed's start and one more at each restart. Each life gets a new Node, a new tape and a seed of its own, made from the world's seed, the server and the life (`life_seed_of`). So a replay can make the same Node again.
- A server is a list of kernel threads, each a Node with its own tape ([SHELL.md](../spec/SHELL.md) 2.15). `--threads one|group|shared2|shared3|shared4` picks the setting, `group` unless given. Threads run in a drawn order, may lag by draws, and hand-offs between them land after drawn delays.
- Each Node drives its own Raft over the world's disk ([SHELL.md](../spec/SHELL.md) 5.1). A row is written at once, its flush lands some ticks later, and a crash loses what no flush covered.
- In a server's tick: links left half open end; member messages lost by chaos go again; hand-offs and flushes land; queued inputs run; each thread gets its `Sent`s, then its `Tick`; then member dials. What a step causes is a later input.
- **A log read**: a reader below the ring gets its owed `Past`s from `Node::feeds()`, before other inputs, up to `Dials::past_cap` bytes in a row. Then waiting inputs go first, so a long read never starves them.
- **The world stands in for the shell**, so what it feeds Node is checked too (5.2): the journal's chain, who leads, each `Sent`, each wake's turn.

#### The links

- Between two servers that are both up and not cut, the lower one dials. Each side's first frame must hold its `HELLO`, or the link breaks and Node never hears of it.
- Order is kept in each direction, and a step's frames go before its closes.
- A message lost by chaos ends a client's link at once. On a member link it goes again at the sender's next tick, as TCP does, and the link stays up.
- A cut ends the links it covers. A crash ends client links at once; a peer hears of its member link after `HALF_OPEN_TICKS`, or as soon as a frame reaches the restarted server. That number is the world's, not the spec's.

#### The runner's loop

`world/runner.ts` answers each outside step with product code. A `Start` makes a new `Main` and runs the app's opens. A `Turn` runs `Main.turn()`, and a delivery or a client tick runs that client's step object. If the step set off promises, the runner waits one macrotask, so their reactions run inside the step. Then it drains: a server's one hand-in, or a client's dials, frames and closes, in that order.

The current process is set for its own step only, so none can use another's client, line or random bytes. The world's own strict readers also read every line call and every take (`world/bytes.ts`, `world/items.ts`).

A trap ends the seed and spends the WASM instance; the runner makes a fresh one. Its tape must outlive the trap, so before each step the world makes room for the record and notes, a row a thread, where the tape is and how long it was (`TRAP_THREADS`).

The exports are numbers and two byte buffers. The header of `crates/wasm/src/full.rs` lists them.

#### A client endpoint

`world/endpoint.ts` turns the world's events into the product client's own inputs: up, down, a frame, a tick. The app draws from streams of its own, so an app's draw never moves the client's bytes. `session.ms` is 1,500 ticks here, so leases lapse inside a seed.

`--clients rust` runs the Rust stand-in clients through the same runner. `sh crates/wasm/full-compare.sh` must end `ok wasm full compare`: the native world, the WASM and the runner with stand-in clients print the same lines.

#### The app

`world/app.ts` makes a write on 300 ticks in 1,000: a resource, one of six partitions, a whole number. It skips a row that still has a write open. One write in five has a version guard, and one in ten of those names an old version. Client 0 also connects to the whole of `orders`.

A write goes into the acked list when its handle says `done`. At the seed's end each acked write must be readable at its version or later. So that no seed passes without one, the clients of every configuration but `solo` go on writing in the heal until a write is told `done`.

#### The scripted frames

The product client cannot write a bad frame, so `world/scripted.ts` does, on links of its own numbered from 2^31. Once a seed, in the configurations that carry them, client 1 sends four that must be refused (a byte flipped, another project's `HELLO`, a number written longer than it need be, a key named twice) and two that must be taken in their legal form (a whole `i32` as a float, a NaN in another form; `links.5`). On `base`, unless every group is on one thread, client 1 also uses a sub number again across `orders`' two groups, and so across two threads.

#### The heal's length

After the chaos the world runs calm ticks until it has settled, up to a limit. **Settled** is: every server up, with no input queued, no hand-off on its way and its disk idle; every resource open and every copy at the same index; every group led by a copy that has applied all its log; every write, call and read ended and no ask open in a Node; every subscription at its log's end.

The limit is 4,300 calm ticks (`HEAL_TICKS`): two resend waits of up to 2 s, and 300. A copy lost in a relay waits for its `unknown`, and then the client waits again before it sends another. `methods` has 10,300 (`METHODS_HEAL_TICKS`), since a call is not sent again and may wait its whole 10 s deadline. The Rust stand-ins have 300.

#### No turn owed at the end

The heal is not settled while Node has woken a main thread and no turn has come. Else the seed could end before a new life's main thread took the answer to its open. A turn still owed at the end is red, since Node does not repeat a wake (2.5).

#### Seeds that rest

A seed whose number divides by 4 rests, on every configuration but `solo` and `still`: at least 1,800 calm ticks (`REST_TICKS`), past `session.ms`. So the leases of dead sessions run out while the world still stands. In such a seed client 0 also stops once, for `STOP_MS`, with a write open, so a session with work in flight lapses in every such configuration. It stops only on a session one of whose lease writes was told `done`: a register refused `disk-full` (`short`, spec/HEAL.md 5.1) or told `unknown` may have made no lease to lapse.

#### The seed line

`<config> <seed> <events> <hash> heal <n> crashes <n> cuts <n> lost <n> gains <n>`. The hash covers the trace and then each server's tapes and journal, so a line moves with any byte of a tape and with `--every`, the spacing of the tape's digests. The same seed must give the same line, in any process (`same-bytes`).

A run ends `ok world: <config> seeds <a>..<b>, <n> green, <typescript|rust> clients`, or stops at `FAIL world <config> seed <s> tick <t>: <text>`. `after tick <t>` means the trap came in the ticks after the last outside step. `--shard <i>/<n>` runs the seeds whose place in the range is `i` mod `n` (V5-32). `--readers` adds a local reader of each group of the first resource, 20 ticks into each life, with `flow`'s ring capped at 1 byte, so the log read runs (2.11). How a plant runs is in 4.1.

### 2.2 Time and ids

World time is `START_MS` plus 1 ms a tick on the wall clock, and it stands still inside a step. The steady clock starts at 0 instead, far from the wall's, so code that mixes the two shows at once.

`client/src/world.ts` is the one source of time, random bytes and timers for the server and the client. Under a world it gives the running process's clock and seeded bytes (`world.2`), and setting a timer throws: the world ticks each process. A name the world does not bind is refused `unbound` (127) at the open, before any frame leaves (`world.1`).

`fero.now()` gives the time and `fero.id()` a new id, for code outside a handler; `ctx.now()` and `ctx.id()` are a handler's (2.9).

### 2.3 Below this world

One group alone is held by the runs beside a plain model and by the event tables ([the kernel's page](../crates/kernel/DESIGN.md) 5.2, 5.3), which check each judgement. This world starts at the process and has no plain model, only monitors (5.2).

### 2.4 Founding and the slot table

A resource is two groups, split at slot 2,048 of 4,096. A partition's slot is the low 12 bits of its FNV-1a 64 hash. The layout is fixed at the open, so the same options give the same layout on every server with no message.

Every server of the cluster holds both groups of each resource it opens, and votes in them. `NodeOpts.members` is the cluster, and a server's number is its place in it. The list must name this server, and no member id or peer id twice, else `Node::new` panics. A live server makes it from its `hosts` setting. With `listen: false` the one server is the only voter (`open.8`). `#sessions` opens through the same code (`system-resources.1`).

`GroupOpts.held` names the run of slots a group holds. The judge answers a write to any other slot `moved`, with no record and no server named (`slot-table.1`). Node routes by slot, so none reaches it today.

**Not built yet:** founding through the store with one voter, growth, and a server that holds only some groups ([HEAL.md](../spec/HEAL.md) 2.1 and 2.3).

### 2.5 Node: the step, routing, relays, the wake

**Node** is the part of the kernel above the groups. It is pure: one input goes in (`NodeIn`), all it causes comes out (`NodeOut`), and the shell or the world carries that out. The same options and inputs give the same bytes, which a replay rests on. The options (`NodeOpts`) are not on the tape, so a replay is given them.

What goes in, each one event on the tape ([SHAPES](../spec/SHAPES.md) 10.4):

| Input | What it is |
|---|---|
| `LinkUp`, `LinkDown`, `Frame`, `Part`, `Sent` | the links (2.11). `Part` is a frame of which this thread takes only some messages |
| `Tick` | both clocks, the steady one in nanoseconds and the wall one in milliseconds |
| `Durable`, `Back`, `Boot` | the journal's answers: how far a flush covers, a read-back, a reopen's rows ([SHELL.md](../spec/SHELL.md) 2.6) |
| `Line`, `Called` | a call on the line; on the front thread, the record of one |
| `Hand` | a hand-off from another kernel thread |
| `Log` | a read of the log for a reader below the ring (2.11) |

What comes out: frames, links to close with their codes, batches to propose, read indexes to ask, rows for the journal and whether they need a flush, read-backs and restores to ask, hand-offs, and whether to wake the main thread.

#### The step

1. Check that the input can be written on a tape at all: one whole frame, one whole message. If not, it panics before the record: that tape could not be read.
2. Put the input on the tape (`input-recorder.1`). It goes first so that a fault in the step still has its input. The caller's other faults panic after it, such as a call on a resource not open.
3. Run it. A message for a link that is not up changes nothing.
4. Seal and settle (below), send `flow`'s frames after Node's own, hand off to other threads, and wake the main thread if it is owed one.
5. Fold the effects into the tape's digest.

A step's end looks only at the resources the step touched, so an idle one costs nothing.

#### The seal

A leader seals each group's open batch at the end of the step, unless its last batch still waits for its place in the log. So a group has one batch on its way at a time, and load makes batches larger, not more. When an ask does not fit what is left of a batch, the group seals inside the step (`seal_full`; `links.4`). A group whose rows have an end also seals when one passes, though nobody writes.

A batch is stamped with the **writer time**: the median of the members' clocks, each member's as its last `PING` gave it, carried forward by this server's steady clock (`writer-time.1`, `.2`). With an even count it is the lower of the two in the middle. One server's wall clock alone may be wrong, and rows end by this time.

#### Raft facts into groups

Raft lives inside Node (`consensus/`; [SHELL.md](../spec/SHELL.md) 2.6). What a copy says goes into its group in the same step, round after round until nothing more is said: a batch placed, committed, ready to apply; a lead gained, lost or dropped; a log cut; the leader's name; a read answered. A lead gained or lost also goes up to the main thread. A member's Raft message for a resource not open here is dropped.

#### The leader known

Each group keeps the leader it would name to others.

- It is this server from the moment its group gains the lead until it loses it. What Raft says meanwhile, a new leader's name or the target of a hand-over, is kept, and the last of these becomes the leader known at the loss. A dropped batch with no target leaves the kept word as it was; Raft saying "none" clears it.
- Otherwise it is what Raft last said.
- An answer relayed from another server, `moved` or `no-leader`, never changes it. It carries no term, so it may be older than Raft's own word.

#### An ask

An ask comes from a client's link, from another server, or from the line (a server's own ask). It is routed in this order:

1. **The resource.** It must be open here, under the id the ask names. An ask that names it by a check must give version 1, incarnation 0, and that id or none. If not: `wrong-cluster`; but `retry` to a check of a name the dir holds and the app has not opened yet, and to another server's forward by its id ([HEAL](../spec/HEAL.md) 2.13).
2. **A hint** is answered at once with the layout and the leaders (field 12, below).
3. **The key.** A root call is taken at once by any server that has the resource open, and has no group. A call goes by its path's slot, a bare mark by the slot it carries, a write by its partition's slot.
4. **The group** follows from the slot.
5. **This copy leads: judge it.** A frame's writes are judged together, a group at a time. A call is judged alone, after the asks before it. Two cases come first, and both are for writes and bare marks, never for calls. While Raft hands this lead to another server, they are refused `moved`, naming that server (`raft-leader-transfer.2`). With several kernel threads, those of a session whose lapse is on its way are held until the lapse has reached every group (`client-sessions.5`), but never on `#sessions` itself.
6. **Another server leads, and the ask came from a client or the line: forward it**, once (`client-sessions.14`). It goes on the leader's member link, if that is up, under an ask number of Node's own, and names the resource by its id with no check. Every other field goes as it came, the call id and the time left among them. A table that another start of this server's root holds ([DISK](../spec/DISK.md) 2.13) is asked there: the app's own ask is forwarded on the link between the two starts, and a client is told `moved`, there (2.6).
7. **Otherwise refuse at once** (`route-forward.1`): `moved` naming the leader known, else `no-leader`. This is also the end for an ask that came from a server, so an ask makes one hop at most, for one whose leader has no link up here, and for one too large to forward.

#### Field 12

A client asks for the layout on its first ask and gets it as field 12 of the answer: the resource's id, the slots of both groups, the servers and each group's leader if known ([SHAPES](../spec/SHAPES.md) 7.5). A server names itself only while it leads.

#### Answers out

An answer goes back on the ask's link if that link is still up (`slot-table.3`); an own ask's goes up to the main thread as a kind 9 item. `moved` with no server goes out as `no-leader`, and an answer past the frame's cap as `unknown`; the kernel's other codes pass as they are. Node never gives a time to wait: the retry-after field is always 0.

A step's messages to one link go in one frame, or in more past the cap. A single message past the cap is Node's own fault, and it panics. `flow` keeps every message under `MESSAGE_CAP`, 2 MiB.

#### What the judge leaves out (after the owner's answer)

The judge does not yet take every write the wire can carry (kernel page 2.5). It leaves such a write out of the log under an internal code, `LEFT_OUT`. Node answers `bad-shape`, and only to a session's first send. A resend, or a deriver's ask, gets no answer (V5-51, V5-61).

The reason: a client reads `bad-shape` on a resend as a refusal that is in the log. This one is not, so the client would keep a number the stream never took, and every later write of that stream would meet `gap`. Instead the client waits and ends `unknown`. No client of ours sends such a write.

**A refusal that is not in the log is safe only on a first send.** On a resend an earlier copy may still be on its way and be taken. So a "not now" code (70 to 89) must be given before the stream table is read, and the client takes one on a resend as `unknown` and leaves a hole, unless no earlier copy can have been taken. Node gives no such code today.

#### The relays

A relay entry is a forwarded ask waiting for its answer. It is found by the member link and Node's own ask number. It knows the ask's link, number and deadline (field 9's time from now).

- The answer ends the entry and goes back on the ask's link. A `moved` keeps the server it names (`route-forward.2`). An answer that finds no entry is dropped.
- At the deadline the ask is answered `unknown` (`route-forward.3`). A forward made before the life's first `Tick` counts its time from that tick.
- If its resource closes here the ask is answered `unknown` in that step, since no other answer would find it. If its own link is gone, the entry ends silently.

**The leader's link down.** Every ask forwarded on it is answered `unknown` in the same step (`route-forward.3`). The leader may have taken it, so no other answer is true. The client sends a write again under the same number, and the stream table finds the repeat.

#### The line's calls

The bytes are [SHAPES](../spec/SHAPES.md) 10. What binds beyond them:

- **Call 8, open**, gives the resource a number, from 1 and never used again in a life; opening an open name gives the same one. The resource's id is FNV-1a 64 over the project, 0, the name, 0, and again with a 1 at the end, so every server names it alike with no message. The open is done, by a kind 10 item, once both groups have applied what was committed when their logs were found (`open.2`), the settings record that says what rows it holds among it (`resource-shape.1`); at once when that is another word than the open's, and till its close such a copy judges nothing and serves no row. A close drops everything held for the resource: its relays, calls, points and copies.
- **Call 6, a read**, reads the rows as of the last take, never newer (`row-store.3`), so a read inside a turn agrees with what the turn was told. Only form 5, a deriver's marks, reads what is applied now. An answer that does not fit the buffer gives 0 and writes nothing; a pass gives the rows that fit and a cursor for the rest.
- **Call 7, listen**, starts or stops the rows in the notices, from the next take.
- **Calls 1, 3 and 9** are a server's own asks and hand-ins (2.9, 2.10), a local reader (2.11) and a fresh point (2.13).

#### Call 2, a take

A take hands up what waits, in whole items. When more waits, its last item is kind 13. New items are gathered only once the last gather has all been handed over. A turn takes until a take ends without kind 13.

The order in a gather:

| Place | Kinds | Why there |
|---|---|---|
| 1 | 3, leads gained and lost | a call taken in a new term is read after that term's gain |
| 2 | 7 and 8, a resource's changes | handlers read only what listeners were told (`row-store.3`) |
| 3 | 9, answers to own asks | |
| 4 | 12, fresh points | the changes up to the point are told before it |
| 5 | 1 and 11, a local reader's batches and end | |
| 6 | 10, an open done; 15, an open that waits for a holder; 17, a table removed | |
| 7 | 2, a call; 16, a write for the app's check | only once its resource's kind 10 has gone, which gives the resource's id and layout |

A resource's changes that do not fit the caller's buffer are given in parts, cut between entries. Any other item, or a single entry, that does not fit an empty buffer is the caller's fault, and Node panics.

#### The wake

Node asks for a wake at the end of a step when it holds something to take and the main thread has taken since the last wake (`main-wake.1`). So there is one wake a take, however many steps run between. A lost wake is never repeated: the shell must turn each one into a turn.

#### Several kernel threads

A Node may hold every group (`Threads::One`) or only those of its own thread (`Threads::Group`). The product runs a fixed set of threads that share the groups, beside a front thread that holds none (V5-71; SHELL 2.15). The rules above stay the same. What crosses threads goes as a hand-off, a taped input: the other group's leader for field 12, the halves of an open and of a fresh point, a session's lapse. The parts of the line that need every thread, the order above among them, are in `kernel::hub`, pure code that the shell and the world both run ([SHELL.md](../spec/SHELL.md) 2.15).

### 2.6 The line

```ts
// server/line.ts: SHAPES 10.1, as edited at stage 0
export interface Line {
  handIn(buf: Uint8Array, len: number): number                      // 1: hand-ins, own asks (E4)
  take(buf: Uint8Array): number                                     // 2: 0 when nothing is new
  sub(body: Uint8Array): number                                     // 3: a local SUB or END (E9)
  health(buf: Uint8Array): number                                   // 4: health rows (SHAPES 10.5), since 1b's H8
  drainTape(buf: Uint8Array): number                                // 5
  read(res: number, q: ReadQuery, buf: Uint8Array): number          // 6: E6's five forms
  listen(res: number, on: boolean, fields: FieldList | null): void  // 7
  open(name: string, opts: Uint8Array): number; close(res: number, dropped: boolean): void  // 8 (E5)
  fresh(res: number): number                                       // 9: a fresh point (2.13, E13)
  step(res: number, group: number, questions: Uint8Array, buf: Uint8Array): number  // 10: a step's questions (2.9)
}
export function installLine(l: Line): void                          // a test world's; a live server's is startLine (H8)
```

The **line** is the one boundary between a server's main thread and its Rust. Product code reaches it only through `line()`, and nothing above it knows whether it runs over the addon or in a world. Its bytes are [SHAPES 10](../spec/SHAPES.md)'s, with keys and field paths as SHAPES 5.1's lists, written by the client's codec.

#### Who puts a line in place

- **A world** calls `installLine`, once a seed, and `uninstallLine` between seeds. It throws outside a world, or when a line is there already (wall 4).
- **A live server** calls `startLine(settings, wake)`, which loads the addon, starts its server and puts the line over its `step`. It is refused under a world. `stopLine()` stops both ([SHELL 2.8](../spec/SHELL.md), "The loader").

#### How a call is made

- Each call is one input to Node, so it is on the tape (`input-recorder.6`). On several kernel threads the hub records it whole on the front's tape, splits it by group and merges the answers ([SHELL 2.15](../spec/SHELL.md)).
- `server/calls.ts` writes every input, for the live line and the world's, so both write the same bytes. It reads each key, field path and options value whole and strictly before the call is an input, one by one, so a key can never run into the next. It refuses a call it cannot write.
- An input is a view of one kept buffer, good until the next call. So a step copies it, or takes what it needs, before it returns.
- A caller's options value goes on the tape as it came, so a number not in its one form is refused, never encoded again.
- `world/line.ts` also reads each input back with a strict reader, `world/bytes.ts`.
- A row number is a whole number, never put through a 32-bit operator. On several threads its lowest bit names the group.
- Call 3 always gives 0: each outcome comes up in a take, as kind 1 or 11 (SHAPES 10.1 says otherwise: 7.2). Call 8's options are `{ rows: false }` for a stream, else the empty object, and Node reads `rows` alone in them (2.10).

`tools/line-check.mjs` holds `server/line.ts`, SHAPES 10.1 and the sketch above to each other: a call added to one alone fails.

### 2.7 The main thread's turn

`server/main.ts`'s `Main` is one server life's main thread. It steps on a wake, for app code, or at a time `due()` names, and never polls.

#### A step

1. `begin()`: each ticker gets the time. A deriver's runner and the wait between fresh points are tickers.
2. `turn()`, only when Node woke this thread: it takes, and hands each item on.
3. App code's promise reactions run, for one macrotask.
4. `finish()`: everything the step made goes down in one hand-in.

[SHELL 2.8](../spec/SHELL.md), "The live main thread", says when a live server steps. In a world the runner does (2.1).

#### The takes

`turn()` takes into the take room until a take ends without kind 13, "more", or gives 0. A turn gathers what is new at most once, however many takes carry it. The room is `TAKE_ROOM`, 1 MiB, and never grows: growing it would need the next item's length before the take, which call 2 does not give. SHELL 2.8, "A take that does not fit", has the rest. How a take could say the room is too small is open (7.2).

Each item, in the order 2.5 gives ("Call 2, a take"):

| Kind | Item | Goes to |
|---|---|---|
| 3 | leadership of a group | the table of who leads. A loss, or a gain in a later term, ends the group's runs (2.9). Own asks that wait go again |
| 7, 8 | changes, or rows to read again | the resource's backing (2.8). With no backing they are passed over by their length |
| 9 | the answer to an own ask or to a handler's write | number 0: the life's client (2.10). Above 0: the run's write of that number |
| 12 | a fresh point, reached or not | whoever asked for it (2.13) |
| 1, 11 | a local reader's batch, or its end | that reader. The item must name the group its `SUB` named |
| 10 | a resource is open | the open that waits |
| 2 | a method call | a new run (2.9) |
| 15 | the table is lost to another server, or an open waits | its root runs (2.9); the log's line (2.10) |
| 16 | a write that waits for the app's check | the check (2.9) |
| 17 | the table was removed | the resource, which closes (2.10) |

An item for a reader, a point, a run or a resource this life has closed is dropped. However late: each group's thread gathers by itself, so what it gathered before it heard of a close may come many turns later. Sub numbers only grow, so one that no reader holds, at or below the highest made, was closed. The runs a resource's close ended are remembered for the life: those in flight then, so few.

A client's plain write makes no line call. With nothing listening, all it costs this thread is a few bytes passed over.

#### Whose fault a throw is

- **App code inside a turn**, a local reader's callback or a listener on `data`, runs in a fault boundary: one line of the fault printer, and the turn goes on (`fault.1`). The kernel folds the rows and runs no app code, so no throw stops the fold (`fold-all.4`).
- **A handler's throw** answers its caller (2.9), and prints nothing.
- **What a handler or a server's own code asked and never read**, a write or a call that failed, is one line a second later, and the run ends with its value (`error-shape.2`; client page 2.1). The main thread keeps them for the whole life, `Main.unread`, and says them at a step's start; `Main.due()` names the time. What still waits at the server's stop is said once the code that stopped it has had its turn.
- **A throw nothing catches**, in a timer a handler set say, ends the process as Node.js ends any. The shell first stops the server cleanly at the process's `exit`, so the tape keeps that call ([SHELL 2.8](../spec/SHELL.md), "The live main thread").
- **An item that does not read**, or names something never made, is Node's fault or the line's. It throws out of the turn, and the live process stops.

#### The hand-in at the end

`finish()` puts each run's entries first, in the order the runs started. Then it ticks the life's client and, if the client asks, drains it, one entry an own ask. It makes at most one `handIn` a step, when something waits. Node must take as many entries as were put in, else it is a fault. Everything goes down before the thread waits again (`main-wake.1`).

Any other line call, a close too, may come between turns. It is the next input.

`server/test/turn.test.ts`, `server/test/shell.test.ts` and, on a live server in a child process, `server/test/exit.test.ts` hold this section.

### 2.8 The seam to `data`'s backing

`server/backing.ts` puts `data`'s `RowBacking` over calls 6 and 7. It is the only server file that loads `data` (wall 2). `main.ts` and `open.ts` name its types alone, and the shell gives `Main` a maker.

#### One backing a resource

- It is made at the first read of a handle's `data`, over both groups. The handles of one name share one read-only source, keyed by text: by a row's key, or with its rows in groups by its partition's and its own ([GROUPED](../spec/GROUPED.md)). A system resource has none.
- Every source of a life commits on one `data` Runtime, made for that life. A world runs three servers in one heap, and `data`'s own default Runtime would join them.
- If the app disposes the source, the next read of `data` makes a fresh one over the same backing. The old source and its views stay disposed. A source that broke is kept, so its fault reaches the app. Whether a handle's type offers `dispose` at all is an owner's point (7.3).

#### What each `data` ask becomes

| `data` asks | The line | Notes |
|---|---|---|
| `size` | call 6, count | |
| `find(key)`, `numOf(key)` | call 6 by key | -1 when there is no row |
| `read(num)`, `keyOf(num)`, in groups `partOf(num)` | call 6 by number | the last two answer for a removed row too |
| `pass(visit)`, in groups `pass(visit, part)` | call 6, a pass of every row or of one partition's, from cursor 0 | each pass has its own room; a cursor that does not rise is refused |
| `listen(on, fields)` | call 7 | below |

- A read never takes, so it is as of the last take (`row-store.3`), and gives a frozen value made then (`data-backing.6`).
- The read room ([rows.ts](rows.ts)) starts at 64 KiB (`ROOM`) and doubles when a row does not fit, up to 128 MiB (`ROOM_MAX`; a row may reach 64 MB, `write-surface.4`). Past that it throws.
- `data` keys its tables by row number (`data-backing.2`), and no number leaves it: every key, order and tie uses the row's text key (`data-backing.5`). A key that is not exactly one text step, or in groups two, breaks the source.
- A removed row keeps its number, and so its key, and a key removed and added again in one take has the same number.
- A row's version reaches `data` as one number, epoch x 2^47 + seq. Past epoch 63 that is no longer exact, so it throws an error that names the limit (open, 7.2).

**Costs.** On the owner's laptop a read takes about 3.5 µs by key, 3.2 by number and 3.7 through `data` (SHELL 5.5's `reads`, recorded with no bar). `keyOf` copies the row's bytes too. A pass over one partition walks its own places.

#### Listening

`data` says when anything listens to a source, and call 7 goes down in that same turn. Node switches at the next take (`data-backing.3`). Listened notices carry the row's bytes; lean ones, with nothing listening, only its place and version (`row-store.4`). A field list of `[]` or `null` means the whole row.

If a resource is listened to now but was not for some moment since the take before, its take gives kind 8, rows to read again, in place of notices. So `data` misses nothing across a gap.

**Not built yet:** cutting a notice to the listeners' fields (SHAPES 10.6). Node ignores the fields.

#### Telling `data`

One gather's items of one resource, both groups', are told as one commit: `begin`, one `notice` a row the take changed or one `again` a row, `end` (one notice a row a take, V5-72).

- They are told at the first item that is not that resource's notices, or at the turn's end, so always before a handler from the same take runs. Telling at each call 2's end would split one gather into two commits, so items not yet told then are copied: the next call fills the room again.
- Only a listened take is told. A lean one is passed over: reads already show it, and the next listened one comes as kind 8. A lean take made ahead that reaches the main thread after `data` began to listen is passed over too: reads stay as of the take before, and its rows come again in that kind 8 ([ROWSTORE](../spec/ROWSTORE.md) part 2). The resource's other group can come listened in that gather, from a thread that made no take ahead. So a group's items in one gather are all listened or all lean, else it is Node's fault, and a lean group's items are passed over beside a listened group's, which are told as the commit.
- Each item is read whole before `begin`. A row's bytes are walked by their tags, never made into a value: fero keeps numbers and bytes, never `data`'s rows (`fold-all.6`).
- Every `begin` ends in `end` or `abort`. A throw between them aborts and goes up.
- A throw from `end` with the source whole is a listener's, in a commit that completed: one fault line, and the turn goes on. With the source broken it goes up. `data` has no typed way to ask, so the seam reads the node's `broken` (open, 7.2).
- Resources are told one after another, each a commit of its own, in the order their items came. So a listener on one that reads a view of another may see it before that one is told (open, 7.2).

#### Close

The source is disposed before call 8's close, so its last call 7 goes while the resource is still open. If the dispose throws, the close still goes on, and the throw goes up after it.

#### What an app sees

Every output over a backing comes in text key order. `data` refuses a DOM list over a backed view with no order. A server app's `connect()` on `data` listens in this process, and makes no `SUB` (`hold.1`'s server half).

**What a link's function gets** on the whole resource, on one partition of it, or on a view of either such as `data.filter(…)`, is an object of the rows, as a client's link gives (V5-116; `client/src/view.ts`): `rows.tea`, `Object.entries(rows)`, `console.log(rows)`. It is one object for the link's life, live, and `h.value` and a loop give it too. It keeps no row, so a function that reads none pays for none. A row read alone is one trip to the kernel's thread and back; a listing of the keys reads every row in one pass, and a loop over them finds each row there until the next commit or the end of the turn. In groups the whole's object gives one of its rows for each partition, and the first ask of a partition reads it whole. `data` calls `linked(lens, keys)` once a link for it (its `Runtime`'s option), `keys` saying whether the lens's first key names a partition, and the types say `Rows`.

*Read on a busy cloud box, 1,000 rows:* `Object.entries(rows)` 0.6 ms, and 84 ms with a trip a row. A link's first call 3 to 6 ms, from 112 to 154: `data` now finds the rows' versions in one pass, and a commit's come from its take, with no trip.

**Not built yet:** a bound on notices not yet taken (`row-store.8`, slice 2; SHELL 2.8, "A main thread that falls behind").

#### The world's `text-key` and `outputs`

In `text-key`, each server life builds views over the `data` of both resources: ordered, grouped, counted and summed ones, and a `connect` mirror. A value that is no safe whole number counts as 0, because `data`'s running `sum()` stays NaN once a NaN has passed (7.3).

`world/outputs.ts` turns a seed red on:

- a long-lived output unlike the same view made fresh, or two servers with the same rows and different output bytes;
- a server's last rows unlike the fold of the committed log;
- a call 3 made by a `connect` on `data`, or more commits told in a turn than its runs of notice items.

On other configurations a listened notice or a kind 8 is red, but on `still` with `--listen`.

`server/test/backing.test.ts` holds this section.

### 2.9 The method, whole

A method is app code that runs on the leader of its path's group. A call on a row or a partition is a **step**, which acts alone there: [STEPS](../spec/STEPS.md) is its page, `server/handler/step.ts` and `steps.ts` its code. A call on the root is an ordinary **run**, `run.ts`. `ask.ts` writes what each hands down ([SHAPES 10.2](../spec/SHAPES.md)).

#### In Node: a call on a path

- A call is routed by its path's slot, as a write is (2.5): judged at the leader after the asks before it in its frame, forwarded once, or refused at once `moved` or `no-leader` (`route-forward.1`, `methods.1`).
- Node keeps the whole ask by its link and ask number until a take hands it up or its answer leaves. It goes up once, as kind 2, never before its resource's kind 10.
- Ask numbers of calls on one link must rise. One that does not closes the link `bad-shape`, and nothing of its frame goes on (`links.3`).

#### In Node: a root call

A call whose path has no row step has no group and no leader. Any server with the resource open takes it at once, and never forwards it. Its end is an entry of call 1, answered at once.

When its table is lost to another server of the root ([DISK](../spec/DISK.md) 2.6), or its open waits for a holder (2.10), Node answers it `unknown`, and kind 15 tells the main thread to end its run.

An end for a root call Node does not hold is the caller's fault on one kernel thread. On several it is dropped, since the call's link may have gone down before the main thread could know, and on any once a table's loss answered one.

#### The methods

`methods` in the open's options is an object, each of its own keys a method ([methods.ts](handler/methods.ts)). A method is a function, called on the root, or `{ at, run }`, called where `at` says: `'row'`, `'partition'` (at depth 1, the row) or `'any'`, which takes a field's lens too. Any other form is `config`. A name that is one of fero's own words on the lens it would be called on is `bad-name` (`methods.5`); the words stand in the client's `lens.ts`. The open copies them, and checks them before it starts anything.

Their names never change while the server runs ([METHODS](../spec/METHODS.md) pick 15): an open beside the first that names `methods` is `config`, and one without joins; one after the last close brings the same names, or is `config`. Call 8 carries the names, for the plain writes Node refuses. The handlers may differ after a close.

#### A handler as it runs

- A run starts in the turn that took its call; a step once it is first in its partition's line, and it is bound to its group's term. A name that is no method ends the call `no-such-method`, its reason the names there are ([METHODS](../spec/METHODS.md) pick 14), and one called on a path its `at` does not take ends it `bad-path`, its reason the place its `at` names (`call-path.1`); no code of the app's ran. A call for a group this copy does not lead is Node's fault.
- The handler gets `(arg, ctx)`. `ctx` is frozen: `at`, a lens on the call's path (`methods.2`), `data`, the root lens, `batch`, `signal`, `now` and `id`. In a root call `at` is the root too.
- A run's writes and calls are own asks (2.10). One made after an `await` that left the main thread's step, or an end, asks the live shell for a step ([SHELL 2.8](../spec/SHELL.md), "The live main thread"). Its end goes down only once every own ask and every `set(fn)` of it has ended (`writer-judging.10`). Its value is encoded then.
- A step's questions go down in the turn and its microtasks, by call 10, its end the last of them.
- **`ctx.signal`** (`methods.3`) is an `AbortSignal`, made at its first read. It aborts once: when the handler has settled, or when the run's group or resource goes first. Its reason is a `FeroError` `aborted`.
- **`ctx.now()` and `ctx.id()`** (`world.5`; METHODS pick 12). The time is read at the first ask and is the same until the handler next waits. An id is new at each call. Each is written down as a note of the run (SHAPES 10.2), with the id of its stream and how its reads that waited went ([given.ts](handler/given.ts)): the notes go down in the hand-in at the end of the main thread's step they were made in, so the tape holds them, and the replay of a call gives them back ([RECORDER](../spec/RECORDER.md) 2.8).

**Not in a handler**: `connect` and `changes`, refused `bad-arg` with what does their work in the hint ([METHODS](../spec/METHODS.md) pick 24). What a step may not do besides is `method-steps.9`'s.

#### A run's reads

A step's reads are answered by its looks. In a root call `ctx.at.get()` and `ctx.data...get()` read this server's own copy, as of the last take ([METHODS](../spec/METHODS.md) pick 6). Each is one call 6 by key, in the turn it is made; on the root, and on a partition of rows in groups, it is a pass. There is no trip to another server and no subscription, and nothing is kept but the read room, one a resource ([rows.ts](rows.ts), which `data`'s backing reads through too).

- The value is made for that read and frozen. `{ version: true }` gives the row's version beside it. The options, the key and the refusals are a client's, by the same code (`getArgs`, `keyToRead`, `leafAt`).
- **Never behind what the handler was told** (`positions.2`; METHODS pick 7; [reads.ts](handler/reads.ts)). This copy may lag an answer the run already has: one that leads too, which answers a write once two others hold its record and applies it once its own disk does. A read holds the row's version against the highest place the life's client was told in its slot. At or past it, the read is answered at once; a whole partition's newest row says it of the partition. Else it waits for the row to come, looked at after each take that told of its group, or for a fresh point (2.13) asked as the wait began, whichever is first. Another row of a slot a run wrote is answered at once when the written row is here. After a nested call, whose answer says no version, the next read waits for a point. What a point or a row proved is kept for its slot.
- `{ fresh: true }` waits for a point always. `{ when }` calls its test on each new version of the row, or on a partition after each change of one of its rows, a remove too.
- A wait ends `aborted` at its signal, its timeout or the run's end, and `closed` with the resource.
- A read made after the run ended is answered while the resource is open, since it changes nothing. After a close it rejects `closed`, and the line is not asked.
- **Cost.** Call 6's trip to the kernel's thread and back, 3.5 µs on the owner's laptop (2.8), and 1 µs of JavaScript for a row of three fields. Every row is 0.8 µs of JavaScript a row (cloud box, busy).

#### A handler's writes

Each write is checked and encoded where it is issued, as a client's is, with the same refusals (`write-surface.4`, `field-records.2`). A refused `set` or `remove` ends its handle; a refused assignment throws. `from` is `bad-arg`.

- **A step's** go down with its questions, and are kept with its end alone. They go in the slot leader's stream, with only the author's own guard (`writer-judging.9`, `stream-numbers.12`). One refused is told where it is awaited, or ends the call.
- **A run's** are own asks (2.10), and so is a method call it makes. They are on a stream of the run's own, made at its first (`stream-numbers.15`), so they never wait behind its caller's calls. A write's handle ends at its kind 9.
- A `set(fn)` is the client's own code ([client 2.27](../client/DESIGN.md)): in a step over what its looks read, in a run over this server's copy and the run's writes ([METHODS](../spec/METHODS.md) pick 10).

#### A handler's batch

`ctx.batch(writes, opts)` is checked as a client's batch is. In a root run it is one own ask. In a step it is so many writes of the step, and one of them refused takes them all out; the batch rejects naming that one's key. An empty batch gives `[]`.

#### How a run ends

| The handler | The call's answer |
|---|---|
| returns a value, or nothing | that value, or `undefined`; a write's answer in it goes as a plain object of its fields |
| returns what cannot be encoded | `threw`: `unencodable`; in a step, that it wrote nothing |
| throws a `FeroError` whose code has a number in SHAPES 11.7, but `threw` or `unknown` | that code |
| throws anything else, or lets an `unknown` through (V5-55) | `threw` (`methods.10`) |

A throw undoes no write of a run, and keeps none of a step.

A `threw` carries a reason: the thrown `FeroError`'s own reason if it has one, else the error's message, else its text. So a method that calls a method that throws passes the first reason up, at each level. Any refusal carries its reason to the caller (SHAPES 7.5 field 9). Node sends it as text, and none when it was not text (V5-61).

#### A loss, a close, and late writes

- **The group is lost, or led again in a later term.** Its steps are let go: nothing more of them goes down, nothing of them is kept (`stream-numbers.13`), and the kernel answers their calls `unknown` (`writer-judging.3`, `.11`). A root run has no group, so no loss of one ends it.
- **The table is another server's** (kind 15; DISK 2.6). Its root runs end, and nothing more of them goes down. What they asked of the table ends `unknown`, or `refused` if it never left. Its steps go with their groups. The own asks of an app's code wait on, as its open does.
- **The resource is closed.** Its steps are let go, and its runs end. Node drops the calls it kept for the resource. Own asks still get their answers.
- **The run has ended.** A late write, batch or call through its lens is refused `unknown`, outcome `refused`. The run's stream id stays in the life's client (open, 7.2).

#### `methods-only`

The server that receives a client's plain write or bare mark for a resource with `methods` refuses it `methods-only`, with the names of the methods (`write-surface.14`, `.15`): in Node, before the write could be forwarded ([METHODS](../spec/METHODS.md) pick 19). A run's own writes pass.

#### The app's check of a write

`check` in the open's options is a function each write to the resource passes: [RULES](../spec/RULES.md) is its page, [check.ts](check.ts) its code (`leader-code.1`, `.2`).

- Node holds a write for its check, and sends it up as an item of kind 16: for each write, each row it changes, before and after. The turn that takes it runs the check and hands down one word, how many it took and the refusal of the one it did not. The rows are made for that call and frozen, and nothing of a look is kept past its last part.
- A step's writes are checked as it ends. Its last question waits: first two others go down in one call 10, for the rows it changed as they were and with its writes on them. A row that comes back the same is not checked. Then its end goes down, or the refusal's code and reason.
- A check that throws, or gives what is neither `true`, `false` nor a text, is one line of the fault printer beside the writer's `rule-threw`.

#### The world's `methods`

`totals` has twelve methods, and [server-app.ts](../world/server-app.ts) says what each does. Four are called on a row and act alone there; eight on the root, and call those four, write rows of both groups, and read them back. Each tick a client makes a call with chance 100 in 1,000. A write it draws for `totals` is a call of `stamp` too, but one in a hundred, a plain one.

- `step-writes`: a write of a step is told `done` with no version, or is let go with its step; and `add` reads the same row each time in one try, however long it takes.
- `call-ends`: each call ends. A `done` gives the right value, `boom` ends only `threw` with its reason, any other `threw` carries an `unknown`'s message, and none ends `no-such-method` or `bad-arg`.
- `methods-only`: a client's plain write to `totals` ends `methods-only`, or `timeout` or `unknown` where no server answered it (`write-surface.14`).
- `run-writes`: each write of a handler ends `done` and is in the log, or ends `unknown`, by the time the world has settled; a `set(fn)` may also end `conflict`, beaten at its eighth try (API 3.7).
- `run-reads`: a handler's read of a row its own write was told done for is at that version or past it (`positions.2`).
- `turn`: a kind 2 comes only for a resource with methods, and no own ask is answered `retry` but with the early open's retry-after of 100 ms (`stream-numbers.15`, `.16`). Every `retry` carries a retry-after (SHAPES 7.5 field 6), 0 when the judge gives none. The 100 ms one answers an ask whose resource check names a resource whose open still waits for its id ([HEAL 2.13](../spec/HEAL.md), "An open that comes too early"): that partition is not open yet, and the ask waited behind no call.
- `call-replay` (`world/calls.ts`): each call, run again alone, hands down the same bytes ([RECORDER 2.8](../spec/RECORDER.md)).

`server/test/run.test.ts`, `run-own.test.ts`, `step.test.ts`, `alone.test.ts` and `outside.test.ts` (both on a live server), and `crates/kernel/tests/nodes/call.rs` and `step.rs`, hold this section.

### 2.10 Open, close, spawn

#### `fero(name, opts)` on Node

An open passes these in order:

1. `opts` must be an object, else `config`.
2. Under a world, a name the world has not bound is `unbound`, before any call or frame (`world.1`).
3. The config is read (`openConfig`; under a world, the call's alone).
4. The role (`open.1`): `server: true`, or any key only a server has (`SERVER_KEYS`), makes it a server's open, and `server: false` a client's.
5. A process key unlike what this process runs with is `config` (`config-cascade.3`).
6. An empty name, or one that starts with `#`, is `bad-name`.
7. The options must be ones this build takes: `server`, `listen`, `copies`, `standbys`, `methods`, `check`, `rows`, and the process's keys ([CONFIG.md](../spec/CONFIG.md)). `copies` must equal the founding's count of voters, `standbys` must be 0, and `listen: false` needs a founding of one voter. `rows` is `'grouped'` ([GROUPED.md](../spec/GROUPED.md)), `false`, a stream (SURFACE 5.18), or `true`, as if left out, and `rows: false` takes no `methods`. Anything else is `config`.
8. With no server in this process yet, one starts, with the founding the checks above took from its settings.
9. Call 8, once a name, its options `{ rows }` for a stream or rows in groups, `{ methods }` for a resource with methods, each name with its place's number, `{ check: true }` for one with a check, else `{}`: at most 64 KiB, or `config`. A second open of the name joins the first; one in the same life with another `rows`, after a close too, is `config`, naming both, and so is one that would change its methods, or give or drop its check. A stream's handle throws `no-rows` on `data` (`stream-rows.2`).

It resolves at kind 10, when this copy holds the resource and can read it (`open.2`). One whose log says other rows than the open is `config`, naming both, and is closed here (`resource-shape.1`); the name's next open may say the log's word.

Under a world the process's keys are taken and not read: the runner has made the server. The shell opens `#sessions` itself through `Main.system(name)`, with no handle, a stand-in until founding through the store (V5-61, `system-resources.1`).

**Not built yet:** `listen: false` as a node with no socket (`open.8`). A live server always listens on its address in `hosts`, so the option only checks that there is one voter.

A client's open inside a server's process goes by a socket, as any client's. Whether it should take the line is open (7.2).

#### The handle

`{ name, data, cluster, set, remove, close }`. A write takes its path as an array, and is an own ask. `data` is 2.8's source, and `cluster` what this server knows of its resource's servers ([CLUSTER](../spec/CLUSTER.md) pick 9), its process's memory among it ([MEMORY](../spec/MEMORY.md)).

`close()` gives `true` the first time and `false` after. This handle's writes in flight end `closed`: outcome `refused` when no copy of the write has left, else `unknown`. After it, or after the server's stop, a write or a read of `data` is `closed`. The last handle of a name closes the resource on this server.

**Not built yet:** a clean stop hands its groups' lead away first (slice 2, [HEAL 2.7](../spec/HEAL.md)). Today it hands nothing away: another copy wins a new election.

#### Own asks

A server's own writes go through one client step object a life, the product's own `Client` with `line: true`. It is made at the first own ask, by a maker the shell gives. It brings a client's session, numbers and resends, so there is no second copy of those rules.

- Its session id is new each life (`client-sessions.2`), with a lease in `#sessions` (2.12).
- Every address leads to one local link, 0, always up, with no `HELLO`, dial or close: the main thread holds no socket (`links.1`), and Node routes each ask itself.
- Node treats an own ask as a client's (2.5): judged here, forwarded once (`client-sessions.14`), or refused at once. Its answer comes up as kind 9. Inside Node a local link's number has bit 31 set, so it never meets a socket's.
- The codec writes an ask's one legal form, so Node does not encode it again. A hand-in that does not read is the caller's fault: a panic after the record.
- An own ask answered `retry`, `no-leader` or `moved`, or a write told `unknown`, goes again: after `LINE_WAIT_MS` (50 ms) live, and in a world whose servers share one root; at once in the other worlds. A leadership item ends the wait early, but a change of leader between two other servers gives this main thread no such item.

#### A table removed

`fero.drop(name)` ([DROP.md](../spec/DROP.md) 3) is an own ask where this process has a server and the call names no others. One whose name is not open here is opened for it, with no handle, and a call that comes to it meanwhile is not run. Kind 17 says that a table is gone, whoever removed it:

- The resource closes as at its last handle's `close()`, and call 8's close says `dropped`, so that its files go. Each handle and each deriver on it is told.
- An open that still waits goes on under a new number: it asks for the name again, and gets its next table. So does a removal asked here that had not named its table yet. Kind 10 of the old number, on its way as the table went, is passed over.
- An open of the name made while a removal goes on here waits for its end, each removal's where several do.
- The last handle's `close()` while a removal goes on here leaves the resource open for it, until it ends or is refused.

#### The server the opens share

The first open that needs it starts the process's one server, and the close of the last resource ends it; [SHELL 2.12](../spec/SHELL.md) says how, for a client too. `Main` counts the handles of each resource, and a deriver's hold as one. When no app's resource is left it tells the shell, which stops a macrotask later if that still holds. So a handler or a deriver that closes the last handle in the middle of a step ends its step first, and an open made meanwhile keeps the server. A test world gives `Main` no such call: its runner ends each life.

An open that waits (kind 15) is said in the server's log, as one line; its words are `waitLine`'s in `server/main.ts`, the one place they are made. The shell asks the addon why it waits (SHELL 2.8, `why`). Of a table another server holds and this one reads along with (DISK 2.13) nothing is said: its groups are in `health()`, each with the role `reads` and how far it has read. Else the line is one of four:

- *Another server holds the table* ([DISK 2.10](../spec/DISK.md)): the holder's address, its computer and its record's file, and that the open goes on when that server stops, or when a person who knows it is gone for good deletes that file.
- *The disk has no room* (DISK 2.3): `disk-full`, the system's words and the table's folder. The open goes on once its files fit.
- *The table is broken* (DISK 2.3): the refusal's words. An open not yet answered fails with them, a `FeroError` whose code is the refusal's name, and so does each later open of the name.
- *Neither*: the home copy has heard of no leader for 10 s while it may not stand (HEAL 2.3). Only a server whose `hosts` names several addresses can be in it, and the line names the store's file for the name (`objects` beside the dir, SHAPES 6.1's name hash).

Until a leader of the table's home group is known, `health()` lists it under `waits`: its name, the state (`waits for a holder`, `waits for room` or `broken`), since when, the file the line names (the table's folder for the last two) and the line. It is said again when its words change, as when another server holds the table now, or when the table was led here in between, then lost.

`server/config.ts` alone reads flags, `FERO_` variables and `fero.opt.ts` files (`config-cascade.1`, `.2`; [CONFIG.md](../spec/CONFIG.md) has the order, the refusals and the client pin).

#### `fero.spawn`, clocks and ids

`fero.spawn` starts a child process, for scripts and checks (`spawn.1`; [SHELL 2.12](../spec/SHELL.md)). A world refuses it. There, every clock and random byte of the client and the server is the world's, seeded (`world.2`). `fero.now()` and `fero.id()` read them, and a handler's `ctx.now()` and `ctx.id()` (`world.5`).

#### What the world opens

On `base`, each server life opens both resources, and tries the name `nowhere`, which must be `unbound`. It writes one row of `totals` twice, each to end `done`, then opens `totals` again, writes and closes at once: that write must end `closed`, outcome `refused`. The `open` monitor (5.2) reads them.

`server/test/` holds this section: `open.test.ts`, `own.test.ts`, `config.test.ts`, `live.test.ts`, `alone.test.ts` and `spawn.test.ts`; Node's rows are in `crates/kernel/tests/node.rs`.

### 2.11 Links, frames and `flow`

Node owns one `flow::Links` ([the client's page](../client/DESIGN.md) 2.10) and calls it inside its own step. So every input `flow` reads is on the tape, and a replay makes every message again. Each kernel thread's Node has its own, so `flow`'s caps count a thread.

In the live server a link thread owns the socket: it dials, checks the peer's `HELLO` (against `hosts` too), cuts frames and reads them into parts ([SHELL.md](../spec/SHELL.md) 2.7). Node repeats the checks below, since the world, a replay and the tests step it with raw bytes.

#### A link comes up

- `LinkUp` carries the peer's `HELLO` body and a link number below 2^31, since inside Node bit 31 names a local link. A second `LinkUp` on a link that is up is the caller's fault, a panic.
- Bytes that do not read, or a version other than 1, close the link `bad-shape`. Another project closes it `wrong-project` (`links.2`).
- One link a peer (`links.1`). A member's newer link replaces its older one, which closes `ended`. Each client link is a peer of its own, since a client's member id is zero. Two servers that dialled each other at once would each close a different link, so only the lower member name dials (SHELL 2.7).
- Node's own `HELLO` is a view, `Node::hello`. The link layer sends it first, at once, at both ends. It cannot be an effect of `LinkUp`: that input holds the peer's `HELLO`, so two servers would each wait for the other.

#### A frame comes in

A frame is read whole before any of it goes on (`links.3`), by `wire::parts::read`, the function the link thread also uses. The live kernel thread is lent parts already read (`links.8`).

- From any peer: `PING`, `ASK`, `SUB`, `END`. From a member alone: `ANSWER` and the Raft verbs. A second `HELLO`, a `SNAP` or a `DELTA`: never.
- Any fault closes the link `bad-shape`, and none of the frame goes on: a bad header or checksum, another version, a verb not taken, a body its strict reader refuses, a client link's call number that does not rise, a Raft verb that does not name the link's member and this server. (`links.4` and `links.7`, the caps and Raft's bound: SHELL 2.7 and 3.2.)
- A frame on a link that is not up changes nothing: it can come after the close.
- The messages go on in the frame's order: asks to the routing and answers to the relays (2.5), `SUB` and `END` to `flow`, a member's `PING` to writer time, Raft verbs to Raft (SHELL 2.6).

#### An `ASK` in another form

`links.5`: an ask whose bytes are legal but not in the one legal form is encoded again before it goes on. The strict read comes first, so a legal ask costs one read. Only when it refuses a long `varint`, a float holding a whole `i32`, or a NaN in other bits does `wire::again::ask` write the legal bytes, which are then read strictly. Bytes with no single meaning, such as a key named twice, close the link with no answer (SHAPES 1, 4).

#### What Node gives `flow`

- At an open: each group held, named by the resource's number and the group.
- At each entry applied: `Applied`, every index in order, Raft's own empty entries too. It carries the mark of the strict read when one was made, so the checksum runs once (`batch-checksum.1`).
- `Loaded`, once a life, when the group has applied the index the life's first `Committed` named (`subscribe.4`, Node's half). It names the last entry applied, which `flow` heard no `Applied` of when a save gave the rows. It waits for the *first* commit, not the last: a busy group whose commit runs ahead must still load. A restore that ended with no row, since its table was lost (spec/DISK.md 2.13), loads the group too. When the next one begins with a save, whose rows `flow` does not hear of, `Unloaded` ends who read the group so, and `Loaded` comes again once all is here.
- `Sent`, with only the share of the count that falls on `flow`'s bytes.

A peer's `SUB` and `END`, call 3, a link's end and a log read go straight on. A `SUB` for a resource not open, or for a group past 1, ends `retry`; a client's for a table lost, and each it had there, ends `moved` (spec/DISK.md 2.6).

#### Local readers (call 3)

They use local link 0 alone, since items of kinds 1 and 11 name no link. A call that is not one readable `SUB` or `END` is the caller's fault. The call gives 0, and its outcome comes up as items: each batch whole as kind 1, the end as kind 11. Node copies a batch when `flow` names it, not at the take, since the ring may drop it before then (`subscribe.6`, Node's half).

#### Pictures

`flow` asks for a picture, and Node walks the group's rows into it across steps, while the link has room. A step walks at most `WALK_PLACES` (4,096) places and `WALK_BYTES` (64 KiB) in all. Stopped at that bound, the shell steps a `Tick` at once (`Node::walk_owed`).

A picture is the rows as they stood at its start. So Node saves a copy of a row not yet walked before an apply changes it. The copies count in the link's queue and can close it `backpressure`.

A partition's picture and a one-time read walk their own rows' places alone, in groups the room's ([client/DESIGN.md](../client/DESIGN.md) 2.10).

#### The log read: a reader below the ring

When a local reader's cursor is below the ring, Node keeps a **feed** for it, shown by `Node::feeds()`. Whoever steps Node answers with `NodeIn::Log`:

1. a `LogFrom` when one is owed: the log's first kept index, and each slot's last change below it;
2. then each `Past`, up to the feed's `to`. At most `Dials::past_cap` (1 MiB) goes in a row while other inputs wait.

A new ask of `flow`'s raises `to` and owes a `LogFrom` again. A feed ends when it reaches `to`, at its reader's end, at a `SUB` or `END` of its number, and at its resource's close. A place the log no longer holds ends the reader `expired`.

A live server's kernel thread reads the batches from its journal (`crates/io/src/kthread.rs`); the world reads them from its copies' logs.

#### Frames out

At a step's end Node tells `flow` of the step's closes, walks the held pictures, and calls `Links::seal`. A link's `flow` messages go in frames of their own, after Node's own (SURFACE 5.19 pick 3), so no answer waits behind a reader's credit. No `flow` message passes 2 MiB.

`link::seal` writes every frame and its version (`cluster-version.1`), but where a link thread joins two threads' client frames into one.

`flow` closes a link `backpressure` after the frame with its `END backpressure`. `out.closed` gives each link closed and its code; no message carries the code to the peer. The caller sends a step's frames before it closes the step's links.

#### Faults

`Node::faults()` keeps what `flow` could not take, and Node goes on. After a faulty `Applied` the group's subscriptions end `retry`, and it serves no more in this life. After a faulty log read that reader alone ends. The first can happen: a leader applies from its tail's rows, so `flow`'s read is the only check there of the bytes Raft handed back.

At a resource's close each subscription to it ends `retry`, since another server may have the table open, and its two `flow` groups go, their rings with them. A later open gets a new number, so nothing is served wrong.

### 2.12 `#sessions`: the leader's half

A session holds a **lease**, a row of `#sessions` that its client renews ([the client's page](../client/DESIGN.md) 2.7; `presence-rows.1`). A server life's own client holds one too. `kernel/src/sessions.rs` is the leader's half. The shell opens `#sessions` in each life, and Node knows it by the name in call 8.

- **A lease row** has one key step, a text of 16 lower-case hex digits: the session's id, not 0, bit 63 clear. Its value is not read. Any other row is passed over.
- **The table** holds, for each lease, its version and the writer time of the batch that last wrote it. It is made from applied entries alone.
- **The end** is that writer time plus `session_ms` (10,000 live, which no setting changes; the world's is 1,500). A lease has lapsed once the writer time a batch sealed now would carry is past its end (`writer-time.6`).
- **The lapse writer** (`presence-rows.2`): at each `Tick`, a copy that leads a group removes each lapsed row with no remove already out, guarded at the version it holds. A renew that got in first makes the remove `conflict`, and wins. The writer starts `election_ms` (10 Raft ticks) after the copy's gain (`presence-rows.3`). A gain before the life's first tick counts from that tick.
- **Its stream** comes from the life's seed and is never registered. Numbers go from 1 in each slot, each naming the highest answered `done` before it, so none is refused `gap`. After any other answer, a row still lapsed gets a remove with a new number at a later tick. The numbers live on across a close of `#sessions`: number 1 again would be answered as a repeat, with no record. Its answers go to the writer alone.

#### A lapse reaches the groups

On applying a lease row's remove, Node feeds the session (`Input::Lapsed`) to every group of every *other* open resource. A resource opened later is fed the life's whole set. Only an applied entry feeds (`client-sessions.9`).

Each group's leader then ends the session in its own log, at the first attempt that is not a repeat. Every later attempt is refused `lapsed` (code 60), once that end has committed (`client-sessions.5`; [the kernel's page](../crates/kernel/DESIGN.md) 2.5). The client waits for each open write's own answer and tells none `unknown` (V5-54). Do not answer at the feed instead: a write already taken could then land after its client was told it did not.

`#sessions`' own groups are not fed. A session's only later attempt there is a guarded renew, which meets `conflict`.

With several kernel threads no thread learns of another's apply in the same step. So a lapse crosses in two phases: first every other thread holds the session's attempts, then the entry applies (SHELL 2.15).

#### A server life's lease

The life's client is made with `lease: true` and renews every third of `session.ms`. `Main.due()` names the next renew, and the shell steps when it passes. `Main.tickersDue()` leaves the lease out, for a wait that must end: a lease is always due. An own write may end `lapsed`; the client then takes a new session at once.

A deriver's marks (streams with bit 63 set) and the slot leader's stream 0 have no lease. Which lease binds a run's stream is open (7.2). So a handler's `while: 'session'` is `bad-arg` (`IN_HANDLER` in `run.ts`; SURFACE 5.17 pick 1); a tie on a mark or in stream 0 is `BadKind` in the kernel.

### 2.13 A fresh point: a group's read index

Reads on the main thread see applied state, which lags. A **fresh point** tells the main thread when its server's copy of a resource holds every entry committed before it asked. The deriver asks one before it stops for good at `expired` ([its page](derive/DESIGN.md) 2.7).

It rests on Raft's read index (`raft-readindex.1` to `.3`): one round of heartbeats, no log entry. The round cannot be left out: a leader may have lost its lead and not know. A write as a barrier would put a record in the user's resource.

1. `Main.point(name)` makes call 9 and gives a promise: true when reached, false when not. Points count from 1 in a life. A resource not open is the caller's fault.
2. If either group knows no leader, the point ends not reached at once, since Raft would drop the ask without a word. A table this server follows (DISK 2.13) has none, but its holder, once the link to it is up.
3. Else Node asks each group's Raft for a read index, or the holder's, over the link. The ask's context is a tag of the life, from its seed, and the point's number. Without the tag, an old life's answer could end a new life's point, since Raft's messages outlive a crash. A read state of another life is dropped.
4. A group is reached when its copy has applied its read index, and the point when both are. A take then gives kind 12, after the take's notices and answers, so reads made after it see every entry up to the point.
5. A point still open at the first `Tick` `fresh_ms` after its call ends not reached. One asked before the life's first tick counts from that tick. `fresh_ms` is two election timeouts; a longer wait gains little, since Raft dropped most late asks.
6. A close drops the resource's points with no item, those ended and not yet taken too, and the main thread settles them false.

"Not reached" is common just after a start, before a heartbeat names the leader. The caller asks again; the deriver takes it as a failed life, never as a reason to stop.

With several kernel threads the line's hub numbers the point and each group's thread ends its own half. A half reached is told only once its group's window owes the next take nothing, since a read answers as of the last gather (SHELL 2.15): a window whose rows were all made and removed owes none (SURFACE 5.15).

## 3. Bytes

This page draws no bytes. [SHAPES.md](../spec/SHAPES.md) does: values (4), batches (5.3), frames and `HELLO` (7.1 to 7.3), asks and answers (7.5), the live link (7.6), the line's calls, hand-ins and items (10.1 to 10.3), the tape (10.4), notices (10.6). In two code comments this page's E8 is an answer's field 12 (7.5), and its E9 is call 3 with kinds 1 and 11.

## 4. Rules

### 4.1 The marker in TypeScript

`client/src/rule.ts` holds it, since the server imports the client's code and never the other way round. A rule wraps a block, a guard or a value; the file's header shows all three. `RULE_OFF=<id>[:rust|:ts]` switches one id off, in one half if it names one (`client/src/rule-env.ts` in a test process; the module's `rule_off` for the world's Rust).

A plant on seeds is `RULE_OFF=<id>[:rust|:ts] node world/run.ts --plant <config>`, on seeds 1 to 20 unless `--seeds` says. Each seed runs first with every rule on, where it must be green, then with the id off. It ends at the first red: `ok plant <id>: red on <config> seed <s>, <text>`. A planted seed that stays green runs again and must give the same line (`same-bytes`); with no red it ends `FAIL plant`. `RULE_OFF` without `--plant` is refused, so a plant never passes for a green run.

### 4.2 Ids held, with a switch, and their plants

Each table (5.3) runs again with the id off and must go red. `world/sweep/tally.txt` is the kept reading of which seed and monitor catch an id. No seed catches N2, N13, N15 or N17, nor N12's Rust half or N10's half in the client.

| Plant | Id | Site, and what it does off | Table |
|---|---|---|---|
| N1 | `route-forward.1` | `route.rs`: the ask is dropped, no answer | N-route |
| N2 | `route-forward.2` | `relay.rs`: `moved` loses its `where` | N-relay |
| N3 | `route-forward.3` | `relay.rs`: `retry`, not `unknown` | N-relay |
| N4 | `client-sessions.14` | `relay.rs`: the copy is forwarded again | N-relay |
| N5 | `slot-table.3` | `route.rs`: the refusal is not sent | N-refuse |
| N6 | `cluster-version.1` | `link.rs`, `io`: version 0 | N-frame |
| N7, J13 | `main-wake.1` | `node.rs`, `io`: a wake with no take between; `main.ts`: a take after the hand-in | N-wake, J-turn |
| N8 | `links.1` | `link.rs`: the older link stays | N-link |
| N9 | `links.2` | `link.rs`, `io`: another project is taken | N-link |
| N10 | `links.3` | `link.rs`, `io`, the client: the rest of the frame goes on | N-frame |
| N11 | `links.5` | `link.rs`, `io`: kept as sent | N-frame |
| N12 | `client-sessions.5` | `sessions.rs`, `handoff.rs`, `judge.rs`: no feed, no hold, no refusal | N-sessions |
| N13 | `client-sessions.9` | `sessions.rs`: fed at the lease's end, before its remove commits | N-sessions |
| N14 | `presence-rows.2` | `sessions.rs`: fed with no entry | N-sessions |
| N15 | `presence-rows.3` | `sessions.rs`: no wait after a gain | N-sessions |
| N16 | `writer-time.6` | `sessions.rs`: a lease never ends | N-sessions |
| N17 | `subscribe.4` | `live.rs`: `Loaded` at the open | N-flow |
| N18 | `subscribe.6` | `live.rs`: a batch copied at the take | N-flow |
| J1 | `methods.2` | `run.ts`: `ctx.at` is the root | J-run |
| J2 | `methods.10` | `run.ts`: the last writes are dropped | J-run |
| J3 | `writer-judging.10` | `run.ts`: the end goes before the run's own asks are answered | J-run |
| J4 | `stream-numbers.15` | `run.ts`: the life's stream | J-run |
| J5 | `open.1` | `open.ts`: always a client's open | J-open |
| J6 | `open.2` | `open.ts`: resolves at call 8 | J-open |
| J7 | `open.6` | `open.ts`: a closed handle's writes left waiting | J-open |
| J8 | `open.8` | `open.ts`: `listen: false` asks for three voters | J-open |
| J9 | `fault.1` | `main.ts`: no fault boundary | J-turn |
| J10 | `world.1` | `open.ts`: an unbound name opens | J-open |
| J11 | `world.2` | `client/src/world.ts`: the machine's clock and `Math.random` | `sources.test.ts` |
| J12 | `world.5` | `client/src/world.ts`: the machine's clock in a handler | same-bytes, on `methods` |
| J14 | `data-backing.5` | `backing.ts`: a key is its row number's text | J-backing |
| J15 | `data-backing.3` | `backing.ts`: call 7 is never made | J-backing |

N17's and N18's ids have sites in `flow` too, and a switch turns off both, so each needs a row that only Node's site can turn red. J9 is planted on `base` with `--readers`. J3, J9, J14, J15, N17 and N18 are halves of other pages' ids, and 4.4 counts them there.

### 4.3 Ids held without a switch

- `system-resources.1` (2.4); `cluster-version.4`, one format; `spawn.1` (`server/spawn.ts`); `fold-all.6`, by wall 2 (1) and a J-backing row.
- `raft-leader-transfer.2` in Node (2.5), `writer-time.1` and `.2` in Node's clocks (`time.rs`), by three rows of `crates/kernel/tests/raft_door.rs`.
- Halves of the client's ids: `whole-hold.1`, `fold-all.4` and `hold.1`, by a J-backing row and the `outputs` monitor.
- `subscribe.31`, the close on `flow`'s word, by an N-flow row. A switch would turn off `flow`'s sites too, and no close would come.

### 4.4 The slice's T4 tally

`node world/tally.ts` counts slice 1's switched ids. A half (Rust or TypeScript) is caught by a named test, which must go red with the id off, or by one of a configuration's seeds 1 to 20. An id is caught when every half is, and never when it has no site. A new switched id goes in the script's `PAGES`. The script runs every test and seed again unless `--resume` is given, since the code may have moved.

| Page | Ids | Switched | Caught |
|---|---|---|---|
| [the kernel's](../crates/kernel/DESIGN.md) | 42 | 34 | 34 |
| this one | 30 | 26 | 25 |
| [the client's](../client/DESIGN.md) | 67 | 56 | 56 |
| [the deriver's](derive/DESIGN.md) | 14 | 14 | 14 |
| [the recorder's](../spec/RECORDER.md) | 5 | 5 | 5 |

The bar is 85 % of all 135 (115) and of each page's own. 134 were caught in the last whole run, 98 by seeds alone. The one missed was `world.5`, which had no site then; on `methods` its first seed turns red now. The slice's other ids are held elsewhere: `data`'s 11 by its suite, the shell's 36 by SHELL 4, the Raft port's 70 by etcd's tests.

## 5. Tests

### 5.1 Configurations: the one table

A configuration is a row of `CONFIG` (`world/wasm.ts`) over a `FullConfig` (`crates/sim/src/full.rs`).

| Name | What it is |
|---|---|
| `base` | three servers, two clients, `orders` and `totals`; 400 ticks of chaos (below); the scripted frames (2.1) |
| `solo` | one server, one client, `orders`; crashes alone, each message one tick; TEST-01's world |
| `derive` | `base` with a deriver on server 0 |
| `crash` | `derive`, crashes three times as likely |
| `two` | `derive`, with a second deriver of the same name on server 1 |
| `behind` | `derive` with an 8 KB ring, its deriver stopped until the ring has passed it |
| `cut` | `behind`, with the log cut too, and server 1's deriver |
| `cut-one` | `behind`, with the log cut too and `crash`'s crashes |
| `methods` | `base` with no scripted frames; clients call `totals`' methods; the longer heal (2.1) |
| `checked` | `methods` with both resources opened with a check that turns down one change in five; clients also remove rows of `orders` |
| `judge` | `methods` with no calls; clients also write to four rows of `orders` with every op, guard, batch, ttl and touch (SURFACE 5.1) |
| `churn` | `base` with tiny `flow` dials, rows removed and links made again ([the client's page](../client/DESIGN.md) 2.18, 2.21) |
| `disk` | `base` with drawn flush times and `crash`'s crashes (SHELL 5.1) |
| `lapse` | `base`; client 0 stops once, with a write open, until its lease has lapsed |
| `text-key` | `base`; each server life builds views over `data` |
| `still` | three servers, one client, no chaos; 10,000 whole-row sets; run by name only ([RECORDER.md](../spec/RECORDER.md) 5.4) |

The chaos of `base`, a tick: a chance of 2 in 100 to crash a server for 3 to 12 ticks, and the same to cut one off for 5 to 14. One message in 20 is lost between servers and one in 50 to or from a client, and each takes 1 to 3 ticks. The world's Nodes run with `fresh_ms` 20, `session_ms` 1,500 and `election_ms` 10, and `flow`'s own dials unless the table says.

Each life asks fresh points on `base`, `crash`, `cut` and `disk`. Every configuration runs under each `--threads` setting (2.1). **Not built yet:** `leader`, `part`, `twice`, `slow`, and the scripts `tail-restart` and `many` (7.2).

### 5.2 Monitors

Every seed runs all that apply, and a red line names its monitor. The client's, the deriver's and the tape's are on their pages; `durable`, `one-leader`, `raft`, `leader` and `journal` are in SHELL 5.1.

| Monitor | It holds that |
|---|---|
| `frames` | every frame a Node sends reads strictly, a bad frame closes its link, and an ask is forwarded once at most |
| `node-asks` | each ask Node reads gets one answer, a forwarded one by its deadline; each own ask gets one kind 9 |
| `world` | another project's `HELLO` is closed, each `Sent` is the bytes handed out, `Past`s are paced, no unbound resource is opened |
| `turn` | a turn takes only after a wake, and each wake gets its turn by the next tick; one turn a server a tick; a woken turn's first take gives an item, or lets go rows made and removed since the wake (SURFACE 5.15); each take is in 2.5's order; at most one hand-in; a turn that throws is red |
| `open` | an open resolves only after kind 10 for its number; none is refused or waiting at the end; an own write ends `done`, `closed` or `lapsed` |
| `flow` | `Node::faults()` is empty; a local reader gets each batch once, in order |
| `fresh` | at a reached point each group has applied, and the main thread can read, at least the highest commit any copy held at the call; every point ends |
| `outputs` | a server's kept views equal fresh ones, any server's on the same rows, and the log's fold |
| `run-writes`, `run-reads`, `step-writes`, `call-ends` | each write of a root run is followed to its end; a run's read is not behind its own write; each call ends once, a path method on its own path |
| `check-holds`, `check-saw` | on `checked`: each change in the committed log passes the app's check again, on the row right before it; a refusal an app reads is the check's own word, on a row the log held since the version the app last knew ([RULES.md](../spec/RULES.md) 6) |
| `log-end`, `ttl` | on `judge`: the log of each of those rows, and what its writers were told, are what a plain model makes of the same writes; a row goes once its end has passed, never before (SURFACE 5.1) |
| `after-lapse` | in the committed logs, a group holds nothing of a session after its end there, each end comes after the lease's remove, and no write told `lapsed` is in the log. At Node (SHELL 5.1): once a life has applied a lapse, it judges nothing of that session but its end |
| `lapse-writer` | each lease is removed at most once and never written after; client 0's stopped lease is removed |
| `finish` | the heal settled (2.1), every copy holds the same rows, and each acked write reads at its version or later |

Not held: a server life's own write told `lapsed` is looked for in no log (7.2). `--reach` fails a run that never met the case a configuration is for.

### 5.3 Event tables

One input a row, with no world.

- `crates/kernel/tests/node.rs`, a table a file of `nodes/`: N-route, N-relay, N-refuse, N-wake, N-link, N-frame, N-flow, N-held, N-own, N-call, N-fresh. Beside it, `sessions.rs` holds N-sessions, `lapse.rs` the group's half, `threads.rs` and `hub.rs` several threads, and `credit.rs` credits and the grant (SURFACE 5.19's P3 and P5).
- `server/test/`, on a scripted line (`stub.ts`, which reads a hand-in as Node does): J-turn, J-open, J-run, J-backing and J-fresh, each in the file of its name, with `own.test.ts`, `ask.test.ts` and `step.test.ts`.

### 5.4 Pins

**Counted.** A plain write makes no crossing into JavaScript, and a lapse runs none. A step makes at most one wake. A turn ends at the first take without kind 13 and makes at most one hand-in. A resource nothing listens to gets notices of flags, row number and version alone.

**Timed.** TEST-01, on `solo`: 200 seeds within 1 s, and a fresh world within 5 ms at p99 of warm worlds (V5-31). It is `node world/run.ts --config solo --seeds 1..200` alone on the machine, three runs, and the middle one's drain line on the error stream is read; `base` is recorded beside it. Missed: 11,837 ms and 93.7 ms on the owner's laptop, checks and tapes included. It is owed: one round of cuts on the test world, when its time slows the build (V5-63).

### 5.5 Gates

`node tools/gates.mjs` runs them, and its table is the list. Comments that name a gate by number mean: 13 `line-check`, 14 `walls`, 15 `typecheck` and the `ts-*` rows, 16 the `world-*` rows, 17 a plant. What the table cannot say:

- **13**: a call is in three places, `server/line.ts`, SHAPES 10.1 and 2.6's sketch, and a new one goes into all three in one commit.
- **16**: each seed line must equal the kept one in `world/sweep/` (`group`'s, and `one/` for one kernel thread). A change that moves the lines says why in its commit and keeps the new ones, and a kept file is replaced only by a green sweep. The rows run six configurations on 200 seeds.
- **17** has no row. For each id a change adds or moves, and each half of it, `RULE_OFF=<id>[:rust|:ts] node world/run.ts --plant <config>` must end `ok plant`, or 4.2 says that no seed catches it; and its event table must be red with it off (`node tools/bite.mjs` for TypeScript's).

The sweep, by hand, is `node world/sweep.ts`: every configuration but `still`, seeds 1 to 1,000 each, in 10 shards, two at a time. A red seed stops its shard. It writes a file a configuration and `summary.txt`, with each configuration's time a seed and its reach counts, under `target/world/sweep/`. `--resume` keeps the shards already ended. `--kept` holds each line to the kept one.

## 6. Order of work

What this page designs is built, but for:

- the hold of a method that acts alone ([STEPS](../spec/STEPS.md) 4);
- the scripted configurations, and the model bound that 2.5 owes (7.2);
- founding through the store, in place of the fixed layout (HEAL 2.1, 2.3), and a clean stop that hands its groups' lead away (HEAL 2.7);
- a server with no socket under `listen: false` (2.10);
- a bound on notices the main thread has not taken, and notices cut to the listeners' fields (2.8);
- the log fed to a live reader below the ring (2.11);
- a round of cuts on the test world's speed, when its time slows the build (V5-63; 5.4).

## 7. Risks, open points and owner points

### 7.1 Risks

- **1. The world is slow.** It misses TEST-01's bar (5.4). Most of a seed is the checks, the client's monitors and Porcupine first; the drain is about a third (provisional).
- **2. App code awaits something that is not fero's**, such as a timer or a file. The run then ends at no fixed place, and a replay of it breaks. In the world `finish`, TEST-02 and the call replay see it. Nothing sees it in a live server.
- **3. One change, several pages.** This page and the client's share `client/`: the rows `walls`, `ts-client` and `ts-server` run on a change to either.

### 7.2 Open points (the builder's)

#### The product

- **A client-role open in a server's process.** It runs on the process's client, over sockets (`links.1`). Should it use the line instead when the process is itself a server of that cluster? Closed when one of the two is picked and tested.
- **An item larger than the take's room.** A take cuts only kinds 7 and 8 into parts. Any other item that does not fit `TAKE_ROOM` (1 MiB) stops the server: a batch near its own 1 MiB cap makes such a kind 1 item, and one listened row past it such an entry. Closed when a take can say that its room is too small, or can cut the item (SHAPES question 27).
- **Streams with no lease.** A run's stream and a slot leader's own stream 0 belong to no session, so no lapse ends them (2.12). Which lease binds them, if any? The draft is the lease of the server life that runs them.
- **A run stream's id is never let go.** The life's client keeps each run's stream id (`#ids`), so a server that runs many calls grows. Closed by [METHODS](../spec/METHODS.md) pick 13.
- **A run's end held by an own ask its step's tick ended.** A run's end waits for its own asks (`writer-judging.10`), and `finish()` reads the runs before it ticks the life's client. So an own ask that the tick ends, at its deadline, lets the end go only at the next step, which on a quiet server can be long after. Closed when that end asks for a step too.
- **Two resources in one turn.** `data` hears one commit a resource, so a view over two resources shows the first change before the second. Is that right for an app? Closed with the read surface.
- **Whether a backed source broke.** `server/backing.ts` reads `broken` and `disposed` off `data`'s node, which its types leave out. Closed by a public field in `data`.
- **A version past epoch 63.** The backing throws on it, since `data` takes a version as one number (SHAPES question 7). Closed in `data`, before a restore can raise an epoch.
- **What a long life holds.** The set of lapsed sessions in each group's judge only grows. RT2's 24-hour run (SHELL 5.5) is to show what it costs.
- **What call 3 gives.** SHAPES 10.1 says "a sub number, or a code". Node gives 0, and every outcome comes up as a kind 1 or kind 11 item. Closed by SHAPES saying so.

#### The world and the models

- **Configurations not built.** `leader`, `part` and `twice` are this page's, `slow` the client's, `tail-restart` and `many` the deriver's. So no seed scripts a leader's proposal dropped while it hands its lead away, nor a server cut from its peers alone. Each is a scripted event in the Rust world.
- **Ids no seed catches.** An event table alone holds `route-forward.2`, `client-sessions.9`, `presence-rows.3`, Node's half of `subscribe.4` (it needs a copy that lags on a restart), and the client's half of `links.3` (4.2). Node's half of `subscribe.6` goes red on seeds only together with `flow`'s. A seed catches the Rust half of `client-sessions.5` with one kernel thread, but not with several. Closed by a seed each, or by a line that says a table is enough.
- **Chaos is shorter than the resend span.** A seed has 400 ticks of chaos, and a client resends after 1 to 2 s, so most resends come in the calm heal: up to 4,300 ticks, and 10,300 on `methods`, whose calls may wait out their 10 s deadline. A dial for the deadline would shorten it.
- **A server's own write told `lapsed`.** The world counts it as ended and does not look for it in its group's log, as it does for a client's.
- **A model bound owed.** No model runs this case: a resend refused outside the log and told `unknown`, while an earlier copy of the same ask is in flight, and the hole that follows (2.5). The plain model the kernel runs beside takes it (`crates/sim/src/beside.rs`). It is due before a leader answers any not-now code (70 to 89).

### 7.3 Owner points

None has a number, and each is due by slice 4.

- **`dispose` on a server handle's `data`.** `data`'s type offers it. Today the next read of the handle makes a fresh source. Should a server handle offer it at all, and what should it mean?
- **A sum after a NaN row has left.** `data`'s `sum()` stays NaN by `data`'s own stated rule, while the same view made fresh does not. Should it heal?

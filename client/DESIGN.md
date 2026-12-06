# The client's design: the client and the live link in slice 1a

This page is the design of slice 1a's client and of the live link, both halves, written before their code. It is a design, not code. Code and commits can cite it by section, as "client DESIGN 2.5".

## Before you read

**What it designs.** The TypeScript client for Node in `client/`: the client's half of `fero(name)`, the lens, `get`, `connect`, plain writes with one condition (`if: { version }`), one method call, a named refusal for the rest. The writer's side of judging: the session and its `#sessions` lease, stream numbers, resends, routing, answers. The client's codec. The live link, both halves: the client's subscriptions and fold through `data` 5, and a new Rust crate, `flow`, that moves committed bytes to links. The monitors and planted mistakes that check them over 1,000 full-stack seeds.

**What it does not design.** server/DESIGN.md owns the full-stack world, founding (two groups, the slot table, `#sessions`, the home records' bytes), the `fero()` entry, the link step and a method's server half. server/derive/DESIGN.md owns the deriver and a bare mark's slot. spec/RECORDER.md owns the trace and TEST-02's one file. The kernel's page owns the judge, the row store, the apply and stage D.

**Marks.** *(counted)* counted from files. *(checked: file)* read there. *(reasoned)* argued, not run. *(a guess)* a guess; every size and dial is one. This page ran nothing, so no *(measured)* mark. Counts as of 2026-12-06.

**Pages it cites.** BUILD, LAYERS, API, CONNECT and REQUIREMENTS are `docs/v5-space/*.md` on the `design` branch. SHAPES, NOTES, ROWSTORE and the ledger are in [spec/](../spec/README.md); V5-n are [docs/DECISIONS.md](../docs/DECISIONS.md). **The kernel's page** is [crates/kernel/DESIGN.md](../crates/kernel/DESIGN.md) ("kernel DESIGN 2.5"). **The model** is [models/leader-path/README.md](../models/leader-path/README.md), and **the model's client** is `crates/sim/src/lead_client.rs`.

**Words.** A **link** is one connection to one server, shared by every resource the two share (`links.1`). A **selection** is what a `connect` names: in slice 1 the whole resource, one subscription (`SUB`) per group. A **picture** is a `SNAP`, one group's rows at one position per slot; a **run** is one batch's records in a `DELTA`. A **cursor** is, per slot, the last position applied here. An **attempt** is one write or call; a **copy** is one send of it; a **hole** is a number its writer will never name as the number before. **The world** gives the client time, ids and links.

---

## 0. The picks, one line each

| # | Question | Pick | Why |
|---|---|---|---|
| 1 | The client's shape | a step object with no I/O (`deliver`, `tick`, `drain`); clock, ids, sockets, timers in one file | seed steps in 1a, sockets in 1b (BUILD 2.1); TEST-02 |
| 2 | Its codec | its own, in TypeScript, byte-equal to `wire`'s golden files | BUILD 2.1; the browser has no Rust (V5-23 item 1) |
| 3 | The server's half | a new crate `flow`: `no_std`, on `wire` and `rule` | BUILD 2.1 names it; none exists *(checked: crates/)*; BUILD 2.2, E-08 |
| 4 | What the kernel hands `flow` in 1a | nothing new: applied batches; `Group::rows`, `Group::table` | *(checked: kernel's view.rs)*; 1b needs ROWSTORE part 3 |
| 5 | A selection | the whole resource: one `SUB` per group, ready once both pictures are in | BUILD 3.4's L3 row; `selection.1` |
| 6 | Numbers | taken at issue, per slot; floor and number before worked out per copy | `stream-numbers.1`, `.2`, `.9`; as the model's client |
| 7 | Which answer counts | the latest copy's; no inside code reaches app code | `client-sessions.1`; SHAPES 11.7 |
| 8 | Resends | a write: same number until a definite answer; a call: only after an answer that says it was not taken | API 7; E15; STATUS 2026-12-03 |
| 9 | A call's `skipped` | read as `ok` | STATUS 2026-12-03, card 0009 call 1 |
| 10 | A call's deadline | 10 s from its making; then `unknown` if a copy left, `timeout` if none did | E15 as the model holds it; API 9. 7.3 item 2 |
| 11 | When a write resolves | at its answer; under a live selection, once its slot's cursor passes it | `subscribe.24` to `.26` |
| 12 | The session id | 8 bytes from the world's ids, new each life | `client-sessions.2`; SHAPES question 5's draft |
| 13 | The lease | a plain write to `#sessions`, then renews guarded by `version`; a `conflict` means it lapsed | `presence-rows.1`, `.2` *(reasoned)* |
| 14 | Writes before the lease commits | sent at once | `client-sessions.5`; a model may change it (7.2) |
| 15 | Routing | FNV-1a 64 of the partition's UTF-8; the fixed table; hints, then answers | SHAPES 2; `route-smart.1` |
| 16 | `get()` | the store under a ready selection; else a `SUB` of kind 3 with the floor | `get.1`, `.2`, `positions.2` |
| 17 | The fold | one `data` store per resource; one lane call per run, with versions | `whole-hold.1`, `data-lane.2`, `fold-all.1` |
| 18 | Callbacks | one commit object per run, shared by every link | `commit-object.1`, `connect.3` |
| 19 | Fan-out | a `DELTA`'s records part built once per group a round | `subscribe.32`; PERF-11 |
| 20 | The frame checksum over shared bytes | the shared part's CRC made once, combined per link | question 10's draft, with no pass per delivery *(reasoned)* |
| 21 | A slow link | a byte cap per link; past it `END backpressure`, then close | `subscribe.31`; question 18 |
| 22 | Resume | from `flow`'s ring when the cursor is above its floor; else a picture | `subscribe.20`; BUILD 3.4 |
| 23 | What is left out | refused where issued, with a hint naming its slice | BUILD 3.2; the code word is the owner's (7.3) |
| 24 | Histories | JSON lines; Porcupine nightly; a fast check in the loop | TEST-13 |

## 1. Where it sits

**Process and language.** The client is TypeScript on one Node main thread: no addon, no worker (BUILD 2.1). The server's half is Rust in `flow`: in 1a one `Flow` per simulated server, called from server/DESIGN.md's step; in 1b on the link threads. A server's JavaScript never sees a subscriber (spec/README, "Which side runs a rule").

**Files.**

```
client/src/   index.ts (open: the client's half of fero(name), which server/'s entry calls)
              world.ts (the one file with clock, ids, sockets, timers)   rule.ts (the marker, 4.1)
              data.ts (the one seam onto data 5)   client.ts (the step object)
              lens.ts  write.ts  session.ts  route.ts  lease.ts  call.ts  link.ts
              select.ts  fold.ts  connect.ts  get.ts  positions.ts  error.ts
              codec/ num text crc version slot value change record frame ask answer flow
client/test/  node --test --experimental-strip-types; golden.test.ts reads crates/wire/golden
crates/flow/  lib.rs (the door)  subs.rs  ring.rs  delta.rs  snap.rs  queue.rs
crates/wire/  new: frame.rs, link.rs, flow.rs; ask.rs grows to the whole ASK and ANSWER; crc combine
```

**Walls** (each a test, as kernel DESIGN 1.2's). `client/` imports nothing from `server/`, `crates/`, the addon or native code. Only `world.ts` names `Date`, `performance`, `Math.random`, `crypto`, timers or `net` (TEST-02). Only `data.ts` imports `data`, and no fero table keeps `data`'s rows (`fold-all.6`). No `WeakRef` or `FinalizationRegistry`: the collector never ends a link (`link-ends.1`). `flow` has no I/O, no clock, no `unsafe`, and never depends on `kernel`: a picture's rows come in through a writer its caller fills (2.10).

## 2. How it works

### 2.1 The step object

Three calls change a `Client`: `deliver(link, bytes)`, `tick(now)` (resends, renews, deadlines) and `drain()` (each link's frame). A write puts its ask in its leader's link buffer and asks for one flush at the turn's end (`queueMicrotask` live, the app step's end in the simulator), so one turn's writes leave in one frame per link (`write-surface.13`).

### 2.2 Open

`open(name, opts)` is the client's half of `fero(name)` (`open.1`). On a client, slice 1 builds `server: false` and the world's seed list; other keys are refused (2.12).

1. Link to a seed: `HELLO`, role 2, the project, the versions, member id zero, 16 nonce bytes from the world (SHAPES 7.3; `links.2`).
2. `SUB` selector kind 9, the home group's records, with the resource check (SHAPES 7.5 field 4) *(LAYERS 8.3 steps 4 and 5)*. Its picture gives the group records (members, leader hints) and the slot table. Their bytes are server/DESIGN.md's (SHAPES question 13); until then `wire` refuses every kind 4 *(checked: STATUS "Next")*.
3. The same for `#sessions`, a second resource on the same link (SHAPES question 26; the client model, 6).
4. Register the session (2.7) in the background, and resolve: "reached a server and learned the leaders, with no rows" (`open.2`). The home subscriptions stay live, so new leaders come in (LAYERS 8.3 step 7).

`destroy()` ends the handle's links; its writes in flight answer `destroyed` (`open.6`).

### 2.3 The lens and a write

**The lens** is a `Proxy` over a frozen path. A step keeps and sends nothing (`lens.1`). A call reads its last step as the verb: `a.b.set.set(5)` writes the field `set` (`lens.2`). The seven probe names read `undefined` (`lens.3`). Verbs built: `set`, `remove`, `get`, `connect`, and the root's `f.set(path, v)` and `f.remove(path)`; assignment and `delete` write with no answer wanted. Other API verbs are refused (2.12). Any other called step is a method call (2.6); with no method table in slice 1 (`methods.6` is slice 4), a wrong name comes back `no-such-method`.

**A write.**
1. *The key*: the partition, then the field path; a client holds depth 1, as `data` does (`data-store.6` is slice 4). A number in `f.set`'s path becomes its string, as the `Proxy` gives it, so every form makes one record (`write-surface.1`) and no client sends a number step past 2^53 *(reasoned; the wording is the owner's, kernel DESIGN 7.3 item 13)*.
2. *Checks where issued* (`write-surface.3`): `unencodable` for a bigint, function, `Date`, `Map`, `Proxy`, lens or nesting past 60; `invalid-key` for an empty step, `__proto__` or `Object.prototype`'s twelve names (kernel DESIGN 7.3 item 11's interim); `bad-path` at the root. Nothing is sent: the handle rejects at once, outcome `refused`; an assignment throws.
3. *Encoded once* (`write-surface.2`): the change's bytes are kept; each copy puts a fresh head (7.5 fields 1 to 13) before them. The number is taken now, per slot (`stream-numbers.1`).
4. *The handle*: a `PromiseLike` whose promise is made at the first `then`. Only the committed stage is built (SHAPES 11.6), so `received` and `replicated` are refused.
5. *The answer*: `done` with version v gives `{ key, version, attempt }` *(checked: API 6, `Ack`)*. Under a live selection that holds the partition, it waits until this process's cursor for the slot reaches v (`subscribe.25`, `.26`); else the answer resolves it (`subscribe.24`), as it does if the selection ends first. A remove of nothing answers the row's version (V5-44). No row shows before its commit is folded (`write-surface.10`).
6. *A refusal* is a `FeroError`: code, outcome, key, attempt, `current`, `retryAfter`, and a hint naming the next call (`error-shape.1`). The attempt's text is SHAPES question 29's draft: the session in hex, a dash, slot and number.

### 2.4 The session, its streams and the answers

The session's 8 bytes are the stream of every ask (7.5 field 5; the four numbers as question 9 closed them). Per slot it keeps the last number made, the open numbers and the holes. Per copy it works out the **number before** (field 10: the highest lower number that is not a hole, else 0; 0 at the first ask to the slot in this life; `stream-numbers.2`, `.3`), the **floor** (field 7: the lowest open number, `stream-numbers.9`), the **copy number** (field 8) and the **time left** (field 9: a call's deadline less now, or a write copy's resend span, *a dial the world draws per seed, as the model does*).

An answer counts only if it names the ask's latest copy (`client-sessions.1`). Then:

| Answer | A write | A call |
|---|---|---|
| `done` | resolve (2.3 step 5) | resolve with its result |
| `done`, `skipped` | resolve, `skipped` set, no version | read as `ok` |
| `gap` | again at once, with every lower open write of the stream, in order (`stream-numbers.6`) | again; a call whose copy is out is not swept along |
| `retry`, `no-leader` | again after retry-after, `no-leader` to the next guess (`route-smart.2`); `retry` is also the refusal behind the writer's live call (`stream-numbers.16`) | the same |
| `moved` | `where` becomes the group's leader; again (`route-smart.1`) | the same |
| `unknown` | again after its timer, same number | final: `unknown`; a hole (`stream-numbers.14`) |
| another refusal | reject; on copy 0 its number is a hole, since such a refusal is not logged (`client-sessions.7`) | the same |
| the link is lost | again, to the next guess | `unknown` and a hole if a copy was out; else send |

A write never sent within 10 s fails `timeout`, outcome `refused` (E15). A sent write ends only at a definite answer, at its session's lapse (`unknown`), or at `destroy()` (API 7, "Answers").

**Which side runs what** (spec/README, "Which side runs a rule"). The writer's half runs here: numbering, holes, resends, the lease's renew, routing (4.2). The leader's half runs in the kernel's Rust: `stream-numbers.4` to `.8`, `.16`, `client-sessions.5`, `.7`'s logging, `.9`, `presence-rows.2`, `.3`, `writer-time` (4.3).

**Routing.** The slot is FNV-1a 64 over the partition's UTF-8 bytes, low 12 bits: `café` is slot 3,465 *(checked: SHAPES 2; wire's `slot-text` golden)*. Never UTF-16 code units; the golden test holds it. The fixed table names the group, the group record a leader hint, and answers move it (`route-smart.1`); with no guess, the group's members in turn. A link opens on first need. The server's half (`slot-table.1` to `.3`, `route-forward.1` to `.3`) is the kernel's and server/DESIGN.md's.

### 2.5 Writer time on the writer's side

A client stamps no time and sends no clock: writer time is the members' median (`writer-time.2`). The client reads each run's writer time from a `DELTA`'s time steps (`subscribe.41`), keeps the last per subscription, and puts it on the commit object for the histories and the viewer. Its timers run on the world's monotonic clock and never meet writer time.

### 2.6 One method call

A called step that is not a verb is one `ASK` of kind 2, with the path (field 12) and the method and argument (field 18), to the leader of the path's slot; on the root lens, to any linked server, with the session in field 5 and 0 in fields 6, 7 and 10 (`methods.1`). A path call is a step of its slot's stream. While its run is live, the leader refuses the same writer's later asks to that partition `retry` (`stream-numbers.16`), and the client sends them again after retry-after: it never waits behind its own call (`kag-c0`, not `ka-c1`; V5-44, card 0008). The answer gives the result after the handler's writes commit, or a code (`threw` with its message, `methods.10`). The handler and the take are server/DESIGN.md's and the kernel's stage D.

### 2.7 The `#sessions` lease (the client's half)

At open the client writes its lease row in `#sessions`, keyed by the session's hex, as a plain write. It renews every `session.ms / 3` *(a guess)* by the world's monotonic clock, with `if: { version }` naming the last renew's version, one renew out at a time (`presence-rows.1`). `session.ms` is `#sessions`' own setting, 10 s by default *(checked: API 9)*. The lease's end is the `#sessions` leader's, in writer time (`writer-time.6`).

A `conflict` on a renew means the row is gone: the leader wrote the lapse as a remove (`presence-rows.2`). Then every open ask of the old session is told `unknown`, the client takes a new session, and each slot's first ask names 0 before it (`stream-numbers.3`; API 7). Until then it keeps sending a write a leader answered `unknown`; a leader takes no attempt of a session whose lapse has committed (`client-sessions.5`, `.9`), so none lands late.

No step of the kernel's page builds the leader's half *(checked: it names no `#sessions` stage)*: 7.2 item 1.

### 2.8 The live link: the client's half

**Selections.** `connect` on the root makes one `SUB` per group (two in slice 1), kind 1, state mode, empty cursor, each to a copy of its group: the first member in an order turned by the session id, preferring a linked server *(reasoned: it spreads readers)* (`selection.1`). Later `connect`s share it by a count (`hold.1`); the last `disconnect` sends `END` on each (`subscribe.27`).

**A picture** (`subscribe.10` to `.13`, `.37`): parts are kept until the last; then, as one change, held rows of the group's slots that it lacks are removed, rows whose version differs are put, and the group's slots take its position. That is the rules' clear and put, showing no change for an unchanged row. Ready once every group's picture is in and the cursors name every slot.

**A `DELTA`**: per record, the partition's slot and the record's sequence (`positions.1`). At or below the cursor: dropped (`selection.3`). The next: taken (`subscribe.14`), applied once (`.15`), the cursor moved on by one (`.16`). Past the next: a gap; resubscribe from the cursor. After a `DELTA`, each slot it lists must stand at its listed sequence, or the client resubscribes. A kind 1 record moves the cursor only. A bare mark ends the selection with a named fault until its slot is drafted (7.2 item 2). Unknown codes follow SHAPES 11.11 (`subscribe.42`); what the app is told is question 33, the owner's.

**Ends.** On `END retry`, leave that server (`subscribe.18`) and after retry-after subscribe elsewhere with the cursor (`subscribe.20`); `END backpressure` and a lost link alike. A resume cursor is the server's positions, never the client's count (`selection.2`). Per slot the client keeps the highest position seen in any frame or answer (`positions.2`). A frame that fails its checksum or decode closes its link (`links.3`).

### 2.9 The fold, the commit object and the callback

One `data` store per resource holds every row this process keeps, fed by both groups (`whole-hold.1`). A run's kind 0 records become `HotRecord`s (`type`, `key: [rowKey, ...fieldPath]`, `value`) in offset order and go to `data` 5's lane in one call with their versions *(checked: `data`'s data-5 branch, seam/index.ts)* (`fold-all.1`, `data-lane.2`). A version is a `number`, epoch × 2^47 + sequence by SHAPES 3.2's draft, exact only below epoch 64 (question 7). Slice 1 raises no epoch; a version past 2^53 ends the link with a named fault.

Before the lane call the fold reads each touched row once through `data`, as `prev`; `data` gives the same object for an unchanged row (`data-store.5`) and keeps versions in a column of their own (`data-store.2`). After it comes one commit object per run, shared by every link (`commit-object.1`): `diff`, one entry per changed row with `prev`, the row, its version and its partition (`commit-object.2`), plus `cursor` and `first`; no `c.version` for a whole resource *(checked: API 12's type checks)*. A link's first commit is its own, the picture as adds, a microtask after `connect()` returned (`link-ends.4`); then `fn(value, c)` once per commit (`connect.3`). The handle has `value`, `ready`, `closed`, `cursor` and a bound `disconnect`, and no `then` (`connect.1`, `.5`); `value` throws `not-ready` until ready (`connect.2`). A throwing callback goes to the fault printer as one stderr line, never into the link's step (`fault.1`).

**`get()`.** With a ready whole-resource selection here, the store, no trip (`get.2`). Otherwise one `SUB` of selector kind 3 to a copy of the partition's group, state mode, its body the partition's key, its cursor the slot's floor (`positions.2`); one picture, `END end`, nothing kept (`get.1`, `subscribe.28`).

### 2.10 The server's half: `flow`

One `Flow` per server process, with a door like the kernel's, `step(Input, &mut Effects)`.

```rust
pub enum Input<'a> {
    Loaded  { group: GroupNo, slots: &'a [u16], seqs: &'a [u64] },  // the fold is loaded at these sequences
    Sub     { link: LinkId, sub: u32, sel: Selector<'a>, mode: Mode, group: GroupNo, cursor: Cursor<'a> },
    End     { link: LinkId, sub: u32 },
    Applied { group: GroupNo, batch: &'a [u8], applied: u64 },      // a 5.3 batch this server's kernel applied
    Sent    { link: LinkId, bytes: usize },
    Down    { link: LinkId },
}
pub enum Effect { Frame { link: LinkId, parts: Parts }, NeedPicture { link: LinkId, sub: u32, group: GroupNo }, Close { link: LinkId } }
```

- **A `SUB`.** The fold must be loaded (`subscribe.1`) and at or past the cursor in every slot (`subscribe.2`), else `END retry` (`subscribe.7`); a cursor of another resource or epoch gets `END bad-cursor`. If every cursor is at or above the ring's floor, the subscription joins at the ring's first batch with a record past a cursor. Else `NeedPicture`: between two kernel steps the caller walks `Group::rows` into `flow`'s `SnapWriter`, each slot's sequence from `Group::table` (`subscribe.3`), sent in parts under a cap (`subscribe.37`). A kind 3 read walks one partition, then `END end` (`subscribe.28`).
- **An applied batch** comes only after the kernel applied it, from a loaded fold, up to the applied offset given (`subscribe.4`, `.5`). One walk hashes each record's partition and finds the slots touched (`positions.1`). The batch joins the ring, and the group's shared part (the run's count and the batch's records as they are) is built once (`subscribe.32`). Each subscriber gets its head (sub number, slots touched, runs, its first time step, `subscribe.41`) and a reference to the shared part (`subscribe.6`). The shared part's CRC is made once (pick 20).
- **The ring** keeps a group's last batches under a byte cap *(a dial: 4 MB, a guess)*, with each slot's floor. **The queue**, one per link, has a byte cap *(a dial: 8 MB, a guess)*; past it `flow` drops the unsent `DELTA`s, sends `END backpressure` on each subscription and closes the link (`subscribe.31`). An `END` from a subscriber drops it (`subscribe.27`). The link step (server/DESIGN.md) seals one frame per link per round *(BUILD 2.1)*.

**`subscribe`'s 26 slice-1 rules by half.** `flow`: `.1` to `.7`, `.31`, `.32`. The client: `.10` to `.16`, `.18`, `.20`, `.24` to `.26`, `.42`. Both: `.27`, `.28`, `.37`, `.41`.

**What the kernel and the take hand `flow`.** In 1a: each batch's bytes once applied, which the world holds since it drives Raft *(checked: kernel DESIGN pick 1)*; `Group::rows` and `Group::table` between steps; the group's slots (server/DESIGN.md). The take hands it nothing. In 1b: ROWSTORE part 3's cut, so a link thread reads a picture while the apply goes on.

### 2.11 LAYERS 8.10, walked in slice 1a

LAYERS walks a partition at depth 2; slice 1 serves the whole resource at depth 1, so W runs `chat.data.connect((rows, c) => send(c))`. (1) The root lens: no trip. (2) `until`, `signal`, loops: refused until slice 4; `disconnect` is bound. (3) A new selection, count 1. (4) Two `SUB`s, one per group, the resource check on the first per link. (5) S2's `flow`: a loaded fold past the cursor, else `END retry`; a `SNAP` per group; `DELTA`s built once per group a round. (6) W folds both pictures into one store, then takes each record only as its slot's next. (7) One shared commit object per run: `c.first`, `c.diff`, `c.cursor`; no `c.version`, no `c.text()` (`commit-object.4`, slice 4); the first call a microtask later. (8) A second `connect`: a count (`hold.1`). (9) At count 0, `END` on both.

### 2.12 What is left out, each by name

Refused where issued, with a hint naming its slice: `connect` on any lens but the root; `signal`, `until`, a `for await` loop (`connect.4`, `link-ends.3`, `.5`); `f.at` (`lens.4`); `get`'s options (`get.3` to `.5`); `set(fn)`, rooms, `batch`, every `if` but `version` (`write-surface.5` to `.9`); `changes`, `past`, `scan`, views and operators; `received`, `replicated`; `hold: 'all'` (`open.3`) and other open keys; a row key of more than one step. Each has an event-table row. Until the owner names the code (7.3 item 1), an open key gets `config` and the rest `bad-arg`.

## 3. Bytes

### 3.1 What the client writes and reads

| SHAPES | Writes | Reads |
|---|---|---|
| 1, 3 | all; a version's text with its length character | all, strictly |
| 4 | every tag; a non-integer number as tag 6, which the kernel takes from B11 *(checked: kernel DESIGN 2.5)* | every tag |
| 5.1, 5.2 | a change, inside an `ASK` | kinds 0 to 2; steps over 5 and 6; stops at must-understand, as `wire` *(checked: STATUS 2026-12-03)* |
| 7.1 to 7.3 | frames, `HELLO` | frames, `HELLO` |
| 7.5 | `ASK` kinds 1 and 2: fields 1 to 3, 5 to 10, 12 to 15, 18; 4 on the first ask for a resource on a link; 11 = 0; 13 = 1; 15 = 0 or 1 | `ANSWER` fields 1 to 10 and 12 |
| 7.6 | `SUB` kinds 1, 3, 9; `END` | `SNAP`, `DELTA`, `END` |
| 8 | | the slot table and group records (server/DESIGN.md drafts them) |
| 11.11 | | its four rules (`subscribe.42`) |

### 3.2 Draft edits for stage 0 (S0.1)

SHAPES 0 lets a draft change with no card *(checked: kernel DESIGN 7.3)*. Each is a builder's line:

1. 11.8: selector kind 3, a one-time read, first slice 1; its body the partition's key as 5.1's row-key list (`get.1` and `subscribe.28` are slice 1).
2. 7.6 `END`: `backpressure` and `bad-cursor` join its codes; question 18 closes for slice 1 with `backpressure` (`busy` stays the card's).
3. 7.6 `SNAP`: field 3's bit 2 says the resource check's answer follows, as 7.5 field 12's (question 26's draft reading).
4. 7.6 `DELTA`: a run is one batch; its records are the batch's, in order, unchanged.
5. 7.5: field 12 on a write is two counts of 0; field 4's incarnation is 0 on a first contact.
6. 11.7: slice 1 never sends `stale-attempt` (`stream-numbers.8` answers `skipped`). Questions 19 and 10 read for slice 1 as their drafts: a refusal is one byte, and the frame's checksum covers a `DELTA`'s records, which carry no batch checksum.

### 3.3 Goldens and the codec guard

`wire`'s 108 golden files *(counted: crates/wire/golden; 43 are `bad-`)* are the codec's oracle. `client/test/golden.test.ts` writes each meaning and compares bytes, and reads each file's bytes and compares meaning; a `bad-` file must be refused, by any name (`wire`'s README allows it). W1 adds files for the frame, `HELLO`, `ASK`, `ANSWER`, `SUB`, `SNAP`, `DELTA` and `END`, read alike by `wire` and the client. `record-wide-numbers`' stream is 2^53 + 1, so a stream is 8 bytes on the client, never a `number`.

The second half, the same records through the kernel's apply and the client's fold giving the same rows (`fold-all.1`; V5-23 item 3), runs on every full-stack seed as M-rows (5.1). Two STATUS open points stand in its way: a field write below an array (NOTES 50) and names a value inherits.

**Questions.** Read for slice 1 by 3.2: 10, 18, 19. Still open: 5 (the draft stands), 7, 13 (server/DESIGN.md), 26 (the client model), 29, 33 (the owner's), 34 (a client holds depth 1).

## 4. Rules

### 4.1 The markers

`client/src/rule.ts` is P6's file: `rule(id, body)` and `rule(id, body, off)`, with `rule-env.ts` reading `RULE_OFF` *(checked: probes/p6)*; the scan reads every `.ts` file *(checked: tools/rule-scan.mjs)*. P6 says the marker moves to `server/`; `client/` keeps its own copy, since it imports nothing from `server/`, and a test holds the two byte-equal. `flow` uses `rule!` *(checked: crates/rule)*.

### 4.2 Ids held here

All slice 1 in the ledger. After each id, its off form: what runs when it is switched off. "None" means a test holds it with no switch (as kernel DESIGN 4.3).

**The client, in TypeScript.**
- lens.ts: `lens.1` (none: a test counts state and sends over 10^6 steps); `lens.2` (the first verb-named step is the verb); `lens.3` (a probe name reads as a lens).
- write.ts: `write-surface.1` (a number step stays a number); `.2` (each copy encodes again); `.3` (nothing checked at issue); `.10` (none: a wall, no store write outside fold.ts); `subscribe.24`, `.26` (none); `subscribe.25` (resolves at the answer).
- link.ts: `write-surface.13` (a frame per ask); `links.2` (none); `links.3` (the checksum not checked). error.ts: `error-shape.1` (the wire's code passes through).
- session.ts: `client-sessions.1` (any copy's answer taken); `.2` (the last life's id kept); `.7`'s hole (a copy-0 refusal is no hole); `stream-numbers.1` (the last number used again); `.2` (the number less 1, holes ignored); `.3` (a new life names its old last); `.6` (only the refused write goes again); `.9` (the floor is the ask's own number).
- call.ts: `methods.1` (a path call goes to any server); `stream-numbers.14` (the call is sent again, no hole). lease.ts: `presence-rows.1` (no renew). route.ts: `route-smart.1` (again to the same guess); `.2` (final, with the inside code). positions.ts: `positions.2` (`get` carries no floor). index.ts: `open.1`, `.6` (none); `open.2` (resolve at `HELLO`).
- select.ts: `selection.1` (ready at the first picture); `.2` (the client's own count); `.3` (an applied record applied again); `subscribe.10` (another sub's picture taken); `.11` (no clear); `.12` (none); `.13` (the cursor not set); `.14` (any record taken); `.16` (the cursor stays); `.18` (stays on that server); `.20` (no cursor); `hold.1` (a `SUB` per `connect`).
- fold.ts: `subscribe.15` (a run laned twice); `commit-object.1` (an object per link); `.2` (`prev` is the new row); `fold-all.1` (a field write dropped); `connect.3` (one call per frame). data.ts: `whole-hold.1` (none).
- connect.ts: `connect.1`, `.5`, `link-ends.1` (none; `link-ends.1` is the `WeakRef` wall); `connect.2` (`undefined` before ready); `link-ends.4` (the first call synchronous); `fault.1` (the throw goes up into `deliver`). get.ts: `get.1` (the `SUB` kept); `get.2` (always a trip). codec/record.ts: `subscribe.42` (an unknown must-understand code stepped over).

**`flow`, in Rust** (`rule!`): lib.rs: `subscribe.1`, `.2` (served anyway); `.4` (taken before loaded); `.5` (taken past the applied offset); `.7` (dropped with no `END`). snap.rs: `subscribe.3` (none). delta.rs: `positions.1` (slots touched from the round before); `subscribe.6` (a group's last subscriber skipped); `.32` (the records part built per subscriber). queue.rs: `subscribe.31` (no cap).

**Both halves:** `subscribe.27` (no `END` sent; the sub stays), `.28` (none), `.37` (each part applied as it comes; one part whatever its size), `.41` (time steps all 0), in flow's subs.rs, snap.rs, delta.rs and the client's connect.ts, get.ts, select.ts, fold.ts.

### 4.3 Ids leaned on, held by other pages

**The kernel's page:** `slot-table.1` to `.3`; `stream-numbers.4` to `.8`, `.12`, `.13`, `.15`, `.16`; `writer-time.1` to `.3`; the server's halves of `fold-all.1` and `whole-hold.1`. Owed by it (7.2 item 1): `client-sessions.5`, `.9`, `presence-rows.2`, `.3`, `writer-time.6`. **server/DESIGN.md:** `links.1`, `.4` to `.8`; `link-pings.1`; `route-forward.1` to `.3`; `client-sessions.14`; `methods.2`, `.10`; `open.1`'s entry, `open.8`; `fold-all.2`, `.3`, `.4`, `.6`; `world.1`, `.5`; `spawn.1`. **spec/RECORDER.md:** `world.2`. **`data` 5:** `data-lane.1` to `.3`; `data-store.2`, `.5`.

## 5. Tests

### 5.1 Monitors over 1,000 full-stack seeds

Each runs on every seed of the full-stack world (server/DESIGN.md), over the harness's record of the client's asks, answers, frames and callbacks.

| Monitor | Checks | For |
|---|---|---|
| M-once | a write answered `done` has one record in its group's committed log, at that version; a refused attempt has none; a call's writes land once | F-02 |
| M-prefix | per client and slot, the records applied are the committed log's from the picture on, with no gap, repeat or swap | F-04 |
| M-total | at every callback, a field's sum over the client's rows equals the plain fold's of both groups at the client's cursor; so does the total kept from `c.diff` | BUILD 3.4 |
| M-rows | at every callback, the client's store equals the plain fold at its cursor | `fold-all.1` |
| M-cover | a ready selection's cursor names all 4,096 slots | `selection.1` |
| M-ryw | a write resolving under a selection finds its slot's cursor past it | `subscribe.25` |
| M-mono | a `get` never gives a row older than one this process saw | `positions.2` |
| M-order | a writer's taken writes to a slot commit in number order | `stream-numbers.6` |
| M-inside | no block-140 code reaches app code; every rejection has a code, an outcome and a hint | `error-shape.1` |
| M-finish | after the heal, every ask has one final answer and every selection is ready | the stall check |
| M-lease | with no pause past `session.ms`, no session lapses | `presence-rows.1` |
| M-flow | each subscription gets its group's committed records after its start, in order | `subscribe.5`, `.6` |
| M-time | each commit's time is its batch's writer time | `subscribe.41` |

Configurations: the model's, which kill a leader, cut the network and land a retry twice (BUILD 3.4), plus `slow` (a client stops reading) and `lapse` (a client paused past `session.ms`). The world interleaves the two groups' links: TEST-12's shuffle across groups.

### 5.2 Histories and the outside checker (TEST-13)

One history per seed, JSON lines `{ process, type, f, key, value, version, at }`: `type` is `invoke`, `ok`, `fail` or `info` (`unknown`); `f` is `write` or `cas` (a write with `if: { version }`); `at` is the world's tick. Porcupine *(named by REQUIREMENTS F-02 and TEST-13)*, pinned to a release, checks each partition's history as a register with versions, nightly over the 1,000 seeds, outside the 30 s loop. Inside it, a fast check in `sim` orders each partition's answered versions against real time. Slice 1 has no fresh read (`get.3` is slice 4), so reads are held by M-prefix and M-mono, not by linearizability.

### 5.3 Event tables

Per module, inputs to outputs with no world: 2.4's answer table row by row; each `END` code; a picture, a gap, a drop; a must-understand code (a planted kind 7, change type 3, tag 11); a link's first call; every left-out thing of 2.12. `flow`'s: each input in each state, frames byte-exact against W1's goldens.

### 5.4 Planted mistakes, fixed now

A plant is one id switched off by 4.2's off form; the full-stack seeds must catch it.

| Plant | Caught by |
|---|---|
| `client-sessions.1` | M-once: copy 0's late `absent-row` rejects a write that copy 1 commits |
| `client-sessions.2`, `stream-numbers.1` | M-once: numbers read as repeats |
| `client-sessions.7`, `stream-numbers.2`, `.3`, `subscribe.7`, `route-smart.1` | M-finish |
| `subscribe.13`, `.16`, `positions.1` | CL3: a `SUB` per record |
| `stream-numbers.6` | M-order, M-finish |
| `stream-numbers.9` | M-once and Porcupine: a refused `cas` sent again reads `skipped` as done |
| `stream-numbers.14` | M-once: a call runs twice |
| `route-smart.2` | M-inside |
| `positions.2` | M-mono |
| `selection.1`, `subscribe.37` (client) | M-cover, M-total: half a picture shows |
| `selection.2`, `.3`, `subscribe.1`, `.2`, `.4`, `.5`, `.14`, `.15` | M-prefix (`subscribe.5` under the model's `cut`) |
| `subscribe.11`, `fold-all.1` (client) | M-rows: a row removed in the gap stays; a field write lost |
| `subscribe.25` | M-ryw |
| `commit-object.2` | M-total, through the diffs |
| `presence-rows.1` | M-lease |
| `subscribe.6` | M-flow |
| `subscribe.41` | M-time |
| the rest of 4.2 with an off form | their event-table rows and 5.5's counted pins |

### 5.5 Counted pins and timed pins

Counted (BUILD 2.3): **CL1** frames per link per turn, 1 (`write-surface.13`). **CL2** encodes of a write's change over all its copies, 1 (`write-surface.2`). **CL3** lane calls and commit objects per run, 1; `SUB`s per group in a run with no fault, 1, and for a second `connect`, 0 (`commit-object.1`, `hold.1`). **CL4** `flow`'s records part per batch, 1 whatever the subscribers; bytes per extra subscriber, its head only (`subscribe.32`). **CL5** a link's queue never past its cap (`subscribe.31`). **CL6** trips for a `get` on a held row, 0 (`get.2`). **CL7** trips per call in a still world, 1 (`methods.1`).

Timed: a version's text read at epoch 0 and at a raised epoch, in TypeScript, against E-62's 50 ns bar; it closes SHAPES question 7 *(checked: spec/slices.json)*. PERF-11, 3 million deliveries a native core-second, each record encoded once *(checked: REQUIREMENTS)*, is 1b's pin on real links; in 1a `flow`'s bench is a relative reading with no bar. No other bar is set here.

### 5.6 Gates on every change

Kernel DESIGN 5.4's twelve, unchanged, and four more:

13. `node --test --experimental-strip-types client/test` ends with no failure; 1's walls are in it.
14. The codec guard's first half (3.3), over every golden file.
15. Touched TypeScript rules bite: for each id whose `rule(…)` a diff adds or moves, its event table or the seeds with `RULE_OFF=<id>` go red (gate 10's twin).
16. `flow` rides gates 1, 2, 4, 7 and 10 as the kernel does; its `switch` feature is checked as the kernel's (kernel DESIGN 1.3).

## 6. Order of work

Small commits, each green on 5.6. Sizes are lines with tests, each a guess.

| # | Commit | Waits for | Turns green | Size |
|---|---|---|---|---|
| S0.1 | SHAPES: 3.2's edits | | `ledger-gate` | text |
| S0.2 | STATUS: 7.4's lines | | `ledger-gate` | text |
| C1 | `client/`: package, `rule.ts`, `world.ts`, walls | starts now | gate 13 | 300 |
| C2 | codec: numbers to batch (SHAPES 1 to 5) | C1; starts now | gate 14, 108 files | 1,100 |
| W1 | `wire`: frame, `HELLO`, `PING`, `ASK`, `ANSWER`, `SUB`, `SNAP`, `DELTA`, `END`, CRC combine, goldens | S0.1 | `wire`'s goldens, fuzz | 1,200 |
| C3 | codec: frames and messages | W1 | gate 14 on W1's files | 600 |
| C4 | lens, writes, session, routing, the call, errors, on a scripted server | C2 | 2.4's table; 2.12; CL1, CL2 | 1,400 |
| F1 | `flow` and its `rule!` sites | W1 | its tables; CL4, CL5 | 1,400 |
| C5 | selections, fold, commit objects, `connect`, `get` | C3; `data` 5's pre-release (lane versions, version column) | 2.8, 2.9's tables; CL3, CL6 | 1,300 |
| C6 | client and `flow` in the full-stack world; harness, histories, monitors | server/DESIGN.md's world; the kernel's stage B | writes-only seeds | 800 |
| C7 | the lease and the lapse | the kernel's step of 7.2 item 1; `#sessions` in the world | `lapse`; M-lease | 300 |
| C8 | the call through the stack | the kernel's stage D (D4 after card 0009); server/DESIGN.md's method step | call seeds; CL7 | 300 |
| C9 | 5.4's plants; Porcupine; the 1,000-seed reading | C6 to C8; the client model | 5.4 caught | 500 |

C1, C2 and C4 start now on `wire`'s existing goldens. W1 adds new files to `wire` beside the kernel's steps.

**The client model** (spec/slices.json: a stall check, a lapse not yet committed, two resources on one link) runs outside this page. Two resources on one link must pass before C6 merges; if not, a link per resource, and only C3 and F1 change. The lapse must pass before C7; if not, a group's leader reads `#sessions`' commit before it takes, and the kernel's step changes, not the client.

## 7. Risks, open points and owner points

### 7.1 Risks

- Most monitors wait on the full-stack world (server/DESIGN.md); until C6 the client meets a scripted server only.
- A TypeScript codec on the hot path: PERF-09's client half is advisory in slice 1 *(checked: BUILD 3.4)*, so slowness shows there first.
- The two applies may part below arrays and on inherited names; the codec guard will show it.
- If the CRC combine costs more than a pass at small batches, a `DELTA` body checksum is a byte edit before SHAPES is fixed.

### 7.2 Open points (the builder's, a line each in STATUS)

1. The kernel's page needs a step for the leader's half of sessions (`client-sessions.5`, `.9`, `presence-rows.2`, `.3`, `writer-time.6`) and a door input for a lapse applied in `#sessions`. Before C7.
2. A bare mark's slot (server/derive/DESIGN.md). Before the deriver writes one.
3. The home records' bytes (server/DESIGN.md, question 13). Before C5 opens on them.
4. `flow`'s two caps: set by C6's `slow`, read again at PERF-11.
5. The CRC combine against a pass, at PERF-11's first run.
6. Whether writes wait for the lease's commit: the `#sessions` majority model (BUILD 5 item 12).
7. A number step in a key the client reads (STATUS, same digits): no TypeScript writer makes one; the client ends the selection with a named fault until question 34 settles.

### 7.3 Owner points

1. **The code word for what slice 1 leaves out** (2.12): a word not in SHAPES 11.7 is a card. The interim `config` and `bad-arg` are this page's.
2. **A call past its deadline answers `unknown`**, as the model does; `error-shape.3` (slice 4) says `timeout`, so a code users see changes then.
3. **A refusal at issue rejects the handle; an assignment throws** (2.3): a shape users read.
4. **An attempt's text** (question 29): users read it.
5. **The version's split** (question 7; kernel DESIGN 7.3 item 1): with 16 and 47, `data`'s float column is exact only below epoch 64.
6. **Inherited names and 2^53 at issue** (kernel DESIGN 7.3 items 11, 13): the client's `invalid-key` on the twelve names is an interim.
7. **Porcupine is a Go program**: a dev-only tool beside Node and Rust, nightly only.
8. **`connect` on a partition waits for slice 4**: SHAPES 11.8 puts kind 2 there, while `connect.1` speaks of "the lens's partition". Building it now moves kind 2 between slices.

### 7.4 The builder's lines to log in stage 0

`flow` with `rule`; the client's own marker copy; picks 8 to 10, 13, 14, 19 to 22; the twelve names as an interim; number steps made text; depth 1 on a client; no linger after the last `disconnect`; 3.2's six edits.

## Sources

LAYERS 7, 8.1, 8.3, 8.10; BUILD 2.1 to 2.3, 3.2, 3.4, 5; API 3, 6, 7, 9, 12; CONNECT 2; REQUIREMENTS F-02, F-04, TEST-02, TEST-12, TEST-13, PERF-09, PERF-11; SHAPES 0 to 3, 5, 7 to 9, 11, 12; NOTES 9, 10, 26, 36, 40, 49 to 51; ROWSTORE 3; spec/README; slices.json; the ledger; V5-23, V5-30, V5-42, V5-44; cards 0008, 0009; STATUS; kernel DESIGN; the model's page and client; view.rs; crates/wire; probes/p6; `data`'s data-5 seam.

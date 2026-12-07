# The client's design: the client and the live link in slice 1a

This page designs slice 1a's client and the live link, both halves, before their code. Code and commits cite it by section, as "client DESIGN 2.5".

## Before you read

**What it designs.** The TypeScript client in `client/`: the lens, `get`, `connect`, plain writes, one method call, the writer's side of sessions and stream numbers, routing, the codec, the marker file and the clock-and-random file, all shared with the server's TypeScript. The live link, both halves: the fold through `data` 5, and a new Rust crate, `flow`, that moves committed bytes to links and, in log mode, to a reader in the server's own process. The monitors F-02, F-04, TEST-13 and the total.

**Not here.** [The server page](../server/DESIGN.md): the world and its configurations, Node and its calls into `flow`, the layout's bytes (its E8), the line, the leader's half of sessions, a method's server half, the T4 tally. [The deriver's page](../server/derive/DESIGN.md): the deriver and its marks' bytes. [spec/RECORDER.md](../spec/RECORDER.md): the trace and the clock lint. [The kernel's page](../crates/kernel/DESIGN.md) ("kernel DESIGN 2.5"): the judge, the rows, the apply, stage D.

**Marks.** *(counted)*; *(checked: file)*; *(reasoned)*, argued, not run; *(a guess)*, as every size and dial is. Nothing here was run. Counts as of 2026-12-07. BUILD, LAYERS, API, CONNECT and REQUIREMENTS are `docs/v5-space/*.md` on the `design` branch; SHAPES, NOTES, ROWSTORE and the ledger are in [spec/](../spec/README.md); V5-n are [docs/DECISIONS.md](../docs/DECISIONS.md). **The model** is [models/leader-path/README.md](../models/leader-path/README.md); **the model's client**, `crates/sim/src/lead_client.rs`.

**Words.** A **link**: one connection to one server, shared by every resource the two share (`links.1`); a **local link**: a reader in a server's own process, through the line's call 3. A **selection**: what a `connect` names; in slice 1 the whole resource, one `SUB` per group. A **picture**: a `SNAP`, one group's rows at one position per slot. A **run**: one batch's records in a `DELTA`. A **cursor**: per slot, the last position applied here. An **attempt**: one write or call; a **copy**: one send of it; a **hole**: a number its writer will never name as the number before. A **hint**: an `ASK` of kind 5.

---

## 0. The picks, one line each

1. **Shape**: a step object with no I/O (2.1); clock, ids, sockets and timers in `client/src/world.ts` (BUILD 2.1; TEST-02).
2. **Codec**: its own, in TypeScript, byte-equal to `wire`'s goldens (V5-23 item 1).
3. **The server's half**: a new `no_std` crate `flow` on `wire` and `rule`, stepped by Node, so a replay remakes every `DELTA` (none yet, *checked: crates/*).
4. **Open**: one hint carrying the resource check; layout and leaders in its `ANSWER` (the server page's E7, E8); a check rides an `ASK`, never a `SUB` (`open.2`).
5. **A selection**: one `SUB` per group, ready once both pictures are in (BUILD 3.4's L3 row; `selection.1`).
6. **Numbers**: taken at issue, per slot; floor and number before worked out per copy (`stream-numbers.1`, `.2`, `.9`), as the model's client does.
7. **Resends**: a write, same number until a definite answer; a call, only after an answer that it was not taken; `skipped` on a call reads `ok` (API 7; E15; card 0009).
8. **A call's deadline**: 10 s; then `unknown` if a copy left, else `timeout` (E15 as the model holds it; owner point 1).
9. **A write resolves** at its answer; under a live selection, once its slot's cursor passes it (`subscribe.24` to `.26`).
10. **Session id**: 8 bytes from the world's ids, bit 63 cleared, new each life (`client-sessions.2`); bit 63 marks a deriver's stream (the deriver's E1).
11. **A caller-supplied stream**: id and numbers from the caller, no lease (for the deriver); holes as a session's (2.4).
12. **The lease**: a plain write to `#sessions`, then renews guarded by `version` (`presence-rows.1`) *(reasoned)*.
13. **Writes before the lease commits**: sent at once (`client-sessions.5`); a model may change it (7.2).
14. **Routing**: the slot is the low 12 bits of FNV-1a 64 over the partition's UTF-8 (SHAPES 2; `café` is 3,465, *checked: wire's `slot-text` golden*); the group from the hint's layout; the leader from its hint, then answers, else each member in turn (`route-smart.1`).
15. **The fold**: one `data` store per resource; per run, one `lane()` call with versions and one commit object (`whole-hold.1`, `data-lane.2`, `commit-object.1`).
16. **Fan-out**: a `DELTA`'s records part and CRC built once per group a round, CRCs combined per link (`subscribe.32`; question 10) *(reasoned)*.
17. **A slow link**: a byte cap per link; past it `END backpressure`, then close (`subscribe.31`; question 18).
18. **Resume**: from `flow`'s ring above its floor; else a picture (`subscribe.20`).
19. **A local reader**: `flow`'s log mode, whole batches; below the ring's floor, `END expired`.
20. **Left out**: refused where issued, with an 11.7 code that fits and a hint naming the slice (SHAPES 11.7 leaves these to the slice's page).
21. **A refusal at issue**: the handle rejects; an assignment throws, as API 3.6 does for `backpressure` (V5-17).
22. **The marker**: one file, `client/src/rule.ts` (4.1).
23. **TEST-13**: JSON-line histories, checked by Porcupine (REQUIREMENTS names it) on every seed of the 1,000; a fast check in the loop.

## 1. Where it sits

**Process.** The client is TypeScript on one Node main thread, with no addon or worker (BUILD 2.1). `flow` is Rust: in 1a one `Links` per simulated server, owned by its Node and called inside `Node::step`, so every input it sees is on the tape (`input-recorder.1`); in 1b on the link threads. A server's JavaScript never sees a subscriber (spec/README). The kernel crate gains `flow` as its one new dependency, with no I/O, clock or randomness (the kernel's page 1.2).

**Files.**

```
client/src/   index.ts (the open)  client.ts (step object)  world.ts (clock, ids, sockets, timers)
              rule.ts (marker)  rule-env.ts (RULE_OFF, loaded by a runner)  fault.ts (fault printer)
              data.ts (the one seam onto data 5)
              lens write session route lease call link select fold connect get positions error
              codec/ num text crc version slot value change record batch frame cursor link ask answer flow
client/test/  node --test; golden.test.ts reads crates/wire/golden; walls.ts checks section 1's walls
crates/flow/  lib.rs (the door)  subs.rs  ring.rs  delta.rs  snap.rs  log.rs  queue.rs
crates/wire/  new: frame.rs, link.rs, flow.rs; ask.rs grows to the whole ASK and ANSWER
```

`codec/link.ts` is the twin of `wire`'s link.rs, `HELLO` and `PING`; it is not 4.2's `link.ts`, the link step. The server imports `rule.ts`, `world.ts`, `fault.ts`, the session and stream code and the codec; the client, nothing of the server's.

**Walls**, each a test. `client/` imports nothing from `server/`, `world/`, `crates/` or native code. Only `world.ts` names `Date`, `performance`, `Math.random`, `crypto`, timers or `net`: spec/RECORDER.md's clock lint checks all but `net`, this page's wall checks `net`. Only `data.ts` imports `data`; no fero table keeps `data`'s rows (`fold-all.6`). No `WeakRef` or `FinalizationRegistry` (`link-ends.1`). `flow` has no I/O, clock or `unsafe` and never depends on `kernel`: a picture's rows come in through a writer its caller fills.

## 2. How it works

### 2.1 The step object

Three calls change a `Client`: `deliver(link, bytes)`, `tick(now)` (resends, renews, deadlines) and `drain()` (each link's frame). A write puts its ask in its leader's link buffer and asks for one flush at the turn's end (`queueMicrotask` live, the app step's end in the simulator): one frame per link a turn (`write-surface.13`).

### 2.2 Open

`open(name, opts)` in `index.ts` opens a resource as a client: a bare name or `server: false` (`open.1`'s client half). On Node the server page's open picks the role and calls this one for a client; a server marker reaching it is refused `config`.

1. **Under a world**, an unbound name is refused `unbound` (11.7, 127) before any frame leaves; `world.ts` says which names the world binds (`world.1`'s client half).
2. **Link to a seed**: `HELLO`, role 2, the project, the versions, member id zero, 16 nonce bytes from the world (SHAPES 7.3; `links.2`'s client half).
3. **One hint** with the resource check (7.5 field 4, flag bit 0), drawn as the server page's E8; any server answers it at once. Its `ANSWER`'s field 12 (E8) brings the layout and a leader hint per group; its method table is a count of 0 in slice 1 (`methods.6` is slice 4).
4. **The same for `#sessions`**, on the same link (question 26).
5. **Resolve**: a server reached, the leaders learned, no rows (`open.2`'s client half). The session registers in the background (2.7). A later leader comes from `moved`; no slot moves before slice 3.

**A check on another link.** The first frame for a resource on a new link carries the check, always in an `ASK`: a write's, answered in its own `ANSWER`; or, where that frame would be a `SUB`, a hint first, the `SUB` held until its `ANSWER` (3.2 edit 3). A check never rides a `SUB` in slice 1: one resumed from the ring gets no `SNAP` to answer on *(reasoned)*. A failed check (a name not held, a protocol version not spoken, another incarnation) answers the 11.7 code E8 names, and the open, ask or selection waiting on it ends with it. `destroy()` ends the handle's links; writes in flight answer `destroyed` (`open.6`'s client half).

### 2.3 The lens and a write

**The lens** is a `Proxy` over a frozen path; a step keeps and sends nothing (`lens.1`). A call reads its last step as the verb: `a.b.set.set(5)` writes the field `set` (`lens.2`); the seven probe names read `undefined` (`lens.3`). A called step that is not a verb (`set`, `remove`, `get`, `connect`) is a method call (2.6); with slice 1's empty method table (2.2), a wrong name comes back `no-such-method`.

**A write.** (1) *The key*: the partition, then the field path. A user resource is held at depth 1, as `data` does (`data-store.6` is slice 4); the codec also takes depth 2, for system resources such as `#groups` (`record-key.1`). A number in `f.set`'s path becomes its string, so every form makes one record (`write-surface.1`) and no number step past 2^53 is sent *(reasoned)*. (2) *Checks where issued* (`write-surface.3`): `unencodable` (a bigint, function, `Date`, `Map`, `Proxy`, lens, nesting past 60), `invalid-key` (an empty step, `__proto__`, `Object.prototype`'s twelve names), `bad-path` (the root). Nothing is sent: the handle rejects, outcome `refused`; an assignment throws. (3) *Encoded once* (`write-surface.2`): each copy puts a fresh head (7.5 fields 1 to 13) before the kept change bytes; the number is taken now (`stream-numbers.1`). (4) *The handle*: a `PromiseLike` whose promise is made at the first `then`; only the committed stage is built (SHAPES 11.6). (5) *The answer*: `done` with version v gives `{ key, version, attempt }` *(checked: API 6)*; under a live selection holding the partition, it waits until this process's cursor for the slot reaches v (`subscribe.25`, `.26`); else the answer resolves it (`subscribe.24`). No row shows before its commit is folded (`write-surface.10`). (6) *A refusal* is a `FeroError`: code, outcome, key, attempt, `current`, `retryAfter`, a hint naming the next call (`error-shape.1`). The attempt's text: the session in hex, the slot and the number, dash-joined (owner point 2).

### 2.4 The session, its streams and the answers

**A session**'s 8 bytes, bit 63 clear, are every ask's stream (7.5 field 5). Each resource has its own groups, each with its own stream table (the server page's 2.4; `crates/kernel/src/streams.rs`), so two resources that share the session share its id and nothing else. Per resource and slot it keeps the last number made, the open numbers and the holes; per copy it works out the **number before** (field 10: the highest lower number not a hole, else 0, and 0 at a life's first ask to the slot; `stream-numbers.2`, `.3`), the **floor** (field 7: the lowest open number, `stream-numbers.9`), the **copy number** (field 8) and the **time left** (field 9: a call's deadline less now, or a write's resend span, *a dial drawn per seed*).

**A caller-supplied stream.** The same code takes a stream whose id (bit 63 set) and numbers its caller gives; the numbers rise but skip. No lease covers it, so nothing lapses it; on `unknown` a write goes again with the same number. A life's first write to a slot names 0 before it (`stream-numbers.3`). Its asks go down the line as own asks, which Node routes, a bare mark by its slot (the server page). Its numbers and marks are the deriver's page's.

An answer counts only if it names the ask's latest copy (`client-sessions.1`):

| Answer | A write | A call |
|---|---|---|
| `done` | resolve (2.3) | resolve with its result |
| `done`, `skipped` | resolve, `skipped` set, no version | read as `ok` |
| `gap` | again at once, with every lower open write of the stream, in order (`stream-numbers.6`) | again, alone |
| `retry`, `no-leader` | again after retry-after, `no-leader` to the next guess (`route-smart.2`); `retry` also answers asks behind the writer's own live call, so none waits on it (`stream-numbers.16`; `kag-c0`, V5-44) | the same |
| `moved` | `where` becomes the group's leader; again (`route-smart.1`) | the same |
| `unknown` | again after its timer, same number | final; a hole (`stream-numbers.14`) |
| another refusal | reject; a hole if it left no record (below) | the same |
| link lost | again, to the next guess | `unknown` and a hole if a copy was out |

**Holes.** A refusal left out of the log makes its number a hole, on either kind of stream, so no later ask names it before and meets `gap` for ever (`stream-numbers.2`). Left out: a copy 0's refusal (`client-sessions.7`'s writer half), but for a marked write's refusal on the row (`conflict`, `absent-row`), logged on every copy (`srchi-marks.6`); the kernel's `LEFT_OUT` on any copy *(checked: judge.rs:170 to 174)*; `fenced` and `forbidden`, none in slice 1. A logged refusal makes no hole.

A write never sent within 10 s fails `timeout`, outcome `refused` (E15); a sent write ends only at a definite answer, its session's lapse (`unknown`) or `destroy()` (API 7).

### 2.5 Writer time on the writer's side

A client stamps no time: the leader does (`writer-time.3`; the members' median, `writer-time.2`, is 1b's). Each run's time, from the `DELTA`'s time steps (`subscribe.41`), goes on the commit object. Timers run on the world's monotonic clock.

### 2.6 One method call

A method call is one `ASK` of kind 2, with the path (field 12) and the method and argument (field 18), to the leader of the path's slot; on the root lens, to any linked server, with the session in field 5 and 0 in fields 6, 7 and 10 (`methods.1`). The answer gives the result once the handler's writes commit, or a code (`threw`, `methods.10`). The handler is the server page's; the take is the kernel's stage D.

### 2.7 The `#sessions` lease (the client's half)

At open the client writes its lease row, keyed by the session's hex, as a plain write, and renews it every `session.ms / 3` *(a guess)* with `if: { version }` naming the last renew's version, one renew out at a time (`presence-rows.1`); `session.ms` is 10 s by default *(checked: API 9)*. A `conflict` on a renew means the leader wrote the lapse, as a remove (`presence-rows.2`): each open ask of the old session is told `unknown`, the client takes a new session, and each slot's first ask names 0 before it (`stream-numbers.3`). No leader takes a lapsed session's attempt (`client-sessions.5`, `.9`), so none lands late. The lapse writer is the server page's.

### 2.8 The live link: the client's half

**Selections.** `connect` on the root makes one `SUB` per group (two in slice 1), kind 1, state mode, empty cursor, each to a copy of its group: the first member in an order turned by the session id, a linked server first *(reasoned: it spreads readers)* (`selection.1`). Later `connect`s share it by a count (`hold.1`'s client half); the last `disconnect` sends `END` on each (`subscribe.27`).

**A picture** (`subscribe.10` to `.13`, `.37`): parts are kept until the last; then, as one change, held rows of the group's slots that it lacks are removed, rows whose version differs are put, and the slots take its position.

**A `DELTA`**: each record's slot and sequence (`positions.1`): the partition's slot for kinds 0 and 1, field 11's for a bare mark (kind 2; the deriver's E3). At or below the cursor: dropped (`selection.3`). The next: taken (`subscribe.14`), applied once (`.15`), the cursor moved on (`.16`). Past the next, or a listed slot not at its listed sequence after the `DELTA`: a gap; resubscribe from the cursor. Kinds 1 and 2 move the cursor only; bit 6 says fields 5 and 6 are a mark (the deriver's E2). Unknown codes follow SHAPES 11.11 (`subscribe.42`); what the app is told is question 33, the owner's.

**Ends.** On `END retry`, leave that server (`subscribe.18`) and after retry-after subscribe elsewhere with the cursor (`subscribe.20`); so too on `END backpressure` or a lost link. A resume cursor is the server's positions, never the client's count (`selection.2`). Per slot the client keeps the highest position seen in any frame or answer (`positions.2`). A frame failing its checksum or decode closes its link (`links.3`'s client half).

### 2.9 The fold, the commit object and the callback

One `data` store per resource, on its process's own `data` Runtime (the server page's pick 4 and 2.8), holds every row this process keeps, fed by both groups (`whole-hold.1`'s client half). A run's kind 0 records become `HotRecord`s (`type`, `key: [rowKey, ...fieldPath]`, `value`) in offset order and go to `data` 5's `lane()` in one call with their versions *(checked: `data`'s data-5 branch, seam/index.ts:343, :382)* (`fold-all.1`, `data-lane.2`). A throw from app code in that call goes to the fault printer and the fold goes on (`fold-all.4`'s client half). A version is a `number`, epoch × 2^47 + sequence by SHAPES 3.2's draft, exact only below epoch 64 (question 7); slice 1 raises no epoch, and a version past 2^53 ends the link with a named fault.

Before that call the fold reads each touched row through `data`, as `prev` (`data-store.5`; versions in their own column, `data-store.2`). Then one commit object per run, shared by every link (`commit-object.1`): `diff`, one entry per changed row with `prev`, the row, its version and partition (`commit-object.2`), plus `cursor` and `first`. A link's first commit is its own, the picture as adds, a microtask after `connect()` returned (`link-ends.4`); then `fn(value, c)` once per commit (`connect.3`). The handle has `value`, `ready`, `closed`, `cursor`, a bound `disconnect`, and no `then` (`connect.1`, `.5`); `value` throws `not-ready` until ready (`connect.2`). A throwing callback is one fault-printer line on stderr, never in the link's step (`fault.1`'s client half).

**`get()`.** With a ready selection here, the store, no trip (`get.2`). Otherwise one `SUB` of selector kind 3 to a copy of the partition's group, its body the partition's key, its cursor the slot's floor (`positions.2`): one picture, `END end`, nothing kept (`get.1`, `subscribe.28`).

### 2.10 The server's half: `flow`

One `Links` per server process, owned by its Node, with a door like the kernel's; when Node feeds it, and its walk of a picture's rows, are the server page's (its 2.11).

```rust
pub enum Input<'a> {
    Loaded  { group: GroupNo, slots: &'a [u16], seqs: &'a [u64] },
    Sub     { link: LinkId, sub: u32, sel: Selector<'a>, mode: Mode, group: GroupNo, cursor: Cursor<'a> },
    End     { link: LinkId, sub: u32 },
    Applied { group: GroupNo, batch: &'a [u8], applied: u64 },
    Sent    { link: LinkId, bytes: usize },
    Down    { link: LinkId },
}
pub enum Effect {
    Frame { link: LinkId, parts: Parts },
    Batch { link: LinkId, sub: u32, at: RingAt },                            // log mode; Node copies it out at once
    Ended { link: LinkId, sub: u32, code: u8, earliest: Option<CursorBuf> }, // local link
    NeedPicture { link: LinkId, sub: u32, group: GroupNo },
    Close { link: LinkId },
}
// Links::step(&mut self, Input, &mut Effects); Links::seal(&mut self, &mut Effects)
```

A `LinkId` says whether the link is local; for a local link `flow` gives values, not frame bytes, which Node hands up as items of kind 1 and 11 (the server page's E9).

- **Serving waits for `Loaded`.** A batch joins the ring whenever it comes, replayed ones included; nothing is served to any subscriber before its group's `Loaded` (`subscribe.4`), and only up to the applied offset (`subscribe.5`).
- **A `SUB` in state mode.** The fold must be loaded (`subscribe.1`) and at or past the cursor in every slot (`subscribe.2`), else `END retry` (`subscribe.7`); a cursor of another resource or epoch gets `END bad-cursor`. Every cursor at or above the ring's floor, the subscription joins at the ring's first batch with a record past a cursor. Else `NeedPicture`: Node walks `Group::rows` into `flow`'s `SnapWriter` in the same step, each slot's sequence from `Group::table` *(checked: view.rs:117, :133)* (`subscribe.3`), sent in parts under a cap (`subscribe.37`). A kind 3 read walks one partition, then `END end` (`subscribe.28`).
- **A `SUB` in log mode** (mode 2, selector 1), from a local link only in slice 1. The same checks; every cursor at or above its slot's floor, it joins as above and gets each later batch whole, in offset order (`subscribe.4` to `.6`); any below, `END expired`, its field 4 the ring's floors as a cursor (SHAPES 7.6). No picture. The reader's next move (`derive-loop.6` to `.8`) is the deriver's.
- **An applied batch**: one walk hashes each record's partition, or reads a bare mark's field 11, for the slots touched (`positions.1`). The batch joins the ring; the group's shared part (the run's count and the batch's records as they are) is built once (`subscribe.32`); each state subscriber gets its head (sub number, slots touched, runs, its first time step, `subscribe.41`) and a reference to it (`subscribe.6`).
- **The ring** keeps a group's last batches under a byte cap *(a dial: 4 MB, a guess)*, with each slot's floor: the slot's highest sequence in a batch it dropped. A restart feeds `Applied` for each replayed entry, then `Loaded` (the server page 2.11), so the ring refills up to its cap before anything is served.
- **The queue**, one per link, has a byte cap *(a dial: 8 MB, a guess)*; past it `flow` drops the unsent messages, sends `END backpressure` on each subscription and closes the link (`subscribe.31`). A subscriber's `END` drops it (`subscribe.27`).
- **The link step**, `seal`, makes one frame per remote link a round; Node calls it at its step's end and stamps the protocol version (`cluster-version.1`, the server page's).

### 2.11 What is left out, each by name

Refused where issued, with a hint naming its slice and an 11.7 code that fits (the builder's pick): `config` for an open key (`hold: 'all'`, `open.3`, any key but `server: false` and the seeds); `bad-arg` for an option or argument (`get`'s options, `get.3` to `.5`; every `if` but `version`; `set(fn)`; `from` but a running deriver's (the deriver's page 2.1); `received`, `replicated`); `bad-target` for `until` and `signal` (`link-ends.3`, `.5`); `bad-path` for `connect` below the root, `f.at` (`lens.4`), a `for await` loop (`connect.4`) and a user row key of more than one step; `no-such-method` for `changes`, `past`, `scan`, views, operators, rooms and `batch` (`write-surface.5` to `.9`). Each has an event-table row.

### 2.12 C4's picks

**C4's picks**, written before its code. C4 builds 2.1 to 2.7 and 2.11 on a scripted server, so its picks sit here, beside what they settle, as the codec's sit in 3.3 beside the bytes. Each is a builder's line (V5-40).

1. *Files.* `client/src` gains: `client.ts`, the step object (2.1), which holds the links, routes, resources and attempts; `index.ts`, the open (2.2) and a resource's handle; `lens.ts`, the lens (2.3); `write.ts`, a write at issue: its key, its checks, its one encode and its handle; `session.ts`, a stream (a session's, or one its caller numbers) with its numbers, floor, number before and holes, and the rows of 2.4's table that are a stream's; `call.ts`, the call and its deadline (2.6); `route.ts`, the layout and each group's leader and guess; `link.ts`, one link: its `HELLO`, its asks, one frame a turn, and its frames' read; `error.ts`, `FeroError` with each 11.7 code's name, outcome and hint; `owner.ts`, the two seams of pick 10. Each marker sits in the file 4.2 names, but `world.1`'s (pick 11). `lease.ts` is C7's; `select.ts`, `fold.ts`, `connect.ts`, `get.ts`, `positions.ts` and `data.ts` are C5's.
2. *The step object.* `Client` reads no clock, sets no timer and opens no socket. Its inputs: `up(link)` and `down(link)` from whoever holds the sockets, `deliver(link, bytes)`, and `tick(now)`, the world's monotonic milliseconds. Its one output is `drain()`: the links to dial (a number it picks and an address), each link's frame for the turn, and the links to close. A write or a call asks for a drain once through `wake`, which the driver gives: `queueMicrotask` live, the step's end in the world (2.1), the scripted server in tests. Every copy is put on its link inside `drain()`, so one frame per link a turn is made in one place (`write-surface.13`). The client's time is its last `tick`'s.
3. *Who drives it.* In C4 nothing live drives a client: the world's runner will from C6, sockets in `world.ts` from 1b. So `index.ts`'s `open(name, opts)` runs on the process's one `Client`, made at its first open, and a third argument names another; a test passes its own, which the scripted server drives. A process has one client and one session, shared by every resource it opens (API 7: "each process has one session"; `links.1`). *Amended at C4's code:* a client made at the first open would have no driver and no project, so its open would wait for ever. So the process's client is the one `useClient(client)` in `index.ts` names, which the world's runner (C6) and the live shell (1b) will call; a third argument to `open` names another, and with neither, `open` rejects with a fault that says so.
4. *The scripted server* is test code, `client/test/script.ts`; product code never imports it (wall 1). It reads the client's frames with C3's codec (`readFrame`, `readHello`, `readAsk`) and writes `HELLO` and `ANSWER` with it. It holds members by address, a layout and a leader per group, and answers as each test says, or by itself: a hint with the layout, a write `done` at the next version of its slot.
5. *The open.* The seeds are `hosts`, one address or a list, tried in turn (API 9: a browser's one address goes there); `rendezvous` is refused `config`, since slice 1 has no directory. The project is the client's, given when it is made, not an open key. A server marker (`server: true`, `listen`, `dir`, `data`, `methods`, `validation`, `schema`, `rules`, `load`, `rows`, `shape`) is refused `config` (`open.1`'s half), and so is any key but `server: false` and `hosts` (2.11). The first frame on a link holds `HELLO`, then the resource's hint, and at the client's first open `#sessions`' hint beside it (2.2 step 4); the open resolves once both hints are answered (`open.2`'s half). A hint whose link is lost goes to the next seed after 200 ms *(a dial)*, and the open waits for as long as it takes. API 3.1's `connect.wait`, which resolves an open with no server reached, needs writes that wait with no layout, which this page does not draw: it is left to a later step, and STATUS says so.
6. *The handle.* `open` gives `{ name, data, set(path, value, opts), remove(path, opts), destroy() }`: `data` is the root lens, and `set` and `remove` are API 3.4's array forms. A write's or a call's handle has `then` and `catch`; its promise is made at the first `then` (2.3 step 4), so a refusal nobody awaits makes no rejection. `received` and `replicated` read as a promise that rejects `bad-arg` (2.11). `get` and `connect` throw a fault naming step C5 until C5 builds them. `destroy()` answers the resource's writes and calls in flight `destroyed` (`open.6`'s half), outcome `unknown` once a copy left and `refused` before, and makes their numbers holes; a later write on it is refused `destroyed` at issue. A link is shared (`links.1`), so the client closes its links only when its last resource is destroyed.
7. *Numbers.* A stream keeps its numbers as bigints, so one code serves a session's numbers, made here from 1, and a caller's, which may be marks past 2^53 (3.3's C2m picks); a plain stream's go out as JavaScript numbers. A number is taken at issue (pick 6), once the checks at issue pass. Per slot a stream keeps its open numbers and the made numbers a later number before may name: those at or above its lowest open number, and the highest one below it that is not a hole. A hole is a number taken out of that list. *Amended at C4's review:* per resource and slot, not per slot. Each resource has its own groups and stream tables, so a session's numbers in one resource say nothing of another's: kept on one line per slot, a write to a second resource named a number before that its group never saw and met `gap` for ever. A `gap` sends again only the lower writes of the same resource's stream.
8. *Resends and time left.* A write's resend span is drawn once per client from the world's bytes, 1,000 to 2,000 ms *(a dial)*; it is field 9 on a write's copy and on a hint. A call's field 9 is its deadline less now. A copy out on a lost link goes again at once to the next guess (2.4's last row). *Amended at C4's review:* a copy is put only on a link that is up, in the drain that seals it; while its link dials, an attempt or a hint waits with no copy put, and goes once the link is up. A copy put on a dialing link stayed there after its attempt ended (`timeout`, `destroyed`, a call's deadline) and left when the link came up: a write told `refused` could commit, and a call told `unknown` went again (`error-shape.1`, `stream-numbers.14`, `open.6`). If the dial fails, what waited goes again, as it was, to the next guess; a copy number counts only copies that left.
9. *Holes*, by 2.4: a refusal on copy 0, but a marked write's `conflict` or `absent-row`; a call's `unknown` (`stream-numbers.14`); a call's deadline after a copy left; an attempt that ends never sent (`timeout`, `destroyed`), and one `destroyed` after a copy left, as `unknown` makes a hole; `wrong-cluster` on any copy, since that ask went no further. The kernel's `LEFT_OUT` never reaches a client as itself: an `ANSWER`'s code is one of 11.7's, and `LEFT_OUT` is 255. So C4 makes no hole for "`LEFT_OUT` on any copy": the code Node puts on the wire for it is the server page's to name, and the client takes it then. The client refuses at issue all the judge leaves out but arrays and bytes, which 3.1 has it write (pick 13). An answer an ask cannot get (`end`, `stale-attempt`, `empty`, or a write's `done` with neither a version nor `skipped`) is a fault: its link closes, as a frame that does not decode does (`links.3`).
10. *Card 0011's questions 1 and 2* (7.3 items 1 and 2) were open when C4 started, and C4 takes neither option. Each answer sits behind one seam in `client/src/owner.ts`, set on one line: `CALL_DEADLINE`, `'unknown'` for question 1's (A), `'timeout'` for its (B); `ATTEMPT_TEXT`, `'slot-number'` for question 2's (A), `'call-id'` for its (B). Both are `null`, unset, and both options are built. Until a seam is set its path stops with a fault, `OwnerQuestion`, naming the card and the question: a call whose deadline passes after a copy left rejects with it, its number a hole as either option makes it; reading an attempt's text, the `attempt` of an `Ack` or a `FeroError`, throws it. Every other path runs. Tests run each path under each option through `answerForTests`, which no product code calls (`client/test/walls.ts` checks it). Question 1's (A): code `unknown`, outcome `unknown`. Its (B): code `timeout`, outcome `unknown`, and `cause` the code of the call's last answer, or `unknown` when none came. Question 2's (A): the stream in 16 hex digits, the slot and the number, dash-joined; a root call has no slot or number (SHAPES 7.5 field 5), so under (A) it has no attempt text. Its (B): the stream in hex, a dash, the call id, the stream's count of its attempts from 1 (SHAPES 2), made at issue; it rides no field, since SHAPES 7.5 draws none. C4 is not done until both seams are set.
11. *`world.1`.* 4.2 puts its client half in `index.ts`, but wall 4 (the server page's gate 14, `tools/walls.mjs`) lets only `world.ts` and `server/open.ts` name `binds`, the binding check. The strict reading keeps the wall: the client half's marker sits in `world.ts`'s `binds`, as 2.2 step 1 words it ("`world.ts` says which names the world binds"), and off, every name reads as bound. The refusal `unbound` is `server/open.ts`'s (the server page's J10), not built in C4. Both halves are TypeScript, so one `RULE_OFF=world.1` switches both. This point goes to the report, and the page's 4.2 is left as it is.
12. *Markers.* Each id 4.2 gives C4's files with an off form gets one `rule(...)` where it is held, in the form its off form needs, and a test in its event table that goes red with `RULE_OFF=<id>:ts` (gate 20): `lens.2`, `.3`; `write-surface.1`, `.2`, `.3`, `.13`; `links.3`; `error-shape.1`; `client-sessions.1`, `.2`, `.7`; `stream-numbers.1`, `.2`, `.3`, `.6`, `.9`, `.14`; `methods.1`; `route-smart.1`, `.2`; `open.1`, `.2`, `.6`; `world.1`: 24 ids. The tests never switch a rule themselves, so a `RULE_OFF` run reads them as they stand; `client/test/bite.ts` runs C4's tests once per id under `RULE_OFF=<id>:ts` and names each id whose run stays green. `lens.1`, `write-surface.10`, `subscribe.24`, `.26` and `links.2` have no switch (4.2's "none") and get a test and no marker; `write-surface.10` names no store write, and C4 has no store, so its test is C5's. `subscribe.25` and `positions.2` are C5's, `presence-rows.1` C7's.
13. *A write at issue.* A user resource is held at depth 1 (2.3): a key's first step is its row and its partition, the rest its field path. A number step becomes its text in every form (`write-surface.1`), so no number step is sent. `invalid-key`: an empty step, and any step that is one of `Object.prototype`'s twelve names (`wire`'s `INHERITED`), in the row key or the path. `unencodable`: what the codec's value writer refuses (a float among them, with a hint naming step B11), and a field write whose path and value together nest past 60. `bad-path`: the root. `too-large`: an item that would not fit one frame (2^22 bytes, less 1 KB for the head), since no frame could carry it. Values take every tag but 6 (3.1), so arrays and bytes go out, though the judge leaves them out until B11. These checks, but the codec's own refusal, are `write-surface.3`'s marker.
14. *Left out at issue* (2.11), each a `FeroError` whose hint names the slice: `f.at`, `bad-path` (slice 4); options but `if: { version }` and a deriver's `from`, `bad-arg` (`ttl`, `while`, `once`, `timeout`, any `if` but `version`: slice 4); `set(fn)`, `bad-arg` (slice 4); `changes`, `past` and `batch` (slice 4) and `scan` (slice 8), `no-such-method`, with no trip. A `version` guard takes a version as a number, epoch × 2^47 + sequence, and goes out as SHAPES 7.5 field 15 kind 1. `{ from: e }`, where `e` carries the hook only `derive.ts` sets (the deriver's page 2.1 step 7), hands the write, checked and encoded, to the hook; any other `from` is `bad-arg`.
15. *Links.* One link per address (`links.1`). A link's first message is the client's `HELLO`: the client's project, protocol 1, lowest 1, role 2, member id zero, 16 nonce bytes from `world.ts` (`links.2`'s half, with no switch). The server's `HELLO` must name the client's project and role 1, else the link closes. A frame the codec refuses, by its checksum or any read, closes its link (`links.3`), and so does a message a client is never sent (an `ASK`, a `SUB`, a second `HELLO`) and, until C5, a `SNAP`, `DELTA` or `END`, since C4 sends no `SUB`. Field 1 counts a link's asks from 0; an answer is taken only on the link its ask went out on. A turn's messages on a link make one frame, or more only past the frame cap. A `PING` is read and dropped; C4 sends none (`link-pings` is not this page's).
16. *Routing.* A slot's group comes from the hint's layout; its leader from the hint's leader hint, then from a check's answer or `moved`'s `where` (`route-smart.1`), else each member in turn: `no-leader` and a lost link turn to the next. A root call goes to a link that is up, else the first seed.
17. *Errors.* `FeroError` has 2.3 step 6's fields and API 8's `resource`, `reason` and `cause`. Its outcome is `refused` but where the write may have committed: block 90's codes once a copy left. A code of block 140 never reaches app code (M-inside). Each code has a one-line hint naming the next call. A refusal at issue throws from an assignment and `delete`, and rejects a verb's handle (pick 21).
18. *Counted pins.* Each client keeps a tally: frames sealed, by link, and items encoded. CL1 reads frames per link per drain; CL2 reads encodes per write over all its copies.
19. *Caller-supplied streams.* `client.stream(id)` gives a stream whose id its caller names and whose numbers it gives with each write or bare mark, rising per slot. Its asks are routed as a session's. The stream code in `session.ts` knows no link: it gives each copy's numbers and reads each answer's row of 2.4, so a server's own asks can go down the line with the same code (the server page's S5a). `newLife(id)` starts a stream's new life, as the lapse will for a session (C7): its numbers are forgotten, and each slot's first ask names 0 before it (`stream-numbers.3`).
20. *What the code settled*, picks made while C4 was written, each a strict reading. A hint answered `retry`, `no-leader` or a code of 70 to 89 goes again to the same seed after its retry-after; any other refusal ends the open with it. A failed open is forgotten, so a later open of the name starts again, and a failure of `#sessions`' hint ends every open waiting on it. A name that is empty or starts with `#` is refused `bad-name`, since a `#` name is fero's own; an open with no `hosts` is refused `config`, since slice 1 has no directory. A write's copy out with no answer goes again after the resend span, once it left, as field 9 tells the server; a call's never does. `no-leader` turns to the member after the server that answered it, and a lost link to the member after the lost one; a newer guess learned since, from a check's answer or `moved`, stays. A link's fault, a frame or message the client cannot take, goes to the fault printer, or to a sink the client is made with, and the link closes. A lens answers one symbol key and keeps nothing, so a lens given as a value is `unencodable`, not `set(fn)`'s `bad-arg`; a `Proxy` of a plain object cannot be told from the object, so it is written as the object it shows (2.3 names a `Proxy` as `unencodable`; the codec cannot see one, in a browser or in Node). `destroy()` gives true the first time and false after (API's `Promise<boolean>`).

## 3. Bytes

### 3.1 What the client writes and reads

| SHAPES | Writes | Reads |
|---|---|---|
| 1, 3 | all; a version's text with its length character | all, strictly |
| 4 | every tag but 6: a number that is not a whole number of i32 (a fraction, -0, or one past i32, such as a time in milliseconds) is refused by name until B11 brings tag 6 *(checked: kernel DESIGN 2.5)* | every tag but 6, refused the same way |
| 5.1, 5.2 | a change, inside an `ASK`; depth-2 keys for a system resource | kinds 0 to 2, bit 6, a bare mark's slot (the deriver's E2, E3); steps over 5 and 6; stops at must-understand |
| 7.1 to 7.3 | frames, `HELLO` | frames, `HELLO` |
| 7.5 | `ASK` kinds 1, 2 and 5: fields 1 to 3, 5 to 10, 12 to 15, 18; 4 on a resource's first `ASK` on a link; 11 = 0; 13 = 1 for a write, 0 for a call or a hint; a marked write and a bare mark as the deriver's E5 draws them | `ANSWER` fields 1 to 10 and 12 |
| 7.6 | `SUB` kinds 1 and 3; `END` | `SNAP`, `DELTA`, `END` |
| 11.11 | | its four rules (`subscribe.42`) |

### 3.2 Draft edits for stage 0 (S0.1)

A draft changes with no card *(checked: SHAPES 0)*; each is a builder's line:

1. 11.8: selector kind 3, a one-time read, first slice 1; its body the partition's key as 5.1's row-key list (`get.1`, `subscribe.28`).
2. 7.6 `END`: `backpressure` and `bad-cursor` join its codes; question 18 closes for slice 1 with `backpressure` (`busy` stays the card's).
3. 7.5 field 4 and question 26's draft: in slice 1 the check rides a resource's first `ASK` on a link, never a `SUB`; a hint goes before a first `SUB` (2.2). Field 4's incarnation is 0 on a first contact; field 12 on a write is two counts of 0. The hint's fields are the server page's E8.
4. 7.6: a `DELTA` run is one batch, its records the batch's, in order, unchanged. `SUB` mode 2 is slice 1's only from a reader in the server's own process (call 3); over a link, slice 4's.
5. 11.7: slice 1 never sends `stale-attempt` (`stream-numbers.8` answers `skipped`). Questions 19 and 10 read as their drafts: a refusal is one byte; the frame's checksum covers a `DELTA`'s records.
6. Question 5's draft: a session's 8 bytes keep bit 63 clear, which marks a deriver's stream (the deriver's E1).

### 3.3 Goldens and the codec guard

`wire`'s golden files are the codec's oracle: `golden.test.ts` writes each meaning and compares bytes, reads each file and compares meaning, and refuses each `bad-` file, over the forms the codec has built so far (gate 19). At C2 they were 108 *(counted: crates/wire/golden; 43 are `bad-`)*, and five held the draft's mark fields *(counted: `record-mark`, `record-bare-mark`, `ask-write-mark`, `bad-record-mark-slot`, `bad-change-kind-mark`)*, which C2 skipped. The deriver's M1 made those again and added more: at its end there are 124 *(counted: crates/wire/golden at 91189431; 57 are `bad-`)*, 19 hold a mark, an ask's bare mark is a form of its own, `ask-mark`, and a record file's `mark` is true or false. C2m reads them all; W1 adds the messages' (6). `record-wide-numbers`' stream is 2^53 + 1, so a stream is 8 bytes on the client, never a `number`. The guard's second half, the two applies giving the same rows (`fold-all.1`; V5-23 item 3), is M-rows (risk 3).

**C2m's picks**, written before its code. The client reads a mark as `wire` does since M1: bit 6 is set exactly when the stream's bit 63 is, or the record is refused `BadMark`, and a bare mark's field 11 is its output slot. Its record writer sets bit 6 from the record's numbers, which say whether they are a mark's, and refuses what the read refuses: numbers whose mark is not the stream's bit 63, and a bare mark on a plain stream, are refused `BadMark` (`wire`'s writer puts that bare mark without bit 6, and its read refuses it as `BadKind`). An ask's write carries `marked`, its bit 6, and an ask's item is a write or a bare mark, read as `wire`'s `ask_item` reads it. Whether an item's bit 6 and the ask's stream agree is `checkMark`'s, for C3's reader and writer of the whole ask, since the stream is not in the item's bytes. A mark's number and floor are bigints, as the deriver's `issue.ts` holds them (server/derive/DESIGN.md 2.2): past a source sequence of 2^45 a mark passes 2^53, and a derived record must read on every client however long its source has run. A plain stream's number and floor stay JavaScript numbers, `UnsafeNumber` from 2^53. (Amended at C2m's review: the first pick refused a mark past 2^53, which would have stopped every client's read of a derived slot once its source passed sequence 2^45.) `MarkNotYet` leaves the client's names.

**C3's picks**, written before its code. (1) *Scope.* The client twins every form W1 builds, its writer and its reader both: the frame, the cursor, `HELLO`, `PING`, the whole `ASK` (a write, a call and a hint), `ANSWER` with the check's answer, `SUB`, `SNAP`, `DELTA` and `END`, though 3.1 has the client write only some and read only others. So gate 19 checks every one of W1's golden files, and C4's and C5's tests can run on a scripted server, which writes `ANSWER`, `SNAP`, `DELTA` and `END` and reads `ASK` and `SUB` with this same code (section 6). (2) *No shared parts.* The client writes each frame whole. `wire`'s `Splice`, its `seal` over parts and `crc::combine` serve a server's fan-out (2.10, `subscribe.32`), so they stay out; a spliced frame's bytes equal a whole one's, so the client reads both. Its frame writer walks the messages it seals as the read does, and refuses a frame of no message (`BadLength`) and one past the cap (`TooBig`). (3) *The cursor* has format 1 alone, as in W1; any other format is `BadCode`. (4) *Where SHAPES leaves the reader a choice*, the client takes W1's picks (STATUS, 2026-12-07): the checksum is checked before the walk; a verb 11.1 lists that slice 1a does not read is `VerbNotYet`, one it does not list `BadVerb`; a frame of a later protocol version reads; a refusal code in an `ANSWER` is not checked against 11.7's list, and an `END` takes only the eight codes 7.6 names; field 11 takes any number; the check's answer has a method count of 0 and four zero bytes for each run's slot version; a `SUB` takes selectors 1 to 3, 3 in state mode only, and mode 2; a `DELTA` has at least one run, and a run may hold no record. W1's ten new refusal names join the client's `Why`, in `wire`'s order, and the client adds no name of its own. One case W1 leaves open: a layout run whose first slot and length add up past 2^64 makes `wire`'s sum overflow, which panics in a build with overflow checks. The client refuses it `BadLayout`, the name every other run past slot 4,095 takes, and the point goes to W1's review. (5) *Numbers*, by C2's and C2m's rules. A stream (`ASK` field 5) and a member's peer id (`ANSWER` field 12) are 8 bytes, bigints. An ask's number, floor and number before (fields 6, 7, 10) are bigints on a deriver's stream, where they are marks, and JavaScript numbers on any other, as a record's are. Every other whole number is a JavaScript number, refused `UnsafeNumber` from 2^53 only once every check `wire` makes has passed: an ask's and a subscription's number, the copy number, the time left, the retry after, the method table version, every incarnation, `PING`'s clock, a run's time step and its records' numbers. A layout run's length past 4,096 is `BadLayout` already, so it needs no `UnsafeNumber`. Ids of 16 bytes (a resource, a member, a nonce) are `Uint8Array` copies, never views of the frame. (6) *Writers* refuse what the reads refuse, and are stricter than `wire`'s, which write what they are given: a field rides only with the code or flag that carries it (an answer's retry after, where, current and reason by its code, an `END`'s where and earliest by its code, a picture's place with its last part only), so a field given that the bytes cannot hold, or missing where they need one, is `Unencodable`. An ask's count (field 13) is not a field of its own: it is 1 when the ask has an item, else 0, and an item on the wrong kind is `BadCount`, as the read names it. (7) *A `DELTA`'s records* are read by `record.ts`, so `subscribe.42`'s marker there governs a must-understand record in a `DELTA` as it does in a batch. (Amended at W1's reviewed end, which made `wire` stricter in five places; the client takes each, writer and reader, and pick 4's readings change with them. An `ANSWER`'s code is 0 or one of 11.7's 72 refusal codes, checked before the flags, else `BadCode`. Its layout has one legal form, the whole map: runs from slot 0, each where the last ended, ending at exactly 4,096, two touching runs never of one group, the groups' numbers strictly rising, every run's group listed and a group's members strictly rising by peer id, else `BadLayout`; a run whose group is not listed is found only once every group is read, as `wire` finds it. Stages 1 and 2 on an `ASK` or an `ANSWER` are `NotZero` until they are built, a stage past 2 still `BadCode` first. A `SUB`'s selector 2 is `BadCode` until the owner rules on it, and selector 3's key is exactly one step, else `BadCount`. A `SNAP`'s count of rows is a `u32`, and a part of no row that is not the last is `BadCount`. A `DELTA` run holds a record or more, else `BadCount`. The overflow pick 4 sent to W1's review is fixed there: `wire` now checks a run's length against the slots left before it adds.) (Amended at C3's review. A record writer inside a `DELTA` or a batch writes 0 for a number past 2^53 and the message refuses `UnsafeNumber` at its end (a batch's head defers its term, base and time the same way), as the read does, so a later fault of `wire`'s is named first; a cursor's incarnation is read loose and checked after its caller's checks, so a byte after it is `Trailing`, as in `wire`. An `ASK`'s head is written apart from its body: a write's item or a call's method and argument is encoded once where it is issued, and each copy puts a fresh head, fields 1 to 13, before those bytes (`write-surface.2`; 2.3 step 3), as `wire`'s `begin_ask`, `put_item` and `put_call` do; `putAsk` is the one-shot form, with the same bytes and refusals. An encoded body is frozen, and the head checks the stream against the bit 6 the item's bytes carry, never a second copy of it, so a body made or changed by hand cannot give an ask the read refuses `BadMark`. A body reader that takes flags (`PING`, `ASK`, `ANSWER`, `SNAP`) checks them again, which `wire` leaves to the frame's walk; through a frame the names are the same. The record writer checks the more flags before a bare mark's stream, so it names `EmptyFlags` where the bytes `wire`'s writer would put read `BadKind`: C2m's choice, that the writer names `BadMark` for a bare mark on a plain stream, stands.)

**Questions.** Read for slice 1 by 3.2: 5, 10, 18, 19. Still open: 7, 26 (the client model), 29, 33 (the owner's), 34 (a client holds user resources at depth 1).

## 4. Rules

### 4.1 The marker

One file, `client/src/rule.ts`, P6's: two overload signatures, `rule(id, body)` and `rule(id, body, off)` *(checked: probes/p6/rule.ts:24, :25)*, for three forms (a block, a guard, a value); `rule-env.ts` reads `RULE_OFF=<id>[:rust|:ts]` (the server page's gate 17). P6's header puts it in `server/` *(checked: probes/p6/rule.ts:18)*; it goes to `client/`, since the server imports the client's session code and the client imports nothing of the server's (BUILD 2.1: a browser loads `client/` alone). The scan reads every `.ts` file *(checked: tools/rule-scan.mjs:88)*. `flow` uses `rule!`.

### 4.2 Ids held here

All slice 1 *(checked: the ledger)*. Each file names the event table its ids are planted in; after each id, its off form, then its seeded catch (5.1, 5.5) if it has one. "none": a test holds it with no switch (as kernel DESIGN 4.3); "half": another page holds its other half.

**TypeScript.**
- lens.ts, C-write: `lens.1` (none: a test counts state and sends over 10^6 steps); `lens.2` (the first verb-named step is the verb); `lens.3` (a probe name reads as a lens).
- write.ts, C-write: `write-surface.1` (a number step stays a number); `.2` (each copy encodes again; CL2); `.3` (nothing checked at issue); `.10` (none: no store write outside fold.ts); `subscribe.24`, `.26` (none); `.25` (resolves at the answer; M-ryw; planted in C-select).
- link.ts, C-link: `write-surface.13` (a frame per ask; CL1); `links.2`, half (none); `links.3`, half (checksum not checked). error.ts, C-answer: `error-shape.1` (the wire's code passes through; M-inside).
- session.ts, C-answer: `client-sessions.1` (any copy's answer taken; F-02); `.2` (the last life's id kept; F-02); `.7`, the writer's half (a copy-0 refusal is no hole; M-finish); `stream-numbers.1` (the last number used again; F-02); `.2` (the number less 1, holes ignored; M-finish); `.3` (a new life names its old last; M-finish); `.6`, the writer's half (only the refused write goes again; M-order); `.9`, the writer's half (the floor is the ask's own number; F-02).
- C-answer: call.ts, `methods.1` (a path call goes to any server; CL7), `stream-numbers.14` (the call sent again, no hole; F-02); route.ts, `route-smart.1` (again to the same guess; M-finish), `.2` (final, with the inside code; M-inside). C-open: lease.ts, `presence-rows.1` (no renew; M-lease). C-select: positions.ts, `positions.2` (`get` carries no floor; M-mono).
- index.ts, C-open: `open.1`, half (a server marker ignored); `open.2`, half (resolve at `HELLO`); `open.6`, half (writes in flight left waiting; M-finish); `world.1`, half (an unbound name links as live; the server page's `world`).
- select.ts, C-select: `selection.1` (ready at the first picture; M-cover); `.2` (the client's own count; F-04); `.3` (an applied record applied again; F-04); `subscribe.10` (another sub's picture taken); `.11` (no clear; M-rows); `.12` (none); `.13` (the cursor not set; CL3); `.14` (any record taken; F-04); `.16` (the cursor stays; CL3); `.18` (stays on that server; M-finish if reached); `.20` (no cursor; M-finish if reached); `hold.1`, half (a `SUB` per `connect`; CL3).
- fold.ts, C-fold: `subscribe.15` (a run folded twice; F-04); `commit-object.1` (an object per link; CL3); `.2` (`prev` is the new row; `total`); `fold-all.1`, half (a field write dropped; M-rows); `fold-all.4`, half (a throw in the `lane()` call goes up into `deliver`); `connect.3` (one call per frame; CL3). data.ts: `whole-hold.1`, half (none).
- connect.ts, C-fold: `connect.1`, `.5`, `link-ends.1` (none; `link-ends.1` is the `WeakRef` wall); `connect.2` (`undefined` before ready); `link-ends.4` (the first call synchronous); `fault.1`, half (the throw goes up into `deliver`). get.ts, C-select: `get.1` (the `SUB` kept); `get.2` (always a trip; CL6). codec/record.ts, C-codec: `subscribe.42` (an unknown must-understand code stepped over).

**`flow`**, F-flow: lib.rs: `subscribe.1`, `.2` (served anyway; F-04 if reached); `.4` (served before `Loaded`; F-04 if reached); `.5` (taken past the applied offset; F-04 if reached); `.7` (dropped with no `END`; M-finish if reached). snap.rs: `subscribe.3` (none). delta.rs: `positions.1` (slots touched from the round before; CL3); `subscribe.6` (a group's last subscriber skipped; M-flow); `.32` (the records part built per subscriber; its frames are byte-equal, so its catch is CL4's count). queue.rs: `subscribe.31` (no cap; CL5).

**Both**, planted in both tables: `subscribe.27` (no `END` sent; the sub stays), `.28` (none), `.37` (each part applied as it comes; one part whatever its size; M-cover if reached), `.41` (time steps all 0; M-time).

### 4.3 Ids leaned on

Every slice-1 id has one owner in the server page's tally (its 4.4). The client's code rests on: **the kernel's page**, `stream-numbers.4` to `.9`, `.16`, `client-sessions.7`'s logging, `slot-table.1`, `writer-time.3` (`.1` and `.2` are 1b's, DESIGN 4.3); **the server page**, `links.1`, `.5`, `cluster-version.1`, `route-forward.1` to `.3`, `client-sessions.5`, `.9`, `presence-rows.2`, `.3`, `methods.2`, `.10`, and the other halves of 4.2's; **the deriver's page**, `srchi-marks.6`; **`data` 5**, `data-lane.1` to `.3`, `data-store.2`, `.5`.

## 5. Tests

### 5.1 Monitors over 1,000 full-stack seeds

This page owns the slice's monitors F-02, F-04, TEST-13 and `total` (BUILD 3.4), and the client's own, each on every seed, over the harness's record of each client's asks, answers, frames and callbacks and of each server listener's calls.

| Monitor | Checks |
|---|---|
| F-02 | an attempt applies at most once; one answered `done` has one record in its group's committed log, at that version; a refused one changes no row; a call's writes land once. In `sim` at each apply, and over the histories at the seed's end |
| F-04 | per client and slot, the records applied are the committed log's from the picture on, with no gap, repeat or swap |
| TEST-13 | 5.2 |
| `total` | at every callback and server listener call, a field's sum over the rows held, and the total kept from `c.diff`, equal the plain fold's over both groups at that cut |
| M-rows | at every callback, the store equals the plain fold at its cursor |
| M-cover | a ready selection's cursor names all 4,096 slots |
| M-ryw | a write resolving under a selection finds its slot's cursor past it |
| M-mono | a `get` never gives a row older than one this process saw |
| M-order | a writer's taken writes to a slot commit in number order |
| M-inside | no block-140 code reaches app code; every rejection has a code, an outcome and a hint |
| M-finish | after the heal, every ask has one final answer and every selection is ready |
| M-lease | with no pause past `session.ms`, no session lapses |
| M-flow | each subscription gets its group's committed records after its start, in order |
| M-time | each commit's time is its batch's writer time |

The server page's table of configurations holds every page's; this page adds `slow` (a client stops reading) and `lapse` (a client paused past `session.ms`), and runs in BUILD 3.4's three (a leader killed, a partition, a retry landing twice). The world interleaves the two groups' links (TEST-12).

### 5.2 Histories and the outside checker (TEST-13)

One history per seed, JSON lines `{ process, type, f, key, value, version, stream, slot, number, at }`: `type` is `invoke`, `ok`, `fail` or `info` (`unknown`); `f` is `write` or `cas` (a write with `if: { version }`); `stream`, `slot` and `number` name the attempt; `at` is the world's tick. Each callback adds `{ process, type: 'commit', positions, at }`, `positions` naming each slot its run touched with its epoch and sequence, so the recorder's viewer joins its hops by them.

Porcupine, a Go program pinned to a release, checks each partition's history as a register with versions at the end of every seed of the 1,000; CI already carries Go for P1 *(checked: BUILD 2.5's T1)*. Its cost is under a second a seed *(a guess)*, measured at C9; if more, it runs on a shard in the loop and on all 1,000 nightly. In the loop, a fast check in `sim` orders each partition's answered versions against real time. Slice 1 has no fresh read (`get.3` is slice 4), so F-04 and M-mono hold reads.

### 5.3 Event tables

Per module, inputs to outputs, no world, each named so a plant can name it: **C-open** (the open's steps, a server marker, an unbound name, the hint, a hint before a `SUB` on a new link, a failed check, `destroy()` mid-write, renews); **C-write** (the lens, each check at issue, one encode, the handle); **C-answer** (2.4's table row by row, for a write, a call and a caller-supplied stream; each hole case; a new life after a restart; the lapse); **C-link** (one frame per turn, a bad checksum or decode, `HELLO`); **C-select** (pictures, `DELTA`s next, dropped and past a gap, kinds 1 and 2, each `END`, a resume, `get`); **C-fold** (records, versions, `prev`, the commit object, throws); **C-codec** (the goldens, a planted must-understand code); **F-flow** (each input in each state, both modes, batches before `Loaded`, at and below the floor, a full queue; frames byte-exact against W1's goldens; CL4's count).

### 5.4 Planted mistakes, fixed now

A plant switches one id off by its 4.2 off form, in the table 4.2 names; a catch counts only on a seed green with no plant. `client-sessions.7`'s halves are planted apart: this page's switches only its TypeScript site, the kernel's half on; the kernel's page plants its own (its 4.1). With no hole, the next write names the refused number before it and gets `gap` for ever: M-finish goes red.

**The count** *(counted from 4.2)*. 62 sites with an off form: 50 in TypeScript, 9 in `flow`, 3 in both. Each has an event-table row its off form turns red: 62 of 62, above a bar of 52.7 sites *(arithmetic: 0.85 × 62)*. The server page's tally (its 4.4) counts 53 of them as this page's switched ids: its client row's 64 ids less the 11 with no switch; the other 9 sites are halves of ids the kernel's page or the server page counts. 47 of the 62 have a seeded catch, 8 only if reached (5.5): the sure seeded reading is 39 of 62, 63 % *(arithmetic)*.

### 5.5 Counted pins and timed pins

Counted (BUILD 2.3), on every seed: **CL1** frames per link per turn, 1. **CL2** encodes of a write's change over all its copies, 1. **CL3** `lane()` calls and commit objects per run, 1; `SUB`s per group with no fault, 1, and for a second `connect`, 0. **CL4** `flow`'s records part per batch, 1 whatever the subscribers. **CL5** a link's queue never past its cap. **CL6** trips for a `get` on a held row, 0. **CL7** trips per call in a still world, 1.

**Reach counts**, per configuration, each above 0 or the configuration is retuned: one for each id 4.2 catches only if reached, and an `END backpressure`.

Timed: a version's text read at epoch 0 and at a raised epoch, in TypeScript, against E-62's 50 ns bar, which closes question 7 *(checked: spec/slices.json)*. PERF-11, 3 million deliveries a native core-second *(checked: REQUIREMENTS)*, is 1b's; in 1a `flow`'s bench is a relative reading, no bar.

### 5.6 Gates on every change

The kernel's page's twelve (its 5.4), the server page's, and:

18. `node --test --experimental-strip-types 'client/test/*.test.ts'` ends with no failure (Node 22 takes no folder there); section 1's walls are in it, beside spec/RECORDER.md's clock lint, which it runs. And `node tools/typecheck.mjs client` ends `ok typecheck`: a strict check by TypeScript's `tsc`, which allows only syntax Node's type stripping can erase; the server page's gate 15 uses the same tool.
19. The codec guard's first half (3.3), over the golden files of the forms built so far: C2, C2m and C3 each add theirs to the list.
20. Touched TypeScript rules bite: for each id whose `rule(…)` a diff adds or moves, its event table or the seeds with `RULE_OFF=<id>[:rust|:ts]` go red (the kernel's gate 10's twin, in the server page's gate 17's form).
21. `flow` rides the kernel's gates 1, 2, 4, 7 and 10; `tools/kernel-switch.mjs` sees it in the kernel's graph, where its `switch` must be off (kernel DESIGN 1.3).

## 6. Order of work

Small commits, each green on 5.6. Sizes are lines with tests, guesses.

| # | Commit | Waits for | Turns green | Size |
|---|---|---|---|---|
| S0.1 | SHAPES: 3.2's edits | | `ledger-gate` | text |
| S0.2 | STATUS: section 0's picks, 7.2's open points, 7.4's lines; the kernel's page: `flow` as its one new dependency | | `ledger-gate` | text |
| C1 | `client/`: package, `rule.ts` (from P6), `world.ts`, `fault.ts`, walls | starts now | gate 18 | 300 |
| C2 | codec: numbers to batch (SHAPES 1 to 5) with depth-2 keys, and an ask's writes (7.5 fields 14, 15); the five mark files skipped | C1 | gate 19 on 103 files *(counted: 95 of SHAPES 1 to 5, 8 `ask-write` and `bad-ask`)* | 1,100 |
| W1 | `wire`: frame, `HELLO`, `PING`, `ASK` with the hint, `ANSWER`, `SUB`, `SNAP`, `DELTA`, `END`, CRC combine, goldens | S0.1; beside the deriver's M1 (shared goldens) | `wire`'s goldens, fuzz | 1,200 |
| C2m | codec: bit 6, a bare mark's slot and ask | the deriver's M1 | gate 19 on M1's files | 150 |
| C3 | codec: frames and messages, and the cursor (SHAPES 3.3) | W1 | gate 19 on W1's files | 600 |
| C4 | lens, writes, sessions and caller-supplied streams, routing, the call, errors, the open, on a scripted server | C2, C3 | C-open, C-write, C-answer, C-link; CL1, CL2 | 1,500 |
| F1 | `flow`: both modes, the ring, the queue, the link step, its `rule!` sites | W1 | F-flow; CL4, CL5 | 1,500 |
| C5 | selections, fold, commit objects, `connect`, `get` | C3; `data` 5's pre-release (`lane()` with versions, the version column) | C-select, C-fold; CL3, CL6 | 1,300 |
| C6 | client and `flow` in the full-stack world; harness, histories, monitors | the server page's S4 (the world), S3f (Node with `flow`); the kernel's stage B | writes-only seeds; F-02, F-04, `total` | 800 |
| C7 | the lease: register, renews, a lapse's `conflict`, on a scripted server | C4; the client model's lapse | C-open's renews, C-answer's lapse | 300 |
| C8 | the call through the stack | the kernel's stage D (D4 after card 0009); the server page's S7 | call seeds; CL7 | 300 |
| C9 | `lapse` in the world; 5.4's plants; Porcupine on every seed; the 1,000-seed reading | C6 to C8; the server page's S5b, which takes C7; the client model | `lapse`, M-lease; 5.4 caught; reach counts | 500 |

**Where the build is.** C1 is done (2026-12-07): `client/package.json` and `tsconfig.json`; `rule.ts`, P6's marker as it was, and `rule-env.ts`, which reads `RULE_OFF=<id>[:rust|:ts]` and switches the TypeScript half unless the suffix is `:rust`; `world.ts`, the one file with the wall clock, a clock that never goes back, random bytes and a live timer: under a world the clocks are the world's and the bytes the seed's, and the timer is refused, as the world's runner steps each process; `seeded`, the bytes a seed below 2^64 gives, each call's bytes running on from the last's; `fault.ts`, the fault printer, which reads a stack to find the app's place for the first 64 faults of a place and kind, then for one in 64 picked by a hash of the count so a second bug's throws cannot all miss, and prints a value it cannot read once a place; the walls of section 1 as `client/test/walls.ts`, reading every folder, a name after a dot or as a string's whole text, and only plain import paths, each planted break caught; and `tools/typecheck.mjs`. `world.2`'s marker is the server page's (its J11), so C1 leaves its site in `world.ts` to that page's step. The recorder's clock lint (spec/RECORDER.md 2.9) is in force over `client/src`, and gate 18 runs it. C1 is about 1,050 lines with tests, against the guess of 300: the walls and the printer's cases took most. C2 is done (2026-12-07): the codec in `client/src/codec/`, SHAPES 1, 2, 3.1, 3.2, 4 and 5 and an ask's write, each file the twin of `wire`'s, with `batch.ts` beside `record.ts` as `wire` keeps its own; the cursor (SHAPES 3.3) goes to C3, beside W1's goldens for it. Gate 19 checks 103 golden files and skips the five with the draft's mark fields. Its reads refuse with `wire`'s names in `wire`'s order; the client's own names are `UnsafeNumber` (a slot sequence, number, floor, term, base or time of 2^53 or more, refused only once every check `wire` makes has passed), `MarkNotYet` (bit 6, until C2m, raised where `wire` starts to read the mark, so a mark cut short is `MarkNotYet` where `wire` says `PastEnd`), `Unencodable` and `BadVersionText`. Its writers refuse what its reads refuse, a key's step included (`BadStep`, `StepTooBig`), and leave the writer as it was. `subscribe.42`'s codec half has its marker in `record.ts`: a must-understand change type or record kind ends the read with `MustUnderstand`, and with the rule switched off the record is skipped, which `codec-log.test.ts` checks (gate 20). E-62's bench is `client/bench/version-text.ts`: a text made and read back at epoch 0, at epochs 1,000 and 65,535, and at those two in turn, as a client with two groups meets them, its worst line against the 50 ns bar. Its readings, on a cloud box and so provisional (V5-47), miss: about 35 to 60 ns made at every line, 20 to 30 read at epoch 0, and 55 to 75 read at a raised epoch, the worst line, where a text made the old way, a digit at a time, took 300 ns. Question 7 stays open until a reading on the owner's machine. C2 is 1,510 lines and 922 of tests, against the guess of 1,100 with tests. C2m is done (2026-12-07), on M1 (4950bd4c): the codec reads and writes marks as 3.3's picks say, a mark's number and floor as bigints, `MarkNotYet` is gone, and gate 19 checks all 124 golden files of M1's end (91189431), the 19 with a mark among them. M1's last fix, that an ask's write refuses change type 3 before the record kind and bit 7 (SHAPES 11.11 rule 3), is the client's too, with its two golden files. It added about 130 lines and 170 of tests, counted net, against the guess of 150. C3 is done (2026-12-07), on W1's reviewed end (94557faf), by its picks (3.3), amended for that end: `frame.ts`, a frame and its messages, the verbs and the flags each names; `cursor.ts`, SHAPES 3.3, with the slot runs a `SNAP`'s place shares; `link.ts`, `HELLO` and `PING`; the whole `ASK` (a write, a call and a hint) at the end of `ask.ts`; `answer.ts`, `ANSWER` with the check's answer; and `flow.ts`, `SUB`, `SNAP`, `DELTA` and `END`. Each is the twin of `wire`'s, writer and reader both, and `crc.ts` gains a running update, so a frame's checksum runs over its head's first 8 bytes and then its body. Gate 19 checks all 298 golden files of W1's reviewed end but the recorder's tape files, a form the client does not build, 174 of them bad and 25 with a mark, and names every file that fails, not only the first. `codec-frame`, `codec-link` and `codec-flow` round trip each form, refuse each fault by `wire`'s name in `wire`'s order, and leave a refused reader where it was and a refused writer as it was; `codec-flow` holds C-codec for a `DELTA`, whose must-understand record `subscribe.42` governs. A seeded check, `codec-mutate.test.ts`, changes each byte of the 57 good link files to eight values and makes 200 seeded edits a file, its length and checksum made right, and reads a frame's messages with their verbs' readers too: each of its 29,633 inputs is refused by one of the codec's names, or reads and writes back to the same bytes. It asserts 16 names and reaches 28; 105 of its refusals are `UnsafeNumber` *(counted: the line it prints)*. A review compared the readers with `wire` outside the gates, on about 552,000 changed inputs: they agreed on every one but those the client refuses `UnsafeNumber`, its own name, and a cursor with a byte after it, which the client named `UnsafeNumber` before `wire`'s `Trailing`, fixed at C3's review. (The 126,558 inputs and 112 `UnsafeNumber` this note first gave came from a harness outside the repo, not from `codec-mutate`.) One point went to W1's review, which fixed it: `wire`'s check's answer added a run's first slot and its length as a plain `u64` sum, which panicked past 2^64 in a build with overflow checks, the workspace's release build among them, where `wire` says it never panics; the client refused it `BadLayout` (pick 4). C3 is about 1,340 lines and 990 of tests, counted net at W1's reviewed end, against the guess of 600: both halves of every form (pick 1), the writers' checks that a field rides only with its code (pick 6), the byte tables drawn in the files' notes and the mutation check took the rest. C3's review (3.3's last amendment) added about 170 lines and 380 of tests, counted net: five fixes, each with the test that fails on the old code, and tests for the orders and tables planted mistakes had passed. C4 is built so far (2026-12-07), by 2.12's picks, on a scripted server, and it is **not done**: card 0011's questions 1 and 2 are the owner's and still open, so each path that needs an answer stops with an `OwnerQuestion` (pick 10), and C4 is done only once the owner answers both and the two constants in `owner.ts` are set. Built: `client.ts`, the step object; `index.ts`, the open, the handle and `useClient`; `lens.ts`, `write.ts`, `call.ts`, `session.ts`, `route.ts`, `link.ts` and `error.ts`; `owner.ts`, the two seams; and `world.1`'s marker in `world.ts` (pick 11). The tests follow C-open, C-write, C-answer and C-link, with CL1 and CL2, on `client/test/script.ts`, the scripted server, and run each of card 0011's paths unset and under both options. The walls let no file of `client/src` but `owner.ts` name `answerForTests`. Each of the 24 markers goes red with its rule switched off: `client/test/bite.ts` runs C4's four test files once per id and ends `ok bite: 24 of 24 ids go red`. Left for later steps: `write-surface.10`'s test, which needs C5's store; the lease, C7's; `connect.wait` (pick 5); and a hole for the kernel's `LEFT_OUT`, whose code on the wire the server page names (pick 9). C4 is about 1,850 lines and 1,650 of tests, against the guess of 1,500 with tests: 2.4's table read for a write, a call and a caller's stream, both options of each of card 0011's questions, and the scripted server took the rest.

Other pages wait here on F1, for the deriver's read (its R4), and on C4, for own asks (the server page's S5a, the deriver's R1), which need a session's id and stream code, not its lease (pick 13); and on C7, for a server life's lease (the server page's S5b). **The client model** (spec/slices.json: a stall check, a lapse not yet committed, two resources on one link) runs outside this page. Two resources on one link must pass before C6 merges; if not, a link per resource, and only C3, C4's open and F1 change. The lapse must pass before C7; if not, the server page's step changes, not the client's.

## 7. Risks, open points and owner points

### 7.1 Risks

- Most monitors wait on the full-stack world; until C6 the client meets only a scripted server.
- A TypeScript codec on the hot path: PERF-09's client half is advisory in slice 1 *(checked: BUILD 3.4)*.
- The two applies may part below a field write under an array (NOTES 50) and on inherited names, both STATUS open points; M-rows will show it.
- If the CRC combine costs more than a pass at small batches, a `DELTA` body checksum is a byte edit before SHAPES is fixed.

### 7.2 Open points (the builder's, a line each in STATUS)

1. `flow`'s two caps: set by C6's `slow`, read again at PERF-11.
2. The CRC combine against a pass, at PERF-11's first run.
3. Whether writes wait for the lease's commit: the `#sessions` majority model (BUILD 5 item 12).
4. A number step in a key the client reads: no TypeScript writer makes one; the client ends the selection with a named fault until question 34 settles.
5. Porcupine's cost a seed, measured at C9.
6. SHAPES 4's encoder that builds one function per list of keys: closed for slice 1 by SHAPES 4, which now says slice 1's codec loops over a value's keys, as the clock lint refuses code made from text. The client's codec speed is advisory in slice 1 (BUILD 3.4).

### 7.3 Owner points

1. **A call past its deadline answers `unknown` in slice 1**, as the model does; `error-shape.3` (slice 4) says `timeout`. (A) `unknown` now, `timeout` from slice 4: a code users see changes then. (B) `timeout` now, outcome `unknown`, `cause` naming the inner code: `error-shape.3` comes forward, a rule moved between slices.
2. **An attempt's text** (question 29), which users read in a `FeroError`. Its draft: "Session in hex, a dash, the call id" *(checked: SHAPES 12)*. Slice 1 has no call id for a write. (A) The session in hex, the slot and the number, dash-joined: no new id. (B) A call id per attempt, as the draft reads: one more id to make and carry, about 8 bytes an attempt *(a guess)*.
3. **`connect` on a partition waits for slice 4.** `connect.1` (slice 1) speaks of "the lens's partition", but BUILD 3.4's L3 row builds a whole resource only, and SHAPES 11.8 puts selector kind 2, a partition's link, in slice 4; edit 1 brings kind 3 forward only as `get`'s one-time read, with no link, so no rule moves. (A) Root only in slice 1; below it, `bad-path`. (B) Kind 2 now: about 400 lines *(a guess)*, with `selection.4`, `.5` early, rules moved between slices.

The version's split, inherited names and 2^53 at issue touch the client too; they are the kernel's page's 7.3 items 1, 11 and 13.

### 7.4 The builder's lines to log in stage 0

Beyond section 0 and 3.2: `Object.prototype`'s twelve names, an interim list; number steps made text; user resources at depth 1 on a client; no linger after the last `disconnect`.

## Sources

As cited inline; the server page, the deriver's page and spec/RECORDER.md as committed on 2026-12-07.

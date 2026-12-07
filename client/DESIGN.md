# The client's design: the client and the live link in slice 1a

This page is the design of slice 1a's client and of the live link, both halves, written before their code. Code and commits can cite it by section, as "client DESIGN 2.5".

## Before you read

**What it designs.** The TypeScript client in `client/`: the lens, `get`, `connect`, plain writes, one method call, sessions and stream numbers on the writer's side, routing, the codec, the one marker file and the one clock-and-random file (the server's TypeScript shares all of these). The live link, both halves: the fold through `data` 5, and a new Rust crate, `flow`, that moves committed bytes to links and, in log mode, to a reader in the server's own process. The monitors F-02, F-04, TEST-13's checker and the total.

**What it does not design.** [server/DESIGN.md](../server/DESIGN.md), **the server page**: the full-stack world and its one table of configurations, founding, the layout's bytes (its E8), Node (routing, frames, its calls into `flow`), the line (call 3 among them), the leader's half of sessions, a server's open, a method's server half, the slice's T4 tally. [server/derive/DESIGN.md](../server/derive/DESIGN.md), **the deriver's page**: the deriver and its marks' bytes. [spec/RECORDER.md](../spec/RECORDER.md): the trace, the clock lint, the viewer. [crates/kernel/DESIGN.md](../crates/kernel/DESIGN.md), **the kernel's page** ("kernel DESIGN 2.5"): the judge, the rows, the apply, stage D.

**Marks.** *(counted)*; *(checked: file)*; *(reasoned)*, argued, not run; *(a guess)*, as every size and dial is. This page ran nothing. Counts as of 2026-12-07. BUILD, LAYERS, API, CONNECT and REQUIREMENTS are `docs/v5-space/*.md` on the `design` branch; SHAPES, NOTES, ROWSTORE and the ledger are in [spec/](../spec/README.md); V5-n are [docs/DECISIONS.md](../docs/DECISIONS.md). **The model** is [models/leader-path/README.md](../models/leader-path/README.md); **the model's client**, `crates/sim/src/lead_client.rs`.

**Words.** A **link**: one connection to one server, shared by every resource the two share (`links.1`); a **local link**: a reader in a server's own process, through the line's call 3. A **selection**: what a `connect` names; in slice 1 the whole resource, one `SUB` per group. A **picture**: a `SNAP`, one group's rows at one position per slot. A **run**: one batch's records in a `DELTA`. A **cursor**: per slot, the last position applied here. An **attempt**: one write or call; a **copy**: one send of it; a **hole**: a number its writer will never name as the number before. A **hint**: an `ASK` of kind 5.

---

## 0. The picks, one line each

1. **Shape**: a step object with no I/O (`deliver`, `tick`, `drain`); clock, ids, sockets and timers in `client/src/world.ts` (BUILD 2.1; TEST-02).
2. **Codec**: its own, in TypeScript, byte-equal to `wire`'s goldens (V5-23 item 1).
3. **The server's half**: a new `no_std` crate `flow`, on `wire` and `rule`; Node owns one `flow::Links` and calls it in its step, so a replay remakes every `DELTA`. None exists yet *(checked: crates/)*.
4. **Open**: one hint carrying the resource check; layout and leaders come in its `ANSWER`; no home records in slice 1 (`open.2`; the server page's E7, E8).
5. **A selection**: one `SUB` per group, ready once both pictures are in (BUILD 3.4's L3 row; `selection.1`).
6. **Numbers**: taken at issue, per slot; floor and number before worked out per copy (`stream-numbers.1`, `.2`, `.9`), as the model's client does.
7. **Resends**: a write, same number until a definite answer; a call, only after an answer saying it was not taken; `skipped` on a call reads `ok` (API 7; E15; card 0009).
8. **A call's deadline**: 10 s; then `unknown` if a copy left, else `timeout` (E15 as the model holds it; owner point 1).
9. **When a write resolves**: at its answer; under a live selection, once its slot's cursor passes it (`subscribe.24` to `.26`).
10. **Session id**: 8 bytes from the world's ids, bit 63 cleared, new each life (`client-sessions.2`); bit 63 set marks a deriver's stream (the deriver's E1).
11. **A caller-supplied stream**: id and numbers from the caller; no lease, no holes (for the deriver).
12. **The lease**: a plain write to `#sessions`, then renews guarded by `version` (`presence-rows.1`) *(reasoned)*.
13. **Writes before the lease commits**: sent at once (`client-sessions.5`); a model may change it (7.2).
14. **Routing**: FNV-1a 64 of the partition's UTF-8 (SHAPES 2); the layout from the hint's answer; leader from hints, then answers (`route-smart.1`).
15. **The fold**: one `data` store per resource; one `lane()` call per run, with versions; one commit object per run (`whole-hold.1`, `data-lane.2`, `commit-object.1`).
16. **Fan-out**: a `DELTA`'s records part and its CRC built once per group a round, CRCs combined per link (`subscribe.32`; question 10) *(reasoned)*.
17. **A slow link**: a byte cap per link; past it `END backpressure`, then close (`subscribe.31`; question 18).
18. **Resume**: from `flow`'s ring above its floor; else a picture (`subscribe.20`).
19. **A local reader**: `flow`'s log mode, whole batches; below the ring's floor, `END expired`.
20. **Left out**: refused where issued, with an 11.7 code that fits and a hint naming the slice; SHAPES 11.7 leaves these names to the slice's page.
21. **A refusal at issue**: the handle rejects; an assignment throws, as API 3.6 does for `backpressure` (V5-17).
22. **The marker**: one file, `client/src/rule.ts` (4.1).
23. **TEST-13**: JSON-line histories; Porcupine, which REQUIREMENTS F-02, F-04 and TEST-13 name, on every seed of the 1,000; a fast check in the loop.

## 1. Where it sits

**Process.** The client is TypeScript on one Node main thread: no addon, no worker (BUILD 2.1). The server's half is Rust in `flow`: in 1a one `Links` per simulated server, owned by its Node in the kernel crate and called inside `Node::step`, so every input `flow` sees is a Node input on the tape (`input-recorder.1`); in 1b on the link threads. A server's JavaScript never sees a subscriber (spec/README). The kernel crate gains one dependency, `flow`, with no I/O, clock or randomness: an edge for the kernel's page 1.2.

**Files.**

```
client/src/   index.ts (the open)  client.ts (step object)  world.ts (clock, ids, sockets, timers)
              rule.ts (marker)  fault.ts (fault printer)  data.ts (the one seam onto data 5)
              lens write session route lease call link select fold connect get positions error
              codec/ num text crc version slot value change record frame ask answer flow
client/test/  node --test; golden.test.ts reads crates/wire/golden
crates/flow/  lib.rs (the door)  subs.rs  ring.rs  delta.rs  snap.rs  log.rs  queue.rs
crates/wire/  new: frame.rs, link.rs, flow.rs; ask.rs grows to the whole ASK and ANSWER
```

The server imports `rule.ts`, `world.ts`, `fault.ts`, the session and stream code and the codec; the client imports nothing of the server's.

**Walls**, each a test. `client/` imports nothing from `server/`, `world/`, `crates/` or native code. Only `world.ts` names `Date`, `performance`, `Math.random`, `crypto`, timers or `net`: spec/RECORDER.md's clock lint checks all but `net`, this page's wall checks `net`. Only `data.ts` imports `data`; no fero table keeps `data`'s rows (`fold-all.6`). No `WeakRef` or `FinalizationRegistry` (`link-ends.1`). `flow` has no I/O, clock or `unsafe` and never depends on `kernel`: a picture's rows come in through a writer its caller fills.

## 2. How it works

### 2.1 The step object

Three calls change a `Client`: `deliver(link, bytes)`, `tick(now)` (resends, renews, deadlines) and `drain()` (each link's frame). A write puts its ask in its leader's link buffer and asks for one flush at the turn's end (`queueMicrotask` live, the app step's end in the simulator), so one turn's writes leave in one frame per link (`write-surface.13`).

### 2.2 Open

`open(name, opts)` in `index.ts` opens a resource as a client: a bare name or `server: false` (`open.1`'s client half). On a Node process the server page's open picks the role and calls this one for a client; a server marker that reaches it is refused `config`.

1. **Under a world**, `world.ts` says whether the world binds the name; an unbound name is refused `unbound` (11.7, 127) before any frame leaves (`world.1`'s client half).
2. **Link to a seed**: `HELLO`, role 2, the project, the versions, member id zero, 16 nonce bytes from the world (SHAPES 7.3; `links.2`'s client half).
3. **One hint**: an `ASK` of kind 5 with the resource check (7.5 field 4, flag bit 0), no write and no partition (3.2 edit 5), answered at once by any server. Its `ANSWER` field 12 gives the resource id, the protocol version, the home group's incarnation and the method table and, by the server page's E8, the layout and a leader hint per group.
4. **The same for `#sessions`**, on the same link (question 26).
5. **Resolve**: reached a server, learned the leaders, no rows (`open.2`'s client half). The session registers in the background (2.7). A later leader comes from `moved`; no slot moves before slice 3.

A first `ASK` or `SUB` for the resource on another link carries the check again: an `ANSWER` carries field 12 whole, a `SNAP` its first four parts (3.2 edit 3). `destroy()` ends the handle's links; writes in flight answer `destroyed` (`open.6`'s client half).

### 2.3 The lens and a write

**The lens** is a `Proxy` over a frozen path; a step keeps and sends nothing (`lens.1`). A call reads its last step as the verb: `a.b.set.set(5)` writes the field `set` (`lens.2`); the seven probe names read `undefined` (`lens.3`). Any called step that is not a verb (`set`, `remove`, `get`, `connect`) is a method call (2.6); with no method table in slice 1 (`methods.6` is slice 4), a wrong name comes back `no-such-method`.

**A write.** (1) *The key*: the partition, then the field path. A user resource is held at depth 1, as `data` does (`data-store.6` is slice 4); the codec also takes depth-2 keys, for system resources such as `#groups` (`record-key.1`). A number in `f.set`'s path becomes its string, so every form makes one record (`write-surface.1`) and no client sends a number step past 2^53 *(reasoned)*. (2) *Checks where issued* (`write-surface.3`): `unencodable` (a bigint, function, `Date`, `Map`, `Proxy`, lens, nesting past 60), `invalid-key` (an empty step, `__proto__`, `Object.prototype`'s twelve names), `bad-path` (the root). Nothing is sent: the handle rejects, outcome `refused`; an assignment throws. (3) *Encoded once* (`write-surface.2`): each copy puts a fresh head (7.5 fields 1 to 13) before the kept change bytes; the number is taken now (`stream-numbers.1`). (4) *The handle*: a `PromiseLike` whose promise is made at the first `then`; only the committed stage is built (SHAPES 11.6). (5) *The answer*: `done` with version v gives `{ key, version, attempt }` *(checked: API 6)*; under a live selection holding the partition it waits until this process's cursor for the slot reaches v (`subscribe.25`, `.26`), else the answer resolves it (`subscribe.24`). No row shows before its commit is folded (`write-surface.10`). (6) *A refusal* is a `FeroError`: code, outcome, key, attempt, `current`, `retryAfter`, a hint naming the next call (`error-shape.1`). The attempt's text is the session in hex, the slot and the number, dash-joined (owner point 2).

### 2.4 The session, its streams and the answers

**A session**'s 8 bytes, bit 63 clear, are every ask's stream (7.5 field 5). Per slot it keeps the last number made, the open numbers and the holes, and per copy works out the **number before** (field 10: the highest lower number that is not a hole, else 0; 0 at a life's first ask to the slot; `stream-numbers.2`, `.3`), the **floor** (field 7: the lowest open number, `stream-numbers.9`), the **copy number** (field 8) and the **time left** (field 9: a call's deadline less now, or a write's resend span, *a dial drawn per seed*).

**A caller-supplied stream.** The same code takes a stream whose id (bit 63 set) and numbers its caller gives; the numbers rise but skip. No lease covers it, so nothing lapses it. It makes no holes: on `unknown` the write goes again with the same number, and a refusal is final but leaves no hole, since a marked write's refusal is logged (`srchi-marks.6`). A life's first write to a slot names 0 before it (`stream-numbers.3`). Its asks go down the line as own asks; Node routes them, a bare mark by its slot (the server page). The numbers and marks are the deriver's page's.

An answer counts only if it names the ask's latest copy (`client-sessions.1`):

| Answer | A write | A call |
|---|---|---|
| `done` | resolve (2.3) | resolve with its result |
| `done`, `skipped` | resolve, `skipped` set, no version | read as `ok` |
| `gap` | again at once, with every lower open write of the stream, in order (`stream-numbers.6`) | again, alone |
| `retry`, `no-leader` | again after retry-after, `no-leader` to the next guess (`route-smart.2`); `retry` also answers asks behind the writer's live call (`stream-numbers.16`) | the same |
| `moved` | `where` becomes the group's leader; again (`route-smart.1`) | the same |
| `unknown` | again after its timer, same number | final; a hole (`stream-numbers.14`) |
| another refusal | reject; on copy 0 a session's number is a hole, since the leader logs no first-send refusal (`client-sessions.7`'s writer half) | the same |
| link lost | again, to the next guess | `unknown` and a hole if a copy was out |

A write never sent within 10 s fails `timeout`, outcome `refused` (E15); a sent write ends only at a definite answer, its session's lapse (`unknown`) or `destroy()` (API 7).

**Routing.** The slot is FNV-1a 64 over the partition's UTF-8 bytes, low 12 bits: `café` is slot 3,465 *(checked: wire's `slot-text` golden)*, never UTF-16 units. The layout names the group; its leader hint, then answers, name the leader (`route-smart.1`); with no guess, the members in turn.

### 2.5 Writer time on the writer's side

A client stamps no time: writer time is the members' median (`writer-time.2`). It reads each run's from a `DELTA`'s time steps (`subscribe.41`) onto the commit object. Its timers run on the world's monotonic clock.

### 2.6 One method call

A called step that is not a verb is one `ASK` of kind 2, with the path (field 12) and the method and argument (field 18), to the leader of the path's slot; on the root lens, to any linked server, with the session in field 5 and 0 in fields 6, 7 and 10 (`methods.1`). While a path call's run is live the leader refuses the same writer's later asks to that partition `retry` (`stream-numbers.16`), and the client sends them again after retry-after: it never waits behind its own call (`kag-c0`, V5-44, card 0008). The answer gives the result after the handler's writes commit, or a code (`threw`, `methods.10`). The handler is the server page's; the take is the kernel's stage D.

### 2.7 The `#sessions` lease (the client's half)

At open the client writes its lease row, keyed by the session's hex, as a plain write, and renews it every `session.ms / 3` *(a guess)* with `if: { version }` naming the last renew's version, one renew out at a time (`presence-rows.1`); `session.ms` is 10 s by default *(checked: API 9)*. A `conflict` on a renew means the leader wrote the lapse as a remove (`presence-rows.2`): every open ask of the old session is told `unknown`, the client takes a new session, and each slot's first ask names 0 before it (`stream-numbers.3`). A leader takes no attempt of a lapsed session (`client-sessions.5`, `.9`), so none lands late. The lapse writer is the server page's leader half of sessions.

### 2.8 The live link: the client's half

**Selections.** `connect` on the root makes one `SUB` per group (two in slice 1), kind 1, state mode, empty cursor, each to a copy of its group: the first member in an order turned by the session id, preferring a linked server *(reasoned: it spreads readers)* (`selection.1`). Later `connect`s share it by a count (`hold.1`'s client half); the last `disconnect` sends `END` on each (`subscribe.27`).

**A picture** (`subscribe.10` to `.13`, `.37`): parts are kept until the last; then, as one change, held rows of the group's slots that it lacks are removed, rows whose version differs are put, and the slots take its position. Ready once every group's picture is in.

**A `DELTA`**: each record's slot and sequence (`positions.1`): the partition's slot for kinds 0 and 1, field 11's slot for a bare mark (kind 2; the deriver's E3). At or below the cursor: dropped (`selection.3`). The next: taken (`subscribe.14`), applied once (`.15`), the cursor moved on (`.16`). Past the next: a gap; resubscribe from the cursor; so too if a listed slot does not stand at its listed sequence after the `DELTA`. Kinds 1 and 2 move the cursor only; bit 6 says fields 5 and 6 are a mark (the deriver's E2). Unknown codes follow SHAPES 11.11 (`subscribe.42`); what the app is told is question 33, the owner's.

**Ends.** On `END retry`, leave that server (`subscribe.18`) and after retry-after subscribe elsewhere with the cursor (`subscribe.20`); `END backpressure` and a lost link alike. A resume cursor is the server's positions, never the client's count (`selection.2`). Per slot the client keeps the highest position seen in any frame or answer (`positions.2`). A frame failing its checksum or decode closes its link (`links.3`'s client half).

### 2.9 The fold, the commit object and the callback

One `data` store per resource holds every row this process keeps, fed by both groups (`whole-hold.1`'s client half). A run's kind 0 records become `HotRecord`s (`type`, `key: [rowKey, ...fieldPath]`, `value`) in offset order and go to `data` 5's `lane()` in one call with their versions *(checked: `data`'s data-5 branch, seam/index.ts:343, :382)* (`fold-all.1`, `data-lane.2`). A throw from app code inside that call goes to the fault printer and the fold goes on (`fold-all.4`'s client half). A version is a `number`, epoch × 2^47 + sequence by SHAPES 3.2's draft, exact only below epoch 64 (question 7); slice 1 raises no epoch, and a version past 2^53 ends the link with a named fault.

Before that call the fold reads each touched row through `data`, as `prev` (`data-store.5`; versions in their own column, `data-store.2`). Then one commit object per run, shared by every link (`commit-object.1`): `diff`, one entry per changed row with `prev`, the row, its version and partition (`commit-object.2`), plus `cursor` and `first`. A link's first commit is its own, the picture as adds, a microtask after `connect()` returned (`link-ends.4`); then `fn(value, c)` once per commit (`connect.3`). The handle has `value`, `ready`, `closed`, `cursor`, a bound `disconnect`, and no `then` (`connect.1`, `.5`); `value` throws `not-ready` until ready (`connect.2`). A throwing callback goes to the fault printer as one stderr line, never into the link's step (`fault.1`'s client half).

**`get()`.** With a ready selection here, the store, no trip (`get.2`). Otherwise one `SUB` of selector kind 3 to a copy of the partition's group, its body the partition's key, its cursor the slot's floor (`positions.2`): one picture, `END end`, nothing kept (`get.1`, `subscribe.28`).

### 2.10 The server's half: `flow`

One `Links` per server process, owned by its Node, with a door like the kernel's. When Node feeds each input, and its walk of the rows for a picture, are the server page's Node-to-flow calls; this section is `flow`'s own.

```rust
pub enum Input<'a> {
    Loaded  { group: GroupNo, slots: &'a [u16], seqs: &'a [u64] },
    Sub     { link: LinkId, sub: u32, sel: Selector<'a>, mode: Mode, group: GroupNo, cursor: Cursor<'a>,
              check: Option<&'a [u8]> },  // E8's parts 1 to 4, when a check rode the SUB
    End     { link: LinkId, sub: u32 },
    Applied { group: GroupNo, batch: &'a [u8], applied: u64 },
    Sent    { link: LinkId, bytes: usize },
    Down    { link: LinkId },
}
pub enum Effect {
    Frame { link: LinkId, parts: Parts },
    Batch { link: LinkId, sub: u32, at: RingAt },                            // log mode
    Ended { link: LinkId, sub: u32, code: u8, earliest: Option<CursorBuf> }, // local link
    NeedPicture { link: LinkId, sub: u32, group: GroupNo },
    Close { link: LinkId },
}
// Links::step(&mut self, Input, &mut Effects); Links::seal(&mut self, &mut Effects): the link step
```

A `LinkId` says whether the link is local; for a local link `flow` gives values, not frame bytes, and Node hands them up as items of kind 1 and 11 (the server page's E9). A check that rode a `SUB` comes in with it, and the first `SNAP` carries it.

- **A `SUB` in state mode.** The fold must be loaded (`subscribe.1`) and at or past the cursor in every slot (`subscribe.2`), else `END retry` (`subscribe.7`); a cursor of another resource or epoch gets `END bad-cursor`. If every cursor is at or above the ring's floor, the subscription joins at the ring's first batch with a record past a cursor. Else `NeedPicture`: Node walks `Group::rows` into `flow`'s `SnapWriter` (when, the server page 2.11), each slot's sequence from `Group::table` *(checked: view.rs:117, :133)* (`subscribe.3`), sent in parts under a cap (`subscribe.37`). A kind 3 read walks one partition, then `END end` (`subscribe.28`).
- **A `SUB` in log mode** (mode 2, selector 1), from a local link only in slice 1. The same checks; every cursor at or above its slot's floor, it joins as above and gets each later batch whole, in offset order (`subscribe.4` to `.6`); any below, `END expired`, its field 4 the ring's floors as a cursor (SHAPES 7.6). No picture. The reader's next move (`derive-loop.6` to `.8`) is the deriver's page's.
- **An applied batch** comes only after this server applied it, from a loaded fold, up to the applied offset (`subscribe.4`, `.5`). One walk hashes each record's partition, or reads a bare mark's field 11, and finds the slots touched (`positions.1`). The batch joins the ring; the group's shared part (the run's count and the batch's records as they are) is built once (`subscribe.32`); each state subscriber gets its head (sub number, slots touched, runs, its first time step, `subscribe.41`) and a reference to it (`subscribe.6`).
- **The ring** keeps a group's last batches under a byte cap *(a dial: 4 MB, a guess)*, with each slot's floor: the highest sequence of that slot in a batch it dropped. After a restart Node applies the committed entries again and hands each to `flow`, so the ring refills up to its cap *(reasoned: the server page remakes Node from them)*.
- **The queue**, one per link, has a byte cap *(a dial: 8 MB, a guess)*; past it `flow` drops the unsent messages, sends `END backpressure` on each subscription and closes the link (`subscribe.31`). An `END` from a subscriber drops it (`subscribe.27`).
- **The link step**, `seal`, makes one frame per remote link per round; Node calls it at its step's end and stamps the protocol version (`cluster-version.1`, the server page's).

### 2.11 What is left out, each by name

Refused where issued, with a hint naming its slice and an 11.7 code that fits (a builder's pick): `config` for an open key (`hold: 'all'`, `open.3`, any key but `server: false` and the seeds); `bad-arg` for an option or argument (`get`'s options, `get.3` to `.5`; every `if` but `version`; `set(fn)`; `from` on a write, but for a record a deriver's `fn` is running now, whose write goes to that deriver's issuer (the deriver's page, 2.1 step 7); `received`, `replicated`); `bad-target` for `until` and `signal` (`link-ends.3`, `.5`); `bad-path` for `connect` below the root, `f.at` (`lens.4`), a `for await` loop (`connect.4`) and a user row key of more than one step; `no-such-method` for `changes`, `past`, `scan`, views, operators, rooms and `batch` (`write-surface.5` to `.9`). Each has an event-table row.

## 3. Bytes

### 3.1 What the client writes and reads

| SHAPES | Writes | Reads |
|---|---|---|
| 1, 3 | all; a version's text with its length character | all, strictly |
| 4 | every tag; a non-integer number as tag 6, from B11 *(checked: kernel DESIGN 2.5)* | every tag |
| 5.1, 5.2 | a change, inside an `ASK`; depth-2 keys for a system resource | kinds 0 to 2, bit 6, a bare mark's slot (the deriver's E2, E3); steps over 5 and 6; stops at must-understand |
| 7.1 to 7.3 | frames, `HELLO` | frames, `HELLO` |
| 7.5 | `ASK` kinds 1, 2 and 5: fields 1 to 3, 5 to 10, 12 to 15, 18; 4 on a resource's first ask on a link; 11 = 0; 13 = 1, or 0 for a hint; a marked write and a bare mark as the deriver's E5 draws them | `ANSWER` fields 1 to 10 and 12 |
| 7.6 | `SUB` kinds 1 and 3; `END` | `SNAP`, `DELTA`, `END` |
| 11.11 | | its four rules (`subscribe.42`) |

### 3.2 Draft edits for stage 0 (S0.1)

SHAPES 0 lets a draft change with no card *(checked: kernel DESIGN 7.3)*. Each is a builder's line:

1. 11.8: selector kind 3, a one-time read, first slice 1; its body the partition's key as 5.1's row-key list (`get.1`, `subscribe.28`).
2. 7.6 `END`: `backpressure` and `bad-cursor` join its codes; question 18 closes for slice 1 with `backpressure` (`busy` stays the card's).
3. 7.6 `SNAP`: field 3's bit 2 says the check's answer follows: the first four parts of 7.5 `ANSWER` field 12, never the layout, which only an `ANSWER` carries (the server page's E8).
4. 7.6: a `DELTA` run is one batch, its records the batch's, in order, unchanged. `SUB` mode 2 comes in slice 1 only from a reader in the server's own process (call 3); over a link, in slice 4.
5. 7.5: field 12 on a write is two counts of 0; field 4's incarnation is 0 on a first contact. A hint in slice 1 carries only the check: field 3 zero on a first contact, field 4, the session in field 5, 0 in fields 6, 7, 10 and 13, field 12 two counts of 0.
6. 11.7: slice 1 never sends `stale-attempt` (`stream-numbers.8` answers `skipped`). Questions 19 and 10 read as their drafts: a refusal is one byte; the frame's checksum covers a `DELTA`'s records.
7. Question 5's draft: a session's 8 bytes keep bit 63 clear, which marks a deriver's stream (the deriver's E1).

### 3.3 Goldens and the codec guard

`wire`'s 108 golden files *(counted: crates/wire/golden; 43 are `bad-`)* are the codec's oracle: `golden.test.ts` writes each meaning and compares bytes, reads each file and compares meaning; a `bad-` file must be refused. Five hold the draft's mark fields *(counted: `record-mark`, `record-bare-mark`, `ask-write-mark`, `bad-record-mark-slot`, `bad-change-kind-mark`)*; the deriver's M1 makes them again, so C2 skips them and C2m reads M1's. W1 adds files for the frame, `HELLO`, `ASK` (a hint among them), `ANSWER`, `SUB`, `SNAP`, `DELTA` and `END`. `record-wide-numbers`' stream is 2^53 + 1, so a stream is 8 bytes on the client, never a `number`. The guard's second half, the kernel's apply and the client's fold giving the same rows (`fold-all.1`; V5-23 item 3), is M-rows; a field write below an array (NOTES 50) and inherited names, both STATUS open points, stand in its way.

**Questions.** Read for slice 1 by 3.2: 5, 10, 18, 19. Still open: 7, 26 (the client model), 29, 33 (the owner's), 34 (a client holds user resources at depth 1).

## 4. Rules

### 4.1 The marker

One file, `client/src/rule.ts`, P6's: two overload signatures, `rule(id, body)` and `rule(id, body, off)` *(checked: probes/p6/rule.ts:24, :25)*, for three forms (a block, a guard, a value), with `rule-env.ts` reading `RULE_OFF`. P6's header says it moves to `server/` *(checked: probes/p6/rule.ts:18)*; it goes to `client/` instead, since the server already imports the client's session code and the client may import nothing of the server's (BUILD 2.1: a browser loads `client/` alone). One file, one switch state; the scan reads every `.ts` file *(checked: tools/rule-scan.mjs:88)*. `flow` uses `rule!`.

### 4.2 Ids held here

All slice 1 *(checked: the ledger)*. After each id, its off form; "none": a test holds it with no switch (as kernel DESIGN 4.3); "half": another page holds its other half.

**TypeScript.**
- lens.ts: `lens.1` (none: a test counts state and sends over 10^6 steps); `lens.2` (the first verb-named step is the verb); `lens.3` (a probe name reads as a lens).
- write.ts: `write-surface.1` (a number step stays a number); `write-surface.2` (each copy encodes again); `write-surface.3` (nothing checked at issue); `write-surface.10` (none: no store write outside fold.ts); `subscribe.24`, `subscribe.26` (none); `subscribe.25` (resolves at the answer).
- link.ts: `write-surface.13` (a frame per ask); `links.2`, half (none); `links.3`, half (checksum not checked). error.ts: `error-shape.1` (the wire's code passes through).
- session.ts: `client-sessions.1` (any copy's answer taken); `client-sessions.2` (the last life's id kept); `client-sessions.7`, the writer's half (a copy-0 refusal is no hole); `stream-numbers.1` (the last number used again); `stream-numbers.2` (the number less 1, holes ignored); `stream-numbers.3` (a new life names its old last); `stream-numbers.6`, the writer's half (only the refused write goes again); `stream-numbers.9`, the writer's half (the floor is the ask's own number).
- call.ts: `methods.1` (a path call goes to any server); `stream-numbers.14` (the call sent again, no hole). lease.ts: `presence-rows.1` (no renew). route.ts: `route-smart.1` (again to the same guess); `route-smart.2` (final, with the inside code). positions.ts: `positions.2` (`get` carries no floor).
- index.ts: `open.1`, half (a server marker ignored); `open.2`, half (resolve at `HELLO`); `open.6`, half (writes in flight left waiting); `world.1`, half (an unbound name links as live).
- select.ts: `selection.1` (ready at the first picture); `selection.2` (the client's own count); `selection.3` (an applied record applied again); `subscribe.10` (another sub's picture taken); `subscribe.11` (no clear); `subscribe.12` (none); `subscribe.13` (the cursor not set); `subscribe.14` (any record taken); `subscribe.16` (the cursor stays); `subscribe.18` (stays on that server); `subscribe.20` (no cursor); `hold.1`, half (a `SUB` per `connect`).
- fold.ts: `subscribe.15` (a run folded twice); `commit-object.1` (an object per link); `commit-object.2` (`prev` is the new row); `fold-all.1`, half (a field write dropped); `fold-all.4`, half (a throw in the `lane()` call goes up into `deliver`); `connect.3` (one call per frame). data.ts: `whole-hold.1`, half (none).
- connect.ts: `connect.1`, `connect.5`, `link-ends.1` (none; `link-ends.1` is the `WeakRef` wall); `connect.2` (`undefined` before ready); `link-ends.4` (the first call synchronous); `fault.1`, half (the throw goes up into `deliver`). get.ts: `get.1` (the `SUB` kept); `get.2` (always a trip). codec/record.ts: `subscribe.42` (an unknown must-understand code stepped over).

**`flow`**: lib.rs: `subscribe.1`, `subscribe.2` (served anyway); `subscribe.4` (taken before loaded); `subscribe.5` (taken past the applied offset); `subscribe.7` (dropped with no `END`). snap.rs: `subscribe.3` (none). delta.rs: `positions.1` (slots touched from the round before); `subscribe.6` (a group's last subscriber skipped); `subscribe.32` (the records part built per subscriber). queue.rs: `subscribe.31` (no cap).

**Both:** `subscribe.27` (no `END` sent; the sub stays), `subscribe.28` (none), `subscribe.37` (each part applied as it comes; one part whatever its size), `subscribe.41` (time steps all 0).

### 4.3 Ids leaned on, held by other pages

**The kernel's page:** `slot-table.1`, `.2`; `stream-numbers.4` to `.8` (the leader's half of `.6`), the leader's half of `.9`, `.12`, `.13`, `.16`; `client-sessions.7`'s logging; `writer-time.1` to `.3`; `fold-all.1`'s server half; `fold-all.2`, `.3`. **The server page:** `slot-table.3`; `stream-numbers.15`; `client-sessions.5`, `.9`, `.14`; `presence-rows.2`, `.3`; `writer-time.6`; `links.1`, `.5` and the server halves of `links.2`, `.3`; `cluster-version.1`; `route-forward.1` to `.3`; `methods.2`, `.10`; the server halves of `open.1`, `.2`, `.6`, `fault.1`, `hold.1`, `whole-hold.1`, `fold-all.4`, `world.1`; `fold-all.6`; `world.2`, `.5`; `spawn.1`; and `links.4`, `.6`, `.7`, `.8` and `link-pings.1`, member links' and 1b's, whose owner its T4 table names. **The deriver's page:** `srchi-marks.6`, `.9`, `.12`. **`data` 5:** `data-lane.1` to `.3`; `data-store.2`, `.5`.

## 5. Tests

### 5.1 Monitors over 1,000 full-stack seeds

This page owns the slice's monitors F-02, F-04, TEST-13 and `total` (BUILD 3.4), and the client's own, each on every seed, over the harness's record of each client's asks, answers, frames and callbacks and each server listener's calls.

| Monitor | Checks |
|---|---|
| F-02 | an attempt applies at most once; one answered `done` has one record in its group's committed log, at that version; a refused one has none, then or later; a call's writes land once. In `sim` at each apply, and over the histories at the seed's end |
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

The server page's table of configurations holds every page's; this page adds `slow` (a client stops reading) and `lapse` (a client paused past `session.ms`), and runs in BUILD 3.4's three (a leader killed, a partition, a retry that lands twice). The world interleaves the two groups' links (TEST-12).

### 5.2 Histories and the outside checker (TEST-13)

One history per seed, JSON lines `{ process, type, f, key, value, version, stream, slot, number, at }`: `type` is `invoke`, `ok`, `fail` or `info` (`unknown`); `f` is `write` or `cas` (a write with `if: { version }`); `stream`, `slot` and `number` name the attempt; `at` is the world's tick. Each callback adds `{ process, type: 'commit', positions, at }`, `positions` naming each slot its run touched with its epoch and sequence, so the recorder's viewer joins its hops by them.

Porcupine, pinned to a release, checks each partition's history as a register with versions at the end of every seed of the 1,000-seed run. It is a Go program; CI already carries Go for P1 *(checked: BUILD 2.5's T1)*. Its cost is under a second a seed *(a guess)*, measured at C9; if that misses, it runs on a shard in the loop and on all 1,000 nightly. In the loop, a fast check in `sim` orders each partition's answered versions against real time. Slice 1 has no fresh read (`get.3` is slice 4), so reads are held by F-04 and M-mono.

### 5.3 Event tables

Per module, inputs to outputs with no world, each named so a plant can name it: **C-open** (the open's steps, a server marker, an unbound name, the hint, `destroy()` mid-write, renews); **C-write** (the lens, each check at issue, one encode, the handle); **C-answer** (2.4's table row by row, for a write, a call and a caller-supplied stream; a copy-0 refusal; the lapse); **C-link** (one frame per turn, a bad checksum or decode, `HELLO`); **C-select** (pictures, `DELTA`s next, dropped and past a gap, kinds 1 and 2, each `END`, a resume, `get`); **C-fold** (records, versions, `prev`, the commit object, throws); **C-codec** (the goldens, a planted must-understand code); **F-flow** (each input in each state, both modes, at and below the floor, a full queue; frames byte-exact against W1's goldens).

### 5.4 Planted mistakes, fixed now

A plant switches one id off by its 4.2 off form; a catch counts only on a seed green with no plant. Each id is planted in its file's table: lens.ts and write.ts in C-write (`subscribe.25` in C-select); session.ts, call.ts, route.ts and error.ts in C-answer; index.ts and lease.ts in C-open; link.ts in C-link; select.ts, get.ts and positions.ts in C-select; fold.ts, connect.ts and data.ts in C-fold; the codec in C-codec; `flow` in F-flow; an id on both sides, in both. `client-sessions.7`'s halves are planted apart: this page's plant switches only its TypeScript site, the kernel's half on; the kernel's page plants its own (its 4.1 row). With no hole made, the next write names the refused number before it and gets `gap` for ever: M-finish goes red.

**Seeded catches.** F-02: `client-sessions.1`, `.2`, `stream-numbers.1`, `.9`, `.14`. F-04: `selection.2`, `.3`, `subscribe.14`, `.15`, and `flow`'s `subscribe.1`, `.2`, `.4`, `.5`. M-finish: `client-sessions.7`, `stream-numbers.2`, `.3`, `route-smart.1`, `open.6`, `subscribe.18`, `.20`, and `flow`'s `subscribe.7`. M-order: `stream-numbers.6`. M-inside: `route-smart.2`, `error-shape.1`. M-lease: `presence-rows.1`. M-cover: `selection.1`, `subscribe.37`. M-rows: `subscribe.11`, `fold-all.1`. M-ryw: `subscribe.25`. M-mono: `positions.2`. M-time: `subscribe.41`. M-flow: `subscribe.6`. `total`: `commit-object.2`. The server page's world monitor: `world.1`. CL1: `write-surface.13`. CL2: `write-surface.2`. CL3: `subscribe.13`, `.16`, `hold.1`, `commit-object.1`, `connect.3`, `positions.1`. CL4: `subscribe.32`. CL5: `subscribe.31`. CL6: `get.2`. CL7: `methods.1`.

**The count** *(counted from 4.2)*. Ids held here with an off form: 62, of them 50 in TypeScript, 9 in `flow` and 3 in both. Each has a row in a named table that its off form turns red: 62 of 62. 47 also have a seeded catch; 8 of those count only if reached (`subscribe.1`, `.2`, `.4`, `.5`, `.7`, `.18`, `.20`, `.37`; 5.5's reach counts). So T4's 85 % (BUILD 2.5) holds by the tables, 62 of 62 against 53 asked *(arithmetic: 0.85 × 62 = 52.7)*; the sure seeded reading is 39 of 62, 63 % *(arithmetic)*. Twelve of the 62 are halves of ids another page holds too; the server page's T4 table counts each id once.

### 5.5 Counted pins and timed pins

Counted (BUILD 2.3), on every seed: **CL1** frames per link per turn, 1. **CL2** encodes of a write's change over all its copies, 1. **CL3** `lane()` calls and commit objects per run, 1; `SUB`s per group in a run with no fault, 1, and for a second `connect`, 0. **CL4** `flow`'s records part per batch, 1 whatever the subscribers. **CL5** a link's queue never past its cap. **CL6** trips for a `get` on a held row, 0. **CL7** trips per call in a still world, 1.

**Reach counts**, per configuration, each above 0 or the configuration is retuned: one for each id 5.4 counts only if reached, and an `END backpressure`.

Timed: a version's text read at epoch 0 and at a raised epoch, in TypeScript, against E-62's 50 ns bar, which closes question 7 *(checked: spec/slices.json)*. PERF-11, 3 million deliveries a native core-second *(checked: REQUIREMENTS)*, is 1b's pin; in 1a `flow`'s bench is a relative reading with no bar.

### 5.6 Gates on every change

The kernel's page's twelve (its 5.4), the server page's, and four more:

18. `node --test --experimental-strip-types client/test` ends with no failure; section 1's walls are in it, beside spec/RECORDER.md's clock lint.
19. The codec guard's first half (3.3), over every golden file.
20. Touched TypeScript rules bite: for each id whose `rule(…)` a diff adds or moves, its event table or the seeds with `RULE_OFF=<id>` go red (the kernel's gate 10's twin).
21. `flow` rides the kernel's gates 1, 2, 4, 7 and 10; since the kernel depends on it, `tools/kernel-switch.mjs` sees it in the kernel's graph, where its `switch` must be off (kernel DESIGN 1.3).

## 6. Order of work

Small commits, each green on 5.6. Sizes are lines with tests, each a guess.

| # | Commit | Waits for | Turns green | Size |
|---|---|---|---|---|
| S0.1 | SHAPES: 3.2's edits | | `ledger-gate` | text |
| S0.2 | STATUS: 7.4's lines; the kernel's page: `flow` as its one new dependency | | `ledger-gate` | text |
| C1 | `client/`: package, `rule.ts` (from P6), `world.ts`, `fault.ts`, walls | starts now | gate 18 | 300 |
| C2 | codec: numbers to batch (SHAPES 1 to 5), the five mark files skipped | C1 | gate 19, 103 files | 1,100 |
| W1 | `wire`: frame, `HELLO`, `PING`, `ASK` with the hint, `ANSWER`, `SUB`, `SNAP`, `DELTA`, `END`, CRC combine, goldens | S0.1; beside the deriver's M1, which shares the golden files | `wire`'s goldens, fuzz | 1,200 |
| C2m | codec: bit 6, a bare mark's slot and ask, depth-2 keys | the deriver's M1 | gate 19 on M1's files | 150 |
| C3 | codec: frames and messages | W1 | gate 19 on W1's files | 600 |
| C4 | lens, writes, sessions and caller-supplied streams, routing, the call, errors, the open, on a scripted server | C2, C3 | C-open, C-write, C-answer, C-link; CL1, CL2 | 1,500 |
| F1 | `flow`: both modes, the ring, the queue, the link step, its `rule!` sites | W1 | F-flow; CL4, CL5 | 1,500 |
| C5 | selections, fold, commit objects, `connect`, `get` | C3; `data` 5's pre-release (`lane()` with versions, the version column) | C-select, C-fold; CL3, CL6 | 1,300 |
| C6 | client and `flow` in the full-stack world; harness, histories, monitors | the server page's S4 (the world) and S3f (Node with `flow`); the kernel's stage B | writes-only seeds; F-02, F-04, `total` | 800 |
| C7 | the lease and the lapse | the server page's S5b (the leader's half of sessions); the client model's lapse | `lapse`; M-lease | 300 |
| C8 | the call through the stack | the kernel's stage D (D4 after card 0009); the server page's S7 | call seeds; CL7 | 300 |
| C9 | 5.4's plants; Porcupine on every seed; the 1,000-seed reading | C6 to C8; the client model | 5.4 caught; reach counts | 500 |

F1 is what the deriver's read needs from this page (its R4). **The client model** (spec/slices.json: a stall check, a lapse not yet committed, two resources on one link) runs outside this page. Two resources on one link must pass before C6 merges; if not, a link per resource, and only C3, C4's open and F1 change. The lapse must pass before C7; if not, the server page's step changes, not the client.

## 7. Risks, open points and owner points

### 7.1 Risks

- Most monitors wait on the full-stack world; until C6 the client meets a scripted server only.
- A TypeScript codec on the hot path: PERF-09's client half is advisory in slice 1 *(checked: BUILD 3.4)*.
- The two applies may part below arrays and on inherited names; the codec guard will show it.
- If the CRC combine costs more than a pass at small batches, a `DELTA` body checksum is a byte edit before SHAPES is fixed.

### 7.2 Open points (the builder's, a line each in STATUS)

1. `flow`'s two caps: set by C6's `slow`, read again at PERF-11.
2. The CRC combine against a pass, at PERF-11's first run.
3. Whether writes wait for the lease's commit: the `#sessions` majority model (BUILD 5 item 12).
4. A number step in a key the client reads: no TypeScript writer makes one; the client ends the selection with a named fault until question 34 settles.
5. Porcupine's cost a seed, measured at C9.

### 7.3 Owner points

1. **A call past its deadline answers `unknown` in slice 1**, as the model does; `error-shape.3` (slice 4) says `timeout`. (A) `unknown` now, `timeout` from slice 4: a code users see changes then. (B) `timeout` now, outcome `unknown`, `cause` naming the inner code: `error-shape.3` comes forward, a rule moved between slices.
2. **An attempt's text** (question 29), which users read in a `FeroError`. Its draft: "Session in hex, a dash, the call id" *(checked: SHAPES 12)*. Slice 1 has no call id for a write, so this page writes the session in hex, the slot and the number, dash-joined: one attempt named with no new id. (A) That. (B) A call id per attempt, as the draft reads: one more id to make and carry, about 8 bytes an attempt *(a guess)*.
3. **`connect` on a partition waits for slice 4.** `connect.1` (slice 1) speaks of "the lens's partition", but BUILD 3.4's L3 row builds a whole resource only and SHAPES 11.8 puts selector kind 2, a partition's link, in slice 4. Edit 1 brings kind 3 forward only as `get`'s one-time read, whose rules are slice 1: no link, so no rule moves. (A) Root only in slice 1; below it, `bad-path`. (B) Kind 2 now: about 400 lines *(a guess)*, and `selection.4`, `.5`'s behaviour early, rules moved between slices.

The version's split, inherited names and 2^53 at issue touch the client too; they are the kernel's page's 7.3 items 1, 11 and 13.

### 7.4 The builder's lines to log in stage 0

`flow` with `rule`, owned by Node; the one marker in `client/`; picks 4, 7, 8, 10, 11, 12, 13, 16 to 23; the twelve names as an interim; number steps made text; user resources at depth 1 on a client; no linger after the last `disconnect`; 3.2's seven edits.

## Sources

As cited inline; the server page, the deriver's page and spec/RECORDER.md as committed on 2026-12-07.

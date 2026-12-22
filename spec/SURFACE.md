# The full API: slice 4 on paper

Shape state: **draft**. Written 2026-12-20, early, before any of slice 2's code: the owner asked for slice 4's page ahead of its turn, on paper only. Its bytes go into [SHAPES.md](SHAPES.md) first, as draft edits, and the code follows this page step by step (section 6). No step writes code before the laptop's reading of PERF-08 and PERF-09's per-process half (BUILD 3.4's kill line), and in the plan's order slice 4's code comes after slices 2 and 3 (section 6, "When code may start").

Slice 4 is "the read surface" in [slices.json](slices.json), and "the full API" on the owner's stage list. Slice 1 runs the narrowest path through every layer: a whole row set or removed under a version guard, a method on a row, a live link on a whole resource or one partition, a deriver that writes once per record. Slice 4 makes the API the tour describes real: every read verb with its options, positions and the log over a link, writes at any path with ops, guards, rooms and expiry, rules that run at the leader, credits that pace a slow reader, methods in full, `f.cluster`, the memory guard, config, the test world's binding, the browser client over a WebSocket, looking back with `past`, `fero.drop`, and the debugger over recordings. Its owner sees the example ladder ported rung by rung, the API tour running as written, and a browser tab live on a row.

## Before you read

**Words used here.** Slice 1's words (a life, Node, the kernel thread, the line, the wake, a take, a hand-in, the tape) are as [SHELL.md](SHELL.md) and [RECORDER.md](RECORDER.md) have them; slice 2's (the home group, the store, a snapshot, a group segment) as [HEAL.md](HEAL.md) has them.
- **The lens**: a handle on one path of a resource, `f.data.users.u1.name`. Every lens reads and writes (V5-15). **A selection** is what a read covers: the whole resource, one partition, one row or one field.
- **The log end**: a row's value with every judged record applied, committed or not. The leader judges at the log end; a reader sees the rows as of the last take (`row-store.3`).
- **An app rule**: a validation, schema or write rule the app declares. It runs in JavaScript, at the leader, on the main thread. **The hold**: while one runs, its row's later asks wait behind it (`app-judging.2`).
- **A credit**: how many bytes a reader lets a server send it before it says "more" (`subscribe.33`). **A grant**: how many writes a server lets a client keep outstanding (`admission-credits.3`).
- **A position**: a version (inside one partition) or a cursor (across a selection), as text (SHAPES 3).
- **The debugger's recordings half**: a tool that opens a run's folders, lists every write, steps through it and replays it (OPS-04, V5-65 question 1).

**How claims are marked**, as on the other pages: *(checked: where)*; *(reasoned)*; *(measured)*, which on the cloud box is provisional (V5-41); *(a guess)*.

**What is whose.** Every pick here is the builder's under V5-40, logged in STATUS.md's "Decided by the builder", unless it says "the owner's". Section 7.3 lists the owner points this page finds; each goes to the owner at the step that needs it, not before, except item 1, which is asked now.

**Read with it:** API.md and API-TOUR.md (on the `design` branch), sections 3, 6, 8 and 9 of the first and 2 of the second; BUILD 3.5's slice 4 row; LENS, CONNECT and PATHS for the reasons; [client/DESIGN.md](../client/DESIGN.md) 2.3 to 2.12; [server/DESIGN.md](../server/DESIGN.md) 2.8 and 2.9; [crates/kernel/DESIGN.md](../crates/kernel/DESIGN.md) 2.5 and 7.3; [ROWSTORE.md](ROWSTORE.md) part 1; [RECORDER.md](RECORDER.md) 2.7 to 2.10; [SKETCHES.md](SKETCHES.md); NOTES 40, 49 and 54.

## 0. The picks, one line each

1. **The kernel judges every built-in check at the log end, by SR2b's walk.** Guards on a value, ops, `touch`, the shape rule and room writes read a row's log-end value in Rust, with no JavaScript: the applied row, then the records on it in the batches sealed and not yet applied (read through the door, as `shape-rule.2` reads them since SR2b, the kernel page 2.5) and in the judge's open batch. ROWSTORE part 1's overlay of every judged write is the other way; A2's frame times both, by a reading written before the run, and takes the overlay only if the walk misses (2.1).
2. **Only a write with an app rule goes up, and it holds its row.** A method holds nothing (V5-43 item 3), but a step that has clashed three times (V5-69; 2.17). The hold is built only after the lockstep model catches its six planted mistakes (5.2).
3. **Ops are computed by the leader and logged as results** (`judged-writes.2`): a record holds the value an op made, never the op, so a follower and a client apply plain values and the two applies stay one law (`fold-all.1`).
4. **Expiry is a record** (`writer-time.5`): the leader writes a remove when writer time passes a row's ttl, so every copy removes the row at one position, and no copy reads a clock.
5. **Credits live in `flow` and in the client**, one `CREDIT` message (SHAPES 7.6), counted in bytes, a link's count kept by its link thread under a kernel thread a group (2.3, V5-67); slice 1's `END backpressure` stays only for a reader that grants nothing.
6. **The log over a link is selector 4 in mode 2** (SHAPES 11.8), served from `flow`'s ring and, below its floor, from the group's log, as a local reader already is (V5-49 item 4).
7. **A handler's reads go through one seam**: the server backing's line calls (SHAPES 10.1 call 6), never a cache kept across takes, so every read is on the tape and a replay serves a new read from the rows it has replayed to that step (the change-flow sketch, finding 5).
8. **`ctx.now()` and `ctx.id()` come from the recorded input, live as in the world**: the time of the last tick Node stepped before the take the run resumes from, and an id from the life's seed and the call's link and ask number (`world.5`'s live half, NOTES 40). A live `ctx.now()` may then lag the wall clock by a tick, 5 ms: what users see, so the owner's (7.3 item 8).
9. **A run's own stream id is drawn from the call it serves**, the life's seed and the call's link and ask number, so a replay knows which recorded stream a call opened without a guess and without a new byte. The change-flow sketch (finding 3) asked the recorder to record the opener; drawing it gives the same knowledge with no byte, so this page does that in its place.
10. **A nested call's refusal keeps its callee's reason** (`methods.10` read to its end): a run that ends by an uncaught `FeroError` hands down that error's code and reason, not its message.
11. **The WebSocket listener lives in `io`**, beside the member port, client links only, one frame a binary message (`ws-listener.1` to `.3`), with an upgrade parser of our own and no new outside crate.
12. **`fero.drop` runs as an alter does** (2.13): an entry in the home log, one in each group's, a store delete by the home group's leader, then a last home entry; three records, at slice 4's cap, using codes that exist (V5-64).
13. **The debugger is the viewer and the replay, shipped**: the WASM build replays a real dir's lives with no cargo, so the package carries it, and slice 7's command line later only names it (2.14).
14. **The test world names a handler that reads the process clock or a random source**; it does not refuse it (2.10). How it catches them changes what users' own test code reads, so the way is the owner's (7.3 item 4); this page drafts the lean.
15. **No rule is added past V5-64's three and V5-69's nine.** Slice 4 holds 160 of its cap of 160 (section 4). Every ask the sketches sent here is met by a tool, a pick or an existing record; a further rule is a card.
16. **A method called on a row or a partition is a step: it acts as if it ran alone there** (the owner's, V5-69; 2.17). What it read is checked at the log end, its writes and its answer land as one entry or not at all, and it runs again on a clash. A method on the root stays the ordinary handler slice 1 built.

## 1. Where it sits

### 1.1 What slice 4 adds, by mechanism

160 records: L0 3, L1 2, L2 34, L3 23, L4 74, L5 8, D 16 *(counted: ledger.json, slice 4)*. Where each runs follows the test in [README.md](README.md), "Which side runs a rule".

| Mechanism | Records | Runs in | Section | Step |
|---|---|---|---|---|
| The judge in full | `field-guards.1`, `field-records.1`, `.2`, `judged-writes.2`, `.3`, `.5`, `shape-rule.1`, `writer-judging.6`, `.8`, `room-write.1`, `.2`, `writer-time.4`, `.5`, `fence-tokens.1`, `.2`, `presence-rows.4` to `.6`, `stream-rows.1`, `.2` | the kernel (Rust); `stream-rows` in TypeScript, as README's list has it (7.2 item 10) | 2.1 | A2, A3 |
| App rules and the hold | `app-judging.1` to `.4`, `leader-code.1`, `.2`, `fold-version.2` | the kernel's hold; the rules in the server's TypeScript | 2.2 | AM, A4 |
| Credits and pacing | `subscribe.17`, `.19`, `.33`, `.34`, `admission-credits.1` to `.4`, `write-surface.12`, `srchi-marks.13` | `flow` (Rust); the client | 2.3 | A5 |
| The log over a link | `log-reader.1` to `.8`, `positions.4` to `.7`, `position-args.2`, `changes.1`, `.2`, `commit-object.3`, `.4` | `flow` and Node; the client | 2.4 | A6 |
| Reads | `get.3` to `.5`, `raft-readindex.4`, `lens.4` to `.6`, `state-rule.1`, `.2`, `connect.4`, `.6` to `.10`, `link-ends.2`, `.3`, `.5` to `.7`, `share.1` to `.3`, `line.1`, `.2`, `open.3` to `.5`, `selection.6`, `subscribe.35` | the client; the server's TypeScript; Node for `fresh` | 2.5 | AV, A7 |
| Writes at any path | `write-surface.4` to `.9`, `.14`, `.15`, `srchi-marks.15` | the client | 2.6 | A8 |
| Methods in full | `methods.3` to `.8`, `.11`, `.13`, `call-path.1`, `error-shape.2`, `data-views.1` | the server's TypeScript; the client | 2.7 | A9 |
| A method acts alone | `method-steps.1` to `.9` | the kernel (Rust) for `.2` to `.5` and `.8`; the server's TypeScript for `.1`, `.6`, `.7` and `.9` | 2.17 | AN, A9 |
| `f.cluster` and the memory guard | `cluster.1` to `.4`, `memory-guard.1` to `.7` | the client and the server's TypeScript; Node's health | 2.8 | A10 |
| Config | `config-cascade.1` to `.3` | TypeScript | 2.9 | A1 |
| The test world | `world.3`, `world.4`, `types.1` | the world; the type gate | 2.10 | A11 |
| The browser | `ws-listener.1` to `.3`, `browser.1` | `io` (Rust); the client | 2.11 | A12 |
| Looking back | `past-reader.1` to `.5`, `derive-rows.1` to `.3` | the client and the deriver | 2.12 | A13 |
| `fero.drop` | `resource-drop.1` to `.3` | the kernel and `io`; the client | 2.13 | A14 |
| `data` 5's part | `data-lens.1`, `.2`, `data-paths.1`, `data-sink.1` to `.4`, `data-store.6`, `.7`, `.9`, `data-views.1`, `data-fixes.1` to `.3`, `data-contract.1`, `.2` | `data`, on its own branch | 2.15 | AD |

`data-views.1` is `data`'s and the handler's both: `data` ends the view, the run ends with its call. The debugger (2.14) adds no record (V5-65).

### 1.2 Crates and files

No new crate. In Rust: the kernel's judge (`judge.rs` and its walk, `shape.rs`), its ops and value guards in `wire` (`wire::value` already has `equals`), `flow`'s `CREDIT` and selector 4, `io`'s WebSocket listener (`ws.rs`, beside `links.rs`), and one WASM export for a real dir's replay (2.14). In TypeScript: the client's `credit.ts`, `log.ts` (the log reader), `past.ts`, `cluster.ts` and `config.ts`, and the server's rules (`server/rules.ts`) and memory guard (`server/memory.ts`); the debugger in a new folder `debug/`, which the pack takes (spec/SHELL.md 2.13). `world/` stays unshipped: the viewer's reading parts that the debugger needs move from `world/` into `debug/`, and `world/` imports them from there. The walls (`tools/walls.mjs`) gain one: `debug/` imports nothing from `world/`, and nothing of `debug/` is in a browser's cone (wall 6).

### 1.3 What slice 4 needs from slices 2 and 3

In the plan's order slice 4 starts after slice 3 ends. But most of it reads only slice 1's code *(reasoned, from each step's needs in section 6)*:

| Needs only slice 1 | Needs slice 2 | Needs slice 3 |
|---|---|---|
| the judge in full; credits; the log over a link (but a start by time, whose search wants group segments); reads (but `open.5`); writes; methods; config; the test world; the WebSocket listener and the browser; the debugger | app rules and the hold (the fold version's entry in every group's log, `fold-version.1`, and the watchdog's wait that sets the hold's clock); `open.5`'s stored key (the settings record); `past` (a kept snapshot, `past-reader.1`); `fero.drop` (the home log, the alter's way and the store); the memory guard's last step (the write gate, `meta-catalog.4`); `log-reader.4`'s search over segments | `subscribe.35`'s slot epochs; positions across a moved slot |

So about three quarters of slice 4's steps could run beside slice 2, once the laptop's reading is green *(a guess, by step size)*. BUILD 3.7 also says a slice does not start until its `data` items are released: A7 and A13 wait on AD, but A1 to A6 would start before it. *Answered 2026-12-20 (V5-66, 7.3 item 1): yes to both.*

### 1.4 What slice 4 leaves out, by name

Served views, pages and `lookup` (slice 5); `once` names and the libraries (slice 6); the door, TLS, tokens, `admin-only` and the command line but for `fero debug` (slice 7); the live half of the debugger (slice 7); `scan()`, partials and the merger (slice 8); `fero.erase` and the store's bytes freed by a drop (the hosted stage, V5-64). A browser on another machine is refused until the door: with no TLS, the listener binds loopback (`links.6`).

### 1.5 The host's checklist ([HOSTED.md](HOSTED.md))

Checked 2026-12-20, need by need. Slice 4 makes no need harder:
- **2, file, scale and size from the file**: `config-cascade.1` reads the project's file; nothing here ties a size to code.
- **4, a caught-up signal**: lag per group as numbers in `f.cluster.value` (OPS-08, 2.8) is the signal's reading for a host.
- **9, a client leaves a server whose writes are shut**: not placed. `f.cluster.value` is where `cluster.writable` would sit; slice 4 leaves room for it and adds no field users see without a card.
- **13, refuse writes with a reason while reads go on**: the memory guard ends holds first and only then refuses writes `read-only` (`memory-guard.4`).
- **The hosting sketch's finding 11**: a link's identity is its `HELLO`'s project and cluster, never the address dialled. The WebSocket upgrade keeps it so: the `Host` header and the path are read only to refuse a malformed upgrade, never to pick a project (2.11).
- **The hosting sketch's finding 5**: a client started while no server is up exits at once, its open never settled, since every timer the client keeps is unref'd. The sketch asked that the process stay alive while an open or an ask waits. Slice 4's client keeps one timer that holds the process while anything waits (an open, a write, a call, a `get`), keeps dialing, and resolves an open after `connect.wait`, saying who is missing (`open.4`, 2.5). *Since 2026-12-20 slice 1 fixes it* (spec/SHELL.md 2.12, "A client started before its servers is built"): the live client holds its process while an open, a write, a call or a `get` waits, with no timer, and dials a seed every 200 ms; slice 4 builds on that hold, adding `open.4`'s end after `connect.wait`. One point stays the owner's (SHELL 7.2, "Found by the hosting sketch"): whether an app that only listens, with a `connect()` and nothing waiting, holds its process through a dropped link. `connect` is built at A7, on that answer.

## 2. How it works

### 2.1 The judge in full

Slice 1's judge reads a row's log-end version for the version guard, and since SR2b (V5-59) a field write's path on the row's log-end value, for `shape-rule.2`: the applied row, then the records on it in the batches sealed and not yet applied, which Node holds in its Raft log and lends the judge through the door (`Group::step_held`; the kernel page 2.5, option B, which turned down a second copy of each change). Slice 4's checks read values the same way.

- **The log-end value** (pick 1): the walk widens from a path to a whole row's value, for every check below. ROWSTORE part 1 planned the other way for slice 4, every judged write entered in a pending overlay of its row, at one insert and one removal a write *(reasoned)*. A2's frame, written before its run, times both on PK1's frames and on a row written many times inside one commit, against PERF-09's per-writer 2 million a second; the walk stays unless it misses where the overlay holds. ROWSTORE part 1 and the kernel page 2.5 are edited to the result (7.4).
- **Guards on a field** (`field-guards.1`): `equals`, `absent` and `present` compare the field's log-end value, deeply, with `wire::value::equals`; a `version` guard is always the row's. A failed guard answers `conflict` with the version the leader holds (SHAPES 7.5 field 8, a position); a client that wants the value reads it again. What `equals` may cost is the kernel page's open point from B3's review (7.2 there): a bar no rule derives, with a bound on deep rows owed, so the owner's (7.3 item 9).
- **Ops** (`judged-writes.2`, `.3`): `add`, `max`, `min` and the bounded forms are computed on the log-end value; the record logs the result as a plain set, and the answer carries it (a done answer's result, section 3 item 1). A missing row or field starts from the op's identity; a field op on a missing row is refused `absent-row`; a bound crossed answers `conflict`. The op's bytes are SHAPES question 20 (section 3).
- **`touch`** (`judged-writes.5`) logs a record that resets the row's ttl or lease and keeps its value; on a missing row, `absent-row`.
- **A merge** (`field-records.1`) on an existing row logs one field record a merged key; on a missing row, the whole row. A ttl or a session tie on a field write is refused `field-ttl` (`field-records.2`).
- **The shape rule's first half** (`shape-rule.1`): before its other checks the judge walks a field write's path in the log-end row and refuses a missing parent `absent-path`. Slice 1 built `shape-rule.2` (V5-59) on the same walk (`shape.rs`); `.1` adds one refusal to it.
- **A batch to one partition is one entry, or none** (`writer-judging.6`), and each value the leader computed, an op's result or a room's rows, is checked for encoding and size before it is appended (`writer-judging.8`): a record at most 1 MiB and a row at most 64 MiB (V5-59's units), else `too-large`.
- **A room write** (`room-write.1`, `.2`) is expanded by the leader from the rows it holds at the log end: a set for each row given, a remove for each held and not given, all in one entry; past one Raft batch, `room-too-large`. The size rule is "one batch", 1 MiB (SHAPES question 27); its user words are the owner's, at A3 (7.3 item 3).
- **Expiry** (`writer-time.4`, `.5`): the leader keeps each row's end time from its record's expiry field (5.2 field 12) in a small table ordered by time, and when writer time passes an end, it seals a remove of that row (record kind 3, an expiry, SHAPES 11.3; its fields drawn at A0, section 3) in its own stream (the slot leader's, as `stream-numbers.12`'s handler writes are). A new leader builds the table from the rows at gain. No copy reads a clock: writer time is the leader's, stamped on every batch.
- **Fences** (`fence-tokens.1`, `.2`): a write under a lock token below the highest the group has seen for that lock is refused `fenced`; the highest is raised by each write taken under the lock and kept after the lock row is gone, in the group's judging tables (and so in its snapshot, slice 2).
- **Rows tied to a session** (`presence-rows.4` to `.6`): a `while: 'session'` row carries its session in its stream (more-flags bit 1, no field); the leader takes it only once the session's record has committed and refuses one tied to a session it does not know. When a lapse commits in `#sessions`, which Node already feeds to every group of every other resource (V5-54, `sessions.rs`), each group whose leader is here removes that session's rows by entries in its own log; an entry's `reason` on a remove fero made (API 3.10) is `session`, and how it rides is drawn at A0 (section 3).
- **`rows: false`** (`stream-rows.1`, `.2`): a resource that keeps no rows logs and sends its records and folds none; an op, a claim or a guard on it is refused `no-rows`, and a `get`, `connect` or `past` on its lens by the client. README's list puts `stream-rows` in JavaScript, since it reads what the app declares; the kernel needs only to be told at open to keep no rows. Whether the refusal of an op is the judge's, which would move it to Rust's list, is 7.2 item 10.

### 2.2 App rules and the hold

A write to a resource that declares `validation`, `schema` or `rules.write` cannot be judged in Rust alone (V5-42's test). The kernel sends it up only once every write ahead of it on its row has committed, with the row's bytes and version (`app-judging.1`; SHAPES 10.3 kind 2's second form); while it is up, later asks for that row wait behind it, in order (`.2`); the rules read the row from those bytes, not through `data` (`leader-code.2`); the write comes back down judged against the version its row came up at as well as its own guard (`.3`); the hold ends when it comes back or when its clock runs out (`.4`), a time tied to the watchdog's wait (slice 2, HEAL 2.8). A rule that throws or runs too long refuses the write `rule-threw` or `rule-timeout` and appends nothing (`leader-code.1`).

**Before any hold is coded**, the leader's lockstep model (models/leader-path) gains the hold, with the commit lagging, and must catch each of the planted mistakes slices.json names: a held row's write let through; a write let in after its hold's clock ran out; a hold kept across a lost leadership; a resend that comes while its rule runs judged a second time; a write from app code left waiting behind another hold; and an op or `equals` judged on a row's value as applied, not at the log end (step AM). The three conditions of NOTES 49 are the model's properties: a write from app code is judged at once and never waits behind an app rule's hold (a step's hold is another matter, 2.17); a held ask's stream number is taken when the kernel takes it; every hold drops at a loss of leadership.

`fold-version.2`: the fold version is `data`'s build digest (`data-contract.1`), not the schedule version; it rides the entry `fold-version.1` puts in every group's log (SHAPES 8), which slice 2 builds.

### 2.3 Credits and pacing

- **On a link** (`subscribe.33`, `.17`, `.19`, `.34`): the subscriber grants each link credit in bytes with `CREDIT`, which SHAPES drafts per subscription and the rule grants per link, so A0 draws it per link, with sub number 0 (section 3); `flow` sends only within the grant, and a grant always admits one record. The subscriber frees a record's credit once it has applied it, and gives back the credit it held at a server when it retries elsewhere. A state link past its credit skips to the newest state, one change a row; a log reader past it pauses and goes on from its cursor. Slice 1's queue cap stays as the bound for a reader that grants nothing, which still ends `backpressure`.
- **For writes** (`admission-credits.1` to `.4`): the server hands each client its grant in answers and shrinks it under load; the client keeps at most its grant outstanding and the rest waiting; a waiting write past its deadline fails and is never sent; past 512 waiting writes or 64 MiB, a plain write is refused `backpressure` with `retryAfter` (`write-surface.12`; an assignment throws it there and then). A marked write never gets it: it waits, and pauses the `changes()` reader its record came from (`srchi-marks.13`).
- **The pick of the grant**: the server's grant starts at the link's ask cap (slice 1's queue dial) and halves while its ask inbox is paused past its cap (SHELL 2.6's pause), doubling back each calm second *(a guess, fixed at A5's frame before its run)*.
- **With a kernel thread a group** (V5-67; SHELL 2.15, whose open points sent this here). Each thread has its own `flow` and its own ask inbox, and a link's subscriptions can sit on several threads (a whole resource's watch is a `SUB` a group). *A link's credit is counted by its link thread*, which spends it on the frames the threads hand it, in the order they come, and holds the first that does not fit (one record is always admitted). While it holds one, each thread with a subscription on that link has been handed a pause; a `CREDIT` that makes room sends what it held and hands each a go. A paused thread's `flow` treats its subscriptions on that link as past their credit (`subscribe.34`: a state link skips to the newest, a log reader pauses at its cursor). So `subscribe.33`'s count stays one a link, in one place, and the two hand-ins are inputs on each thread's tape (`io`'s own kind 23 forms 13, a link paused, and 14, a link go; SHELL 2.15, reserved in SHAPES 10.4 and built with A5); under `one` they reach the one thread. Weighed: the grant split among the threads (a quiet group sits on credit a busy one needs) and lent on demand (a round trip between threads on the send path). *A write's grant is a group's*: each thread writes in its answers the grant of its own ask inbox, and the client keeps at most that group's grant of writes outstanding to it, so a busy group never slows writes to a quiet one; `admission-credits.4`'s 512 writes and 64 MiB stay a client's. Under `one` there is one group's grant, as now.

### 2.4 The log over a link

A `SUB` in mode 2 with selector 4 reads records from a place (SHAPES 11.8). Node serves it as it serves a local reader: from `flow`'s ring, and below the ring's floor from the group's log (`LogFrom`, `Past`), ending `expired` only where the log was cut (V5-49 item 4).

- **Where it starts** (`log-reader.1` to `.5`, `positions.5`, `position-args.2`): a version starts at the commit that holds it; a cursor starts after it; `-N` counts back N commits that reached the lens, from the call, only on a lens of one partition (else `bad-position`; on the root, refused in typed code); a `Date` starts before the first batch stamped after it, found per group by a search over segments (slice 2's group segments; until then, over the journal's rows for the group). The start is fixed at the call; past what history keeps, `expired` with the earliest cursor kept.
- **What it gives** (`log-reader.6` to `.8`): records at, below or above the lens, never beside it; below a row, the part's value kept and an entry given only when it changed; a count back on a field counts the commits that changed the field.
- **Positions** (`positions.4`, `.6`, `.7`): a frame inside one partition carries the version of that partition's last record in the commit; text is told apart by its length (a cursor carries the resource id); a version in another partition is refused `bad-position`.
- **`changes()`** (`changes.1`, `.2`): opens when called, from `'latest'`; this process's later writes to that selection wait in the client until the open is answered, so the reader sees them. An entry's `value` is the record's whole row, never looked up.
- **The commit object** (`commit-object.3`, `.4`): at depth 2 a commit is cut to a row or field link's own rows; `c.recs()` reads records from the frame's bytes, `c.text()` their JSON, made once and shared (`data-sink.2`).

### 2.5 Reads

All of API 3.9 and 3.10's read verbs on every lens, on a client and in a server's app:
- **A version on every read, first** (step AV). Slice 1 gives a version only on a write's answer (`ack.version`) and on `conflict`. An app-test sketch of four small apps found this the biggest gap: all four built a mirror deriver only to learn a row's version, which doubled their writes and made clients wait for the mirror. Slice 4's records already close it, so AV builds them before the rest of the reads: `get({ version: true })` answers the value and the row's version (`get.3`'s second half), with no trip on a held row, read from `data`'s version column, since a picture's rows carry their versions (SHAPES 7.6, `SNAP` field 7), and on a trip from the answer's rows (call 6 form 1 already gives them); each entry of a commit's diff carries its row's version after the commit (`data-sink.4`); `c.version` gives the commit's id on a link inside one partition (`connect.9`); and a row's `if: { absent: true }` and `if: { present: true }` (`judged-writes.1`'s two other row conditions; `wire::ask::Guard` kinds 3 and 4 exist, marked slice 4) are judged at the leader and taken by the client. A version keeps its partition's log order under plain `<` (SHAPES 3.1, rows 1 and 2; API 3.10): AV pins it with a test over versions from a raised epoch, and says so in the guide; across partitions versions do not compare. `if: { version }` with the version of a row never written means "never written", while `absent` means "not there now": `judged-writes.4` answers a removed key with its version as it stands, and (0, 0) only for a key never written, so the guide points to `absent` (7.2 item 11).
- **`get` options** (`get.3` to `.5`): `{ fresh: true }` goes to the partition's leader and answers after a read index, on Node's fresh point (call 9, S5c, which today only a server's own main thread asks) and `raft-readindex.4` (the leader answers once its fold reached the index); a remote client's form, a flag on its one-time read's `SUB`, is drawn at A0 (section 3); `{ version: true }` answers the version too; `{ when: test }` holds the partition live until the test passes, then reads and lets go, ended by its signal or timeout with `aborted`. A first argument that is not options is `bad-arg`.
- **`at()` and paths** (`lens.4` to `.6`): `at(...keys)` builds a lens with no Proxy, numbers become strings, `__proto__` and other key types are `bad-key`; `String(lens)` is its path; a step into an array by a name is `bad-path` when read.
- **The state rule** (`state-rule.1`, `.2`): one rule for every state form; a link skips a value that is `Object.is` the last.
- **`connect`** (`connect.4`, `.6` to `.10`; `link-ends.2`, `.3`, `.5` to `.7`): the loop form with merged changes; `closed` made only when read; a non-app end rejects with its code; positions made from the frame only when read; a signal before the first picture rejects `aborted`; each end safe twice; `until` only on things that can say they closed; one listener a signal; a dev finalizer line for a lost link with no end; a partition's value guarded after its link ends (`ended`).
- **Sharing** (`share.1` to `.3`): one `SUB`, decode and fold a selection a process; an unsubscribe sent after `linger.ms`; under a hold given as a size, closed selections kept least recently used, never served, resumed from their position.
- **The line** (`line.1`, `.2`): left of `connect()` only plain data; an operator over every row on a process that holds none is `not-held`, whose hint names the two ways.
- **The open** (`open.3` to `.5`): `hold: 'all'` resolves once every group's first picture is folded; with no server within `connect.wait`, the open prints who is missing and resolves, and the client holds the process while anything waits (1.5); a resource key unlike the stored one is `config-differs`.
- **A group down** (`selection.6`): a read over every row waits and health names the group; it never answers from the live groups alone.
- **`subscribe.35`**: a cursor that is not one, or names another resource, incarnation or an older slot epoch, is `bad-cursor`; a newer epoch is `retry`. Its slot-epoch half waits for slice 3.

### 2.6 Writes at any path

API 3.4 to 3.7 on the client, each refused where it is issued when it can be (`write-surface.4` to `.9`, `.14`, `.15`): `too-large`; a room written only by `room.set(rows)` and `room.remove()`, a root write `bad-path` naming the way (`fero.drop` among them); a batch across partitions `cross-partition`; `set(fn)` reads value and version, calls `fn`, writes if unchanged, retries after applying the version the refusal named, gives up `conflict` after 8 tries, and on a field guards by the field; with methods declared, a plain write, a bare mark and a claim are `methods-only`, by the client from its method table and by the server. A marked write takes no once name, and `set(fn)`, a batch and a room take no mark (`srchi-marks.15`).

### 2.7 Methods in full

This is what every method has, but for its reads: the bullet on reads below is a root method's. What a method called on a row or a partition does instead, and has besides, is 2.17.

- **The method table** (`methods.5` to `.8`): a server that opens with `methods` checks each name against fero's words on the lens it would be called on (`bad-name`, naming it); the table rides the open's answer (SHAPES 7.5 field 12, part 4) and its version every answer (field 11); a client refuses an unknown name with no trip (`no-such-method`), fetches the table again on a newer version, and holds a call made before any answer as a pending write.
- **`lens.call(name, arg)`** (`methods.4`) and **the path check** (`call-path.1`): the leader checks a call's path against the place its method declares and refuses `bad-path` before the handler runs.
- **`retry: true`** (`methods.11`, `.13`): sent again when its server is lost, each time a new ask with a new number taken at its first send; without it and without a once name, `unknown`, never sent again. NOTES 49's two rules for a resend under one number are not needed: no copy is ever sent again under its number.
- **`ctx.signal`** (`methods.3`, `data-views.1`): aborts when the call ends, so links and views the handler made end with it.
- **Unhandled failures** (`error-shape.2`): a failed write or call that nothing handles prints one line and never crashes.
- **Reads in a handler** (pick 7): `ctx.data` and `ctx.at` read through the server's backing, each read a line call on the tape (call 6, as NOTES 52 closed it) or a take's notices; the run keeps nothing across takes. So the replay (RECORDER 2.8) serves a read the old code never made from the replayed kernel at that step: it steps the kernel as it walks the call, not from a line view made before. `get({ fresh: true })` in a handler is a fresh point (call 9), on the tape too. *Ask of the change-flow sketch, finding 5.*
- **`ctx.now()` and `ctx.id()` live** (pick 8; `world.5`'s live half, J12; NOTES 40): `ctx.now()` is the time of the last tick Node stepped before the take the run last resumed from, an input the tape holds, so a replay gives the same value *(reasoned; checked at A9's frame against a real tape, 7.2 item 9)*; live, it may lag the wall clock by a tick (7.3 item 8); `ctx.id()` is drawn from the life's seed and the call's link and ask number, as under the world. Their text forms are `fero.id()`'s, the API's. J12's site moves to `client/src/world.ts` (server page 7.2).
- **A run's own stream** (pick 9): the stream id a run's own asks use is drawn from the life's seed and the call's link and ask number, so the replay names the stream a call opened and never guesses it (RECORDER 2.8, "Which recorded asks are the run's"; the change-flow sketch, finding 3). It moves no byte: the id was already the life's draw.
- **A nested call's reason** (pick 10): a run that ends by an uncaught `FeroError` hands down that error's code and reason as its end's text (`threw`, reason the callee's), so a caller two levels up sees why. A regression test fails on today's `server/run.ts`, which takes `e.message` *(the change-flow sketch, finding 7)*. No byte moves: the end already carries text.
- **A time budget a handler** (NOTES 40): a call's deadline is its caller's `timeout` (`error-shape.3`); a handler past it keeps running but its later writes are refused by their own deadlines. No new rule; a budget users set would be a key, the owner's (7.3 item 6).

### 2.8 `f.cluster` and the memory guard

- **`f.cluster`** (`cluster.1` to `.4`; OPS-08): a live link the open holds; `value` a new frozen object at each change, holding `id`, `members`, `groups` (undefined until a server answers), each group's leader, lag of log and fold, writes a second, waiting writes, memory and clients a copy, read from Node's health (SHAPES 10.5) on a server; how a client hears them (a system resource's link, or a field of answers that may be skipped, 11.11) is fixed at A10's frame (7.2 item 8); `links` lists this process's open links; `writes` lists pending and refused writes, and `lookup(attempt)` says how one ended.
- **The memory guard** (`memory-guard.1` to `.7`): a whole-resource hold counts against the `memory` key, as RSS; health warns at 80 %; a hold that will not fit is refused `not-held` when it opens; a live one past the line ends `not-held` and drops its rows; holds end first, one at a time in an order that does not hang on timing, and only then does a server refuse writes `read-only` (with slice 2's write gate); a full collection is forced before a hold ends, through a `gc()` got with no flag, except on a process that leads groups, where health warns when a full collection passes 0.5 s.

### 2.9 Config

`config-cascade.1` to `.3`: one file reads flags, `FERO_` variables and `fero.opt` files, in API 9's order; each key names its layers; a process key unlike this process's is `config`. Slice 1's open already refuses a server's key on a client (`open.1`); the cascade takes its place, and V5-60's object style (`fero.server(opts)`, `fero.connect(project)`) stays the entry.

### 2.10 The test world

- **The shuffle** (`world.3`): deliveries from different partitions come in a seeded order that keeps each partition's own.
- **Binding** (`world.4`, TEST-04): a name bound through config reaches only the stand-in its binding picks (the simulator, a file or the live service; the tape stand-in joins in slice 6, slices.json); an unbound one is `unbound` and makes no network call (`world.1`, slice 1).
- **Handlers that read a clock or a random source** (pick 14; the change-flow sketch, finding 6). The lean, the owner's to pick (7.3 item 4): under a test world the runner puts stand-ins on `Date.now`, `new Date()` with no argument, `performance.now`, `Math.random` and `crypto.getRandomValues` and `randomUUID` for the whole process; fero's own code reads none of them (the clock lint holds it), so each read is the app's or its test's. A read inside a handler's run is counted by method and named, once, in one line and in the debugger's replay; the stand-in gives the world's clock and seeded bytes, so a seed still runs the same. It refuses nothing. Its cost: a user's own test code that reads the clock under a world gets the world's clock too. The other way, with no stand-ins, is the debugger's repeat check alone (2.14), which names a call that differs but not why.
- **TEST-09** (slices.json): methods as simulator steps, each simulated server with its own copy of the handlers, through a copy dying between ask and answer, two copies racing and a retry landing twice; and the planner as a simulated client whose hints come late, twice and out of order (`planner-hints`, slice 2). The world's `methods` configuration already runs handlers as steps (S7); A11 gives each server its own table and adds the four cases.
- **`types.1`**: one file of wrong lines, each a type error whose message names the right call, run by `tools/typecheck.mjs`.

### 2.11 The browser

- **The listener** (`ws-listener.1` to `.3`): `io` takes an HTTP upgrade on the member port, told from a member's `HELLO` by its first bytes (`GET `), within a bound of 8 KiB and 2 s *(a guess, fixed at A12's frame)*, for fero's own protocol name alone; anything else closes. An `Origin` header from a page not on the allowed list is refused: without that, any web page open in the developer's browser could read and write the project through loopback. The lean: allow only pages served from this machine (`localhost`, `127.0.0.1`, `[::1]`, any port) until the door, with a key to name others; the key and its words are the owner's (7.3 item 10). After it, one binary message is one whole frame; any other message closes the link. It is a client link only: a member's frame on it closes it. The upgrade's `Sec-WebSocket-Accept` needs SHA-1 and base 64, written in `io` (about 120 lines with their test vectors *(a guess)*) rather than a new crate on the allow-list. The parser joins the fuzz targets.
- **The client** (`browser.1`): the same code, its cone already free of `node:` modules and top-level `await` (wall 6); in a browser it dials one address from `hosts` with the platform's `WebSocket`, which `client/src/world.ts` names, the only file that may; the clock lint gains that line (7.4). The browser build's size is a recorded pin (no bar id yet).
- **The demo**: a page on the local machine, live on one row. The example serves the page with a small file server of its own, so `io` speaks no HTTP but the upgrade.

### 2.12 Looking back

- **`past(pos)`** (`past-reader.1` to `.5`): opens one log-mode `SUB` of one partition from the nearest kept snapshot at or before the position (slice 2's snapshots; NOTES 40's "a snapshot kept at the start of the history window"), reads its whole window, folds it once with a sorted version list a row, and resolves to a value that keeps no link; a step gives a value that many commits away, sharing the window; a walk yields exactly the commits the log would.
- **A deriver with rows** (`derive-rows.1` to `.3`): folds its share of the source and gives `fn` the row after and before; on a restart opens the source's past at its marks, slot by slot; in development warns, naming the line, when `fn` reads `e.value` on a field record.

### 2.13 `fero.drop` (V5-64)

V5-64 restated SC-13's drop clause for the first build and asked for about three records here, with codes that exist. They are written now (section 4). A drop runs the way an alter does (`meta-catalog.2`, `.5`), so a crash at any point leaves a state the next home leader finishes.

1. **The ask** (`resource-drop.2`): `fero.drop(name)` sends a drop to the resource's home group leader, as an `ASK` of a new kind (section 3). A name that is not stored resolves at once, as a remove that finds nothing does. A system name, one that starts with `#`, is refused `bad-arg`. Until slice 7's door, any process of the project may drop, as any may write (a trusted network, V5-24 item 2); the door adds `admin-only`.
2. **The entries** (`resource-drop.1`): the home leader commits a drop entry in the home log, then writes one into each other group's log, as it does a settings version (`meta-catalog.5`). From its own entry on, a group refuses every new ask `destroyed`, with outcome `refused` (it was not taken), and each copy that applies the entry ends that group: its Raft node stops, its rows leave the row store, its snapshots and group segments are deleted, the resource's id file leaves the dir, and the journal's cut no longer waits for it (`journal.10`), within `settle.ms` (30 s by default) of the commit, which SC-13's restated clause times. A subscription on the group ends with `END` code `end` (section 3), so a client with a live link hears of the drop at once.
3. **The store** (`resource-drop.2`): once every group's entry has committed, the home leader removes the name's id from the store, only while that id is still the stored one (a delete-if-equal, `io`'s, as founding's store calls are, HEAL 2.3), then commits a last home entry, and each home copy that applies it ends the home group as above. The ask is answered `done` only then. A home leader lost on the way is replaced by one that finds the drop entry without the last one and carries on from where the entries stand.
4. **A copy that was down** across the drop never applies its group's entry, and its peers no longer hold the group. So a server checks each resource id it holds against the store at boot, and again for a group that has had no leader for `settle.ms`; an id the store no longer names under that name is a dropped one, and the copy ends its group as in item 2. Until the store's delete, such a copy is a minority of a group whose others have ended, so it takes no write.
5. **What others see** (`resource-drop.3`): a handle of the dropped resource ends when a server tells it so (a refused ask, an `END`): writes and calls in flight answer `destroyed`, with outcome `unknown` where the write may have committed before the group's entry, links reject `closed` with `ended`, and a later read of a value throws `ended`. Each error's hint says the resource was dropped, so an app can tell it from its own `destroy()`. A name opened again gets a new id from the store, so it never shows an old row, and an old cursor, which carries the old id, is refused `bad-cursor` (`subscribe.35`). A deriver whose source or target is dropped stops for good, as at its other stops for good (server/derive/DESIGN.md 2.6), and health names it; a new life would open the name again and, on one box, found it anew. If the build finds this needs a record of its own, that is a card.
6. **What it costs**: one entry in the home log, one in each group's and a last one at home, one store call, and the files' deletes. The store's bytes for a dropped resource come with the tier (V5-64).

Open (7.2 item 6): the one-box store's delete-if-equal (an exclusive create stands in for the store's create, `store-calls.1`; a delete-if-equal on one box needs a lock), closed at A14's frame with the store's table under the power-cut sweep.

### 2.14 The debugger's recordings half (OPS-04, V5-65)

A tool, no rule. It opens a run's folders, simulated (a kept trace) or real (servers' dirs), lists every write by its log position, steps through one, and replays any run or any one call. It is the viewer (`world/view.ts`, TEST-08), the call replay (RECORDER 2.8, R9) and the trace reader (`io`'s example `trace`), put together and shipped.

- **Shipped, with no cargo**: a real dir's lives replay through the WASM build of `sim`, which gains one export, `real_replay`, taking a life's `node-<E>-<k>` files and each kernel thread's tapes, each replayed alone, as `replay_made` does natively, with the line's view run again over the front thread's record (SHELL 2.9 and 2.15 item 4). So the package carries `debug/` and one `.wasm` file, and `fero debug <dir>...` runs from it (the change-flow sketch, finding 10). The command's name is API.md's command line's (L5); slice 7 builds the rest of that command line.
- **Every write by its log position** (sketch 1, ask 5): writes are listed by group and index, and by slot and number, with the user's key and version beside each; a search by key, by version, by attempt id, and by method name.
- **Hops in cause order** (sketch 1, ask 4): hops are ordered by identity and cause, as the viewer does; each time is shown against its own server's clock, never sorted across servers by time alone.
- **Lost hops** (sketch 1, ask 2): a tape cannot tell a hard kill from a clean stop, so a missing hop is never called "lost with the crash". Its line names what was seen: lost with the end of one server life's tape, naming the life (found as the leader of that term), the group it led and the term, and that a hard kill loses a tape's last buffer. The hop is filled from what the other copies saw, and the walk goes on.
- **Pairing a forward with its sender**: by the member id in its link's `HELLO` and the sending thread's index its ask number carries from bit 40 (SHELL 2.15), never by copy number. On the first example every server runs a deriver under one name, so three servers hold copy 0 of the same write; pairing by copy number gave about a thousand false clock notes there (the early tool, `world/debug.ts`).
- **Clocks on one machine**: the early tool saw servers' clocks differ by at most 5 ms (3,651 notes, median 1 to 2 ms). This stays a note beside the times, never a reason to order hops by time.
- **A call tree, not one call** (the change-flow sketch, finding 2): replaying a call replays the calls it made and the calls that made it, each callee's new end fed to its caller, until nothing moves, with a cap on passes that names what did not settle.
- **Repeatable or not** (pick 14): before any comparison, each call is replayed twice on the same code; a call whose two replays differ is named "not repeatable", with the first item that differs and any clock or random read the world counted.
- **What the early tool gives A15**: an early, unshipped debugger in `world/` (its page `spec/DEBUGGER.md`) already lists writes by log position with key and version, searches, orders hops by identity and cause, and marks lost hops. A15 moves its log, steps, lost marks and tests into `debug/` and keeps them; those tests were fixed before their run and made stricter by a review's plants. The early tool reads a real run only through cargo, has no call tree and no "replay twice", and does not replay calls on a real run: A15 builds those. Its log, follow and hop parts stay a library other programs call, as a dashboard sketch already did.
- **Not in this half**: a live attach (slice 7, with the tape's buffer handed on a time bound or a feed of its own, sketch 1's ask 3); trying new code's new writes against a judge (the change-flow sketch, finding 4: forks, the hosted stage; a cheaper "judge one ask without applying it" on the replayed kernel is weighed at A15's frame, 7.2 item 7, and needs no rule if it is a test-only input under `sim`).

### 2.15 `data` 5's part

On `data`'s `data-5` branch, by its own lane, as one pre-release that fero pins (BUILD 3.7): the lens handle (`data-lens.1`, `.2`), path subscriptions found by key (`data-paths.1`), the sink's one commit object and versions in the diff (`data-sink.1` to `.4`), two-level sources keyed by partition and row (`data-store.6`, `.7`) and a store's bytes a row for the memory guard (`.9`), views owned by their handle or call (`data-views.1`), three fixes (`data-fixes.1` to `.3`), the build digest and the schedule version (`data-contract.1`, `.2`). It passes `data`'s own pins before slice 4 closes. Started early, it unblocks A7 and A13; it needs nothing of fero's.

### 2.16 The ladder and the tour

The owner sees v4's example ladder ported rung by rung, each rung with its check ending `ok`, run by one npm script, and the API tour's code running as written (API-TOUR 1 to 2.14, skipping what later slices bring, each skip named). The first example (slice 1) is rung 1. The rungs come over one at a time, copied from `main` only when slice 4 needs each (V5-24 item 5).

### 2.17 A method acts alone (V5-69)

A method called on a row or a partition is a **step** (`method-steps.1`): it reads and writes as if nothing else ran there. A method called on the root is the ordinary handler of slice 1, whose writes each land on their own. A throwaway of both forms on the real core ([SKETCHES.md](SKETCHES.md) 2) is where this section's sizes come from; A9 copies none of its code.

```ts
// Called as f.data.rooms.r12.book({ id, from, to }): r12 is a partition, each booking a row.
async book({ id, from, to }, ctx) {
  const all = await ctx.at.get()
  if (bookings(all).some((b) => b.from < to && from < b.to)) throw new Error('taken')
  ctx.at[id].set({ from, to })
}
```

**One step, from its take to its answer.**
1. *The call* is taken and its number logged as any call's is (`stream-numbers.12` to `.16` do not move), and it comes up to the leader's main thread.
2. *The line* (`method-steps.7`): steps called on one partition, or on any row of it, run one after another, in the order their calls were taken. The line is a list by partition in the server's TypeScript. Without it, one busy room answered about a fifth as many calls a second, at 2.4 runs a call *(measured, provisional)*.
3. *A read* gives the rows at the log end (`method-steps.2`), judged and maybe not committed yet, by pick 1's reader; with them its own writes so far, and those of the steps before it in the same round. Reads asked in one turn share one line call. With committed reads instead, a call on a busy room ran 5.3 times and 4 in 10 gave up *(measured, provisional)*.
4. *Its writes are kept back* (`method-steps.3`). When the handler returns, they go down with its answer as one hand-in, with a check for each thing it read (section 3 item 11). A handler that throws hands down its refusal and its checks, and no write.
5. *The check* (`method-steps.4`): the judge takes the hand-in only if every check holds at the log end. A check names a row and the version it was read at; or a partition and its last change, when the step read the whole, so a new row there is seen; or a row as an earlier step of the round left it. Any read but a row's by its key, a filter among them, counts as a read of the whole. A partition's last change is kept a slot, in a number of its own: the slot's sequence moves when a call is taken, and this must not. So a write to another partition of the same slot is a clash too, a needless one, of 1 slot in 4,096. A refusal is checked too, since it says something about what was read. *After a dropped batch* (`writer-judging.11`) the leader's sequences start again from what is left, so a row can come to an old version with a new value; a step that read before the drop is a clash, whatever its numbers say.
6. *The answer* goes out once the log end it was judged on has committed (`method-steps.5`), also when the step wrote nothing: what it read may not have committed yet.
7. *A clash*: a check fails, nothing of the hand-in is written, and the handler runs again from the start, first in its line (`method-steps.6`). After 8 tries the call is refused `conflict`. A step the judge refuses for its writes (`bad-shape`, `too-large`) ends with that refusal and does not run again.

**Rounds.** With one line call a step, the throwaway's first form was far slower than the ordinary one *(tried once, no row kept)*, so the steps that can run in one turn share a line call, each judged alone and in order. The throwaway's sizes: at most 48 steps and 2 ms to gather, and a step that clashed goes in a smaller round. They are A9's to set again; no rule holds them.

**The hold** (`method-steps.8`). A step that reads a big partition under many other writers can clash every time. From its fourth try it holds its partition's slot: every other write to the slot waits behind it, in order, by the hold A4 builds for app rules (2.2), with its clock and its drop at a loss of leadership. It holds the slot and not the partition because the last change it is checked on is the slot's. Two things differ from an app rule's hold:
- *A write from app code waits too*, and so do an expiry and a remove fero makes. NOTES 49 lets app code's writes pass an app rule's hold, since two held writes that each wait for the other would stall. A step waits for nothing but its own reads and writes, so nothing can wait in a ring through it.
- *A step's end is judged at once*, even on a row an app rule holds. The rule's write then comes back to a row that moved, and is refused `conflict` (`app-judging.3`).

**What a step may not do** (`method-steps.9`), each refused where it is written, the refusal saying which and where that work goes:
- *Reach past what it was called on.* A method over several partitions is a root method that calls steps. All rows of one partition live in one group, so one kernel thread judges a step whole (SHELL 2.15).
- *Wait for anything outside*: a fetch, a timer, another method. A step still running one macrotask after it began, with no read of its own open, is refused. The request itself may have left; only its answer is not waited for. Outside work goes through the outbox, below, or in a root method before the step.
- *Open a link.* `connect()` has no meaning in a step.

Of the 25 handlers [card 0007](cards/0007-methods.md) counted, at least 4 read rows elsewhere and 1 waits for an outside answer. Each becomes a root method with a step under it.

**Outside work: the outbox.** Three steps and no new rule:
1. The step writes what is to be done in the row it changes (`charge: 'due'`), so the intent lands with the change or not at all.
2. A deriver makes a row of an outbox resource from it, by a key of its own.
3. A worker reads the outbox, calls out with that key, and brings the result back with a method call on the row.

An order is then never lost, and is done exactly once only if the outside service checks the key. In 1,000 orders over five crash points none was lost, and some were charged twice only at a service that checks no keys *(measured)*. A helper for the worker is asked of slice 6's libraries; the ladder shows the pattern before that.

**A step and a lost leader.** A hand-in of a term the copy no longer leads in is taken by nobody (`stream-numbers.13`), and its caller hears `unknown`, as for any call. A step has then written all or nothing, so `retry: true` is safe for more methods than before; it still may run one twice.

**A replay** (RECORDER 2.8) reruns each try from its recorded reads. Tries share a call's link and ask number, so the tape's hand-ins tell them apart by their order.

**Settled in A9's frame, before its code** (each the builder's, but where it says):
- (a) *Ops, `set(fn)`, guards and `ctx.batch` in a step.* The throwaway refused them. The lean: an op and `set(fn)` are worked out at once on the row as the step reads it, a guard is judged there too, and `ctx.batch` writes its list, so code moves between the two kinds of method unchanged.
- (b) *What a step's write gives back.* It has no version before the step is judged. The lean: its ack's `version` is `undefined`, and the caller's answer carries the last one.
- (c) *App rules on a step's writes.* The lean: they run on the rows as the step read them, in the same turn, and the step's checks stand in for the write's hold.
- (d) *`ctx.id()` and `ctx.now()` on a second try.* The lean: `ctx.id()` gives the same ids, `ctx.now()` the new try's time.
- (e) *How a running step is told from a waiting one* in the test world, where the main thread's turns are the seed's.
- (f) *A method declared for any place*: a step where it is called on a row or a partition, an ordinary handler on the root. A lens on a field is of its row.
- (g) *The index of a partition's rows* the row store needs so that a read of a partition does not walk the group; its cost is read against PK1's frames.
- (h) *The words of each refusal*: users read them, so the owner sees them before A9 ends.
- (i) *How a step's verdict comes back.* Call 1 returns a count today (SHAPES 10.1), and a hand-in is split among the kernel threads (SHELL 2.15). The lean: an item of a take, by link and ask number: taken, a clash, or too late.
- (j) *The bytes of a read at the log end and of the ask to hold*: forms of call 6 beside its five, on the tape as those are.
- (k) *A step whose writes pass one batch*, 1 MiB. The lean: `too-large`, and no second run.
- (l) *A step still in line when its caller's deadline has passed.* The lean: it runs, as an ordinary handler does once its call is taken.

## 3. Bytes

Draft edits to [SHAPES.md](SHAPES.md), drawn at A0. Each is checked against SHAPES 0's list of open fields. One that fills a field SHAPES marks open ("not drafted", or state O), or adds a field at a message's end by 11.11's growth rules, is the builder's. One that changes a field slice 1 fixed is a card, listed in 7.3 when A0 finds it.

1. **An op** (question 20): 7.5 field 16: a kind byte (add, max, min, the bounded add) and its operand as a value (section 4). The record logs the result (pick 3); the done answer carries it in field 10, which today is a call's alone, so field 10's "with" widens to an op's done answer.
2. **An ask's more flags** (7.5 field 14, whose kind byte's bit 7 is clear in slice 1, "no fields drawn yet (slice 4)"): the expiry time, the session tie and the lock and token, in 5.2 field 3's order (question 21 placed them in the record).
3. **An expiry and a remove fero made**: record kind 3's fields (SHAPES 11.3) and the reason (`ttl`, `max`, `where`, `session`) that an entry shows on a remove fero made (API 3.10).
4. **A room write's `ASK`** (7.5 says a room write takes its fields in its own slice): the room's key and its rows, or `room.remove()`.
5. **`CREDIT`** (7.6): drawn per link, as `subscribe.33` grants it, not per subscription as the draft has it; the grant for writes rides `ANSWER` as a field at its end that may be skipped (11.11).
6. **Mode 2 over a link and selector 4** (7.6 field 4, 11.8): the start as a version, a cursor, a count back or a time; the end place. And a fresh one-time read: a flag on a selector 3 `SUB` that makes the copy wait for a read index first.
7. **The method table** (7.5 field 12 part 4 and field 11): the names, each with its declared place and kind, and the table's version.
8. **A drop**: an ask kind of its own (7.5 field 2: kinds 1 to 5 are taken); a system body code in section 8 for the drop entry and the last home entry; `END` code `end` on each subscription of a dropped group, whose client acts by itself (11.7, 140 to 159), and code 92 `destroyed` on an `ANSWER`. No dir byte: a copy that was down asks the store (2.13 item 4).
9. **A WebSocket frame** (question 28's first half): one frame a binary message; closed for the first build.
10. **The tape**: no new event kind. A read in a root method's handler is call 6, already recorded (NOTES 52), and a step's is a new form of it (2.17 (j)); `ctx.now()` reads the last tick's time before a take, already recorded.
11. **A hand-in taken whole or not at all** (SHAPES 10.2), for a step's end and for a batch to one partition: a flag that says so, then a count of checks, each a kind byte and its fields (a row and its version; a row and the number of the round's step that left it; a partition's slot, its last change before the round, how many of the round's steps changed it and the last of them), then the changes as today. A batch has no check of this kind, so its count is 0. Step A2 draws it with the batch (`writer-judging.6`); A9 adds the checks.

## 4. Rules

Slice 4 holds **160 records against a budget of 153, its cap of 160**, with V5-64's three, `resource-drop.1` (L1), `resource-drop.2` and `.3` (L4), and V5-69's nine, `method-steps.1` to `.9` (six in L2, three in L4; [card 0023](cards/0023-methods-act-alone.md)). L1 holds 228 of its cap of 228, L2 126 of 126 and L4 115 of 115; the whole 875 of 888 *(counted: `node tools/grid.mjs`)*. So any further rule slice 4 finds is a card. None of the sketches' asks needs one: each is a tool (the debugger), a pick inside an existing record (reads through call 6, `ctx.now()` under `world.5`), or a test.

A0 gives this page a table, as SHELL 4 has: each record, its section, its step and where its code lives, and for each record that can be switched off the test that turns red (T4, BUILD 4.3), at 85 % for the slice.

## 5. Tests

### 5.1 The world

New configurations, each written with its monitors and planted mistakes before its step's code, each green on seeds 1 to 200 twice with the same lines:
- `judge`: ops, value guards, `touch`, merges, rooms, batches and expiry on two groups, with a lagging commit and leader kills; the monitors `log-end` (each judged answer equals a plain model's at the log end), `ttl` (no expired row read after its end's position on any copy) and `room` (a room's rows equal the set given).
- `rules`: a resource with a write rule and a schema, slow and throwing rules, hold clocks running out, leader kills mid-hold; the monitors from the hold's model.
- `steps`: methods on rows and partitions that read one row, several and the whole, under other writers, slow commits, clashes, holds and leader kills; the monitor `alone` (the answers and the rows are those of a plain model that runs each taken step whole, one by one, in log order).
- `pace`: slow readers granting little, a reconnect storm (every client's links cut at one tick), credits given back on retry; the monitor `credit` (no link sent past its grant).
- `log`: log readers from versions, cursors, counts back and times, below the ring's floor; the monitor `log-exact` (a reader's records are exactly the log's, `past-reader.5`'s law).
- `drop`: drops under writes and live links, a home leader killed at each point of the drop, a copy down across it, a name opened again; the monitors `no-old-row`, `dropped-freed` (every copy freed within the dial), and `no-done-after` (no ask to the dropped resource answered `done` after the drop resolved).
- `methods` widened for TEST-09: each server its own handler table, a copy dying between ask and answer, two copies racing, a retry landing twice, and a planner whose hints come late, twice and out of order.

### 5.2 Models

- **AM, the hold** (before A4's code): models/leader-path gains the hold, with its six planted mistakes (2.2), each caught, by a reading written before the run.
- **AN, the step** (before A9's code): models/leader-path gains the step, with the commit lagging, and must catch each of ten planted mistakes, by a reading written before the run: the row check skipped; a new row in the partition not seen; a refusal taken without its check; an answer sent before the log end it was judged on has committed; a step kept though an earlier step of its round, whose write it read, was not taken; a step's hold kept across a lost leadership; a hand-in of an earlier term taken; a step taken on a version given again after a dropped batch; an app's write let through a step's hold; and a step's end left waiting behind an app rule's hold.
- **E-61's planted-mistake score** from 84 % to 90 %, in the deriver's checks (slices.json).
- **E-55 and E-56's claims** as checks on real code: each claim's number read again on the built path, as a recorded pin.

### 5.3 Pins

As slices.json lists them, each read by a reading written before its run: PERF-10 on clients and the server's recorded read; PERF-11 again with credits on; PERF-09's 2 million writes a second per writer, with the overlay in; fan-out over WebSocket at least 0.7 times TCP's; the browser client's size; OPS-08 as an API test; OPS-04's recordings half as a check that opens kept `methods` traces and the dirs of a real run of the ladder's rung with a method (the first example has none), and replays every call `same`; BUILD 3.5's "10,000 path lenses at no more than 1.3 times no lens", recorded (no bar id, and slices.json does not list it); SC-13's restated drop clause, timed (`settle.ms` in the check's settings). Absolute bars are judged on the laptop (V5-41, V5-62).

### 5.4 Gates

The twelve gates run as before. Slice 4 adds the new configurations' seeds; `types.1`'s file of wrong lines; the upgrade parser's fuzz target in the fuzz run; `node debug/check.mjs`, which opens kept traces and real dirs and ends `ok debug`; the ladder's one script.

## 6. Order of work

**When code may start.** Pages, bytes on paper and the hold's model may start now. Code waits for the laptop's reading of PERF-08 and PERF-09's per-process half (BUILD 3.4). *Since V5-67 (2026-12-21):* PERF-09 missed there, from one kernel thread doing every group's work, so a kernel thread for each group, with its own tape, is built first as a step of its own and PERF-09 is read again; this page's picks that touch a thread or a tape were checked against the shell page's design of it (SHELL 2.15, 2026-12-21): a call's nested calls, a whole resource's watch, the hold's trip to the main thread and `f.cluster` keep working as written; credits are picked for it in 2.3, and the debugger's tapes of a life in 2.14. Then, by the owner's answer (V5-66, 7.3 item 1), the steps that need only slice 1 (1.3) run beside slice 2, those that touch the kernel least first: AD, AV, A1, A5 and A12, then A2. A step that needs slice 2, slice 3 or one of `data` 5's items still waits for it.

| Step | What | What turns green | Size *(a guess, lines with tests)* | Waits on |
|---|---|---|---|---|
| A0 | SHAPES's draft edits (section 3); section 4's table; the other pages' edits (7.4) | `ledger-gate`; `rule-scan` | pages | |
| AM | The hold in the lockstep model (5.2) | its reading; six plants caught | model | |
| AN | The step in the lockstep model (5.2) | its reading; ten plants caught | model | AM |
| AD | `data` 5's pre-release (2.15) | `data`'s suite and pins; fero's pin moved | `data`'s lane | |
| AV | A version on every read; a row's `absent` and `present` (2.5, first item) | `get({ version: true })` held and on a trip; a diff entry's and `c.version`; the order pin; the two guards' tables | 700 | A0; `data-sink.4` from `data`'s lane for the diff entry's half, which that lane can release before the rest of AD |
| A1 | Config (2.9) | its table | 600 | A0 |
| A2 | The log-end value for every check (both ways timed, pick 1); value guards, ops, `touch`, merges, the shape rule's first half, batches, computed sizes (2.1) | `judge` without rooms or expiry; `log-end`; PERF-09's per-writer reading | 3,000 | A0 |
| A3 | Rooms, expiry, fences, session-bound rows, `rows: false` (2.1) | `judge` whole; `ttl`, `room` | 2,000 | A2 |
| A4 | App rules and the hold (2.2) | `rules`; the hold's plants | 1,800 | A2, AM; slice 2's fold version entry and watchdog wait |
| A5 | Credits and pacing (2.3) | `pace`; `credit`; PERF-11 with credits | 1,800 | A0 |
| A6 | The log over a link, positions, `changes()`, the commit object (2.4) | `log`; `log-exact` | 2,200 | A5 |
| A7 | Reads (2.5), less AV's part | the client's tables; `fresh` at a leader | 2,500 | A6, AD; slice 2's settings record for `open.5` |
| A8 | Writes at any path (2.6) | the client's tables | 1,200 | A2, A3 |
| A9 | Methods in full; reads in a handler; `ctx.now()` and `ctx.id()`; the run's stream; the nested reason (2.7); a method on a row or a partition as a step (2.17) | `methods` for TEST-09; J12 with a site; the nested reason's regression test; `steps` and `alone` | 4,500 | A7; for the step, A2's reader and batch hand-in, A4's hold, AN |
| A10 | `f.cluster` and the memory guard (2.8) | OPS-08's test; the guard's table | 1,500 | A7; slice 2's write gate for `memory-guard.4` |
| A11 | The test world: shuffle, binding, the clock stand-ins, `types.1` (2.10) | TEST-04; the clock's count named; the wrong-lines file | 900 | A9 |
| A12 | The WebSocket listener and the browser (2.11) | the listener's table; the fuzz target; the demo; fan-out over WebSocket | 1,800 | A5 |
| A13 | `past` and derive rows (2.12) | `past`'s law in `log-exact`; the deriver's restart | 1,400 | A6, AD; slice 2's snapshots |
| A14 | `fero.drop` (2.13) | `drop`; SC-13's drop clause | 900 | slice 2's home log and store |
| A15 | The debugger's recordings half (2.14) | `debug/check.mjs`; OPS-04's pin; the early tool's tests kept in `debug/` | 1,800 | A9 (the call tree needs reads and the run's stream) |
| A16 | The ladder and the tour (2.16) | the ladder's script ends `ok`; a browser tab live on a row | 2,000 | A1 to A15 |
| A17 | The slice's end: T4, the map, the simplify review, the pins on the laptop, every earlier pin again | BUILD 3.2's "a slice is done" | pages | all |

About 29,000 lines in all *(a guess; BUILD 3.5 guessed 5 to 9 weeks)*. AV goes first, since it is the app tests' biggest ask and needs only slice 1. A1, A2 and A5 need nothing of each other and can run side by side; so can A12 beside A6 to A9, and A15 beside A10 to A14 once A9 is done.

*Since V5-69 (2026-12-22):* about 31,500 lines, with the step's 2,500 in A9 *(a guess; the throwaway took about 700 with no tests kept)*. A9 can be built in two halves, 2.7 first and 2.17 once A4 is in.

## 7. Risks, open points and owner points

### 7.1 Risks

1. **Reading the log end on every write costs the hot path.** Slice 1 reads values at the log end only for a field write's path. Every value check now reads a row's log-end value (pick 1), by the walk or by the overlay. A2's frame reads PERF-09's per-writer rate with it in, before A3; a miss is investigated, never a bar loosened.
2. **The hold under a real commit.** Plain writes to a held row wait at least a commit (NOTES 49). The `rules` configuration and the model bound it; a hold's clock too short refuses good writes, too long stalls a row.
3. **The budget is full.** 160 of 160 (section 4). A rule A0's table finds missing is a card, with the record it would add and what it would cost.
4. **`data` 5 is on the critical path.** A7 and A13 wait on its pre-release (BUILD 3.7: a slice does not start until its `data` items are released). AD can start before any of slice 4's code.
5. **The browser's link without TLS.** The listener binds loopback until the door (slice 7); a browser on another machine is refused, and the demo says so.

### 7.2 Open points (the builder's; each says when it closes)

The step's own are 2.17's (a) to (l), and close at A9's frame.

1. **The log-end value's way** (pick 1, 2.1): SR2b's walk widened, or ROWSTORE part 1's overlay, timed both ways. Closes at A2's frame.
2. **The grant's first rule** (2.3): start, halve, double. Closes at A5's frame, before `pace` runs.
3. **The hold's clock** (`app-judging.4`): a time tied to the watchdog's wait (slice 2). Closes at A4's frame.
4. **A start by time before group segments** (2.4): a search over the journal's rows for the group. Closes at A6, or moves to A13 if slice 2 is built by then.
5. **The upgrade's bounds** (2.11): 8 KiB and 2 s. Closes at A12's frame.
6. **The one-box store's delete-if-equal** (2.13). Closes at A14's frame, with the store's table under the power-cut sweep.
7. **A replayed kernel that judges one ask without applying it** (2.14), so the debugger can say what a new write would have been answered. Closes at A15's frame: built only as a test-only input under `sim`, or left to the hosted stage's forks.
8. **How a client hears `f.cluster`'s numbers** (2.8). Closes at A10's frame.
9. **Where `ctx.now()`'s time comes from on a real tape** (2.7): the last tick's time before the take, if a real tape's ticks carry it; else the take's own. Closes at A9's frame, before J12's run.
10. **Which side refuses an op on a `rows: false` resource** (2.1): the judge, which moves `stream-rows.1` to README's Rust list, or the client and the server's TypeScript, which keeps README as it is. Closes at A3's frame.
11. **Whether `if: { version }` with a never-written row's version stays a user's way** (2.5): the builder's lean is to keep it legal, since it is how the wire says "never written", and to teach `absent` instead in the guide. Closes at AV's frame.

### 7.3 Owner points

1. **Run parts of slice 4 beside slice 2.** *Answered 2026-12-20 (V5-66): yes, as leaned below, AV joining the first steps.* About three quarters of slice 4 reads only slice 1's code (1.3). Once the laptop's reading is green, those steps could run beside the healing stage. Cost: two streams of work touch the kernel at once (the judge here, Node and the consensus there), so merges are more work; and A1 to A6 would start before `data` 5's pre-release, which BUILD 3.7 says a slice waits for. The total work is the same, sooner. The builder's lean: yes, starting with the steps that touch the kernel least (AD, A1, A5, A12, then A2). The plan's order (2, 3, then 4) is the owner's, so the owner chooses.
2. **`fero.drop`'s words**: a handle of a dropped resource ends with codes that exist, `destroyed` and `ended`, with a hint that names the drop (2.13), as V5-64 asked. They are also the codes of a handle's own `destroy()`, so an app tells the two apart only by the hint. A name of its own, such as `dropped`, would be a new code users read. Told to the owner with this page; before A14.
3. **The room's size rule's words** (2.1): "one batch", 1 MiB, refused `room-too-large`. Before A3.
4. **What a test world does with a handler that reads the clock** (2.10): stand-ins for the whole process that count and name (the lean, which also gives a user's own test code the world's clock), refusing such a read, or no stand-ins and the debugger's repeat check alone. Users' tests meet each. Before A11.
5. **The words of the clock's line and of "not repeatable"** in the debugger (2.10, 2.14). Before A15.
6. **A time budget a handler**, if one is wanted beyond the caller's `timeout` (2.7): a key users set. Before A9, only if A9's runs show a handler outliving its callers matters.
7. **The browser client's size**, once measured: no bar id yet (slices.json). Before A17.
8. **A live `ctx.now()`** (pick 8): the last tick's time before the take, so it may lag the wall clock by a tick and stays the same within a take, against the wall clock at the call, which no replay can give again. Before A9.
9. **What `equals` may cost in the judge** (2.1; the kernel page's open point from B3's review): a bar no rule derives, and a bound on deep rows. Before A2.
10. **Which web pages may open a WebSocket link** (2.11): only pages served from this machine until the door, and the key that names others. Before A12.

### 7.4 Edits to other pages

Made at A0, each with its reason: SHAPES (section 3); SYSTEM's slice line; ROWSTORE part 1 and the kernel page 2.5 (the log-end value's way, at A2's result); `tools/clock-lint.mjs` (`world.ts` names `WebSocket`); README's "Which side runs a rule" if 7.2 item 10 moves `stream-rows.1`; RECORDER 2.8 (the run's stream drawn from the call, reads stepped as the replay walks, a live tape's call); the server page 2.9 and 7.2 (J12's site, the nested reason); the client page 2.11 (each "slice 4" hint in its left-out list goes); `tools/walls.mjs` (the `debug/` wall); STATUS's Next; CLAUDE.md's layout row.

## Sources

BUILD 3.5's slice 4 row, 3.6 and 3.7; API.md sections 3, 6, 8 and 9 and API-TOUR.md sections 1 and 2 (on the `design` branch); this branch's slices.json (slice 4), ledger.json (its 160 records), NOTES 19, 40, 49, 52 and 54, ROWSTORE part 1, RECORDER 2.7 to 2.10, SHELL 2.9 and 2.13, HEAL 2.2, 2.3, 2.8 and 2.14, HOSTED.md, SKETCHES.md, SHAPES 3, 5, 7.5, 7.6, 8, 10 and 11; the decisions V5-42, V5-43, V5-49, V5-59, V5-60, V5-64 and V5-65; and three top-down sketches of 2026-12-20, kept outside this branch with their code: the change-flow sketch (a method changed, every recorded call replayed against old and new code; its findings 2, 3, 5, 6, 7 and 10 are asks of this slice), the hosting sketch (a roll of three servers and a project put to sleep and woken; its findings 5 and 11 touch this slice, and the rest are the healing stage's and the hosted stage's); and the app-test sketch (four small apps built on slice 1 from a written guide; its first ask, a version on every read, is step AV, and its asks of reads in a method, field guards, operators on a client's lens and a browser's live link are A9, A8, A7 and A12).

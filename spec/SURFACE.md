# The full API (slice 4)

This page is the design of slice 4, "the read surface" in [slices.json](slices.json): the step that makes the whole API real. Slice 1 runs one narrow path through every layer: it sets or removes a whole row, calls a method, and keeps a live link on a resource or a partition. Slice 4 adds every other way to read, write and call.

The page says what is true now. The longer text it was cut from, with how each part came to be, is at `git show cb7cfd4d:spec/SURFACE.md`, under the same section numbers.

- **Built**, each with its picks and tests: a row's version on every read, and a row's `absent` and `present` guards (5.5); the leader's read at the log end, a field's guards, ops (5.6); config (5.7); batches (5.8); merges and rooms (5.9); size limits, `set(fn)`, the limit on waiting writes (5.10); `equals` (5.11); `ttl`, `touch` and expiry (5.13); one notice for each changed row in a take (5.15); locks and fences (5.16). 5.12 and 5.14 hold the speed of merges and of a client's streams.
- **Not built yet**: the rest of the judge (2.1), app rules (2.2), credits (2.3), the log over a link (2.4), most read options (2.5), methods in full (2.7) and methods that act alone (2.17), `f.cluster` and the memory guard (2.8), the test world's part (2.10), the browser (2.11), `past` (2.12), `fero.drop` (2.13), the shipped debugger (2.14), the second part of `data`'s work (2.15), the examples (2.16).

Section 6 has the order of the rest, 7.2 the builder's open points and 7.3 the owner's.

## Before you read

**Words used here.** A life, Node (the kernel's top object, not Node.js), the kernel thread, the line, a take, a hand-in and the tape are as [SHELL.md](SHELL.md) and [RECORDER.md](RECORDER.md) have them. The home group, the store, a snapshot and a group segment are as [HEAL.md](HEAL.md) has them.
- **A lens** is a handle on one path of a resource, such as `f.data.users.u1.name`. Every lens reads and writes (V5-15). **The root** is the lens on the whole resource, `f.data`. **A selection** is what a read covers: the whole resource, one partition, one row or one field.
- **Depth.** In a resource of depth 1 each row is its own partition. In one of depth 2 the partitions, also called **rooms**, hold rows.
- **The log end** is a row with every judged record on it, committed or not. The leader judges there. A reader sees the rows as of the last take (`row-store.3`).
- **An op** is a value the leader works out, such as `op.incr(1)`. **A guard** is a write's `if`: the write lands only if it holds.
- **An app rule** is a validation, schema or write rule the app declares. It runs in JavaScript, at the leader, on the main thread. **The hold**: while one runs, later asks for its row wait behind it.
- **Credit** is how many bytes a reader lets a server send before it says "more". **A grant** is how many writes a server lets a client have outstanding.
- **A position** is a version (inside one partition) or a cursor (across a selection), as text (SHAPES 3).
- **A step** is one run of a method that acts alone (2.17). The steps of section 6, such as step A9, are pieces of the work.

**Marks.** *(measured)* is a cloud reading, so provisional (V5-41). *(a guess)* is a size nobody has read yet. Codes such as OPS-08, SC-13 and TEST-04 are requirements, as [slices.json](slices.json) lists them.

**Who decides.** The builder made the picks (V5-40), unless a line says "the owner's".

**Read with it:** API.md and API-TOUR.md, on the `design` branch, for what users were promised; the pages of the [client](../client/DESIGN.md), the [server](../server/DESIGN.md) and the [kernel](../crates/kernel/DESIGN.md) for the code. `server DESIGN 2.9` means section 2.9 of the server's.

## 0. The picks, one line each

Each pick is told where its part is: 1, 3 and 4 in 2.1; 2 in 2.2; 5 in 2.3; 6 in 2.4; 7 to 10 in 2.7; 11 in 2.11; 12 in 2.13; 13 in 2.14; 14 in 2.10; 15 in section 4; 16 in 2.17.

## 1. Where it sits

### 1.1 What slice 4 adds, by mechanism

160 rules of [ledger.json](ledger.json), by the part that holds them. Where each runs follows [README.md](README.md), "Which side runs a rule".

| Part | Rules | Runs in | Section | Built |
|---|---|---|---|---|
| The judge in full | `field-guards.1`, `field-records.1`, `.2`, `judged-writes.2`, `.3`, `.5`, `shape-rule.1`, `writer-judging.6`, `.8`, `room-write.1`, `.2`, `writer-time.4`, `.5`, `fence-tokens.1`, `.2`, `presence-rows.4` to `.6`, `stream-rows.1`, `.2` | the kernel; `stream-rows` in TypeScript (7.2 item 10) | 2.1 | all but `shape-rule.1`, `presence-rows`, `stream-rows` |
| App rules and the hold | `app-judging.1` to `.4`, `leader-code.1`, `.2`, `fold-version.2` | the kernel's hold; the rules in the server's TypeScript | 2.2 | no |
| Credits and pacing | `subscribe.17`, `.19`, `.33`, `.34`, `admission-credits.1` to `.4`, `write-surface.12`, `srchi-marks.13` | `flow` and the link threads; the client | 2.3 | `write-surface.12`, and with it the limit of `admission-credits.4` |
| The log over a link | `log-reader.1` to `.8`, `positions.4` to `.7`, `position-args.2`, `changes.1`, `.2`, `commit-object.3`, `.4` | `flow` and Node; the client | 2.4 | no |
| Reads | `get.3` to `.5`, `raft-readindex.4`, `lens.4` to `.6`, `state-rule.1`, `.2`, `connect.4`, `.6` to `.10`, `link-ends.2`, `.3`, `.5` to `.7`, `share.1` to `.3`, `line.1`, `.2`, `open.3` to `.5`, `selection.6`, `subscribe.35` | the client; the server's TypeScript; Node for `fresh` | 2.5 | the version half of `get.3`; `connect.9`; and, with no marker of their own yet, `get.5`, `connect.6`, `lens.5`, `share.1` and `state-rule.2` |
| Writes at any path | `write-surface.4` to `.9`, `.14`, `.15`, `srchi-marks.15` | the client | 2.6 | all but `.4`'s row half (64 MiB) and the server's half of `.14` and `.15` |
| Methods in full | `methods.3` to `.8`, `.11`, `.13`, `call-path.1`, `error-shape.2`, `data-views.1` | the server's TypeScript; the client | 2.7 | no |
| A method acts alone | `method-steps.1` to `.9` | the kernel for `.2` to `.5` and `.8`; the server's TypeScript for the rest | 2.17 | no |
| `f.cluster`, the memory guard | `cluster.1` to `.4`, `memory-guard.1` to `.7` | the client and the server's TypeScript; Node's health | 2.8 | no |
| Config | `config-cascade.1` to `.3` | the server's TypeScript | 2.9 | yes |
| The test world | `world.3`, `world.4`, `types.1` | the world; the type gate | 2.10 | no |
| The browser | `ws-listener.1` to `.3`, `browser.1` | `io`; the client | 2.11 | no |
| Looking back | `past-reader.1` to `.5`, `derive-rows.1` to `.3` | the client and the deriver | 2.12 | no |
| `fero.drop` | `resource-drop.1` to `.3` | the kernel and `io`; the client | 2.13 | no |
| `data` 5's part | `data-lens.1`, `.2`, `data-paths.1`, `data-sink.1` to `.4`, `data-store.6`, `.7`, `.9`, `data-views.1`, `data-fixes.1` to `.3`, `data-contract.1`, `.2` | `data`, on its own branch | 2.15 | `data-sink`, `data-fixes`, `data-contract.1` |

`data-views.1` has two halves: `data` ends the view, and the handler's run ends with its call. The debugger (2.14) adds no rule (V5-65).

### 1.2 Crates and files

Slice 4 adds no crate. Each 5.x section names the files of what is built. Still to come:
- *Rust:* `CREDIT` and selector 4 in `flow`; the WebSocket listener in `io` (`ws.rs`, beside `links.rs`); the export that replays a real dir in `crates/wasm` (2.14).
- *TypeScript:* the client's `credit.ts`, `log.ts` (the log reader), `past.ts` and `cluster.ts`; the server's `rules.ts` and `memory.ts`.
- *`debug/`*, a new folder that the package takes (SHELL 2.13). `world/` is not shipped, so the parts of its viewer that the debugger needs move into `debug/`, and `world/` imports them from there. The walls (`tools/walls.mjs`) gain one: `debug/` imports nothing from `world/`, and no browser's build has any of it.

### 1.3 What slice 4 needs from slices 2 and 3

About three quarters of slice 4's steps read only slice 1's code *(a guess, by step size)*, so the owner let them be built beside slice 2 (V5-66). A step that needs slice 2, slice 3, or an item of `data` that is not at fero's pin, waits for it. Of what is not built:

| Needs only slice 1 | Needs slice 2 | Needs slice 3 |
|---|---|---|
| the rest of the judge; credits; the log over a link; the reads; methods; the test world; the WebSocket listener and the browser; the debugger | app rules and the hold (the fold version's entry in every group's log, `fold-version.1`, and the watchdog's wait, which sets the hold's clock); a step's hold with them (2.17); `open.5`, and a resource of depth 2 for users (the settings record); `past` (a kept snapshot); `fero.drop` (the home log, the way an alter runs, the store); the memory guard's last step (the write gate, `meta-catalog.4`); a log reader's start by time (group segments) | the slot epochs of `subscribe.35`; a position across a slot that moved |

### 1.4 What slice 4 leaves out, by name

- *Slice 5:* served views, pages and `lookup`.
- *Slice 6:* `once` names and the libraries. Until then `once` on a write or a call is refused `bad-arg` where it is issued. It must not be dropped unread: a call named `once` would then run twice.
- *Slice 7:* the door, TLS, tokens, `admin-only`, the live half of the debugger, and the command line but for `fero debug`. Until the door a browser on another machine is refused: with no TLS the listener binds loopback only (`links.6`).
- *Slice 8:* `scan()`, partials and the merger.
- *The hosted stage:* `fero.erase`, and the store's bytes freed by a drop (V5-64).

### 1.5 The host's checklist ([HOSTED.md](HOSTED.md))

Slice 4 makes no need of the hosted stage harder:
- *2, file, scale and size from the file:* `config-cascade.1` reads the project's file, and nothing ties a size to code.
- *4, a caught-up signal:* each group's lag in `f.cluster.value` (OPS-08, 2.8).
- *9, a client leaves a server whose writes are shut:* not placed. `f.cluster.value` leaves room for a `cluster.writable`. A field that users see needs a card.
- *13, refuse writes with a reason while reads go on:* the memory guard refuses them `read-only` once no hold is left to end (`memory-guard.4`).
- *A link's identity* is its `HELLO`'s project and cluster, never the address dialled. So a WebSocket upgrade's `Host` header and path never pick a project.
- *A client started before its servers* stays alive while something waits, or while a `connect()` is open (V5-63; SHELL 2.12, "What keeps a client's process alive"). Built. `open.4` will end the open after `connect.wait` and say who is missing.

## 2. How it works

[ledger.json](ledger.json) has each rule's full words. A line here says what a rule is for, and what its words leave out.

### 2.1 The judge in full

**Built, in part.** The kernel judges every built-in check in Rust, at the log end, with no JavaScript; [crates/kernel/DESIGN.md](../crates/kernel/DESIGN.md) 2.5 has the order and the tables. The checks on a value: a row's `absent` and `present` (5.5); a field's, ops, and the size of what the leader made (5.6); a batch as one entry or none (5.8); merges and room writes (5.9); `equals` (5.11, bar V5-70); `ttl`, `touch` and expiry (5.13); locks and fences (5.16). Three picks hold for all of them:
- *One read of the log end, by a walk* (pick 1). The judge takes the applied row and folds on it the records judged since. The other way, a pending value kept for each row, was timed and is slower. It stays behind the kernel's cargo feature `overlay`, in no build that ships, until the laptop has read both (5.6).
- *A record holds the result, never the op* (pick 3). So a follower and a client apply plain values, and the two applies stay one law (`fold-all.1`).
- *An expiry is a record* (pick 4). So every copy removes the row at one place in the log, and no copy reads a clock.

**Not built yet:**
- **A missing parent** (`shape-rule.1`). A field write whose parent is missing is to be refused `absent-path`, before the judge's other checks. Today a clean `{}` is made there. It waits for the simulator's plain model (7.2 item 13).
- **Rows tied to a session** (`presence-rows.4` to `.6`). A row written `while: 'session'` carries its session, which is the write's stream, so the tie is a flag and no field. The leader takes it only once the session's record has committed, and refuses one tied to a session it does not know. When a lapse commits in `#sessions`, which Node already feeds to the groups of every other resource (V5-54), each group led here removes that session's rows by records in its own log, with the reason `session`.
- **`rows: false`** (`stream-rows.1`, `.2`). Such a resource logs its records, sends them on and folds none; the kernel is told so at the open. An op, a claim or a guard on it is refused `no-rows`, and so is a `get`, a `connect` or a `past` on its lens, by the client. Which side refuses the op is open (7.2 item 10).
- **Smaller gaps** of ops (5.6), of merges and rooms (7.2 items 17 to 19) and of `ttl` and `touch` (5.13).

### 2.2 App rules and the hold

**Not built yet.** Rust alone cannot judge a write to a resource that declares `validation`, `schema` or `rules.write` (V5-42's test). Only such a write goes up to the main thread, and it holds its row (pick 2). A method called on the root holds nothing (V5-43 item 3); a step does, from its fourth try (2.17).

1. The kernel sends the write up once every write ahead of it on its row has committed, with the row's bytes and version (`app-judging.1`; SHAPES 10.3, kind 2's second form). Later asks for that row wait behind it, in order (`.2`).
2. The rules read the row from those bytes, not through `data`. A write they turn down is refused `invalid`, `schema` or `rule`, with the reason (`leader-code.2`). A rule that throws or runs too long refuses it `rule-threw` or `rule-timeout`, and nothing is appended (`leader-code.1`).
3. The write comes back down, and is judged against the version its row went up at as well as its own guard (`app-judging.3`).
4. The hold ends when the write is back, or when its clock runs out (`app-judging.4`): a time tied to the watchdog's wait (slice 2, HEAL 2.8; 7.2 item 3).

**The model comes first.** Before any hold is coded, the leader's lockstep model ([models/leader-path](../models/leader-path/README.md)) gains the hold, with the commit lagging. It must catch each of six planted mistakes:
1. a held row's write is let through;
2. a write is let in after its hold's clock ran out;
3. a hold is kept across a lost leadership;
4. a resend that comes while its rule runs is judged a second time;
5. a write from app code is left waiting behind another hold;
6. an op or an `equals` is judged on the row as applied, not at the log end.

The model also holds the three conditions of [NOTES.md](NOTES.md) 49. A write from app code is judged at once and never waits behind an app rule's hold, since two held writes that wait for each other would stall (a step's hold differs, 2.17). A held ask's stream number is taken when the kernel takes the ask. Every hold drops at a loss of leadership.

The fold version is to be `data`'s build digest (`fold-version.2`, `data-contract.1`), not its schedule version. It rides the entry that slice 2 puts in every group's log (`fold-version.1`; SHAPES 8).

### 2.3 Credits and pacing

**Not built yet**, but for the client's limit on waiting writes. What bounds a slow side today:
- a client link that falls 8 MiB behind in `flow`'s queue ends `backpressure` (`subscribe.31`);
- a kernel thread whose outbox is past 8 MiB takes no ask until it is down to half (SHELL 2.1, "Back-pressure");
- a client with 512 writes or 64 MiB unanswered refuses the next plain write `backpressure` (`write-surface.12`; 5.10).

**Credit on a link** (`subscribe.33`, `.17`, `.19`, `.34`; pick 5). The subscriber grants each link credit in bytes, by a `CREDIT` message, and the server sends only within the grant, which always admits one record. A record's credit is free again once the subscriber has applied it, and credit held at a server is given back at a retry elsewhere. A state link past its credit skips to the newest state, one change a row. A log reader past it pauses, and goes on from its cursor. The 8 MiB cap stays for a reader that grants nothing.

**A grant for writes** (`admission-credits.1` to `.4`). The server hands each client its grant in its answers, and shrinks it under load. The client keeps at most that many writes outstanding, and the rest wait. A waiting write past its deadline fails and is never sent. A marked write is never refused `backpressure`: where the queue is full it waits in line, and the `changes()` reader its record came from stops until the line is short (`srchi-marks.13`).

*The grant's size.* The lean: it starts at the link's cap on asks, halves while the server's ask inbox is paused, and doubles back each calm second *(a guess; 7.2 item 2)*.

**With several kernel threads** (V5-71; SHELL 2.15). Each thread has its own `flow` and its own ask inbox, and one link's subscriptions can sit on several threads.
- *A link's credit is one count, kept by its link thread*, which spends it on the threads' frames in the order they come. It holds the first that does not fit, and tells each thread with a subscription on that link to pause it. A `CREDIT` that makes room sends what was held, and tells each to go on. A paused thread treats its subscriptions there as past their credit. Both messages are inputs on each thread's tape: form 13, a link paused, and form 14, a link that may go on (reserved in SHAPES 10.4).
- *Why not another way.* A grant split among the threads leaves credit with a quiet group that a busy one needs. Credit lent on demand puts a round trip between threads on the send path.
- *A write's grant is a group's.* Each thread writes the grant of its own ask inbox in its answers, and the client keeps at most that many writes outstanding to the group. So a busy group does not slow the writes to a quiet one on another thread. The limit of 512 writes or 64 MiB stays, one for the whole client.

### 2.4 The log over a link

**Not built yet.** `changes`, `past` and `scan` on a lens are refused `no-such-method` today. Inside a server's own process a reader already reads the log over the local link: from `flow`'s ring, and below the ring's floor from the group's log. It ends `expired` only where the log was cut (V5-49 item 4). A reader over a link is to be served the same way (pick 6): a `SUB` in mode 2 with selector 4 reads records from a place (SHAPES 11.8).

- **Where it starts** (`log-reader.1` to `.5`, `positions.5`, `position-args.2`) is fixed at the call.
  - A version starts at the commit that holds it. A cursor starts after it.
  - `-N` counts back N commits that reached the lens. Only a lens inside one partition takes it, else `bad-position`.
  - A `Date` starts just before the first batch stamped after it, found for each group by a search over group segments; until slice 2 has those, over the journal's rows for the group (7.2 item 4).
  - A start past what history keeps answers `expired`, with the earliest cursor kept.
- **What it gives** (`log-reader.6` to `.8`): records at, above or below the lens, never one beside it. Below a row an entry comes only when that part's value changed.
- **Positions** (`positions.4`, `.6`, `.7`). A frame inside one partition carries its last record's version. A cursor's text is longer than a version's, since it carries the resource's id, and so the two are told apart. A version of another partition is `bad-position`.
- **`changes()`** (`changes.1`, `.2`) opens when it is called, from `'latest'` if nothing is said. This process's later writes to that selection wait until the open is answered, so the reader sees them. An entry's `value` is the whole row its record wrote, else `undefined`: it is never looked up.
- **The commit object** (`commit-object.3`, `.4`). At depth 2 a commit is cut to a row link's or a field link's own rows. `c.recs()` gives the records from the frame's bytes, and `c.text()` their JSON.

### 2.5 Reads

**Built, in part.** A version comes with every read of a row (5.5): `get({ version: true })`, each entry of a commit's diff, and `c.version` on a link inside one partition. Without it an app had to keep a mirror resource only to learn a row's version. [client/DESIGN.md](../client/DESIGN.md) 2.11 lists what each read refuses today.

**Not built yet:**
- **`get({ fresh: true })`** (`get.3`) goes to the partition's leader and answers after a read index, once the leader's fold has reached it (`raft-readindex.4`). A server's own main thread can already ask for this fresh point (call 9, server DESIGN 2.13). A remote client's form is a flag on its one-time read (section 3 item 6).
- **`get({ when: test })`** (`get.4`) holds the partition live until the test passes, then reads and lets go. Its signal or timeout ends the wait with `aborted`. **`get({ version: true })` on the root** is refused until its answer is settled (7.2 item 12).
- **`at(...keys)`** (`lens.4` to `.6`) builds a lens with no Proxy. A number becomes its text; another kind of key, or `__proto__`, is `bad-key`. A step into an array by a name is `bad-path` when it is read. `String(lens)` already gives the path.
- **The state rule** (`state-rule.1`): one rule for what a write gives every state form.
- **`connect`** (`connect.4`, `.7`, `.8`, `.10`): a loop over it, which merges the changes since the last turn; `closed` rejecting with its code at an end that is not the app's own, with one line printed when nobody reads it (today it stays unsettled then); `aborted` for a signal before the first picture.
- **How a link ends** (`link-ends.2`, `.3`, `.5` to `.7`): every end safe to run twice; `until`, only for a thing that can say it has closed, else `bad-target`; one listener for a signal, however many links name it; in development, one line that names a lost link nothing can end; `ended` for a read of a partition's value after its link's end.
- **Sharing** (`share.2`, `.3`): the unsubscribe sent `linger.ms` after the last link ends (today it goes at once); under a hold given as a size, closed selections kept for a resume, and never read from.
- **Left of `connect()`** (`line.1`, `.2`) only plain data may stand, else `unencodable`. An operator over every row, on a process that does not hold them, is `not-held`, and its hint names the two ways.
- **The open** (`open.3` to `.5`). With `hold: 'all'` it resolves once every group's first picture is folded. With no server within `connect.wait` it prints who is missing and resolves anyway: writes and `get()`s wait, and nothing reads as empty. A resource key unlike the stored one is `config-differs`.
- **A group that is down** (`selection.6`): a read over every row waits, and health names the group.
- **A cursor** that is not one, or that names another resource or an earlier one of its name, is `bad-cursor` (`subscribe.35`). The half on slot epochs waits for slice 3.

Already so in the code: positions are made only when read (`connect.9`); links on one selection share one `SUB`, one decode and one fold (`share.1`, under `hold.1`'s marker); a link on a field skips a value that is `Object.is` the last (`state-rule.2`); and a `get` whose first argument is not options (`get.5`) and a `connect` whose callback is not a function (`connect.6`) are refused `bad-arg`.

### 2.6 Writes at any path

**Built** on the client: size limits, `set(fn)`, the queue's limit and `methods-only` (5.10), batches (5.8), merges and rooms (5.9), a field's `equals` under `set(fn)` (5.11). A marked write takes no `once`, and `set(fn)`, a batch and a room write take no mark (`srchi-marks.15`). [client/DESIGN.md](../client/DESIGN.md) 2.3 and 2.23 to 2.29 say what each verb takes and refuses.

**Not built yet:**
- *The server's half of `methods-only`* (`write-surface.14`, `.15`; 7.2 item 22). A resource with methods takes no plain write, bare mark or claim from a client. The client refuses them from its method table, which is empty until an open's answer brings it (2.7). The server is to refuse one sent anyway.
- *The write options* `timeout` and `while`, and `once` (slice 6): refused `bad-arg` where they are issued.
- *A merge as a batch's item* (7.2 item 17) and *a resource of depth 2 for users* (7.2 item 19), without which only tests reach rooms.

### 2.7 Methods in full

**Not built yet**, but for the reason of a nested call. What runs today is slice 1's form ([server/DESIGN.md](../server/DESIGN.md) 2.9): a handler is `(arg, ctx)`, `ctx` holds `at`, `data` and `batch`, and each of its writes lands on its own. In a handler, reads, `connect`, `touch` (7.2 item 28), `set(fn)`, a write to a room of its own group (7.2 item 20) and every call option are refused `bad-arg`.

What follows is what every method gets (step A9 of section 6). The point on reads is a root method's: one called on a row or a partition reads as 2.17 says.

- **The method table** (`methods.5` to `.8`). A server's open refuses a method named like a fero word, `bad-name`. The table rides the open's answer, and its version every answer. So a client refuses an unknown name with no trip, `no-such-method`, and fetches the table again when it sees a newer version. A call made before any answer waits, as a write does.
- **`lens.call(name, arg)`** (`methods.4`) calls a method by a name held in a variable.
- **The path check** (`call-path.1`). A method declares its place: the root, a row, a partition or any. A call elsewhere is `bad-path`, before the handler runs.
- **`retry: true`** (`methods.11`, `.13`). The call is sent again when its server is lost, each time as a new ask with a new number. Without it the caller gets `unknown`, and nothing is sent again.
- **`ctx.signal`** (`methods.3`, `data-views.1`) aborts when the call ends, so the links and views the handler made end with it.
- **A failure nothing handles** (`error-shape.2`) prints one line, and never crashes the process.
- **Reads in a handler** (pick 7). `ctx.data` and `ctx.at` read through the server's backing: each read is a line call on the tape (call 6, SHAPES 10.1) or a take's notices, and the run keeps nothing across takes. So a replay (RECORDER 2.8) can serve a read that the old code never made, if it steps the replayed kernel as it walks the call. `get({ fresh: true })` in a handler is a fresh point (call 9), on the tape too.
- **`ctx.now()` and `ctx.id()`** (pick 8; `world.5`), with `fero.now()` and `fero.id()` (`world.2`). In a handler both come from what the tape holds, live as in the test world, so a replay gives the same values.
  - `ctx.now()` is the time of the last tick Node stepped before the take the run last resumed from. So it may lag the wall clock by a tick, 5 ms, and that is the owner's to say (7.3 item 8). If a real tape's ticks do not carry the time, it is the take's own (7.2 item 9).
  - `ctx.id()` is drawn from the life's seed and the call's link and ask number.
- **A run's own stream** (pick 9). The id of the stream a run's own asks use is to be drawn in that way too. A replay then knows which recorded stream a call opened, where it guesses today (RECORDER 2.8, "Which recorded asks are the run's"). No byte moves. The same step lets a run end its stream, whose id is never let go today (server DESIGN 7.2).
- **A nested call's reason** (pick 10; `methods.10`). **Built.** A run that ends by an uncaught `FeroError` hands down that error's code and reason, so a caller two levels up sees why (server DESIGN 2.9, "How a run ends").
- **A time budget.** A call's deadline is its caller's `timeout` (`error-shape.3`). A handler past it runs on, and its later writes are refused by their own deadlines. A budget that users set is the owner's (7.3 item 6).

### 2.8 `f.cluster` and the memory guard

**Not built yet.**

- **`f.cluster`** (`cluster.1` to `.4`; OPS-08) is a live link that the open holds. `value` is a new frozen object at each change.
  - It holds `id`, `members` and `groups`, `undefined` until a server answers, with each group's leader, the lag of its log and its fold, writes a second, waiting writes, and each copy's memory and clients.
  - On a server it is read from Node's health (SHAPES 10.5). How a client hears it is open (7.2 item 8): a system resource's link, or a field of an answer that may be skipped.
  - `links` lists this process's open links. `writes` lists its pending and refused writes, and `lookup(attempt)` says how one ended.
- **The memory guard** (`memory-guard.1` to `.7`) counts a hold on a whole resource against the `memory` key, as RSS.
  - Health warns at 80 %. A hold that will not fit is refused `not-held` when it opens. A live one past the line ends `not-held`, and its rows are dropped.
  - Holds end one at a time, in a fixed order. Only when none is left does a server refuse writes `read-only`, by slice 2's write gate.
  - Before it ends a hold it forces one full collection, through a `gc()` got with no flag. A process that leads groups skips that; there health warns once a full collection passes 0.5 s.

### 2.9 Config

**Built** (`config-cascade.1` to `.3`; 5.7). One file, [server/config.ts](../server/config.ts), reads flags, `FERO_` variables and `fero.opt` files. Each key names the layers that may carry it; one met elsewhere, or a process key unlike this process's, is refused `config`. The entries stay `fero.server(opts)` and `fero.connect(project)` (V5-60).

### 2.10 The test world

**Not built yet.** The world itself is slice 1's ([world/README.md](../world/README.md)). Slice 4 adds:
- **The shuffle** (`world.3`). Deliveries from different partitions come in a seeded order that keeps each partition's own.
- **Binding** (`world.4`, TEST-04). A name bound through config reaches only the stand-in its binding picks: the simulator, a file or the live service. The tape as a stand-in joins in slice 6. A name nothing binds is `unbound` (`world.1`, slice 1's).
- **A handler that reads a clock or a random source** (pick 14). What the world does then is the owner's (7.3 item 4).
  - The lean: the runner puts stand-ins on `Date.now`, `new Date()` with no argument, `performance.now`, `Math.random`, and `crypto`'s `getRandomValues` and `randomUUID`, for the whole process, a user's own test code too. They give the world's clock and seeded bytes, so a seed still runs the same. A read inside a handler's run is counted by method and named once, in one line and in the debugger's replay. fero's own code reads none of them (the clock lint). Nothing is refused.
  - The other ways: refuse such a read, or have no stand-ins. With none, only the debugger's "replay twice" check (2.14) finds the call, and it cannot say why it differs.
- **TEST-09.** The world already runs a method's handler as steps of the simulator. Each server is to get its own copy of the handlers, and 5.1 has the cases that the `methods` configuration gains.
- **`types.1`.** One file of wrong lines, each a type error whose message names the right call, run by `tools/typecheck.mjs`.

### 2.11 The browser

**Not built yet**, but the client's build is already free of `node:` modules and of top-level `await` (wall 6 of `tools/walls.mjs`).

- **The listener** (`ws-listener.1` to `.3`; pick 11) lives in `io`, on the member port.
  - It tells an HTTP upgrade from a member's `HELLO` by its first bytes, `GET `. It takes one only for fero's own protocol name, within 8 KiB and 2 s *(a guess; 7.2 item 5)*, and closes anything else.
  - After it, one binary message is one whole frame, and any other message closes the link. It is a client link only: a member's frame closes it.
  - The upgrade's SHA-1 and base 64 are written in `io`, so no outside crate is added. The parser joins the fuzz targets.
- **Which pages may open a link.** Without a check, any web page open in the developer's browser could read and write the project through loopback. So an `Origin` header from a page not on the allowed list is refused. The lean: until the door, only pages served from this machine (`localhost`, `127.0.0.1`, `[::1]`, any port), with a key to name others. The key and its words are the owner's (7.3 item 10).
- **The client** (`browser.1`). The same code dials one address from `hosts` with the platform's `WebSocket`. Only `client/src/world.ts` may name it (wall 7 of `tools/walls.mjs`, which holds this already). The size of the browser's build is to be a recorded pin (7.3 item 7).
- **The demo.** A page on the local machine, live on one row. The example serves the page with a small file server of its own, so `io` speaks no HTTP but the upgrade.

### 2.12 Looking back

**Not built yet.**

- **`past(pos)`** (`past-reader.1` to `.5`) gives a partition's rows as they were. It reads the log from the nearest kept snapshot at or before the position (slice 2), folds that window once, and resolves to a value with no link behind it. A step gives a value that many commits away, or `undefined` past the window's edge. A walk yields exactly the commits the log would.
- **A deriver with `rows`** (`derive-rows.1` to `.3`) folds its share of the source, and gives `fn` the row after the record and the row before it. On a restart it opens the source's past at its marks, slot by slot, and folds on from there. In development it warns, naming the line, when `fn` reads `e.value` on a field record.

### 2.13 `fero.drop` (V5-64)

**Not built yet.** `fero.drop(name)` removes a whole resource. SC-13's drop clause, as V5-64 restated it, times it: groups and journal space freed within `settle.ms`, no old row under a name opened again, and an old cursor refused `bad-cursor`. It runs as an alter does (`meta-catalog.2`, `.5`; pick 12), so the next home leader can finish it after a crash at any point.

1. **The ask** (`resource-drop.2`) goes to the resource's home group leader. A name that is not stored resolves at once, as a remove that finds nothing does. A system name, one that starts with `#`, is `bad-arg`. Until the door (slice 7) any process of the project may drop, as any may write (V5-24 item 2); the door adds `admin-only`.
2. **The entries** (`resource-drop.1`). The home leader commits a drop entry in the home log, then writes one into each other group's log.
   - From its own entry on, a group refuses every new ask `destroyed`, with outcome `refused`: it was not taken.
   - Each copy that applies the entry ends that group within `settle.ms` (30 s by default) of the commit. Its Raft node stops, its rows leave the row store and its ring leaves `flow`, its snapshots and group segments are deleted, the resource's id file leaves the dir, and the journal's cut no longer waits for it (`journal.10`).
   - A subscription on the group ends with `END` code `end`, so a client with a live link hears of the drop at once.
3. **The store** (`resource-drop.2`). Once every group's entry has committed, the home leader removes the name's id from the store, only while that id is still the stored one. It then commits a last home entry, which ends the home group on each copy, and only then is the ask answered `done`. A new home leader that finds the drop entry without the last one carries on.
4. **A copy that was down** never applies its group's entry, and its peers no longer hold the group. So a server checks each resource id it holds against the store at boot, and again for a group that has had no leader for `settle.ms`. If the store no longer names the id, the copy ends its group as in item 2. Until then it is a minority, so it takes no write.
5. **What others see** (`resource-drop.3`). A handle ends when a server tells it so. Its writes and calls in flight answer `destroyed`, with outcome `unknown` where the write may have committed before the entry. Its links reject `closed` with `ended`, and a later read of a value throws `ended`. Each error's hint says the resource was dropped, since the app's own `destroy()` gives the same codes (7.3 item 2). A name opened again gets a new id, and an old cursor carries the old one. A deriver whose source or target is dropped stops for good ([server/derive/DESIGN.md](../server/derive/DESIGN.md) 2.1), and health names it: a new life of it might found the name anew. If this needs a rule of its own, that is a card.
6. **What it costs**: an entry in the home log, one in each group's and a last one at home, one store call, and the files' deletes. The store's bytes are freed with the tier (V5-64).

Open: how a one-box store deletes only if equal, which needs a lock where its create needs none (`store-calls.1`; 7.2 item 6).

### 2.14 The debugger's recordings half (OPS-04, V5-65)

**Not shipped yet.** An early debugger runs from the repo, `world/debug.ts` ([DEBUGGER.md](DEBUGGER.md)). It lists every write of a run by its log position, follows one write through its servers, and steps and replays. Slice 4 ships it (pick 13), and adds what is below. Its log, follow and hop parts move with their tests into `debug/`, and stay a library that other programs can call.

- **No cargo.** A real dir's lives replay through the WASM build of `sim`, which gains one export, `real_replay`. It takes a life's `node-<E>-<k>` files and each kernel thread's tape, replays each alone, and makes the line's view again from the front thread's record (SHELL 2.9, 2.15). So the package carries `debug/` and one `.wasm` file, and `fero debug <dir>...` runs from it. The command's name, and the words a user sees, are settled with the owner then.
- **Calls on a real run.** The early tool replays only a simulated run's calls. A real server's tape must first show the main thread's turns, and `ctx`'s ids and times must be drawn as 2.7 says (DEBUGGER 6).
- **A call tree.** Replaying a call replays the calls it made and the calls that made it. Each callee's new end is fed to its caller until nothing moves, with a cap on the passes that names what did not settle.
- **Repeatable or not.** Before any comparison each call is replayed twice on the same code. One whose two replays differ is named "not repeatable", with the first item that differs and any clock or random read that was counted (2.10). The words are the owner's (7.3 item 5).
- **A search by method name**, beside those by key, version and attempt id.

Not in this half: attaching to a live server (slice 7), and trying new code's new writes against a judge (the hosted stage's forks). A cheaper way for the last, a replayed kernel that judges one ask without applying it, is weighed first (7.2 item 7).

### 2.15 `data` 5's part

**Built, in part**, on `data`'s own `data-5` branch. fero takes it by the pin in `tools/data.mjs`.
- *At the pin:* the sink's one commit object and the version in each diff entry (`data-sink.1` to `.4`), three fixes (`data-fixes.1` to `.3`), the build id (`data-contract.1`), and one notice a row for each take (5.15).
- *Not built yet:* the lens handle, path subscriptions found by key, sources in two levels, a store's bytes a row, views owned by their handle or call, and the raise of the schedule version for the merge contract (step AD of section 6 has their rules). The rest of the reads (2.5) and `past` (2.12) wait on these. They need nothing of fero's.

The whole must pass `data`'s own pins before slice 4 closes. `data`'s STATUS, "Open for the owner", has what the first part left open: which values the freeze leaves as they are, whether its clause 11 should say rows are frozen, what `c.text()` is, the public names, and what the freeze costs a read.

### 2.16 The ladder and the tour

**Not built yet**, but for rung 1, [examples/01](../examples/01/README.md). v4's ladder of examples comes over rung by rung. Each rung has a check that ends `ok`, and one npm script runs them all. The code of the API tour (API-TOUR.md, sections 1 to 2.14) runs as written; what a later slice brings is skipped by name. A rung is copied from `main` only when slice 4 needs it (V5-24 item 5).

### 2.17 A method acts alone (V5-69)

**Not built yet** (step A9 of section 6). A method called on a row or a partition is a **step** (`method-steps.1`; pick 16, the owner's): it reads and writes as if nothing else ran there. A method called on the root stays the ordinary handler that runs today, whose writes each land on their own. The numbers here are from a throwaway of both forms ([SKETCHES.md](SKETCHES.md) 2).

```ts
// Called as f.data.r12.book({ id, from, to }) at depth 2: r12 is a room, each row in it a booking.
async book({ id, from, to }, ctx) {
  const all = await ctx.at.get()
  if (bookings(all).some((b) => b.from < to && from < b.to)) throw new Error('taken')
  ctx.at[id].set({ from, to })
}
```

**One step, from its take to its answer.**
1. *The call* is taken, its number is logged as any call's is (`stream-numbers.12` to `.16`), and it goes up to the leader's main thread.
2. *A line by partition* (`method-steps.7`). Steps called on one partition, or on any row of it, run one after another, in the order their calls were taken. The server's TypeScript keeps the lines. Without them one busy room answered about a fifth as many calls a second *(measured)*.
3. *A read* gives the rows at the log end (`method-steps.2`), by 2.1's walk. On them are the step's own writes so far, and those of the steps before it in the same round. Reads asked in one turn share one line call. With committed rows instead, 4 calls in 10 on a busy room gave up *(measured)*.
4. *Its writes are kept back* (`method-steps.3`). When the handler returns, they go down with its answer as one hand-in, with a check for each thing it read (section 3 item 11). A handler that throws hands down its refusal and its checks, and no write.
5. *The check* (`method-steps.4`). The judge takes the hand-in, a refusal too, only if every check holds at the log end. A check names one of:
   - a row, and the version it was read at;
   - a row, as an earlier step of the round left it;
   - the partition and its last change, when the step read it in any way but a row by its key, a filter among them. So a new row there is seen.
6. *The answer* goes out once the log end it was judged on has committed (`method-steps.5`), also when the step wrote nothing: what it read may not have committed yet.
7. *A clash.* If a check fails, nothing of the hand-in is written, and the handler runs again from the start, first in its line (`method-steps.6`). After 8 tries the call is refused `conflict`. A step refused for its writes (`bad-shape`, `too-large`) ends with that refusal.

**A partition's last change** is kept for its slot, in a number of its own. The slot's sequence will not do: it moves when a call is taken, so a step whose partition got another call would fail each time. A write to another partition of the slot is then a needless clash, but a slot is 1 in 4,096. **After a dropped batch** (`writer-judging.11`) the leader's sequences start again from what is left, so a row can come to an old version with a new value. A step that read before the drop is a clash, whatever its numbers say.

**Rounds.** Steps that can run in one turn share a line call, each judged alone and in order; a line call for each was far slower. A step that clashed goes in a smaller round. The throwaway gathered at most 48 steps and 2 ms; no rule holds these sizes.

**The hold** (`method-steps.8`). A step that reads a big partition under many other writers can clash every time. So from its fourth try it holds its partition's slot, since the last change it is checked on is the slot's. Every other write to the slot waits behind it, in order, by the hold of 2.2, with its clock and its drop at a loss of leadership. Two things differ from an app rule's hold:
- *A write from app code waits too*, and so do an expiry and a remove that fero makes. A step waits for nothing but its own reads and writes, so nothing can wait in a ring through it.
- *A step's end is judged at once*, even on a row an app rule holds. The rule's write then comes back to a row that moved, and is refused `conflict` (`app-judging.3`).

The model comes before the code here too: 5.2 has the step's planted mistakes.

**What a step may not do** (`method-steps.9`). Each is refused where it is written, and the refusal says where that work goes:
- *Reach past what it was called on.* A method over several partitions is a root method that calls steps. All rows of one partition live in one group, so one kernel thread judges a step whole.
- *Wait for anything outside*: a fetch, a timer, another method. A step still running one macrotask after it began, with no read of its own open, is refused. The request itself may have left; only its answer is not waited for. Outside work goes through the outbox.
- *Open a link.* `connect()` has no meaning in a step.

A handler that must do one of these becomes a root method with a step under it: at least 5 of the 25 that [card 0007](cards/0007-methods.md) counted.

**Outside work: the outbox.** Three moves and no new rule. The step writes what is to be done in the row it changes (`charge: 'due'`), so the intent lands with the change or not at all. A deriver makes a row of an outbox resource from it, by a key of its own. A worker reads the outbox, calls out with that key, and brings the result back with a method call on the row. So no order is lost, but one is done exactly once only if the outside service checks the key. A helper for the worker is asked of slice 6's libraries, and the ladder (2.16) shows the pattern before that.

**A lost leader.** A hand-in of a term the copy no longer leads in is taken by nobody (`stream-numbers.13`), and its caller hears `unknown`, as for any call. The step has written all or nothing, so `retry: true` is safe for more methods, though it still may run one twice.

**A replay** (RECORDER 2.8) reruns each try from its recorded reads. The tries of one call share its link and ask number, so the tape's hand-ins tell them apart by their order.

**To settle before its code.** Each is the builder's, but where it says:
- (a) *Ops, `set(fn)`, guards and `ctx.batch` in a step.* The lean: an op and `set(fn)` are worked out at once on the row as the step reads it, a guard is judged there too, and `ctx.batch` writes its list. So code moves between the two kinds of method unchanged.
- (b) *What a step's write gives back.* It has no version before the step is judged. The lean: its ack's `version` is `undefined`, and the caller's answer carries the last one.
- (c) *App rules on a step's writes.* The lean: they run on the rows as the step read them, in the same turn, and the step's checks stand in for the write's hold.
- (d) *`ctx.id()` and `ctx.now()` on a second try.* The lean: the same ids, and the new try's time.
- (e) *How a running step is told from a waiting one* in the test world, where the main thread's turns are the seed's.
- (f) *A method declared for any place.* The lean: a step where it is called on a row or a partition, an ordinary handler on the root. A lens on a field counts as its row.
- (g) *An index from a partition to its rows*, so that a read of one does not walk its group (7.2 item 18). Its cost is read against the kernel's timed frames.
- (h) *The words of each refusal.* Users read them, so the owner sees them before the step is done.
- (i) *How a step's verdict comes back.* Call 1 returns a count today (SHAPES 10.1), and a hand-in is split among the kernel threads (SHELL 2.15). The lean: an item of a take, by link and ask number: taken, a clash, or too late.
- (j) *The bytes of a read at the log end, and of the ask to hold*: new forms of call 6, on the tape as its other forms are.
- (k) *A step whose writes pass one batch*, 1 MiB. The lean: `too-large`, and no second run.
- (l) *A step still in line when its caller's deadline has passed.* The lean: it runs, as an ordinary handler does once its call is taken.

## 3. Bytes

What each part needs of [SHAPES.md](SHAPES.md), where a byte is drawn before any code. To fill a field SHAPES marks open, or to add one at a message's end by its growth rules (11.11), is the builder's. To change a field that slice 1 fixed is a card.

1. **An op.** Built (5.6): field 16 of an ask (7.5); the result in field 10 of an `ANSWER`.
2. **An ask's more flags** (7.5 field 14). A ttl is built (5.13); a lock rides its guard (5.16). Not drawn: the session tie, bit 1, which has no field.
3. **An expiry and a remove that fero made.** Built (5.13): record kind 3 with a reason byte, `ttl`, `max`, `where` or `session`. An entry of `changes()` is to show the reason.
4. **A room write's `ASK`.** Built (5.9).
5. **`CREDIT`** (7.6). Not drawn. SHAPES's draft has it for each subscription, and the rule for each link, so it is to take subscription number 0, which means the link. The grant for writes is to be a field at the end of `ANSWER` that may be skipped.
6. **Mode 2 over a link and selector 4** (7.6 field 4, 11.8). Not drawn: the start as a version, a cursor, a count back or a time; the end place. And for `get({ fresh: true })`, a flag on a selector 3 `SUB` that makes the copy wait for a read index first.
7. **The method table** (7.5 field 12 part 4, and field 11). Not drawn: the names, each with its declared place and kind, and the table's version.
8. **A drop.** Not drawn: an ask kind of its own; a system body code in SHAPES 8 for the drop entry and the last home entry; `END` code `end` on each subscription of a dropped group, one of the codes a client acts on by itself (11.7); and code 92, `destroyed`, on an `ANSWER`. No byte in the dir: a copy that was down asks the store.
9. **A WebSocket frame.** Settled: one frame a binary message.
10. **The tape.** No new kind of event. A root handler's read is call 6, already recorded, and a step's is a new form of it (2.17 (j)). `ctx.now()` reads a tick's time, already recorded.
11. **A hand-in taken whole or not at all** (10.2), for a batch and for a step's end. Built with batches (5.8): field 3's bit 7 says so, and field 7 counts its checks. A batch has none, so the reader refuses any count but 0. Not drawn: the checks of a step, each a kind byte and its fields:
    - a row and its version;
    - a row and the number of the round's step that left it;
    - a partition's slot, its last change before the round, how many of the round's steps changed it, and the last of them.

## 4. Rules

Slice 4 holds **160 rules, its cap** ([card 0023](cards/0023-methods-act-alone.md)), and layers L1, L2 and L4 are at their caps too (`node tools/grid.mjs`). So any further rule that slice 4 finds is a card (pick 15). No ask of the sketches ([SKETCHES.md](SKETCHES.md)) needs one: each is met by a tool (the debugger), a pick inside a rule that exists, or a test.

1.1 has each rule's part and section. The code that holds a rule carries its id. Before the slice closes, each of its rules is switched off in turn, where it can be, and at least 85 % of them must turn a test red.
## 5. What is built, and its tests

5.1 to 5.4 say how the whole slice is tested; most of that is not built yet. 5.5 to 5.15 hold one built part each: how it works, the picks that keep it so, and its tests. A **pick** is a choice with its reason. Code and tests cite a pick by its number.

### 5.1 The world

No world draws an op, a batch, a merge, a room write, a ttl, a touch, or a guard but `version`. The tests of the kernel, of `wire`, of the client and of the server hold those parts alone (5.5 to 5.15).

**Not built yet: new configurations.** Each gets its monitors and its planted mistakes before its step's code. Each must be green on seeds 1 to 200 twice, with the same lines.

| Configuration | What it draws | What its monitors hold |
|---|---|---|
| `judge` | ops, value guards, `touch`, merges, rooms, batches and expiry on two groups, with a lagging commit and leader kills. Among the guards, `absent` and `present` (kinds 3 and 4) on rows and on fields; the plain model learns them then | `log-end`: each judged answer is a plain model's at the log end. `ttl`: no copy reads an expired row after the position where it ended. `room`: a room's rows are the set given |
| `rules` | a resource with a write rule and a schema, slow rules and rules that throw, holds whose clock runs out, leader kills in a hold | the properties of the hold's model (5.2) |
| `steps` | methods on rows and partitions that read one row, several, or the whole, beside other writers, slow commits, clashes, holds and leader kills | `alone`: the answers and the rows are those of a plain model that runs each taken step whole, one by one, in log order |
| `pace` | readers that grant little, a reconnect storm (every client's links cut at one tick), credits given back on a retry | `credit`: no link is sent more than it granted |
| `log` | log readers from versions, cursors, counts back and times, below the ring's floor too | `log-exact`: a reader's records are exactly the log's (`past-reader.5`) |
| `drop` | drops under writes and live links, a home leader killed at each point of the drop, a copy that is down across it, a name opened again | `no-old-row`; `dropped-freed`: every copy frees it within `settle.ms`; `no-done-after`: no ask to a dropped resource is answered `done` once the drop has resolved |

`methods` runs today with one table of handlers. For TEST-09 it is widened: a table for each server, a copy that dies between ask and answer, two copies that race, a retry that lands twice, and a planner whose hints come late, twice and out of order.

### 5.2 Models

Not built yet. Each model runs before the code it is for, by a reading written before the run.

- **The hold** (before app rules, 2.2). The leader's lockstep model ([models/leader-path](../models/leader-path/README.md)) gains the hold, with the commit lagging. It must catch each of the six planted mistakes that 2.2 names.
- **The step** (before a method that acts alone, 2.17). The same model gains the step, with the commit lagging. It must catch each of ten planted mistakes:
  1. the check of a row it read is skipped;
  2. a new row in the partition is not seen;
  3. a refusal is taken without its check;
  4. an answer is sent before the log end it was judged on has committed;
  5. a step is kept, though an earlier step of its round, whose write it read, was not taken;
  6. a step's hold is kept across a lost leadership;
  7. a hand-in of an earlier term is taken;
  8. a step is taken on a version that was given out again after a dropped batch;
  9. an app's write is let through a step's hold;
  10. a step's end is left waiting behind an app rule's hold.
- **The deriver's planted mistakes** (E-61): the score goes from 84 % to 90 %, as [slices.json](slices.json) asks.
- **The claims of E-55 and E-56** become checks on real code. Each claim's number is read again on the built path, as a recorded pin.

An E number is an experiment of the design record, on the `design` branch.

### 5.3 Pins

Not read yet. [slices.json](slices.json) lists them, and each gets a reading written before its run. Absolute bars are judged on the laptop (V5-41, V5-62).

- **PERF-10**: a client's read of a held row under 100 ns. A server's read is recorded.
- **PERF-11** again, with credits on.
- **PERF-09's per-writer half**, 2 million writes a second, with the log-end read in. It is recorded ([SHELL](SHELL.md) 5.5).
- **Fan-out over WebSocket**, at least 0.7 times TCP's.
- **The browser client's size.** It has no bar yet (7.3 item 7).
- **OPS-08**, as an API test of `f.cluster.value`.
- **OPS-04's recordings half**: a check opens kept `methods` traces, and the dirs of a real run of a ladder rung that has a method (the first example has none), and replays every call `same`.
- **10,000 path lenses**, at no more than 1.3 times no lens. It is recorded, and it is not in slices.json.
- **SC-13's drop clause** (V5-64), timed against `settle.ms`.

### 5.4 Gates

`node tools/gates.mjs --list` has the gates of every change. Slice 4 adds these, each with its step: the seeds of 5.1's configurations; one file of wrong lines, each a type error that names the right call (`types.1`), run by `tools/typecheck.mjs`; the WebSocket upgrade's parser in the fuzz loop; `node debug/check.mjs`, which opens kept traces and real dirs and ends `ok debug`; and the example ladder's one script.

### 5.5 Versions read, and guards on a whole row

An app can read a row's version beside its value, and can make a write land only if the row is there, or only if it is not. The rules on each side are in the client's page ([client/DESIGN.md](../client/DESIGN.md) 2.9, 2.23) and the kernel's ([crates/kernel/DESIGN.md](../crates/kernel/DESIGN.md) 2.5, "Guards").

1. **`get({ version: true })`** (`get.3`) on a row's or a field's lens gives `{ value, version }` while the row is there. `version` is the row's, as text, the same text as the write's `ack.version`: a field has no version of its own (V5-15). With no row there it gives `undefined`. On a row that lacks the field it gives `{ value: undefined, version }`.
2. **Where the version comes from.** For a row held here there is no trip (`get.2`): the row and its version, from `data`'s version column, are read in the same turn. For any other row it comes from the one-time read's picture, whose row carries it (SHAPES 7.6, `SNAP` field 7), and nothing is kept (`get.1`).
3. **What `get` takes**: nothing, or `{ version: true }` alone, a plain object with that one key. Anything else is `bad-arg` where it is called, and nothing is sent. On the root `{ version: true }` is `bad-arg` too, as not built yet: what it answers there is open (7.2 item 12).
4. **`c.version`** (`connect.9`), on a row's or a field's link, is the row's version after the commit, the same text as `ack.version` and as the entry's `version`. A record that changed no row (a logged refusal, a remove of nothing) does not count, so `if: { version: c.version }` keeps meaning "not changed since this commit". A link's first commit has the version at its picture, or `undefined` with no row there. A whole resource's link has none. The text is made at the first read and kept, so a commit nobody reads makes none.
5. **`if: { absent: true }` and `if: { present: true }`**, on a set or a remove, go out as guard kinds 3 and 4 (SHAPES 7.5 field 15). An `if` holds one condition: `version`, one of these two, `equals` (5.11) or `expired` (5.13 pick 10). Any other is `bad-arg` where it is issued, `{ absent: false }` among them. A handler's write takes the same ones, by the same check (`guardOf`). On a field's lens these two read the field (5.6 pick 12).
6. **The leader judges them at the log end** (`judged-writes.1`), on whether the row is there with every judged record counted, applied or not. A failed one is `conflict` with the version the row holds there, (0, 0) if it was never written. It is final: a first send leaves no record, and a resend is logged (`client-sessions.7`). A remove of a row not there is a remove of nothing under `absent` (`judged-writes.4`), and is refused under `present`.
7. **`if: { version }` with a never-written row's version stays legal**, since it is how the wire says "never written". It does not say "not there now": a removed row keeps the version of its remove. So users are told to ask for that with `absent`.
8. **The order.** Inside one partition, version texts compare under plain `<` as their (epoch, sequence) pairs do, so a plain sort gives the log's order. Across partitions they mean nothing to each other.

**A diff entry's version** (`data-sink.4`). The **fold** is the client's apply of a run of records to its rows. It takes the version of each entry, and of `c.version`, from `data`'s own diff of the commit (`changed()` in `client/src/data.ts`). The client keeps no second copy of a version, so an entry, `c.version` and `get({ version: true })` always agree. Three cases need care:
- When `data` refuses the last record of a row in a run, the entry names the version `data` holds, not the refused record's.
- When a run's writes on a row cancel out, `data`'s diff leaves the row out though its version has moved. So the fold reads the version column for such a row.
- A picture's remove names no version, so its entry has none.

The store lets go of its last commit before each call of `data`'s `lane()`, which applies a run. Otherwise a fold whose fault callback threw would leave its versions for the next run to read. A way to make the fold cheaper, not tried: make the entries from `data`'s diff, where today the fold reads each row before and after the call.

**The tests.**

| Id | Where | What it checks |
|---|---|---|
| K1 | `crates/kernel/tests/judge.rs` | `absent` and `present` on a whole row at the log end: never written, in the open batch, sealed, applied, removed |
| K2 | the same | a failed one is a final refusal: no record on a first send, logged on a resend |
| K3 | the same | a removed row's version is not (0, 0), and `absent` passes on it |
| K4 | the same | an insert and an order step stay left out |
| K5 | the same | `judged-writes.1` off turns K1 and K2 red |
| C1, C2 | `client/test/get.test.ts` | `get({ version: true })` on a held row with no trip, and on a row not held with one |
| C3 | the same | every other argument, and the root, are `bad-arg`, nothing sent |
| C4 | `client/test/fold.test.ts` | `c.version` on each kind of link, and that its text is made once, when read |
| C5 | `client/test/guard.test.ts` | the guard kinds on the wire, what is `bad-arg`, and `current` on a `conflict` |
| C6 | `client/test/version-text.test.ts` | the order pin: versions compare as text as they do as numbers |
| C7 | `client/test/fold.test.ts` | an entry's version is `data`'s; the tests after it hold the cancelled run and the fault that throws |
| S1 | `server/test/run.test.ts` | a handler's write takes both guards |
### 5.6 The log-end value, field guards and ops

The leader judges a write at the **log end**: the row with every judged record on it, committed or not. This section holds the one read of that value, a field's `absent` and `present` guards, and the **ops** on numbers: values the leader works out itself, such as `op.incr(1)`, so that two writers cannot lose a count.

The judge's steps and tables are in the kernel's [DESIGN](../crates/kernel/DESIGN.md) 2.5, what a user writes is in the client's [DESIGN](../client/DESIGN.md) 2.23, and the bytes are in [SHAPES](SHAPES.md) 7.5, fields 14 to 16.

**The picks.**

1. **One read, by a walk.** `Group::read_end` (`end_value.rs`) reads a key's value at the log end once a write, for every rule that needs it. A key with nothing judged past its applied version is read in place. For any other, `Walk::fold` (`shape.rs`) folds the records judged since: those in the open batch, and those in batches sealed and not yet applied, which the caller lends (`Group::step_held`). The other way, a pending value kept for each row, was timed and is slower ("The timed reading", below).
2. **A field's `absent` and `present`** (`field-guards.1`). The field is there when JavaScript would read anything but `undefined` at its path. So a missing field, a missing parent and a field that holds `undefined` are all not there: `set(fn)` sends `absent` when it read `undefined`, and that write must pass. A part of a text or of bytes (a `length`, a unit, a byte) is there, and so is a name below bytes that JavaScript finds on a prototype. A guard that fails is a final refusal, `conflict`, with the row's version. On a row that is not there, a field write is `absent-row` before any guard; a field remove with `present` is `conflict`, and with `absent` a remove of nothing.
3. **The ops** (`judged-writes.2`): add, max, min, and add with bounds, on numbers, as JavaScript works them. Add is `a + b` on doubles; max and min are `Math.max` and `Math.min` (`NaN` if either is, +0 above -0). The kernel and `wire` do no float arithmetic, so `wire::op` works on the doubles' bits with whole numbers. A result is written in its one legal form (SHAPES 4): an int when an i32 holds it and it is not -0, else a float.
4. **Bounds.** A sum below `min` or above `max` is a final refusal, `conflict`, with the row's version. A sum equal to a bound is taken. A `NaN` sum crosses no bound, but a `min` above the `max` refuses every sum, a `NaN` one too.
5. **What is missing** (`judged-writes.3`). An op on a row that is not there, or on a field that is missing or holds `undefined`, starts from its identity: add from 0, max and min from the operand. A whole-row op makes the row. A field op on a row that is not there is `absent-row` (`judged-writes.6`).
6. **What is not a number** (a text, an object, an array, bytes, `null`, a boolean) refuses the op `conflict`, with the row's version. The code is one users read, so it is the lean until the owner answers (7.3 item 11). A byte of bytes and bytes' `length` are not numbers either, since a write there would not keep the result as that number. An op at a text's `length` or unit, or at an array's `length`, never gets that far: `shape-rule.2` refuses it `bad-shape` first.
7. **The record** holds the result as a plain set, never the op (`judged-writes.2`, `writer-judging.4`). So every copy and every client applies a plain value, and the two applies stay one law (`fold-all.1`).
8. **The answer** to an op carries its version and its result, at the commit, as every done answer waits (`writer-judging.10`); a handed-in op's does too. The result, at most 9 bytes, waits in the tail beside its record (`tail::Made`). A repeat, answered from its kept answer, carries the version and no result: a kept answer is 32 bytes and has no room for one. API.md promises the count on a retry too, so the gap is the owner's (7.3 item 12).
9. **Sizes** (`writer-judging.8`). An op's ask is reckoned at 8 bytes more than its change (`OP_MORE`), the most a result can add over its operand, so the batch's cap holds its record; one that could never fit is `too-large`. A hand-in's op is reckoned the same way. After the result is made, the record may be at most 1 MiB and the row at most 64 MiB (V5-59's units), else a final `too-large`. The row after a field op is made and measured only when a cheap bound could pass 64 MiB. The record's check looks dead and is not: it is reached by a handed-in op that no batch could hold, judged while the batch before waits for its place in the log.
10. **Guards with an op.** An op may carry any guard that is built. The guard is judged first, then the op is worked out.
11. **Bytes.** In an ask or a hand-in, the kind byte's bit 7 says a more-flags byte follows, and that byte's bit 5 says an op follows the guard (field 16). A more-flags byte of 0 is refused, so a write has one form. The operand is the change's own value, so it is written once. A record never holds an op, so bit 5 is the ask's alone. The reader checks the bytes. The judge checks that the operand and the bounds are numbers, and leaves out the ask if not ("left out": the kernel's DESIGN 2.5).
12. **On a client and in a handler.** `op.incr(n, { min, max })`, `op.max(x)` and `op.min(x)` give a frozen value and never throw. What they were given is checked where the write is issued. An op is a set's whole value only: one inside another value, a bound that is not a number or a bounds object with another key is `bad-arg`, with nothing sent. Bounds with neither `min` nor `max` are the plain add. `Ack.value` is the result, on an op's answer only. A field's `absent` and `present` go out as guard kinds 3 and 4. The hints are in `client/src/op.ts`; they are the builder's words, the owner's to reword.

**Held back, not built yet.** The numbers are the ones other places cite. Items 1, 3, 4 and 5 are built: `equals` (5.11), batches (5.8) and merges (5.9), `touch` and the refusal of a field's ttl (5.13).

- **2. The shape rule's first half** (`shape-rule.1`): a field write whose parent is missing is to be refused `absent-path`. Today the kernel takes it and makes a clean `{}` there. The simulator's worlds draw such writes, so its plain model must learn the rule in the same change, and the worlds' kept lines move once (7.2 item 13).
- **6. `op.max` and `op.min` on texts**, which API.md takes. The result may be the row's own text, which the ask's bytes do not bound, so the batch's cap cannot be reckoned before the row is read. Left out by the judge, `bad-arg` where it is issued. To be weighed again once a step reckons the cap after the read, as `touch` now does (5.13 pick 7).
- **7. `op.push` and `op.now`**: `bad-arg` where they are issued, the hint saying they are not built yet.
- **8. The world's `judge` configuration** (5.1). No world draws an op or a field's guard yet; the tests below are what holds them.

**A gap, not fixed yet.** While the batch before waits for its place in the log, a plain handed-in write that no batch could hold is taken, and its record passes 1 MiB; it should be `too-large` (7.2 item 34). Node's own copies never get into that state; only a caller that places its batch in a later step does, as the simulator's leader-path world does ([SHELL](SHELL.md) 2.6, "A batch is at most 1 MiB").

**The timed reading** (pick 1; 7.2 item 1). `crates/kernel/tests/log_end_time.rs` times an op beside a plain write through the leader's whole step; its head describes the frames: H and F, one row written over and over, whole and at a field, and S, 10,000 rows in turn.
- *The rule.* The walk misses on a frame when (a) an op reads above 500 ns an ask (PERF-09's 2 million writes a second for one writer) where the plain write reads below it; or (b), on H or F, the time an op adds at 64 asks a step with the commit 4 steps late is more than twice what it adds at 1 ask with the commit at once, and at least 50 ns more. Rule (b) would show a cost that grows with what is pending. A reading is the middle of three runs.
- **The overlay** is the other way: each write the judge takes is entered at once in its row's pending value (`Group::enter_at_judging`, the feature `overlay`, in no build that ships). It is taken only if its op reads below the walk's on every frame the walk missed and not above the walk's highest run on any other, and its plain write not above the walk's highest on any frame.
- *Where it stands.* On the cloud box the walk holds rule (b) and misses rule (a) on H at 8 and at 64 asks a step (521 to 645 ns an ask, provisional). The overlay read slower on every frame, so the walk stays. Both are read again on the laptop at the slice's end (A17), which decides. If rule (a) misses there, cut the op's own work first: it costs more than the walk, and an op on a row read in place still adds 70 to 80 ns.

**The tests.** V1 to V11 are in `crates/kernel/tests/values.rs`, V9's hand-in in `tests/hand.rs`, pick 9's hand-ins in `tests/cap.rs`, W1 and W2 in `crates/wire/tests/op.rs`, W1's and W3's golden files in `crates/wire/golden/`, C1 and C2 in the client's `op.test.ts`, `guard.test.ts` and `mark.test.ts`, S1 in `server/test/run.test.ts`.
- V1 a field's `absent` and `present` wherever its records sit; V2 the same on a row not there; V3 results, record and answer; V4 what is missing; V5 bounds; V6 what is not a number; V7 many ops on one row, each reading the one before; V8 sizes; V9 a repeat has no result, a handed-in op's answer has one; V10 what stays left out; V11 `field-guards.1`, `judged-writes.1` to `.3` and `writer-judging.8`, each switched off, turn tests red.
- W1 an op's bytes and each refusal; W2 the arithmetic against the machine's own doubles, bit for bit; W3 an `ANSWER` with a version and a result.
- C1 the ops on the wire, `ack.value`, and each `bad-arg`; C2 a field's guards on the wire; S1 the same from a handler.

### 5.7 Config

Config comes from several places, and one file reads them all: `server/config.ts` (`config-cascade.1` to `.3`). The order of the places is the **cascade**. It is v4's (V4-10), and the names and defaults a user reads are API.md 9's (on the `design` branch). Each place is a **layer**: a flag, the call, a `FERO_` variable, the project's `fero.opt.ts`, the home folder's. In each layer but the call, a key may stand for every resource (the **global rung**) or for one resource by its name (its **name rung**, such as `--fero.orders.server`).

**The keys.** Only a key whose feature is built is here; a new one comes with its step.

| Key | Whose (API.md 9) | Read by | Layers | Name rung | Value |
|---|---|---|---|---|---|
| `project` | this process | `fero.server`, `fero.connect` | all | refused: one a process | text, not empty |
| `hosts` | this process | `fero.server`; a client's open, as its seeds | all | a client's open only | a list of texts, none empty, at least one; in a flag or a variable, text split at commas |
| `me` | not in API.md 9: this server's place in `hosts` (7.3 item 14) | `fero.server` | flag, call, variable; no file, since servers that share one would all get the same place | refused | a whole number from 0, below the count of `hosts` |
| `dir` | this process | `fero.server` | all | refused: one a process | text, not empty |
| `server` | this open | the open | all | yes | `true` or `false`; in a flag or a variable also `1` or `0`; a bare flag is `true` |
| `listen` | this process | the open (`false` is a solo node, `open.8`) | the call | no | the open's own check |
| `copies`, `standbys` | the resource | the open | the call | no | the open's own check |
| `methods` | the resource's code | the open | the call | no | the open's own check |

Not built yet:
- every other key of API.md 9. Met in a flag, a variable or a file, it is unknown (pick 6); in an open's call, the open's own checks refuse it;
- API.md 9's defaults for `project` (the nearest `package.json`'s name) and `dir` (`.fero/<project>/m<n>`): `fero.server` needs its four keys from some layer;
- `listen` as an address, and from the other layers: it comes with a process's own listen address;
- `copies` and `standbys` from the other layers: they come with the founding that reads them (slice 2).

**The picks.**

1. **One file reads them** (`config-cascade.1`). `server/index.ts` calls it for `fero.server` and `fero.connect`, `server/open.ts` for `fero(name, opts)`, a client's open on Node too. It is the server folder's, since it names Node's modules and a browser may load none (wall 6 of `tools/walls.mjs`). A browser has no other layer: there an open reads its call alone.
2. **The order**: a flag, the call, a variable, the project's file, the home file, then the default. In each layer but the call the name rung comes before the global one. The first that holds a key gives its value, and a list replaces whole. An empty text in a flag, a variable or a file is no value, and the look goes on down, so a templated `FERO_DIR=` is no refusal.
3. **The spellings.** A flag is `--fero.<key>=<value>`, `--fero.<key> <value>` (when the next word does not start with `-`) or bare, which is `true`; its rung is `--fero.<name>.<key>`; none is read after `--`. A flag given again makes a list, which `hosts` takes and every other key refuses. A variable is `FERO_<KEY>`, its rung `FERO_<NAME>_<KEY>`. In a file a rung is an object under the name. A flag's words and a file's keys are read in any case, and one object that holds a key in two cases is `config`. A name has a rung only when, lowercased, it is letters and digits alone and no key's name; any other reads the global rung alone. A longer name under a key (`FERO_DIR_OLD`) is `config`.
4. **The files.** The project's file is `fero.opt.ts` beside the nearest `package.json` at or above the working folder, and there is none without a `package.json`; the home file is `fero.opt.ts` in the home folder. When both are one file it is read once, as the project's. A file is read as data and never run (`server/opt-file.ts`): comments aside, it is `export default` and one object literal of plain values, then an optional `;`. Anything else is `config`, naming the file and the line. Why data: a file in the home folder that ran code in every fero process would be a door nothing else opens, and the walls refuse a module loaded from a path made at run time. Every file of this form is also a module that gives the same object, so the owner's other answer would break none (7.3 item 13); that is why a key `__proto__`, or `\0` before a digit, is refused. `fero.opt.js` is not read, which is part of the same question. A file or a `package.json` that is there and cannot be read, or is no regular file, is `config` naming it; a FIFO is never read, since that read would not end.
5. **Under a test world, the call alone**, so a seed never reads the machine's variables or files (TEST-02).
6. **Keys and layers** (`config-cascade.2`). A key in a layer its row does not name, a name rung of `project`, `me` or `dir`, and a key no row holds are each `config`. The message names the key and the layer as it is written there; an unknown key's hint names the nearest key. Every layer is checked whole before a value is taken, so a wrong key in a lower layer is refused even when a higher one holds the key. Another resource's rung is left to that resource's open.
7. **Values** (`config-cascade.2`). A bad value is `config`, naming the key, the layer and why; so is a key `fero.server` needs and no layer holds, and a fifth key in `fero.server`'s call. The text forms (`'true'`, `'1'`, `'a:1,b:2'`) are a flag's and a variable's alone, which can hold nothing but text: in a file `server` is `true` or `false` and `hosts` a list. V4-10 also read them in a file, so this is part of the owner's question (7.3 item 13). What an open's call holds is checked by the open itself.
8. **Which keys each entry reads.** `fero.server`: `project`, `hosts`, `me` and `dir`. `fero.connect(project)`: `project`, its argument being the call. The open: `server`, and for a client's open `hosts`, each with its name rung; the rest from its call. A process key found below an open's call is the process's, so the open passes it over. No key but `server` can make a bare open a server's from outside the call.
9. **The process's keys** (`config-cascade.3`). `config.ts` keeps what this process runs with: a server's `project`, `hosts`, `me`, `dir`, and `listen` as `true`; a client's `project`. They are kept from before the start or the link, so two entries in one tick meet the check, until the handle's `stop()` or `close()`. A start or a link that fails puts back what was kept before it. Refused `config`, naming both values, before anything starts: a `fero.server` or `fero.connect` with a key unlike a kept one; an open whose call gives another `project`, `me` or `dir`; a server's open with another `hosts` or `listen`. The same values go on to the entry's own checks.
10. **Variables that are not config** are neither refused nor read as keys. `NOT_CONFIG` lists them by exact name: `FERO_ADDON`, and the switches of tests, tools and test builds. By name and not by prefix, so a resource named `bare` keeps `FERO_BARE_SERVER` as its rung. At the open of a resource named as such a variable's first word (`bare`, `pins`, `spec`), the variable is that resource's rung, judged as any other.
11. **The addon's file** (`FERO_ADDON`, [SHELL](SHELL.md) 2.13) is read here too, by `addonNamed()`, for `server/line.ts`. No reader is left outside this file: the scan's list of owed ones is empty (T9). `crates/io` reads `FERO_PINS_` switches only in the test feature `pins`, which `tools/pack.mjs` refuses to pack, and `FERO_BARE_` ones in `bare`, a test binary.
12. **Reads that are not the product's**: `client/src/rule-env.ts` (the rule switch a test runner loads), the `test/` folders, `tools/`, `world/` and `perf/`. An example is app code and reads its own arguments. The scan reads `server/` and `client/src/`.
13. **Errors.** Each refusal is a `FeroError` of code `config`, outcome `refused`, its `resource` the open's name, or `''` for `fero.server` and `fero.connect`. The entry's promise rejects with it; no entry throws, whatever the reader meets. No key here is a secret, so a refusal may show the value.
14. **The client pin** (V4-10; `config-cascade.2`). `server: false` on any rung of a resource keeps it a client. A `true` above it, or a server's key in the call beside it (`dir`, `methods`, `listen` and the rest), is `config`, naming both.
15. **`FERO_CONFIG`**, the reader's own switch (V4-10): `off` reads the call alone, with no flag, file or other variable; `on`, empty or unset reads the layers; anything else is `config`.
16. **Every open reads the layers again**, so a file edited while a process runs changes later opens. No pin times it.

**The tests** are in `server/test/config.test.ts`, which gives the reader its own sources; the entries on a real server are in `server/test/live.test.ts`. `node tools/bite.mjs server` switches each of the three rule ids off, and tests must go red.
- T1 the order; T2 the name rung and the client pin; T3 a key in a wrong layer; T4 a bad value; T5 unknown names, the variables that are not config, `FERO_CONFIG`; T6 the files; T7 the process's keys; T8 the entries, and `addonNamed()`.
- T9 is a scan: no file of `server/` or `client/src/` but the reader takes `process` whole, reads a member of it outside a short list, or names `node:process`, a `FERO_` variable or a `fero.opt` file.
### 5.8 Batches

A **batch** is several changes to one partition, judged as one: all of them land in one log entry, or none does (`writer-judging.6`). A client sends one with `f.batch(writes, opts)`, `f` being its handle on a resource, and a handler with `ctx.batch(writes, opts)`.

The judge's steps are in the kernel's [DESIGN 2.5](../crates/kernel/DESIGN.md), "Batches". The client's half is [client DESIGN 2.25](../client/DESIGN.md), the handler's [server DESIGN 2.9](../server/DESIGN.md), "A handler's batch".

Words used here, in 5.9 and in 5.10, beside those of "Before you read":
- **The open batch** is another thing than a user's batch: the log entry the leader is filling, at most 1 MiB. "An empty batch" below is that entry with nothing in it yet.
- **A write's most** is the most bytes its records can add to the open batch, reckoned before it is judged (`reckon.rs`): its change's bytes and 52 more a record.
- **An own ask** is a write a running handler sends as a client would, in a stream of the run: one to a row of another group. Its writes to its own group's rows go down to the kernel in a hand-in (SHAPES 10.2).
- **Left out**: the judge logs nothing. A client hears `bad-shape` on a first send, and nothing on a resend.

**The picks.**
1. **A client's batch is one ask** (SHAPES 7.5 field 13): kind 1, a count of 2 or more, then each write. It takes one number in its stream and every record of it carries that number, so a resend is one repeat. A batch of one item goes as a plain write, so that a single write has one form. The strict read refuses a marked write in a batch `BadMark` and a bare mark `BadCount` (`srchi-marks.15`). It gives the first write and the others' bytes beside it (`Write::next`), and Node routes the ask by the first write's slot, which every item shares.
2. **The answer** (`ANSWER` field 10): a done answer carries a list, one entry an item in the batch's order, each the item's version and, for an op, its result. Field 4 is the last item's version. A repeat is answered from its kept answer, 32 bytes, so it carries field 4 alone, and then no `Ack` has a version (7.3 item 16). The lists that wait for their commit sit in one buffer of the kernel's tail, which holds at most twice what waits.
3. **The judge, in order.** The stream check runs once, on the first item. A count that does not match the writes leaves the ask out, and items of two partitions refuse it `cross-partition` (13). Then each item is judged at the log end with the items before it: a guard on item 2 sees item 1, and two ops on one row add up.
4. **All or none.** When an item is refused or left out, all that the items before it did is put back (`whole.rs`, `Undo`): their records, the slot's sequence, what is known of each key at the log end (the last changed first), the keys noted there for the first time, and the tail rows (what waits for the commit). The batch is then answered by that item's refusal, or left out. The refused item's key is read again after the put back, so a `conflict` names the row's version as it stands.
5. **Taken.** The stream is noted once, with the last item's answer as its kept answer, and the one answer goes at the commit. A remove of nothing inside a batch is logged as it is alone (`judged-writes.4`), and its version is the row's as it stands.
6. **Sizes** (`links.4`, `writer-judging.8`). A batch is reckoned whole before any item is judged: the sum of each write's most, 8 bytes more for an op, 11 more for a ttl. One that does not fit what is left of the open batch goes whole into the next, so a batch is never split. One that could never fit an empty batch is refused `too-large` whole. A hand-in taken whole (pick 7) is refused so too, also while the batch before still waits for its place in the log.
7. **The hand-in taken whole** (SHAPES 10.2). Bit 7 of field 3 says a handler's hand-in is taken whole or not at all; the low bits stay its outcome. Field 7, a count of checks, then sits after fields 4 and 5 and before the changes. A batch has no check, so its count is 0. *Not built yet:* the kinds of check, which come with the step of 2.17. Until then a reader refuses a count above 0 `BadHand`, as it does bit 7 on group "none".
8. **The judge on a whole hand-in.** Each change is numbered and judged in the slot leader's own stream (`stream-numbers.12`), in order, with pick 4's put back.
   - Taken, each change is answered on its own at the commit, with its version and an op's result.
   - Refused, only the refused change is answered. Refused whole, `too-large` or `cross-partition`, its first change is.
   - When its batch is dropped or lost, or it comes late, each change is answered `unknown`. A refusal that was still waiting on a dropped or lost batch is also told `unknown`, and is then the only answer.
   - One that does not fit waits whole for the seal. It is never split, so Node's line, which cuts a plain hand-in and sends the rest again, never sends a part of it without bit 7.
9. **`f.batch` where it is issued** (API.md 3.6; `client/src/batch.ts`). Each item is `{ key, value }` or `{ key, remove: true }`, with `if`, and `ttl` on a row's value (5.13 pick 12). It answers `Ack[]` in the items' order, each with its item's key. An empty list answers `[]`; a list of one goes as that one write and answers one `Ack` in a list. A refusal sends nothing:
   - `bad-arg`: a list that is not an array; an item that is not a plain object, has another key, or has both or neither of `value` and `remove`; a function as a value; a merge (5.9, merges, item 1); a `ttl` on a remove; `from` in the options, since a batch takes no mark. Not built yet, so `bad-arg` too: `once` (slice 6), `timeout`, and a row item's `while`.
   - `bad-path`: an item's key that is not an array. Any other fault of a key is refused as a write's is.
   - `cross-partition`: items in two partitions (`write-surface.6`).
   - An op is taken as an item's whole value. `batch` on a lens is `no-such-method`, and its hint names `f.batch`.
   - A batch the leader refuses rejects with one `FeroError`, the item's code and `current`, and no `key` (pick 12). An answer whose list is not one version an item is a link fault, and the batch goes again.
   - The hints are in the code, the owner's to reword (7.3 item 18).
10. **`field-ttl` where it is issued** (`field-records.2`): `ttl` or `while` on a field write, a field item of a batch included, is refused `field-ttl` on a client and in a handler, before it is looked at as not built. The leader's half is 5.13 pick 9.
11. **A handler's batch**: `ctx.batch(writes, opts)`, checked as pick 9 says.
    - Rows of the run's own group go down in a hand-in of their own, taken whole, outcome 0, also for a list of one. Writes made before it go in the hand-in before it and later ones after it, so all keep their order.
    - In a root call's run, which has no group of its own, or for rows of another group, the batch goes as an own ask (pick 1).
    - A refused change rejects the batch with that item's key. `unknown` rejects it with no key, since no item is to blame. The run then takes the other changes' `unknown`, which the kernel gives in the same step (SHELL 2.15).
12. **Naming a client's refused item: not built yet**, and what the error says is the owner's (7.3 item 15). `ANSWER` would gain a last field, the refused item's place as a `varint`, with flag bit 4 (SHAPES 11.11's growth rule). The kernel would give the place beside the refusal, and `route.rs` (`answers`, `said`) would write it. It takes the next free number: 13 is now the home incarnation's in SHAPES 7.5.
13. **A merge** (`field-records.1`): `op.merge(fields)` on a row's lens is op kind 5 (SHAPES 7.5 field 16), its operand the change's value, an object. On a row there that is an object, the judge logs one field set a key of the operand, each at the path `[key]`, in one entry, all or none by pick 4. On a row not there it logs the operand as the whole row, one record. On any other value it is `conflict`, as an op on what it does not work on. 5.9 has the rest.
14. **A merge's size** counts every record it makes (5.9, merges, item 3). One that could never fit an empty batch is refused `too-large`.
15. **A merge's answer** is its last record's version, with no `value`: its result would be the whole row after it, which no ask bounds. The owner's (7.3 item 17).

**The tests.** Other sections use the same ids, so a test's title or its file's head says whose it is.
- `crates/kernel/tests/batches.rs`: B1 all or none, and each part of the put back; B2 each item reads the ones before it; B3 the answer and its repeat; B4 a batch dropped before its commit leaves nothing (`writer-judging.11`); B5 sizes; B6 two partitions, and what is left out; B8 `writer-judging.6` and `.11` switched off turn B1 and B4 red.
- `crates/kernel/tests/hand.rs`: B7 a hand-in taken whole.
- `crates/wire/tests/messages.rs` and `hand.rs`, and the golden files: W1 the bytes of picks 1 and 7.
- `client/test/batch.test.ts`: C1 picks 1, 2 and 9; C2 pick 10.
- `server/test/run.test.ts`: S1 pick 11. `hand.test.ts` holds the hand-in's form.
- A merge's M1 is in 5.9.

### 5.9 Merges and rooms

A **merge**, `op.merge(fields)`, sets the named fields of a row and leaves the others (`field-records.1`). A **room** is all the rows under one first step, in a resource whose row keys have two steps. `room.set(rows)` replaces a room whole and `room.remove()` empties it (`room-write.1`, `.2`).

The leader turns either into plain row records, judged as a batch's items are, with 5.8 pick 4's put back. So all land in one entry or none does. The judge's half is in the kernel's [DESIGN 2.5](../crates/kernel/DESIGN.md), "Merges and room writes", the client's in [client DESIGN 2.26](../client/DESIGN.md), the handler's in [server DESIGN 2.9](../server/DESIGN.md). No app can reach a room yet (the client's room forms, item 3).

**Merges.** These add to 5.8 picks 13 to 15.
1. **What is judged.**
   - The field sets go in the order the operand's bytes hold its keys.
   - The merge's guard is judged once, on the row, before the merge is expanded. Its field sets carry none.
   - A merge is taken as an ask's one write or as a plain hand-in's change. *Not built yet:* a merge as a batch's item or in a hand-in taken whole. It is `bad-arg` where it is issued and left out at the judge, since an item has one answer and a merge makes several records (7.2 item 17).
   - A merge is a row's. On a field's lens it is `bad-arg` where it is issued, and left out at the judge.
2. **Its operand** is one plain object (its prototype `Object.prototype` or null) with a key at least, else `bad-arg`. A key that is `''` or an inherited name, such as `toString`, is `invalid-key` (`write-surface.3`), and a value that would not arrive unchanged is `unencodable`. At the judge, an operand that is not an object with a key is left out. A key `__proto__` refuses the whole merge `bad-key`, and another inherited name leaves it all out (`shape-rule.2`).
3. **Its size**: a record's most and the change's bytes, and for each key a record's most, the row key's bytes and 2 (the path's count and its step's tag). A hand-in that holds a merge is reckoned change by change, since its bytes say less than its records. The client reckons a merge the same way (5.12).
4. **No `value` in its answer**: 5.8 pick 15.
5. **Its numbers.** Every record carries the ask's stream, number and floor, as a batch's do, so a resend is one repeat. In a plain hand-in its number is its slot's next sequence, its first record's (`stream-numbers.12`).
6. **What it works on.** The judge's read of a value at the log end tells an object from the rest. A merge works on an object alone, and any other op on one is `conflict`.

The judge reads the row once for the whole merge (5.12), and a copy applies its records in one pass (5.14).

**The room write's ask and bytes** (SHAPES 7.5, "A room write").
- It is an ask of one write whose more-flags byte is exactly bit 6 (0x40). The bit is the ask's alone: the records are plain row records, so a record's bit 6 stays free.
- `room.set(rows)` is an update of the room's one step, its value an object: each own key is a row's key, its value the row. `room.remove()` is a remove of that step. Neither has a guard, a field path or an `at`.
- Any other form is refused `BadRoom`, a room write in a batch or in a hand-in among them. As on any write, a row key of no step is `EmptyKey` and a more-flags byte that is not drawn, bits 5 and 6 together among them, is `BadKind`.
- The object of the rows is one value and counts as one level of nesting. So a row given in `room.set` nests at most 59 deep, where the same row written alone nests 60. Past that it is `unencodable` on a client and in a handler, and `TooDeep` at the strict read. Taking 60 would move SHAPES 1's limit for this write alone (7.3 item 21).

**How the leader finds the rows it holds in the room** (`room-write.1`). It walks every row of the group's store, then every key judged that the store does not hold yet (the overlay). A row of the room is a key of exactly two steps whose first is the room's, there at the log end. So a row that is judged and not yet committed counts, and one whose remove is judged does not. The second step is compared with the given rows' keys by its bytes, as text: a client writes every number step as text (`write-surface.1`). The walk costs every row of the group, not of the room, since no index goes from a partition to its rows: 7.2 item 18, owed before a room write is timed. A plain write pays nothing for it.

**The order of the records.** First a set for each row given, in the order the value's bytes hold them. Then a remove for each row held and not given, in the walk's order. All are in the room's slot, carry the ask's stream, number and floor, and go in one entry. A room write that makes no record (`room.remove()` or `room.set({})` on an empty room) logs one outcome record, as a remove of nothing does (`judged-writes.4`), so its stream's mark commits with a record.

**Sizes.**
- Before the judge, the asks' loop reckons the sets: for each row given a record's most, its key's bytes and its value, and one record's most more for the outcome record (`links.4`). Each remove is reckoned as it is made.
- A room write whose records could never fit one empty batch is refused `room-too-large` (12) whole, none of its rows logged (`room-write.2`). As with any refusal, a first send's leaves no record and a resend's is logged. One that fits only an empty batch, while the open batch holds records, is put back, waits for the seal and is judged again whole, its walk made again.
- Where it is issued, a `room.set` whose ask would pass one frame (4 MiB) is `room-too-large`, nothing sent. Between 1 MiB and one frame only the leader refuses it, since only it knows the rows to remove. The client could reckon the sets alone; that check is not built.
- The rule and its words, "one batch", 1 MiB, are the owner's to settle (7.3 item 3), built in the plainest form. The hint: "Write a smaller room: a room write must fit one batch."

**The answers** (API.md 3.4 and 6).
- A room write taken is answered done at the commit (`writer-judging.10`) with its last record's version and no `value`. Its `Ack`'s key is `[room]`. What it should carry is the owner's (7.3 item 20).
- One that made no record is answered with its outcome record's own version. That record is outcome 4 (SHAPES 5.2 field 11), not a remove of nothing's 2. A copy keeps a remove of nothing's answer as its row's version before it, and a room is no row, so with outcome 2 a resend to a new leader would be told a version no row holds. The client's codec reads outcome 4 as a remove of nothing with `room` set. Its key is the room's one step, and every reader refuses one of more steps `BadOutcome`.
- A room write refused is refused whole. A given row that is `undefined` is `unencodable` (2) at the leader too. The judge reads no name in a row's key, so only the client refuses an inherited name there.

**Marks** (`srchi-marks.15`, its room half). A room write takes no mark: `from` on one is `bad-arg` where it is issued, on a client and in a handler, and the strict read refuses a marked one `BadMark`.

**The client's room forms** (`write-surface.5`, its room half; `client/src/room.ts`).
1. **`room.set(rows, opts)` and `room.remove(opts)`** on a room's lens, each one ask, checked and encoded once where it is issued (`write-surface.2`), and answered one `Ack`. A refusal sends nothing:
   - `rows` is a plain object; a lens, an array, an op, null or anything else is `bad-arg`. A key that is `''` or an inherited name is `invalid-key`. A row that would not arrive unchanged, `undefined` among them, is `unencodable`. An op as a row or inside one is `bad-arg`.
   - `if`, `ttl`, `while` and `from` are `bad-arg`, since a room write takes none. `once` and `timeout` are `bad-arg`, not built yet.
2. **Every other way to write a whole room is `bad-path`** where it is issued, on a client and in a handler: an assignment (it throws), `delete`, `f.set([room], v)`, `f.remove([room])`, and a batch's item at a room's key. The check is one site, `keyAtIssue`, where every key is checked. Its hint: "Write a room with room.set(rows) or room.remove(): a room is replaced or emptied whole." (7.3 item 21). A write of a row in the room, or of a field, goes as any write.
3. **No user resource is held at depth 2 yet**, so no app reaches a room. `depthOf` gives 1 for every user resource. It also reads `DEEP`, a list of names that only tests fill and the package does not export. A client will learn a resource's depth from slice 2's settings record (`data-store.6`), and no step of section 6 builds that (7.2 item 19, 7.3 item 22).
4. **A handler's room write** is checked as a client's and goes as an own ask in the run's stream. A hand-in cannot carry it, since its removes are known only once the judge reads the room.
   - *On a room of the run's own group* it is refused `bad-arg`, nothing sent (`ROOM_OWN` in `server/run.ts`; 7.3 item 21). The run's row writes go down in its hand-in, so the two could land in another order than made, and `room.set` could remove a row written after it, against API.md 3.4. *Not built yet:* the order kept, which comes with the step of 2.17 (7.2 item 20).
   - *On a room of another group, or in a root call's run*, it goes. The run's writes to that room's rows are own asks too, in the same stream and slot, numbered as they are made, so the leader takes them in order.
   - A handler's merge is an op, so it goes in the hand-in as any op does.

**Room and copies in the kernel.** A merge and a room write make no heap block once warm: their records' keys, the given rows' steps, where each sits, and the keys to remove live in four buffers the group keeps (kernel DESIGN 5.5, CP1). Each value is copied once, from the ask into the batch. Only a record's key is put together in the judge's own room first, so its bytes are copied twice (CP2; 7.3 item 23).

**The tests.**
- `crates/kernel/tests/expand.rs`: M1 a merge on an object, on a missing row and on any other value, all or none, its size, its guard and its read at the log end; R1 `room.set`; R2 `room.remove()`, which rows the room holds, and a room write that makes no record, resent to each kind of copy; R3 all or none, and the 59 levels; R4 `room-too-large` and the wait for an empty batch; R6 a room write dropped before its commit. The rules switched off turn them red: `field-records.1` M1, `room-write.1` R1 and R2, `room-write.2` R4, `writer-judging.6` R3, `writer-judging.11` R6.
- `crates/kernel/tests/hand.rs`: a merge in a hand-in. `alloc.rs`, built with the feature `tally`: the four buffers keep their room.
- `crates/wire/tests/room.rs` and `op.rs`, and the golden files: W2 the bytes and each refusal.
- `client/test/room.test.ts`: C3 the two forms, their answers and refusals; R5 every other way is `bad-path`. `op.test.ts`: C3 `op.merge`.
- `server/test/run.test.ts`: S2 a handler's merge in its hand-in, and its room writes to its own group and to another.

### 5.10 Sizes, set(fn) and the write queue

What a client checks before it sends a write, beside the key and the value: its size, the root, a full queue, and a resource written only through its methods; and `set(fn)`, a read and a guarded write. The client's half is [client DESIGN 2.3](../client/DESIGN.md) and 2.27.

**The picks.**
1. **`too-large` where it is issued** (`write-surface.4`, its record half; `client/src/size.ts`). The client refuses what the kernel could never fit in an empty batch. That is a write whose change's bytes and a record's most (52), with 8 more for an op and 11 for a ttl, pass an empty batch's room: 2^20 bytes less 55, the batch's head and checksum. A batch sums its items (5.8 pick 6), and a merge counts its records (5.9, merges, item 3).
   - The change is measured only when the item's bytes are near the bound, so a small write pays nothing.
   - A handler's write is checked by the same code. The frame's cap, 4 MiB, is checked after it, for an ask whose resource name is long.
   - *Not built yet:* the row half, 64 MiB. A client cannot know how large a field write makes a row it may not hold, so the judge makes the check (5.16 pick 5).
2. **The root** (`write-surface.5`, its root half). A write at the root, in any form (`f.set([], v)`, `f.remove([])`, `f.data.set(v)`, `f.data.remove()`, a `set(fn)`, a batch's item of key `[]`), is `bad-path`, nothing sent. The hint names the ways: each row or room on its own, or `fero.drop(name)` for the whole resource, which it says is not built yet (2.13).
3. **`set(fn)` on a row** (`write-surface.7`; `client/src/setfn.ts`): `lens.set(fn)` or `f.set(path, fn)`.
   - Each try reads the row and its version as `get({ version: true })` does and calls `fn` with the frozen row, or `undefined` when there is none. It writes what `fn` gives as a `set` would, an op included, with `if: { version }` of what it read, or `if: { absent: true }` when it read no row.
   - When `fn` gives `undefined`, nothing is written and the handle answers `undefined`. Else it answers the write's `Ack`, at the commit only.
   - A `conflict` reads and calls again. The eighth rejects the handle as it came (`TRIES`). Any other refusal, or a throw from `fn`, rejects it at once.
   - What `fn` gives may not be a function (`bad-arg`) or a promise (`unencodable`: `fn` cannot be async). A promise that then rejects goes to the fault printer, or it would stop a Node process.
   - A read after a `conflict` is made in a later microtask, once the whole frame is folded, never inside the fold.
4. **`set(fn)` on a field** (`write-surface.8`) guards by the field, not by the row's version, so a write to a sibling field does not make it try again. It sends `if: { equals: now }` of the value it read (5.11), or `if: { absent: true }` on the field when it read `undefined`. On a missing row the leader then refuses it `absent-row`, as any field write.
5. **The wait before a retry** (`write-surface.9`). Where a selection here holds the row, the next read waits until its fold has passed the version the `conflict` named, and then reads the store. Elsewhere it is a one-time read, whose floor is already at or past that version, since a refusal's `current` counts as seen (`positions.2`). A destroy of its handle ends a waiting `set(fn)` `destroyed`.
6. **`set(fn)`'s options.** It takes no mark, so `from` is `bad-arg` (`srchi-marks.15`), and it makes its own guard, so `if` is `bad-arg`. On a field, `ttl` and `while` are `field-ttl`. On a row they are `bad-arg`, not built yet, and so are `once` and `timeout`.
7. **The forms.** An assignment of a function is a `set(fn)` with no answer: a refusal where it is issued throws, and what ends it later goes to the fault printer as one line (`fault.1`), since no one holds its handle. A batch's item whose value is a function is `bad-arg`. *Not built yet:* `set(fn)` in a handler, whose reads come with methods in full (2.7), and on a server's own line. Both are `bad-arg`.
8. **The queue's limit** (`write-surface.12`; `client/src/queue.ts`). A client holds at most 512 app writes not yet answered, and at most 64 MiB (2^26) of their encoded bytes. Past either, a write is refused `backpressure` where it is issued, nothing sent and no number taken: a verb's handle rejects, an assignment throws. Its `retryAfter` is 50 ms, the client's own wait after a not-now refusal.
   - It counts a set, a remove, a touch, an assignment, an op, a batch or a room write as one each, and each write of a `set(fn)`. Any end frees its place, a refusal or a timeout too.
   - A `set(fn)` is checked before its first read, its bytes counted as none, and each of its writes again.
   - Never counted: a deriver's marked write and bare mark, which will wait instead (`srchi-marks.13`, 2.3), the lease's writes, calls, and a server's own asks.
   - *Not built yet:* the grant of 2.3. It joins this limit when credits are built, and `admission-credits.4`'s marker goes there with it.
9. **`methods-only` on the client** (`write-surface.14`, `.15`). While a resource's method table is known and not empty (`Resource.methods`), a client's plain write in any form is refused `methods-only`, and so is a bare mark, nothing sent. The hint lists the methods. A call and a read go. A server's own asks are not checked. *Not built yet:* the open's answer that brings the table (`methods.6`, 2.7), so no live client learns one and the check fires only in tests; and a claim, which will go through the bare mark's check.
10. **`methods-only` by the server that receives the write: not built yet** (7.2 item 22). The plan:
    - (a) SHAPES 10.1's open call carries the resource's method names, written by `server/line.ts` and read by `crates/kernel/src/line.rs`, and Node keeps them on its resource.
    - (b) In `route.rs`'s `ask`, between its steps 2 and 3, an ask that is not a call, on a client's link, for a resource with a table, is answered `methods-only` (20) at once by `answer_code`, with field 12 when it is owed. No record is written, so the number is a hole on the client (`client-sessions.7`). It is never forwarded, so a follower refuses it as the leader would. The site carries `write-surface.14`, and `.15` for a bare mark.
    - (c) `route.rs`'s `put_check` writes the table into the check's answer (field 12 part 4) once its bytes are drawn, so the client fills `Resource.methods`.
    - (d) The world's `methods` configuration writes `totals` plainly, so its scenario and its kept lines move with (b).
11. **The order of the checks at issue**: `destroyed`, `methods-only`, then the options, guard, op and key, then `unencodable` and `too-large`, and `backpressure` last, since it counts the encoded bytes.

The hints of picks 1 to 9 and the 50 ms are the owner's to reword (7.3 item 19).

**The tests.**
- `client/test/size.test.ts` and `server/test/run.test.ts`: W1 the bound of pick 1, one byte either side.
- `client/test/issue.test.ts`: W2 the root; M1 `methods-only`.
- `client/test/setfn.test.ts`: F1 a row that changes under it; F2 giving up after 8; F3 nothing written, and a missing row; F4 a field; F5 the wait, and a destroy during it; F6 the options; F7 the forms, a throw and a promise.
- `client/test/queue.test.ts`: Q1 the two limits, what counts, and each end that frees a place.
- `client/test/room.test.ts` holds a room write to Q1's and M1's rules too.
### 5.11 equals

`if: { equals: v }` lets a write land only if what is there now is deeply `v`: the row's value on a row's lens (`judged-writes.1`), the field's on a field's (`field-guards.1`). The leader compares at the log end, in Rust, with no JavaScript. A field's `set(fn)` sends the same guard by itself (`write-surface.8`). What a user is told is in [client/DESIGN.md](../client/DESIGN.md) 2.23 and 2.27, and the judge's table of guards in [crates/kernel/DESIGN.md](../crates/kernel/DESIGN.md) 2.5.

**The compare.** `wire::value::equals_in(a, b, keys)` compares two values. Each has been through the strict read, the one that checks a value's every byte: the operand with its ask, the row when it was written. `equals(a, b)` is the same compare for a caller that keeps no buffer: the bench and the tests.
- *What is equal.* Two objects with the same fields in any order, at any depth. A field that holds `undefined` is a field, so `{ a: undefined }` is not `{}`. A scalar is compared by its bytes, since each value has one legal form (SHAPES 4). So NaN equals NaN, and -0 is not 0.
- *How it walks.* It walks two objects in step while their keys keep the same order, so such values pay nothing more. At the first key out of step it reads `b`'s fields left, with all below them, once into the room, a member for each key that says where the key and its value sit. Then it walks `a`'s fields left once and looks each key up there: one by one in up to 16 keys, by halves in a sorted list past that.
- *Why so.* A value once found is never walked again. A lookup that steps past `b`'s values by walking them costs a deep row one walk of its rest at every level.
- *A key named twice.* A member found is taken, and a key that finds it taken equals nothing. So bytes that name a key twice equal nothing a strict read takes.

**The room** is the buffer the members are kept in (`Keys`, which the strict read uses too). Its caller keeps it between calls, so a compare in a warm room makes no heap call.
- A member is 16 bytes, and past 16 keys in one object its place in the sorted list is 16 more. An array's items keep no member, since they are in order and are walked in step. So the room follows the keys out of step, not the length of an array.
- A kernel group has one such room. After a compare that left more than 64 KiB there (`COMPARED_KEPT` in `end_value.rs`, about 2,000 keys out of step), the judge gives the blocks back (`Keys::give_back_past`), so one large compare does not hold them for the group's life. A count that only test builds keep, `compares_given_back`, shows each one. The size is the builder's, and no user meets it: a compare of any size runs.

**The bar** (the owner's, V5-70).
1. *What it asks.* `equals` takes at most 5 times the strict read of one of the two values. It must hold on every case below, for the equal pair and the unequal one, with a warm room (`equals_in`, as the judge calls it) and with none (`equals`): 36 readings.
2. *The cases.* In each, `b` is `a` with every object's keys in reverse order, so they are out of step at every level.
   - F17, F64, F300 and F10000: one flat object of that many keys, `k0`, `k1` and on, each holding its number.
   - D2, D8, D30 and D60: objects nested that deep, with four keys a level: `n`, `s`, `t` and `next`, which holds the level below. 60 is as deep as a value may be.
   - W8: 8 deep, with 64 keys a level.
   - The unequal pair is `a` against `b` with the field `a` lists last at the innermost level one less. So the difference is met last, and the lengths are the same.
3. *The reading.* The compare and the strict read of the second value, in its own warm room, are timed in turn, their order swapped each round. A block is `max(20, 2,000,000 / k)` calls, `k` the keys in all of the value's objects. The reading is the median of 15 rounds' ratios. The bench [perf/kernel-vs-best](../perf/kernel-vs-best/README.md) prints a line for each. `crates/wire/tests/equals_time.rs` reads the same for `wire` alone (ignored in the suite; its head has the command), and also times arrays below a key out of step, which have no bar.
4. *The verdict.* On the cloud box all 36 lines are met, from 1.20 to 2.21 times *(measured, provisional: V5-41)*. The owner's laptop judges the bar and has not read it yet (kernel DESIGN 5.6).

**The guard's picks.**
1. *Where it is judged*: beside the other guards, at the log end, after `absent-row` (kernel DESIGN 2.5). A guard that fails is `conflict` with the row's version there. It is final: a first send leaves no record, and a resend is logged.
2. *On a row*: the operand against the row's value at the log end, whether that is applied, sealed or still in the open batch. A row not there reads `undefined`, as `get()` gives it, so only `{ equals: undefined }` passes there. A remove guarded so removes nothing.
3. *On a field*: the operand against what JavaScript reads at the path. A field the row lacks reads `undefined`, so `{ equals: undefined }` passes exactly where `{ absent: true }` does. A part of a text or of bytes (a `length`, a unit, a byte) is compared as `Object.is` does. A name that a prototype holds never equals. On a row not there, a field write is `absent-row` first, and a field remove reads `undefined`.
4. *One read* (5.6 pick 1). The judge reads the log end once for every rule. A row's `equals` widens that read to the whole value; a plain write still reads no value.
5. *Every way a write comes* goes through this one path: a plain write, a write with an op (the guard first, then the op), a merge (once, on the whole row), a batch's item, a handler's change, and a deriver's marked write, whose refusal is logged on every copy (`srchi-marks.6`). A room write takes no guard (5.9).

**The client's picks.**
1. *`if: { equals: v }`* goes as guard kind 2 with `v` as a value, `undefined` among them. It works on a row's lens, a field's lens, a batch's item and a handler's write (`guardOf` in `client/src/write.ts`, shared by all). `v` is encoded once, with the write; a `v` the codec refuses makes the write `unencodable`, and nothing is sent. An `if` with two keys is `bad-arg`. The hint of an `if` not built names the five that are, in words that are the owner's to change (7.3 item 19).
2. *`set(fn)` on a field* (`write-surface.8`) guards by the field: `equals` of the value it read, or `absent` when it read `undefined`. It never guards by the row's version, since a write to another field of the row would then make it try again. After a `conflict` it reads and calls `fn` again, as on a row (5.10).

**The guard's speed** has no bar. `crates/kernel/tests/guard_time.rs` reads what the guard adds to a write, timed or counted (ignored in the suite; its head says how).
- A plain write must not pay for it. The judge takes the operand inside the read's branch, which a plain write never enters. Taken before the branch, it cost every plain write 19 instructions a record; inside it, 2 *(counted)*.
- Two savings are not tried. Past 16 keys the operand's keys are sorted twice, by the ask's strict read and again by the compare. And a compare with only a few keys out of step still pays to set up the room.

**What waits.** `set(fn)` in a handler is not built yet: it is `bad-arg` until a handler can read (A9).

**The tests of the compare**, in `crates/wire/tests/value.rs` but for E3. The cases of the bar and the seeded deep pairs are in `tests/equals_common/`.
- E1: seeded deep values, floats among them, against a reference, both ways round and in both forms.
- E2: a warm room does not grow. E5: an array's items keep no member. E6: the blocks go back past a size, looked at only when they grew.
- E3 (`src/value.rs`): on every case, a compare steps over at most twice the bytes the two values hold. Every reader of `wire` adds to this count, not the compare itself, so a walk outside it shows too. This is the pin V5-70 asks for on the walks a deep row costs.
- E4: bytes that do not parse, or that name a key twice.
- A loose pin runs on every box: `equals` stays under 50 times the strict read on a wide row.
- The kernel's side of the give-back: `a_large_equals_compare_gives_its_room_back` in `crates/kernel/tests/alloc.rs`.

**The tests of the guard and the client.**
- `crates/kernel/tests/values.rs`: Q1, a row's `equals` wherever its records sit; Q2, a field's; Q3, a row not there; Q4, an op and a marked write. V10 holds what stays left out. V11 switches `judged-writes.1` off, which turns Q1 red, and `field-guards.1`, which turns Q2 red.
- Q4 goes on in `tests/batches.rs` (a batch's item) and `tests/hand.rs` (a handler's change, alone and in a hand-in taken whole). `tests/expand.rs` holds a merge's guard (M1).
- `client/test/guard.test.ts`, C2: `equals` and its bytes on each lens and on a batch's item. `client/test/setfn.test.ts`, F4: a field's `set(fn)`. `server/test/run.test.ts`, S2: a handler's write.

### 5.12 The speed of merges and of a client's streams

Three items, which the code cites by number. None of them changes a rule, the bytes or what is stored.

**Item 1: a merge reads its row once, and its sets are folded in one pass.** On a row that is there, the leader turns a merge into one field set for each key it names (5.9). If each set read its row at the log end, each would first fold in the set before it, a copy of the whole row, and a merge would cost the square of its keys.
- *In the judge.* The merge reads its row once, before it is expanded: for its guard, and for whether the row is an object. Its sets are then judged with no read of their own (`given_apart` in `judge.rs`). This is safe because the row is an object and each set keeps it one. At one step on an object `shape-rule.2` and `shape-rule.3` have nothing to refuse, and a set carries no guard and no op. Names that are refused from the path alone, such as `__proto__`, are still checked for each set.
- *The next reader* must fold those sets, and the square must not move there. The walk of the log end (`Walk::fold` in `shape.rs`) takes a run, two or more field sets in a row, each at a path of one text step, on an object, and folds it in one pass with `wire::edit::set_each`. A number step is never part of a run.
- *`set_each`* gives, byte for byte, the row that `set_at` of each set in turn gives, where a refused set changes nothing. A field the row holds takes the run's last value where it sits. A new field goes at the end, in the order of the set that first adds it. The names are sorted, not hashed, so no choice of names makes it slow: it costs n log n for a run of n, and one copy of the row. On a row that is not an object it writes nothing, and the caller folds the sets one by one.
- *Its values must have been read strictly.* It does not walk a value shorter than 120 bytes to check its depth, since each level takes at least two bytes and a value nests at most 60 deep.
- *Its room* (`EachRoom`) grows to the longest run and is kept, so it makes no heap call once warm (CP1, kernel DESIGN 5.5).
- The apply folds the same run in one pass too: 5.14.

**Item 2: the client reckons a merge's size as the kernel does** (`write-surface.4`). On a row that is there a merge makes a record for each key, so its size is not its change's alone. The client counts 52 bytes (the most a record adds) and the change's bytes, and for each key of the operand 52, the row key's bytes and 2. It adds no 8 bytes for an op's result, since a merge has none. This is `merge_most` in `crates/kernel/src/reckon.rs`, and `mergeMore` in `client/src/size.ts` must stay the same sum. Then a merge is `too-large` where it is issued exactly when the leader would refuse it as never fitting a batch. A handler's merge takes the same check, since both are encoded by `encodeWrite`; a merge is never a batch's item (5.9).

**Item 3: a stream's lists of numbers are pushed to, not spliced.** A stream keeps two rising lists of numbers for each resource and slot (`client/src/stream.ts`). `add` pushes a number at or past the list's last. Numbers are made rising, so that is every number today; any other would go in where it belongs. A splice made a new array on each call, at every write.

**The tests.**
- `crates/kernel/tests/expand.rs`: S1, a merge's own step folds none of its sets, and the next read folds them as one run (the count `walk_runs`). S2, what a write reads after a merge and before its apply is the merged row, wherever the merge's records sit; the record right after a run is folded too; a number step is never in a run. W1, a merge at the bound is taken, and one byte past it is `too-large`.
- `crates/wire/tests/edit.rs`: S3, `set_each` against `set_at` one set at a time, on seeded runs and by hand. The warm rooms are held by `tests/alloc.rs` in `wire` and in the kernel.
- W1 on the client is in `client/test/size.test.ts`, and for a handler in `server/test/run.test.ts`.
- `client/test/stream-model.test.ts`: N1, a stream's open numbers, number before and floor against a plain model of its lists.
### 5.13 ttl, touch and expiry

A row may have an **end**: a time past which fero removes it. `set(v, { ttl: '30s' })` on a row gives it one, and `touch({ ttl: '30s' })` moves it and keeps the value. Past the end, the group's leader logs an **expiry**, a record that removes the row, so every copy drops it at the same place in the log (`writer-time.4`, `.5`). Ends are in **writer time**, the time the leader stamps each batch with (`writer-time.3`), so no client's clock counts.

The bytes are in [SHAPES.md](SHAPES.md) 5.2, 7.5 and 10.2; the judge's and the seal's order in the kernel page ([DESIGN](../crates/kernel/DESIGN.md) 2.5, "Rows with an end"); the client's forms in the client page ([DESIGN](../client/DESIGN.md) 2.29). The kernel's code is `expiry.rs`.

**The picks.**

1. **From a ttl to an end.** The ask carries a length in milliseconds, since a client cannot know writer time, and the leader stamps the end: W + ttl. **W** is the largest writer time of this term's steps on the group: Node sets it before it hands the group writes to judge (`Group::clocked`), and each seal sets it, an empty batch's included. So it never goes back in a term.
   - Before the first of these there is no W. Then a write with a ttl, a touch, and an `expired` guard on a row that has an end are refused `retry`, which the client sends again by itself. Through Node there always is one.
   - W is the time of the step that judges the write, but while the batch before waits for its place in the log: then W stays as it was. A row may go that long before its ttl has passed since its write reached the leader. Whether that wait stands is the owner's (7.3 item 24).
   - A batch's stamp can be below W, when Node's clock goes back after an empty seal. A row in it lives longer than its ttl from the stamp, never shorter.
2. **When a row goes.** At each seal the leader works out the time T, sets W from it, and then logs an expiry for each row whose end is below T; a row whose end is T stays. The earliest end goes first, while each record fits what is left of the batch (`links.4`), and the rest wait for the next seal. The batch is then sealed with the expiries in it. A copy that does not lead, or whose batch before still waits for its place in the log, makes none.
3. **The expiry record** (record kind 3) has one form: the remove of a whole row, with no `at`, no mark and no more flags, then a reason byte: 1 `ttl`, 2 `max`, 3 `where`, 4 `session` (API 3.10's words). Only `ttl` is written today. It goes in the slot leader's own stream, its number and floor its slot sequence (`stream-numbers.12`), and it makes no answer. `wire` and the client's codec read it as the remove it is, with its reason, and refuse every other form by name.
4. **Each copy keeps a row's end with the row.** A whole-row set's record holds the end (field 12), and the apply takes it from there. Two bits of the place's word 4 say that the row has an end, as applied and at the log end. The ends themselves sit in a side table by the row's place. A key judged but not yet applied has no place; its end sits in a second table, by its overlay id, and moves to the place with it. So a row with no end costs no byte, and a plain write on it no more than a test of a bit. An end kept in the overlay's own rows made each of them larger, and plain writes paid for it.
5. **The leader's ends in order of time** are a binary heap of (end, row) pairs. A moved or dropped end leaves its old pair, which is skipped when popped. The heap is made again from the live ends once it holds more than twice as many pairs as live ends, plus 64. It is built when the copy starts to lead, from the applied ends and the log's tail, built again when Raft drops a batch (`writer-judging.11`), and let go when the copy leads no more. A timing wheel would save little, since the kernel looks at ends only at a seal, and it needs a resolution and a list for far ends.
6. **What moves an end**, judged at the log end:

   | Write | The row's end |
   |---|---|
   | a whole-row set, or an op on a whole row, with a ttl | W + ttl |
   | the same with no ttl, a row of a `room.set` too | none: a set replaces the row whole |
   | a touch | W + its ttl |
   | a field write, or a merge on a row that is there | as it was |
   | a whole remove, an expiry | none |
   | a refusal, a remove of nothing, a bare mark | as it was |

   A batch that is refused puts back each end its items moved (`writer-judging.6`).
7. **`touch`** (`judged-writes.5`) is an ask's op of kind 6 with a ttl and no operand, on a whole row. The leader judges its stream, key and guard as any write's, and refuses it `absent-row` on a row not there. Taken, it logs a whole-row set of the row's value at the log end, with the new end. So no copy learns a new kind of record. The answer has the version and no value.
   - Its record is measured once the value is read: `too-large` when no batch could hold it (`writer-judging.8`; the owner's, 7.3 item 25), `retry` when it does not fit what is left of the open batch.
   - The value is copied twice, into the judge's room and then into the batch, since it may sit in the very batch the record is written into.
   - A touch is never one of several in a batch, nor a handler's change: a hand-in is measured before any row is read (7.2 item 28). Each is `BadOp` where it is read.
   - `touch()` with no ttl would keep the length the row was given, which no record holds. The client refuses it `bad-arg`, and the judge leaves it out (7.3 item 26).
8. **The ask's bytes.** Bit 0 of a write's more-flags byte says a ttl follows the guard (field 20), before an op: a `varint` from 1 to 2^53 − 1, so a client's number is exact. Any other number, or a ttl on a remove, on an insert or with `at`, is `BadTtl`. The legal more-flags bytes are 0x01, 0x20, 0x21 and 0x40, and any other is `BadKind`. A handler's change carries a ttl the same way.
   - A record with a ttl is at most 11 bytes longer: its more-flags byte and an end of at most 10. The kernel and the client each add `TTL_MORE` for it, for a single write, a batch's item and a handler's change, so the client's `too-large` is the leader's.
9. **A ttl on a field is refused `field-ttl`** (`field-records.2`): on a field write, a field's op, a field item of a batch, and any merge, since a merge writes fields. The bytes can carry one so that the leader can refuse it by name, right after the key's check and from the ask alone. The refusal is final, and logged on a resend. The client refuses the same where the write is issued, and a `while` on a field with it.
10. **The `expired` guard** (`judged-writes.1`) reads the row's end at the log end. It passes on a row not there, and on a row whose end is below W but whose expiry is not logged yet. A row there with no end, or with an end not passed, is `conflict` with the row's version. On a field write it still reads the row's end; a field write on a row not there is `absent-row` before any guard.
11. **The reason a row went.** The client folds an expiry as any whole remove, so a subscription, its diff and a commit show the row gone. The codec keeps the reason, but nothing shows it yet: `changes()` will (2.4).
12. **What an app writes.** `set(v, { ttl })` on a row's lens and in the array form, a batch's row item's `ttl`, and a handler's `set` and batch item (`server/run.ts`). `touch({ ttl, if })` on a row's lens, or `f.touch([key], opts)`. `if: { expired: true }` on any write that takes an `if`.
    - A ttl is a `Duration`: a number of milliseconds, or a text of a number and `ms`, `s`, `m`, `h` or `d`, in small letters. It is rounded up to a whole millisecond, and must then be 1 to 2^53 − 1; else `bad-arg`, and nothing is sent.
    - The number in the text is any that `Number()` reads, since the type `${number}` lets each through: `'1e3s'`, `'.5s'`, `'+1s'`, `'0x10s'`. A decimal is read exactly from its digits, so `'2.007s'` is 2,007 ms, where a float's product gives 2,008.
    - A ttl on a remove and on `set(fn)` is `bad-arg`. A touch on a field is `bad-path`; with a `lease`, with a deriver's `from`, or in a handler it is `bad-arg`. A row's `while`, and `once` and `timeout`, stay `bad-arg`: not built yet.

**A quiet group.** Rows go at a seal, and at a step's end Node seals only the groups the step touched, so that quiet groups cost a write nothing ([SHELL.md](SHELL.md) 2.15). So a group that takes no write needs a wake. Each Node keeps one heap of them, pairs of an end and a resource (`Node::wakes`).
- A group owes Node its earliest end when an end goes below every other in its heap, when its heap is built, and when its last wake passed (`Expiry::owes`). Its next seal pushes that end (`Node::wake_push`).
- At each step's end, before the seals, Node pops each wake below the step's writer time and counts its resource as touched (`Node::woken`). The seal then makes the expiries. A wake whose end has moved since costs one empty seal.
- Past its room, the heap keeps each resource's least wake alone. That is enough, since a wake that passes makes every group of its resource owe again.
- A plain write never reaches the flag. A wake kept beside each group in Node's own holder made every write dearer, and sealing every group at each tick would bring back the walk over quiet groups.
- With the feature `tally`, Node checks at each step's end that no group it passed over holds a row past its end (`Node::none_missed`).

**What a ttl costs.** A plain write may cost at most 5 instructions more than before a step (V5-70 item 3; V5-73).
- So a ttl's work sits off its path. The judge's ttl arm is a const parameter of `judge_one`, and the apply's work on an end is one cold call behind one test of word 4. `apply_rows` makes its `Rows` once a batch. `Window::save`, `Window::notice` and `Overlay::trim` are kept inline by hand: the compiler took them out of line as the code around them grew, and every plain write paid.
- Slice 4's ttl step missed the line all the same. An ask in `Group::step` and a record cost 171.33 and 46.03 instructions more as built, 23.82 and 4.10 more with one codegen unit, and 7.51 more and 9.93 fewer with link-time optimisation *(counted)*. What ships is built the last way, and the step stands at those counts (V5-73).
- `crates/kernel/tests/ttl_time.rs`, run by hand, reads the writes that have a ttl. Its lines are the builder's, not promises to users, and all were met. What a ttl adds to a set, with 10^5 other ends, is at most 2 times what it adds with 10^3. A touch costs at most 3 times a set with a ttl. An expiry costs, a row, at most 2 times as much for 100,000 rows as for 1,000, and for 1,000 at most 3 times a plain remove. The end tables hold at most 128 bytes a row with an end on the leader, and 64 on a follower.

**Not built yet.**
- `touch()` with no ttl (7.3 item 26) and a handler's touch (7.2 item 28).
- Leases and their touch, `while: 'session'`, and what makes the reasons `max`, `where` and `session` (section 6, A3 and A9). `changes()` with its `reason` (2.4).
- *A thread that parks.* Once a thread whose groups are all quiet stops ticking ([HEAL.md](HEAL.md) 2.9), its earliest wake must be one of the times it wakes for, or its rows never expire. Owed at the step that builds the park (HEAL's G11).

**Tests.** The test world writes no ttl yet; 5.1 plans its `ttl` monitor.
- `crates/wire/tests/ttl.rs` and the golden files: **T1** a ttl and a touch read back field for field; **T2** each wrong form refused by name; **T3** a record with an end, and an expiry. `sim`'s plain codec reads the same golden files.
- `crates/kernel/tests/ttl.rs`, each marker's bite in it too: **L1** an end is W + ttl, and W never goes back; **L2** a row goes at the first seal past its end; **L3** what moves an end; **L4** `retry` while the term has no W; **L5** the heap when a copy starts to lead, leads no more or drops a batch; **L6** a batch put back; **L7** many ends go by the batch's cap, and a ttl's 11 bytes at that cap; **L8** `touch`; **L9** `expired`; **L10** `field-ttl`; **L11** a key with no place yet keeps its end; **L12** the heap's bound; **L13** seeded runs against a plain model; **L14** rows with no end hold no table byte.
- `crates/kernel/tests/nodes/route.rs`: a quiet group's row goes at the first tick past its end, and a ttl set there counts from its write; also after a follower gains and after a copy leads again; the wakes of two groups, and their heap made again.
- The client: **C1** (`ttl.test.ts`, `size.test.ts`) a ttl's forms, its refusals and its 11 bytes; **C2** (`ttl.test.ts`) `touch`; **C3** (`guard.test.ts`, `batch.test.ts`) `expired`, and a batch item's ttl; **C4** (`delta.test.ts`) an expiry folded as a remove, its codec in `codec-log.test.ts`. The server: **C5** (`server/test/run.test.ts`) a handler's forms.

### 5.14 The apply of a merge's run

A merge of n keys logs n records, one field set a key (5.9). The apply folds them into the row in one pass, on every copy of the group. Folded one at a time each record copies the whole row, so a merge of n keys on a row of n keys copied about n² bytes on every copy. Every row, version, slot sequence and kept answer is what the fold of each record alone gives, and no byte of the log moves.

**The picks.**

1. **A run** is two or more records in a row in one entry, each a set of one field, at a path of exactly one text step (a number step never), all on one row that is there as applied. A room write's records are whole rows, so they make none.
   - *Where a run is looked for.* From tail rows, only in a batch a merge was judged into (`Tail::may_run`), or one the leader folded again from the log after Raft dropped a batch (`writer-judging.11`), since the log does not say. From bytes, on a follower and on a new leader for the entries of earlier terms, only in an entry with two records in a row on one key, seen by the keys' hashes. So a follower also folds field sets of separate asks in one pass, where the leader may fold them one at a time: the rows are the same.
   - Each walk is built twice, by the const parameter `RUNS`, so every other batch walks a loop with no look for a run. A look in every loop added about 6 % to the leader's apply of a one-step field write, the write that PK3 times (the kernel page's 5.6).
2. **One pass.** After the window saves its copy of the row, `fold::fold_run` reads the row once, sets every field with `wire::edit::set_each` (5.12), and writes it once. Then each record in turn gets what its own fold gives beside the row: its slot's sequence, its stream's note and kept answer, its version, the bytes flag and the log-end facts (`run_rows`, `run_bytes`, `Rows::ran`). On a row that is not an object each record is folded alone.
   - *`Rows::change` and `Rows::ran` are one law.* A step added to `change` for a field set on a row that is there must be mirrored in `ran`, or must make `Rows::can_run`, the one test of a run's start, false where it applies.
   - *A row with an end* (5.13) is such a case: each field record may move its end at the log end, which `ran` does not do. So a merge on a row with a ttl is still folded a record at a time, at the old cost. A pass that covers it waits until a reading asks for it.
3. **`set_each` says what each set did** (`EachRoom::did`), as `set_at` of each in turn would. A set that `set_at` refuses (an inherited name, a value nested too deep) changes nothing and moves no version. One that leaves its field as it was moves the version and says "same" (bit 3 of a notice). Any other moves the version.
4. **While something listens too**, a run is folded in one pass. A take hands up one notice a row, so none carries the row as it stood inside a run (V5-72; 5.15).
5. **The markers.** `fold-all.1` and `row-version.1` each have a site in `Rows::can_run`. With either off, every run is folded a record at a time, where that id's own site in the fold breaks the rule.
6. **Its room and its reads** (CP1 and CP4 of the kernel page's 5.5). The pass keeps its buffers, grown to the longest run, so a later run makes no heap call. On the leader it reads no record, and each later record's path once. On a follower a run's later records are not looked up in the key index. They are read twice, as any record is; the run's second is read once more, to see that a run starts, and on a row that is not an object each is.
   - The code of a run is cold and out of line, and `wire::edit::leaf_span` is kept inline by hand, as the window's calls are (5.13, "What a ttl costs").

**What it is held to.** A key of a merge costs the apply at most log2(n) / 8 times as many instructions at n keys as at 256, on the leader and on a follower, so it grows no faster than n log n. It is met with nothing listening. It is met with a listener too, the take counted in: at 1,024 to 8,192 keys a key reads 1.02 to 1.06 times as many instructions as at 256, against 1.25 to 1.625 *(counted)*. What V5-72 rests on: one merge that sets all 8,192 keys of a row, each to a small object `{ a, b }`, is a log entry of 401,275 bytes, and with a notice a record its listened take held 1,744,551,813 *(counted)*. A take of many big rows can still pass 4 GiB (7.2 item 30).

**Tests.**
- `crates/kernel/tests/runs.rs`: **P1** seeded entries, from bytes on a follower and from asks on a leader and a follower, against a plain model that folds each record alone. What a record notes beside its row is held to a twin copy that never folds a run (`Group::fold_runs`, with the feature `tally`). **P2** named cases: the records after a merge in its entry; sets refused or leaving the row as it was, a row removed before, a row that is a number; the bytes flag as the judge reads it; a row with an end.
- `crates/wire/tests/edit.rs`: **S3** (5.12) checks what each set did, too.
- `crates/kernel/tests/alloc.rs`: **CP1**, `merges_and_room_writes_keep_their_buffers`. Its warm-up takes a round for each merge size: a run reads its row once, so only a small merge meets a row short enough to sit in its place, and grows the buffer for it.
- `crates/kernel/tests/walls/hashes.rs` lists the reads of pick 6 (CP4).
### 5.15 One notice a row

A **notice** tells the main thread that a row changed since the last **take**, the call that gathers what changed. A take hands up one notice a row, however many records the row had (V5-72). So the take of one merge that something listens to holds its row's bytes twice, whatever its size. The bytes are SHAPES 10.3 (kind 7) and 10.6; [the kernel's page](../crates/kernel/DESIGN.md) 2.4 has the take itself. `data`'s contract says one notice a row a take too, and its listeners are told the same rows, rows before, changes and versions as from a notice a record.

1. **What a row's one notice says.** Its version and change type are those of the row's last record in the window, the time between two takes. The bits are SHAPES 10.6 field 1's.

   | The row in the window | Its notice |
   |---|---|
   | changed, by any number of records | the version and type of the last one |
   | every record left it as it was | the same, with bit 3 |
   | there at the last take, taken out by its last record | bit 5 |
   | removed, then made again | a change, as the first line |
   | made and removed | none; kind 8, the read-again item, still names it |

   While something listens, every notice also has bit 2 and the row as the last take left it, and the row as this take leaves it unless bit 3 or 5 is set.
2. **The order** is that of each row's first record in the window.
3. **Where a row's notice is.** Its place in the window's list is kept in the row's saved copy (`Saved.notice`), or, for a row made in the window, in the high half of its place's word 3, the top bit set. A record that saved or made its row in the same step adds a notice with no look (`fresh`). Any other record looks at the place kept and takes the notice there only when it names the row, so a stale place is never trusted. That is one load and one compare, with no hash. A row made and removed has its notice marked and counted, and the take drops those only when the count is not 0.
4. **The bytes are written at the take**, in one pass, so the apply copies no row for a listener. That is why a merge's run is folded in one pass whether or not something listens (5.14).

**The wake.** Node wakes the main thread for a group only while its window owes the next take a notice or a read-again item (`Window::owes`). A window whose rows were all made and removed owes nothing and wakes nothing (`main-wake.1`). It holds no change the last take missed, so a fresh point reached does not wait for a take there ([SHELL](SHELL.md) 2.15). A wake already given stands, so a take after it may give nothing. The world's `turn` monitor accepts such a take only when it let a row go.

**`row-store.4`** has two sites, both at the take. With the rule off, a take that something listens to hands up no notice, and kind 8 does not come in place of the notices of a window nothing listened to.

**The tests.** `crates/kernel/tests/notices.rs` holds N1 to N4:
- N1: seeded takes on a leader and a follower, against a plain model that folds each record alone.
- N2: each case of pick 1 by name, the order, and a row let go named in kind 8.
- N3: the take of a listened merge has one notice and the row's bytes twice.
- N4: the merges that once passed 4 GiB (7.2 item 30): one of 13,000 keys is `too-large`, the largest the judge takes (12,008) gives one notice, and one on a row of about 9 MB is taken.

`tests/runs.rs` and `tests/window.rs` fold their models' takes the same way. CP1 (`tests/alloc.rs`) holds a listened take and a take that lets notices go. `data`'s check C7 runs the same takes told both ways and holds every listener's output equal.

**The reading V5-72 rests on**, counted: the listened take of a merge of 8,192 keys was 8,192 notices and 1.7 GB, and is one notice and 425,864 bytes. A plain write stayed within the 5 instructions of V5-70. One cost is known: another record on a row that has a notice already, outside a run, reads about 40 instructions more while nothing listens.

### 5.16 Locks and fences

A **lock** is a named row a writer holds for a while; its **token** is the version of the write that took it, so a later holder's is larger. The group's leader keeps a **fence**, the highest token it has seen for each lock in each slot, and refuses `fenced` a write under a token below it (`fence-tokens.1`), so a holder that lost its lock unknowing cannot write over the next one's work. Each write taken under a lock raises the fence, which stays after the lock row is gone (`fence-tokens.2`). The lock library, `lock(name)`, is later (`lock-rows`); until then a token is any version a writer hands in. No rule, budget, bar or word a user reads moves.

The bytes are SHAPES 5.2 (more-flags bit 2, field 13) and 7.5 (guard 5); the table and the judge's order, the kernel page ([DESIGN](../crates/kernel/DESIGN.md) 2.5, "Fences").

**The picks.** Each is the builder's (V5-40).

1. **What passes.** A token equal to the fence, since a holder writes many times under one. A resend of a write that committed gets its answer, never `fenced`: a repeat is answered before any check.
2. **What raises.** Every write taken: a set or remove of a row or a field, an op, a merge, a touch, an item of a batch, a change of a hand-in, and a remove of nothing, since a deriver's bump is a fenced write that may change nothing (API.md 3.11). A refusal raises nothing. A batch or a whole hand-in refused or put back leaves every fence as it was.
3. **A marked write** refused `fenced` is logged on no copy, a resend's included: it leaves no mark, so the right writer's copy lands (V5-20 item 16). Any other `fenced` is logged as other refusals are.
4. **The client's form.** `if: { lock: l }`, `l` being `{ name, token }`: a string, and one version's text read as `if: { version }` reads one (`bad-position` else); any other form `bad-arg`. On any lens, with an op, as a batch's item and on a touch; `set(fn)` takes no `if`, and a room write no guard. `fenced` comes back with `current`, the fence; a repeat of a logged one, without. A handler's writes take the same form through the same reader (`guardOf`).
5. **7.2 item 16.** A plain field write, or a merge, whose row's size and value could pass 64 MiB is reckoned as an op's result is, `too-large` past it: one compare of sizes already read. A merge's is its row after every key.

**The tests.** `crates/kernel/tests/fences.rs`: F1, a seeded run against a model of the table, over slots, names, tokens that rise and go back, marked and plain writers, every write of pick 2, wholes put back, losses, drops and gains, on a leader and a follower, checking every answer, every record's lock and both layers after each step; F2, each case by name. `wire`'s goldens gain a record and a remove of nothing with a lock. Each red on the code before or a planted form, and with each rule off.

**The readings**, by callgrind on the fat LTO build (V5-73), against v5 before the step; lines fixed before any reading.

| Reading | Line |
|---|---|
| A plain write, `Group::step_held` an ask (`kernel-vs-best count kernel 1 40`) | within 5 of the base |
| A record at 1 and 64 writers, at a million rows and at PK2's 10,000; a follower's record | within 5 |
| A write under a lock, an ask, with 1, 1,000 and 100,000 names in the table | recorded, with its misses |
| A follower's record that carries a lock; a field write refused past the bound | recorded |

**Read:** a plain write 9,612.02 (base 9,645.28); a record 6,433.40, 6,433.25 (6,445.51, 6,445.32), and 6,284.74, 6,256.05 at PK2's rows (6,301.23, 6,272.54); a follower's 5,732.23 (5,785.14). A lock adds 1,245 to 1,424 a write and 912 to 1,155 a follower's record, misses alike; a refused field write costs 6.2 million (`fence_counts`, a test build).

## 6. Order of work

Each step has a short code, which comments, tests and other pages use.

**When code may start.** A step that needs only slice 1 (1.3) may be built beside slice 2, those that touch the kernel least first (V5-66), and its code does not wait for PERF-09's next reading on the laptop (V5-68). A step that needs slice 2, slice 3 or one of `data` 5's items waits for it.

**Built:**
- A0: this page's byte shapes and rules (sections 3 and 4).
- AV: versions on reads, and a row's `absent` and `present` (5.5).
- A1: config (5.7).
- A2, all but the row below: the log-end read, field guards and ops (5.6), batches (5.8), merges (5.9), `equals` (5.11), and their speed (5.12, 5.14).
- A3, its first parts: rooms (5.9); ttl, `touch` and expiry (5.13); locks and fences (5.16).
- A8, all but the row below: `too-large`, the root, `set(fn)`, the write queue's limit, and `methods-only` on a client (5.10).
- One notice a row a take (5.15).
- AD's first part, in `data` 5 (2.15): the commit object and versions in the diff (`data-sink.1` to `.4`), three fixes (`data-fixes.1` to `.3`) and the build id (`data-contract.1`). fero pins it in [tools/data.mjs](../tools/data.mjs).

**Not built yet:**

| Step | What is left | What turns it green | Waits on |
|---|---|---|---|
| AM | the hold in the leader's lockstep model (5.2) | its reading; six planted mistakes caught | |
| AN | the step in the same model (5.2) | its reading; ten planted mistakes caught | AM |
| AD | `data` 5's second part (2.15): the lens handle (`data-lens.1`, `.2`), path subscriptions found by key (`data-paths.1`), sources of two levels (`data-store.6`, `.7`), bytes a row (`data-store.9`), views owned by their handle (`data-views.1`), the schedule version (`data-contract.2`) | `data`'s suite and pins; fero's pin moved | |
| A2 | `shape-rule.1` (7.2 item 13); a merge as a batch's item (7.2 item 17); `op.max` and `op.min` on texts, `op.push` and `op.now` (5.6); the world's `judge` configuration (5.1) | `judge` without rooms or expiry, with `log-end`; PERF-09's per-writer reading | |
| A3 | rows tied to a session (`presence-rows.4` to `.6`); `rows: false` (`stream-rows.1`, `.2`); `touch()` with no `ttl` (7.3 item 26) | `judge` whole, with `ttl` and `room` | `judge` as A2 leaves it |
| A4 | app rules and the hold (2.2) | `rules`; the hold's planted mistakes | AM; slice 2's fold version entry and watchdog wait |
| A5 | credits and pacing (2.3) | `pace`; `credit`; PERF-11 with credits | |
| A6 | the log over a link, positions, `changes()` with a remove's `reason`, the commit object (2.4) | `log`; `log-exact` | A5 |
| A7 | reads, but for the versions of 5.5 (2.5) | the client's tables; `fresh` at a leader | A6, AD; slice 2's settings record for `open.5` |
| A8 | `methods-only` by the server that receives the write (7.2 item 22); a row past 64 MiB refused where it is issued (`write-surface.4`'s row half, 5.10); a write's `timeout` option (2.6) | the client's and the server's tables | A9's method table |
| A9 | methods in full (2.7): the method table; reads, `touch`, `set(fn)` and own-group room writes in a handler (7.2 items 20 and 28); `ctx.now()` and `ctx.id()`; the run's stream; leases. Then a method on a row or a partition as a step (2.17) | `methods` for TEST-09; J12, the server page's test of `ctx.now()` and `ctx.id()`; `steps` and `alone` | A7; for the step, A4's hold and AN |
| A10 | `f.cluster` and the memory guard (2.8) | OPS-08's test; the guard's table | A7; slice 2's write gate for `memory-guard.4` |
| A11 | the test world (2.10): the shuffle, the binding, the clock stand-ins, `types.1` | TEST-04; the clock's count named; the file of wrong lines | A9 |
| A12 | the WebSocket listener and the browser (2.11) | the listener's table; the fuzz target; the demo; fan-out over WebSocket | A5 |
| A13 | `past` and derive rows (2.12) | `past`'s law in `log-exact`; the deriver's restart | A6, AD; slice 2's snapshots |
| A14 | `fero.drop` (2.13) | `drop`; SC-13's drop clause | slice 2's home log and store |
| A15 | the debugger's recordings half (2.14) | `debug/check.mjs`; OPS-04's pin; the early tool's tests kept in `debug/` | A9 |
| A16 | the ladder and the tour (2.16) | the ladder's script ends `ok`; a browser tab live on a row | A1 to A15 |
| A17 | the slice's end: each rule's switch turns a named test red, for at least 85 % of them (section 4); the map, the simplify review | the pins on the laptop, and every earlier pin again | all |

The rest of A3 is next, then A4 and A5. A9 can be built in two halves: 2.7 first, and the step (2.17) once A4 is in. A2 and A5 need nothing of each other. A12 can run beside A6 to A9, and A15 beside A10 to A14 once A9 is done.

## 7. Risks, open points and owner points

### 7.1 Risks

1. **Reading the log end costs the hot path.** A plain write reads only what a rule needs there (5.6 pick 1). PERF-09's per-writer rate is read with it in, on the laptop, at the slice's end. A miss is investigated, and no bar is loosened.
2. **The hold under a real commit.** Plain writes to a held row wait at least a commit ([NOTES](NOTES.md) 49). A clock too short refuses good writes, one too long stalls a row. The `rules` configuration and the model bound it.
3. **The budget is full**, 160 of 160 (section 4). One more rule is a card, with its record and what it costs.
4. **`data` 5's second part is on the critical path.** A7 and A13 wait on it. It needs nothing of fero's, so it can start at any time.
5. **The browser's link has no TLS.** The listener binds to this machine alone until the door (slice 7). A browser on another machine is refused, and the demo says so.

### 7.2 Open points (the builder's)

The step's own are 2.17's (a) to (l), and close at A9's frame. A **frame** is the plan a step writes, with its tests, before its code.

- **2. The grant's first rule** (2.3): where a credit starts, when it halves and doubles. Closes at A5's frame, before `pace` runs.
- **3. The hold's clock** (`app-judging.4`): a time tied to the watchdog's wait (slice 2). Closes at A4's frame.
- **4. A start by time before group segments** (2.4): a search over the journal's rows for the group. Closes at A6, or moves to A13 if slice 2 is built by then.
- **5. The bounds of the WebSocket upgrade** (2.11): 8 KiB and 2 s. Closes at A12's frame.
- **6. The one-box store's delete-if-equal** (2.13). Closes at A14's frame, with the store's table under the power-cut sweep.
- **7. A replayed kernel that judges one ask without applying it** (2.14), so the debugger can say what a new write would have been answered. It is built as a test-only input under `sim`, or left to the hosted stage's forks. Closes at A15's frame.
- **8. How a client hears `f.cluster`'s numbers** (2.8). Closes at A10's frame.
- **9. Where `ctx.now()`'s time comes from on a real tape** (2.7): the last tick's time before the take, if a real tape's ticks carry it, else the take's own. Closes at A9's frame, before J12's run.
- **10. Which side refuses an op on a `rows: false` resource** (2.1). The judge, which moves `stream-rows.1` to the Rust list of the [README](README.md), or the client and the server's TypeScript, which leaves that list as it is. Closes at A3's next frame.
- **12. What `get({ version: true })` answers on the root.** API.md allows it on every lens and does not say what the root gives. Until it is built it is `bad-arg`, its hint saying it is not built on the root yet (5.5 pick 3). Closes at A7's frame. An answer that is a new name or value users read goes to 7.3.
- **13. `shape-rule.1`, not built yet.** A field write whose parent is missing is to be refused `absent-path`. The kernel, the simulator's plain model (`crates/sim/src/lead_plain.rs`) and the kernel's event tables learn it in one change. The seed lines then move once, and are read against a reading written before that run.
- **17. A merge as a batch's item, not built yet**: left out at the judge, `bad-arg` where it is issued. The way: the judge expands it inside the batch's own undo, and the batch's answer list gives it one entry, its last record's version. Closes before A16's tour.
- **18. A room write walks every row of its group**, as does a server's read of one partition, since no index goes from a partition to its rows. It is not timed. Closes before any bar reads a room write: an index by partition that the apply keeps, or a reading that shows the walk is cheap enough at the sizes the owner names.
- **19. No user resource has depth 2 yet**, keys of a partition and a row. The client holds each at depth 1 (`depthOf` in `client/src/key.ts`), so an app cannot reach a room. Only the tests can, by a list of names held at depth 2. It needs slice 2's settings record and `data-store.6`, and no step builds it: which one does is the owner's (7.3 item 22).
- **20. A handler's room write on a room of its own group** is `bad-arg` where it is issued (`ROOM_OWN` in `server/run.ts`). It would go as an ask of its own beside the run's hand-in, so the two could land in another order than they were made. Closes at A9, which orders a handler's writes: the room write goes in the hand-in, or the hand-in is cut before it.
- **22. The server's half of `methods-only`** (`write-surface.14`, `.15`). A client refuses a plain write from its table; a server does not yet, since Node knows no method table. The change is 5.10 pick 10. Closes at A9 at the latest.
- **28. A handler's `touch`** is `bad-arg` where it is issued. A touch's record holds the row's value, and a hand-in's size is reckoned from its bytes before any row is read. The way: a hand-in with a touch is reckoned change by change, as one with a merge is, each touch once its row is read. Closes with A9's frame.
- **30. A take past 4 GiB stops the kernel thread.** While something listens, a take holds each changed row twice in one buffer with `u32` offsets, and its item's length is a `u32` too (SHAPES 10.3). So about 32 rows near 64 MiB, changed in one take, reach it. The window's saved copies have the same bound at about 64 such rows, listening or not. The thread panics, so no wrong answer goes out. Closes with `row-store.8` in slice 2 ([HEAL](HEAL.md) 2.16). A read-again item of more than 64 such rows would meet the same `u32`, and a wider item is a byte shape, the owner's.
- **32. A hand edit in `data`'s built files is not caught.** `tools/data.mjs --check` compares build ids, so an edit inside `dist/` that still loads passes. It needs `data`'s build to write a list of its files' hashes.
- **34. A plain handed-in write that no batch could hold is taken while the batch before waits for its place in the log** (5.6, "A gap, not fixed yet"). Its record passes 1 MiB; it should be `too-large`, as a hand-in taken whole already is. The way: the same check in `crates/kernel/src/hand.rs`, for each write. Closes at A3's next frame, with item 16.
- **35. The fence table has no bound** (5.16): an entry a lock name a slot was written under, never taken out (`fence-tokens.2`). A cap that dropped one would let an older holder through, so the bound is in how the lock library names locks. Closes with it (slice 6).
- **36. The simulator meets locks.** `undrawn` in `crates/sim-run/tests/kernel.rs` gains `"fence-tokens.1"`, `"fence-tokens.2"` (`[&str; 14]`), biting in a switched copy of the kernel's `tests/fences.rs`. KM5 leaves out a `lock` guard, judged now; it takes an add of a text, as the kernel's `G::LeftOut` (`tests/nodes/mod.rs`): in `crates/sim/src/kernel_events/bench.rs`, `Ask`'s `lock` becomes `text_add`, `write()`'s guard `self.guard.map_or(Guard::None, |seq| Guard::Version(version(seq)))`, and a `text_add` returns `put_ask_op_write(&mut out, self.marked, &rows, &path, &bytes(&Value::Text("a".into())), guard, Op::Add)`'s bytes; in `marks.rs`, KM5 asks `.text_add()`, "an add of a text is left out". Until then KM5 and four sim-run tests are red. Closes with the world lane's next change there.
- **37. The snapshot's fence table** (SHAPES 9, field 8, table 2): the cut writes the applied layer, by slot and then name, rising, and the load fills both layers. Until then a copy loaded from one starts with no fences; no running server loads one yet. Closes with the healing lane's next change to `snap.rs`.

Closed, and still cited by number:
- **1.** The log end is read by a walk (5.6 pick 1).
- **14.** The rules no world draws are pinned `undrawn` (`crates/sim-run/tests/kernel.rs`), each biting in the kernel's own tests.
- **16.** A plain field write's row is checked, and a merge's (5.16 pick 5).
- **29.** The writer time a ttl counts from never goes back in a term (5.13).
- **31.** A quiet group's row expires at a tick, with no write to wake it (5.13).

### 7.3 Owner points

Each is asked before the step it names. Where something is built, it stays as built until the owner answers.

- **2. `fero.drop`'s words** (2.13). A handle of a dropped resource ends with `destroyed` and `ended`, codes that exist, and a hint that names the drop (V5-64). A handle's own `destroy()` gives the same codes, so an app tells the two apart only by the hint. The other way is a code of its own, such as `dropped`. Before A14.
- **3. The words of the room's size rule**: "one batch", 1 MiB, refused `room-too-large`. Built so (5.9). Before A16.
- **4. What a test world does with a handler that reads the clock** (2.10). The lean: stand-ins for the whole process that count and name such reads, which also give a user's own test code the world's clock. The other ways: refuse the read, or no stand-ins and the debugger's repeat check alone. Before A11.
- **5. The words of the clock's line and of "not repeatable"** in the debugger (2.10, 2.14). Before A15.
- **6. A time budget a handler**, beyond the caller's `timeout` (2.7): a key users would set. Before A9, and only if A9's runs show that a handler outliving its callers matters.
- **7. The browser client's size**, once measured. It has no bar yet. Before A17.
- **8. A live `ctx.now()`** (section 0, pick 8). The lean: the last tick's time before the take. It may lag the wall clock by a tick and stays the same within a take. The other way is the wall clock at the call, which no replay can give again. Before A9.
- **10. Which web pages may open a WebSocket link** (2.11): only pages served from this machine until the door, and the key that names others. Before A12.
- **11. An op on a value that is not a number** (5.6 pick 6). Built: `conflict` with the row's version, since an op asks that what is there be a number. The other ways are `bad-shape` or a new code. Before A16.
- **12. A repeat of an op carries no result** (5.6 pick 8). After a retry that met a repeat `a.value` is missing, where API.md's P-11 promises the count. The ways: a kept answer grows from 32 bytes to 40 to hold it (PK1 read again); the leader reads the record back from the log; or the promise is read as "on the first answer". Before A16.
- **13. How a `fero.opt.ts` file is read** (5.7 pick 4). Built: as data, never run, which is the lean, since a file in a home folder that runs code in every fero process is a door nothing else opens. The other ways: run it as a module, or a file of another name (`fero.opt.json`). Also open: whether `fero.opt.js` is read, and whether a text such as `'true'` for a key that is not a text is read as a flag's, or refused, as built. Every file read today reads the same under each other answer. Before A16.
- **14. `me`, a key API.md 9 does not list** (5.7): this server's place in `hosts`. Built: a flag, the call or `FERO_ME`, never a file, since one file shared by a machine's servers would give each the same place. API.md's table gains its row, or the key gets another name or form, such as `listen` as this server's address. Before A16.
- **15. How a refused batch names its item** (5.8 picks 9 and 12). A handler's batch names it by the error's `key`. A client's has the code and `current` and no `key`, since its answer carries no place. The ways: the item's place in `ANSWER`, then the item's key as `key`, or an `index` on the error. Before A16.
- **16. A repeat of a batch carries no item's version** (5.8 pick 2), so after a retry that met a repeat each `Ack` has no `version`. The ways: a kept answer that names where the batch's records are, or the promise read as "on the first answer", as in item 12. Before A16.
- **17. What a merge's answer carries** (5.8 pick 15). Built: no `value`. The other ways: the whole row after it, with a size rule of its own, or the merged keys alone. Before A16.
- **18. The hints of a batch's refusals**, on a client and in a handler (5.8). The builder wrote them. Before A16.
- **19. The hints of ops, sizes, `set(fn)`, the write queue, `ttl` and `touch`** (5.6, 5.10, 5.13), the builder's words too. Before A16. They are:
  - `op.incr`, `op.max` and `op.min` given what they do not take, and each op not built (5.6 pick 12);
  - a bad `ttl`, a ttl on a field or on a remove, and a refused `touch` (5.13);
  - `too-large` past 1 MiB, on a write and on a batch;
  - the root's `bad-path`, which names `fero.drop`, not built yet;
  - `set(fn)` given `from` or `if`; a function as a batch item's value; and an `fn` that gave a function or a promise;
  - `methods-only`, which lists the methods;
  - an `if` that is not built, which names the five that are;
  - the 50 ms in `retryAfter` of `backpressure`;
  - the fault printer's two places, "an assignment's set(fn)" and "set(fn)'s async fn".
- **20. What a room write's answer carries** (5.9). Built: its last record's version, no `value`, the key `[room]`. The other ways: each row's version, or the room's rows after it with a size rule of their own. Before A16.
- **21. The words of rooms and merges** (5.9), the builder's too: the hints of a room written another way, of `room-too-large`, of the `bad-arg`s of the room forms and of `op.merge`, and of a handler's room write on its own group (`ROOM_OWN`). And one limit: a row in `room.set` nests at most 59 deep where a row alone nests 60, since the room's object counts as a level. Lifting it moves a fixed limit. Before A16.
- **22. Where a user resource's depth comes from** (7.2 item 19). API.md 3.10 gives `depth: 2` on the open, and a browser learns it from the resource's log, which slice 2's settings record holds. Which step builds it is the owner's. Before A7, whose reads at depth 2 need it.
- **23. The keys of a merge's and a room write's records are copied twice**, where CP2 says a change is copied from its ask once (kernel DESIGN 5.5). Their values are copied once, as a plain write's change and an op's are. The other way: a record writer that takes a key's parts apart, which changes the judge's one path for a record. Before a bar times either write.
- **24. From when a ttl counts** (5.13 pick 1). Built: from the writer time of the step that judges the write, but while the batch before waits for its place in the log, from the last step before that wait. A row may so go up to a batch's wait before its ttl has passed since the write reached the leader. API.md says "never before". The other way: stamp the end at the seal. Before A16.
- **25. A touch of a row too large for one record** (5.13 pick 7) is refused `too-large`, since a touch logs the row's value whole. The other way: a record kind that resets an end with no value, a new byte shape. Before A16.
- **26. `touch()` with no `ttl`** (5.13 pick 7) is `bad-arg`. API.md has it reset the row's ttl, but a record holds only the end, not the duration. The ways: the duration in a record field (a byte shape, so a card); the end less the batch's time, off by up to a step each touch; or the `ttl` of the resource's rows rule. Before A3's next frame.
- **29. A repeat of a logged `fenced` carries no current** (5.16 pick 4), as in items 12 and 16: its kept answer holds no position. The way: the refusal's outcome carries field 13, so every copy keeps the fence as the kept answer's current, a byte form. Or the promise read as "on the first answer". Before A16.

Answered, and cited by number: 1, steps beside slice 2 (V5-66); 9, what `equals` may cost (V5-70); 27, a plain write's speed line (V5-73); 28, one notice a row a take (V5-72).

### 7.4 Edits to other pages

Still to make, each with its step:
- **[SHAPES](SHAPES.md) 8** (and `HELLO` field 9 in 7.3): the fold version entry names `data`'s build id, as `fold-version.2` says, not its schedule version. Before slice 2 builds the entry.
- **README**: `stream-rows.1` moves to the Rust list, if 7.2 item 10 ends so.
- **[server/DESIGN.md](../server/DESIGN.md)**: J12 gets its site (A9).
- **[RECORDER](RECORDER.md) 2.8**: a run's stream drawn from its call, a live tape's call, and reads stepped as the replay walks (A9).
- **[client/DESIGN.md](../client/DESIGN.md) 2.11**: each line of its list of what is left out goes as its step lands.
- **`tools/walls.mjs` (wall 7), `tools/clock-lint.mjs` and [client/DESIGN.md](../client/DESIGN.md) 1** forbid `FinalizationRegistry`, which `link-ends.6`'s line in development needs. Either one file may name it, or the rule changes, which is a card (A7).
- **`tools/walls.mjs`** and CLAUDE.md's layout: the `debug/` folder (A15).

## Sources

On the `design` branch: API.md sections 3, 6, 8 and 9, and API-TOUR.md sections 1 and 2. Here: [NOTES](NOTES.md) 40 and 49, and [SKETCHES](SKETCHES.md). The change-flow, hosting and app-test sketches this page names were throwaways, and their code is not in this repo.

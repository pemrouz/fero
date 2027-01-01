# The kernel's design: the judge, the row store and the apply

How it came to be: [the page before 2026-12-23](https://github.com/pemrouz/fero/blob/06104b4d/crates/kernel/DESIGN.md).

This page is the design of one group's state on one copy (`crates/kernel`) and of the bytes it stands on (`crates/wire`): how an ask is judged at the log end, how records are sealed into batches, and how committed batches reach the rows. Code cites it by section, as "DESIGN 2.7".

What sits above a group or beside it has its own page. Below, each goes by the short name on the left:

| Name | Page | Holds |
|---|---|---|
| the server's DESIGN | [server/DESIGN.md](../../server/DESIGN.md) | Node, the main thread, the full-stack world |
| the client's DESIGN | [client/DESIGN.md](../../client/DESIGN.md) | the client, and `flow` |
| the deriver's DESIGN | [server/derive/DESIGN.md](../../server/derive/DESIGN.md) | `derive`, and marks |
| SHAPES | [spec/SHAPES.md](../../spec/SHAPES.md) | the bytes, and the refusal codes |
| SHELL | [spec/SHELL.md](../../spec/SHELL.md) | Raft inside Node, the journal, the threads |
| HEAL | [spec/HEAL.md](../../spec/HEAL.md) | groups that heal |
| SURFACE | [spec/SURFACE.md](../../spec/SURFACE.md) | ops, guards, batches, merges, ttls: the frames and the speed readings |
| ROWSTORE | [spec/ROWSTORE.md](../../spec/ROWSTORE.md) | how the row store keeps its rows, and why |
| DISK | [spec/DISK.md](../../spec/DISK.md) | a group's copy in a folder any server may take |
| NOTES | [spec/NOTES.md](../../spec/NOTES.md) | the open questions |

Three names used throughout:

- **The page** is the study the leader's path came from, [models/leader-path/README.md](../../models/leader-path/README.md): its events E1 to E13.
- **The plain model** is `crates/sim/src/beside/plain.rs`, a second, simple form of one copy of a group that decides the same things another way. Seeded runs hold the kernel to it step by step (5.3).
- **Best** is the fastest form probe P4 found, kept in `perf/kernel-vs-best/best`, which the timed pins read against (5.6).

## 1. Crate shape

### 1.1 The crates

| Crate | std | Depends on | Holds |
|---|---|---|---|
| `wire` | `no_std` + `alloc` | nothing | the bytes of SHAPES and the edit laws (2.1, 3.6). No state, no decision, no rule marker |
| `rule` | `no_std` (std only under `plants`, which tests use) | nothing | the rule marker |
| `raft` | `no_std` + `alloc` | nothing | etcd's Raft, ported, and one file that is not Go's: `seeded.rs`, a seeded random source |
| `flow` | `no_std` + `alloc` | `wire`, `rule` | the live link's server half (the client's DESIGN 2.10) |
| `kernel` | `no_std` + `alloc` | `wire`, `rule`, `flow`, `raft` | the group machine, and Node above the groups (2.2, 2.10) |
| `sim` | `no_std` + `alloc` | `raft`, `kernel`, `wire`, `rule` | the runs beside the plain model (5.3), the event tables (5.2) and the full-stack world |
| `sim-run` | std | `sim`, `flow` (`tally`) | the command line: `beside`, `kernel-events`, `full` |
| `wasm` | std | `sim`, `flow` (`tally`) | the same as a WASM module, so the two builds can be compared (5.4) |

Of these only `wasm` has `unsafe`, where an export needs it. The shell's crates, `io` and `node`, sit above the kernel (SHELL 1.1), which never names them or `sim`.

### 1.2 The walls, as tests

Each crate reads its own source in `tests/rules.rs`. The head of each file lists every ban and why; the kernel's has a file a wall, in `tests/walls/`.

| Test | Holds |
|---|---|
| `crates/wire/tests/rules.rs` | no `std`, hashed container, float, `unsafe`, dependency, build-time setting or included file; `usize` and `isize` only in `src/num.rs`, the one bridge to slice positions |
| `crates/kernel/tests/rules.rs` | the same, and no kernel file names `usize`. The deps are exactly `wire`, `rule`, `flow` and `raft`. No file names `sim`, a clock or a random source |
| `crates/sim/tests/rules.rs` | the plain model's files (`PLAIN`) and the kernel's side (`beside/kernel_copy.rs` and the event tables) never name each other, and the plain side never names `kernel` or `wire`. Only the files in `DRIVES_THE_KERNEL` may name those two crates |

What the kernel's wall is for:
- **A replay is byte for byte.** The kernel reads only its inputs: a time or a random number comes in as a number. This holds `fold-all.3`, and the part of `writer-judging.4` that is structure.
- **No `static`, atomic, `Arc`, lock or address** (CP7). A static carries state from seed to seed, and an address differs from run to run.
- **Only `src/consensus/`, Node's Raft drive, may name `raft`.** The port's random source needs an atomic, so that sits in the `raft` crate's `seeded.rs`, touched by one thread. Node seeds it from `NodeOpts.seed`, the resource and the group, so a replay draws the same election timeouts.
- **No code picked by the target.** The native build is 64-bit and the WASM one 32-bit, and both must give the same bytes. A `cfg` reads only a feature or `test`. A scan of words cannot see a `usize` the compiler infers (7.1, risk 10), so the backstop is the compare of the two builds (5.4).
- **Two counted promises rest on the scan.** It lists each place that copies bytes on the take's path (CP2) and each way to a stream's layers (PK7). A new one turns it red until it is listed with its reason (5.5).

### 1.3 Features, and the switch that must not leak

| Feature of `kernel` | Turns on | Who asks for it |
|---|---|---|
| `switch` | `rule/switch`: one rule marker can be switched off. `kernel::SWITCHED` says so | `sim`, `codec-guard`: test builds only |
| `tally` | the counters the counted pins read, and `Effects.judged` for the runs beside the plain model. `kernel::TALLIED` says so | `sim` |
| `overlay` | a second way to keep the log-end value, for one timed test (SURFACE 5.6) | nobody that ships |

None is on by default. Off, each compiles to nothing.

Cargo unifies features over one build, so a workspace-wide build turns the kernel's switch on too, and a test inside `kernel` cannot assert `!SWITCHED`. The guards are:
- the bench, `perf/kernel-vs-best`, lives outside the workspace, and does not compile with `SWITCHED` or `TALLIED` true (CP6);
- `node tools/kernel-switch.mjs` reads `cargo tree` for the kernel's own graph and fails if any package in it has `switch` on. It reads each package's features, since the root's own default features draw no edge. It runs again with `--features switch` and must see the switch there.

## 2. Modules and types

### 2.1 `wire`

One file a form. [crates/wire/README.md](../wire/README.md) maps files to SHAPES sections, and SHAPES has the bytes. What the kernel leans on:

- **Every read is strict**: one legal form, a refusal by name (`Refused`), never a panic, and a refused read leaves its reader where it was. The one looser read is `again.rs` (`links.5`; the server's DESIGN 2.11), which Node uses when the strict read refuses an `ASK`: it takes a form with one meaning that is not the legal one, and writes the legal form for the strict read.
- **The caller owns the room.** A strict read finds a key named twice in the caller's `Keys`, so a warm read makes no heap call.
- **A batch is checked once.** `batch::read` gives a mark, `Checked`. `batch::open` takes the same bytes again by that mark, and checks only the length, the head and the checksum they carry (2.4, `Opened`).
- **`AskParts`** (`ask.rs`) is what the judge reads of a write or of a deriver's bare mark. It sits in `wire` so the link and the kernel share it (`links.8`).
- **`edit.rs`** holds the edit laws (3.6) and `set_or_span`, which finds a leaf's bytes for a write in place (2.3).
- **No float type.** `value.rs` reads a float as its bits, and `op.rs` works the ops' numbers in whole-number arithmetic.

`version.rs` holds the split of a version's 63 bits in one constant, `SEQ_BITS`: 47 bits of sequence, 16 of epoch. The split is the owner's, and stays (V5-63).

### 2.2 `kernel`

One `Group` is one group on one copy. `Chunks`, the resource's list of places, is passed into each step and each view and never held, so two groups can share one with no state between them. Each file's head says how it works. Part 4 has the rule sites this page counts, and `node tools/rule-scan.mjs` lists every one.

| File | Holds |
|---|---|
| `input.rs`, `effect.rs`, `group.rs`, `view.rs` | the door and the read views (2.4) |
| `chunks.rs`, `place.rs`, `big.rs` | the rows: a list of chunks that grows by a chunk and never copies a place (a row number is chunk × `CHUNK` + index), one row's place (2.3), and a longer row's bytes kept apart in reused buffers |
| `rooms.rs` | in a group whose rows are in groups, each room's places: a ring in the order given, one word a place, and the newest found by the partition's hash. A picture, a pass and a room write walk it in place of the group |
| `index.rs`, `overlay.rs` | the key index, a key's hash to its row number or overlay id; and the keys judged with no place yet. A key leaves the overlay at its first whole-row record applied, and its place takes its log-end facts, so no count of pending records is kept |
| `end.rs` | a key's log-end facts: from its place, else the overlay, else (0, 0) and not there |
| `streams.rs`, `seq.rs`, `time.rs` | applied and at the log end: each `(slot, stream)`'s mark and kept answers, slot sequences, writer time; and the members' clock readings |
| `judge.rs`, `warm.rs`, `reckon.rs`, `end_value.rs`, `shape.rs`, `whole.rs`, `run_stream.rs`, `calls.rs`, `step.rs`, `check.rs`, `lapse.rs`, `rowless.rs` | the judge, its warming, the most an ask can add, its read of a value at the log end and the walk that folds it, what is judged whole, `retry` behind a live call, calls, steps, ended sessions, a group that keeps no rows (2.5) |
| `batch.rs` | the open batch, the record writer, the seal and its cap (2.4) |
| `tail.rs`, `apply.rs`, `fold.rs` | what a leader holds until its entries apply; a committed entry, from its tail rows or its bytes; one change into its place, by `wire`'s edits (2.6) |
| `lead.rs`, `expiry.rs`, `window.rs` | leadership and the log's end (2.7); a row's end (SURFACE 5.13); the take and the reads as of it (2.4) |
| `node.rs`, `line.rs`, `link.rs`, `route.rs`, `relay.rs`, `checks.rs`, `sessions.rs`, `live.rs`, `retell.rs`, `fresh.rs`, `tape.rs`, `hub.rs`, `hub/`, `handoff.rs`, `machines.rs`, `consensus/` | Node above the groups (2.10) |
| `members.rs`, `home.rs`, `found.rs`, `heal/`, `stop.rs`, `quiet.rs`, `watch.rs`, `snap.rs`, `repair.rs`, `version.rs` | slice 2's kernel halves, each a pure state with its own tests (HEAL 2). Node runs `quiet.rs` beside each copy (`consensus/hush.rs`) and keeps a table of `members.rs` (`machines.rs`); it calls none of the others yet |

**The dials** and their first values: `CHUNK` 1,024 places; the index's 64 tables of 8 slots at the start, each doubling alone once past half full; `HOME` 1 kept answer in the stream's own record.

**A stream is two cache lines** (CP10): its slot, number and log-end layer, which the judge reads, then its applied layer, which the apply writes. A layer keeps its first `HOME` answers in the record and spills the rest to a list beside the streams. A heap block a layer cost two misses in a row with many writers.

#### The key index's hash, keyed

Both of the kernel's hash tables start their probes from a hash under a key that no client holds. With an open hash a client could pick keys that all share one start, and each probe would walk them all; even ordinary keys, such as big-endian counters, can crowd one. A bound on a probe's length would refuse innocent keys beside picked ones.

- **The hash** is SipHash-1-3 over the row key's bytes, folded to 32 bits (`index::hash`). The top 6 bits pick the table. The judge hashes each ask's key once, and an apply from bytes each record's. A leader's apply from its tail rows hashes no key (CP4); a new row in groups has its partition's step hashed once, to go in its room (`rooms.rs`).
- **The key** is the group's, `GroupOpts.key`. Node makes it from the life's key, `NodeOpts.index_key`, with the resource's id and the group's number (`Key::group`). So one group's key tells nothing of another's or of the life's.
- **The side tables' second layer** (`side.rs`; 2.5, "Rows with an end") starts its probes from a row number, which a writer can foresee, since places are given in order: the top bits of the row number times an odd multiplier made from the group's key (`index::place_key`), a universal hash that keeps rows given in order spread. SipHash there would cost a write with a ttl, which finds its row in it up to three times, past SURFACE 5.13's line.
- **Where the life's key lives.** The server draws it once a life from its random source, apart from `NodeOpts.seed`, which is not secret. It is written only in the life's `node-<E>` record (SHAPES 6.1), so a replay makes the same tables. It is on no tape, and no `Debug` prints it, so a shared tape gives no one the key. The simulator, the tests and the bench use `Key::FIXED`.
- **No answer hangs on it**, only where an entry sits, so no tape digest can show a wrong key. So a test starts a server and makes a Node from its `node-<E>` through `io`'s `node_of`, the one call the kernel thread makes too. Keep that seam.
- **What it costs:** about 87 instructions a record in the step (provisional; 5.6). With link-time optimisation it read slower than its counts explain (7.2).

#### The stream table's start, keyed

The stream table probes from SipHash-1-3 under the same group key, over the stream's id and the slot (`index::stream_hash`) (V5-61), since a session id is made by a client and a mix with no secret can be run backwards. It runs once an ask in the judge, and once a record in an apply from bytes and in a gain's or a drop's fold; a leader's apply holds each record's stream number and hashes none. A stream's number is the order it was first found in, and every walk goes by that list, so no answer hangs on this hash either. It costs about 75 instructions a find (provisional).

### 2.3 The place

A place is 128 bytes, two cache lines, held as `[u64; 16]`. Words 0 to 4 are the row's facts, and words 5 to 15 hold 88 bytes: the key, then the value when both fit.

| Word | Holds |
|---|---|
| 0 | `va`: the version as applied |
| 1 | `ve`: the version at the log end |
| 2 | the take mark: the newest window in which the apply edited or made the place |
| 3 | low 32 bits: the long row's buffer in `Big`, plus 1; high 32 bits: the saved copy's number, plus 1 |
| 4 | the value's length, the key's length (24 bits), and the flags |

The flags of word 4: the row is there as applied (`pa`) and at the log end (`pe`); the row is inline; bytes may sit in the applied value (`ba`); a record judged past the applied version may leave bytes in the row (`bp`); the row has an end as applied (`ea`) and at the log end (`ee`), the ends themselves in a side table (SURFACE 5.13).

- **Who writes what.** The judge writes word 1, `pe`, `bp` and `ee`. The apply writes the rest, and the log-end facts too when the log end is not past its record. A plain write's judge reads word 1 and `pe`. A write that needs the row's value reads word 0, `ba` and `bp` as well, to know where to find it (2.5).
- **`ba` and `bp` may say yes when no bytes are left, never no when there are some.** A whole-row set or a whole remove sets `ba` by its own value; a field change can only add to it. `bp` means something only while the log end is past the applied version, so nothing clears it when the two meet. The overlay keeps the same bit for a key with no place, and the place takes it over.
- **A place belongs to one key for good.** It is given at the key's first apply, and a removed row keeps its place, key and row number, so one take never names a key at two numbers. Not built yet: reuse (`row-store.7`, slice 3).

**The mark and the saved copy** (ROWSTORE part 2). Windows are numbered from 1 in 64 bits. A take closes the open window and opens the next. Before the apply first edits a found place in the open window, it saves the place's version, its presence and its value's bytes, then writes the window's number in word 2 and the copy's in word 3. It reads through `Place`, never the raw words: the bytes past a row's key and value depend on its history. A place made in the open window gets the mark and no copy: as of the last take it was not there. A write to the log-end facts is not an edit, since no read as of a take reads them. A take made ahead (`Ahead`, under several threads) keeps the window it closes, copies and count, until `Taken` frees them at form 25, when the main thread has its items (ROWSTORE part 2, "A take made ahead"); `Take`, under `one`, frees them in its own step. Meanwhile a read whose place the open window edited after the closed one reads the closed window's copy, which the open window's copy names (`Window::save`).

**Why words and not bytes.** Only the group's own kernel thread reads the store: a main-thread read is a kernel input (SHELL 2.8). Words keep the way open to a reader on another thread, with atomic words and no lock (ROWSTORE part 2; V5-58). PK8 pins what they cost (5.6). To pack little, a key is packed once an ask (`KeyWords`) and compared word by word, and a write touches only the words its bytes cover.

**A field write in place.** Where the path leads through objects and arrays to a leaf that is there, `wire::edit::set_or_span` says where the leaf sits. A new leaf of the same length is written over it; one of another length is spliced in. For every other write it makes the whole row. `set_at` is the same function with the splice made, so the row, the answer and each refusal are always its own. It is `wire`'s, since the kernel's wall bars addresses.

**What changes nothing.** A field write, a field remove or a whole remove on a row that is not there changes nothing, not even the version, and makes no notice. So does a field edit that `wire` refuses.

### 2.4 The door

`Group::step(chunks, input, effects)` is the one way in that changes a group. `Group::step_held` is the same step with a view (`Held`) of the batches sealed and not yet applied, from which the judge reads a value at the log end (2.5); Node's view is Raft's log. A caller that applies each batch before its next asks may use `step`.

A **kernel fault** or a **caller's fault** is a panic that names the fault, with the rule id where one holds it. `overflow-checks` stays on in release.

| Input | Event | What it does, and what the caller owes |
|---|---|---|
| `Asks` | E2, E4 | warms every ask's key, then judges them in order |
| `Call` | E2 | one call, in arrival order between steps of `Asks`. Its slot and partition come from `CallAsk.rows`: a list already walked, or with no step, is a caller's fault. The kernel reads no method and no argument; the caller finds its call by the `Reply` in `CallUp` |
| `Step` | E3 | one question of a step (SHAPES 10.2), read strictly before anything changes. 2.5, "Steps", has the caller's faults. A root call's end never comes here: Node answers it itself |
| `Look`, `Refuse` | E1 | writes the app checks ([RULES.md](../../spec/RULES.md) 3; `check.rs`): a look tries asks of one slot at the log end, says each row they change, and puts all of it back; a refusal by the check goes past the stream's check, as any final one |
| `Seal { clock }` | E5 | on a leader whose batches all have their place, logs the expiry of each row whose end has passed, with an open batch or none (2.5, "Rows with an end"). Then closes the open batch, if it holds a record. Its writer time is the clock, or W if that is later (`writer-time.3`; 2.5) |
| `Appended`, `Dropped` | E5 | the sealed batch's index and term; or Raft dropped the newest sealed batch (2.7) |
| `Committed` | E6 | sends the answers that waited (2.6) |
| `Apply`, `Opened(entry, mark)` | E7, E11 | the next committed entry. `Apply` reads bytes strictly, checksum included. `Opened` is for a batch the link has read: opened by its mark, with no second read. Bytes that do not match the mark are a kernel fault (`batch-checksum.1`) |
| `Gained`, `Lost`, `Cut` | E8, E9, E10 | leadership and the log's end (2.7). `tail` is the log past the applied index |
| `Take`, `Ahead`, `Taken`, `Listen(on)` | E13 | below |
| `Lapsed { session }` | | a session's lapse has committed (2.10) |

**`Effects`** is the caller's. A step clears it and keeps its room.
- **Answers.** Every answer is in `answers`, those of commits, drops and losses too. `ends` names those that carry a value, a call's end or an op's done answer, with its bytes in `results`. What a step's question is told is in `said`, as the main thread reads it.
- **`Reply` is a token** the kernel echoes. It reads only the link and the ask number, and only a running call's, to find the call a question names.
- **Buffers change hands by swap.** The caller swaps `batch`, the sealed batch, out and leaves a free buffer, which the open batch takes. So the free list is the caller's: only it knows when Raft lets an entry's buffer go. The take's buffers go back and forth the same way.
- **`checked`** is the mark of an apply from bytes, for `flow`.

**One batch waits at a time.** A seal of records panics on a copy that leads in no term, and while the batch sealed before it has no place in the log. So each sealed batch is `Appended` or `Dropped` before the next.

**The seal at 1 MiB** (`links.4`). A sealed batch is at most `CAP`, 2^20 bytes. Before the door judges an item it reckons the most bytes the item can add (`Group::fit`). One that fits is judged. Else:

| The item | What the door does |
|---|---|
| the open batch holds records | stops there. `fx.full` gives the item's place in the step, and nothing from it on is judged. The caller seals, and steps the rest again |
| the same, while the batch before waits for its place | an ask, a mark or a call is refused `retry`, and a step's question is `Full`. Node never meets this: it places a batch in the step that seals it |
| it could never fit an empty batch | an ask or a call is refused `too-large`. A step's question is told that its first write is refused `too-large` |

**The take.** `Take` closes the window and gives its notices, one a row whose version the window's records moved, in the order of each row's first such record (V5-72, SURFACE 5.15). A record folds into its row's notice: its version, its type, bit 3 while every record left the row as it was, bit 5 when the row was there as the last take left it and is not now. The notice's place is kept in the row's saved copy, or in a made place's spare word: a record whose row the window saved or made in that record pushes it with no look, any other finds it out of line (`Window::fold`), and a later record of a run folds into its run's (`Window::notice_at`). A row made and removed in one window gets no notice: its notice is let go at the take. A notice carries the row's bytes only while something listens, and only when bits 3 and 5 are clear (`row-store.4`); the take writes them, the row as it leaves it, in one pass. `Listen` asks for a switch, which the next take makes, so all notices of one window are of one kind, which `fx.listened` names. Two things come only while something listens:
- **The row before.** Each notice has bit 2 set and the next span of `fx.before`: the row as the last take left it, from its saved copy, or length 0 for no row (`commit-object.2`).
- **Read again** (SHAPES 10.3 kind 8). When something listens now, but nothing listened at some moment since the take before, the notices cannot be trusted to carry bytes. The take gives `fx.again` in their place: each row whose version a record of the window moved, once, in row number order, with the row as the last take left it. An off and on between two takes is seen too.

Not built yet: a bound on a window that is never taken (`row-store.8`, HEAL 2.16). Until then its notices and saved copies grow, and a listened take of more than 4 GiB of row bytes stops the kernel (SURFACE 7.2 item 30); one row's notice holds its bytes twice at most.

**The reads** (`view.rs`; SHAPES 10.1 call 6) show the rows as the last take left them (`row-store.3`): `read` and `read_row` by key, `key_at` by row number, `read_pass_from` a pass from a place on, `count` with no pass, since the window keeps the row count and the apply moves it. A read fills a buffer the caller owns, since a view holds the group shared. Node's pass over a whole resource gives group 0's places, then group 1's; its cursor holds the group above bit 32. `marks` is the exception to the last take: it gives a deriver's applied marks above 0 as they stand at the call, never one still in the tail (`srchi-marks.14`). That is safe because an applied mark only rises.

### 2.5 The judge's order

The leader judges each ask at the **log end**: the applied state and every record judged since, committed or not (`writer-judging.1`). The checks run in one fixed order (`writer-judging.7`). An ask is answered, or taken as records of the open batch, and the next ask sees what it left. No answer that says what the log holds leaves before the log does (`writer-judging.2`, `.10`).

`judge.rs` holds the order. The simulator draws no op, batch, ttl or guard but `version`: the kernel's own tests hold those, and the full-stack world's `judge` configuration (SURFACE 5.1). Codes and their numbers are SHAPES 11.7's.

#### The order of checks

At the door, from the ask alone:
- **The cap** (`links.4`): the most bytes the ask can add are reckoned (`most`) against what is left of the open batch. 2.4, "The seal at 1 MiB", says what happens when they do not fit.
- **The own stream.** An ask from outside in stream 0 is `forbidden` ("An ask from outside in the own stream", below).

Then, for a write and a call alike:

| Step | Check | Answer |
|---|---|---|
| 0 | the slot is outside the run the group's log holds open (`GroupOpts.held`, `slot-table.1`) | `moved`, naming no server, before the stream is found |
| 1 | *Not built* (V5-45): a copy of a call whose run is live would wait for that run's answer. Without it the copy meets step 2. The check comes with the slice that first sends a call again with its old number | |
| 2 | at or below the stream's mark at the log end | a repeat, never judged again (`stream-numbers.4`, `.7`, `.8`) |
| 2a | its session has lapsed (`client-sessions.5`) | `lapsed` |
| 3 | the number it names before its own is above the mark | `gap` (`stream-numbers.6`) |
| 4 | a write behind a live run of its writer's call to its partition | `retry` (`stream-numbers.16`) |
| 5 | a call | `too-large` if no batch could hold it, else its take |

Past step 5 only writes go on. Step 6 reads the ask's form and the row's shape, in this order:

| Step 6 | Answer |
|---|---|
| what the judge leaves out for anything but a name of its path | left out |
| on a resource that keeps no rows, anything but a whole-row set with no guard, op, ttl or tie (A resource that keeps no rows, below) | `no-rows` (`stream-rows.1`) |
| `__proto__` at any step of the path | `bad-key` (`shape-rule.2`) |
| a ttl on a field write, on an op on a field, or on a merge or a push | `field-ttl` (`field-records.2`) |
| a ttl before the term's first seal | `retry` |
| the path names one of the other eleven names of `Object.prototype` | left out |
| more than an empty batch could hold | `too-large` |
| a `lock` guard whose token is below the fence at the log end | `fenced` with the fence (`fence-tokens.1`) |
| a field write below bytes by a name that is not an index or `length` | `bad-shape` (`shape-rule.3`) |
| a parent on the path that is not there | `absent-path` (`shape-rule.1`) |
| a parent on the path that cannot hold the step | `bad-shape` or `sparse-hole` (`shape-rule.2`) |
| a field write to a row not there | `absent-row` (`judged-writes.6`) |

Then:
- **7. The guard** (`judged-writes.1`): a failed one is `conflict` with the row's log-end version.
- **8. A remove of a row, or of a field of a row, not there** (`judged-writes.4`): a record with no change, answered done with the row's version as it stands, (0, 0) for a key never written.
- **9. The take.** An op, a touch or a merge is worked out first. The record goes into the open batch with the slot's next sequence. The place's log-end facts are set (the overlay's for a key with no place), a tail row is pushed, the mark is raised and the answer kept.

A left-out ask must change nothing, not even the mark. That is why the first row of step 6 comes before `bad-key`: a resend refused `bad-key` is logged.

**Left out** means the internal code 255 (`LEFT_OUT`): refused at once after step 4, no record. Node sends it as `bad-shape` on a session's first send, and else sends no answer (V5-61). It covers an insert or a change with `at`; a count that does not match the writes given; a mark flag (bit 6) that does not match the stream's bit 63, or a mark in a batch; an op whose operand or bound is not a number, or a `now`'s not a whole one from 0 to 2^53 - 1, its sum past it too; a push of no array or of none; a touch with a ttl of 0; a merge on a field, or with no key; a room write whose value is not an object; a write that would nest past 60; and the eleven names.

#### Shape rules

`shape-rule.1` and `.2` walk the path a step at a time (`wire::edit::shape_at`). The first parent that refuses decides:

| Parent | A field write | A field remove |
|---|---|---|
| object | goes on | goes on |
| absent, `undefined` | `absent-path`: only the last step may be missing | taken, changes nothing |
| boolean | a clean `{}` takes its place, then as an object | taken, changes nothing |
| text, number, null | `bad-shape` | taken, changes nothing |
| array | an index inside it, or equal to its length (an append), is taken and the array kept; any other step is `bad-shape` | its own index or `length` as the last step is `sparse-hole`; else taken |
| bytes | an index inside them or `length` reads a number, so a step below that is `bad-shape`, and one below an index past them `absent-path`; any other name is `shape-rule.3`'s | an index inside them as the last step is taken, and spreads the others into an object (3.6); else taken, changes nothing |

"Taken, changes nothing" still logs a remove, so the row's version moves. The rules refuse exactly what the log end refuses, so a legal write beside bytes always goes through (V5-48, V5-50, V5-59).

#### Guards

| Guard | Passes when |
|---|---|
| `version` | the row's log-end version is the one named |
| `absent`, `present` on a row | the row is not there, or is. A removed row is not there, though its version is not (0, 0) |
| `absent`, `present` on a field (`field-guards.1`) | JavaScript reads `undefined` there, or anything else. On a row not there no field is |
| `equals` on a row or a field | the value there equals the operand, compared deeply, keys in any order. A row not there and a missing field read `undefined`. A length, a text's unit or a byte compares as `Object.is` does |
| `expired`, on a field write too | the row is not there, or its end is below W ("Rows with an end"). A row with an end is `retry` before the term's first seal |

The shape check comes first, so a field write guarded on a row not there is `absent-row`, not `conflict`.

#### The log-end read

The kernel keeps no log-end value. It keeps the applied row, the open batch, and tail rows that say where each judged record's path and value sit in its batch. A sealed batch leaves the group with the caller, so the judge reads it back **through the door**: `Group::step_held` takes a view (`kernel::Held`) of the batches sealed and not yet applied, by log index; index 0 is the newest while it waits for its place. Node's view is its Raft log (`consensus/log.rs`), whose floor never passes the applied index. The simulator's adapter keeps its own copies. A read of a batch the caller does not give panics: the caller's fault.

**When it reads.** Only on a row that is there, for a field write or remove, an op, a merge, a touch or an `equals`. Any other whole-row write reads the version and presence alone. One read serves every rule (`read_end`).

**In place or by a walk.** A key whose log end is its applied version is read in place. Any other key is folded (`shape.rs`): from its last whole-row record in the tail, else from the applied value, each later field change in order by `wire::edit`, a refused one changing nothing, as the apply folds them (3.6). A run of field sets one text step deep, on an object, is folded in one pass (`set_each`), so the read after a merge does not cost the square of its keys.

**The bound.** An index chains each key's tail rows, newest first, and the value folded is kept with the last record folded. Rows applied leave the index one at a time, and a kept fold stays across applies, since an apply never moves the log end. The index is made again only after a cut: a loss, a gain, a drop, or a refused batch put back. So between two cuts each tail row is indexed once, let go once, moved at most once and folded at most once, whatever the apply lag (the counted test in `tests/judge.rs`, at lags of 10, 50 and 100 batches).

Two ways not to go back to:
- *A second log of changes for the judge* copies each change twice (CP2). A log of only the keys that hold bytes is unsound: where bytes land depends on the arrays that were there before.
- *Every judged write entered at once in its row's value.* It timed slower than the walk on every frame. It stays behind the feature `overlay`, for timing only (SURFACE 5.6).

#### Ops

The record sets the op's **result** as a plain value, so no copy of the group works an op again (`judged-writes.2`). The result is worked out on JavaScript's doubles (`wire::op`).
- A missing field, `undefined`, or a row not there starts from the op's identity (`judged-writes.3`). A field op on a row not there was `absent-row` already.
- A bound crossed, or a value there that is not a number, is `conflict` (the second is the owner's to confirm: SURFACE 7.3 item 11). A step below a text, or at an array's `length`, is refused `bad-shape` before the op reads anything.
- `writer-judging.8`: a record past 1 MiB, or a row past 64 MiB after the op, a plain field write or a merge, is `too-large`. The row is made and measured only when a cheap bound could pass 64 MiB; for a plain field write it is one compare of the row read and the change with `ROW_NEAR`, made as the row is read, so a whole-row write pays nothing, and past it the guard is judged first, so a failed one is still `conflict` (SURFACE 5.16 pick 5). A write or a remove that may spread bytes into an object's keys (3.6) counts 10 bytes more for each byte of the row read, for 1 MiB of them at the most: one value spreads, and it came in one record. A merge's bound adds its operand and a step a key to the row read; past it the row after all its keys is made in one pass (`set_each`), and told once each key's name is judged, so `bad-key` still comes first.
- The result, at most 9 bytes, waits in the tail and goes out with the answer at the commit. An op's ask is reckoned at `OP_MORE`, 8 bytes, more than its change.

#### Rows with an end

A ttl becomes an end, W + ttl. **W** is the largest writer time of the leader's judged steps and seals in its term, so it never goes back in one, and no batch is stamped below it (`writer-time.3`). Node sets it before each step it hands the group to judge (`Group::clocked`): a step's end seals only the groups the step touched, so a quiet group's last seal may be an hour old. A write with a ttl that finds no W is `retry` (`writer-time.4`; SURFACE 5.13).
- A whole-row write with a ttl sets the end, one without clears it, a whole remove drops it, a field write keeps it. The end's **length**, the ttl it came from, goes and stays with it (V5-81).
- A **touch** (`judged-writes.5`) logs a whole-row set of the value at the log end with a new end, so no copy learns a new kind of record. On a row not there it is `absent-row`. With no ttl the new end is W plus the row's length at the log end, and a row with no end there refuses it `bad-arg`; `wire` reads that ask's ttl as `TTL_KEPT`, so the door, `one` and the reckoning treat it as any write with a ttl. It is reckoned once the value is read: `too-large` past an empty batch's room, and one that does not fit what is left stops the step at it, as the door's cap does.
- A **seal** first stamps W, then makes an expiry record for each row whose end is below W, the earliest first, while each fits the batch; the rest wait for the next seal (`writer-time.5`). An expiry is in the slot leader's own stream and makes no answer. A group that takes no write still seals once an end passes: Node keeps each group's earliest end as a wake (`Group::take_wake`).
- Two flags in the place's word 4 say whether it has an end, applied and at the log end. The applied end and length sit in a side table by place (`side.rs`), so a row with no end costs no byte. The log end's own, where the judge moved them, sit in a second table by place until the apply catches up or a loss or a drop puts them back: a follower holds one end and one length a row. That table, an open hash by place that keeps up to 1,024 slots as it empties (CP1), holds only what the bits cannot say: an end gone at the log end is its `ee` bit alone, so an expiry or a plain set over an end makes no entry. A heap made again keeps those applied ends' pairs, counted not live (`Side::bare`), and its bound counts them. The leader's heap of ends is built at a gain and after a drop, and goes at a loss. A moved end leaves its old pair, skipped when popped; the heap is made again past twice the live ends plus `SLACK`, 64, plus those pairs.

#### Fences

A **fence** is the highest lock token the group has seen for one lock name in one slot (SURFACE 5.16). `fences.rs` holds them.
- **Two layers**, as the stream table's: the judge reads and raises the log end; the apply raises the applied layer at each record that carries a lock. A loss or a drop sets each entry a dropped tail row raised back to its applied value; a gain folds the tail into the log end from the applied layer. An entry a record holds is never taken out (`fence-tokens.2`); one made by a raise that is put back or dropped goes with it, so a leader holds no more entries than a follower. Only the newest entry goes, last first, so its index slot is emptied with no probe broken.
- **The index** is its own open addressing table, keyed by SipHash-1-3 of the slot and the name under the group's key, as the stream table's is. The names sit in one arena.
- **The test** (`fence-tokens.1`) is step 6's row after `too-large`: from the ask and the table, before any read of the row, since a fence is about the writer.
- **The raise** (`fence-tokens.2`) comes as the write's first record is put: the fence at the log end rises to the token, and that record carries the lock, more-flags bit 2 and field 13. A remove of nothing's outcome carries it too, and of a merge's field sets only the first. The raise takes the test's probe, so a write hashes its lock's name once, a merge too: its first field set is not tested again. A refusal raises nothing and carries none. Each raise is kept with its tail row's place, so a batch or a step's question put back undoes its raises, last first, and the leader's apply from tail rows raises the applied layer with no probe. Each item sees the raises of the items before it. A record with a lock is applied alone, never in a run.
- **The answer.** `fenced` names the fence as `current`, in a batch the fence after the put back. A logged one's kept answer names none, since a refusal's record carries no lock: a repeat's names the fence as it stands (`retell.rs`).
- **The bytes** of a lock (`lock_more`) are reckoned at the cap for a single write, a batch's item, a step's write and a touch.
- **A marked write** refused `fenced` is never logged, a resend's included, so its mark does not rise (V5-20 item 16).

#### Batches

An ask of two writes or more is judged as one, all or none (`writer-judging.6`; SURFACE 5.8).
1. Steps 0 to 4 run once, on the first write. Then a wrong count or a mark leaves the ask out, a second partition refuses it `cross-partition`, and one no batch could hold is `too-large`. A batch is reckoned whole and never split.
2. Each write is judged from step 6 with the ask's numbers and put in the open batch as it is taken, so the next one sees it. Refusals and stream notes are kept back, and each log-end fact is written down before it changes.
3. If a write is refused or left out, everything goes back: the open batch, the slot's sequence, the facts, new overlay keys and the tail rows. The batch is answered by that write's refusal. Its key is read again after the put back, so a `conflict` never names a version that is gone.
4. If all are taken, the stream is noted once with the last write's answer, and the commit sends one answer with a list: each write's version, and an op's result.

#### Merges and room writes

Both are expanded by the judge into records it makes itself, judged as a batch's items on the same undo, so they land in one entry or not at all. The answer is the last record's version, with no value (SURFACE 5.9).

**A merge** (`field-records.1`): on an object, one field set a key of the operand, in its order; on a row not there, the operand as the whole row; on any other value, `conflict`. Its guard is judged once, on the row. The row is read once: at one step on an object no shape rule can refuse, so the sets read nothing. It is reckoned a record a key.

**A push** (SURFACE 5.6 pick 15) goes the same way (`Group::expand`): on an array, one field set an item, at the index past the last; on what is missing, its operand whole; on any other value, `conflict`. Its answer is the new length.

**In a batch or a step** either gives its records to the batch around it and starts none of its own, so the put back is that one's, and only its last record is an entry of the batch's list (`Taken::part`).

**A room write** (`room-write.1`, `.2`): a set of each row given, in the order given, then a remove of each row the room holds at the log end that was not given. A given row that is `undefined` refuses it all `unencodable`. The held rows are found by a walk of the room's own places (`rooms.rs`). The removes are reckoned as they are made. If the batch fills, all is put back: `room-too-large` if an empty batch could not hold it, else it waits for the seal. One that makes no record logs one outcome record, and answers with that record's own version.

#### Marks

A deriver's marked write is judged as any write. Refused on the row, it is logged on every copy, so its mark commits (`srchi-marks.6`). A **bare mark** has an output slot and no key: one at or past `GroupOpts::bare_slots` is left out before a stream is made; then steps 0, 2 and 3; then its take, a record of its own, answered done with no version (`srchi-marks.12`). It is never checked for a live run, since a deriver makes no call. The rest is the deriver's DESIGN 2.9.

#### Calls

A call's **take** puts a take record in the open batch: an outcome with no change that holds the call's stream, number, floor and row steps, and no method, argument or value (`stream-numbers.5`). It raises the mark, keeps `skipped` as that number's answer, and answers nothing: a call's answer is its run's. The next take of effects hands the call up, once (`Effects::calls`).

**The running calls** are those taken in this term and not yet answered. Each keeps its reply token and copy number, its stream, its partition's name, and the newest record of its run. A gain makes none, since those calls ran under an earlier leader. A call leaves three ways:
- its handler's **end**, once every record of its run has committed (`writer-judging.10`);
- a **loss**: `unknown`, after the answers that waited, ended or not;
- a **drop** that takes its newest record, the take record or its step's: `unknown`, and its later questions are late. Any other call stays.

One commit or loss answers calls in the order taken. No rule promises that order: tests compare those answers as sets, and a client reads nothing into it (V5-61).

#### `retry` behind a live call

A run is **live** while it is a running call whose handler has not ended. A later write of its stream to its partition is told `retry` at once: no record, no mark, nothing kept, so a copy is judged afresh. A later call is taken: it is a step, and runs after the one before it (V5-112). A partition is named by the tag and payload of its key's first step, never by its slot: two partitions can share a slot, and a text and a number a payload. A step's write is the call's own and is not checked. With `stream-numbers.16` off for a whole run the kernel is the control `ka-c0`.

#### Steps

A method called on a row or a partition is a **step** ([STEPS](../../spec/STEPS.md)): its handler asks questions, each with all its writes so far (SHAPES 10.2). A question's bytes are read strictly before anything changes. Its call is found by the link and ask number it was taken with; a link's ask numbers only rise, so the two name one call.

**It is judged as a batch is**: its writes in order, each reading the log end with those before it, all in the call's partition. Each goes in the slot leader's **own stream**, id 0, numbered by the slot's next sequence, which is its floor too (`stream-numbers.12`), with only the guard it carries (`writer-judging.9`). One refused stops the question, and it says which and why.
- **A look** then reads its rows, says each write's result and each row, and puts everything back (`method-steps.2`). A row says its version, or that the step wrote it.
- **An end** that stands is kept (`method-steps.3`). Its records have no answers of their own. The call is answered, with the code and value given, which the kernel does not read into, once the log end the end was judged on has committed, also when it wrote nothing (`method-steps.5`). With nothing there left to commit, it is answered in the same step.

**The watch** (`method-steps.4`). A step's first question puts its call on the open batch's list, with its slot. From then on each record with a change that joins the slot's log end marks it, whoever wrote it, and a dropped batch marks every step on the list. A question of a marked step is a clash, before anything of it is judged. What is put back marks nothing.

**What it is told**: it stands; refused; a clash; skipped, asked behind one that did not stand; late; short, its rows do not fit the caller's buffer, with the bytes they take; or gone, its first question in a batch not known here. A question the open batch has no room for is `Full`: Node seals the batch and asks it again before it answers. One no empty batch could hold is refused `too-large`.

**Late** (`stream-numbers.13`): this copy does not lead, or no running call has those numbers, or its handler has ended. Nothing of it is judged.

**The caller's faults**, each a panic before anything changes: bytes that do not read; a root call; a call taken with the link and ask number of a running one.

#### An ask from outside in the own stream

A write, a call or a bare mark from outside that names stream 0 is `forbidden`, before anything of the stream is read. Else one numbered above a slot's sequence would make each later step's write there a repeat, told done and never logged; and one at a step's number would be told that record's answer. The simulator's models take such an ask, but the world never sends one.

#### Sessions that lapsed

Once `#sessions` commits a lapse, Node feeds the session's id to each group of every other open resource (`Input::Lapsed`); a resource opened later is fed the whole set. Every copy keeps it. Stream 0 and a deriver's stream have no lease: feeding one panics. With no session fed the check costs a plain write one load and one branch.
- The first attempt of a fed session past its repeats **ends** the session in this group's log: a refusal record, code 60, on a first send too. A later attempt is `lapsed` with no record, resting on the log end, so it never goes before the end commits (`client-sessions.5`, `.9`). An attempt whose row steps alone could never fit a batch is `too-large` and ends nothing ([SHELL.md](../../spec/SHELL.md) 2.6).
- The end raises no mark and keeps no answer. Were the mark raised, an earlier attempt lost on its way would later read as a repeat and be told done, never having landed.
- The check sits before `gap`, so an old session's numbers never meet `gap`. An attempt taken before the end keeps its answer.
- Ended sessions have two layers, applied and log end, as streams do. A loss forgets an end that never committed.
- With its switch off, `client-sessions.5` lets the attempt go on to the `gap` check, and `client-sessions.9` answers at once.

#### Rows tied to a session

A **tied** row goes when its session lapses (SURFACE 5.17). The tie is the stream of the write that made the row, so it needs no field.
- **Known sessions** (`presence-rows.5`). Node keeps, on each kernel thread, the sessions whose lease row's register it has applied in `#sessions` and whose lapse it has not: `sessions.rs` adds one at the apply of any set of its lease row, in an open-addressing table beside the lapsed set, and takes it out with the lapse; one lapsed never comes back. A tied write of a session neither known nor lapsed is answered `retry` at the door (`route.rs`), where a leading copy hands the ask to its judge, after the hold of a lapse coming: no group judges it and nothing is logged; a lapsed session's goes on, to step 2a. Across kernel threads a step's registers leave by `Node::registers`, and the relay that carries lapses hands them, as form 24, to every other thread but the front, which holds no group, once: one phase, since a thread that does not know one yet only says `retry`. A thread's first open hands it the life's whole set, as with lapses.
- **Two layers**, as the ends' are (Rows with an end): the judge ties and unties the log end, the apply the applied layer. A whole-row write with bit 1 ties its row to the record's stream; one without unties it; a whole remove and an expiry untie it; a field write keeps it. A touch of a row tied at the log end to its own stream logs bit 1, so it keeps the tie. A loss or a drop sets each tie back to its applied value; a gain folds the tail in. A batch put back undoes its ties, last first.
- **Where the ties sit.** Bit 63 of the place's fourth word says a row has a tie, and the ties sit in a side table of the ends' kind (`side.rs`: a table by place, one by overlay id, and a hook told each log-end move), whose hook is the index by session for the removes, one set of (session, row) pairs, so an untied row costs no byte. The ends and the ties are two tables, not one: one entry of both was twice as large, and a follower's rows with an end alone grew from 40 to 69 bytes a row, past SURFACE 5.13's 64. A plain write pays nothing more: a record's bit 1 is tested in the change's arm of its read, and only a record that sets it is checked, from the kind byte, the numbers and the path's count already read; a key leaving the overlay tests one flag, kept for the batch, for both side tables.
- **The removes** (`presence-rows.6`). A fed lapse queues the session on the leader's copy. At the next seal, after the ends', the leader logs an expiry of each row tied to it at the log end, reason 4, while each fits the batch; the rest wait for the next seal. A gain queues each fed session with rows tied at the log end. A group that takes no write still seals, with no wake: the step that feeds the lapse notes the group, as each fact does (a gain, a drop, the `Appended` of a batch a seal filled first), and Node seals the groups a step notes at its end. A follower queues nothing.
- **A marked write, a write in stream 0 or of a stream with bit 63** with bit 1 is `BadKind` where it is read, since no lease binds those streams.

#### A resource that keeps no rows

A resource opened with `rows: false`, which API.md calls a stream (SURFACE 5.18), logs its records and sends them on, and folds none into a store (`stream-rows.1`). Its groups keep no rows.
- **Told at the open.** Node reads `rows` in call 8's options and in form 10's, and nothing else there, and tells each group it holds of the resource by `Group::keep_rows`; `GroupOpts` stays as it is. Such a copy keeps no rows whether it leads or not. `rowless.rs` holds the rest.
- **The judge.** One test a step sends such a group's step to a copy of the judge's loop of its own, built by a const parameter, so a plain step's loop holds no test, and it warms nothing. A batch and a step's question pick their items' judge so too, by one test each, so no item tests the flag. Past step 5, a write is judged by its form alone. It takes a whole-row set with no guard, op, ttl or tie, a batch's item, a marked write and a bare mark; anything else is `no-rows`, final, a remove too, since step 8 reads whether its row is there. It probes no key index and keeps no log-end facts of a key: no place's, no overlay row, no end, no tie. Its answer's version is its record's.
- **The apply** folds no record of such a group's batch. From bytes it is one test a batch, not a record, so a plain group's apply pays one branch a batch. A leader's apply from its tail rows tests nothing: no row such a group's judge keeps has a place or an overlay row, so the walk folds none. The stream table, the slot sequences, the writer time and the ended sessions are applied as any group's. The fold of the log's tail at a gain and after a drop reads no key either. No place, notice, end or tie is made, the row count stays 0 and a snapshot holds no rows.
- **Off** (`stream-rows.1`), the group keeps rows as any group does.

#### Refusals, and what a resend is told

| Kind | Which | Record | When it goes |
|---|---|---|---|
| sent again by the client | `moved`, `gap`, `retry` | none | at once |
| the caller's or left out | `forbidden`, `LEFT_OUT` | none | at once |
| final | `conflict`, `absent-row`, `absent-path`, `bad-shape`, `bad-key`, `no-rows`, `sparse-hole`, `too-large`, `field-ttl`, `cross-partition`, `unencodable`, `room-too-large` | a first send's: none. A resend's, or a marked write's on any copy: an outcome record with its code | with no record, it rests on the log end; with one, at its commit |

A first send is copy 0 (`client-sessions.7`). A resend's refusal is logged so that every copy of the ask gets the same answer though the row changes; the slot's mark then covers it. `too-large` is not logged when even the row's steps could not fit a batch, nor for a call.

**To rest on the log end** is to wait for the open batch if it holds records, else for the newest batch not yet committed, else to go at once.

**A repeat** gets its kept answer once that has committed, or `skipped` once it is no longer kept (`stream-numbers.8`). A kept answer is a code and one version. What the first answer said past it, an op's result, a batch's list, a refused batch's item or a `fenced`'s fence, is read back from the entry of its records (`retell.rs`; SURFACE 5.8 pick 16). A copy of a taken call is `skipped`, once the take record commits.

#### What is kept

| Kept | Where | Goes back at a loss, or a refused batch |
|---|---|---|
| a key's log-end version, presence and "may hold bytes" flag | its place (2.3), or the overlay for a key with no place yet | yes |
| a row's end at the log end | `expiry.rs` | yes |
| a stream's mark and kept answers at the log end, a slot's sequence | `streams.rs`, `seq.rs` | yes |
| answers that wait, op results, batch lists | the tail (2.6) | told `unknown`; dropped with the batch |
| running calls, waiting ends | `calls.rs` | told `unknown`; a batch has none |
| the read's index and folds | `shape.rs` | made again |

A drop is 2.7's.

#### Room and speed rules

- **A plain write pays for nothing it does not use.** Batch and ttl arms are const parameters of `judge_one` or `#[cold]` functions. With no call running, step 4 is two tests and no walk. An `equals` operand is taken inside the read's branch, since before it every plain write paid.
- **Judge a small change here by counts first**, three ways: as built, with one codegen unit, with link-time optimisation. The compiler's layout alone can move a record's count more than the change does, and five timed runs do not settle one or two percent. 5.6, "The cut rule", says when a cut is kept.
- **One stream check** (`Group::stream`) serves writes and calls. A copy for each would save under 1 % of a write step, and would put three rules' sites twice.
- CP1: every buffer keeps its room. The read's table starts at 64 slots, doubles at half full and makes spare fold buffers as it grows; the buffers share one room of at most 4 KiB, and a longer value grows its own. An `equals` compare gives back what it kept past `COMPARED_KEPT`, 64 KiB.
- CP2: a change is copied once, from the ask into the batch. A merge's and a room write's values are too; the keys the judge makes for them are copied twice (the owner's: SURFACE 7.3 item 23), and so is a touch's value.
- CP3: a step's keys are hashed and found before any is judged, and the judge goes on from that find.

**The running calls at once** (CP11). No bound on how many run (V5-61). While any runs, each ask from outside reads its partition's name and walks the list, and each leave closes up the names of those that stay. While an ended call waits for its records, every commit walks the whole list too. The pin holds these bounds, at `n` = 1, 8, 64 and 256 running calls of one stream, an ask or a leave (`tests/run_stream.rs`, feature `tally`):

| | runs walked | names read | names compared | names moved | runs moved |
|---|---|---|---|---|---|
| an ask from another stream | n | 1 | 0 | 0 | 0 |
| an ask from their own stream | n + 1 | 1 | n | 0 | 0 |
| the newest leaves | 3n + 2 | 1 | n | n | 0 |
| the oldest leaves | 2n + 2 | 1 | n | n | n |

Two cuts that read the name only when the ask's own stream has a live run were built, counted and taken out. The first cost a plain write more with link-time optimisation. The second saved 158 to 284 instructions an ask at 1 to 64 running calls and cost 226 more at 256; 5.6's rule cannot keep it, since PK1's frame runs no call. Whether to take it is 7.3 item 17.

This section is held by `tests/judge.rs`, `calls.rs`, `step.rs`, `step_end.rs`, `looks.rs`, `steps_alone.rs`, `run_stream.rs`, `lapse.rs`, `values.rs`, `batches.rs`, `expand.rs`, `now_push.rs`, `ttl.rs` and `cap.rs`, by Node's door row in `tests/node.rs`, and against the plain model by the runs of `crates/sim/src/beside.rs`. `mix.rs` and `mix_calls.rs` hold it to a plain model of their own, `tests/mixes/`.

### 2.6 The tail

`tail.rs` holds what a leader needs between judging a record and applying it: the facts the apply reads, and the answers that wait for a commit.

- **A tail row**, one a record, in the order judged: its slot, sequence, stream and numbers, its kind, where its key sat when judged (a place, or an overlay id the overlay keeps while a row names it), the spans of its field path and value in the batch, its answer's version, and who waits.
- **A batch row**, one a sealed batch: its local number, its entry's index (0 until appended), its term, whether this copy judged it in the term it leads in, its count of rows and its writer time.
- **A rest**, an answer with no record of its own: a first send's refusal, a `skipped`, a repeat whose kept answer has not committed. A call's answer is one too.

**What an answer rests on** is one number: an entry's index, or a batch's local number with the top bit set (`BATCH`). The commit turns the second into the first. Local numbers count on across losses and are never used twice. A batch gone from the tail reads as committed, so nothing may still name a batch that left without its commit: a loss clears every such name, and a drop answers or renames it.

**A loss or a drop costs the tail, never a walk of the places** (PK7). On a leader the log end differs from the applied state only where a tail row names it (its place or overlay entry, its stream, its slot), and in the writer time. A follower's apply writes a place's log end too, but only the applied layer of a stream and a slot, so a gain also walks the streams and slots.

The judge pushes a tail row or a rest, and `Seal` a batch row. `Appended` writes the newest batch row's index and term, with no walk; it panics when no batch waits for its place. `Committed` walks the batch rows newly at or below the index and sends their answers, and the rests now due, in the order judged. `Cut` touches nothing here, since only a follower's log is cut. `Dropped` is 2.7's.

**The apply** reads the tail rows when the oldest batch row is the entry, by index and term, and was judged in the term this copy leads in (`row-store.2`, `.9`): no key hashed, no record parsed. Else it reads the entry's bytes. Then the rows at or below the entry go, at an empty entry too. A batch whose commit was never given may not apply, since its answers have not gone: the kernel panics. A key in the overlay moves to a place at its first whole-row set applied, with the overlay's log-end facts, and its index entry moves with no new hash. A place's log-end facts are left alone when they are past the record: with the record's facts instead, a guard on a later pending version would be refused.

**A run in the apply.** A run is two or more records in a row in one entry, each a field set one text step deep, on one row that is there as applied and has no end (`Rows::can_run`). A merge makes them. The apply folds a run in one pass (`fold_run`), listening or not: the row is read once and written once, then each record gets what its own fold gives beside the row (`Rows::ran`), its notice folded into the run's. `Rows::change` and `Rows::ran` are one law: a step added to one is mirrored in the other, or makes `can_run` false. A row that is not an object folds a record at a time. With the tally, `Group::fold_runs` turns the pass off, for the twin of `tests/runs.rs`. A run is looked for only in a batch that may hold one: from tail rows, one a merge was judged into (`Tail::may_run`) or one folded at a gain; from bytes, one with two records in a row on one key.

**A loss** answers every waiting answer `unknown`, in the order judged, the open batch's too (`writer-judging.3`), then each running call, in the order taken. It puts the log end back where the tail names it (`writer-judging.5`), drops the overlay and its ids in the key index, and clears the open batch, the tail and the term. So a row judged in one term never applies in another, and a seal panics until the next gain.

**A gain** panics on a copy that leads already or while an answer waits. It puts back every stream's and slot's log end and the writer time, then folds each entry past the applied state from its bytes, in order (`writer-judging.5`):

- Each record raises its slot's sequence, notes its number on its stream with the answer a repeat gets, moves its key's log-end facts if it is a change, and pushes a tail row with no reply, so a later loss can put it back.
- Each entry raises the writer time and pushes a batch row that is not this copy's own, so it applies from its bytes. Its head is checked as at the apply. Raft's own empty entry folds to nothing.
- A take record makes no running call: that call ran under an earlier leader. A session's end only ends the session at the log end.

### 2.7 A dropped proposal

Raft may drop the batch just sealed, at a leader transfer for one. A drop with no batch waiting for its place panics. One drop comes after a loss: Node seals at a step's end on what the group knew at its start, so a step whose Raft messages unseat the copy can seal a batch that Raft then drops, as a copy that leads no more drops every batch. The loss was told first and answered that batch's writes `unknown`, so Node steps no drop into a group that leads in no term. The open batch, if any, was judged on that batch's log end, so it goes too. Each answer that rests on either goes at once (`writer-judging.11`):

| What rests on the batch | Answer |
|---|---|
| a plain write's answer: a taken write, a resend's logged refusal, a remove of nothing, a first send's refusal or a `skipped` judged on its log end, a repeat waiting on a kept answer in it | `moved` naming the transfer's target, or `no-leader` when Raft names none |
| an answer to a copy of a call: a repeat waiting on its take record, or a `skipped` judged on its log end; and the answer of a call that ended a lapsed session, or was told `lapsed` | `unknown`: only a plain write's answer names the target |
| a running call whose newest record, its take record or its step's, is in it | `unknown`, and it leaves the running calls, ended or not (2.5) |

Every other waiting answer stays, as a rest on its entry's index. Then the log end is built again: what the tail names is reset, the overlay and the tail go, and the log's tail is folded as at a gain, with no walk of the streams and slots. A drop is rare, so this beats keeping overlay ids alive. An entry of the term this copy leads in folds as its own and applies from the rows the fold gave, which are the rows its judge gave. One whose records did not each make a row, as system records make none, applies from its bytes, as its seal had it, so its records reach Node and count in the group's offsets.

The full-stack world never judges between a seal and its `Appended`; the runs beside the plain model do. Node refuses a write that comes during a transfer before the judge (4.3).

### 2.10 What the kernel holds for the other pages

- **Node** (the server's DESIGN 2.5; SHELL 2.6). `Node::step` puts each input on the tape whole before anything runs, steps it into groups, `flow` or Raft, and folds the effects into the tape's digest. It keeps this crate's walls. How groups sit on kernel threads, and what crosses between threads, is SHELL 2.15 and SHARED (`handoff.rs`, `hub.rs`).
- **`flow`** (the client's DESIGN 2.10). Node owns one `flow::Links` and calls it inside its own step, so everything `flow` reads is on the tape (`input-recorder.1`). `flow` never names the kernel.
- **The slots a group holds** (`slot-table.1`). `GroupOpts.held` is one run of slots, and an ask for a slot outside it is `moved` at once. Node gives group 0 slots 0 to 2,047 and group 1 the rest (the server's DESIGN 2.4).
- **A deriver's marks** (the deriver's DESIGN 2.9). A bare mark writes a record of kind 2 with its output slot, and makes no notice (2.5, "Marks"). A stream with bit 63 set is always a deriver reader's.
- **A session's lapse** (`lapse.rs`; V5-54). Once `#sessions` has committed a lapse, Node feeds the session's id to every other group it holds, by `Input::Lapsed`, and each group ends the session in its own log (2.5, "Sessions that lapsed"). The set fed is not in the group's log: Node feeds it again as it replays `#sessions`.

### 2.11 The storage part's face

*Not built as one piece yet; DISK 6 is the order.* fero asks the storage part two things for each group: who holds it now, and what its newest safe state is. How is the form's own affair. The disk form (DISK) is the one planned for building; a second, tiny form in the test world (DISK D5) holds the face honest. A **place** is where a batch sits in a group's log; a **number** is a holder's, higher than every one before it; a batch is **safe** once no failure the form is built for can lose it, and only then is a write answered.

| fero asks | What it means |
|---|---|
| `make(table, id, groups)` | The id that stands: this one, or the one already there. |
| `find(table)` | Each group's holder, its number and address, and who else could hold it. |
| `join(group, willing)` | Follow the group; if `willing`, the form may make this server its holder. |
| `add(group, number, batch)` | Put a batch at the log's end. |
| `fresh(group)` | A place at or above every batch safe before the ask; the read is answered once this server applied it. Or no. |
| `pass(group, number, to)` | Give the group to a server that follows it. |
| `read(group, from)` | The log's first place and each slot's last change below it, then the safe batches. |
| `rows(group, place, pieces)` | The rows at a place, with each slot's last change, kept in one step. |
| `need(group, from)` | This server needs nothing below the place. |
| `leave(group)` | Stop following and holding. |

| The form says | What it means |
|---|---|
| `start(rows, place, upto)` | The newest saved rows; ready once `upto`, the newest safe place known, is applied. Again, whole, if the log this server needs is gone. |
| `safe(place, batch)` | The next safe place, in order, to every server that joined. |
| `holder(server, number)` | Who holds it now, at each change. |
| `gained(number, tail)` | This server holds it; `tail` is every batch past what it was told is safe. |
| `placed(place)` | In the same step as `add`, before anything is written. After it only `safe` or `lost` ends the batch. |
| `dropped(rest)` | In place of `placed`: the batch is surely not stored. |
| `lost()` | No longer the holder, found by the form itself within seconds, before any later `gained`. A batch placed and not safe is then unknown. |
| `write(records)` | The form's own records (a copy added, a machine gone), for the next batch. |
| `want rows(since)` | Hand over the rows, or those changed after a place. |
| `room(level)` | Enough; short (removes, sessions and calls); low (removes only). |
| `waits(for whom)` | It cannot go on; adds stay where they are. |
| `broken(why)` | Gone back in time or damaged; the group stops until a person acts. |

**What every form promises.** (1) Once a server gained number n, an `add` with a lower number is safe only if n was given its batch, and a `fresh` only if asked before n was gained. (2) Whoever gains a group is given every batch ever told safe, at the same places. (3) Nothing appears later at a place the new holder had not seen, or below its own. (4) A safe place has every place before it safe, and half a batch is never seen. (5) A place is never free twice, also after old log is deleted. (6) A lost answer is not a no: the form looks and compares, and until it knows says nothing or `lost`, never `dropped`. (7) `start` and the places after it fit, with no hole and none twice; of two `rows`, the higher place wins. (8) One name, one table: unsure, `make` waits. (9) It waits rather than guesses; only a person says "go on without".

**What fero promises back.** It adds only with the number it was last given, applies only what is `safe`, gives each write an id so a write sent twice counts once, never answers a client before `safe`, and never sends a placed batch again as a new one. Who should hold what is fero's (`willing`, `pass`), not the form's.

**Where it is in the code today.** A group's core hears `Gained`, `Appended`, `Committed`, `Apply`, `Dropped` and `Lost` (`input.rs`), and `Fact::Leader` is `holder`. `Drive` (`consensus/mod.rs`) has `propose` for `add` and `read_index` for `fresh`; Raft's term is the number, and no file above `consensus/` names the Raft crate. `NodeOut.rows`, `backs`, `restores`, `NodeIn::Durable`, `Boot` and `Back` run between the disk form's voting half, here, and its files in `io`, and stay inside the form. `NodeOut.stores` is `make`; `NodeIn::Free` is where `room` comes from; `read` is `NodeIn::Log`, fed only by the test world; `snap.rs`'s `Cut` is `rows`, not called yet. What does not fit yet: the look after a flush is one a server (DISK makes it one a group); a lost hold stops the process (DISK: `lost` for one table); a copy's id comes from the server's name and disk (DISK 2.9: from the root); `find` has three homes; a follower with no copy of its own is not built (DISK D4). The voting half stays in the kernel: it is replayed with everything else here, and moving it would add a thread hop to each commit.

## 3. Bytes

### 3.1 SHAPES comes first

The kernel writes SHAPES's bytes and no form of its own. A change to a byte changes SHAPES first, then the goldens (3.5), then the code.

### 3.2 What the kernel writes, field by field

SHAPES 5.1 to 5.3 hold the tables. These are the points where the kernel narrows them, or where a reader goes wrong:

| Field | The kernel |
|---|---|
| a record's kind byte, bit 5 (`at`) | never sets it. The judge takes no insert, and an insert in an entry is a fault |
| bit 6 (a mark) | sets it exactly on a stream with bit 63 (`ask::check_mark`). An ask whose two disagree is left out |
| bit 7 and field 12 (the row's end) | sets them only on a whole-row set with a ttl, an op with one, or a touch |
| fields 5 to 7 | the writer's stream, number and floor, in every record the kernel writes. A handler's writes and an expiry go in the slot leader's own stream, 0, with the slot sequence as their number and floor |
| field 11 of an outcome | the key, then the outcome: 1 a refusal and its code, 2 a remove of nothing, 3 a call taken, 4 a room write that made no record |
| a batch's field 5 (base offset) | the log end's next record offset, built again at a gain. A group's first record has offset 1 |
| a batch's index | not in the batch: it is sealed before Raft gives the index |
| the slot | the low bits of FNV-1a 64 over the partition step's payload, with no tag and no length: 12 bits for 4,096 slots. The TypeScript client must route the same way |

### 3.3 The key's split

A record's key is the row at depth 1, and the partition and the row at depth 2, then its fields (`record-key.1`). The bytes say where the row's key ends: a key is two lists, the row key's steps, then the field path's steps, each with its count. The ask carries the same form, so a change is copied once from ask to record (CP2). `data` sees one list, since a client's decoder joins the two (`data-lane.3`).

The other way is one list, with the resource's depth saying where the row's key ends. It saves a byte a record and needs one depth a resource, which the simulator's runs break. The choice is a draft that gets hard to undo (SHAPES question 34; 7.2).

### 3.4 The plain model reads SHAPES too

`sim`'s `beside/shapes.rs` is a second SHAPES codec, written from the tables and sharing no code with `wire` (1.2). It is a test oracle and never ships. It is built another way on purpose (trees that own their bytes, a CRC a bit at a time), so that it does not repeat a mistake of `wire`'s.

The plain model writes the whole batch, with its own term, checksum and base offset, which it gets by counting records, and a run compares it with the kernel's byte for byte.

### 3.5 Goldens and fuzz

- **Goldens**: `crates/wire/golden/*.txt`, one case a file: its meaning as JSON, then its bytes in hex with the SHAPES field each belongs to. The bytes are made by hand from the SHAPES tables, **never by an encoder**. `wire`, the plain codec and the client's codec are all tested on the same files.
- **Fuzz**: `crates/wire/tests/fuzz.rs`, a seeded loop over the strict readers, with written, mutated and random bytes. It feeds floats in forms that are not legal, since the round trip alone cannot see one. The gates run 40,000 rounds from a fixed seed; run it long, with `WIRE_FUZZ_ROUNDS` and `WIRE_FUZZ_SEED`, at any change to a reader. An input that fails gets a test of its own.

### 3.6 The edit laws and `data` 5's edges

A server folds a field edit into bytes, and a client folds the same record through `data` 5's lane into objects. The two rows must be the same (`fold-all.1`), so `wire::edit` follows `data` 5 (NOTES 50):
- a write that leaves the leaf as it was, by `Object.is`, changes nothing. An object, an array or bytes are never the same, even when equal. Every other value has one legal form (SHAPES 4), a NaN and a whole-number float too, so comparing the bytes is enough: a NaN over a NaN changes nothing, and -0 is not 0;
- so a write of `undefined` to a field the row lacks writes nothing, and a remove of a field that holds `undefined` removes nothing;
- a step through something that is not an object makes a clean `{}` there;
- a new key goes after the others.

The version moves even when the value does not (`row-version.1`).

**Where the laws are not enough**, the judge refuses the write before it reaches the fold (`shape-rule.1` to `.3`; 2.5, "Shape rules"). One of its refusals, `sparse-hole`, stands where `data` 5 throws.
- Two edges are taken and copied from `data` 5. A write to an index inside an array, or at its end, keeps the array. A write below bytes at an index or `length` spreads the bytes into keys `0`, `1`, and on, with their numbers; so does a remove of one of the numbers, for those left. The keys nest one deeper than the bytes did, so where that passes 60 the remove is `bad-shape`, logged on a resend: no copy could read a record of that row, and a client sends such a remove, since the row alone shows it.
- A step by one of the other eleven names of `Object.prototype` is left out, with the internal code (7.3 item 11). It is not copied, because `data` 5 reads a step as a JavaScript property: an inherited name reads what the prototype holds, so the two sides would split, and engines differ in it. `wire`'s edits refuse those names themselves too (`Refused::Inherited`).

### 3.7 The CRC

One CRC-32/IEEE a batch, over fields 1 to 9, made in the kernel's seal and checked once by each receiver (`batch-checksum.1`). A leader does not check its own batch when it applies it from its tail rows.

The form is slice-by-8 in safe Rust, with tables made at compile time. Slice-by-16 was tried and not kept (5.6). Anything faster needs SIMD, so `unsafe` or an outside crate, and the kernel takes neither. The rival core ran with its checksum off, so the CRC is a named line of the ratio (5.6). Risk 6 in 7.1 says when it could leave the kernel thread.

## 4. Rules and plants

### 4.1 The switchable ids

An off form is a block (skipped), a guard (lets all through) or a value (the plain input). An `off` expression reads only values the marked code reads too, since without the `switch` feature the macro drops it. A marker lands in the commit that writes its site. `node tools/rule-scan.mjs` lists every site.

| Id | Site | Off form |
|---|---|---|
| `writer-judging.1` | `end.rs` | value: `va` and `pa` for every read |
| `judged-writes.4` | `judge.rs` (the record), `end.rs` (presence for a remove) | block: a remove of nothing logs nothing; and a remove reads `pa` |
| `fold-all.2` | `end.rs` | guard: the overlay not looked at |
| `slot-sequence.1` | `batch.rs` | value: the applied sequence |
| `stream-numbers.4` | `streams.rs` | value: the applied mark |
| `stream-numbers.5` | `batch.rs` (the record's number), `apply.rs` (the applied mark) | value: the number written as 0; the mark not raised at apply |
| `stream-numbers.6` | `judge.rs` | guard: no gap check |
| `stream-numbers.7` | `judge.rs` | guard: a repeat judged again |
| `stream-numbers.8` | `streams.rs` | value: a kept answer taken as committed |
| `stream-numbers.9` | `streams.rs` prune | value: prune everything |
| `client-sessions.7` | `judge.rs` | value: every refusal logged |
| `judged-writes.1` | `judge.rs` | guard: every guard passes |
| `judged-writes.6` | `judge.rs` | guard: the field write is taken |
| `record-key.1` | `judge.rs`, `apply.rs` | value: the slot from the whole row key |
| `writer-time.3` | `batch.rs` | value: the clock as given |
| `batch-checksum.1` | `batch.rs` | value: CRC 0 |
| `writer-judging.2` | `tail.rs`, a resend's refusal | value: answered at once |
| `writer-judging.10` | `tail.rs`, a taken answer | value: answered at once |
| `writer-judging.3` | `lead.rs` lost | block: no `unknown` |
| `writer-judging.5` | `lead.rs`: the reset, the tail fold, the overlay drop | block |
| `writer-judging.11` | `lead.rs` dropped | block: the dropped batch's log end kept |
| `row-store.1` | `place.rs`, `apply.rs` | value and guard: the new place takes the record's version; the index skipped |
| `row-store.2` | `apply.rs` | value: always from bytes |
| `row-store.9` | `apply.rs`, `lead.rs` | guard: tail rows matched by index alone, kept across a loss |
| `fold-all.1` | `fold.rs` | block: field writes and field removes skipped, the version still moved |
| `row-version.1` | `fold.rs` | value: a field write or a field remove leaves the version |
| `row-store.3` | `window.rs` | value: read as applied now |
| `row-store.4` | `window.rs` | block: no notice at a listened take |
| `shape-rule.3` | `end_value.rs` | guard: the field write is taken |
| `shape-rule.2` | `judge.rs` | guard: the write or the remove is taken |
| `shape-rule.1` | `end_value.rs` | guard: the write is taken, and the apply's fold makes a clean `{}` for the parent |
| `stream-numbers.12` | `step.rs` | value: the call's stream and number |
| `stream-numbers.13` | `step.rs` | guard: a late question judged, while the copy leads |
| `writer-judging.9` | `step.rs` | guard: no guard check on a step's write |
| `stream-numbers.16` | `run_stream.rs` | guard: not refused, so the steps below judge the write |
| `stream-numbers.5`, one more | `calls.rs` | block: no take record; the call still runs |
| `writer-judging.10`, one more | `calls.rs` | value: a call answered at its handler's end |
| `method-steps.2` | `step.rs` | guard: a look's writes are put back before it reads |
| `method-steps.4` | `step.rs` | guard: a step marked is no clash |
| `method-steps.5` | `step.rs` | value: an end that wrote nothing waits for nothing |
| `writer-judging.6` | `whole.rs` | guard: what was judged before a refusal is not put back |

Each of these 38 ids turns the runs beside the plain model red when it is off (`crates/sim/tests/kernel_beside/switches.rs`), and at least one event table (5.2) or a named kernel test (5.4, gate 10). A deriver's sites are 4.2's.

**Sites the table leaves out.** `fold-all.1` and `row-version.1` are also read in `apply.rs`: off, a run of field sets folds a record at a time, so the site in `fold.rs` still bites. `batch-checksum.1` also guards a member's entries at the link's read (`consensus/verbs.rs`). `row-store.4` is read twice in `window.rs`, both at the take: at a listened take's notices, and at the choice to read again. `row-store.9`'s site at the loss is seen alone only by `tests/lead.rs`, with `tally`, since the apply's own check of the term covers for it. `row-store.3` off turns off only the read by key. `row-store.2` off changes no answer, so only a count shows it.

### 4.2 A deriver's sites

`srchi-marks.12` (`judge.rs`, `bare`; off: no record), `srchi-marks.14` (`streams.rs`, `marks_of`; off: the log end's marks) and `srchi-marks.6` (`judge.rs`, `refuse`; off: a marked refusal goes as a plain one, so a first send's leaves no record). `bare` also gives `stream-numbers.6` and `.7` a second site each. The runs beside the plain model send no marked write, so only the tables KM1 to KM7 reach them (5.2). The deriver's DESIGN 4.1 counts these ids.

### 4.3 Ids held without a switch

- `writer-judging.7`, the order: one stage list in `judge.rs`, and the runs beside the plain model, which judges in the same order.
- `fold-all.3` and `writer-judging.4`: by structure (`tests/rules.rs`).
- `slot-table.1`: an ask for a slot the group does not hold is `moved` (`GroupOpts.held`, 2.10); unit tests hold it.
- `slot-table.2`: the same act as `writer-judging.2` and `.10`, in `tail.rs`.
- `writer-time.1`, `.2`: Node's, in `time.rs`: the median of the members' clocks. A group takes the clock its seal is given.
- `raft-leader-transfer.2`: Node's, in `route.rs`: a write during a transfer is `moved`, before the judge.
- `client-sessions.5` and `.9` have switches, but the event tables and the runs beside the plain model feed no lapse. `tests/lapse.rs` holds each with its switch off.

### 4.4 A rule switched off in a test

The switch is one atomic for the whole process, and the tests of one binary run on threads. So no `cargo test` switches a rule off in its own process: a test that needs a rule off runs a copy of its own binary, by `rule::copy`. Write what must go red before the first run, and change it after only with a reason.

## 5. Tests and gates

### 5.1 By tier (BUILD 2.5)

| Tier | What holds it |
|---|---|
| T0 | the lints; `tests/rules.rs` in `wire`, `kernel` and `sim` (1.2); `node tools/kernel-switch.mjs` (1.3) |
| T1 | the crates' own tests; the event tables (5.2) |
| T2 | the runs beside the plain model (5.3); the full-stack world (the server's DESIGN 5.1) |
| T4 | 4.1 to 4.4 |
| T6 | the codec guard, `node world/guard.ts` (SHELL 5.6) |
| T7 | the fuzz loop, `crates/wire/tests/fuzz.rs` |

### 5.2 Event tables

`crates/sim/src/kernel_events.rs` lists 37 tables, and its folder holds them: 30 for the page's events E2 to E13, and the deriver's seven, KM1 to KM7. Each is a list of inputs through the door and the facts expected after each, with no Raft and no world.

- Write the expected facts by hand from the page, 2.5 and 2.7, never from what the kernel gives.
- `every_kernel_rule_bites_in_its_pinned_tables_and_no_other` (`crates/sim-run/tests/kernel.rs`) pins which tables each id turns red, and which ids turn none red. A new step in a table may not change that list without a reason.
- `sim-run kernel-events --off <id>` wants at least one table red with the id off.
- Where a table takes several calls of one stream, and a write of it, give each call a partition of its own: a write behind a live call to its partition is refused `retry`.

**What no table can show** gets a fixed test in `crates/kernel/tests/`: a panic, a call's kept `skipped`, a buffer's room used again. Two in `step_end.rs` hold the count of calls no take has handed up yet. An end before any take: only the other calls go up. An end answered at a commit while a newer call waits for its take: the newer call still goes up.

**The names' room.** A partition's name left behind when a run leaves (2.5) changes no answer and shows only as room, which only the `tally` feature reads. `run_stream.rs` holds it where that feature is on; `tests/alloc.rs`, whose gate names the feature, holds the end answered at once and the drop.

### 5.3 The runs beside the plain model

`crates/sim/src/beside.rs` runs two copies of one group, with no Raft and no world. A seed draws each step: a batch of asks, a step's question, a seal, an append, a commit, a gain, a loss, a drop, a cut, a restart, a take or a read. After it the kernel and the plain model must agree on the judgements, the answers at once and those that waited, the log end, the batch byte for byte, the rows, and what a take tells.

- **Four kinds of run**: `writes`; `calls`, which adds calls; `steps`, which adds steps' questions too; and `many`, writes with up to 64 asks a step on 1,200 keys.
- **What the runs must see.** `crates/sim/tests/kernel_beside/` pins a list of cases for each kind, such as a repeat told from a call still running or a guard read on a row not yet applied, and is red when one is not met.
- **They can fail.** The same tests run each id of 4.1 switched off: the runs must go red for those and for no other id the kernel marks.
- **No client sends a call again once a leader took it** (V5-52). That needs a real client, so the full-stack world holds it: a call told `skipped` has no value, and `call-ends` wants each call's own (the server's DESIGN 5.2).
- **By hand**: `sim-run beside <kind> <first seed> <count> [--off <id>]`. A seed's line ends with a hash of all it did, so a refactor can be held to the build before.

### 5.4 Gates on every change

The gates are rows of [tools/gates.mjs](../../tools/gates.mjs): the quick set before every commit, `--full` before a tip is named for merging, `--only <row>` for one, `--list` for the commands. Code and pages cite the kernel's gates by number:

| Gate | Rows |
|---|---|
| 1 | `fmt`, `clippy`, `clippy-kernel` |
| 2 | `test`, `test-kernel` |
| 3 | `raft` |
| 4 | `wasm`, `wasm-trap`, `wasm-full` |
| 5 | none: it was probe P2's world, which is gone |
| 6, 10, 11 | none: run by hand, below |
| 7 | `rule-scan`, `ledger` |
| 8 | none: it was a shard of a world that is gone. Gate 2 holds the runs beside the plain model |
| 9 | `kernel-vs-best`, timed |
| 12 | `alloc`, `kernel-switch` |

The kernel has rows of its own in gates 1 and 2 because a workspace build turns `switch` and `tally` on for it: only a build of the kernel alone checks it without them (1.3). What the rows cannot say:

- **Gate 4** shows that the kernel runs the same native and as WASM. `wasm-trap` plants a machine-sized number, and the lines must then differ, so the compare can fail. After a change to `crates/wasm/compare.sh`, run its `selftest` too.
- **Gate 6: trace hashes do not move.** On a commit that touches `sim`, the lines of `sim-run beside` and the full-stack world's kept lines ([world/sweep/](../../world/sweep)) stay the same byte for byte, unless the commit says which move and why.
- **Gate 9** runs on every change to `wire` or `kernel`. The run ends `FAIL kernel-vs-best` while any pin is over its bar, so it is read line by line (5.6, "How a run is read").
- **Gate 10: a touched rule must bite**, from the commit that adds its marker on. For each id whose marker the diff adds or moves (`rule-scan --list` on both sides), switch it off: `sim-run kernel-events --off <id>` must end `ok`, and `sim-run beside steps 1 20 --off <id>` must end `FAIL`. Both are pinned: the tables each id turns red by `every_kernel_rule_bites_in_its_pinned_tables_and_no_other` in `sim-run`, where an id with no list is red, and the ids that turn the runs red by `kernel_beside/switches.rs`.
  - A site that no door input reaches bites in a named kernel test, which runs a copy of its own binary with the id off.
  - The deriver's mark sites bite in `kernel-events` alone. `srchi-marks.6` bites only in table KM3.
  - Some sites have one witness in a kernel test: `row-store.1` where a place is read (`tests/store.rs`), `row-store.9` at a loss (`tests/lead.rs`, with `tally`). `row-store.2` is seen by its counter alone.
- **Gate 11**: a commit that touches a `stream-numbers` site runs P5's two models ([probes/p5](../../probes/p5/README.md)) and the required runs of [models/call-stream](../../models/call-stream/README.md) before it merges.

### 5.5 Counted pins

These pins are counts, so they bite the same on any machine. The counters are the cargo feature `tally`, and each sits inside what does the work, so it counts whoever calls. What no counter can see is held by a scan of the source for listed words (`tests/rules.rs`, `tests/alloc.rs`), with a reason beside each allowed site. A scan cannot see a word it does not list or a file it does not read.

| Pin | What it holds | Where |
|---|---|---|
| CP1 | In steady state no heap allocation a record, and at most one a batch (the buffer Raft keeps). The frame is below. | `tests/alloc.rs` |
| CP2 | A record's bytes are written into the batch once, and its change is copied from the ask once. The keys made for a merge or a room write are copied twice, their values once; whether that stands is the owner's (SURFACE 7.3 item 23). | counters in the record writer; `COPY_SITES` in `tests/rules.rs` |
| CP3 | A judged record makes one key-index find and one stream-table find. The slots a find reads are counted too, so a walk begun again shows. A bare mark makes one stream find and no key find. | `tests/judge.rs`, `tests/tail.rs` |
| CP4 | A leader's apply of its own entry hashes no key and parses no record. A new row in groups alone has its partition's step hashed, once. | `tests/tail.rs`; a scan |
| CP5 | While nothing listens, a notice is flags, place and version, 40 bytes in memory (`row-store.4`). | `window.rs` |
| CP6 | The bench runs with `kernel::SWITCHED` and `kernel::TALLIED` false, checked as it compiles. The kernel's own graph has no package with `switch` on. | the bench; `tools/kernel-switch.mjs` |
| CP7 | The kernel has no lock, atomic, `Arc`, static or use of an address, and builds without `std`. The one atomic is in `crates/raft/src/seeded.rs`, touched by the kernel thread alone. | a scan in `tests/rules.rs` |
| CP8 | A plain write is never handed up: `Effects::calls` holds only calls (`writer-judging.9`). | `calls.rs`, the one place that fills it |
| CP9 | A steady record touches at most 6 tables (key index, places, stream table, slot sequences, tail rows, window) and a batch 2 more (batch rows, writer time); never the overlay, long rows or rests. Outside the batch it writes its value once and a fixed part. With a take each step: 7 tables, and a 32-byte `Saved` with the row's old value. It reads 306 and 338 bytes a record; no bar on that number (7.3 item 8). | `tests/tail.rs` |
| CP10 | A steady answer is kept in its stream's own record, with no block of its own (`HOME` is 1). `Stream` is 128 bytes, aligned to 64, with all that the judge reads (slot, stream number, log-end layer) in the first line. `Kept` is 32 bytes. | `streams.rs` |
| CP11 | What the running calls' list costs an ask and a leave, by the bounds of 2.5, "The running calls at once". No bar on time and no bound on how many calls run (V5-61). | `tests/run_stream.rs` |
| PK7 | At a loss: no place read, and at most one place, one stream and one slot reset a tail row. At a drop, a folded record adds three reads and one write of its place, one stream touch and two slot touches. | `tests/lead.rs`, table E9 |

**CP1's frame.** The draw is steady: known keys, noted streams, tables that do not grow. It holds whole-row sets across the 88-byte line, rows of 20 keys, field writes of the same and of another length, field removes, removes and re-adds, a listening take each step, calls with up to two writes, bare marks among removes of nothing one round in four, and one ask refused `retry` behind a live call. Seed 7, 2,000 warm-up rounds, then 8,000 rounds of 8 records in which no buffer may grow. If one grows, find the cause and widen the warm-up's worst case; never narrow the draw. On other seeds the long rows' buffers can still grow later (7.2). The batch half's steady heap calls past the one are listed with their reasons in `CONSENSUS` and `PORT_STEADY`; it keeps its bar, and a miss stays a miss (V5-63).

Not built yet: `perf/alloc/`, a crate outside the workspace that counts heap calls with an allocator of its own. It needs one `unsafe` (7.3 item 12). Until then CP1 is a scan and a test of the buffers' room.

### 5.6 Timed relative pins, and what best never paid

The pins time the kernel against **best**, the fastest core probe P4 found, kept as a crate beside the bench (`perf/kernel-vs-best/best`). The bench is [perf/kernel-vs-best](../../perf/kernel-vs-best/README.md), whose page has the readings so far. A pin is **judged** on the owner's laptop, on and idle (V5-47); a cloud box's reading is provisional (V5-48). A bar only tightens.

#### The pins

The readings are the laptop's ([its sheet](../../perf/laptop/results/2026-12-20/sheet.md)): the middle of three runs each way, as built / with link-time optimisation. Three numbers are 1, 8 and 64 writers.

| Pin | What it times | Bar | Laptop, judged |
|---|---|---|---|
| PK1 | the whole step, whole-row sets on known keys, 1,000,000 rows, against best | 1.8 times at each writer count (V5-47) | **over**: 2.492, 2.827, 3.319 / 2.543, 2.905, 3.456 |
| PK2 | PK1 at 10,000 rows | 1.8 times, read as PK1 (V5-48) | **over**: 2.943, 3.225, 3.571 / 3.196, 3.429, 4.027 |
| PK3 | the step with a field write of `n` on rows `{name: 'user', n}`, against best's field write | 2.437 times (V5-47, V5-48) | **over**: 2.801 / 2.870 |
| PK4 | a follower's apply from bytes and its take, against best's apply of the same records | 4.278 times (V5-47, V5-48) | holds: 4.023 / 4.093 |
| PK5 | `wire::crc` alone over the same sealed batches, the median | 32.2 ns a record (V5-48) | holds: 25.6 / 25.5 |
| PK6 | the apply of 4 batches committed together, against the kernel's own apply at once | 1.268 times (V5-48) | **over**: 1.390 / 1.436 |
| PK8 | find and set with places in words, less the same with places in bytes | 48 ns a record (derived from "places in words" below) | holds: 19.8 / 16.9 |
| `equals` | `wire::value::equals` on two values, against the strict read of one of them: 9 wide or deep cases out of order, an equal and an unequal pair, with and without kept room, 36 lines | 5 times on every line (V5-70) | not read against this bar yet; on a cloud box 1.20 to 2.21 (provisional) |

PK1, PK2, PK3 and PK6 are owed by the first release (V5-63). The time to change, projected to a kernel of 10,000 lines ([probes/p3](../../probes/p3/README.md)), reads 16.49 s on the laptop against 30 s.

#### What every frame shares

A later reading must match all of this, or it is a new frame and says so.

- A step is 256 asks. A round is 2,000 steps (512,000 asks). One round goes untimed, then 21 are timed, the forms in turn, and a line is the median of the rounds' ratios. 4,096 slots. Huge pages off. Each form has a store of its own.
- The build profile is the repo's, copied: `opt-level` 3, overflow checks on.
- A client outside the clock makes the asks and hears the answers. Each ask is guarded by the version it last heard.
- `tags` is one text on both sides, kept so that all readings share a frame.
- After the untimed round both sides must hold the same rows and have taken the same asks. For PK4 the followers are compared. For PK6 only counts are: the late side must have taken fewer.
- The clock is checked: what no part covers is 0 to 15 ns a record, and the CRC alone is at most the seal's part and 15 ns.

#### Each pin's frame

- **PK1.** Each side's parts are timed alone, and their sum is the step. The kernel's: the ask read, `Asks` with its warming, `Seal`, `Appended`, `Committed`, `Apply` from the tail rows, `Take`. Best's: `judge::parse`, `Rows::find_all`, `Rows::logend`, `Judge::decide`, `Rows::set_logend`, `Judge::encode_in_place`, `Batcher::close`, `Rows::apply_ops` with lean notices, `Rows::take`. The writers are 1, 8 or 64 streams. The two are not alike, and no number is adjusted for it: best has no CRC, streams, kept answers, tail or commit, reads an ask less strictly, and runs without its lock, clock and chunks.
- **PK2.** Keys `u0` to `u9999`. About 1.3 % of the asks meet a row already written in their step and are refused by their guard, on both sides.
- **PK3.** Each apply comes before the next asks, so a field write under an apply lag has no timed frame (7.2).
- **PK4.** The kernel's `Input::Apply` and `Take`, against best's `Store::spans`, `begin_batch`, `apply_spans`, `end_batch` and `take`.
- **PK6.** Four steps are judged, sealed and appended, then one `Committed`, four applies and one take. Only the apply is timed.
- **PK8.** The store alone: the key hashed, found and compared, then the whole value and version set, with the bench's own warming. `calls.mjs` first checks that both place forms are called alike, or the run stops.

#### How a run is read

- PK1 and PK2 must hold at each writer count, as built and with link-time optimisation. The other pins are read as built. On the laptop: six runs, the two ways in turn, the middle of three each way.
- On a cloud box, a PK3 to PK6 line over its bar is a provisional finding, written down with its numbers and never run again to make it pass. Every line but those and PK1's and PK2's must read `ok`.
- While PK1 or PK2 fails, the middle of three new runs above the highest kept one is a rise. It is looked into and written in STATUS, never run again until it passes. PK2's highest kept on the cloud box: 3.041, 3.826, 4.900 as built, 3.223, 4.228, 5.963 with link-time optimisation (provisional).
- One form's runs spread by up to about 10 %, so a small change is read by counts: the bench's `count` under cachegrind, 200 steps less 0, last level 2 MiB. Read them as built, with one codegen unit (what the code itself costs) and with link-time optimisation, the builds made in one folder in turn and run from one path with arguments of one length.
- `plants.mjs` must end `ok plants` after a change to `calls.mjs`, `run.sh`, a place form, a frame or its check, or the toolchain.
- A new pin's bar: three green runs at one clean commit with no build running. The bar is the highest, rounded up, written in a commit of its own before the next kept run.

#### The cut rule

A change made for speed is kept only if all four hold.

- **(a)** Every gate is green and no answer changes (gate 6, the kernel's tests).
- **(b)** The cut names the writer count it aims at and what it should save, before its runs. Then at least five kept runs of the cut and five of its base (the commit before), in turn, each way; only these count. At the aimed count every run of the cut is below every run of the base, each way. At each other count the cut's median is not above the base's highest run.
- **(c)** Cachegrind's counts at the aimed count bear the median time saved, as built. The most they bear is the instructions saved times the base's time an instruction, plus the last-level misses saved times the base's time a miss, where each of those times is the base's whole step over that count. A rise in either is taken off.
- **(d)** It changes nothing that is the owner's: a byte shape, a promise, a rule's text or a new id, a rule budget, a bar, a refusal's name outside SHAPES 11.7, a second `unsafe`. If it does, it is a card first.

Small cuts may be stacked and judged as one by (b); (c) holds for the whole stack and is shown for each part. A run cut short is made again in its place. (c) gives no credit to a cut that shortens a chain of waits or overlaps misses; loosening that is the owner's (7.3 item 8). A cut that PK1's frame never reaches cannot pass (b).

#### Cuts tried

Kept: the newest answer held in the stream's own record (CP10), and a row's tags taken from the strict read's one walk of the value.

Not kept; do not try them again as they were:

| Cut | Why not |
|---|---|
| stream finds warmed in passes of their own in the judge | saved about 210 ns at 64 writers (provisional), but failed (b) at one writer, and (c) credits no overlap. The best candidate if (c) changes |
| the same finds and marks in one pass; `Stream` aligned to 128 bytes; chunks of 256 or 4,096 places; 16 or 256 index tables | saved nothing |
| a pool of kept answers apart from the stream | slower than inline at 64 writers |
| warming the kept answers' blocks or the applied layer | failed (b) or (c) |
| stacks of small instruction cuts (the change by reference, varints pushed straight in, an ASCII test before `from_utf8`, fixed-count word copies, the ask read inlined) | failed (b) or (c) three times: 5 to 10 % of the step sits inside the runs' spread |
| the CRC by 16 bytes a step (it is by 8) | saved about 10 ns where the counts bear 2: (c). A SIMD CRC needs `unsafe` or a target feature: (d) |
| the apply's stream notes in a pass of their own; a leader's apply warming its places | better at 64 writers but over at 8; inside the noise |
| a field write's depth kept from the read; the partition's name read only when the ask's stream runs a call | PK1's frame reaches neither, so (b) cannot hold. The owner may take the second (7.3 item 17) |
| a stream's record found with no index | moves the ids that tail rows and views hold: more than a cut |

Open, not dropped: a follower's apply that warms its places (7.2).

#### What the kernel adds over best

Each cost, why it is paid, and its pins:

- the CRC at the seal: `batch-checksum.1` (PK5, PK1);
- places in words, 10 to 48 ns a record: ROWSTORE part 2 (PK8);
- a tail row a record: `row-store.2`, `writer-judging.10` (CP1, CP9);
- the apply a round trip later, on places gone cold: Raft commits first (PK6);
- a stream-table find: `stream-numbers.4` (CP3, PK1);
- the strict read of each ask: SHAPES 4 (PK1);
- kept answers, on every copy: `stream-numbers.8`, `.9` (CP1, CP9, CP10);
- the overlay, only when the index misses: a new key has no place yet (CP3);
- a copy of the row's old value: `row-store.3` (CP9);
- the key index's room, counted a table a step: the step's new keys go in after its warming (CP3);
- the keyed hash: keys picked to collide (2.2; PK1).

Where the gap is (provisional): at one writer it is instructions, about 2.4 times best's, in the strict read, the judge, the apply, the CRC and the commit. With more writers it is the stream table's find, which goes from 0.36 to 2.11 last-level misses a record between 1 and 64 writers.

## 6. Order of work

What this page designs is built, but for:

- the cuts owed for PK1, PK2, PK3 and PK6, due by the first release (V5-63; 7.2);
- the warming of the apply from bytes, and rules that give room back (7.2);
- the read of system records in a group's log, which comes with healing (7.2; HEAL 6);
- the drop of a window that grows past a set size, `row-store.8` (HEAL 2.16);
- the counting allocator, if the owner allows it (7.3 item 12).

## 7. Risks, open points and owner points

### 7.1 Risks

- **3. Two codecs by one hand.** The plain model's own SHAPES codec may repeat a mistake of `wire`'s. Three things hold this: golden files made by hand, which both codecs and the TypeScript client's read; a different structure on purpose (3.4); and the import walls of [crates/sim/tests/rules.rs](../sim/tests/rules.rs). Two gaps stay. A mistake in a golden file itself passes. And a scan of words cannot follow a call through a method of a type `words.rs` defines, nor through a module it names: only a reader of types could.
- **6. The checksum runs on the group's kernel thread.** It took about 13 % of a record's time in the probe (provisional). Moving it to the journal thread would reword `batch-checksum.1`, whose text stays as it is (V5-63). The move comes back only if PERF-09 misses because of it.
- **10. Native and WASM may split.** The WASM build is 32-bit. The walls ban `usize`, floats and target `cfg`s, but cannot see a `usize` the compiler infers. The backstop is gate 4 (5.4), which runs the same seeds on both builds: [crates/wasm/compare.sh](../wasm/compare.sh) for the runs beside the plain model and [full-compare.sh](../wasm/full-compare.sh) for the full-stack world. A split that only other seeds reach is not ruled out.

### 7.2 Open points (the builder's)

Points about bytes:

- **The key's split** (3.3). A record's key is two lists, the row key's steps and then the field path's. The other way is one list, with one depth a resource. Either way `call-path.1` needs the resource's depth, since a call aimed at a whole partition reads like a depth-1 row's key. Closes with SHAPES question 34, before SHAPES is fixed for the build.
- **A row key's number step and text step with the same digits.** `5` and `"5"` are two keys, in two slots, but one step in a field path. A fero client sends every number step as text (`write-surface.1`), so only another client can meet this. Settled with question 34.
- **A system record in a group's log.** `wire::system` draws the bodies, `found.rs` writes them and `home.rs` takes them. But `wire`'s record reader still refuses kind 4 as `MustUnderstand`, and Node does not call `home.rs` yet. So a group whose log held one could not apply it. Closes when healing is wired (HEAL 6).
- **Whether `stale-attempt` (145) stays a code.** SHAPES 11.7 and the client name it, but no rule has made it since V5-30. Drop it or give it a rule, before the codes are fixed for users.

Points about behaviour:

- **A first send's refusal below bytes.** A first send's final refusal leaves no record (`client-sessions.7`). So copy 0 of a write below bytes may be refused, and a later copy taken once the row has changed. The client still tells the truth, since it takes only its latest copy's answer (`client-sessions.1`). F-02 checks that a write told `refused` has no change record, but the full-stack world's app writes no bytes. Closes when it does.
- **CP1's warm-up holds for one draw.** A long row's buffer grows each time a longer value lands in it. CP1 measures after 2,000 rounds of seed 7, by which time every buffer has met its longest value. With seed 8 one still grows in round 4,555. `tests/alloc.rs` meets the same through Raft, where it prints those buffers' room and does not hold it. Closes with a bound on the buffers' room or a warm-up shown over many seeds, at the latest with 7.3 item 12's allocator.
- **Room that is never given back.** After a burst of long rows, `Big`'s free list keeps their buffers: 10,000 such rows leave about 2 MB. No index table shrinks. The buffers for a waiting call's value and for running calls' partition names keep their largest size. So a real load can meet its worst case late, and make a heap call in a step CP1 counts as steady. Closes with the row store's rules for giving room back.

Points about speed:

- **PK1 and PK2 are past their bar** at 1, 8 and 64 writers, both ways, on the owner's laptop (5.6 has the readings). The misses are accepted for slice 1 and owed by the first release (V5-47, V5-48, V5-63). The cuts tried are in 5.6. The key index's keyed hash costs about 87 instructions a record as built, and more time with link-time optimisation than its counts explain; it stays (V5-63). Closes when three kept runs each way read every writer count at or under 1.8.
- **PK3 and PK6 are over their bars** on the laptop too (5.6), and owed the same way (V5-63). PK3's judge walks the row for `shape-rule.2`, which best has no match for. For PK6, try first to warm a committed batch's places from its tail rows. A cut that speeds the apply at once more than the late one raises PK6 by its own work.
- **What code shared with calls and marks costs a plain write.** Three parts, counted on the cloud box: the stream check a write and a call share (2.5), about 52 instructions a record; the commit's pass over waiting calls' ends when there are none, about 21; and the bare mark's slot bound with the warming's list of asks that have a key, about 43 in PK1's frame. A write's own stream check would give `record-key.1`, `stream-numbers.6` and `.7` a second site each. The third part is mostly where the compiler puts `Window::save` and `Window::notice`; a form that paid only when a bare mark came did not reach its aim. Belongs to PK1's cuts.
- **The apply from bytes warms nothing.** `apply.rs` finds and folds one record at a time. A trial that warmed took PK4 from about 4.2 to 2.7 on a cloud box (provisional), but made each find twice. To build it: carry each find on, as the judge does with `Index::resume`, so a record still costs one find (CP3); keep `row-store.1`'s second site biting; write the aim before the runs, and judge it by 5.6's rule. If it is kept, PK4's bar may only tighten.
- **The log-end read has no timed frame.** A field write reads the value at the log end through the records not yet applied (2.5). A counted test holds that to about one index step, one drop and one fold a tail row, at any lag of the apply. No bench frame times it with a lag, nor on a key that holds bytes: PK3 has no lag, and PK6 writes whole rows. A bar for one is the owner's (7.3 item 8).
- **The 30-second loop.** One kernel rule edited, both builds of the simulator, then seeds of the runs beside the plain model, should take 30 s in all. It is not shown to hold. On the cloud box the two rebuilds alone took 46 s (provisional). The laptop read a close cousin, one Raft line edited and 200 seeds of an older world, at 16.49 s projected, which passes, but that is not the kernel's own path. Closes with one laptop reading of gate 2's `kernel_beside` with both rebuilds. If it does not fit, fewer seeds run on each edit.
- **Three dials hold their first values**: `CHUNK`, 1,024 places a chunk; `TABLES`, 64 tables a key index; `HOME`, 1 kept answer a layer in the stream's own record. The bench does not tell their values apart. What does: the unused room of a small region, the pause while one table doubles, and how many answers spill. `HOME` at 2 would push the log-end layer past the stream's first cache line, so it needs more than a few in a hundred answers spilling. Closes with runs on real regions.

### 7.3 Owner points

- **8. Three rules for the pins that this page cannot derive.** (a) Rule (c) of 5.6 credits a cut only by what the counts can bear out, so it cannot credit one that shortens a chain of waits or makes misses overlap. Does it stand, or does it change, in words written before the next cut? Until then the builder does not loosen it. (b) CP9 lists what a record is allowed to touch. Is the list enough, or does its fixed part get a number? (c) Does the log-end read (7.2) get a timed frame and a bar?
- **9. Two drafts that are hard to undo.** The slot's hash (SHAPES 2) and the key's split (3.3) are in every record, and a cursor carries slot numbers (SHAPES 3.3). They are fixed for users at the first public release. The owner sees both before then (V5-40).
- **11. The eleven other inherited names.** A step named `__proto__` is `bad-key` (V5-59). A step by another name of `Object.prototype`, such as `toString`, has no refusal of its own: it is left out (2.5), so a session's first send is told `bad-shape` and a resend is told nothing. A fero client never sends one, since it refuses them all where the write is issued, `invalid-key`. Is that the last word for a client that does not check, or do the eleven get a name, before slice 4 ends?
- **12. A counting allocator for CP1.** Counting heap calls needs one `unsafe impl GlobalAlloc`, which the rule on where `unsafe` may live does not allow. The ask is an exception for one test-only package, `perf/alloc/`, outside the workspace and never shipped. Until the answer, CP1 is held by a scan of the source and by checks that no buffer's room grows (`tests/alloc.rs`). If the answer is no, it stays so.
- **17. A cut that helps only while calls run.** V5-61 set no bound on running calls, and asked for CP11 and for this cut: read an ask's partition name only when its own stream has a running call. It was built and counted (2.5), and it helps up to 64 running calls and costs more at 256. 5.6 cannot keep it, since PK1's frame runs no call, so it is out. Keeping it needs a rule of the owner's beside 5.6's, or it stays out.

# The deriver and its marks

How it came to be: [the page before 2026-12-23](https://github.com/pemrouz/fero/blob/06104b4d/server/derive/DESIGN.md).

A **deriver** reads the records of one resource, the source, and writes another, the target, through a function the app gives. Each source record changes the target exactly once, through crashes, restarts, leader changes and two processes deriving under one name.

It does that with **marks**. Every write a deriver makes carries a number made from the source record it came from. The target's judge keeps the highest number it has taken on each of the deriver's streams, in the same batch as the write. A repeat is then seen as one, and a restart reads the marks to learn where to go on.

Bytes are in SHAPES (section 3). The server's own calls are in [the server page](../DESIGN.md), the client's step object in [the client page](../../client/DESIGN.md), the judge in [the kernel page](../../crates/kernel/DESIGN.md).

Words this page uses:

- **`h`**: the name part, 50 bits of the reader name's hash (2.2).
- **`s`, `o`**: a source slot and an output slot. **`q`**: a record's sequence in its source slot.
- **`sid(h, s)`**: the deriver's stream for source slot `s`. **`hid(h, s)`**: its done stream (2.2).
- **Marked write**: a write `fn` makes with `{ from: e }`. **Bare mark**: a number with no write (2.5).
- **`J(s)`**: the output slots joined for source slot `s` (2.3).
- **A life**: one run of the loop, from reading the marks to its end (2.1).

## 1. Where it sits

### 1.1 Files

The deriver is TypeScript on a server's main thread, in `server/derive/`. It is built on the client's step object, codec and rule marker, and on the server's line and `Main`. It imports neither `data` nor the world (`tools/walls.mjs`). The kernel never sees a reader name or a source record. It sees a stream with bit 63 set and compares numbers.

| File | What it holds |
|---|---|
| `index.ts` | the public `derive()`, which wires the seams below to the main thread's `Main` |
| `derive.ts` | the loop, `Loop`: lives, pauses, the end by `expired`; `options()`, what `derive()` takes |
| `reader.ts` | one life's local subscriptions to the source, and the queue of records they bring |
| `marks.ts` | a life's start: the marks, the home row, the claim, the joined set, the cursors |
| `issue.ts` | one life's numbered writes, joins, bare marks and done marks, and the streams kept across lives |
| `local.ts` | the reads of `#groups` and of the marks over call 6 |

The loop takes its seams as values (the source, the feed, the reads, the client), so its tests run it with no server. The world wires the same code in `world/derive.ts` and `world/server-app.ts`.

### 1.2 Seams

| Seam | What the deriver uses |
|---|---|
| The server's own asks ([server](../DESIGN.md) 2.10) | marked writes, joins, the home row and the claim go down call 1; answers come back as items of kind 9 |
| A local reader (server 2.11) | call 3 with a `SUB` in log mode, one a source group; its batches and its `END` as take items |
| Reads (server 2.6) | call 6 form 1 (a row), form 3 (a partition's rows) and form 5 (the marks of a name part) |
| A fresh point (server 2.13) | call 9, `Main.point(target)`: resolved once this server's copies hold what each group had committed at the call |
| The client's step object ([client](../../client/DESIGN.md) 2.4, 2.15) | a stream whose number the caller gives, a bare mark, a stream started again under its own id, whether a handle was ever awaited |
| The session's lease (server 2.12) | the joins, the home row and the claim go on the server life's session; the lease check passes over a stream with bit 63 |

`Main` also gives the deriver a tick at each step's start, before the turn, and asks it when a pause ends (`due()`). The live shell looks every 10 ms and steps a quiet server once that time has passed. A local subscription the deriver closed may still have items in a take under way. `Main` drops them until a whole take loop begun after the close has ended.

## 2. How it works

### 2.1 `derive()` and one life of the loop

#### The call

`fero.derive(source, target, fn, opts)` (V5-60) runs only on a server's main thread, on two handles from `fero(name, { server: true })`. It gives `{ lag, stop() }`. `lag` is how many records are read and not yet given to `fn`, 0 between lives.

`opts.name` is the reader name, the target's name unless given. `opts.from` may be only `'earliest'`, which is also the default.

Everything is checked before anything is opened or sent:

| Refused | When |
|---|---|
| `bad-arg`, "not built yet" | an array of sources, no `fn` (the view form), `rows`, `from: 'latest'`, any other option |
| `bad-arg` | an empty name or one that is no string; a source or target that is not a live server handle of this process, or not open in this life; a name that already derives on this main thread and has not stopped |
| `config` | no server's main thread runs here, or the server life has no client for its own writes |

One name runs once at a time on a main thread, because its streams are kept per client and name part (2.2). Two processes may derive under one name at once: they send the same numbers, and the target takes each once.

The deriver holds the source and the target open while it runs, as a handle does. An app that destroys its handles does not end the deriver. It opens `#groups` as a system resource. It does not listen to `#groups`: an apply there wakes the main thread whether or not something listens.

#### One life

1. **Start** (`restart()`, 2.3 and 2.4): the marks, the home row and its barrier, the claim, the joined set, and a cursor for each source slot.
2. **Issuer**: each kept stream starts again under its own id. The issuer of the life before must have stopped.
3. **Reader**: one local `SUB` a source group, in log mode, of the whole group, from the cursors. Every slot with a cursor above 0 is named. A group with none names its first slot at 0, because an empty cursor in log mode reads from now. A slot left out reads from 0.
4. **Loop**: one record at a time, in the order the batches came. It calls `fn(e)`, waits for it (`derive-loop.2`), waits for the record's joins (2.3), sends the bare marks and done marks that are due (2.5), then waits for room.
5. **End**: see below.

The reader queues change records alone. Outcomes and bare marks in the source's log only move its place, and an unknown record kind that says it may be skipped is passed over. A record at or below the slot's last read is dropped. A batch that does not read, or of the wrong group, or with a slot outside its group, is a fault and ends the life. The reader learns of records only from its own subscription, never from the notices of an apply.

The first end of any subscription stops the whole reader and ends the life at once, even while `fn` runs. Records still queued are not run.

**Room.** The loop does not wait for a record's writes, but it starts no record while as many marked writes wait for their answers as an app's client may hold: 512, or 64 MiB (`srchi-marks.13`; `client/src/queue.ts`). Without that, a deriver 10 s behind its target loses its life to its own writes that were never sent (`WRITE_MS`), and the next life falls further behind. It is faster too, since the client passes over every open write at each send: on 80,000 records waiting, three servers, 4 cores, 32,000 records a second against 4,300 into three rows, and 28,000 against 18,600 into 300.

The queue of records read has no bound yet. It grows while the source is faster than `fn` and the target.

#### What `fn` gets, and what it owes

`e` is frozen. It holds `rec` (the change), `value` (what a whole-row write wrote, `undefined` for a field write or a remove), `partition` (the key's first step as text), `version`, `time` (the batch's writer time) and `source`.

`fn` writes the target with `{ from: e }`. Such a write is checked and encoded where it is made. It is refused `bad-arg` when it is made after `fn(e)` has settled, when it goes to another resource than the target, or when `from` is not the entry of a deriver. A batch, `set(fn)`, a room write (`srchi-marks.15`, held by the client) and a touch take no mark.

`fn` must be deterministic: from one record it makes the same writes in the same order in every run. A record's writes are numbered by their order, so a run that made others would have them taken as repeats of the first run's. The app owes this; nothing checks it.

`fn` may await a write it made. It may not write after it settles.

#### A life's end

A life ends on any of these (`derive-loop.9`):

- a marked write, join, bare mark or done mark that fails for a reason other than a refusal on the row (2.6);
- a throw or a rejection of `fn`, which the fault printer prints;
- a subscription ended by the server with any code but `expired`;
- a batch that does not read. This is never taken for `expired`, which only the server may say (`subscribe.21`);
- a start that fails.

The life then closes its subscriptions and stops its issuer. Writes waiting behind a join reject with the error. Writes already sent are the client's: the next life's start on their stream ends them `unknown`. A write that fails for a reason other than a refusal on the row ends them at once, before or after the life's end: its number may be a hole, and a later write that landed would raise the mark over it. One line is printed. After a pause of `PAUSE_MS`, 100 ms, the next life starts from the marks. The pause sets no timer: it ends at the first tick at or past its end.

Three things stop a deriver for good: `stop()`, a name part another name holds (2.3), and records cut from the source's log before it ran them (2.7). `stop()` ends the running life, start or pause, writes nothing after, and resolves once the life has ended. After it, `derive()` may start the name again.

#### Which death does what

| What dies | What happens |
|---|---|
| The target's leader | the client sends the open writes again; the new leader's table holds the marks of every committed write, so each lands once |
| The source's leader | the reader waits; its subscription is local and goes on with the next commit |
| The deriver's server | the app of the next life calls `derive()` again, which starts from the marks |

### 2.2 Numbers and streams

#### Streams

`h` is the low 50 bits of FNV-1a 64 over the reader name's UTF-8 (`namePart`). A name with no UTF-8 form is refused. Each source slot `s` has two streams, the same in every life and every process:

- `sid(h, s)` = bit 63, then `h`, then `s` in the low 12 bits. All marked writes and bare marks of slot `s` go on it. Its high mark at an output slot is the reader's mark there.
- `hid(h, s)` = the same with bit 62 set: the **done stream**. It holds bare marks alone, at the home slot alone (2.5).

The kernel matches a stream's bits 12 to 62 against a name part, so it knows nothing of the done stream. One call of call 6's form 5 with `h` gives the first kind, and one with `h | 2^50` (`DONE_PART`) gives the second.

Two names share a name part at odds of about 2^-50. The claim (2.3) stops the second one.

#### Numbers

A marked write is numbered `q × 256 + w`. `q` is the record's sequence in its source slot, `w` the write's place among that record's writes to that output slot (`srchi-marks.9`). The count is per output slot, so a record may write 256 rows to each of many slots. The 257th to one slot is refused `too-many-outputs` where it is made, and nothing of it is sent (`srchi-marks.10`, `WRITES_MAX`).

A bare mark for record `q` is `q × 256 + 255`.

Numbers are `bigint`: past sequence 2^45 they pass 2^53, where a JavaScript number is no longer exact. The writes of one record to one slot go on one stream in the order `fn` made them, each naming the number before it.

#### Across lives

The streams are kept per client and name part (`OutStreams.of`), since the client lets one stream object hold an id. A new life starts each kept stream again under its own id, so its first ask to each slot names 0 as the number before it (`stream-numbers.3`), which the judge takes at any mark.

### 2.3 Joined slots, the home slot and the claim

A restart must know every output slot the deriver has ever written from a source slot, since the lowest mark over them is what is safe. `#groups` keeps that list.

#### The rows

The rows are in one partition of `#groups`, `{target}/{h in hex}` (`partitionOf`), so they share one slot, one leader and one commit order. The partition is keyed by `h` and not by the name, so that two names with one name part meet there.

| Row | Value | What it says |
|---|---|---|
| `home:{name}` | `{ slot }` | the reader's home slot |
| `claim:{h in hex}` | `{ name }` | the one name that holds this name part |
| `j:{s}:{o}` | `{ s, o }` | source slot `s` has output slot `o` joined |

They are plain writes on the server life's session, never on a deriver's stream. None is ever removed.

#### The home slot and the barrier

The **home slot** is the slot of the name's own text (`joined-slots.2`). It is joined for every source slot from the start, so a bare mark has a place before the first write, and the lowest always has a slot to read.

Each life writes its home row whole and waits until its own server's copy of `#groups` holds that version or a later one. That is the **barrier**: every join committed before it is then in the copy the joined set is read from. Rows of `#groups` are read as the last take left them. A `done` that was skipped names no version to wait for, so the row is written again. Any other end of the write ends the start.

Without the barrier a copy that lags could give a joined set that is too small, and so a lowest mark that is too high, and a record's write would be lost. Marks that lag are safe: they are lower, so records run again.

#### The claim

After the barrier the life reads the claim row. Its own name: go on. Another name: `config`, with one line that names both, and the deriver stops for good. None: write its own under a guard that passes only for a row never written. Only a `done` that names a version wins. Any other answer sends the life round the barrier again to read what the copy holds.

The claim keeps out another name, never another process. Two processes under one name both find their own claim and both run. A claim left by a crash never stops its own name.

#### Joins

The first write from `s` to an output slot not in `J(s)` sends the `j:` row and waits behind it, and later writes from `s` to that slot wait in order (`joined-slots.1`). Once the row is answered `done`, a bare mark for record `r - 1` goes first (when `r` is above 1), then the waiting writes. A join answered in any other way ends the life, `lapsed` among them. A `j:` row that does not read as two slots is a fault, at every start.

The next record waits for the running record's joins. So at most one record's joins are out at a time, and a restart that finds a mark for a later record knows every join of the earlier ones is committed.

### 2.4 `marks(name)`: where a life starts

The start reads in this order: the marks of both kinds of stream, then the home row and the barrier, then the claim, then the joined set. **The marks come first.** Each mark seen then rests on joins committed before the barrier. Read the other way round, two processes under one name can lose a write: the other one joins a slot and marks past it between the two reads.

The marks are those of applied batches, as they stand at the call (`srchi-marks.14`). A mark only rises, so a lower one read early is safe. Two marks read for one stream at one slot count as the lower. A mark of a stream that is not this name's is a fault.

#### The cursor

For each source slot, records at or below its cursor are done. The cursor is the higher of two:

- **From the lowest mark.** `M(s)` is the lowest mark over `J(s)` and the home slot, a slot with no mark reading 0 (`srchi-marks.11`). With `r` the record it names, the cursor is `r - 1`, whatever `w` is (`derive-loop.1`). The record itself runs again: its taken writes are answered as repeats, and the rest land.
- **From the done mark.** `d`, the record the slot's done stream names at the home slot. A done mark at another slot, or one that is no bare mark's number, is a fault.

Why `r - 1` even for a bare mark's number: a record's 256th write has that number too, and it may commit while the same record's join to another slot is still out. Read as done, that other write would be lost.

Why `d` is safe: it is sent only once every write of every record the life ran up to `d` is answered (2.5), and the records below those were done at the life's start.

Why the done marks have a stream of their own: on the home slot's ordinary stream a record's 256th write would read as one.

Why there are done marks at all: with the lowest mark alone, the last record always runs again. Once the source's log is cut past that record, the deriver could never go on (V5-53).

### 2.5 Bare marks and done marks

#### Bare marks

An output slot that gets no writes would hold the lowest mark back for ever. So a deriver marks the slots a record left idle (`derive-loop.4`). For source slot `s` it sends `q × 256 + 255` to each slot in `J(s)` and to home, where `q` is the last record of `s` that `fn` has run (`derive-loop.5`), when:

- `q` wrote nothing there;
- no write of `s` is open or waiting behind a join there;
- the number is above the last one sent there;
- the reader is caught up (its queue is empty), or `BARE_EVERY`, 64, records of `s` have run since the slot's last write or bare mark.

A caught-up pass covers every source slot that has run a record, or had an output go idle, since its last caught-up pass. When a slot's last open write is answered while the reader is caught up, the pass for its source slot runs again, since no later record may come to do it.

#### Done marks

At the same moments a done mark `d × 256 + 255` goes on `hid(h, s)` at the home slot. `d` is the last record of `s` that ran, below the lowest record with a write still open. It is never below the first record this life ran, and it must be above the last one this life sent. Caught up, it goes at once; behind, once it is 64 past the last one this life sent (0 at the life's start).

#### Failure

A bare mark or a done mark that fails ends the life. In the log a bare mark is a record of its own, with no key and no value, routed by the slot it carries and answered `done` with no version.

### 2.6 Answers, refusals and failures

| Answer to a marked write | What the deriver does |
|---|---|
| `done`, taken now or kept from before | the handle resolves with the version |
| `done` that was `skipped`: a repeat whose answer the judge no longer keeps | the handle resolves, skipped |
| `conflict`, `absent-row`, `bad-shape`, `bad-key`, `sparse-hole`: refused **on the row** | the handle rejects; if nobody ever awaited it, one line is printed (`derive-loop.3`); the loop goes on |
| `gap`, `unknown`, `moved`, `retry`, `no-leader` | the client sends it again; the deriver sees nothing |
| anything else, `timeout` and `destroyed` among them | the life ends (2.1) |

The loop does not await its writes. A refusal on the row is final and counts as the record's effect. The kernel logs it on every copy with the write's number, so the mark rises past it, and a repeat gets the same answer (`srchi-marks.6`, 2.9). A refusal that left no mark would be judged again at the next life, against a row that has since changed.

`ON_ROW` in `issue.ts` and `onTheRow` in the client's `attempt.ts` are the same five codes and must stay so. The kernel can log a sixth, `too-large`, which neither list holds: see 7.2 item 4.

`fenced` and `forbidden` leave no mark. Nor does an ask the judge leaves out (its `LEFT_OUT`: an ask form not built yet). On a deriver's stream Node sends no answer for one at all (V5-51, V5-61). A fero client makes no such ask.

### 2.7 `expired`

The server ends a log reader with `expired` when the source's log no longer holds the records past its cursor. The reader stops and tells the loop (`subscribe.22`). The deriver never skips ahead over records it has not run. It does this:

1. It starts again at once, with no pause: the marks, the barrier, the joined set, the cursors (`derive-loop.6`). Another process under the name may have moved the marks.
2. If every slot the `END` names has a cursor at or past the earliest place it gives, it **jumps**: the next life reads from those cursors (`derive-loop.7`).
3. If not, it asks for a fresh point of the target and reads all of it again. This server's copies may lag, and a stop is for good, so it is never decided on a copy that might.
4. At or past now: it jumps. Still below: it stops for good, with one line, and writes nothing more (`derive-loop.8`).
5. A point not reached, or refused, is no answer. The life fails, and after the pause a new one starts from its marks.

`stop()` during any of these waits ends the deriver at once.

#### Below the ring

`flow` keeps each group's recent batches in a ring of `RING_CAP`, 4 MiB. A log reader below the ring is fed from the group's log (V5-49 item 4). Node says what it needs (`Node::feeds()`), and its host gives it as `NodeIn::Log`: first where the log starts and what was cut, then the batches in order. While other inputs wait, a host gives at most `PAST_CAP`, 1 MiB, of these batches in a row, so a long log does not hold a group's other work. The reader hears `expired` only where the log itself was cut past its cursor.

**Not built yet: the live shell does not feed a reader below the ring.** Only the test world gives `NodeIn::Log`, and only it holds `PAST_CAP`. On a live server a deriver whose cursor is below the ring waits for ever (7.2 item 8). The live journal is never cut yet either ([HEAL](../../spec/HEAL.md) 2.10 designs the trim), so a live deriver never sees `expired`.

### 2.8 Marks beside stream numbers

A mark is the high number of one stream at one slot, the same table and the same rule a session's writes use (`stream-numbers.4`, V5-30). What differs:

- A deriver's numbers mean something outside the stream. A session's only count up.
- A deriver's stream has no lease and never lapses. A lapse would drop the mark and let old records land twice.
- The floor a deriver's ask names, below which the judge may drop kept answers, is its own lowest unanswered number, as a session's is.

The rule on a call's answer cut short (`stream-numbers.16`, `kag-c0`) never fires on a deriver's stream (V5-44).

### 2.9 Marks in the kernel

The kernel holds marks with the stream table it has for every writer. Nothing in it is a deriver's alone but the bare mark, the logging of refusals, and the view.

#### The judge's check

A marked write is an ask of one item with bit 6 set on a stream with bit 63 set. Either bit without the other, or a marked ask that counts more than one item, is left out by the judge. The strict read of a whole ask refuses the mismatch before that (`BadMark`).

#### Marked writes

A marked write is judged as any other write is: its guards, its op, its shape. `done` puts the number in the stream table with the write. A refusal on the row is always logged for a marked write, on its first send too (`srchi-marks.6`), where a session's is logged only on a resend (`client-sessions.7`, V5-49 item 5). So the mark rises on every copy, and a new leader gives a repeat the same answer.

#### Bare marks

A bare mark is judged by its slot, since it has no key:

1. a slot at or past the group's bound (the smaller of its slots and 4,096) is left out before the stream table is touched;
2. a slot this group does not hold is answered `moved` (`slot-table.1`);
3. a number at or below the mark is a repeat (`stream-numbers.7`), and a number whose number before is past the mark is a `gap` (`stream-numbers.6`);
4. else it is taken: a record of its own, with the slot's next sequence, the mark raised, and a kept answer `done` with no version (`srchi-marks.12`).

It may share a Raft entry with other records. It touches no row, probes no key index, and makes no notice.

#### Apply

A copy that applies a bare mark, from bytes or from the leader's tail, moves the slot's sequence, the stream's applied mark and the kept answer. A slot past the bound in a batch from another copy is a kernel fault, named `srchi-marks.12`. A leader that is dropped folds its marks back to the applied ones, as it does every stream.

#### The marks view

`Group::marks` gives each stream whose bits 12 to 62 are the name part asked for, with its slot and its applied mark (`srchi-marks.14`). It walks every stream of the group, so its cost is the table's size, paid twice at each life's start, once for each kind of stream.

The view reads the applied side alone, so it is the same on every copy at the same place in the log. A leader's table also holds the numbers of its unapplied tail, and a mark read there may be lost with the leader. A mark of 0 is not given either: a leader's table holds streams its judge made for asks that put no record, and a follower's does not.

Call 6's form 5 asks both groups of the target. With several kernel threads the hub asks each and puts the parts together. If the marks do not fit the call's room, the answer is "none" (7.2 item 7).

`srchi-marks.9`, `.10` and `.11` are the TypeScript half's: the kernel does not know what a number means.

## 3. Bytes

Every form is in [SHAPES](../../spec/SHAPES.md): the marked record and a bare mark's record (5.2), their asks and answers (7.5), the `SUB` and the `END` with its earliest places (7.6), calls 1, 3, 6 and 9 (10.1), the take items (10.3), and all of these on the recorder's tape (10.4).

A marked write's record is the size of a plain one. A bare mark's record is about 19 bytes, and at most 25 below source sequence 2^21.

Refused by the codec: bit 6 that does not match bit 63 (`BadMark`), a bare mark at slot 4,096 or above (`BadSlot`).

## 4. Rules

### 4.1 Ids held here

"Off" is what the code does with the rule switched off (`RULE_OFF`). "Seen on" is the configuration (5.1) `world/tally.ts` plants the rule on; every one of the 17 ids it plants is also caught by a table (5.4).

| Id | Site | Off | Seen on |
|---|---|---|---|
| `derive-loop.1` | `marks.ts` `cursorOf`; `issue.ts`, the done mark | a cursor passes the record its mark names; a done mark does not wait for answers | `crash` |
| `derive-loop.2` | `derive.ts` | `fn` is not awaited | `derive` |
| `derive-loop.3` | `issue.ts` | the refused write prints nothing | `derive` |
| `derive-loop.4` | `issue.ts`, three sites | no bare marks | `derive` |
| `derive-loop.5` | `issue.ts` | a bare mark names the newest queued record | `crash` |
| `derive-loop.6` | `derive.ts`, the read again and the fresh read | stops at the first `expired`; stops on a copy that lags | `cut` |
| `derive-loop.7` | `derive.ts`; `marks.ts`, the done marks | stops where it could jump; does not read the done marks | `cut` |
| `derive-loop.8` | `derive.ts` | jumps over records it never ran | `cut-one` |
| `derive-loop.9` | `derive.ts` | the next life starts where the last one read | `crash`, `derive` |
| `joined-slots.1` | `issue.ts` | a write does not wait for its join | `crash` |
| `joined-slots.2` | `marks.ts` | no home slot | `derive` |
| `srchi-marks.6` | `judge.rs` | a marked write's refusal is not logged on a first send | `crash` |
| `srchi-marks.9` | `issue.ts` | all of a record's writes to a slot take one number | `derive` |
| `srchi-marks.10` | `issue.ts` | no cap at 256 | `crash`, `derive` |
| `srchi-marks.11` | `marks.ts` | the lowest is over marked slots only | `crash` |
| `srchi-marks.12` | `judge.rs` | a bare mark raises the leader's mark and puts no record | `derive` |
| `srchi-marks.13` | `issue.ts` | the loop never waits for its writes | table only |
| `srchi-marks.14` | `streams.rs` | the view reads the leader's tail | `crash`, `derive` |
| `subscribe.21` | `derive.ts` | a batch that does not read counts as `expired` | table only |
| `subscribe.22` | `reader.ts` | the reader goes on after `expired` | table only |

The tally's bar is 15 of 17 caught, and 17 are. Eight are caught by a seed as well as a table: `derive-loop.1`, `.2`, `.8`, `joined-slots.1`, `.2`, `srchi-marks.6`, `.11`, `.12`.

Held by the client: `srchi-marks.15`, what takes no mark. Not built yet: `srchi-marks.1` and `derive-loop.10` (section 6).

### 4.2 Ids leaned on

Held elsewhere, and this page is wrong without them.

| Where | Ids |
|---|---|
| The kernel | `stream-numbers.4` to `.9`, `.16`, `judged-writes.1`, `.4`, `.6`, `writer-judging.2`, `record-key.1` |
| The client | `stream-numbers.1`, `.2`, `.3`, `.14`, the writer's halves of `.6` and `.9`, `client-sessions.7`, `route-smart.2`, `error-shape.1`, `positions.1` |
| The server | `stream-numbers.15`, `client-sessions.5`, `links.1`, `hold.1`, `system-resources.1` |

## 5. Tests

### 5.1 Configurations

The full-stack world ([server](../DESIGN.md) 5.1) runs a deriver named `world` from `orders` into `totals`, with the TypeScript clients only. `base` has no deriver.

| Configuration | What it adds to `base` |
|---|---|
| `derive` | a deriver on server 0 |
| `crash` | `derive`, with server crashes three times as likely |
| `two` | derivers of one name on servers 0 and 1 |
| `behind` | `derive`, with an 8 KB ring that the deriver falls below |
| `cut` | derivers on servers 0 and 1, the same ring, and `orders`' log cut |
| `cut-one` | server 0's deriver alone, the same ring and cut, and `crash`'s crash rate |

In the last three, each life of server 0 stops its deriver after `fn` ran some records (`PAUSE_AFTER`: 16 on `behind` and `cut-one`, 4 on `cut`), writes 64 rows of its own to `orders`, in the cut rows asks the world to cut the log, and derives again at once. The missing wait is on purpose: on `cut` it lets server 1's marks pass the cut between two reads, which is how a jump comes about.

A cut goes to the lowest index applied by the copies that are up, and never moves down. It is the log as a reader sees it: Raft's own log and the disks keep their entries.

`fn` is `plan` in `world/derive.ts`. It gives each source row one plain output, one that names the record, and for some records one guarded by the source's version, so that refusals on the row happen. Some records give nothing, removes give a remove, and every eighth record waits for a later step.

The heal at a seed's end waits until the deriver has caught up (D-done).

`base`'s chaos, which all six keep, crashes servers and cuts them off from each other. Section 6 names the configurations not built yet.

### 5.2 Monitors

In `world/derive.ts`, over the committed logs, the events of each life and each life's restart points.

| Monitor | What it holds |
|---|---|
| D-once | each output of a record `fn` ran is one record of the target's log, and nothing is there that `fn` did not make; every run of a record makes the same outputs |
| D-lost | after every outside step: no record at or below a restart point readable from the committed logs has an output missing |
| D-fold | the target's plain outputs are the fold of `plan` over the source's log |
| D-answer | `done` names the version that landed; `skipped` has a later number of its stream committed before it; a refusal on the row has its record in the log |
| D-bare | when a bare mark is sent, `fn` has run every change record of its slot up to the record it names, which is in the log; a done mark is at home alone, rises within a life, and every output it covers is committed |
| D-done | at the end, the restart point and the done mark of every source slot are at or past its last change record |
| D-stop | a deriver that stopped with `expired` was below the cut by the **committed** marks, at some step while it decided |

D-stop reads the committed marks and not what the deriver's copy held, so a stop decided on a lagging copy is red.

After an `expired` stop with no deriver left running, D-fold and D-done are not asked, and D-once lets an output of a record at or past its slot's restart point be missing.

Commits between two outside steps are seen together, so D-lost cannot place a fault inside one step.

### 5.3 The hard cases, counted

Each run prints `reach <config>: ...` on the error stream. On five rows (`crash`, `two`, `behind`, `cut`, `cut-one`) `--reach` fails when a case the row needs was never reached. `derive`'s counts are printed and not judged.

| Case | Needed in |
|---|---|
| (a) a target's leader killed with a marked write on its disk past the commit | all five |
| (b) a marked write answered `skipped` | all five |
| (c) one refused on the row | all five |
| (d) a life that started from another life's marks | all five |
| (e) a record run again after one of its outputs had committed | all five |
| (f) a server crashed with a join out | `crash` |
| (g) a jump past a cut | `cut` |
| (h) a stop with `expired` | `cut-one` |
| (i) a reader fed from the log below the ring, in a seed with no stop | `behind` |

(g) is the thin one: 12 jumps in the 1,000 kept seeds of `cut`. A jump needs the twin's done mark, or a later record's marks, to pass the cut between two reads.

### 5.4 Event tables

- **The kernel's**, KM1 to KM7 in `crates/sim/src/kernel_events.rs`: a marked write, its repeat, its refusals on the row, a bare mark, what is left out, the view, and a new leader's table. `cargo test --release -p sim` and `sim-run kernel-events` run them. The runs beside the plain model send no marked write, so these tables and the full-stack world are the kernel half's only cover.
- **The deriver's**, in `server/derive/test/`: `issue.test.ts` (numbers, joins, bare and done marks), `marks.test.ts` (a life's start), `loop.test.ts` (lives, ends, `expired`), on the client's scripted server, a hand-made `#groups` (`groups.ts`) and a hand-made source (`source.ts`). `judge.test.ts` runs whole derivers, one or two of a name, against a target that judges as the kernel does, under seeded faults.
- **The wiring**, in `server/test/derive.test.ts`, on the scripted line.

`node tools/bite.mjs derive` runs them with each id switched off in turn.

### 5.5 The model

[models/derive](../../models/derive/README.md) is a TLA+ model of one source slot: two processes under one name, joins, bare marks, done marks, cuts, `expired`, copies that lag, and crashes. `run.sh` ends `ok derive model`.

It holds: no output twice (`ONCE`), a taken one stands (`STAND`), none lost (`LOST`), every record handled (`HANDLED`), answers true (`ANSWER`), no stop on a lagging copy (`NOSTOP`), a stopped deriver writes nothing (`ENDS`), a done mark true (`DONE`).

These changes to the design must break it, and do. Do not try them again:

| Change | What breaks |
|---|---|
| the joined set read before the marks (`v-joins-first`) | a write is lost with two processes |
| no barrier (`v-no-barrier`) | a write is lost on a copy that lags |
| the cursor at the record its mark names, not one below (`v-cursor-r`) | a write is lost |
| a refusal on the row not logged on a first send (`v-refuse-unlogged`) | the refusal is judged again and may turn into a write |
| `expired` decided on a lagging copy (`v-lag-stale`) | a stop for good where the marks let it jump |
| the cursor from the lowest mark alone, with no done mark (`v-cut-back`) | a stop for good after a cut, though every record was done |
| the done mark on home's ordinary stream (`v-home`) | a record's 256th write reads as a done mark, and another write is lost |

Not covered: a second source slot, more than three records or two processes at once, a join after a cut (7.2 item 5), and the real 256 (the model's is small).

### 5.6 Costs and pins

What a deriver adds to a plain write, for each source record: nothing in bytes for a marked write; at most one bare mark for each joined slot the record left idle, sent only when caught up or once in 64 records; one done mark on the same terms. A caught-up deriver with many joined slots therefore sends many bare marks a record: the cost to watch first.

Joins are one commit for each reader name, source slot and output slot, once ever. The bound is 4,096 × 4,096 rows a name; a target keyed as its source stays near one a source slot. A life adds one home write, and a name one claim.

Streams are held for ever: one for each source slot and output slot joined, and one done stream for each source slot (7.1 item 6).

The issuer counts what it sends (`Issuer.counts`: joins, bare marks, done marks, writes), and its tests hold the counts. No timed bar is set, and the world does not check the counts on seeds.

### 5.7 Gates

`node tools/gates.mjs` runs these:

- `ts-derive`: the tests of `server/derive/test/`. `ts-server` holds the wiring's.
- `bite`: `node tools/bite.mjs` ends `ok bite`, the deriver's ids among the rest.
- `world-group` and `world-one`: `crash` and `two`, seeds 1 to 200, equal to the lines kept in `world/sweep/`, under a kernel thread a group and under one thread.

Run these by hand after a change here:

- `node world/run.ts --config <row> --seeds 1..1000 --reach` ends `ok world` for each of the six rows of 5.1. `world/sweep/` keeps the 1,000 lines of each.
- `sh models/derive/run.sh` ends `ok derive model`, after any change to 2.3, 2.4, 2.5 or 2.7.

## 6. What is left to build

- The log fed to a reader below the ring on a live server (2.7, 7.2 item 8).
- The script `tail-restart`: a life on the target's leader ends with an output in the leader's uncommitted tail, the next life reads its marks, and the leader dies and loses the tail. It would let a seed catch `srchi-marks.14`, which only a table and the model catch now.
- The script `many`: a record with 257 writes to one slot, for `srchi-marks.10`.
- Configurations that aim at leaders alone, and that call `derive()` twice on one server.
- The reader's own bound: it stops taking records while the loop waits for room, which needs the log fed to a reader below the ring. And the server's grant in place of the fixed limit ([SURFACE](../../spec/SURFACE.md) 2.3, slice 4).
- `rows`, the row before and after each record (`derive-rows.1` to `derive-rows.3`, slice 4, SURFACE 2.12).
- The view form, a `derive()` with no `fn` (`derive-view.1` to `derive-view.12`, slice 5; `derive-view.11` is slice 8's).
- One runner a share, so derivers under one name split the source (`derive-loop.10`, slice 6), and a consumer's cursor (`srchi-marks.1`, slice 6).
- Several sources, and `from: 'latest'`. No slice holds them yet.

## 7. Risks and open points

### 7.1 Risks

- **3. Seeds miss rare cases.** Nine of the 17 ids are caught by a table and by no seed. The model covers many of the orders the seeds do not reach.
- **4. A deriver far behind reads its source from the log.** That is a long read beside the group's other work, and nothing has timed it.
- **5. More gaps on one stream.** Two processes under one name share its streams, so each sees numbers the other sent. The client's resend rule settles it, at the cost of more asks.
- **6. A deriver's streams are kept for ever.** They have no lease. A name no longer used leaves its marks, joins and claim behind until slice 6 can drop a reader.
- **7. Two names with one name part.** The odds are about 2^-50. The claim stops the later name for good, and the way out is another name.
- **8. The path past 2^53 is held by one table.** No seed gets a source sequence near 2^45. `issue.test.ts` holds the numbers there.

### 7.2 Open points

- **1. What a user's `changes()` reader gets for an outcome and a bare mark in the log.** The deriver passes over both. Slice 4's reader must say whether it hides them or shows them. Closes on [SURFACE](../../spec/SURFACE.md), with that reader.
- **4. A failure that comes back in every life.** The next life runs the same record and fails the same way, about ten times a second, with a line each time and no progress. No output is lost. An `fn` that always throws on one record does it, and so does a write refused for a reason that is not on the row. `too-large` is one such: the kernel logs it for an op that takes its row past 64 MiB, but neither `ON_ROW` nor the client's `onTheRow` holds it. An app's own rules (slice 4) will add more. Closes with `too-large` in both lists, and an answer for the rest: a longer pause, or a stop for good.
- **5. A join with no bare mark after it.** A life that dies between a join's commit and the bare mark for `r - 1` leaves a joined slot with mark 0, so that source slot's lowest is 0. The done mark now carries the cursor past it in most cases. What is left is a slot with no done mark yet, whose log is then cut: it stops with `expired`. Closes with a model run that has a join after a cut, or with the join row carrying its record, so that a joined slot with no mark reads as the record before it.
- **7. Marks that do not fit the read's room.** Form 5 is one call with 1 MiB of room, about 90,000 streams of one name. Past that Node answers "none", which reads as a deriver with no marks: everything runs again from the start. It is safe, as each write is a repeat, and slow, and on a cut log it stops with `expired`. Closes with pages for form 5, or a fault in place of "none".
- **8. A live reader below the ring waits for ever.** `crates/io` and `crates/node` never call `Node::feeds()` or give `NodeIn::Log`, so a deriver started on a source with more than 4 MiB of log past its cursor gets nothing and prints nothing. Closes when the kernel thread reads the batches from the consensus log or the journal reader and feeds them, with a live test of a deriver that starts below the ring.

### 7.3 Owner points

None open.

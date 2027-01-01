# The deriver and its marks

How it came to be: [the page before 2026-12-23](https://github.com/pemrouz/fero/blob/06104b4d/server/derive/DESIGN.md).

A **deriver** reads the records of one resource, the source, and writes another, the target, through a function the app gives. Each source record changes the target exactly once, through crashes, restarts, leader changes and two processes deriving under one name.

It does that with **marks**. Every write a deriver makes carries a number made from the source record it came from. The target's judge keeps the highest number it has taken on each of the deriver's streams, in the same batch as the write. A repeat is then seen as one. Once every write of a record has committed, the deriver says so with one more number, the **done mark**, and a restart reads the done marks to learn where to go on.

Bytes are in SHAPES (section 3). The server's own calls are in [the server page](../DESIGN.md), the client's step object in [the client page](../../client/DESIGN.md), the judge in [the kernel page](../../crates/kernel/DESIGN.md).

Words this page uses:

- **`h`**: the name part, 50 bits of the reader name's hash (2.2).
- **`s`, `o`**: a source slot and an output slot. **`q`**: a record's sequence in its source slot.
- **`sid(h, s)`**: the deriver's stream for source slot `s`. **`hid(h, s)`**: its done stream (2.2).
- **Marked write**: a write `fn` makes with `{ from: e }`. **Bare mark**: a number with no write. **Done mark**: a bare mark on a done stream (2.5).
- **Home slot**: the one slot a reader name's done marks go to (2.3).
- **Cursor**: per source slot, the record its done mark names. Records at or below it are done (2.4).
- **A life**: one run of the loop, from reading the marks to its end (2.1).

## 1. Where it sits

### 1.1 Files

The deriver is TypeScript on a server's main thread, in `server/derive/`. It is built on the client's step object, codec and rule marker, and on the server's line and `Main`. It imports neither `data` nor the world (`tools/walls.mjs`). The kernel never sees a reader name or a source record. It sees a stream with bit 63 set and compares numbers.

| File | What it holds |
|---|---|
| `index.ts` | the public `derive()`, which wires the seams below to the main thread's `Main` |
| `derive.ts` | the loop, `Loop`: lives, pauses, the end by `expired`; `options()`, what `derive()` takes |
| `reader.ts` | one life's local subscriptions to the source, and the queue of records they bring |
| `marks.ts` | a life's start: the done marks, read as cursors |
| `rows.ts` | the source's rows as `fn` is given them, kept across lives (2.10) |
| `issue.ts` | one life's numbered writes and done marks, the streams kept across lives, and a name's home slot |
| `local.ts` | the read of the marks over call 6, and a fresh point of the target |

The loop takes its seams as values (the source, the feed, the reads, the client), so its tests run it with no server. The world wires the same code in `world/derive.ts` and `world/server-app.ts`.

### 1.2 Seams

| Seam | What the deriver uses |
|---|---|
| The server's own asks ([server](../DESIGN.md) 2.10) | marked writes and done marks go down call 1; answers come back as items of kind 9 |
| A local reader (server 2.11) | call 3 with a `SUB` in log mode, one a source group; its batches and its `END` as take items |
| Reads (server 2.6) | call 6 form 5, the marks of a name part |
| A fresh point (server 2.13) | call 9, `Main.point(target)`: resolved once this server's copies hold what each group had committed at the call |
| The client's step object ([client](../../client/DESIGN.md) 2.4, 2.15) | a stream whose number the caller gives, a bare mark, a stream started again under its own id, whether a handle was ever awaited |
| The session's lease (server 2.12) | the lease check passes over a stream with bit 63 |

`Main` also gives the deriver a tick at each step's start, before the turn, and asks it when a pause ends (`due()`). The live shell looks every 10 ms and steps a quiet server once that time has passed. A local subscription the deriver closed may still have items in a take under way. `Main` drops them until a whole take loop begun after the close has ended.

## 2. How it works

### 2.1 `derive()` and one life of the loop

#### The call

`fero.derive(source, target, fn, opts)` (V5-95) runs only on a server's main thread, on two handles from `fero(name, { server: true })`. It gives `{ lag, stop() }`. `lag` is how many records are read and not yet given to `fn`, 0 between lives.

`opts.name` is the reader name, the target's name unless given. `opts.from` may be only `'earliest'`, which is also the default.

Everything is checked before anything is opened or sent:

| Refused | When |
|---|---|
| `bad-arg`, "not built yet" | an array of sources, no `fn` (the view form), `from: 'latest'`, any other option |
| `bad-arg` | an empty name or one that is no string; a source or target that is not a live server handle of this process, or not open in this life; a name that already derives on this main thread and has not stopped |
| `config` | no server's main thread runs here, or the server life has no client for its own writes |

One name runs once at a time on a main thread, because its streams are kept per client and name part (2.2). Two processes may derive under one name at once: they send the same numbers, and the target takes each once.

The deriver holds the source and the target open while it runs, as a handle does. An app that closes its handles does not end the deriver. It opens nothing of its own and keeps no rows about itself.

#### One life

1. **Start** (`restart()`, 2.4): the done marks, read from this server's own copies, give a cursor for each source slot.
2. **Issuer**: each kept stream starts again under its own id. The issuer of the life before must have stopped.
3. **Reader**: one local `SUB` a source group, in log mode, of the whole group, from the cursors. Every slot with a cursor above 0 is named. A group with none names its first slot at 0, because an empty cursor in log mode reads from now. A slot left out reads from 0.
4. **Loop**: one record at a time, in the order the batches came. It calls `fn(e)`, waits for it (`derive-loop.2`), then waits for room. The done marks that fall due go out beside it (2.5).
5. **End**: see below.

The reader queues change records alone. Outcomes and bare marks in the source's log only move its place, and an unknown record kind that says it may be skipped is passed over. A record at or below the slot's last read is dropped. A batch that does not read, or of the wrong group, or with a slot outside its group, is a fault and ends the life. The reader learns of records only from its own subscription, never from the notices of an apply.

The first end of any subscription stops the whole reader and ends the life at once, even while `fn` runs. Records still queued are not run.

**Room.** The loop does not wait for a record's writes, but it starts no record while as many marked writes wait for their answers as an app's client may hold: 512, or 64 MiB (`srchi-marks.13`; `client/src/queue.ts`). Without that, a deriver 10 s behind its target loses its life to its own writes that were never sent (`WRITE_MS`), and the next life falls further behind. It is faster too, since the client passes over every open write at each send: on 80,000 records waiting, three servers, 4 cores, 32,000 records a second against 4,300 into three rows, and 28,000 against 18,600 into 300.

The queue of records read has no bound yet. It grows while the source is faster than `fn` and the target.

#### What `fn` gets, and what it owes

`e` is frozen. It is as an entry of `changes()`: `rec` (the record), `value` (what a whole-row write wrote, `undefined` for a field write or a remove), `partition` (the key's first step as text), `version`, `time` (the batch's writer time) and `source`.

`fn` writes the target with `{ from: e }`. Such a write is checked and encoded where it is made. It is refused `bad-arg` when it is made after `fn(e)` has settled, when it goes to another resource than the target, or when `from` is not the entry of a deriver. A batch, `set(fn)`, a room write (`srchi-marks.15`, held by the client) and a touch take no mark.

`fn` must be deterministic: from one record it makes the same writes in the same order in every run. A record's writes are numbered by their order, so a run that made others would have them taken as repeats of the first run's. The app owes this; nothing checks it.

`fn` may await a write it made. It may not write after it settles.

#### A life's end

A life ends on any of these (`derive-loop.9`):

- a marked write or a done mark that fails for a reason other than a refusal on the row (2.6);
- a throw or a rejection of `fn`, which the fault printer prints;
- a subscription ended by the server with any code but `expired`;
- a batch that does not read. This is never taken for `expired`, which only the server may say (`subscribe.21`);
- a start that fails.

The life then closes its subscriptions and stops its issuer. Writes already sent are the client's: the next life's start on their stream ends them `unknown`. A write that fails for a reason other than a refusal on the row ends them at once, before or after the life's end: the later ones of its slot name its number before theirs (`stream-numbers.2`), so none of them can land. One line is printed. After a pause of `PAUSE_MS`, 100 ms, the next life starts from the marks. The pause sets no timer: it ends at the first tick at or past its end.

Four things stop a deriver for good: `stop()`, a name part another name holds (2.3), records cut from the source's log before it ran them (2.7), and `fero.drop()` of its source or its target, which it says in one line ([DROP](../../spec/DROP.md) 3). `stop()` ends the running life, start or pause, writes nothing after, and resolves once the life has ended. After it, `derive()` may start the name again.

#### Which death does what

| What dies | What happens |
|---|---|
| The target's leader | the client sends the open writes again; the new leader's table holds the marks of every committed write, so each lands once |
| The source's leader | the reader waits; its subscription is local and goes on with the next commit |
| The deriver's server | the app of the next life calls `derive()` again, which starts from the marks |

### 2.2 Numbers and streams

#### Streams

`h` is the low 50 bits of FNV-1a 64 over the reader name's UTF-8 (`namePart`). A name with no UTF-8 form is refused. Each source slot `s` has two streams, the same in every life and every process:

- `sid(h, s)` = bit 63, then `h`, then `s` in the low 12 bits. All marked writes of slot `s` go on it. Its high mark at an output slot is the highest write of the reader taken there.
- `hid(h, s)` = the same with bit 62 set: the **done stream**. It holds done marks alone, at the home slot alone (2.5).

The kernel matches a stream's bits 12 to 62 against a name part, so it knows nothing of the done stream. Call 6's form 5 with `h | 2^50` (`DONE_PART`) gives a name's done streams and no other: at most one mark a source slot.

Two names share a name part at odds of about 2^-50. 2.3 says how that is seen.

#### Numbers

A marked write is numbered `q × 256 + w`. `q` is the record's sequence in its source slot, `w` the write's place among that record's writes to that output slot (`srchi-marks.9`). The count is per output slot, so a record may write 256 rows to each of many slots. The 257th to one slot is refused `too-many-outputs` where it is made, and nothing of it is sent (`srchi-marks.10`, `WRITES_MAX`).

A done mark for record `d` is `d × 256 + 255`.

Numbers are `bigint`: past sequence 2^45 they pass 2^53, where a JavaScript number is no longer exact. The writes of one record to one slot go on one stream in the order `fn` made them, each naming the number before it.

#### Across lives

The streams are kept per client and name part (`OutStreams.of`), since the client lets one stream object hold an id. A new life starts each kept stream again under its own id, so its first ask to each slot names 0 as the number before it (`stream-numbers.3`), which the judge takes at any mark.

### 2.3 The home slot

A name's **home slot** is the slot of the name's own text (`homeSlot`). Its done marks go there and nowhere else, so one group holds them all and one read finds them (`srchi-marks.12`).

Two names with one name part share their streams, so the target takes one's writes for repeats of the other's. A done mark at a slot that is not the name's own home is the sign of it. A start that reads one stops the deriver for good, with `config` and one line. It is seen only once the other name has sent a done mark (7.2 item 9).

Two processes under one name have one home. Both run every record, and send the same numbers.

### 2.4 Where a life starts

A life reads the name's done marks (`marks.ts`). For each source slot the cursor is the record its done mark names, 0 with no mark, and the life reads the source from the record after it (`derive-loop.1`).

It is safe because a done mark is true when it is sent: every write of its record, and of every record of that source slot before it, has committed (2.5). A true mark stays true, so it does not matter which life or process sent it, or how late it lands.

It may be behind. The marks are those of applied batches, as they stand at the call (`srchi-marks.14`), and this server's copy may lag; and what ran since the last done mark has none yet. A lower cursor only runs records again, and their writes are repeats that the target answers and does not take twice. An open on a server resolves once its copies have caught up (`open.2`), so a server started again starts from its last done marks.

The writes' own marks give no cursor. A mark at one output slot says nothing about the writes of the same record to other slots. The lowest over all output slots would, but only with a list of every slot ever written, committed before the first write to each.

A mark that is not on a done stream of this name, or is no done mark's number, is a fault.

### 2.5 Done marks

A done mark for source slot `s` goes as `d × 256 + 255` on `hid(h, s)` at the home slot. `d` is the last record of `s` this life has run (`derive-loop.5`), lowered to the record before the lowest one with a write still unanswered (`srchi-marks.11`). It is never below the first record this life ran, and it is above the last one this life sent.

A refusal on the row is an answer: it is logged, and final (2.6). A record that wrote nothing is done once it has run.

**When.** A source slot is owed a done mark when a record of it runs, or a write of it is answered. The owed slots are looked at once the turn's other answers are in, so a batch of answers makes one mark:

- caught up (the reader's queue is empty), each owed slot's mark goes;
- behind, one mark goes in `DONE_EVERY`, 64, records, for the slot owed longest.

One done mark of a slot is out at a time. What was done meanwhile goes in the next.

So a caught-up deriver sends at most one done mark a record, and one that is behind about one for each 64. A life that ends while behind may run again what no done mark covers yet. With many source slots busy, each gets its turn once in 64 records times the slots owed.

**Failure.** A done mark that fails ends the life. In the log it is a record of its own, with no key and no value, routed by the slot it carries and answered `done` with no version.

### 2.6 Answers, refusals and failures

| Answer to a marked write | What the deriver does |
|---|---|
| `done`, taken now or kept from before | the handle resolves with the version |
| `done` that was `skipped`: a repeat whose answer the judge no longer keeps | the handle resolves, skipped |
| `conflict`, `absent-row`, `absent-path`, `bad-shape`, `bad-key`, `sparse-hole`: refused **on the row** | the handle rejects; if nobody ever awaited it, one line is printed (`derive-loop.3`); the loop goes on |
| `gap`, `unknown`, `moved`, `retry`, `no-leader` | the client sends it again; the deriver sees nothing |
| anything else, `timeout` and `closed` among them | the life ends (2.1) |

The loop does not await its writes. A refusal on the row is final and counts as the record's effect. The kernel logs it on every copy with the write's number, so the mark rises past it, and a repeat gets the same answer (`srchi-marks.6`, 2.9). A refusal that left no mark would be judged again at the next life, against a row that has since changed.

`ON_ROW` in `issue.ts` lists the five codes. The kernel can log a sixth, `too-large`, which the list does not hold: see 7.2 item 4.

`fenced` and `forbidden` leave no mark. Nor does an ask the judge leaves out (its `LEFT_OUT`: an ask form not built yet). On a deriver's stream Node sends no answer for one at all (V5-51, V5-61). A fero client makes no such ask.

### 2.7 `expired`

The server ends a log reader with `expired` when the source's log no longer holds the records past its cursor. The reader stops and tells the loop (`subscribe.22`). The deriver never skips ahead over records it has not run. It does this:

1. It reads the done marks again at once, with no pause (`derive-loop.6`). Another process under the name may have moved them.
2. If every slot the `END` names has a cursor at or past the earliest place it gives, it **jumps**: the next life reads from those cursors (`derive-loop.7`).
3. If not, it asks for a fresh point of the target and reads them again. This server's copies may lag, and a stop is for good, so it is never decided on a copy that might.
4. At or past now: it jumps. Still below: it stops for good, with one line, and writes nothing more (`derive-loop.8`).
5. A point not reached, or refused, is no answer. The life fails, and after the pause a new one starts from its marks.

`stop()` during any of these waits ends the deriver at once.

#### Below the ring

`flow` keeps each group's recent batches in a ring of `RING_CAP`, 4 MiB. A log reader below the ring is fed from the group's log (V5-49 item 4). Node says what it needs (`Node::feeds()`), and its host gives it as `NodeIn::Log`: first where the log starts and what was cut, then the batches in order. While other inputs wait, a host gives at most `PAST_CAP`, 1 MiB, of these batches in a row, so a long log does not hold a group's other work. The reader hears `expired` only where the log itself was cut past a change its cursor has not reached. A cut past outcomes and bare marks alone, which are no records to a deriver, ends nothing: its done mark stays at the last change before them, and every slot that holds another deriver's done marks has such a tail. The ring is read the same way: a cursor past the last change it dropped is not below it.

A live server's kernel thread reads the batches from its journal (`crates/io/src/kthread.rs`). The live journal is never cut yet ([HEAL](../../spec/HEAL.md) 2.10 designs the trim), so a live deriver never sees `expired`.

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

`Group::marks` gives each stream whose bits 12 to 62 are the name part asked for, with its slot and its applied mark (`srchi-marks.14`). It walks every stream of the group, so its cost is the table's size, paid once at each life's start.

The view reads the applied side alone, so it is the same on every copy at the same place in the log. A leader's table also holds the numbers of its unapplied tail, and a mark read there may be lost with the leader. A mark of 0 is not given either: a leader's table holds streams its judge made for asks that put no record, and a follower's does not.

Call 6's form 5 asks both groups of the target. With several kernel threads the hub asks each and puts the parts together. If the marks do not fit the call's room, the answer is "none". A name's done marks are at most 4,096 and always fit.

`srchi-marks.9`, `.10` and `.11` are the TypeScript half's: the kernel does not know what a number means.

### 2.10 The row before and after each record

```ts
fero.derive(orders, paid, (e, { row, prev }) => {
  if (row?.paid && !prev?.paid) return paid.set([row.user], op.incr(row.cents), { from: e })
}, { rows: true })
```

A record says what a write wrote, and a field write names one field. With `rows: true`, `fn` also gets the source's row right after the record, `row`, and right before it, `prev`: each frozen, and `undefined` where there was none. So a field write, an op and an expiry are judged by the whole row, as a row set whole is.

**They are the log's.** `row` and `prev` are the fold of the source's log up to the record, with the client's own fold (`client/src/fold.ts`, over `data`), never this server's newest rows. So they are the same each time the record runs, in any life and on any server, as `fn` must be (2.1).

**The fold, `Rows`** (`rows.ts`; `derive-rows.1`), holds every row of the source, and for each source slot the last record it has taken, its **place**. A record is folded as `fn` is given it, not as it is read, so the fold stands at the record that runs.

**A life's start** (`derive-rows.2`). `fn` must go on from rows as they stood at the life's cursors. The reader subscribes from each slot's place, and a record at or below the cursor is folded and not run. A deriver's first life in a process begins with no rows, at the log's start, so a start reads the source's log once from there.

**From one life to the next** the fold is kept: a life that fails, and each one after it, would read the whole log again every 100 ms. It may stand past the next life's cursors, where records ran and no done mark says so. So each record's `prev` is kept until the done mark of its slot has passed it, and a new life puts back the rows of the records past its cursor, the last first. This server's copy may lag behind a done mark this process was told is taken, so a cursor may be below it. The records up to that mark are not put back, and the life goes on after them: a done mark stays true (2.4).

**A cut log.** A log cut past a slot's place cannot give the rows, though the done marks be past the cut. So the place counts beside the cursor in 2.7's item 2, and the deriver stops for good, `expired`. That holds until the fold can begin from saved rows (section 6); no live server cuts a log yet.

**What it costs**: the source's rows, held a second time in this process, and a fold a record. 5.6 has the numbers.

**Refused**: `rows` that is not a boolean, `bad-arg`; `rows: true` on a stream, `no-rows`, since each of its records is a row whole.

**A line in development** (`derive-rows.3`). `e.value` is set by a row's whole write alone, so a filter on it passes over every field write, and looks right until someone writes a field. When `fn` reads `e.value` on a record that wrote a part of a row, one line says so, once a deriver, with the place in the app's code and the way out. It prints outside `NODE_ENV=production` only.

## 3. Bytes

Every form is in [SHAPES](../../spec/SHAPES.md): the marked record and a bare mark's record (5.2), their asks and answers (7.5), the `SUB` and the `END` with its earliest places (7.6), calls 1, 3, 6 and 9 (10.1), the take items (10.3), and all of these on the recorder's tape (10.4).

A marked write's record is the size of a plain one. A bare mark's record is about 19 bytes, and at most 25 below source sequence 2^21.

Refused by the codec: bit 6 that does not match bit 63 (`BadMark`), a bare mark at slot 4,096 or above (`BadSlot`).

## 4. Rules

### 4.1 Ids held here

"Off" is what the code does with the rule switched off (`RULE_OFF`). "Seen on" is the configuration (5.1) `world/tally.ts` plants the rule on; every one of the 14 ids it plants is also caught by a table (5.4).

| Id | Site | Off | Seen on |
|---|---|---|---|
| `derive-loop.1` | `marks.ts` | a cursor passes one record more than its done mark names | `crash` |
| `derive-loop.2` | `derive.ts` | `fn` is not awaited | `derive` |
| `derive-loop.3` | `issue.ts` | the refused write prints nothing | `derive` |
| `derive-loop.5` | `issue.ts` | a done mark names the newest queued record | `crash` |
| `derive-loop.6` | `derive.ts`, the read again and the fresh read | stops at the first `expired`; stops on a copy that lags | `cut` |
| `derive-loop.7` | `derive.ts` | stops where it could jump | `cut` |
| `derive-loop.8` | `derive.ts` | jumps over records it never ran | `cut-one` |
| `derive-loop.9` | `derive.ts` | the next life starts where the last one read | `crash`, `derive` |
| `derive-rows.1` | `rows.ts` | `prev` is the row after the record too | `derive-rows` |
| `derive-rows.2` | `reader.ts` | the rows begin at the life's cursors, with none of the rows before them | `derive-rows` |
| `derive-rows.3` | `derive.ts` | no read of `e.value` is heard, so no line is printed | table only |
| `srchi-marks.6` | `judge.rs` | a marked write's refusal is not logged on a first send | `crash` |
| `srchi-marks.9` | `issue.ts` | all of a record's writes to a slot take one number | `derive` |
| `srchi-marks.10` | `issue.ts` | no cap at 256 | `crash`, `derive` |
| `srchi-marks.11` | `issue.ts` | a done mark waits for no answer | `crash` |
| `srchi-marks.12` | `judge.rs` | a bare mark raises the leader's mark and puts no record | `derive` |
| `srchi-marks.13` | `issue.ts` | the loop never waits for its writes | table only |
| `srchi-marks.14` | `streams.rs` | the view reads the leader's tail | `crash`, `derive` |
| `subscribe.21` | `derive.ts` | a batch that does not read counts as `expired` | table only |
| `subscribe.22` | `reader.ts` | the reader goes on after `expired` | table only |

The tally's bar is 12 of the 14 it plants, and 14 are caught. Seven are caught by a seed as well as a table: `derive-loop.1`, `.2`, `.5`, `.8`, `srchi-marks.6`, `.11`, `.12`.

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
| `cut` | derivers on servers 0 and 1, a 1 KB ring, and `orders`' log cut |
| `cut-one` | server 0's deriver alone, `behind`'s ring, `cut`'s cut, and `crash`'s crash rate |
| `derive-rows` | `two`'s derivers, given `{ row, prev }`, with a 1 KB ring and clients that call methods, write fields and ops, and remove rows |

On `behind`, `cut`, `cut-one` and `derive-rows`, each life of server 0 stops its deriver after `fn` ran some records (`PAUSE_AFTER`: 4 on `cut`, 16 on the rest), writes 64 rows of its own to `orders`, in the cut rows asks the world to cut the log, and derives again at once. The missing wait is on purpose: on `cut` it lets server 1's marks pass the cut between two reads, which is how a jump comes about. Its ring holds about two batches, since the few records server 1's marks leave to read must be past it.

A cut goes to the lowest index applied by the copies that are up, and never moves down. It is the log as a reader sees it: Raft's own log and the disks keep their entries.

`fn` is `plan` in `world/derive.ts`. It gives each source row one plain output, one that names the record, and for some records one guarded by the source's version, so that refusals on the row happen. Some records give nothing, removes give a remove, and every eighth record waits for a later step.

On `derive-rows` `fn` is `rowPlan`: what it writes names `row` and `prev` whole, so a wrong one is a wrong output.

The heal at a seed's end waits until the deriver has caught up (D-done).

`base`'s chaos, which all seven keep, crashes servers and cuts them off from each other. Section 6 names the configurations not built yet.

### 5.2 Monitors

In `world/derive.ts`, over the committed logs, the events of each life and each life's restart points.

| Monitor | What it holds |
|---|---|
| D-once | each output of a record `fn` ran is one record of the target's log, and nothing is there that `fn` did not make; every run of a record makes the same outputs |
| D-lost | after every outside step: no record at or below a restart point readable from the committed logs has an output missing |
| D-fold | the target's plain outputs are the fold of `plan` over the source's log |
| D-answer | `done` names the version that landed; `skipped` has a later number of its stream committed before it; a refusal on the row has its record in the log |
| D-bare | a bare mark is a done mark: it goes to the name's home slot alone and rises within a life; when it is sent, `fn` has run every change record of its slot up to the one it names, and every output it covers is committed |
| D-done | at the end, the done mark of every source slot is at its last change record |
| D-rows | `row` and `prev` are the folds of the source's committed log up to the record and up to the one before it, by a fold of the monitor's own; each run of a record is given the same |
| D-stop | a deriver that stopped with `expired` was below the cut by the **committed** marks, at some step while it decided |

D-stop reads the committed marks and not what the deriver's copy held, so a stop decided on a lagging copy is red.

After an `expired` stop with no deriver left running, D-fold and D-done are not asked, and D-once lets an output of a record at or past its slot's restart point be missing.

Commits between two outside steps are seen together, so D-lost cannot place a fault inside one step.

### 5.3 The hard cases, counted

Each run prints `reach <config>: ...` on the error stream. On six rows (all but `derive`) `--reach` fails when a case the row needs was never reached. `derive`'s counts are printed and not judged.

| Case | Needed in |
|---|---|
| (a) a target's leader killed with a marked write on its disk past the commit | all six |
| (b) a marked write answered `skipped` | all six |
| (c) one refused on the row | all six |
| (d) a life that started from another life's marks | all six |
| (e) a record run again after one of its outputs had committed | all six |
| (f) a server crashed with a done mark out | `crash` |
| (g) a jump past a cut | `cut` |
| (h) a stop with `expired` | `cut-one` |
| (i) a reader fed from the log below the ring, in a seed with no stop | `behind`, `derive-rows` |

(g) is the thin one: 23 jumps in `cut`'s 1,000 kept seeds. A jump needs the twin's done mark to pass the cut between two reads, so `derive-loop.6` and `.7`, which only a jump reaches, are red in no seed of the first 20.

### 5.4 Event tables

- **The kernel's**, KM1 to KM7 in `crates/sim/src/kernel_events.rs`: a marked write, its repeat, its refusals on the row, a bare mark, what is left out, the view, and a new leader's table. `cargo test --release -p sim` and `sim-run kernel-events` run them. The runs beside the plain model send no marked write, so these tables and the full-stack world are the kernel half's only cover.
- **The deriver's**, in `server/derive/test/`: `issue.test.ts` (numbers and done marks), `marks.test.ts` (a life's start), `loop.test.ts` (lives, ends, `expired`), on the client's scripted server, a hand-made copy of the target's marks (`copy.ts`) and a hand-made source (`source.ts`). `rows.test.ts` holds the fold alone: what it gives, what it puts back, what it keeps. `judge.test.ts` runs whole derivers, one or two of a name, with rows and without, against a target that judges as the kernel does, under seeded faults.
- **The wiring**, in `server/test/derive.test.ts`, on the scripted line, and in `server/test/derive-rows.test.ts`, on a real server that is killed and started again with more log than its ring holds.

`node tools/bite.mjs derive` runs them with each id switched off in turn.

### 5.5 The model

[models/derive](../../models/derive/README.md) is a TLA+ model of one source slot: up to three processes under one name, done marks, cuts, `expired`, copies that lag, leader changes and crashes. `run.sh` ends `ok derive model`.

It holds: no output twice, a taken one stands, none lost, every record handled, answers true, no stop on a lagging copy, a stopped deriver writes nothing, and every output done at the end.

These changes to the design must break it, and do. Do not try them again:

| Change | What breaks |
|---|---|
| a done mark that waits for no answer (`v-early`, `v-early-tail`) | a write is lost |
| a write that does not name the number before it (`v-no-chain`) | a write is lost: made again, it reads as a repeat |
| a refusal on the row not logged on a first send (`v-refuse-unlogged`) | the refusal is judged again and may turn into a write |
| `expired` decided on a lagging copy (`v-lag-stale`) | a stop for good where the marks let it jump |

An earlier design took a life's start from the lowest mark over every slot the name had written, with a list of those slots kept in the log. It was sound too, but each new pair of a source slot and an output slot cost a commit before its first write, and each life's start had to wait for that list. The done marks alone say as much.

Not covered: a second source slot, more than three records, and the real 256 (the model's is small).

### 5.6 Costs and pins

What a deriver adds to a plain write: nothing in bytes, and for each source record at most one done mark when caught up, about one in 64 records when behind (2.5). A new output slot costs nothing.

Streams are held for ever: one for each source slot and output slot it wrote to, and one done stream for each source slot (7.1 item 6). A target keyed as its source stays near one a source slot.

**With rows** (2.10), on the cloud box at 10,000 rows of four fields: 2.7 µs for a record against 0.9 without; 1.4 µs for each record a start reads; about 420 bytes a row held.

The issuer counts what it sends (`Issuer.counts`: writes and done marks), and its tests hold the counts. No timed bar is set, and the world does not check the counts on seeds.

### 5.7 Gates

`node tools/gates.mjs` runs these:

- `ts-derive`: the tests of `server/derive/test/`. `ts-server` holds the wiring's.
- `bite`: `node tools/bite.mjs` ends `ok bite`, the deriver's ids among the rest.
- `world-group` and `world-one`: `crash` and `two`, seeds 1 to 200, equal to the lines kept in `world/sweep/`, under a kernel thread a group and under one thread.
- `world-derive-rows-group` and `world-derive-rows-one`: seeds 1 to 200 green.

Run these by hand after a change here:

- `node world/run.ts --config <row> --seeds 1..1000 --reach` ends `ok world` for each of the seven rows of 5.1. `world/sweep/` keeps the 1,000 lines of each but `derive-rows`.
- `sh models/derive/run.sh` ends `ok derive model`, after any change to 2.3, 2.4, 2.5 or 2.7.

## 6. What is left to build

- **A start from saved rows.** With `rows: true` a deriver's first life in a process reads the source's whole log (2.10). A server's own saves hold its rows at a place in the log, and a read of the past wants the same ([PAST](../../spec/PAST.md) 5).
- The script `tail-restart`: a life on the target's leader ends with an output in the leader's uncommitted tail, the next life reads its marks, and the leader dies and loses the tail. It would let a seed catch `srchi-marks.14`, which only a table and the model catch now.
- The script `many`: a record with 257 writes to one slot, for `srchi-marks.10`.
- Configurations that aim at leaders alone, and that call `derive()` twice on one server.
- The reader's own bound: it stops taking records while the loop waits for room. And the server's grant in place of the fixed limit ([SURFACE](../../spec/SURFACE.md) 2.3, slice 4).
- The view form, a `derive()` with no `fn` (`derive-view.1` to `derive-view.12`, slice 5; `derive-view.11` is slice 8's).
- One runner a share, so derivers under one name split the source (`derive-loop.10`, slice 6), and a consumer's cursor (`srchi-marks.1`, slice 6).
- Several sources, and `from: 'latest'`. No slice holds them yet.

## 7. Risks and open points

### 7.1 Risks

- **3. Seeds miss rare cases.** Seven of the 14 ids are caught by a table and by no seed. The model covers many of the orders the seeds do not reach.
- **4. A deriver far behind reads its source from the log.** That is a long read beside the group's other work, and nothing has timed it.
- **5. More gaps on one stream.** Two processes under one name share its streams, so each sees numbers the other sent. The client's resend rule settles it, at the cost of more asks.
- **6. A deriver's streams are kept for ever.** They have no lease. A name no longer used leaves its marks behind until slice 6 can drop a reader.
- **7. Two names with one name part.** The odds are about 2^-50. Each takes the other's writes for its own, and the sign of it (2.3) comes only with a done mark, so writes may be lost before one of them stops. The way out is another name.
- **8. The path past 2^53 is held by one table.** No seed gets a source sequence near 2^45. `issue.test.ts` holds the numbers there.

### 7.2 Open points

- **1. What a user's `changes()` reader gets for an outcome and a bare mark in the log.** The deriver passes over both. Slice 4's reader must say whether it hides them or shows them. If it shows them, the ring and the cut must count them for it, where they count changes alone now (2.7). Closes on [SURFACE](../../spec/SURFACE.md), with that reader.
- **4. A failure that comes back in every life.** The next life runs the same record and fails the same way, about ten times a second, with a line each time and no progress. No output is lost. An `fn` that always throws on one record does it, and so does a write refused for a reason that is not on the row. `too-large` is one such: the kernel logs it for an op that takes its row past 64 MiB, but `ON_ROW` does not hold it. An app's own rules (slice 4) will add more. Closes with `too-large` in the list, and an answer for the rest: a longer pause, or a stop for good.
- **5. The trim must know each slot's last change.** What a log gives a reader below the ring names each slot's last change it cut (2.7). The world reads it out of the entries. A live server has only what its snapshot holds, which is each slot's sequence, outcomes and bare marks counted: with that, a deriver whose source ends in one stops for good with nothing missed. Closes when the snapshot holds the last change beside the sequence ([HEAL](../../spec/HEAL.md) 2.10), before the live trim is built.
- **9. One name used for two sources.** Two derivers of one name into one target, from two sources, share streams, so one's writes read as repeats of the other's. A second `derive()` of the pair in one process is refused; on two servers nothing sees it. Closes with a done mark, or a row of the name's, that says which source it reads.

### 7.3 Owner points

None open.

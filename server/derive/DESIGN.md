# The deriver and its marks in slice 1a: the design, before its code

## Before you read

**What it designs**, in slice 1a, the simulated half of slice 1 (BUILD 3.4): (1) **`derive()` in record form** (L5), a loop on a server's main thread that reads `orders` record by record, runs `fn` once for each, and writes `totals` with marked writes, so that each record changes the target exactly once, through a leader's death; (2) **marks** (L2): what a mark is, how a leader judges and applies a marked write and a bare mark, how `marks(name)` reads them, and the joined-slot rows in `#groups`; (3) **the kernel's stage M**, the Rust half, as a plan that fits the judge, the apply and the reads as built. Also the deriver's monitors, the check of "exactly once" over 1,000 full-stack seeds, and E-61's owed model.

**What it does not design.** The full-stack world, the line, Node, own asks and the turn: [server/DESIGN.md](../DESIGN.md), **the server page**. The client's session and stream code, codec, lens and `flow`: [client/DESIGN.md](../../client/DESIGN.md), **the client page**. The kernel as built, and stage D: [crates/kernel/DESIGN.md](../../crates/kernel/DESIGN.md), **DESIGN**. 1.2 names each seam once. Outside slice 1: the view form; `{ rows: true }` (`derive-rows.1`) and the public `changes()` (`changes.1`), slice 4; pacing (`srchi-marks.13`, slice 4); derivers that split a source (`derive-loop.10`) and a consumer's cursor (`srchi-marks.1`), slice 6; slot moves and locks (slices 3, 4), which E-61's `fence.*` and `fenced` rules need.

**Marks.** *(counted)* counted from files. *(checked: file)* read there. *(reasoned)* argued, not run. *(a guess)* a guess; every size, dial and time is one. This page ran nothing, so no *(measured)* mark. Line numbers are as of 2026-12-07.

**Pages it cites.** **BUILD**, **LAYERS**, **API**: `docs/v5-space/*.md` on the `design` branch; **E-61**: `docs/v5-space/experiments/E61-marks-from-code/README.md` there. **P5**: [probes/p5](../../probes/p5/README.md) and `OneNumberDerived.tla`. **SHAPES**, **NOTES**, **the ledger**, **slices.json**: [spec/](../../spec/README.md). V5-n: [docs/DECISIONS.md](../../docs/DECISIONS.md).

**Words.** **Source** and **target**: `orders` and `totals`; a **record** `e` is one source record. **Reader name** `name`: the deriver's name, by default the target's. **Life**: one run of the loop, start to end. **Write number** `w`: a write's place, 0 to 255, among one record's writes to one output slot. **Mark**: since V5-30, the high mark of a deriver's stream at one output slot (`stream-numbers.4`). **Bare mark**: a mark with no change, for an output slot a record left idle. **Joined slot**: an output slot the reader has committed a row for in `#groups`; the **home slot** is joined before the first record. **Restart point** and **floor**: per source slot, where a new life starts, and the earliest record it can still read.

---

## 0. The picks, one line each

| # | Point | Pick | Held by, or why |
|---|---|---|---|
| 1 | Where | A server's main thread, beside `data`, in the process that calls `derive()` | LAYERS 8.8; every server holds every group (NOTES 51) |
| 2 | Source read | A `SUB` per `orders` group over call 3, mode 2, selector 1, from the local `flow` ring; take items of kind 1 | SHAPES 10.3 kind 1 |
| 3 | Floor in slice 1 | The local ring's, per slot | Selector 4 is slice 4's; owner point 1 |
| 4 | Writes | Own asks down call 1, through the client's stream code, with the deriver's id and numbers | The server page's picks 13, 14 |
| 5 | Stream id | Bit 63; bits 12 to 62 from FNV-1a 64 of the name; bits 0 to 11 the source slot | `stream-numbers.1`; SHAPES question 9 |
| 6 | Numbers | A write `seq × 256 + w`; a bare mark `seq × 256 + 255` | P5 `number.chain`; LAYERS 3.2 |
| 7 | A mark's bytes | The record's stream and number, with bit 6; fields 8 to 10 go | SHAPES question 30; owner point 3 |
| 8 | A bare mark's slot | Field 11 of a kind-2 record, a `u16` | SHAPES 5.2's open slot |
| 9 | Joined-slot rows | `#groups`, depth 2, partition `{target}/{name}`: one slot, one leader | `joined-slots.1`; LAYERS 6.2 |
| 10 | Home slot | The slot of the text `{name}`; written every life; its answer is the barrier | `joined-slots.2`; 2.3 |
| 11 | `marks(name)` | Marks first, then the joined set after the barrier; lowest over joined slots and home; applied layer only | `srchi-marks.11`, `.14`; 2.4 |
| 12 | Mark to cursor | `w = 255`: done; else run the record again | 2.4; E-61 K09 |
| 13 | Joins | Answered before the record's writes go and before the next record | 2.3 |
| 14 | Bare marks | When caught up, else every 64 records *(a guess: a dial)*; only to joined slots with no write waiting | `derive-loop.4`, `.5` |
| 15 | Row refusal | Logged on every copy, so it raises the mark | `srchi-marks.6`; 2.6 |
| 16 | A life's end | `timeout`, `destroyed`, an internal code, a source `END` other than `expired`; next life after 100 ms *(a guess: a dial)* | `derive-loop.9` |
| 17 | `expired` | Read the marks again; jump, or stop with one printed line and `stop()` settled | `derive-loop.6` to `.8`; owner point 2 |
| 18 | The 256 cap | Refused in TypeScript when issued, never sent | `srchi-marks.10` |
| 19 | Left out | `from: 'latest'`, `{ rows: true }`, several sources, the view form: the client page's left-out refusal (its 2.12) | BUILD 3.4, L5 |
| 20 | `#sessions` | A deriver's stream is no session: no lease, no lapse | 2.8; risk 6 |
| 21 | Between lives | The old issuer stops and drops its waiting writes before the next life reads | 2.1 step 9 |

---

## 1. Where it sits

### 1.1 Files

```
server/derive/  derive.ts   the loop, the Runner, a life's start and end        (2.1, 2.7)
                reader.ts   one SUB per source group, kind 1 items, END          (2.1)
                marks.ts    marks(name), the barrier, the joined set, cursors    (2.3, 2.4)
                issue.ts    numbers, stream ids, joins, bare marks, the cap      (2.2, 2.5)
                test/       R-issue, R-marks, R-bare, R-loop                     (5.4)
world/          the deriver's scenario, configurations, monitors D-*         (5.1 to 5.3)
crates/wire     record.rs, ask.rs: bit 6 with the stream; a bare mark's slot  (M1)
crates/kernel   judge.rs, batch.rs, tail.rs, apply.rs, streams.rs, view.rs    (M2, M3)
```

**Walls** *(reasoned)*. `server/derive/` imports the client's stream code and codec, and the server's `Line`. Only the `derive` export imports it. The kernel never sees a reader name. It sees a stream id with bit 63 set, and it compares numbers. So stage M adds forms to the judge, not ideas (2.9).

### 1.2 Seams, and who owns each

| Seam | Owner | What this page needs |
|---|---|---|
| Own asks down call 1; answers as kind 9 | the server page (picks 13, 14; S7) | Before stage D: plain writes (7.2 item 3) |
| Call 3: a local `SUB` in mode 2 from a cursor; kind 1 items | the server page (its 2.6 leaves call 3 out of 1a); the client page (`flow`, F1) | Call 3 in 1a for this use (7.2 item 4) |
| Call 6: a marks form | the server page (2.8); DESIGN (`view`) | Stage M, step M3 |
| A server's reads of `#groups` rows | the server page (2.8, the reads `connect()` makes) | The rows of one partition |
| The stream code | the client page (C4) | The deriver's id and numbers; no lease; 0 before a new life's first write |
| The codec: depth-2 keys, kind 2, bit 6 | the client page (C2, C3); `wire` (W1, M1) | Section 3's edits |
| `{ from: e }` on the lens | the client page (C4) | Taken only with an `e` from a live loop |
| The one-line fault print | the server page (S5, the fault boundary) | `derive-loop.3`; the stop on `expired` |
| Bit 63 left clear | the client page (pick 12, session ids); DESIGN stage D (run streams, the slot leader's stream) | E1 |
| A lease check that skips deriver streams | DESIGN's step for `client-sessions.5` (the client page's 7.2 item 1) | 2.8 |
| The world, and its `deriver` monitor row | the server page (5.1, 5.2) | 5.1 to 5.3 fill that row |
| E-61's owed model | the models lane | 5.6 |

---

## 2. How it works

### 2.1 One life of the loop

`derive(orders, totals, fn, { name })` checks its options (pick 19), starts a life and returns `Runner { lag, stop() }` (API 3.11). A life:

1. **Marks.** Reads the reader's marks from the local copies of `totals`' groups (2.4).
2. **Home, the barrier.** Writes the home row, awaits it, and waits until the local `#groups` copy has applied that version (2.3).
3. **Joined set.** Reads its `#groups` partition locally: `J`, a set of (source slot, output slot).
4. **Cursors.** Per source slot `s`, the lowest mark over `J(s)` and home, made a cursor `c(s)` (2.4): the restart point (`derive-loop.1`).
5. **Read.** One `SUB` per `orders` group over call 3: mode 2, selector 1, field 6 holding `c(s)` per slot. Each take's kind 1 items are batches in offset order; the reader decodes them with the client's codec, drops a record at or below its slot's cursor, and queues the rest as they arrive; one queue keeps each slot's order *(reasoned)*. This is the live link's Rust half (`flow`, the client page's 2.10) with a local subscriber in log mode: no socket, no `DELTA`, no client fold.
6. **fn.** For the next change record (kind 0), runs `fn(e, ...)` and **awaits it** (`derive-loop.2`). Kinds 1 and 2 change no row; they only move the cursor (7.2 item 2).
7. **Writes.** Each write `fn` makes with `{ from: e }` goes to `issue.ts`: numbered (2.2), held behind its join if the slot is new, then handed to the stream code. Not awaited (`derive-loop.3`). A record counts as run once `fn` has settled and its joins are answered (pick 13).
8. **Bare marks**, grouped, to idle joined slots (2.5).
9. **The end.** A failure that is not a refusal (`derive-loop.9`), `expired` with no jump (2.7), or `stop()`. The life closes its `SUB`s and stops its issuer: each waiting write leaves the stream code and rejects with the life's error. Copies already on the wire may land; the take rule judges them like any *(reasoned)*. After the pause, a new life starts at step 1.

**A leader's death.** A `totals` leader's: the stream code sends waiting writes again, and the new leader judges them by marks rebuilt from its applied layer (M7); no new life. An `orders` leader's: the reader reads its local copy and waits for the new leader's commits. The deriver's own server's: its app code calls `derive()` again on start, and the new life starts from the marks (`crash`).

The loop runs in the main thread's turns (the server page's 2.7). `fn` runs inside the fault boundary, so a throw ends the life too; running a record again is safe because `fn` must be deterministic (E-61 `nondet`).

### 2.2 Numbers and streams

- **The stream id** (pick 5) is `sid(name, s) = 2^63 | ((fnv64(utf8(name)) & (2^51 − 1)) << 12) | s`, the same in every life and process, so its high mark at an output slot is the reader's mark there (`stream-numbers.1`, `.4`). Two names under one target share an id at odds of about 2^-51 a pair (owner point 3).
- **A number** (`srchi-marks.9`) is `seq × 256 + w`: `seq` the record's slot sequence (SHAPES 5.2 field 4), `w` its writes to that output slot counted from 0. Writes reach the stream code in the order `fn` made them, so they are sent and taken in that order (`stream-numbers.4`'s chain). Numbers rise along a stream but skip, which the client page's "from 1" must allow (E6).
- **The cap** (`srchi-marks.10`). A 257th write of one record to one slot is refused `too-many-outputs` (24) when issued: never sent, no mark. Past `seq` 2^45 a number passes 2^53, so `issue.ts` holds it as `bigint` (the pair form, LAYERS 3.2); the kernel compares `u64`s *(checked: streams.rs:505)*.
- **A new life** names 0 as the number before its first write to each slot (`stream-numbers.3`). It starts from the marks; a write of a record run again that is at or below its slot's mark gets the kept answer or `skipped` (P5's `number.start`).
- **Answers** follow the client page's table (its 2.4). `gap`, `unknown`, `moved`, `retry` and `no-leader` mean the write goes again. At or below the mark, the leader gives the kept answer while it holds one, and `skipped` after that, never `applied` (`stream-numbers.8`; E-61's `skip.say`).

### 2.3 Joined slots and the home slot

**Rows.** `#groups` at depth 2 (`record-key.1`): partition `{target}/{name}`; rows `home`, value `{ slot: o_h }`, and `j:{s}:{o}`, value `{ s, o }`. One partition means one slot, group and leader for all of a reader's rows, so their slot sequence is their commit order *(reasoned)*.

**Home** (`joined-slots.2`). `o_h` is the target slot of the text `{name}` as a partition (SHAPES 2). Every life writes the home row whole before its first record; the answer names the row's version (`writer-judging.10`), the barrier of 2.1 step 2.

**A join** (`joined-slots.1`). Before the first write from source slot `s` to output slot `o`, if `(s, o)` is not in `J`, `issue.ts` writes `j:{s}:{o}`, awaits it, adds the pair to `J`, and lets the write go. Once per (name, s, o): later lives find the row; two processes racing on it do no harm. Right after a new join, for the record `r` that needed it, a bare mark for `r − 1` goes to that slot, as `derive-loop.4` asks of a slot idle at `r − 1`; at once, so the new slot does not hold the restart point back *(reasoned: no record before `r` in this life wrote to `o`, `fn` is deterministic, and records at or below the cursor are done on every joined slot)*.

**Why the barrier.** LAYERS 3.4: a copy that is behind gives lower marks, which is safe. True for marks; not for the joined set. A copy behind shows fewer joined slots, and the lowest over fewer can be too high: E-61's `marks-marked`, LOST on `d-short` in 13 steps. A deriver reads a local copy, which lags after its server restarts. So a life writes a row and waits to see it; then every join committed before it is visible *(reasoned; 5.6 checks it)*.

### 2.4 `marks(name)`

1. **Marks first.** Call 6's marks form (E7) takes the name's 51-bit part. It returns `(output slot, source slot, applied mark)` for each of the name's streams in the local copies of `totals`' groups. It reads applied state only, so a leader's uncommitted tail never counts (`srchi-marks.14`; E-61 K14, `marks-tail`).
2. **Then the barrier and the joined set** (2.3).
3. **The lowest** (`srchi-marks.11`). For each source slot `s`, `M(s)` is the lowest mark from step 1 over `J(s)` and `o_h`. A slot with no stream reads 0.
4. **The cursor.** Let `r = M >> 8` and `w = M & 255`. If `M` is 0, then `c` is 0 and every record is read. If `w` is 255, record `r` is done, so `c = r`. Otherwise `c = r − 1`, and record `r` runs again: any of its writes that were already taken get their kept answers, or `skipped`. E-61's K09 counted a record done on any mark, and broke DONE in 6 steps. Source sequences start at 1, so 0 is never a real mark *(reasoned: SHAPES 5.2 field 4)*.

**Why marks come before the joined set** *(reasoned)*. A record's joins commit before any write or bare mark naming it or a later record (pick 13), so a mark seen in step 1 committed after the joins it rests on, which committed before the barrier row, so they are in `J`. The other order fails: between the two reads a second process under the name (`two`) joins a new slot and bare-marks past a record; its write to that slot is lost; the restart point passes the record. E-61 never ran this, since its model reads both in one step.

### 2.5 Bare marks

- **Where.** Only to joined slots; home always is. A bare mark to `o` for source slot `s` names `q`, the last record of `s` that `fn` has run, as `q × 256 + 255` (`derive-loop.5`), and only if `o` has been idle since its last write; if `q` wrote to `o`, the mark is already at `q`'s last write.
- **When** (pick 14). Per `(s, o)`: when the reader is caught up (its queue empty), else every 64 records; and right after a new join (2.3).
- **Order.** A bare mark is one more number on its stream, chained behind the life's earlier writes to that slot, and taken only above the mark with its number before at or below it (`stream-numbers.4`). E-61 needs `bmark.inorder` or `bare.idle`; the chain is the first, and waiting until no write to the slot waits is the second, so both hold.
- **Log and answer** (`srchi-marks.12`). A kind-2 record in a log entry of its own, judged by a write's take rule, answered done with no version.

### 2.6 Answers, refusals and failures

| Answer to a marked write | The issuer | Rule |
|---|---|---|
| `applied`, or the kept answer to a copy sent again | settles the write's promise | `stream-numbers.8` |
| `skipped` | settles it as skipped (API 3.11's `Ack.skipped`) | `stream-numbers.8` |
| `conflict`, `absent-row` (refused on the row) | rejects the promise. If no one has called `then` on it, prints one line, once. The loop goes on | `derive-loop.3`, `srchi-marks.6` |
| `gap`, `unknown`, `moved`, `retry`, `no-leader` | sends the write again | the client page's 2.4 |
| `timeout`, `destroyed`, an internal code | ends the life with that error | `derive-loop.9` |

**A refusal on the row raises the mark.** The kernel logs it on every copy, the first included (2.9), so the stream's high mark commits with it (`stream-numbers.5`), and a later copy gets the kept refusal or `skipped`, never a second judgment (`stream-numbers.7`; E-61's `refuse.mark`, `refuse.above`). `client-sessions.7` says "a refusal is left out of the log only for an attempt's first send"; this page reads that as a limit on leaving a refusal out, not an order to (7.2 item 1). The client must not make such a number a hole; if it did, the next number before would still be at or below the mark, and the write still taken *(reasoned)*. **What leaves no mark:** no marked write is refused `fenced` or `forbidden` in slice 1 (no locks or rights yet), and `LEFT_OUT` (judge.rs:71) is about what slice 1 builds, not the row (M5).

### 2.7 `expired`

The ring keeps each group's last batches under a byte cap, with each slot's floor (the client page's 2.10). Suppose a `SUB` names a cursor below its slot's floor. Then `flow` ends it with `END expired`, and the `END`'s field 4 gives the floor as a cursor (SHAPES 7.6). The life then does three things:

1. It closes its other `SUB`s and stops its issuer, as in 2.1 step 9.
2. It reads the marks again, as in 2.4, from applied state only (`derive-loop.6`, `srchi-marks.14`; E-61 K14).
3. If every slot's new cursor is at or past the floor, it starts a new life from those marks (`derive-loop.7`). If not, it stops with `expired` and never skips a record (`derive-loop.8`). The stop prints one line and settles `stop()`.

In slice 1 the floor is the local ring's floor (pick 3). The `cut` configuration makes the ring small, so that these steps run (5.1).

### 2.8 Marks beside stream numbers and `kag-c0`

Since V5-30 a mark is no separate counter: **it is the high mark of one reader's stream on one source slot, at one output slot.** The leader's whole check is `stream-numbers.4`, take a copy if `before ≤ hi < number`: a repeat gets the kept answer or `skipped` (`.7`, `.8`), a number before above `hi` gets `gap` (`.6`), and the record holds stream and number, so the mark commits with the output (`.5`; E-61's `apply.mark`). That is P5's design *(checked: OneNumberDerived.tla, `number.chain`, `marks.lowest`)*. A deriver's stream differs from a session's three ways. **Its numbers mean something**: `seq × 256 + w`, so two lives or two processes give one output one number, and the first copy to land is taken. **It has no lease**: `client-sessions.5` holds while "its session has not lapsed", and a lapse that made the leader forget the stream would drop the mark; P5's k06 breaks Once that way in 8 steps *(checked: probes/p5/results/mutants.md)*, so the lease check skips bit-63 streams (pick 20). **Its floor** is its own lowest unanswered number (`stream-numbers.9`).

**`kag-c0`** (V5-44; `stream-numbers.16`) is about calls. While a writer's call to a partition runs, that writer's later asks to that partition are refused `retry`. A deriver makes no calls in slice 1, so `.16` never fires on its streams. A call's taken record shares only the take rule with a mark. If a later slice lets `fn` call a method, the call runs in a run stream (`stream-numbers.15`), never in the reader's stream *(reasoned)*.

### 2.9 Stage M in the kernel

Every change fits the door, judge, apply and reads as built. None adds an input or an effect *(reasoned)*.

| File | Change | Rule |
|---|---|---|
| `judge.rs` | `left_out` (407) no longer refuses `w.mark` *(checked: judge.rs:410)*. A marked write with count 1 and a version guard, or none, goes on to the row checks like any write | none (a slice switch) |
| `judge.rs` | In `refuse` (310), `logged` becomes `rule!("srchi-marks.6", marked, off = false) \|\| rule!("client-sessions.7", ask.parts.copy != 0, off = true)` | `srchi-marks.6` |
| `judge.rs` | A new `bare` path for a kind-2 change. Its slot comes from the ask, not from `record-key.1`'s key (154). It runs `streams.find`, `mark` and the repeat and gap checks (159, 165) as for a write, then `open.put(.., Put::Mark)`. The kept answer is done, with no version | `srchi-marks.12` |
| `batch.rs` | `Put::Mark` (41): kind 2, bit 6, fields 4 to 7 and the slot | none |
| `tail.rs` | `Kind::Mark` (71): a tail row with no key and no place | none |
| `apply.rs` | `parts` (525) gives `None` for a bare mark today; stage M adds its branch: slot from field 11, `seq.apply`, applied layer raised, kept answer noted, no notice | `positions.1` (leaned on) |
| `streams.rs` | `marks_of(name_part, f)`, a read-only walk giving `(slot, stream, mark)` for each bit-63 stream of that name part; a way to a stream's layers, so PK7 counts it and `tests/rules.rs`'s scan lists it. Site: `rule!("srchi-marks.14", s.applied.mark, off = s.end.mark)` | `srchi-marks.14` |
| `view.rs` | `marks(name_part, f)`; call 6's form at the WASM seam | none |

`srchi-marks.9`, `.10` and `.11` have no kernel site: the kernel treats a number as opaque, and the lowest mark is worked out in TypeScript. DESIGN 2.2 lists them at the judge, so S0.2 corrects it.

---

## 3. Bytes

These are SHAPES edits, listed as stage-0 steps for the lead. **None is made here.**

| # | Where | Edit |
|---|---|---|
| E1 | 5.2 and 7.5, field 5 | A deriver reader's stream id is `sid(name, s)` (2.2). Every other stream keeps bit 63 clear: session ids, run streams, and the slot leader's own stream. This closes field 5's "by stage M's" |
| E2 | 5.2, fields 8 to 10 | They go. Bit 6 of field 2 now means "fields 5 and 6 are a mark". It is set exactly when field 5's bit 63 is, and a reader refuses a mismatch by name |
| E3 | 5.2, field 11 of a kind-2 record | The output slot, as a `u16`. A reader refuses 4,096 or more, as it does a mark's slot today. This replaces "how its record shows its slot is not drafted yet" |
| E4 | 5.2, "Marks in slice 1" | The codec reads bit 6 with fields 5 and 6 from its first build. The kernel writes bit 6 from stage M on |
| E5 | 7.5, fields 14 and 17 | Field 17 goes. A marked write sets bit 6 in its kind byte. A bare mark's kind byte holds record kind 2 and bit 6, followed by the slot as a `u16` and no key |
| E6 | 7.5, field 6 | "From 1, rising" becomes "rising". A deriver's numbers skip |
| E7 | 10.1, call 6 | A third form: a name part goes in; each of that reader's streams comes out, as `(slot, stream, applied mark)` |
| E8 | 10.3, kind 1 | The deriver's reader, through call 3's local `SUB`, is also "a reader of the log in this process" |
| E9 | 12, questions 9 and 30 | Question 9 closes for a deriver by E1. Question 30 closes as "a number set once: the stream id", with 5.7's counted pin (owner point 3) |

**What it saves** *(reasoned from the field widths)*: a marked change record is no bigger than a plain one; the draft's fields 8 to 10 cost 12 bytes for `totals` near sequence 300 (7 text, 2 slot, 3 place); a bare mark is about 19 bytes.

`wire` today refuses a bare mark that has no mark, and a mark slot of 4,096 or more *(checked: crates/wire/src/record.rs:341 to 352)*. Its goldens with marks (`record-mark.txt`, `record-bare-mark.txt`, `ask-write-mark.txt`, `bad-record-mark-slot.txt`, `bad-change-kind-mark.txt`) are made again at M1.

---

## 4. Rules

### 4.1 Ids held, with a switch

The TypeScript marker is `rule('id', ...)` in its three forms, as in the server page's 4.1; Rust uses `rule!`. There is one switch per id. 17 ids are held *(counted)*.

| Id | Site | Off form |
|---|---|---|
| `derive-loop.1` | `marks.ts`, `cursorOf(M)` | Counts a record done at any `w` (E-61 K09) |
| `derive-loop.2` | `derive.ts`: `const p = fn(e); await rule('derive-loop.2', () => p, undefined)` | Does not wait for `fn` |
| `derive-loop.3` | `issue.ts`, a refusal's handler | Prints nothing |
| `derive-loop.4` | `issue.ts`, the bare-mark pass | Sends no bare marks |
| `derive-loop.5` | `issue.ts`, a bare mark's number | Names the newest record queued, before `fn` ran on it (`bare.read`) |
| `derive-loop.6` | `derive.ts`, on `END expired` | Stops at once, without reading the marks again |
| `derive-loop.7` | `derive.ts`, after reading the marks again | Stops, even when the marks are at or past the floor |
| `derive-loop.8` | `derive.ts`, below the floor | Jumps to the floor (`skip-ahead`) |
| `derive-loop.9` | `derive.ts`, at a life's end | The next life starts where this life last read, not from the marks (K16) |
| `joined-slots.1` | `issue.ts`, a write to a new slot | Sends the join but does not await it |
| `joined-slots.2` | `derive.ts`, before the first record | Writes no home row and skips the barrier |
| `srchi-marks.6` | `judge.rs`, `refuse` (2.9) | Logged as a plain refusal: never on a first send |
| `srchi-marks.9` | `issue.ts`, a number | `seq × 256`, with no write number (`no-wnum`, K06) |
| `srchi-marks.10` | `issue.ts`, the cap | No cap: `w` runs into the next record's numbers |
| `srchi-marks.11` | `marks.ts`, the lowest | Lowest over only the slots that hold a mark (`marks-marked`, K13) |
| `srchi-marks.12` | `judge.rs`, `bare` | Raises the log end's mark and writes no record, so nothing commits |
| `srchi-marks.14` | `streams.rs`, `marks_of` | Reads the log end, tail included (`marks-tail`, K14) |

### 4.2 Ids leaned on, by owner

DESIGN, built: `stream-numbers.4` to `.9`, `judged-writes.1`, `.4`, `.6`, `writer-judging.2`, `record-key.1`, `positions.1`. Stage M moves none of their sites; it calls `.4`'s mark and `.6`'s and `.7`'s checks from a new path, so gate 11 runs. DESIGN, stage D: `stream-numbers.15`, `.16`. The client page: `stream-numbers.1`, `.2`, `.3`, `.14`, `client-sessions.5`, `.7`'s writer half, `route-smart.2`, `error-shape.1`. The server page: `links.1`, `hold.1`'s server half, `system-resources.1`.

---

## 5. Tests

### 5.1 Configurations

The server page's `base`, `leader`, `part` and `twice` run the deriver. Its `fn` is deterministic. A whole-row set of `orders` row `k` gives a marked whole-row set of `o:{k}`, then a marked field write `seen = seq` there: two writes of one record to one slot (`w` = 0, 1). A remove gives a remove of `o:{k}`. A field write gives the same field write to `o:{k}` and, if `user` is set, a field write `last = k` to `u:{user}`, which clients create and remove at random, so it is refused `absent-row` at times. Keys `x:...` give nothing, so bare marks run; each seed writes some last. One record in 8 makes `fn` await a world timer before it writes *(a guess: a dial)*, E-61's `d-async` shape.

This page adds:

| Config | Added to `base` |
|---|---|
| `crash` | The deriver's server dies and comes back; its app code calls `derive()` again; its copies catch up |
| `two` | `derive()` on two servers under one name (E-61's `d-twice`) |
| `cut` | `two`, with a 16 KB ring *(a guess: a dial)* and one deriver paused past it: the jump and the stop on `expired` |
| script `tail-restart` | The deriver on a `totals` leader; an output in the uncommitted tail; the life ends; the next reads marks; the leader dies and loses the tail. K14's shape, which E-61's seeded runs never caught |
| script `many` | One record makes 257 writes to one slot |

### 5.2 Monitors

In `world/`, over the committed logs (F-02 holds them equal on every copy) and the world's trace of `fn` runs and answers. They replace the server page's one `deriver` row.

| Monitor | When | It checks |
|---|---|---|
| D-once | the seed's end | For each record `x` (slot `s`, sequence `q`) `fn` ran in any life, and each output (slot `o`, number `q × 256 + w`): the target's log holds exactly one record at `o` on `sid(name, s)` with that number: a change, a refusal on the row, or a remove of nothing (`judged-writes.4`). So never twice, never refused then applied (E-61's STAND), never missing; and no number `fn` did not make. After an `expired` stop, only below the last restart point |
| D-lost | each commit of a `totals` or `#groups` group | The committed restart point (2.4, from committed state) never passes a record with an output not yet committed (E-61's LOST) |
| D-fold | the seed's end, after the heal and D-done | The `o:` rows equal the plain fold of `fn`'s `o:` outputs over the committed source log, in slot order: same keys, byte-equal values. `u:` rows are D-once's, since their refusals depend on timing |
| D-answer | each answer to the issuer | `applied` only for a number with a committed change record; a kept answer equal to its record (E-61's ANSWER) |
| D-bare | each bare-mark record | Number `q × 256 + 255`, and the trace shows `fn` ran `q` before it was sent |
| D-done | the seed's end, after a calm phase | Each slot's restart point at or past its last change record, or an `expired` stop with the floor above the committed marks (E-61's DONE) |
| D-stop | each `expired` stop | Some slot's committed restart point is below its floor (E-61's NOSTOP) |

### 5.3 Exactly once, through a leader's death, over 1,000 seeds

BUILD 3.4 names a check over 1,000 seeds in each of `leader`, `part` and `twice`. This page adds 1,000 seeds in each of `crash`, `two` and `cut`. Every seed must end green on D-once, D-lost, D-fold, D-answer, D-bare, D-done and D-stop. It must also be green on the server page's F-02, F-04, TEST-13 and `total`.

**A leader's death counts only if it happened.** For each configuration, the run counts the seeds in which each of these happened, and every count must be above 0:
- a `totals` leader was killed with a marked write in its uncommitted tail;
- a copy was skipped at its mark;
- a refusal on the row raised a mark;
- a life started again from the marks;
- a record ran again after some of its writes had been taken.

A count of 0 means the configuration is retuned. DESIGN's "counts only if reached" does the same *(checked: crates/kernel/DESIGN.md 4.1)*.

### 5.4 Event tables

**The kernel's** (`kernel_events.rs`'s form: one group through the door, no Raft):
- **M1**: a marked write above the mark gives a change record with bit 6 and a bit-63 stream; the applied mark rises at the apply; `applied` after the commit.
- **M2**: a copy at or below the mark gets the kept answer or `skipped`, and no record.
- **M3**: `absent-row` or `conflict` on a first send gives a refusal record (kind 1) and raises the mark; a later copy gets the kept refusal.
- **M4**: a bare mark gives a kind-2 record with its slot and no key; `gap` if its number before is above the mark; `skipped` on a repeat; its apply notes the slot sequence, with no notice.
- **M5**: `LEFT_OUT` leaves no mark; a count above 1 is left out; bit 6 without bit 63, or the reverse, is refused at the read.
- **M6**: `marks_of` shows applied marks only, and 0 for a stream never seen.
- **M7**: a leader change with a marked write in the dropped tail; the new leader's marks come from the applied layer, and the write is taken again.

**TypeScript's** (`server/derive/test/`, hand-made items, a stub `Line`):
- **R-issue**: numbers; the 257th write; the pair form past 2^45; ids differ by name and source slot and carry bit 63 (E-61's `key-slot`, `key-name`); a write waits for its join, the next record for the join's answer.
- **R-marks**: the lowest over joined slots and home (K08's highest and K13's "only slots with a mark" fail it); marks before the joined set; the barrier waits for the home version; `cursorOf` at `w` = 0, 254, 255.
- **R-bare**: sent when caught up and every 64 records; only to idle joined slots; only for records `fn` ran; numbered `(q, 255)`.
- **R-loop**: `fn` awaited, writes not; a refusal nobody awaits prints one line, once; `timeout` ends the life and the next starts from the marks; `expired` reads again, then jumps or stops; the old issuer stops before the next life reads.

### 5.5 Plants, fixed now, and E-61's mistakes

A plant switches one id off (4.1). A catch counts only on a seed that is green with no plant (the server page's 5.4).

| Plant | Config or script | First catch | E-61 |
|---|---|---|---|
| `derive-loop.1` | `crash` | R-marks; D-once | K09 |
| `derive-loop.2` | `base` | R-loop; D-lost | `read.fnret` (327 to 485 of 1,000) |
| `derive-loop.3` | `base` | R-loop | none: `stop-refuse` holds |
| `derive-loop.4` | `base` | R-bare; D-done | `bare.send`, `no-bare` |
| `derive-loop.5` | `crash` | D-bare; D-lost | `bare.read`, K10 |
| `derive-loop.6` | `cut` | R-loop; D-stop if reached | `expire.stale` |
| `derive-loop.7` | `cut` | R-loop; D-stop if reached | `resync.jump` |
| `derive-loop.8` | `cut` | R-loop; D-once | `expire.stop`, `skip-ahead` |
| `derive-loop.9` | `part` | R-loop; D-once | K16 |
| `joined-slots.1` | `crash` | R-issue; D-lost if reached | `marks-joined`'s joins |
| `joined-slots.2` | `base` | R-marks; D-done | `no-bare` on a slot with no output |
| `srchi-marks.6` | `crash` | M3; D-once (STAND) | `refuse.mark` |
| `srchi-marks.9` | `base` | R-issue; D-once | `no-wnum`, `read.number`, K06, K17 |
| `srchi-marks.10` | `many` | R-issue; D-once | none |
| `srchi-marks.11` | `crash` | R-marks; D-lost | `marks-marked`, K13; K08 as a table row |
| `srchi-marks.12` | `base` | M4; D-done | `bmark.mark` |
| `srchi-marks.14` | `tail-restart` | M6; D-lost | `marks-tail`, K14 |

All 17 ids have a table catch. 11 also have a sure seeded catch and 2 a scripted one; 3 count only if reached (`derive-loop.6`, `.7`, `joined-slots.1`); `derive-loop.3` has its table alone *(counted)*.

**E-61's other slice-1 mistakes** fall to plants that exist, run in these configurations with D-once and D-answer added: `apply.above`, `skip.below`, `bmark.above`, `judge-com` to `stream-numbers.4` and `.7`; `apply.mark`, `mark-apart`, `mark-first` to `.5`; `refuse.above` to `.7`; `skip.say` and K05 to `.8`; `apply.inorder`, `refuse.inorder`, `bmark.inorder` to `.4`'s chain; K03 to `writer-judging.2`; K04 to the client page's `stream-numbers.3`. `nondet` is the app's rule; the world runs it once to show D-once and D-fold bite. **Not in slice 1**: K01, K02, `fence.carry`, `open.carry`, `fence.oseq` (moves, slice 3); `fenced-mark`, `fenced.*` (locks, slice 4); `unpaced` (`srchi-marks.13`, slice 4); K11, K12, K15, `cursor.*` (`run()`, slice 6).

### 5.6 E-61's owed model

The models lane runs it. E-61 gave each life its own session, and ended the loop on a gap. P5 runs one life after another, with the old life's copies in flight, and leaves out "an old life of the deriver that keeps sending beside the new one" and marks over joined slots *(checked: probes/p5/README.md:282)*. Slice 1 shares one stream per (name, source slot) between every life and process, and sends a gap again in order. On E-61's slice-1 bounds (not `d-move`, `d-share*`, `*-lock`), and seeded on `w-derive` and `w-derive-cut`, it must show ONCE, LOST, HANDLED, ANSWER, STAND, NOSTOP and DONE with: (1) P5's stream numbers (number before, kept answers, floor, a gap sent again); (2) two processes under one name on one stream, with a lost tail (`d-twice-tail`'s shape); (3) 2.3's joined slots, the home row, the barrier, marks before the joined set, joins answered before the next record, and the reverse order as a variant that must break; (4) bare marks at `(q, 255)` and 2.4's cursor; (5) a row refusal logged on its first send.

**If it fails**, `issue.ts` or `marks.ts` change, not the kernel *(reasoned)*. On (2): slice 1 refuses two processes under one name, by a lock row in `#groups` taken before the first record; `two` and `cut` run one deriver at a time. That moves part of `derive-loop.10` forward: an owner point then. On (3): the joined set is read at the leader of `#groups`, with no barrier. On (1): a gap ends the life, as in E-61. Until it passes, R5's green is provisional.

### 5.7 Pins

**Counted:** a marked change record the same size as a plain one (E2); a bare mark at most 24 bytes below sequence 2^21 *(reasoned: section 3)*; one `#groups` commit per (name, s, o) ever, plus one home write a life; at most one bare mark per (s, o) per 64 records while behind; no `fn` run, join or bare mark between lives.

**Timed:** none in 1a. LAYERS' cost of the record form (one run of `fn` and a share of a commit per record) is for 1b to measure.

### 5.8 Gates

DESIGN 5.4's twelve for stage M: gate 10 on `srchi-marks.6`, `.12`, `.14`; gate 11 (P5's two models and `call-stream`'s runs), since the stream-numbers path gets a new caller. The server page's 13 to 17 for `server/derive/`: markers, type check, the world's seeds, `RULE_OFF` plants.

---

## 6. Order of work

Sizes are lines with tests *(a guess)*.

| Step | What | Turns green | Size | Waits on |
|---|---|---|---|---|
| S0.1 | SHAPES E1 to E9 (the lead) | `ledger-gate` | text | nothing |
| S0.2 | The other pages' edits (7.4); DESIGN's stage-M row points here; STATUS lines | nothing yet | text | nothing |
| M1 | `wire`: bit 6 with the stream; fields 8 to 10 and ask field 17 removed; a bare mark's slot; the mismatch fault; goldens | `wire`'s goldens and fuzz | 200 | S0.1; B11, which shares the goldens and fuzz loop; kept in step with the client page's W1 |
| M2 | `judge.rs`, `batch.rs`, `tail.rs`: marked asks taken, `srchi-marks.6`, a bare mark's take | M1 to M5; gate 10 on `.6` and `.12`; gate 11 | 300 | M1 |
| M3 | `apply.rs`, `streams.rs`, `view.rs`: a bare mark's apply, `marks_of`, PK7's scan; call 6's form at the WASM seam | M6, M7; gate 10 on `.14`; PK7's scan | 150 | M2 |
| R1 | `issue.ts`: numbers, ids, the cap, joins, bare marks, on a stub `Line` | R-issue, R-bare; `rule-scan` sees its markers | 450 | the client page's C4 (the stream code); the server page's S1 (the marker) |
| R2 | `marks.ts`: marks, the barrier, the joined set, cursors | R-marks | 250 | R1; M3's form, stubbed until M3 lands |
| R3 | `reader.ts`, `derive.ts`: the loop, the `SUB`s, `expired`, a life's end, `Runner` | R-loop | 400 | R2; the server page's S5 (the turn) |
| R4 | The deriver in the world: the scenario, `crash`, `two`, `cut`, the scripts, the D-monitors, the reach counts | 200 seeds per configuration, green on the D-monitors | 450 | R3; M3; the server page's S4 to S6, its own asks and kind 9 (7.2 item 3), and call 3 (7.2 item 4); the client page's F1 |
| R5 | 1,000 seeds per configuration, all 17 plants, the reach counts | 5.3 all green; 17 of 17 caught; every count above 0 | runs | R4; the server page's S8; final once 5.6 passes |

In all about 2,200 lines *(a guess: 650 Rust with tables, 1,550 TypeScript with tests)*. S0.1 and S0.2 start now. Stage M needs B11 first and no stage-D code; stage D only keeps bit 63 clear (E1). R1 to R3 run on stubs once the client page's C4 exists. R4 is the first step on the full-stack world. **Nothing waits on stage D** if own asks and kind 9 leave the server page's S7; else R4 waits on D1 and D2. Only R5's sign-off waits on a model.

---

## 7. Risks, open points and owner points

### 7.1 Risks

1. **One stream, many lives.** No model has two processes sending on one deriver stream: E-61 gave each life a session, P5 runs one life at a time. `two` and `cut` rest on reasoning until 5.6.
2. **The barrier is new reasoning.** The joined set can lag where marks cannot; LAYERS 3.4 covers only marks. 2.4's order is argued, not modelled.
3. **Seeds miss rare cases.** In E-61's 4,000 seeded runs, dropping `marks-tail`, `expire.stale` or `cursor.ahead` never broke anything *(checked: E-61 section 5)*. 5.1's scripts and 5.3's counts make that visible.
4. **The ring as the floor** (owner point 1): a deriver down longer than the ring holds stops, though the journal holds the records.
5. **More gaps on a shared stream.** Two chains on one stream meet `gap` more; they progress by sending again, which the counts and `finish` watch *(reasoned)*.
6. **Streams kept forever**, one per (output slot, name, source slot). Small with the world's 2 slots; at 4,096 by 4,096 it waits on dropping a reader (slice 6).
7. **The `bigint` path** past 2^45 is reached only by R-issue.

### 7.2 Open points

1. **`client-sessions.7` against `srchi-marks.6`** (the lead). This page reads `.7` as allowing a logged first-send refusal (2.6). If the ledger means "always left out", the two disagree for marked writes, and a rule's text must change: the lead's call.
2. **Kinds 1 and 2 in the source.** `fn` runs on change records only. Slice 4's `changes()` decides what a reader is given; if outcome records, `fn` runs for them then, and nothing else here changes.
3. **Own asks and kind 9 before stage D** (the server page). They are plain writes, but S7 holds them with the method, behind D1 and D2. A split, S7a, frees R4.
4. **Call 3 in 1a** (the server page). Its 2.6 says no; this page needs a local `SUB` in mode 2. The other way, the server page's own open point "a client-role resource in a server process", reads `orders` over a socket of its own, at the cost of a link and a `DELTA` path. This page picks the line.
5. **A fresh read before a stop.** The second read could wait until the local copies apply their known commit index. Lag only lowers marks, so a stop without it is safe, if perhaps needless; D-stop counts them. No wait in slice 1.
6. **`#groups` at depth 2** (the lead, the server page). `record-key.1` reads keys by the resource's depth; later slices' `#groups` rows take other partitions.

### 7.3 Owner points

1. **The floor in slice 1.** (a) The local ring's floor (this page's pick): a deriver down too long stops, and `totals` is rebuilt by hand. (b) Read the journal from a place in slice 1 (selector 4): slice 4's log reader comes forward, about its full size *(a guess)*, though no rule moves.
2. **How the app learns of an `expired` stop.** (a) One printed line, and `stop()` settles: no new name (this page's pick). (b) A promise on `Runner`, such as `ended`: a new public name, a card and an API edit.
3. **The mark's bytes** (SHAPES question 30; the draft is text). (a) The stream id set once (E1, E2; this page's pick): 0 bytes a record, the name kept in `#groups`, two names under one target clashing at odds of about 2^-51 a pair; a clash check needs an "if absent" guard, slice 4's. (b) The draft: the name as text in every marked record, 12 bytes a record for `totals`, plus a codec check that it agrees with the stream id, or one record has two legal forms.

### 7.4 What other pages and files need

SHAPES: E1 to E9. The ledger: no text changes; evidence for the 17 ids after R5; 7.2 item 1 confirmed. DESIGN: the stage-M row points here, with `.9` to `.11` in TypeScript; 2.5's "until stage M" ends at M2; stage D and the lease step keep to E1 and pick 20; PK7's scan lists `marks_of`. The server page and the client page: the needs in 1.2's third column, and 7.2 items 3 and 4. STATUS: S0.1 to R5 under Next; owner points 1 to 3. CLAUDE.md: `server/derive/` in the layout once R1 lands.

---

## Sources

All *(checked)*: the ledger's records for every id cited here; E-61 (design, rules, variants, seeded runs, K01 to K17, `share-cut-tail4`); P5 (`OneNumberDerived.tla`, README, `results/mutants.md`); LAYERS 3.2 to 3.6, 6.2, 8.8; API 3.11; BUILD 3.4; SHAPES 2, 5.2, 7.5, 7.6, 10.1, 10.3, 11.7, 11.8, 12; DESIGN 2.2, 2.5, 4.1, 5.4, 6; `crates/kernel/src/{judge,streams,apply,batch,tail,view}.rs`, `crates/wire/src/record.rs`, `crates/sim/src/{kernel_events,lead}.rs`; the server page and the client page, whole; V5-30, V5-44.

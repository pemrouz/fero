# The deriver and its marks in slice 1a: the design, before its code

## Before you read

**What it designs**, in slice 1a (BUILD 3.4): (1) **`derive()` in record form** (its L5 row), a loop on a server's main thread that reads `orders` record by record, runs `fn` once for each, and writes `totals` with marked writes, so each record changes the target exactly once, through a leader's death; (2) **marks** (its L2 row): how a leader judges and applies a marked write and a bare mark, how `marks(name)` reads them, and the joined-slot rows in `#groups`; (3) **the kernel's stage M**, as a plan that fits the kernel as built. Also the deriver's monitors over 1,000 full-stack seeds.

**Not here.** [**The server page**](../DESIGN.md): the world and its configurations, the line (call 3 among them), Node, own asks, the turn, the leader's half of sessions, the T4 tally. [**The client page**](../../client/DESIGN.md): the session and stream code, the codec, the lens, `flow`, F-02, F-04, TEST-13 and the total. [**DESIGN**](../../crates/kernel/DESIGN.md), the kernel's page: the kernel as built, stage D. [spec/RECORDER.md](../../spec/RECORDER.md): the tape, the viewer. 1.2 names each seam once. Outside slice 1: the view form; `{ rows: true }` (`derive-rows.1`), `changes()` (`changes.1`) and pacing (`srchi-marks.13`), slice 4; split sources (`derive-loop.10`) and a consumer's cursor (`srchi-marks.1`), slice 6; slot moves and locks (E-61's `fence.*`, `fenced`).

**Marks.** *(counted)*; *(checked: file)*; *(reasoned)*, argued, not run; *(a guess)*, as every size, dial and time is. Nothing here was run. Lines as of 2026-12-07. **BUILD**, **LAYERS**, **API** are `docs/v5-space/*.md` on the `design` branch; **E-61** is `docs/v5-space/experiments/E61-marks-from-code/README.md` there. **P5**: [probes/p5](../../probes/p5/README.md) and `OneNumberDerived.tla`. **SHAPES**, **NOTES**, **the ledger**: [spec/](../../spec/README.md). V5-n: [docs/DECISIONS.md](../../docs/DECISIONS.md).

**Words.** **Source** and **target**: `orders` and `totals`; a **record** `e` is one source record. **Reader name** `name`: the deriver's name, by default the target's; its **name part** `h` is the low 51 bits of FNV-1a 64 of its UTF-8. **Life**: one run of the loop. **Write number** `w`: a write's place, 0 to 255, among one record's writes to one output slot. **Mark**: since V5-30, the high mark of a deriver's stream at one output slot (`stream-numbers.4`). **Bare mark**: a mark with no change, for an output slot a record left idle. **Joined slot**: an output slot the reader has committed a row for in `#groups`; the **home slot** is joined before the first record. **Claim**: the row that gives one reader name a name part for good (2.3). **Restart point** and **floor**: per source slot, where a new life starts, and the earliest record it can still read.

---

## 0. The picks, one line each

| # | Point | Pick | Why |
|---|---|---|---|
| 1 | Where | A server's main thread, beside `data`, in the process that calls `derive()` | LAYERS 8.8; a server holds every group (NOTES 51) |
| 2 | Source read | A `SUB` per `orders` group over call 3, mode 2, from the local `flow` ring; kind 1 items | 1.2 |
| 3 | Floor in slice 1 | The log's: below the ring a reader is fed the group's log; `expired` only where the log was cut past it | Owner point 1, answered B (V5-49 item 4) |
| 4 | Writes | Own asks down call 1, through the client page's stream code as a caller-supplied stream | 1.2 |
| 5 | Stream id | Bit 63; bits 12 to 62 the name part; bits 0 to 11 the source slot | `stream-numbers.1`; SHAPES question 9 |
| 6 | Numbers | A write `seq × 256 + w`; a bare mark `seq × 256 + 255` | P5 `number.chain`; LAYERS 3.2 |
| 7 | A mark's bytes | The record's stream and number, with bit 6; fields 8 to 10 go | Question 30, closed by E9 with 2.3's claim |
| 8 | A bare mark's slot | Field 11 of a kind-2 record, a `u16` | SHAPES 5.2's open slot |
| 9 | Joined-slot rows | `#groups`, depth 2, partition `{target}/{h}`: one slot, one leader | `joined-slots.1`; LAYERS 6.2 |
| 10 | Home slot | The target slot of `{name}`; one home row per name, in the name part's partition; its answer is the barrier | `joined-slots.2` |
| 11 | `marks(name)` | Marks, then the joined set after the barrier; the lowest; applied layer only; the record the lowest names runs again (amended at R2's review) | `srchi-marks.11`, `.14`; K09 |
| 12 | Joins | Answered before the record's writes go and the next record | 2.3 |
| 13 | Bare marks | When caught up, else every 64 records *(a guess: a dial)*; only to joined slots with no write waiting | `derive-loop.4`, `.5` |
| 14 | Row refusal | Logged on every copy, so it raises the mark | `srchi-marks.6`; owner point 2, answered A (V5-49 item 5) |
| 15 | A life's end | `timeout`, `destroyed`, an internal code, any source end but `expired`; next life after 100 ms *(a guess)* | `derive-loop.9` |
| 16 | `expired` | Read the marks again; jump, or stop with one printed line and `stop()` settled: no new name | `derive-loop.6` to `.8` |
| 17 | The 256 cap | Refused `too-many-outputs` (24) when issued, never sent | `srchi-marks.10` |
| 18 | Left out | `from: 'latest'`, `{ rows: true }`, several sources, the view form: `bad-arg`, a hint naming the slice | the client page 2.11's form |
| 19 | `#sessions` | No lease, no lapse; the lease check skips bit-63 streams | 2.8 |
| 20 | Between lives | The old issuer drops its waiting writes before the next life reads | 2.1 |
| 21 | A marked write | `{ from: e }` inside `fn` (API 3.11) goes to this life's issuer; the lens has no `from` of its own | 2.1 step 7 |
| 22 | The claim | `claim:{h}`, written once under a version guard of 0: the first name keeps it | A guard of 0 passes only for a row never written *(checked: judge.rs:200 to 208)* |

---

## 1. Where it sits

### 1.1 Files

```
server/derive/  derive.ts (the loop, 2.1, 2.7)  reader.ts (the SUBs)  marks.ts (2.3, 2.4)  issue.ts (2.2, 2.5)  test/
world/          the deriver's scenario and monitors D-* (5.1 to 5.3)
crates/wire     record.rs, ask.rs (M1);  crates/kernel: judge, batch, tail, apply, streams, view (M2, M3)
```

**Walls** *(reasoned)*. `server/derive/` imports the client's stream code, codec and marker, and the server's `Line`; only the `derive` export imports it. The kernel never sees a reader name, only a stream id with bit 63 set, and compares numbers; so stage M adds forms to the judge, not ideas (2.9).

### 1.2 Seams, and who owns each

| Seam | Owner | Needed for |
|---|---|---|
| Own asks down call 1; answers as kind 9 | the server page: its S5a, ahead of its method step (S7) | plain writes before stage D |
| Call 3: a local `SUB` in mode 2; kind 1 items; the subscription's end | the server page (its E9, S3f); spec/RECORDER.md (its tape kind); the client page (`flow`'s log mode, F1) | 2.1 step 5, 2.7 |
| Call 6's marks form; one partition's rows of `#groups` | the server page's E6; DESIGN (`view`) | 2.3, 2.4; M3 |
| A caller-supplied stream | the client page (2.4, C4) | the deriver's id and numbers; no lease |
| The codec: depth-2 keys, kind 2, bit 6 | the client page (C2, C2m, C3); `wire` (W1; M1 here) | section 3 |
| `{ from: e }` sent to the issuer | the client page's lens (C4) | 2.1 step 7 |
| Routing a bare mark by its slot | the server page (Node's routing) | E3, E5 |
| The one-line fault print | the server page (the fault boundary) | `derive-loop.3`; the `expired` stop |
| Bit 63 left clear | the client page (session ids); the server page (a life's own id, the `#sessions` leader's stream, run streams at `run.ts`); DESIGN stage D (the kernel's side, the slot leader's stream) | E1 |
| The lease check skips bit-63 streams | the server page (the leader's half of sessions) and its kernel step | 2.8 |
| Configurations, gates 13 to 17, the T4 tally | the server page (its table holds 5.1's rows, `cut-one` among them; its tally counts 4.1's 17) | 5.1, 5.7 |
| The viewer's hop 9 | spec/RECORDER.md: the take whose kind 1 item holds the position | 2.1 step 5 |

---

## 2. How it works

### 2.1 One life of the loop

`derive(orders, totals, fn, { name })` checks its options (pick 18), starts a life and returns `Runner { lag, stop() }` (API 3.11). A life:

1. **Marks.** Reads the reader's marks from the local copies of `totals`' groups (2.4).
2. **Home, the barrier.** Writes its home row, awaits it, and waits until the local `#groups` copy has applied that version (2.3).
3. **Joined set and the claim.** Reads its `#groups` partition locally: `J`, a set of (source slot, output slot), and the claim (2.3).
4. **Cursors.** Per source slot `s`, the lowest mark over `J(s)` and home, made a cursor `c(s)` (2.4): the restart point (`derive-loop.1`).
5. **Read.** One `SUB` per `orders` group over call 3: mode 2, selector 1, cursor `c(s)` per slot, served from the local ring, or below its floor from the group's log (the client page 2.10; V5-49 item 4), with no socket or fold. **The deriver learns its records only from kind 1 items**, whole batches in offset order, never from notices; so the viewer's hop 9 is the take whose kind 1 item holds the position. The reader decodes them with the client's codec, drops a record at or below its slot's cursor, and queues the rest in one queue, which keeps each slot's order *(reasoned)*.
6. **fn.** For the next change record (kind 0), runs `fn(e, ...)` and **awaits it** (`derive-loop.2`). Kinds 1 and 2 only move the cursor (7.2 item 1).
7. **Writes.** A write `fn` makes on a `totals` lens with `{ from: e }` (API 3.11) goes to this life's `issue.ts`, not the session: `e` carries a hidden hook only `derive.ts` sets, which takes a write only while `fn(e)` runs; any other `from` is refused `bad-arg` (the client page 2.11), one used after `fn` settles too: a left-out case, which API 3.11 makes an app rule with a dev check later. `issue.ts` numbers it (2.2), holds it behind its join if the slot is new, and hands it to the stream code. Not awaited (`derive-loop.3`). A record counts as run once `fn` has settled and its joins are answered.
8. **Bare marks**, grouped, to idle joined slots (2.5).
9. **The end.** The life closes its `SUB`s and stops its issuer: each waiting write rejects with the life's error. Copies already sent may land; the take rule judges them like any *(reasoned)*. After a failure that is not a refusal (`derive-loop.9`) or a source end but `expired`, a new life starts at step 1 after the pause (pick 15); after `expired`, one starts only on a jump (2.7). `expired` with no jump, a name part claimed by another name (2.3) and `stop()` stop for good.

**A death.** A `totals` leader's: waiting writes go again, judged by marks rebuilt from the applied layer (M7). An `orders` leader's: the reader waits for the new leader. The deriver's server's: its app code calls `derive()` again, and the new life starts from the marks (`crash`). `fn` runs in the fault boundary, so a throw ends the life too; running a record again is safe, as `fn` must be deterministic (E-61 `nondet`).

### 2.2 Numbers and streams

- **The stream id** is `sid(name, s) = 2^63 | (h << 12) | s`, the same in every life and process, so its high mark at an output slot is the reader's mark there (`stream-numbers.1`, `.4`). Two names under one target share ids at odds of about 2^-51 a pair; 2.3's claim stops the second.
- **A number** (`srchi-marks.9`) is `seq × 256 + w`: `seq` the record's slot sequence (SHAPES 5.2 field 4), `w` its writes to that output slot from 0. Writes reach the stream code in the order `fn` made them, so they are sent and taken in that order (`stream-numbers.4`'s chain). Numbers rise but skip, which the caller-supplied stream allows (the client page 2.4; E6).
- **The cap** (`srchi-marks.10`). A 257th write of one record to one slot is refused `too-many-outputs` when issued: never sent, no mark. Past `seq` 2^45 a number passes 2^53, so `issue.ts` holds it as `bigint` (LAYERS 3.2's pair form); the kernel compares `u64`s *(checked: streams.rs:505)*.
- **A new life** names 0 as the number before its first write to each slot (`stream-numbers.3`) and starts from the marks; a write run again at or below its slot's mark gets the kept answer, or `skipped` after, never `applied` (`stream-numbers.8`; P5's `number.start`; E-61's `skip.say`). Other answers follow the client page's 2.4.

### 2.3 Joined slots, the home slot and the claim

**Rows.** `#groups` at depth 2 (`record-key.1`), partition `{target}/{h}` (`h` in hex): row `home:{name}`, value `{ slot: o_h }`; rows `j:{s}:{o}`, value `{ s, o }`; row `claim:{h}`, value `{ name }`. One partition means one slot, group and leader for all of a reader's rows, so their slot sequence is their commit order *(reasoned)*. It is keyed by `h`, not the name, so two names that would share streams share it. A life writes these rows as plain writes on its own session (bit 63 clear; the server page's own asks), never on a reader stream.

**Home** (`joined-slots.2`). `o_h` is the target slot of the text `{name}` (SHAPES 2). Every life writes its home row whole before its first record; the answer names its version (`writer-judging.10`): the barrier.

**The claim** (E9). Two names with one name part would share streams, so one name holds each name part, for good. After the barrier a life reads `claim:{h}` from its local copy, which holds every row committed before its home row. Its own name: it goes on. Another name: it stops before its first record, writing nothing more and removing nothing, refused `config` with a hint naming both names. None: it writes the claim with a version guard of 0, which passes only for a row never written *(checked: judge.rs:200 to 208, counted as `never_written`)*; on any answer but `done` (`conflict`: another life won the race), it passes the barrier again and reads the claim again. No life removes a claim in slice 1, so the first stands; a claim left by a crash names its own name, so it never stops a later life of that name. Two processes under one name (`two`) both find their own name.

**A join** (`joined-slots.1`). Before the first write from source slot `s` to output slot `o`, if `(s, o)` is not in `J`, `issue.ts` writes `j:{s}:{o}`, awaits it, adds the pair to `J`, and lets the write go. Once per (name, s, o): later lives find the row; two processes racing on it do no harm. Right after a new join, for the record `r` that needed it, a bare mark for `r − 1` goes to that slot, as `derive-loop.4` asks of a slot idle at `r − 1`, so the new slot does not hold the restart point back *(reasoned: no record before `r` in this life wrote to `o`, `fn` is deterministic, and records at or below the cursor are done on every joined slot)*.

**Why the barrier.** A copy that is behind gives lower marks, which is safe (LAYERS 3.4), but fewer joined slots, and the lowest over fewer can be too high: E-61's `marks-marked`, LOST on `d-short` in 13 steps. A local copy lags after its server restarts, so a life writes a row and waits to see it; then every join committed before it is visible *(reasoned; 5.5 checks it)*.

### 2.4 `marks(name)`

1. **Marks first.** Call 6's marks form (the server page's E6) takes `h` and gives `(output slot, stream, applied mark)` for each of the reader's streams, the stream's low 12 bits naming the source slot, in the local copies of `totals`' groups. Applied state only, so a leader's uncommitted tail never counts (`srchi-marks.14`; E-61 K14), as it stands at the call, which may be past the main thread's last take: a mark only rises, so a later one is as safe (SHAPES 10.1 call 6).
2. **Then the barrier and the joined set** (2.3).
3. **The lowest** (`srchi-marks.11`). For each source slot `s`, `M(s)` is the lowest mark over `J(s)` and `o_h`; a slot with no stream reads 0.
4. **The cursor.** `r = M >> 8`. `M` 0: `c` is 0. Else `c = r − 1`, and record `r` runs again, whatever `w` is; its taken writes get kept answers or `skipped`, and a write it makes to a slot not in `J` joins it and is taken. E-61's K09 counted a record done on any mark, and broke DONE in 6 steps. Source sequences start at 1, so 0 is never a real mark *(reasoned)*. *Amended at R2's review:* the cursor first read `w` 255 as record `r` done, `c = r`. But a record's 256th write to one slot is numbered `r × 256 + 255` too (`srchi-marks.10` allows 256), and a write to a slot already joined goes while the same record's join to a new slot is out; if that write commits and the life ends before the join does, the new slot is not in `J`, the lowest reads the record done, and its write to the new slot is lost. Running record `r` again costs one record per source slot at each life's start, and needs no rule's text to change.

**Why marks come before the joined set** *(reasoned)*. A record's joins commit before any bare mark naming it, and before any write or bare mark naming a later record (a write naming the record itself may go while its join to a new slot is out, so a mark never reads a record done: step 4), so a mark seen in step 1 rests on joins committed before the barrier row, which are in `J`. The other order fails: between the two reads a second process under the name joins a new slot and bare-marks past a record; its write to that slot is lost; the restart point passes the record. E-61 never ran this, since its model reads both in one step.

### 2.5 Bare marks

- **Where.** Only to joined slots; home always is. A bare mark to `o` for source slot `s` names `q`, the last record of `s` that `fn` has run, as `q × 256 + 255` (`derive-loop.5`), and only if `o` has been idle since its last write.
- **When.** Per `(s, o)`: when the reader is caught up (its queue empty), else every 64 records; and right after a new join.
- **Order.** One more number on its stream, chained behind the life's earlier writes to that slot, taken only above the mark with its number before at or below it (`stream-numbers.4`). E-61 needs `bmark.inorder` or `bare.idle`; the chain is the first, and waiting until no write to the slot waits is the second.
- **Log and answer** (`srchi-marks.12`). A kind-2 record in a log entry of its own, judged by a write's take rule, answered done with no version. Node routes it by its slot (the server page's routing).

### 2.6 Answers, refusals and failures

| Answer to a marked write | The issuer | Rule |
|---|---|---|
| `applied`, or the kept answer to a copy sent again | settles the write's promise | `stream-numbers.8` |
| `skipped` | settles it as skipped (API 3.11's `Ack.skipped`) | `stream-numbers.8` |
| `conflict`, `absent-row`, and a shape check's `bad-shape` (`shape-rule.3`, since V5-50) (refused on the row; logged on every copy from M2, `srchi-marks.6`, so the client makes no hole of them) | rejects the promise; if no one has called `then` on it, prints one line, once. The loop goes on (6.1 pick 8, amended after V5-50) | `derive-loop.3`, `srchi-marks.6` |
| `gap`, `unknown`, `moved`, `retry`, `no-leader` | sends the write again | the client page 2.4 |
| `timeout`, `destroyed`, an internal code | ends the life with that error | `derive-loop.9` |

**A refusal on the row raises the mark.** The kernel logs it on every copy, the first included (2.9), so the stream's high mark commits with it (`stream-numbers.5`), and a later copy gets the kept refusal or `skipped`, never a second judgment (`stream-numbers.7`; E-61's `refuse.mark`, `refuse.above`). `client-sessions.7` says "a refusal is left out of the log only for an attempt's first send"; this page reads that as a limit on leaving a refusal out, not an order to (owner point 2). **What leaves no mark:** `LEFT_OUT` (judge.rs:71), which is about what slice 1 builds, not the row (M5); `fenced` and `forbidden`, which no marked write meets in slice 1 (no locks or rights yet). The caller-supplied stream makes a hole of these, and of no logged refusal (the client page 2.4); either is safe, since the next number before stays at or below the mark *(reasoned)*.

### 2.7 `expired`

The ring keeps each group's last batches under a byte cap, with each slot's floor (the client page 2.10). Since V5-49 item 4 a `SUB` whose cursor is below its slot's floor is not ended: Node feeds it the group's log from the log's first kept entry until it reaches the ring, and the reader sees one stream of batches in offset order (the server page 2.11). Only where the log itself was cut past the cursor does it end `END expired`, its field 4 the cut's positions (SHAPES 7.6), handed up as an item of kind 11 (the server page's E9). From here on the **floor** is the source's earliest kept record (`derive-loop.7`, `.8`), so the log's cut, not the ring's. The steps below are then as before. The life closes its other `SUB`s and stops its issuer (2.1 step 9); reads the marks again from applied state only (`derive-loop.6`, `srchi-marks.14`); and if every new cursor is at or past the log's cut (field 4's positions), starts a new life (`derive-loop.7`), else stops with `expired`, never skipping a record (`derive-loop.8`): one printed line, `stop()` settled, no new public name. After a restart Node feeds `flow` the replayed entries, then `Loaded`, and nothing is served before it (the server page 2.11; the client page 2.10), so the ring refills and `crash` does not turn into stops. `cut` and `cut-one` make the ring small and cut the log past a paused deriver, so these steps run: in `cut` the running twin's marks let the paused deriver jump (`derive-loop.7`); in `cut-one`, alone, it stops (`.8`). `behind` makes the ring small and leaves the log whole, so a deriver paused past the ring reads the log and goes on with no stop: D-fold finds every record's output once.

### 2.8 Marks beside stream numbers and `kag-c0`

Since V5-30 **a mark is the high mark of one reader's stream on one source slot, at one output slot**, so the leader's whole check is the take rule as built (`stream-numbers.4` to `.8`) and the mark commits with the output (E-61's `apply.mark`): P5's design *(checked: OneNumberDerived.tla, `number.chain`, `marks.lowest`)*. A deriver's stream differs from a session's three ways. **Its numbers mean something**, so two lives or processes give one output one number, and the first copy to land is taken. **It has no lease**: a lapse that made the leader forget the stream would drop the mark; P5's k06 breaks Once that way in 8 steps *(checked: probes/p5/results/mutants.md)*, so the lease check skips bit-63 streams (the server page's leader half of sessions). **Its floor** is its own lowest unanswered number (`stream-numbers.9`).

**`kag-c0`** (V5-44; `stream-numbers.16`) never fires on a reader's stream: a deriver makes no calls in slice 1, and a later slice's call from `fn` would run in a run stream (`stream-numbers.15`) *(reasoned)*.

### 2.9 Stage M in the kernel

Each change fits the door, judge, apply and reads as built; none adds an input or effect *(reasoned)*.

| File | Change | Rule |
|---|---|---|
| `judge.rs` | `left_out` (409) no longer refuses a marked write or an ask on a deriver's stream: M1 made it read bit 6 (`w.marked`) and leave out every ask on a bit-63 stream, so no record carries bit 6 before M2 *(checked: judge.rs:412, at M1)*; M2 drops the bit-63 test. A marked write with count 1 and a version guard, or none, goes on to the row checks | none (a slice switch) |
| `wire`'s `ask.rs` | `AskParts` carries `ask::Item`, a write or a bare mark, which M1 made, so a bare mark's ask reaches the judge | none |
| `judge.rs` | In `refuse` (310), `logged` becomes `rule!("srchi-marks.6", marked, off = false) \|\| rule!("client-sessions.7", ask.parts.copy != 0, off = true)` | `srchi-marks.6` |
| `judge.rs` | A new `bare` path for a kind-2 change: slot from the ask, not `record-key.1`'s key (154); `streams.find`, `mark`, the repeat and gap checks (159, 165) as for a write; `open.put(.., Put::Mark)`; kept answer done, no version | `srchi-marks.12` |
| `batch.rs` | `Put::Mark` (41): kind 2, bit 6, fields 4 to 7 and the slot | none |
| `tail.rs` | `Kind::Mark` (71): a tail row with no key and no place | none |
| `apply.rs` | `parts` (525) gives `None` for a bare mark today; its branch: slot from field 11, `seq.apply`, applied layer raised, kept answer noted, no notice | none (`positions.1` is `flow`'s) |
| `streams.rs` | `marks_of(h, f)`: a read-only walk giving `(slot, stream, mark)` for each bit-63 stream of that name part; PK7 counts it, `tests/rules.rs`'s scan lists it. Site: `rule!("srchi-marks.14", s.applied.mark, off = s.end.mark)` | `srchi-marks.14` |
| `view.rs` | `marks(h, f)`; call 6's form at the WASM seam | none |

`srchi-marks.9`, `.10` and `.11` have no kernel site: the kernel treats a number as opaque, and the lowest mark is TypeScript's. DESIGN 2.2's stage-M row puts `.9`, `.10` at the judge and `.11` among the reads *(checked: crates/kernel/DESIGN.md 2.2)*; S0.2 asks it to say TypeScript.

---

## 3. Bytes

SHAPES edits, for S0.1; none is made here.

| # | Where | Edit |
|---|---|---|
| E1 | 5.2 and 7.5, field 5 | A deriver reader's stream id is `sid(name, s)` (2.2); every other stream keeps bit 63 clear (sessions, a server life's own id, run streams, the leaders' own streams). This closes field 5's "by stage M's" |
| E2 | 5.2, fields 8 to 10 | They go. Bit 6 of field 2 means "fields 5 and 6 are a mark", set exactly when field 5's bit 63 is; a reader refuses a mismatch by name |
| E3 | 5.2, field 11 of a kind-2 record | The output slot, a `u16`; a reader refuses 4,096 or more. This replaces "how its record shows its slot is not drafted yet" |
| E4 | 5.2, "Marks in slice 1" | `wire` reads bit 6 with fields 5 and 6 from M1, the client's codec from its C2m, before any record carries it; the kernel writes bit 6 from M2 on |
| E5 | 7.5, fields 14 and 17 | Field 17 goes. A marked write sets bit 6 in its kind byte. A bare mark's kind byte holds record kind 2 and bit 6, then the slot as a `u16`, no key and no field 15: it has no guard |
| E6 | 7.5, field 6 | "From 1, rising" becomes "rising": a deriver's numbers skip |
| E7, E8 | 10.1 call 6; 10.3 kind 1 | Folded into the server page's E6 (the marks form, 2.4) and E9 (call 3's local `SUB`) |
| E9 | 12, questions 9 and 30 | Question 9 closes for a deriver by E1. Question 30 closes as "a number set once: the stream id", with 5.6's counted pin and 2.3's claim (one name per name part, held by a `claim:{h}` row written once under a guard of version 0; a life that finds another name there stops before its first record) |
| E10 | 7.5, field 10 | Owner point 2 is answered (A) (V5-49 item 5), and SHAPES holds it: its gloss "(a first send's refusal leaves no record, `client-sessions.7`)" adds "but a marked write's refusal on the row does (`srchi-marks.6`)" |

**What it saves** *(reasoned from the field widths)*: fields 8 to 10 cost 12 bytes a record near sequence 300; a marked record is now a plain one's size; a bare mark is about 19 bytes.

**E2 and E5 against the built `wire`.** They remove bytes `wire` reads today: record fields 8 to 10, with the refusal of a bare mark with no mark *(checked: crates/wire/src/record.rs:341 to 352)*, and ask field 17 *(checked: ask.rs:202)*. `Write` always holds a change *(checked: ask.rs:124)*, so M1 gives a bare-mark ask a form of its own, `ask::Item`, and makes `left_out` read bit 6 where it read `w.mark`, and leave out every ask on a bit-63 stream, so no record carries bit 6 before M2 (judge.rs:412, at M1). M1 makes the mark goldens again, beside the client page's W1 and before its C2m, which reads them (its C2 skips them): 19 files hold marks at M1, with a new form, `ask-mark` *(counted at M1's review)*.

---

## 4. Rules

### 4.1 Ids held, their plants and catches

The TypeScript marker is `rule('id', ...)` from `client/src/rule.ts` (the client page 4.1); Rust uses `rule!`. One switch per id; a plant switches one off. 17 ids are held *(counted)*. A catch counts only on a seed green with no plant.

| Id | Site | Off form | Plant runs in | First catch | E-61 |
|---|---|---|---|---|---|
| `derive-loop.1` | `marks.ts`, `cursorOf(M)` | a record done at any `w` | `crash` | R-marks; D-once | K09 |
| `derive-loop.2` | `derive.ts`: `const p = fn(e); await rule('derive-loop.2', () => p, undefined)` | `fn` not awaited | `base` | R-loop; D-lost | `read.fnret` (327 to 485 of 1,000) |
| `derive-loop.3` | `issue.ts`, a refusal's handler | prints nothing | `base` | R-loop | none: `stop-refuse` holds |
| `derive-loop.4` | `issue.ts`, the bare-mark pass | no bare marks | `base` | R-bare; D-done | `bare.send`, `no-bare` |
| `derive-loop.5` | `issue.ts`, a bare mark's number | names the newest record queued, before `fn` ran it | `crash` | R-bare; D-bare | `bare.read`, K10 |
| `derive-loop.6` | `derive.ts`, on `END expired` | stops at once, marks not read again | `cut` | R-loop; D-stop | `expire.stale` |
| `derive-loop.7` | `derive.ts`, after reading the marks again | stops, even at or past the floor | `cut` | R-loop; D-stop | `resync.jump` |
| `derive-loop.8` | `derive.ts`, below the floor | jumps to the floor | `cut-one` | R-loop; D-fold (no stop, and the skipped records' outputs are missing) | `expire.stop`, `skip-ahead` |
| `derive-loop.9` | `derive.ts`, at a life's end | the next life starts where this one last read (K16) | `part` | R-loop; D-once | K16 |
| `joined-slots.1` | `issue.ts`, a write to a new slot | the join sent, not awaited | `crash` | R-issue; D-lost | `marks-joined`'s joins |
| `joined-slots.2` | `marks.ts`, before the first record (6.2 pick 3) | no home row, no barrier | `base` | R-marks; D-done | `no-bare` on a slot with no output |
| `srchi-marks.6` | `judge.rs`, `refuse` (2.9) | logged as a plain refusal: never on a first send | `crash` | M3; D-once (STAND) | `refuse.mark` |
| `srchi-marks.9` | `issue.ts`, a number | `seq × 256`, no write number | `base` | R-issue; D-once | `no-wnum`, `read.number`, K06, K17 |
| `srchi-marks.10` | `issue.ts`, the cap | no cap: `w` runs into the next record's numbers | `many` | R-issue; D-once | none |
| `srchi-marks.11` | `marks.ts`, the lowest | lowest over slots that hold a mark only | `crash` | R-marks; D-lost | `marks-marked`, K13; K08 as a table row |
| `srchi-marks.12` | `judge.rs`, `bare` | the log end's mark raised, no record | `base` | M4; D-done | `bmark.mark` |
| `srchi-marks.14` | `streams.rs`, `marks_of` | reads the log end, tail included | `tail-restart` | M6; D-lost | `marks-tail`, K14 |

**The count** *(counted from the table)*. 17 ids with an off form, 17 with a table catch: 17 of 17 against the 15 that T4's 85 % asks (BUILD 2.5; *arithmetic: 0.85 × 17 = 14.45*). 10 also have a sure seeded catch and 2 a scripted one (`srchi-marks.10`, `.14`); 4 have one once 5.3's reach counts are above 0 (`derive-loop.6`, `.7` by a jump in `cut`, `.8` by a stop in `cut-one`, `joined-slots.1` by a life ended with a join out): 16 of 17, 94 % *(arithmetic)*. `derive-loop.3` has its table alone. The server page's tally counts these 17 once.

**E-61's other slice-1 mistakes** fall to existing plants, run here with D-once and D-answer: `apply.above`, `skip.below`, `bmark.above`, `judge-com` to `stream-numbers.4` and `.7`; `apply.mark`, `mark-apart`, `mark-first` to `.5`; `refuse.above` to `.7`; `skip.say` and K05 to `.8`; `apply.inorder`, `refuse.inorder`, `bmark.inorder` to `.4`'s chain; K03 to `writer-judging.2`; K04 to the client page's `stream-numbers.3`. `nondet` is the app's rule; the world runs it once to show D-once and D-fold bite. **Not in slice 1**: K01, K02, `fence.carry`, `open.carry`, `fence.oseq` (slice 3); `fenced-mark`, `fenced.*`, `unpaced` (slice 4); K11, K12, K15, `cursor.*` (slice 6).

### 4.2 Ids leaned on, by owner

DESIGN, built: the leader's halves of `stream-numbers.4` to `.9`, `judged-writes.1`, `.4`, `.6`, `writer-judging.2`, `record-key.1`; stage M moves none of their sites, but calls `stream-numbers.4`'s mark and `.6`'s and `.7`'s checks from a new path, so gate 11 runs. DESIGN, stage D: `stream-numbers.16`. The client page: `stream-numbers.1`, `.2`, `.3`, `.14`, the writer's halves of `.6`, `.9` and `client-sessions.7`, `route-smart.2`, `error-shape.1`, and `positions.1` (`flow`). The server page: `stream-numbers.15`, `client-sessions.5`, `links.1`, `hold.1`'s server half, `system-resources.1`.

---

## 5. Tests

### 5.1 Configurations

The server page's one table holds every configuration; the deriver runs in its `base`, `leader`, `part` and `twice`, and in this page's rows below. `fn` is deterministic. A whole-row set of `orders` row `k` gives a marked whole-row set of `o:{k}`, then a marked field write `seen = seq` there (`w` = 0, 1). A remove gives a remove of `o:{k}`. A field write gives the same field write to `o:{k}` and, if `user` is set, `last = k` to `u:{user}`, which clients create and remove at random, so it is refused `absent-row` at times. Keys `x:...` give nothing, so bare marks run; each seed writes some last. One record in 8 makes `fn` await a world timer first *(a guess: a dial)*, E-61's `d-async`.

| Row | Added to `base` |
|---|---|
| `crash` | The deriver's server dies and comes back; its app code calls `derive()` again |
| `two` | `derive()` on two servers under one name (E-61's `d-twice`) |
| `cut` | `two`, with a 16 KB ring *(a guess: a dial)* and one deriver paused past it, while the world cuts the log past it, below every copy's applied index |
| `cut-one` | One deriver, the 16 KB ring and the log cut past it while it is paused: it stops where `cut`'s would jump |
| `behind` | One deriver, the 16 KB ring, paused past the ring but not past the log: it catches up from the log, with no stop (V5-49 item 4) |
| script `tail-restart` | The deriver on a `totals` leader; an output in the uncommitted tail; the life ends; the next reads marks; the leader dies and loses the tail (K14, which E-61's seeded runs never caught) |
| script `many` | One record makes 257 writes to one slot |

### 5.2 Monitors

In `world/`, over the committed logs (F-02 holds them equal on every copy) and the world's trace of `fn` runs and answers.

| Monitor | When | It checks |
|---|---|---|
| D-once | the seed's end | For each record `x` (slot `s`, sequence `q`) `fn` ran in any life, and each output (slot `o`, number `q × 256 + w`): the target's log holds exactly one record at `o` on `sid(name, s)` with that number: a change, a refusal on the row, or a remove of nothing (`judged-writes.4`). So never twice, never refused then applied (STAND), never missing; and no number `fn` did not make. After an `expired` stop, only below the last restart point |
| D-lost | each commit of a `totals` or `#groups` group | The committed restart point never passes a record with an output not yet committed (LOST) |
| D-fold | the seed's end, after the heal and D-done, if no `expired` stop | The `o:` rows equal the plain fold of `fn`'s `o:` outputs over the committed source log, byte-equal. `u:` rows are D-once's |
| D-answer | each answer to the issuer | `applied` only for a number with a committed change record; a kept answer equal to its record (ANSWER) |
| D-bare | each bare-mark record | Number `q × 256 + 255`, and `fn` ran `q` before it was sent |
| D-done | the seed's end, after a calm phase | Each slot's restart point at or past its last change record, or an `expired` stop with the floor above the committed marks (DONE) |
| D-stop | each `expired` stop | Some slot's committed restart point is below its floor (NOSTOP) |

### 5.3 Exactly once, through a leader's death, over 1,000 seeds

BUILD 3.4 names 1,000 seeds in each of its three (a leader killed, a partition, a retry that lands twice); this page adds 1,000 in each of `crash`, `two`, `cut`, `cut-one` and `behind`. Every seed must end green on the D-monitors and on the client page's F-02, F-04, TEST-13 and `total`.

**A death counts only if it happened.** Per configuration, each of these must happen in some seed, or the configuration is retuned, as DESIGN 4.1's "counts only if reached": a `totals` leader killed with a marked write in its uncommitted tail; a copy skipped at its mark; a refusal on the row raising a mark; a life started again from the marks; a record run again after some of its writes were taken; a life ended with a join out (`crash`); a jump (`cut`); an `expired` stop (`cut-one`); a read from the log below the ring that reaches the ring with no stop (`behind`).

### 5.4 Event tables

**The kernel's** (`kernel_events.rs`'s form, one group, no Raft). **M1**: a marked write above the mark: a change record with bit 6 and a bit-63 stream; the mark rises at the apply. **M2**: a copy at or below the mark: the kept answer or `skipped`, no record. **M3**: a row refusal on a first send: a refusal record, the mark raised; a later copy gets it kept. **M4**: a bare mark: a kind-2 record with its slot, no key; `gap` above the mark; `skipped` on a repeat; no notice. **M5**: `LEFT_OUT` leaves no mark; a count above 1 is left out; bit 6 without bit 63, or the reverse, refused at the read. **M6**: `marks_of` shows applied marks only, 0 for a stream never seen. **M7**: a marked write in a dropped tail is taken again by the new leader, by marks from the applied layer.

**TypeScript's** (`server/derive/test/`, hand-made items, a stub `Line`). **R-issue**: numbers; the 257th write; the pair form past 2^45; ids by name part and slot (E-61's `key-slot`, `key-name`); a write waits for its join, the next record for its answer; a `from` outside a running `fn`, or after it settles. **R-marks**: the lowest over joined slots and home (K08 and K13 fail it); marks before the joined set; the barrier; the claim (none, its own, another's; a race lost to `conflict`; a claim left by a crash, then the two names' lives in either order), and a plant with no rule id that drops the claim's guard, so two names both go on, which R-marks must catch; `cursorOf` at `w` = 0, 254, 255. **R-bare**: when caught up and every 64 records; idle joined slots only; records `fn` ran only; `(q, 255)`. **R-loop**: `fn` awaited, writes not; an unawaited refusal prints one line, once; `timeout` ends the life, the next starts from the marks; `expired` reads again, then jumps or stops; the old issuer stops first.

### 5.5 The model E-61 owes

E-61 gave each life its own session; P5 leaves out "an old life of the deriver that keeps sending beside the new one" and marks over joined slots *(checked: probes/p5/README.md:282)*. On E-61's slice-1 bounds, seeded on `w-derive` and `w-derive-cut`, it must show ONCE, LOST, HANDLED, ANSWER, STAND, NOSTOP and DONE with: (1) P5's stream numbers; (2) two processes under one name on one stream, with a lost tail (`d-twice-tail`); (3) 2.3's joined slots, home row and barrier, marks before the joined set, joins answered before the next record, and the reverse order as a variant that must break; (4) bare marks at `(q, 255)` and 2.4's cursor; (5) a row refusal logged on its first send.

**If it fails**, `issue.ts` or `marks.ts` change, not the kernel *(reasoned)*. On (2): slice 1 refuses two processes under one name, by a lock row in `#groups`; `two` and `cut` run one deriver at a time; that moves part of `derive-loop.10` forward, an owner point then. On (3): the joined set is read at the leader of `#groups`, with no barrier. On (1): a gap ends the life, as in E-61. Until it passes, R5's green is provisional.

### 5.6 Pins

**What 4,096 slots cost** *(reasoned from 5.1's scenario, with `K` source keys)*. Each `o:{k}` is nearly always its own target slot for `K` up to a few thousand, so joins, and streams at the leaders, come to about one per source key, plus one per (source slot, user) pair, plus one at home per source slot read (4,096 at most); each join is one `#groups` commit its key's first record waits for. Caught up, a record bare-marks one or two idle slots (home, at times a `u:` slot). The bound, 4,096 × 4,096 streams a name, needs every source slot to write every target slot.

**Counted**, on every seed: a marked change record the size of a plain one (E2); a bare mark at most 25 bytes below sequence 2^21, 24 after its length field, since its number and floor are 5-byte `varint`s there *(reasoned: section 3; corrected at M1's review)*; one `#groups` commit per (name, s, o) ever, one home write a life, one claim a name part; caught up, at most `|J(s)|` bare marks a record; behind, at most one per (s, o) per 64 records; no `fn` run, join or bare mark between lives. Joins and streams are read per seed against `K`. **Timed:** none in 1a; the record form's cost is 1b's to measure.

### 5.7 Gates

DESIGN 5.4's twelve for stage M: gate 10 on `srchi-marks.6`, `.12`, `.14`; gate 11 (P5's two models, `call-stream`'s runs), as the stream-numbers path gets a new caller. The server page's 13 to 17 for `server/derive/`. And:

27. `node --test --experimental-strip-types server/derive/test` ends with no failure: R-issue, R-marks, R-bare, R-loop.
28. From R4 on, 200 seeds of each of 5.1's rows end green on the D-monitors, every 5.3 count above 0, a jump in `cut`, an `expired` stop in `cut-one` and a read from the log in `behind` among them.

---

## 6. Order of work

Sizes are lines with tests *(a guess)*.

| Step | What | Turns green | Size | Waits on |
|---|---|---|---|---|
| S0.1 | SHAPES E1 to E6, E9, E10 | `ledger-gate` | text | nothing |
| S0.2 | The other pages' edits (7.4); DESIGN's stage-M row points here, `srchi-marks.9` to `.11` in TypeScript; STATUS lines | nothing yet | text | nothing |
| M1 | `wire`: bit 6; fields 8 to 10 and ask field 17 removed; a bare mark's slot and ask form (`ask::Item`); the mismatch fault; the mark goldens again; `left_out` reads bit 6 and leaves out a bit-63 stream until M2 (judge.rs:412) | `wire`'s goldens and fuzz; DESIGN 5.4's gates | 200 | S0.1; beside the client page's W1, before its C2m |
| M2 | `judge.rs`, `batch.rs`, `tail.rs`, and `wire`'s `ask.rs`: marked asks, `srchi-marks.6`, a bare mark's take; M1's bit-63 test in `left_out` goes, and `AskParts` carries `ask::Item`, so a bare mark's ask reaches the judge | M1 to M5; gate 10 on `.6`, `.12`; gate 11 | 300 | M1 |
| M3 | `apply.rs`, `streams.rs`, `view.rs`: a bare mark's apply, `marks_of`, PK7's scan; call 6's form at the WASM seam | M6, M7; gate 10 on `.14` | 150 | M2 |
| R1 | `issue.ts`: numbers, ids, the cap, joins, bare marks, the `from` hook, on a stub `Line` | R-issue, R-bare | 450 | the client page's C1 (the marker), C4 (the caller-supplied stream) |
| R2 | `marks.ts`: marks, the barrier, the claim, cursors | R-marks | 250 | R1; M3's form, stubbed until M3 |
| R3 | `reader.ts`, `derive.ts`: the loop, the `SUB`s, `expired`, a life's end | R-loop; gate 27 | 400 | R2; the server page's S5 (the turn) |
| R4 | The deriver in the world: the scenario, 5.1's rows (`behind`, and the world's cut of the log for `cut` and `cut-one`), the D-monitors, the counts | gate 28 | 550 | R3; M3; the server page's S5a (own asks) and S3f (call 3, Node's `flow` feeds, the log feed); the client page's F1, F2 |
| R5 | 1,000 seeds per configuration, all 17 plants | 5.3 green; 17 of 17 caught | runs | R4; the server page's S8; final once 5.5 passes |

About 2,300 lines *(a guess: 650 Rust with tables, 1,650 TypeScript with tests)*. S0.1, S0.2 and M1 start now; M1 waits on no kernel step. R1 to R3 run on stubs once the client page's C4 exists. **Nothing here waits on stage D**: own asks have their own step, ahead of the server page's method step. Only R5 waits on models: 5.5's, and those behind the server page's S8.

### 6.1 R1's picks

Written before its code. Each is a builder's line (V5-40); where the pages leave a choice, the pick says which reading it takes.

1. *Scope.* `issue.ts`: the name part, stream ids, numbers and the cap, joins, the bare-mark pass, the `from` hook and 2.6's answers. Not the home row, the claim or the marks (R2), nor the loop, its `SUB`s or a life's start (R3): R1 takes the joined set `J`, the home slot and what ends a life from its caller.
2. *The seam.* `issue.ts` issues through the client's step object, as the server page's pick 14 has own asks use the client's session and stream code: a marked write and a bare mark on a caller-supplied stream with its number, a join as a plain write on the object's session. The server page's S5a puts that object's asks down call 1. Until it does, R1's tests run the object against the client's scripted server, which plays the line and the servers; R2's call 6 and R3's call 3 take a stub `Line`.
3. *The name part* `h`: FNV-1a 64 over the name's UTF-8, its low 51 bits. The partition of a reader's rows is the text `{target}/{h}`, `h` in lowercase hex with no leading zeros.
4. *Streams.* One stream per source slot, made at its first use as `sid(name, s)`, kept across the deriver's lives; each life starts each kept stream again under the same id, so its first ask to each slot names 0 before it (`stream-numbers.3`; the client page's 2.15).
5. *Numbers and the cap.* A write's number is `seq × 256 + w`, a `bigint`, `w` counted per record and output slot from 0. A write at `w` = 256 is refused `too-many-outputs` (24) where issued, as a refusal the lens hands `fn` (a rejected handle, or a throw from an assignment): no number, nothing sent.
6. *Joins.* A write from `s` to `o`, with `(s, o)` not in `J` and no join out for it, sends `j:{s}:{o}`, value `{ s, o }`, to `#groups` as a plain write. That write, and each later write of the life from `s` to `o`, waits behind it, in order. At its `done`, `(s, o)` joins `J`; a bare mark for `r − 1` goes if `r > 1`, since sequences start at 1 and `0 × 256 + 255` names no record; then the waiting writes go, in order. Any other end of a join ends the life with its error, since the life cannot keep `joined-slots.1`. `settled()` resolves once every join of the running record is answered, which the loop awaits before the next record.
7. *The hook.* `begin(s, q)` gives the hook `e` carries for record `q` of slot `s`; it takes writes until `end()`. A write through it after that, or to a resource other than the target, is refused `bad-arg` where issued, with a hint. Each write takes its number when the hook takes it, so in the order `fn` made them.
8. *Answers* (2.6). The client's step object sends again on `gap`, `unknown`, `moved`, `retry` and `no-leader`, and ends a write's handle at its final answer; the handle `fn` gets follows it. A `done`, skipped or not, resolves. A refusal on the row, outcome `refused` and logged, rejects; if nobody has awaited it, it prints one line, once (`derive-loop.3`), and the loop goes on. A refusal on the row is `conflict` or `absent-row`, outcome `refused`, as 2.6's table says: the two the kernel logs for a marked write on every copy, the first included, from stage M's M2 on (2.9; until then the judge leaves every marked ask out), which the client never leaves out as a hole (the client page's 2.4). Any other end ends the life with that error (`derive-loop.9`): the record runs again from the marks, so no output is lost. That takes in the client's own refusals, `timeout` for a write never sent and `destroyed`, which carry outcome `refused` when no copy left, and whose numbers are holes; and every refusal that leaves no record, `bad-shape`, a not-now code, `wrong-cluster`, `fenced` and `forbidden`. A bare mark's failure ends the life too. *Amended at R1's review:* the first pick counted as on the row any refusal but those that leave no record, and read `timeout` and `destroyed` as outcome `unknown`. A write never sent gets `timeout` with outcome `refused` and a hole, so the life went on, the next number at the slot named 0 before it, and the slot's mark passed an output never written: LOST. *Amended after V5-50:* a shape check's `bad-shape` (`shape-rule.3`) is a refusal on the row too, logged on every copy (`srchi-marks.6`), and the client makes no hole of it (the client page 2.4); Node never answers a deriver's stream `bad-shape` for an ask the judge left out (the server page 2.5). So it now rejects and the loop goes on, as for `conflict`. Ending the life on it was safe, but the next life runs the record again, its write gets the kept refusal, and that life ends too: no progress past it (7.2 item 4).
9. *Bare marks* (2.5). `ran(s, q, caughtUp)` says `fn` has run record `q` of `s` and its joins are answered, and runs a pass for `s`. The pass sends `q × 256 + 255` on `sid(name, s)` to each `o` of `J(s)` and home where `q` wrote nothing to `o`, no write from `s` to `o` is unanswered or waiting, the last number given there is below it, and either the reader is caught up or 64 or more of `s`'s records have run since `o`'s last write or bare mark. `derive-loop.5`'s off form names the newest record queued, which the caller tells with `queued(s, q)`.
10. *A life's end.* `stop(e)`: each write waiting behind a join rejects with `e`, and so does each one a join released that is not yet sent when the life ends (amended at R1's review, which found such a write left with no end, so an `fn` awaiting it would never settle); nothing more is issued, and later answers end nothing more. Writes already issued are the client's: the next life's start on their stream ends them `unknown` (the client page's 2.12 pick 19).
11. *Tests.* `server/derive/test/issue.test.ts` holds R-issue and R-bare on the scripted server. `server/test/derive-bite.ts` runs them once per id of 4.1 that R1 holds, `derive-loop.3`, `.4`, `.5`, `joined-slots.1`, `srchi-marks.9` and `.10`, each switched off, and each must turn a test red. It sits in `server/test/`, not beside the tests, since it starts a process per run, and the clock lint reads every other folder of `server/`, `server/derive/test/` among them, and refuses that there (RECORDER 2.9).

*R1's review amendment.* `derive-loop.4`'s off form is "no bare marks" (4.1), and 2.3 ties the bare mark a join's done sends to it, so the join's bare mark sits under the same id: off, neither is sent. `srchi-marks.9`'s off form gives a record's second write to a slot the first's number; the client's stream refuses a number that does not rise (a `RangeError`), so as built the life ends at such a record, every time, and no number is sent twice. R-issue catches it; in the world it shows as a deriver that makes no progress past that record, not as a second output, which R4 notes when it plants it (4.1's row is unchanged).


### 6.2 R2's picks

Written before its code. Each is a builder's line (V5-40); where the pages leave a choice, the pick says which reading it takes.

1. *Scope.* `marks.ts` holds 2.1's steps 1 to 4 as one call, `restart()`: the marks, the home row and the barrier, the claim, the joined set, and a cursor per source slot. R3's loop calls it at each life's start and hands its joined set and home slot to the issuer (R1). It also gives `cursorOf` and the lowest alone, for their tests.
2. *The seam.* It reads through `Local`, four reads: call 6's marks form (5) on the target, form 1 for one row of `#groups`, form 3 for one partition of `#groups`, and a promise that resolves after the next take. Forms 3 and 5 have no bytes yet (SHAPES 10.1 draws them as they are built: form 5 with M3), so `Local` takes them as values, and R3 or R4 puts it over the line once both are drawn. Until then R-marks runs on a hand-made `Local` beside the client's scripted server. Its writes, the home row and the claim, go through the client's step object on its session, as R1's joins do.
3. *The barrier* (`joined-slots.2`). The life writes `home:{name}` whole, `{ slot: o_h }`, `o_h` the slot of the text `{name}`, awaits its `done`, then reads that row from the local copy after each take until the row's version is at or past the one the answer gave. Any other end of the home write ends the life with its error. The rule's site moves from `derive.ts` to here, since the barrier is this file's; its off form, no home row and no barrier, is as 4.1 gave it.
4. *The claim.* After the barrier it reads `claim:{h}`. Its own name: on. Another name: `restart()` rejects `config`, naming both names and the target, and writes nothing more. None: it writes `{ name }` with `if: { version }` of version 0; at `done`, on; at any other end, the barrier again, then the claim read again. A round ends only once a write and a take have come, so no bound is set; a life that cannot write ends at its home write.
5. *The joined set.* After the claim, from the partition's rows: each `j:{s}:{o}` row, `s` and `o` whole numbers below 4,096 in their shortest text, gives `(s, o)`; other rows are left alone; a `j:` row whose key does not read so is a fault, and `restart()` throws.
6. *The lowest* (`srchi-marks.11`). For each source slot with a stream in the marks or a pair in `J`, `M(s)` is the lowest mark over `J(s)` and the home slot, 0 at a slot with none. A slot with neither has no entry, and reads 0. A mark whose stream is not `sid(h, s)` for its own low 12 bits is a fault.
7. *The cursor* (`derive-loop.1`). `cursorOf(M)`: 0 for 0; `r` for `w` 255; else `r − 1`, 0 when `r` is 0, which no real mark gives. A `bigint`, since a mark past 2^61 names a sequence past 2^53.
8. *Tests.* `server/derive/test/marks.test.ts` holds R-marks. Its `#groups` is a hand-made store behind the scripted server: it applies each write, honours the version-0 guard, and keeps a local copy that lags until the test takes. The plant with no rule id, the claim's guard dropped, is run by hand at R2's reviews: the race test, two names starting together, must go red. `server/test/derive-bite.ts` adds `derive-loop.1`, `joined-slots.2` and `srchi-marks.11`.

*R2's review amendment.* Its two reviews change five picks, before the code. Pick 7: `cursorOf(M)` is `r − 1` for any `w`, as 2.4 step 4 now says, since the 256th write of a record to a slot shares a bare mark's number. Pick 3: a home write's `done` with no version, `skipped`, is written again, since the barrier needs a version; `joined-slots.2`'s off form is that the life has no home slot at all, `Restart.home` null: no home row, no barrier, and home neither counted in the lowest nor given bare marks by the issuer, as 4.1's catch (D-done) and the ledger's text need, where the first build dropped the row and the barrier only. Pick 4: a claim's `done` with no version, `skipped`, is no win: the life passes the barrier again and reads the claim again, as for any other end; and only a `FeroError` ends a round, any other throw ends the start. Pick 6: two marks for one stream at one output slot count as the lower. Pick 2: `Local.taken()` rejects once the life stops, so a start that waits on a barrier ends with the life; R3 gives it that path, and a deadline if it wants one. Form 3's rows must carry their keys, which `joinOf` reads: an ask of SHAPES 10.1's form 3, whose bytes are not drawn yet (the kernel's pass gives them).

*R2's recheck amendment.* The recheck found each fix holding, and four planted mistakes no test caught, each caught now: the claim's write throwing what is not a `FeroError` must end the start after one try; with no home slot, a mark at home's number must not count in the lowest; two home writes in a row answered `skipped` must each be written again; and home must be joined for a source slot before any write from it. It also named the cost of pick 7, now 7.2 item 6.

---

## 7. Risks, open points and owner points

### 7.1 Risks

1. **One stream, many lives.** No model has two processes sending on one deriver stream; `two` and `cut` rest on reasoning until 5.5.
2. **The barrier is new reasoning.** The joined set can lag where marks cannot; 2.4's order is argued, not modelled.
3. **Seeds miss rare cases.** In E-61's 4,000 seeded runs, dropping `marks-tail`, `expire.stale` or `cursor.ahead` broke nothing *(checked: E-61 section 5)*; 5.1's scripts and 5.3's counts make that visible.
4. **A long read from the log** (owner point 1, answered B): a deriver down long reads the log from its first kept entry, a few entries a step; in 1a the log is in memory, and 1b's journal needs an index from places to entries (the client page 2.10).
5. **More gaps on a shared stream**: two chains on one stream meet `gap` more and progress by sending again *(reasoned)*.
6. **Streams kept forever**: about one per source key in 5.1's scenario (5.6), up to 4,096 × 4,096 a name; dropping a reader is slice 6's.
7. **A name clash stops the later name** for good (2.3), at odds of about 2^-51 a pair of names under one target.
8. **The `bigint` path** past 2^45 is reached only by R-issue.

### 7.2 Open points (the builder's, a line each in STATUS)

1. **Kinds 1 and 2 in the source.** `fn` runs on change records only; slice 4's `changes()` decides what a reader is given; nothing else here changes.
2. **A fresh read before a stop.** Lag only lowers marks, so a stop without waiting for the local copies' commit index is safe, if perhaps needless; D-stop counts them.
3. **`#groups` at depth 2.** `record-key.1` reads keys by the resource's depth; later slices' `#groups` rows take other partitions.
4. **A refusal that comes back the same each life** (found at R1's recheck). Any final refusal but `conflict` and `absent-row` ends the life (2.6, "an internal code"), so one the server gives again on every run of a record, a rule's or a schema's refusal once those exist, ends every life at that record (a shape check's `bad-shape` was one, until V5-50 made it a refusal on the row and 6.1 pick 8 took it as one). That is safe, as no output is lost, but the deriver makes no progress past it; R3's loop names it, and slice 4's rules decide whether such a refusal is logged. A `j:` row of `#groups` that does not read, or a mark of a stream not the reader's, is a fault that does the same, at every start.
5. **A join with no bare mark after it** (found at R2's review). A life that ends between a join's `done` and its bare mark for `r − 1` leaves the new slot with no mark, so the lowest of its source slot reads 0 and the next life reads that slot again from its start; past a cut of the log it stops `expired`. Safe, and rare; the join row could carry its record, so a joined slot with no mark reads as the record before it. R4's 5.3 counts it.
6. **Record `r` always runs again, so a start needs it in the log** (found at R2's recheck). Since 2.4 step 4 makes every lowest mark a cursor of `r − 1`, a life's start reads record `r` again, so the log must still hold it. That was already so for a source slot whose last record wrote: a slot a record wrote gets no bare mark for it, so its mark stays below `(r, 255)`. It is now so too where the last record wrote nothing and each slot holds a bare mark `(r, 255)`: there a cut of the log through `r` stops `expired` (2.7) where it jumped before. Two holds were weighed and left. Holding a record's 256th write to a slot until `fn` settles would hang an `fn` that awaits that write. Holding it only until the joins then out are answered leaves a join that `fn` makes after it. A cap of 255 writes would end the cost, but changes `srchi-marks.10`'s text, so it is an owner point if R4 shows the stops: gate 28 needs a jump in `cut`.

### 7.3 Owner points

Both are answered (V5-49, 2026-12-07): item 1 B, the log read (2.7); item 2 A, a limit, and SHAPES 7.5 field 10's note takes E10. Each is kept as it was asked.

1. **The floor in slice 1.** (A) The local ring's floor (this page's pick): a deriver down too long stops, and `totals` is rebuilt by hand. (B) Read the log from a place (selector 4) in slice 1: slice 4's log reader comes forward, though no rule moves. The journal is 1b's, so in 1a (B) reads the world's in-memory Raft log, and 1b reads the journal: about 400 lines in 1a and 600 more in 1b *(a guess)*.
2. **`client-sessions.7`'s reading for marked writes.** `srchi-marks.6` needs a marked write's refusal logged on its first send too. (A) `client-sessions.7` limits leaving a refusal out ("left out of the log only for an attempt's first send") and does not order it: 2.9's `refuse` change holds both. (B) It means "always left out on a first send": then its text must name the exception for a marked write, a ledger text change and a card. One yes or no. Under (A), SHAPES 7.5 field 10's gloss takes E10.

### 7.4 What other pages and files need

SHAPES: E1 to E6, E9, E10. The ledger: no text changes (owner point 2 is answered A). DESIGN: the stage-M row points here, with `srchi-marks.9` to `.11` in TypeScript; 2.5's "until stage M" ends at M2; stage D keeps to E1; PK7's scan lists `marks_of`. The server page: `cut-one` and `behind` in its 5.1, the world's cut of the log, and the log feed in its S3f. The other pages: 1.2's rows each owns. STATUS: S0.1 to R5 under Next; owner points 1 and 2, answered by V5-49. CLAUDE.md: `server/derive/` once R1 lands.

---

## Sources

As cited inline, all *(checked)*: the ledger, E-61, P5, LAYERS, API, BUILD, SHAPES, DESIGN, the kernel's and `wire`'s sources, and the sibling pages as committed on 2026-12-07.

# fero v5: the shapes in bytes

**A draft. Nothing here is fixed yet.** Slice 1a builds parts of it, in the `wire` crate and the kernel, and a shape built stays a draft until slice 1's end (section 0).

This page lists every shape that two programs must agree on byte for byte: what sits on disk, what goes over a link, and what crosses the line between Rust and JavaScript. Rules live in [ledger.json](ledger.json), each with the slice that turns it on; the slices are in [slices.json](slices.json). The system on one screen is [SYSTEM.md](SYSTEM.md). The design record (DECISIONS, LAYERS, BUILD, API and the experiments E-01 to E-67) is linked from SYSTEM.md; this page names its sections in the margins.

## 0. How to read this page

**The three states of a shape** (BUILD 2.4, 3.6).

| State | Meaning | When |
|---|---|---|
| **draft** | Open. Any field may change with no card | Now. Every shape on this page |
| **fixed for the build** | A change to a shape no user reads is a line the builder logs; a change to one a user sees needs an owner's card (V5-40). Either way the format version rises, the golden byte file is made again, and no reader of the old form stays in the code | From the end of slice 1, but for the short list of open fields below. No open field is left at the end of slice 3 |
| **fixed for users** | Bytes change only by adding | From the first public release |

Each shape below says which slice first builds it. A shape that slice 1 does not build stays a draft until its own slice.

**The fields that stay open past slice 1.** BUILD 3.4 fixes this page for the build at the end of slice 1, but for a short list: the fields the slot move's carried set adds, and those of any mechanism in L1 to L3 known only by argument. Each closes by the end of slice 3. The list, with the two fields the agent platform review added (spec/NOTES item 40):

| Field | Where | Closes by |
|---|---|---|
| The slot move's entries and its carried set | Section 8; question 13 | The one-commit move's model, slice 3 |
| Where a slot's epoch rides | 3.1 and 7.6; question 8 | The slot move's model, slice 3 |
| A moved answer's row and version; a picture's handed-off slots | 7.5 and 7.6; questions 31 and 32 | Slice 3 |
| The lock token | 5.2 field 13, behind more-flags bit 2; 7.5 field 15, guard 5 | Slice 3 at the latest. The fences already have a model (E-24, `fence-tokens.1`), so only the bytes wait; `fence-tokens.2` turns on in slice 4 |
| The once name | 5.2 field 14, behind more-flags bit 3 | The once-names model on slice 3's model track (owed since V5-30); `caller-keys.10` turns on in slice 6 |
| Any other field of an L1 to L3 mechanism known only by argument | Where it sits | Its model, by the end of slice 3 |

**Two drafts that get hard to undo.** Slice 1's kernel takes two picks from this page before it writes its first byte: the slot's hash (section 2) and where a key's row ends (5.1 field 2, question 34). Both are drafts now. Like every shape slice 1 builds, they are fixed for the build at slice 1's end and for users at the first public release. These two are harder to undo than most: every record holds the key in this form, and every position, version and cursor is a place in a slot the hash picks; a cursor carries slot numbers (3.3). So they are named here, for the owner to see first (V5-40).

**The state of one field.** Each table has a last column with one letter.

| Letter | Meaning |
|---|---|
| **S** | Settled. The record names this field, its meaning and its encoding |
| **P** | Draft pick. The record names the field and its meaning. Its size or encoding is this page's pick, the simplest that fits |
| **N** | Draft pick, new here. The record does not name the field. This page adds it because the shape cannot be read without it |
| **O** | OPEN. The record does not settle it. The number points at a question in section 12 |

**How claims are marked.** *(checked)* means read in the record, with the place named. *(reasoned)* means argued here from the record. *(a guess)* means neither. No number on this page is measured here.

**One caution.** The record settles what most fields mean. It settles almost no sizes: it was written about rules, and the bytes were left for this page *(checked: BUILD 1.1, READY section 3)*. So most rows are P, and each P is a proposal for slice 1 to test. The thin path is the test of the shapes *(checked: BUILD 3.1)*.

**The count today** *(counted by a script over the field tables of sections 1 to 10; a row with two letters counts as its least settled one, and letters in brackets are left out; a row with no letter, such as a dropped one, is not counted; recounted 2026-12-22, after slice 2's and slice 4's edits met on one line)*: 327 rows. 30 are S, 149 are P, 125 are N, and 23 are O. So 304 rows have a value to build against, and 23 wait on a question of section 12. Beside G0's review count (326: 30 S, 150 P, 122 N, 24 O), slice 4's edits added one row, 10.2's field 7 (N), and moved two: 7.5's field 13 from P to N and its field 16 from O to N. The 4 rows more than at G0's count (322: 30 S, 149 P, 119 N, 24 O) came with its review: `HELLO`'s fold versions (7.3), `TRANSFER` and `LEAVE` (7.4) and the placement record (section 8). The 51 rows more than G0 found at the count after the shell's step HT's draft edits (271: 30 S, 127 P, 76 N, 38 O) all came with slice 2's draft edits: 34 in section 6 (6.1's new files and the local snapshot's name, which had no letter, and 6.7 and 6.9 to 6.12), 10 in 7.3, 1 each in 7.4 and 7.5, 3 in section 8 and 2 in section 9; 14 rows left O for P or N as their questions closed. Of the 4 rows more than at the count of 2026-12-16, 1 came with the node settings file (6.1, the shell's H7) and 3 with the step HT's three tape kinds (10.4). Of the 9 rows more than at the count of 2026-12-14, 3 came with the server's fresh point (10.1 call 9, 10.3 kind 12, 10.4's fresh point) and 6 with slice 1b's draft edits (five files of 6.1 and 10.3's kind 13).

## 1. The basic encodings

Every shape is built from these. They are one draft pick together (question 1).

| Name | Bytes | Meaning | State |
|---|---|---|---|
| `u8`, `u16`, `u32`, `u64` | 1, 2, 4, 8 | A whole number, least significant byte first | P |
| `varint` | 1 to 10 | A whole number below 2^64, seven bits a byte, low bits first, the top bit of each byte says "more". Only the shortest form is legal | P |
| `bytes` | `varint` length, then the bytes | A run of bytes | P |
| `text` | as `bytes` | UTF-8. A leading U+FEFF is text, never dropped | P |
| `crc` | `u32` | CRC-32/IEEE over the bytes the shape names (V5-9 pick 2; V5-23 item 3 names the algorithm, not one library's function) | S |
| `id16` | 16 | A random 128-bit id | P |

Why "only the shortest form": a client's record bytes become part of a batch only after a strict decode shows them canonical *(checked: LAYERS 1.4, build note PA-5)*. One legal form per value makes that check a plain decode.

**Bytes that are not the legal form** (`links.5`, `links.3`). Some bytes have one meaning in a form that is not legal: a `varint` longer than its shortest form, a float holding a whole number, and a NaN in other bits than its one form (section 4). A leader reads them and encodes them again before the kernel sees them, so the batch holds only the legal form. Other bytes have no single meaning: an object that names a key twice, a tag 5 past what tag 5 holds, an unknown tag, kind or guard. They do not decode, and the frame closes its link with a code (`links.3`). Each section that draws a form says which bytes are which.

**Limits** *(checked: LAYERS 1.4; API 8)*. A Raft batch is at most 1 MiB. A catch-up frame is at most 4 MiB, sent in chunks of 64 KiB or less. A frame that carries many groups is cut at 1 MiB. A record is at most 1 MiB. A row is at most 64 MiB. A value nests at most 60 deep. All S. How a record of nearly 1 MiB fits a batch of 1 MiB is question 27.

**The unit is MiB** (since V5-59, the owner's answer to card 0018's question 3): a MiB is 2^20 bytes and a KiB 2^10. So a batch and a record are each at most 2^20 bytes, a frame, a catch-up frame among them, at most 2^22 bytes, and a row at most 2^26; `links.4`'s two caps are read so, as `wire::frame::CAP` and the leader's seal already hold them. The largest change a user can write is 2^20 - 107 bytes: a batch's head and checksum take 55 bytes and a record's fields past its body 52 (spec/SHELL.md 7.3 item 12); one byte more is refused `too-large`. API section 8, which gives the record's and the row's caps as 1 MB and 64 MB, reads them in the same unit. Until V5-59 this page read MiB in the caps on a batch and a frame only, a draft edit of slice 1b (spec/SHELL.md 2.7 and 3.2), and left the record's and the row's to the owner. No byte changes.

## 2. Names: who and what

| Name | Bytes | Meaning | State |
|---|---|---|---|
| project | `text` | The project a process serves. Named in `HELLO` and in the boot record | S (field), P (encoding) |
| resource name | `text` | The name given to `fero(name)` | S (field), P (encoding) |
| resource id | `id16` | Made once when the resource is founded. A founder first holds a candidate id, then the adopted one | P, question 5 |
| group number | `u16` | A group inside one resource. The home group is 0 | P, question 6 |
| group name | resource id, then group number: 18 bytes | Names one group on a journal row and in a Raft message | P, question 6 |
| group incarnation | `varint` | Rises when a group is made again. Names old segments and snapshots in the store. *Slice 2's draft (HEAL 2.15, 3.3):* 0 when a group is founded; an operator's recovery raises it by one (`meta-directory.2`) | S (field), P (encoding) |
| slot | `u16`, 0 to 4,095 | A fixed hash bucket of partitions. A partition's slot comes from its hash, so a position never says it. The hash is below | S (count, A-16 in LAYERS 0.1), P (encoding and hash) |
| member id | `id16` | One server process's dir. It is the disk incarnation: a new or wiped disk can never repeat one | S (128 bits, DESIGN-V5 4.1), question 5 for its use as the member's name |
| peer id | `u64` | The id the ported Raft uses for a voter or learner, as etcd's does. *Slice 2's draft (HEAL 2.1, 3.1, 3.3):* FNV-1a 64 (as the slot's hash, below) over the member name's 16 bytes (7.3 `HELLO` field 5), then the disk id's 16 bytes (6.2 field 6), read as a whole number. So a wiped dir comes back as a new peer (`raft-config.15`, `disk-incarnation.2`). 0 is Raft's "none", so a peer id of 0 is refused `config`, as slice 1's is (a chance of one in 2^64) | P (question 5, closed for the peer id) |
| session id | `u64` | One client process's life. A restarted process takes a new one | O, question 5 |
| call id | `varint` | A writer's count of its attempts under one stream id (7.5 field 5) in its life, from 1. It only rises. The `ASK` carries it (7.5 field 19, V5-49 item 2) | S (field), P (encoding) |
| attempt id | the stream id, then the call id | Names one attempt, a write's, a bare mark's or a call's, for people: a `FeroError`'s text is the stream id in hex, a dash, then the call id (question 29). Stream numbers, not it, keep a copy from being applied twice (`stream-numbers.7`) | S (V5-49 item 2) |

**The slot's hash** (a draft, hard to undo: section 0). The partition is a key's first step (5.1 field 2; `record-key.1`). Its slot is FNV-1a 64 over that step's payload, with no tag and no length: a text's UTF-8 bytes, or a number's `varint`. FNV-1a 64 starts at `0xcbf29ce484222325` and, for each byte, takes the XOR with the byte, then multiplies by `0x100000001b3`, keeping the low 64 bits. The slot is the hash's low 12 bits, for 4,096 slots, so no division is needed. A client must route the same way, the TypeScript client included, so the hash is written here and not left to the code. The simulator's world, with 2 slots, takes the low bit of the same hash *(checked: `crates/sim/src/lead.rs`, `slot_of`)*.

**The slot's check values**, worked from the rule above, for every client's code to test against. The partition text `café`, whose UTF-8 is `63 61 66 c3 a9`, hashes to `0x48e8823acfa40d89`, so its slot is 3,465. Its `é` is two bytes in UTF-8, so a client that hashes UTF-16 code units gets another slot. The partition number 300, whose `varint` is `ac 02`, hashes to `0x09865e07b60c288b`, so its slot is 2,187.

Rules that depend on these: `client-sessions`, `caller-keys`, `disk-incarnation`, `raft-config`, `genesis-conditional-create`, `slot-table`, `restore-mark` (later).

## 3. Positions, versions and cursors

A position is a place in one slot's order. It never names a group, so a slot move breaks no cursor, version or fence *(checked: DESIGN-V5 section 2)*.

### 3.1 A position, in bytes

Shape state: **draft**. Built in slice 1.

| # | Field | Bytes | Meaning | State |
|---|---|---|---|---|
| 1 | epoch | `varint` | The slot's epoch. It rises at an operator recovery that may have lost records (`slot-table.7`, `slot-table.9`, `slot-table.11`) and at a restore; a move carries it (`slot-sequence.2`). A position from an older epoch never looks newer | S (field), P (encoding) |
| 2 | sequence | `varint` | The slot's own count, stamped by the leader in log-end order. It has gaps where other partitions of the slot wrote | S (one varint, DESIGN-V5 4.3) |

Where a slot must be said (a cursor, a `DELTA`), a `u16` slot goes first.

**A position fits a version** (a draft). A position and a version (3.2) name the same place, so a position's two numbers fit the version's split: an epoch below 2^16 and a sequence below 2^47, by the draft pick. A reader refuses by name a position past it, an epoch first, so no position is read that no version can say *(reasoned)*. The split is question 7's; when it is settled, this bound moves with it.

### 3.2 A version, as a number and as text

Shape state: **draft**. Built in slice 1. The text is seen by users, so it is the first shape to become fixed for users.

| # | Field | Form | Meaning | State |
|---|---|---|---|---|
| 1 | the number | below 2^63: the epoch in the high bits, the sequence in the low bits | Keeps one partition's order under plain `<`, across failovers, moves and restores. `fero.version.toNumber(v)` gives it | S (below 2^63, order), O question 7 for the split. Draft pick: 16 bits of epoch, 47 of sequence |
| 2 | length character | 1 character | How many digits follow, as one digit of the same alphabet. It makes shorter text sort first | S (API 3.10; E-56) |
| 3 | digits | 1 to 13 characters, base 32, most significant first | The number. Example: `38S9` | S (Crockford's base 32: digits and capitals without I, L, O, U; CONNECT 3) |

The same text is used everywhere: an answer's version, a commit's version, a diff entry, `if: { version }`, a lock token and `from` *(checked: API 3.10)*. A mark packs as sequence × 256 + w and so needs sequences below 2^45; past that it takes a pair form *(checked: LAYERS 3.2)*. The draft split leaves room for both.

### 3.3 A cursor

Shape state: **draft**. Built in slice 1.

| # | Field | Bytes | Meaning | State |
|---|---|---|---|---|
| 1 | format | `u8` | The cursor layout's version: 1 in slice 1 | N |
| 2 | resource id | `id16` | A cursor of another resource is refused `bad-cursor` | S (field) |
| 3 | incarnation | `varint` | The resource's incarnation. A cursor from before a restore is refused `bad-cursor` | S (field), P (encoding) |
| 4 | count | `varint` | How many slots follow, at most 4,096 | P |
| 5 | per slot: slot | `u16` | Which slot | P |
| 6 | per slot: position | as 3.1 | The reader's place in that slot | S (field) |

**One legal form** (a draft, for slice 1's codec). A count of at most 4,096; slots strictly rising, so none twice, each below 4,096; each position within 3.1's bound. A count of 0 is legal only where a shape says so, as a `SUB`'s "from now" (7.6). The slots touched of a `DELTA` (7.6 field 2) follow the same rules, with at least one slot.

As text, a cursor is these bytes in base64url: 28 to 35 characters for one partition *(checked: API 3.10, E-56)*, 4 to 13 KB for a whole resource *(reasoned there)*. Slots in a run could be packed tighter; that is question 29.

Rules that depend on section 3: `slot-sequence`, `fence-tokens`, `subscribe`, `restore-mark` (later), `srchi-marks`, `slot-move`, `lock-rows`.

## 4. A value

Shape state: **draft**. Built in slice 1. **The form is settled: one binary form with a tag byte** (question 2), the kind v4 ran *(checked: v4's codec)*. It needs no escape rule and no second parser.

The record put off one choice: the value as JSON with a tagged escape (V5-9, PA-1b), to be decided before the shapes are fixed *(checked: READY section 3)*. Probe P4-perf measured both. A row is made 1.3 to 2.3 times faster from the tagged form than with `JSON.parse`, on every shape tried. In Rust, a field write on JSON must scan to its field: 1,276 ns against 64 on a 2 KB row whose field sits after a long text *(measured, provisional: its reads page)*. Since V5-42, field writes, field guards and the shape rule run in Rust, on the thread that sets the rate. The choice changes no value a user can store: API 7 names them (JSON-like values and `Uint8Array`; a bigint, a function, a `Date`, a `Map`, a `Proxy` or nesting past 60 is refused), and both forms carry that same set *(checked: API 7)*.

Two parts of how a value comes back are not the encoding's to settle: whether an object's keys come back in the order JavaScript gave them, and whether a field set to `undefined` comes back (question 2). V5-43 item 4 gave them to the builder, to be settled by speed. The probe [probes/p4-perf/values/](../probes/p4-perf/values/README.md) settled them on 2026-11-30, by its reading written before it ran: neither change won, so both draft picks stand *(measured, provisional: its verdict)*.

- **Keys come back in the order JavaScript gives them**, as v4 does. A new key goes after the others, where `data` 5's lane puts it; JavaScript lists keys that look like array indexes first, whatever the bytes hold, on both sides *(checked: the probe's check that a server and a client hold the same row)*. Sorted keys made Rust's `equals` 3.5 to 11 times as fast when two values' bytes differ, and a view over rows written in 4 key orders 2.3 to 4 times as fast. But they lost 14 of 174 cases and left 57 unsettled on a noisy box, and the reading lets a form win only with none of either *(measured, provisional)*. Read path by path, with unsettled cases not counted against a winner, sorted keys would have won *(reasoned: the probe's second reader)*. Apps seldom write one resource's rows in more than one key order: 1 resource of 19 in v4's examples, none of the 22 design patterns *(counted)*.
- **A field set to `undefined` is kept**: in a whole row, in an object value, and in a field the row already has. Two laws come from `data` 5's lane, and a server's apply copies them, so both sides hold the same row (NOTES 50). A field write of `undefined` to a field the row lacks writes nothing. A remove of a field that holds `undefined` removes nothing *(checked: the probe's check)*. Dropping `undefined` would make a client's field write of it a remove, which was 36 to 78 % slower *(measured, provisional)*.

The same probe found two faster forms *(measured in side runs, indicative: the probe's README, "Faster forms found")*. Slice 1's kernel takes the second: an `equals` in Rust that walks both objects in step and looks keys up only from the first key out of step, about twice as fast for a value in another key order. The first, an encoder that builds one small function from text for each list of keys it meets, about a third faster than a loop over `Object.keys`, waits past slice 1: code made from text is code the clock lint cannot read, so the lint refuses `Function(` and `eval` (spec/RECORDER.md 2.9), and slice 1's client loops over `Object.keys`, whose speed is not judged there. A later slice may take it with a lint exception named for one codec file, if a timing asks for it.

| Tag | Name | Bytes after the tag | State |
|---|---|---|---|
| 1 | null | none | P |
| 2 | undefined | none | P (the tag); a field set to it is kept, with the two laws above (question 2, closed) |
| 3 | false | none | P |
| 4 | true | none | P |
| 5 | int | `varint`, zigzag, for whole numbers from -2^31 to 2^31 - 1 that are not -0 | P |
| 6 | float | 8 bytes, IEEE 754, least significant byte first: -0 arrives as -0, and every NaN as the one NaN of the form below | P |
| 7 | text | `text` | P |
| 8 | object | `varint` count, then each key as `text` and its value, in the order JavaScript gives the keys | P (the layout); the order is kept (question 2, closed) |
| 9 | array | `varint` count, then each value | P |
| 10 | bytes | `bytes` | P |

A value that would not arrive unchanged (a bigint, a function, a `Date`, a `Map`, deeper than 60) is refused `unencodable` before it is sent *(checked: API 8)*.

**One legal form** (section 1; `links.5`). A float (tag 6) that holds a whole number from -2^31 to 2^31 - 1, other than -0, has one meaning in a form that is not legal: it is tag 5's. A NaN has one form too: the bits `0x7FF8000000000000`, the quiet NaN with its sign clear and no payload, which a writer puts for any NaN it holds, whatever bits its engine gave it. A NaN in any other bits (another payload, the sign set, or a signalling NaN) has one meaning in a form that is not legal, since JavaScript cannot tell two NaNs apart: `Object.is` reads any two as the same. Every other float, -0, the infinities and the subnormals among them, is legal as it stands. So two values held by value (null, undefined, a boolean, a number, a text) are the same by `Object.is` exactly when their bytes are the same, and a server compares them by their bytes, with no float, as a client compares them with `Object.is` (10.6; the kernel's design 7.2, closed at its step B11, 2026-12-07). A leader encodes either form again, a whole number as tag 5 and a NaN in its one form, before the kernel sees it; the kernel's strict read refuses both by name. An object that names a key twice, and a tag 5 past `i32`, have no single meaning, so they do not decode (`links.3`): JavaScript would keep only one of the two keys, and tag 5 holds only whole numbers of `i32`. On a server the row store holds each row's value in this form, and a field write edits it in place (`row-store.1`).

Rules that depend on it: `fold-version`, `row-store`, and every rule that compares a value at the leader (the `equals` guard, V5-15).

## 5. A record and a batch

### 5.1 A change (fero's Rec)

Shape state: **draft**. Built in slice 1.

A change is `data`'s change record without the `move` type: `{ type, key, value, at }` *(checked: API 6)*. A client sends changes in this exact encoding. A leader copies the bytes into the log once a strict decode shows them canonical; if not, it encodes them again *(checked: LAYERS 1.4)*.

| # | Field | Bytes | Meaning | State |
|---|---|---|---|---|
| 1 | type | 2 bits of the record's kind byte (5.2 field 2) | 0 update, 1 insert, 2 remove | S (three types), P (codes) |
| 2 | key | Two lists: a `varint` count of the row key's steps, then those steps; a `varint` count of the field path's steps, then those steps. Each step: a `u8` tag (1 text, 2 number), then `text` or a `varint` | The path: the row's key (the partition first, `record-key.1`), then the steps inside the row. The first count says where the row's key ends | S (field), P (encoding; where the row's key ends is question 34) |
| 3 | at | one step, as in the key; present when a flag says so | For an ordered insert, the place. For a new row, the row's key | S (field), P (encoding) |
| 4 | value | as section 4; absent on a remove | The new value | S (field), P (encoding, section 4) |

**Why the key is two lists** (a draft, hard to undo: section 0). `record-key.1` reads a key by the resource's depth: the row then its fields at depth 1; the partition, the row, then its fields at depth 2. `call-path.1` names the resource's depth too. The simulator's world does not keep one depth per resource: one resource holds 8 rows at depth 1 and 2 partitions of 2 rows at depth 2 *(checked: `crates/sim/src/lead_client.rs`, `fixed_keys`)*. So a reader of its records cannot learn from the resource where a row's key ends, and the bytes say it. This costs one byte a record over one list while a count stays under 128 *(reasoned)*. It changes no change record `data` sees: `data`'s lane takes one key array (`data-lane.3`), and a client's decoder joins the two lists *(checked: `data` 5's `seam/index.ts`, `lane`)*. The other way keeps one list and brings the world to one depth per resource. Which way stays is question 34, settled before this page is fixed for the build at slice 1's end.

**What a key's steps may hold** (a draft). The row key holds one step at least: the partition (`record-key.1`). Only a call's path (7.5 field 12) may hold none. A number step is below 2^53, in either list and in `at`. A JavaScript client reads a number step as a JavaScript number, which is exact only below 2^53 (`Number.isSafeInteger`), so a larger one could name another field, another row or, through its `varint`, another slot on a client than on a server. So a reader refuses a number step at or past 2^53, by name. A client never sends one: a key the fold cannot take is refused `invalid-key` where it is issued (`write-surface.3`) *(reasoned)*.

### 5.2 A record in the log

Shape state: **draft**. Built in slice 1. Open fields close with their models, by the end of slice 3.

A record's offset is never stored: it is the batch's base offset plus the record's index *(checked: DESIGN-V5 4.3)*. Its term and its writer time are the batch's.

| # | Field | Bytes | Meaning | State |
|---|---|---|---|---|
| 1 | length | `varint` | Bytes of the rest of this record, so a reader can skip it, and can skip the fields a newer writer adds after the ones it knows (11.11) | N |
| 2 | kind | `u8` | Bits 0 to 1: the change's type. Bits 2 to 4: the record kind (section 11.3). Bit 5: has `at`. Bit 6: a mark: fields 5 and 6 are a deriver reader's stream and its mark, set exactly when field 5's bit 63 is. Bit 7: has more flags (field 3) | P |
| 3 | more flags | `u8`, only when bit 7 is set | Bit 0: an expiry time follows (slice 4). Bit 1: `while: 'session'`, with no field, since the record's stream names the session (slice 4). Bit 2: a lock follows (slice 4). Bit 3: a once name follows (slice 6). Bit 4: kept for an answer stage (built second). Bits 5 and 6: free. Bit 7: one more flags byte follows. A writer sets only bits it knows. Each bit's field comes after the change, in bit order, and a reader may skip it (11.11) | P (question 21, closed here) |
| 4 | slot sequence | `varint` | The slot's next sequence, read from the log end | S |
| 5 | stream | `u64` | The writer whose stream this record's number is in: a client session, a run of a handler, a server's own code or a deriver's reader (`stream-numbers.1`). With the record's slot it names one stream. A session's stream is its session id (section 2). A deriver reader's stream has bit 63 set, then in bits 12 to 62 `h`, the low 51 bits of FNV-1a 64 of the reader's name in UTF-8, and in bits 0 to 11 `s`, the source slot (server/derive/DESIGN.md 2.2). *Since the deriver's R5* (server/derive/DESIGN.md 2.4), `h` is the low 50 bits, in bits 12 to 61, and bit 62 is set only on a source slot's done stream, which holds nothing but the reader's bare marks at its home slot; form 5 of call 6 reads those with the name part `h` with bit 50 set. It is the same in every life and process, so its high mark at an output slot is the reader's mark there. Every other stream keeps bit 63 clear: a session, a server life's own id, a run's stream and a leader's own stream. A slot leader's own stream, in which a handler's writes to its own group go (`stream-numbers.12`), has the id 0 in every slot: the leader-path model's pick, drafted here at the kernel's stage D, the first to write it *(checked: `crates/kernel/src/hand.rs`, `OWN`)*. So no other stream's id is 0: whoever makes a session's id never gives 0 (question 5), nor does a server's life or a run. An ask from outside that names stream 0, a write or a call, is no handler's write. The link is to refuse it by name, a name owed with those of what slice 1 leaves out (11.7; slice 1b); until it does, the kernel leaves such an ask out before the stream check, with no record (`crates/kernel/DESIGN.md` 2.5). Still owed: how a run's stream gets its `u64` (`stream-numbers.15`). The kernel's stage D makes no run stream: the server's `run.ts` makes the id, with bit 63 clear (server/DESIGN.md 2.9), so the server's build owes it, before the golden files of its first ask in a run's stream. The leader-path model's own pick for it, a tag in the high bits, is not drafted here *(checked: `crates/sim/src/lead.rs`, `run_stream`)* | S (field, `stream-numbers.5`), P (size; question 9, closed for a record), O question 5 (who makes a session's id) |
| 6 | number | `varint` | The write's or call's number in that stream, so the stream's new high mark commits with it (`stream-numbers.5`). On a deriver reader's stream it is the mark: the source record's sequence × 256 + the write's number within that record to this output slot, at most 256 outputs of one record to one slot (LAYERS 3.2; `srchi-marks.9`, `srchi-marks.10`). A bare mark's is the sequence × 256 + 255 | S (field), P (encoding; question 9, closed for a record) |
| 7 | floor | `varint` | The writer's lowest unanswered number, as the copy of the ask that was taken carried it (7.5 field 7). The leader keeps a taken write's answer until the floor has passed it (`stream-numbers.9`). The floor is in the record so that every server that applies it drops kept answers at the same place, and a new leader keeps what the old one kept *(reasoned)*. In a slot leader's own stream (field 5) a record's number is the slot sequence it takes (field 4; `stream-numbers.12`) and its floor is that number: the leader-path model's pick, drafted here at the kernel's stage D. So that stream keeps one answer in a slot, its newest record's | S (field), P (encoding; question 9, closed for a record) |
| 8 to 10 | not used | | Were the mark's reader as text, its source slot and its place. The stream and number (fields 5 and 6) now carry all three, with bit 6 of field 2 (question 30, closed for slice 1). The numbers are not reused | dropped |
| 11 | the change | as 5.1; for an outcome, its key and an outcome `u8` | What changed. For an outcome with no change (record kind 1, change type 0): its key (5.1 field 2, with a field path of no steps), then the outcome: 1 a resent attempt's refusal, then its refusal code as a `u8` (11.7); 2 a remove of nothing; 3 a call taken; 4 a room write that made no record, its key the room's one step (*since slice 4's room writes, drawn at the fix of their resend*, spec/SURFACE.md 5.9, "The answers"): a copy keeps a remove of nothing's answer as its row's version before it, and a room write's as this record's own, so the two need a code each. For a bare mark (kind 2), its output slot as a `u16`, and no key. For an expiry (kind 3, drawn at slice 4's A3, spec/SURFACE.md 5.13 pick 3): the remove of the whole row (5.1, change type 2, its key with a field path of no steps), then the reason as a `u8`: 1 `ttl`, 2 `max`, 3 `where`, 4 `session`, the words an entry shows on a remove fero made (API 3.10) | S (the change), N (the outcome and its codes; a bare mark's slot; an expiry's reason), O question 19 (the refusal code's number, from 11.7) |
| 12 | expiry time | `varint`, milliseconds since 1970, when more-flags bit 0 is set | The row's end in writer time. Once writer time passes it, the writer makes an expiry record, kind 3 (`writer-time.4`, `writer-time.5`) | S (field), P (encoding) |
| 13 | lock | the lock's name as `text`, then its token as a position (3.1), when more-flags bit 2 is set | The lock the write was taken under, so every copy keeps the group's highest token for it (`fence-tokens.2`) | S (field), P (encoding; open past slice 1, section 0) |
| 14 | once name | `text`, when more-flags bit 3 is set | The write's once name, so every copy keeps its slot's caller-key table (`caller-keys.10`) | S (field), P (encoding; open past slice 1, section 0) |
| 15 | what a newer writer adds | the rest of the record, up to its length | Fields this reader does not know. It skips them (11.11) | N |

Four things are not in a record, on purpose *(reasoned)*. The slot: it is the hash of the key's partition (section 2), so an outcome with no change (a refusal outcome, a remove of nothing or a call taken), which changes no row, still carries its key, and its slot is known *(checked: models/leader-path, whose records do so)*. A bare mark names no row, so its field 11 is its output slot. The epoch: question 8. The guard (`if`) and the number before (`stream-numbers.2`): each is judged at the leader and only the result is logged; a copy moves its stream's high mark to the record's own number (`stream-numbers.5`).

**Marks in slice 1.** A mark is bit 6 of field 2 with fields 5 and 6. The `wire` crate reads bit 6 from the kernel's step M1, and the client's codec from its step C2m, before any record carries it, as strictly as every other field: a record whose bit 6 and stream disagree does not decode. The kernel writes bit 6 from its step M2 on, once the deriver's marks are built (`srchi-marks.9`, `srchi-marks.12`).

**Record kinds in slice 1**: a data change; an outcome with no change (the refusal of a resent attempt, logged with no data so a late copy gets the same answer; a remove of nothing, logged so its writer's numbers do not break, `judged-writes.4`; or a call taken, logged so its number counts when the kernel takes it, `stream-numbers.5`; since V5-54 also a session's end in a group, its first `lapsed` refusal, logged on a first send too, from which every copy of the group refuses the session's attempts: no new bytes, the refusal outcome with code 60); a bare mark. The other kinds are listed in 11.3 and take their fields in their own slices.

**Which fields every record holds, and its one legal form** (a draft, for slice 1's codec). Fields 1, 2 and 4 are in every record, whatever its kind, and field 3 when bit 7 says so. So a reader that meets a kind it may skip (5 or 6) reads them, moves its cursor by the slot sequence, and steps over the rest by the length (11.11 rule 2), unless its change type is 3, which must be understood in a record of any kind (11.11 rule 3). Fields 5 to 7 are in every record of kinds 0 to 2, and since slice 4's A3 of kind 3; the other kinds draw theirs in their own slices. As for a value, one record has one form in bytes, so a reader refuses by name: an outcome (kind 1) or a bare mark (kind 2) whose change type is not 0, or that sets `at`; a bare mark with bit 6 clear; a record whose bit 6 is set while field 5's bit 63 is clear, or clear while it is set; a last more-flags byte of 0, since a writer with no flag to set leaves bit 7 clear; a bare mark's output slot of 4,096 or more (section 2); an outcome other than 1 to 4 (1 to 3 before slice 4's room writes), a refusal code of 0, an outcome's key with a field-path step, and an outcome 4 whose key has more steps than the room's one (`BadOutcome`; *written out 2026-12-23*: field 11 said one step from the first, and no reader held it. A key of no step is `EmptyKey`, as any key's is). *Since slice 4's A3* (spec/SURFACE.md 5.13 pick 3), an expiry (kind 3) has one form too: change type 2, no `at`, no mark and no more flags (each else `BadKind`); its stream is the slot leader's own (0), its number and floor the slot sequence (field 4), as `stream-numbers.12` numbers a handler's write (the writer's part: past field 5's bit 63, checked against bit 6 in every record, a reader checks none of the three, as for a handler's write); its key has no field-path step, and its reason is 1 to 4 (each else `BadOutcome`). A reader reads it as the remove it is, with its reason. It makes no answer. The bytes after the fields a reader knows, up to the length, are fields 12 to 15, and a slice 1 reader steps over them all (11.11 rule 1).

Rules that depend on it: `slot-sequence`, `stream-numbers`, `client-sessions`, `srchi-marks`, `writer-judging`, `writer-time`, `raft-log`, `fold-all`, `subscribe`, `presence-rows`, `fence-tokens`.

### 5.3 A batch

Shape state: **draft**. Built in slice 1.

A batch is the records one leader appends together. It is encoded once. The same bytes go to the journal, to each follower and, where bytes can route, to subscribers *(checked: LAYERS 1.4, "encode once")*. One checksum covers all of it, made where the batch is made and checked once per receiver. It is per batch, never per record *(checked: LAYERS 1.3; V5-9)*.

| # | Field | Bytes | Meaning | State |
|---|---|---|---|---|
| 1 | length | `u32` | Bytes of the whole batch, the checksum included. At most 1 MiB | N |
| 2 | group | 18, as section 2 | Which group's log this is | S (field, under the checksum), P (encoding) |
| 3 | term | `u64` | Which leader wrote it. A deposed leader cannot commit | S (field), P (size) |
| 4 | not used | | Was the Raft index of this batch as one Raft entry. Left out: the leader makes a batch's bytes when it seals it, before Raft gives the entry an index, and Raft names each entry's index itself (question 4, closed for the batch). The number is not reused | dropped |
| 5 | base offset | `u64` | The offset of the first record. Record i has offset base + i. A group's offsets count its records from 1: the first record its log holds has offset 1. So 0 names no record, as Raft's index 0 names no entry, and a last offset of 0 (6.5, 10.5) means the log holds none | S (field), P (size; the first offset) |
| 6 | writer time | `u64`, milliseconds since 1970 | The time of every record in the batch. It never goes back, across a handover too | S (field), P (size and unit) |
| 7 | entry kind | `u8` | 0 records. 1 was a member change: *slice 2's draft (HEAL 3.3)* takes it out of use, and the number is not reused, since a member change is Raft's own entry of type 2 and never a batch (6.3, 7.4); a batch of kind 1 does not decode. A new leader's first entry is Raft's own empty entry, with no bytes, so it holds no batch and an apply skips it; a leader seals no batch of no record, so a group's log holds no batch with a count of 0 | N |
| 8 | count | `u32` | How many records follow. Fixed size, so it can be filled in last | P |
| 9 | records | as 5.2 | The content | S |
| 10 | checksum | `crc` over fields 1 to 9 | Finds damage. A copy with a bad batch marks it, grants no vote and repairs from a peer | S (V5-9 pick 2) |

A member change is not a batch. *Slice 2's draft (HEAL 3.3):* Raft must know an entry is a member change to apply it, so it rides as Raft's own entry of the config change type, entry type 2 in a journal row (6.3) and in an `APPEND` (7.4), with the bytes 7.4 draws, and never inside a batch.

**Sizes** *(counted)*. The head, fields 1 to 8, is 51 bytes, so a batch takes 55 bytes with its checksum beside its records. A leader seals no batch of no record (field 7); the bytes of one still read, 55 long (`wire`'s golden `batch-empty.txt`). A batch is one Raft entry (question 4), so a reader takes one entry's bytes: the length is their count, and the `count` records end where the checksum starts.

Rules that depend on it: `batch-checksum`, `journal`, `raft-log`, `raft-commit`, `raft-config`, `par-repair`, `disk-incarnation`, `writer-time`, `bulk-rate-cap`.

## 6. The journal and the dir

### 6.1 The dir's files

Shape state: **draft**. The journal, the lock file and the boot record are built in slice 1. Group segments and local snapshots come in slice 2. The store's objects come later still.

Every file name carries the lease epoch of the process that wrote it, but `lock` and `takeover`. Those two keep fixed names, since a claim by hard link works only onto a name every contender knows; their side files carry the epoch being claimed. A holder writes only files of its own epoch. Files roll by a new file and an unlink, never by cutting in place *(checked: `dir-lease.14`, `dir-lease.18`)*.

**The live folder** (a draft edit of slice 1b, spec/SHELL.md 1.3 and 3.1). A holder of epoch E keeps its own files in a folder of its own, `e<E>/`: its boot record, its journal segments, its spare segment, its tapes, and its condemned file if it writes one, each under the name below. The next holder renames that folder to `retired-<E>/` before it reads it (`dir-lease.15`). `lock`, `takeover` and their side files sit in the dir itself.

| File | Name (draft pick) | Holds | State |
|---|---|---|---|
| lock | `lock` | The holder: pid, host, start time. Put in place in one atomic step. In words (slice 1b, spec/SHELL.md 2.4, as built at H2): one line of text, `fero-lock 1 pid=<pid> start=<ticks> boot=<boot id> ns=<pid namespace> host=<machine id> epoch=<epoch> made=<ns>`; its touch time is the file's modified time, never a write of the line | S (fields), O question 16 for the encoding |
| side file | `lock.<epoch>.<pid>.<n>`, `takeover.<epoch>.<pid>.<n>` | A lock record or a takeover marker, written whole, then hard-linked onto `lock` or `takeover`, then removed (`dir-lease.1`, `dir-lease.9`) | S (field, `dir-lease.1`), P (name) |
| takeover marker | `takeover` | The heir that holds the takeover of a stale lock (`dir-lease.9`). Put in place as the lock is; the lock's line, starting `fero-takeover 1` (spec/SHELL.md 2.4) | S (field, `dir-lease.9`), P (name) |
| live folder | `e<epoch>/` | This holder's own files, under the names below | S (the folder, `dir-lease.15`), P (name) |
| boot record | `boot-<epoch>` | 6.2 | S (fields), P (name) |
| journal segment | `journal-<epoch>-<first chain number>` | Journal rows, 6.4 | S (epoch in the name), P (the rest) |
| spare segment | `spare-<epoch>-<n>` | The next journal segment, made ahead at full size with its header, flushed, and not yet named; renamed to its segment's name when the journal reaches it (spec/SHELL.md 2.3) | S (made ahead, `journal.18`), P (name) |
| condemned file | `condemned-<epoch>` | Written, if it can be, when a flush failed (`journal.12`). A boot that finds one in any retired folder refuses the dir | S (field, `journal.12`), P (name) |
| retired folder | `retired-<epoch>/` | The old holder's files, read-only, never past the end the boot record names (6.2, field 3, a bound) | S |
| resource id | `resource-<name hash>-<epoch>`. *Slice 2's draft (HEAL 1.3, 3.1):* inside the live folder `e<epoch>/`, so a paused old holder cannot write it after the rename; `<name hash>` is slice 1's `kernel::resource_id` over the project and the name (section 2's two FNV-1a 64 hashes), as 32 lowercase hex digits, which is no longer the resource's id in slice 2 (HEAL 2.3) | Per resource: nothing, a candidate id, an adopted id, or the id of a copy held. In bytes, 6.10 | S (content), P (name and bytes; question 16, closed for it) |
| group folder | `groups/<resource id>-<group>/`, inside the live folder: the resource id as 32 lowercase hex digits, the group number in decimal | *Slice 2's draft (HEAL 1.3):* one folder a group copy, holding its group segments, its snapshots, its part files and its marks | P |
| group segment | `seg-<epoch>-<incarnation>-<first>`, in the group's folder: the group's incarnation (section 2) and the Raft index of its first entry, in decimal | *Slice 2's draft (HEAL 2.10, 3.1):* a group's own journal rows, copied out of flushed journal rows, with an index by entry (6.9). Indexes by slot and partition are not drawn: no slice-2 reader asks for one | S (field, `journal.9`), P (name and bytes; question 3, closed) |
| reserve segment | `reserve-<epoch>` | At least 1 MiB kept for removes, votes, member changes, handovers and retention marks. *Slice 2's draft (HEAL 2.11, 3.1):* a journal segment (6.6) made as the spare is, at full size with its header and flushed before it is named; when the journal opens it, it is renamed to its segment's name with field 3 set to 1 (`journal.14`) | S (size, E-29), P (name; question 3, closed) |
| local snapshot | `snap-<epoch>-<incarnation>-<index>`, in the group's folder: the incarnation and the Raft index it stands at, in decimal | Section 9. *Slice 2's draft (HEAL 1.3, 3.1)* | P (name) |
| part file | `part-<epoch>-<n>`, in the group's folder, `n` counting from 1 in a life | *Slice 2's draft (HEAL 1.3):* a snapshot or a group segment still being written or received, in the bytes of the file it will be named as. It is flushed, closed and only then renamed to its own name, and the folder flushed (a sealed file, HEAL 1.3); boot never reads one, and the next boot unlinks it. Its header's file kind is that of the file it becomes, so the rename makes it that file with no write: it has no kind of its own, which is how this page reads HEAL 3.1's "each gets a file kind" for it. *Since G0's review:* every sealed file is first a part file, so that kind is 4 to 8 (a local snapshot, a group segment, the resource id file, the bad marks or the unsure mark), and a part file sits in the folder of the file it becomes: the group's folder, or the live folder `e<epoch>/` for a resource id file (6.10), where the next boot unlinks it too | P |
| bad marks | `bad-<epoch>`, in the group's folder | *Slice 2's draft (HEAL 2.12, 3.1):* this copy's bad batches (`disk-incarnation.1`), 6.11. Written sealed, as a part file renamed over the last; unlinked once no mark is left | P |
| unsure mark | `unsure-<epoch>`, in the group's folder | *Slice 2's draft (HEAL 2.12, 3.1):* the copy is unsure: boot cut a bad row at the journal's very end, so it grants no vote and does not stand until a leader's append has given it the leader's whole log. 6.11. Its being there is the mark; it is unlinked when the mark clears | P |
| recorder tape | `tape-<epoch>-<first event number>`. *Since the shell's step HT* (a draft edit of slice 1b, the builder's, spec/SHELL.md 2.15 item 4; `io` follows at HT4): one tape a kernel thread, `tape-<epoch>-<thread>-<first event number>`, the thread's number in the life from 0, the front thread's 0 (under the test setting `one`, the one kernel thread's 0) | Section 10 | P |
| node settings | `node-<epoch>` | What this life's Node was made with, so a replay of its tapes makes the same Node (spec/SHELL.md 2.9, "As built at H7"). One line of text, written once before the life's first step, never flushed: `fero-node 2` (`fero-node 1` until the kernel's step HK added `key`; a reader refuses the older head), then `<key>=<value>` fields with one space between: `every` (the tape's digest spacing), `me` (this server's place in `hosts`), `hosts` (the addresses, a comma between), `seed` (`NodeOpts.seed`, 32 hex digits), `key` (`NodeOpts.index_key`, 32 hex digits: the life's key for its groups' key indexes, crates/kernel/DESIGN.md 2.2, "The key index's hash, keyed"), `first` (the life's first chain number), Node's Raft dials (`tick-ms`, `committed`, `inflight`, `uncommitted`, `memory`, `ping-ms`, `ping-most-ms`, `restore-at-open` and `ping-idle` as 0 or 1, `transfer` as `none` or `<group>:<server>`), `flow`'s dials (`ring`, `queue`, `part`, `frame`, `past`), `fresh-ms`, `session-ms`, `election-ms`, and last `project`, its name's bytes in hex The key is in this file only, beside the tapes and not on them: no tape file and no tape event holds it. *In words (a draft edit of slice 1b, the builder's, spec/SHELL.md 2.9 and crates/kernel/DESIGN.md 2.2, "HK's review fixes"):* the head `fero-node 2` and the `key` field are a draft edit of this file, made before SHAPES is fixed at slice 1's end; this shape is no user's to read, so no card is owed. *Since the shell's step HT* (a draft edit of slice 1b, the builder's, spec/SHELL.md 2.15 item 4; `io` follows at HT4): one file a kernel thread, `node-<epoch>-<thread>`, head `fero-node 3` (a reader refuses `fero-node 2` and older); `seed` stays the life's, from which every `HELLO`'s nonce is made as before; `first` is the number the thread's own rows start at (the life's first chain number under `one`, 1 under `group`); and four fields join after `key`: `held`, 1 when the journal held rows at boot and else 0 (which the first chain number told before); `thread`, the thread's number; `group`, the group its Node holds as `<resource id in 32 hex digits>:<group number>`, `none` for the front thread, whose Node holds no group, and `all` under `one`, whose one Node holds every group; and `threads`, `one` or `group`. No tape byte moves with it | N (fields), P (name) |

### 6.2 The file header and the boot record

Every binary file starts with the same header *(N: one rule, "a version on every file", READY section 3)*.

| # | Field | Bytes | Meaning | State |
|---|---|---|---|---|
| 1 | magic | 4: `F5 46 45 52` | Says "a fero v5 file" | N |
| 2 | file kind | `u8` | Section 11.4 | N |
| 3 | format version | `u16` | The layout's version. A reader refuses a version it cannot read | S (a version on every file), P (size) |
| 4 | reserved | `u8` | Zero | N |
| 5 | lease epoch | `u64` | The holder that wrote the file | S (field), P (size) |
| 6 | member id | `id16` | The disk incarnation. A file of another dir is refused. In words (slice 1b, spec/SHELL.md 2.5): 16 random bytes, drawn once, by the boot that finds no file in the dir, and written into every file after; every later boot reads it from the files and refuses a file with another. Nothing checks it against a peer until slice 2 (`disk-incarnation.2`) | S (field) |
| 7 | checksum | `crc` over fields 1 to 6 | | N |

The boot record is the header, then:

| # | Field | Bytes | Meaning | State |
|---|---|---|---|---|
| 1 | project | `text` | A dir of another project is refused `wrong-project` | S (field) |
| 2 | retired folder's epoch | `u64`, 0 for none | The folder the new holder renamed before it read it | S (field), P (encoding) |
| 3 | end | `u64` | A bound in the retired folder that this holder never reads past, named before it reads the folder. In words (slice 1b, spec/SHELL.md 2.5): the bytes of the folder's journal segments laid end to end in chain order, as they stood at the rename. With segments made at full size it is not where the rows end: that comes from the next folder's first chain number, as a segment's end comes from the next segment's name (`journal.4`). Whether `dir-lease.16`'s and `dir-lease.17`'s text says so is the owner's (spec/SHELL.md 7.3 item 9) | S (field), P (encoding) |
| 4 | peer id | `u64` | This copy's Raft id. *Slice 2's draft (HEAL 2.1, 3.1):* made from the member name and the disk id as section 2 draws it, so a wiped dir boots as a new peer. Slice 1 writes the member name's first 8 bytes here | P (question 5, closed for the dir) |
| 5 | checksum | `crc` over fields 1 to 4 | | N |

### 6.3 One journal row

Shape state: **draft**. Built in slice 1.

One journal per process holds every group's rows. Writes go through one stream in order. An fsync covers only bytes written before it began. Recovery walks the chain and stops at the first row that lacks the next number; it never skips a bad row to carry on *(checked: `journal.1`, `journal.2`, `journal.3`)*.

| # | Field | Bytes | Meaning | State |
|---|---|---|---|---|
| 1 | kind | `u8` | 1 an entry, 2 a term and vote, 3 a cut (section 11.5). *Slice 2's draft (HEAL 2.10, 2.12, 3.1):* 4 a repair, 5 an install (6.7) | S (three kinds), P (codes; 4 and 5, slice 2's) |
| 2 | reserved | 3 bytes | Zero | N |
| 3 | body length | `u32` | Bytes of the body | N |
| 4 | chain number | `u64` | One more than the row before it, for the whole journal. *Since the shell's step HT* (in words, spec/SHELL.md 2.15 item 3, "Journal rows, marks and restores"): the journal thread gives each row its number as it takes each kernel thread's rows, in the order they reach it, so the one chain spans every thread; the bytes do not move | S (field), P (size) |
| 5 | group | 18, as section 2 | Which group the row belongs to | S (field), P (encoding) |
| 6 | reserved | 2 bytes | Zero. It brings the header to 40 bytes | N |
| 7 | header checksum | `crc` | Over fields 1 to 6. For kinds 2 and 3 it also covers the body; for kind 1, the entry's index, term and type (17 bytes), but not the batch, which has its own. *Slice 2's draft:* for kind 1 of type 2, the whole body (26 bytes); for kind 4, the index and term (16 bytes) but not the batch; for kind 5, the whole body | S (its own small checksum), O question 14 for size and reach |
| 8 | body | by kind | Kind 1, an entry: its index `u64`, its term `u64` and its type `u8` (0 Raft's own empty entry, 1 a batch), then, for type 1, the batch whole as 5.3, with its own checksum. *Slice 2's draft (HEAL 3.3):* type 2, a member change, then its change as 7.4 draws it (9 bytes). Kind 2: 6.4. Kind 3: 6.5. Kinds 4 and 5: 6.7 | S (a batch with its own checksum), N (an entry's index, term and type) |

So every byte that boot, repair or the disk check trusts sits under a checksum *(checked: `batch-checksum`)*.

**An entry row** (a draft edit of slice 1b, spec/SHELL.md 3.1). Every entry Raft appends on a copy has a row of kind 1, Raft's own empty entry too, with the index and term Raft gave it. So boot reads each batch's index from its row, and needs no count of the group's rows since the last cut (question 4's journal half). The world's stand-in journal can then drop the index it keeps beside each row's bytes. `wire`'s journal rows, their golden files and the stand-in journal follow at step H3, the first that writes such a row (spec/SHELL.md 6); until then they read and write kind 1 as a batch alone, as built at the recorder's R4.

### 6.4 The body of a term and vote row

A term or a vote is never used before its own fsync *(checked: DESIGN-V5 4.1)*.

In words (a draft edit of slice 1b, spec/SHELL.md 2.3): a copy writes this row, a hard-state row, whenever Raft gives a hard state, so whenever its term, vote or commit changed. Only a row whose term or vote changed needs a flush before what rests on it goes out. A row that only moves the commit needs none, since a commit lost in a crash is learned again from the leader (the port's `must_sync`). No byte changes.

| # | Field | Bytes | Meaning | State |
|---|---|---|---|---|
| 1 | term | `u64` | The group's current term on this copy | S (field), P (size) |
| 2 | vote | `u64`, 0 for none | The peer id this copy voted for in that term | S (field), P (size) |
| 3 | commit | `u64` | The commit index, as etcd's stored state keeps it | O, question 14 |

### 6.5 The body of a cut row

A follower writes a cut before the entries that replace its tail. Boot replays cuts in order *(checked: `journal.7`, `journal.8`)*.

| # | Field | Bytes | Meaning | State |
|---|---|---|---|---|
| 1 | last offset kept | `u64` | The offset (5.3's numbering, field 5) of the last record in the group's log that the cut keeps, 0 when it keeps none. Everything after it in this group's log is gone | S (field), P (size) |
| 2 | last index kept | `u64` | The same place as a Raft index: the index of the last entry the cut keeps. Boot drops the group's entries above it (`journal.8`; spec/SHELL.md 2.5) | N (question 4, closed) |

### 6.6 A journal segment

| # | Field | Bytes | Meaning | State |
|---|---|---|---|---|
| 1 | file header | 6.2 | | N |
| 2 | first chain number | `u64` | The chain number of the first row. The name carries it too, and the next segment's name says where this one ends | S (end from the next name, `journal.4`), P (encoding) |
| 3 | from the reserve | `u8` | 1 when the segment was opened from the reserve, so data cannot ride in behind the row that opened it | S (`journal.14`, on in slice 2), P (encoding) |
| 4 | rows | 6.3, one after another | A torn or short row at the very end is cut at boot | S |

Segments are made ahead of use *(checked: LAYERS 1.2)*. Their size is question 15.

### 6.7 The bodies of a repair row and an install row

Shape state: **draft**, slice 2's (HEAL 2.10, 2.12, 3.1).

**A repair row** (kind 4). A repaired batch is a row of its own at the journal's end, since files are never cut in place (`dir-lease.18`). Boot takes it in place of the row of kind 1 that holds the same group, index and term, and reads the chain through it (`journal.8`); that bad row's taint (`journal.16`) does not apply. A repair row whose index and term name no entry row of its group is skipped as a whole row. *Draft (HEAL 2.12, G13's review):* boot matches a repair row against the group's log as it stands at that row's place in the journal, the rows before it taken; a repair row written after a cut or entry row that replaced its entry names no entry there and is skipped, though an earlier row held its index and term.

| # | Field | Bytes | Meaning | State |
|---|---|---|---|---|
| 1 | index | `u64` | The Raft index of the entry it replaces, from the bad row's head, never from the bad bytes (`par-repair.5`) | N |
| 2 | term | `u64` | That entry's term, from the same head | N |
| 3 | batch | 5.3, whole, with its own checksum | The good batch, as the peer's `REPAIRED` brought it and its checksum passed | N |

**An install row** (kind 5). Written and flushed before Node tells Raft the snapshot is stored. Boot reads it as "the group's log starts at this snapshot" (`raft-snapshot.9`).

| # | Field | Bytes | Meaning | State |
|---|---|---|---|---|
| 1 | index | `u64` | The snapshot's last index | N |
| 2 | term | `u64` | Its term | N |
| 3 | log kept | `u8` | 1 when the log after the snapshot is kept (it held the snapshot's last entry with the same index and term), 0 when the whole log goes. Any other value does not decode | N |

Both rows are copied into the group's segments as they are, like any other row.

### 6.8 A local snapshot's file

A snapshot file is the file header (6.2, file kind 4), then section 9 from its field 2 on. Its name says its incarnation and index (6.1).

### 6.9 A group segment

Shape state: **draft**, slice 2's (HEAL 2.10, 3.1; `journal.9`).

A group's own journal rows, copied as they are, out of journal rows a flush has covered, into the group's own file. Each new segment starts with the group's newest hard state row as of its first row, so a segment never needs an older one for its term and vote. Replaying a group's segments in order is the same as replaying its rows in the journal. A segment is written as a part file and renamed when whole (6.1), so it is never read short.

| # | Field | Bytes | Meaning | State |
|---|---|---|---|---|
| 1 | file header | 6.2, file kind 5 | | N |
| 2 | group | 18, as section 2 | Whose rows. Every row's own group field (6.3 field 5) must match it, or the file is refused | N |
| 3 | rows | 6.3, one after another | The group's rows of every kind in journal order: its hard state row first, then its entries, cuts, hard states, repairs and installs. Each keeps its journal chain number, the head's hard state row (a copy of an earlier row) that row's, so boot can tell which journal rows a segment covers | N |
| 4 | index | a `u32` an entry | For each Raft index from the first, the place, in bytes from the file's start, of the row that holds its entry in the log as it stands at the segment's end: a later entry row for an index, after a cut, or a repair row for it replaces an earlier one, and a cut drops what is above it. A cut row that would drop an entry below the first index is not copied here: it ends this segment and is the next one's first row after its hard state row. *Since G0's review:* an install row (6.7) ends the segment in the same way, whatever its log kept says: a far-behind learner's install can name an index far above the segment's last entry, which would leave a hole in this index. So no index here has a hole | N |
| 5 | entries | `u32` | How many places field 4 holds | N |
| 6 | first index | `u64` | The Raft index of field 4's first place, the `<first>` of the name: one more than the last index of the log below this segment's rows. That is the previous segment's last entry's index plus 1; after a cut row that ended the previous segment, the cut's last index kept plus 1; and after an install row, the snapshot's index plus 1 when the whole log went (log kept 0), or the last index the log kept plus 1 when it was kept (log kept 1). A copy's first segment starts at 1, or at the snapshot's index plus 1 when the copy was born from a snapshot. *Since G0's review.* A segment that holds no entry yet names it too, with field 5 at 0 | N |
| 7 | rows' end | `u64` | Where field 3 ends and field 4 starts | N |
| 8 | checksum | `crc` over fields 2 and 4 to 7 | The index's own check; each row keeps its own. Fields 5 to 8 are a fixed 24 bytes at the file's end, so a reader finds the index without walking the rows | N |

A group segment holds at most 4 GiB, by its `u32` places *(the builder's: a segment is cut long before it)*.

### 6.10 The resource id file

Shape state: **draft**, slice 2's (HEAL 2.3, 3.1). The file 6.1 names `resource-<name hash>-<epoch>`, written sealed (6.1, part file), and carried into each new life by a hard link (HEAL 1.3).

| # | Field | Bytes | Meaning | State |
|---|---|---|---|---|
| 1 | file header | 6.2, file kind 6 | | N |
| 2 | state | `u8` | 1 a candidate this dir drew and has not yet seen stored; 2 the resource's id, founded or adopted. Any other value does not decode | N |
| 3 | id | `id16` | The candidate, or the id | N |
| 4 | name | `text` | The resource's name. A file under the name's hash that holds another name is a collision of the hash, and the open is refused; that refusal's name is not drawn, since 11.7 has none that fits and names are the API's: it is the owner's (HEAL 7.3 item 9), and its number in 11.7 is drawn with it | N |
| 5 | checksum | `crc` over fields 2 to 4 | | N |

The project is the boot record's (6.2), so it is not repeated. A candidate becomes the id by the file written again, sealed: a part file renamed over it, never a write in place.

### 6.11 The bad marks and the unsure mark

Shape state: **draft**, slice 2's (HEAL 2.12, 3.1; `disk-incarnation.1`, `par-repair.6`).

**The bad marks** (`bad-<epoch>`). Rewritten sealed whole at each change, and unlinked once no mark is left. A mark is cleared only after the good batch is written and flushed.

| # | Field | Bytes | Meaning | State |
|---|---|---|---|---|
| 1 | file header | 6.2, file kind 7 | | N |
| 2 | group | 18, as section 2 | Whose marks | N |
| 3 | count | `varint` | How many marks, 1 or more | N |
| 4 | marks | for each, its index `u64` and its term `u64`, the index rising | Each bad batch, named as the row's head names it | N |
| 5 | checksum | `crc` over fields 2 to 4 | | N |

**The unsure mark** (`unsure-<epoch>`). The file header (6.2, file kind 8), the group (18, as section 2), and a `crc` over the group. Its being there is the mark; a file whose checksum fails is still the mark, since a copy that cannot tell must stay unsure. *Which copies, since G0's review* (HEAL 2.12 item 1): when the bad row at the journal's very end has a header whose own checksum passes, its group (6.3 field 5) names the one copy marked. When that checksum fails, the row names no group that can be trusted, and any copy may own it, so boot marks every group copy the dir holds, each in its own folder, made first if it is not there yet.

### 6.12 The store's id object

Shape state: **draft**, slice 2's (HEAL 2.3, 3.1; `store-calls.1`, `genesis-conditional-create.1`). On one box, the store is a folder, the `object` setting (`.fero/<project>/objects` by default). One file a name, `id-<name hash>`, the hash as 6.1's for the resource id file.

| # | Field | Bytes | Meaning | State |
|---|---|---|---|---|
| 1 | file header | 6.2, file kind 9, with the lease epoch and the member id of the dir that made it | Who stored it, for the operator; no reader refuses another dir's | N |
| 2 | project | `text` | The project. A file of another project is refused `wrong-project` | N |
| 3 | name | `text` | The resource's name. A file that holds another name is a collision of the hash, refused as 6.10's | N |
| 4 | id | `id16` | The resource's id | N |
| 5 | checksum | `crc` over fields 2 to 4 | | N |

The create is exclusive, as HEAL 2.3 asks, and the file is written whole before it is named, as HEAL 3.1 asks: the store thread writes it under a side name `id-<name hash>.<member id>.<epoch>.<n>`, flushes it, hard-links it onto `id-<name hash>` (which fails when the name is taken: the store then answers with the id stored there), unlinks the side name, and flushes the folder. So no reader ever finds the name with part of a file. *Since G0's review:* the side name carries the dir's member id (6.2 field 6, as 32 lowercase hex digits), as the lock's side files carry the pid, since the store folder is shared: two servers on one box with their own dirs, both at epoch 1, would otherwise write the same side file, and that is the very case the store exists for. `<n>` counts the store thread's creates in its life from 1. A side name a crash left behind is never read; the store thread of the dir it names unlinks its own side names of earlier epochs at its start.

Rules that depend on section 6: `journal`, `batch-checksum`, `dir-lease`, `disk-incarnation`, `par-repair`, `raft-term-vote`, `raft-log`, `raft-snapshot`, `input-recorder`, `genesis-conditional-create`, `store-calls`, `cluster-version`.

## 7. The wire

### 7.1 A frame

Shape state: **draft**. Built in slice 1, on plain TCP. TLS is timed from slice 1 and turned on with the door in slice 7. WebSocket comes with the browser client (question 28).

One link joins a pair of machines and serves every group and resource they share. A frame is sent at the end of the round that made it, and one frame carries the messages of every group the two share *(checked: DESIGN-V5 4.1; LAYERS 1.4)*. So a frame is a header and then one or more messages. *Since the shell's step HT* (in words, no byte; spec/SHELL.md 2.15 item 3, "Frames out"): on a client link this holds by the link thread's join, which writes the frames each kernel thread queued for the link as one frame while the body fits the cap, its header written again; on a member link a frame carries the messages of every group the sender's kernel thread holds that the two share, so one frame is one thread's.

| # | Field | Bytes | Meaning | State |
|---|---|---|---|---|
| 1 | magic | `u8`: `0xF5` | Says "a fero v5 frame" | N |
| 2 | protocol version | `u8` | The sender's protocol version, on every frame. 1 in slice 1 | S (`cluster-version.1`), P (size) |
| 3 | reserved | `u16` | Zero | N |
| 4 | body length | `u32` | Bytes of all the messages. A frame over its cap ends the link. A reader is given its cap by its caller; slice 1 gives 2^22 bytes, section 1's 4 MiB, the largest frame there is (a catch-up frame), and question 27 settles the exact counts of section 1's limits | P |
| 5 | header checksum | `crc` | One CRC over fields 1 to 4, then over each message's bytes in order, leaving out only the bytes of each batch (5.3) a message carries, which have their own checksum: the batches of an `APPEND`, and later of a `REPAIRED`. A `DELTA`'s records are not a batch, so it covers them (question 10) | S (the frame header has its own checksum), O question 10 for its reach |
| 6 | messages | 7.2, one after another | | S |

### 7.2 A message

| # | Field | Bytes | Meaning | State |
|---|---|---|---|---|
| 1 | verb | `u8` | Section 11.1 | S (20 verbs; slice 2's draft adds 7), P (codes) |
| 2 | flags | `u8` | By verb. A bit a verb does not name must be zero: a message with one does not decode (`links.3`). A `SUB` names none in slice 1; a `SNAP` names bits 0 to 3 (7.6 field 3) | P |
| 3 | length | `u32` | Bytes of the body. Fixed size, so it can be filled in last | P |
| 4 | body | by verb | Sections 7.3 to 7.6 | |

A receiver that meets a verb it does not know ends the link *(reasoned: fail closed, as v4's codec does)*. Raft verbs are taken only on links from members that passed the door; on a client link they end it *(checked: DESIGN-V5 4.1)*.

### 7.3 The link family (L0)

**`HELLO`**, once per link. It names no resource *(checked: LAYERS 7)*. Slice 1.

| # | Field | Bytes | Meaning | State |
|---|---|---|---|---|
| 1 | project | `text` | A peer of another project is refused `wrong-project` | S |
| 2 | protocol version | `u8` | The sender's version, as in every frame header | S |
| 3 | lowest version | `u8` | The oldest protocol the sender can still speak, for a roll | N |
| 4 | role | `u8` | 1 a member, 2 a client. *Slice 2's draft (HEAL 2.13, 3.2):* 3 a directory link, from a server or a client to a directory at a `rendezvous` address; such a link carries only the directory's verbs below and `PING`, and the directory's own `HELLO` on it has role 3 too (below) | N |
| 5 | member id | `id16`; zero from a client | Who is calling. In words (a draft edit of slice 1b, spec/SHELL.md 2.7): in slice 1 a member's `HELLO` carries its member name here, two FNV-1a 64 hashes over the project and the member's address in `hosts`, made as a resource's id is made from its project and its name; the first of the two is its Raft peer id. It is not the disk incarnation, which 6.2's field 6 calls the member id. A client's stays zero. No byte changes. *Slice 2's draft (HEAL 2.1):* the peer id is no longer its first half but section 2's, made from it and field 7 | N, question 5 |
| 6 | nonce | 16 random bytes, fresh for each link | What the door's proof covers, from both sides, so a proof cannot be replayed (`cluster-credentials.1`, `cluster-credentials.2`). Sent from slice 1, so the shape does not change when the door turns on in slice 7 | S (field), P (size) |
| 7 | disk id | `id16`; zero from a client and on a directory link from a client | *Slice 2's draft (HEAL 2.1, 3.2):* the sender's disk incarnation, 6.2 field 6, so a peer can make its peer id (section 2) and tell a wiped dir from the one it knew (`disk-incarnation.2`). In the bytes it comes after field 5 | N |
| 8 | code hashes | `varint` count, then 16 bytes each | *Slice 2's draft (HEAL 2.14, 3.2):* the code this machine can run (`meta-catalog.3`), checked when a machine joins and by healing. Count 0 from a client. What a hash covers is the owner's (HEAL 7.3 item 4), so only its size is drawn | N |
| 9 | fold versions | `varint` count, then each as section 8's fold version body: `data`'s schedule version `varint`, then fero's fold version `varint`; the pairs rising, by schedule version and then fold version | *Slice 2's draft, since G0's review (HEAL 2.14, 3.2):* the fold versions this machine's build can run (`fold-version.6`). A roll raises a group's fold version only once every copy in its config has said, by the `HELLO` of the life it runs now, that it can run it (HEAL 2.14, the format model's first finding). The resource versions it can speak are field 3's up to field 2's, so a raise of the resource's version (`cluster-version.2`) is counted from them in the same way. Count 0 from a client and on a directory link | N |

In the bytes, since slice 2's draft: fields 1 to 5, then 7, then 6, then 8, then 9.

**A directory link's `HELLO`s** (*since G0's review*, HEAL 2.13). A directory at a `rendezvous` address serves every project whose servers and clients share its box, so `wrong-project` does not apply on a link of role 3. The caller's `HELLO` names its project as on any link, and the directory keeps the link's project from it: every announcement, lookup and listing on that link is that project's. The directory's own `HELLO`, sent as it takes the link, has role 3, an empty project (a `text` of length 0), its protocol versions, a zero member id and disk id, a fresh nonce, and counts of 0 for code hashes and fold versions. An empty project is legal only there: a caller takes it only on a link it dialled to a `rendezvous` address, and any other `HELLO` on such a link ends it. The `rendezvous` listener takes only links of role 3, and a member port takes none: a `HELLO` of another role at the first, or of role 3 at the second, ends the link.

**`PING`**, when no other frame went that way for `ping.ms`. Any frame is a sign of life. Slice 1.

| # | Field | Bytes | Meaning | State |
|---|---|---|---|---|
| 1 | clock | `u64`, milliseconds since 1970 | The sender's clock, for writer time | S (field), P (size and unit) |
| 2 | says of itself | the message's flags (7.2 field 2), no body byte: bit 0 draining, bit 1 retiring. *Slice 2's draft (HEAL 2.1, 2.7, 2.11, 3.2):* bit 2 disk full, bit 3 drained | What the sender says of itself | S (field), P (encoding) |

**`DOOR`** carries the handshake's proofs: each side's proof covers both nonces the two `HELLO`s carried, so it cannot be replayed or sent back *(checked: `cluster-credentials.1`, `cluster-credentials.2`)*. The nonces ride `HELLO`, not `DOOR`, as in v4's door, which saves a round trip on every new link. **`DIAG`** serves the debugger. Both are built in slice 7. Their other fields are O (question 28).

**The directory's verbs** *(slice 2's draft, HEAL 2.13, 3.2; `soft-directory.1` to `.13`)*. They ride a member's link to a directory and a client's link to a `rendezvous` address, both of role 3, and no other link: met elsewhere, the link ends. The project is the link's, from its `HELLO`, so no message names it. Their flags are zero. A kind byte other than those named does not decode.

| Verb | Fields | State |
|---|---|---|
| `ANNOUNCE` | kind `u8`. Kind 1, a resource held: its name `text`, its id `id16`, the address to dial for it `text`. Kind 2, the sender as a machine: its peer id `u64`, its member address `text`, the copies it holds `varint`, its room `u8` (the share of its disk free, in 256ths), its code hashes as `HELLO` field 8. Sent again on every new link to a directory (`.3`); a second kind 2 on one link replaces the first | N |
| `WITHDRAW` | kind `u8`. Kind 1: the name `text` of a resource no longer held (`.5`). Kind 2: the machine itself, no more | N |
| `LOOKUP` | a lookup number `varint`, the asker's, echoed by the answer; kind `u8`. Kind 1: a resource's name `text`. Kind 2: the machines, no more | N |
| `LISTING` | the lookup number `varint`; kind `u8`, as the lookup's; a `varint` count; then for kind 1 each address `text`, and for kind 2 each machine as `ANNOUNCE`'s kind 2 body. A count of 0 is "none found" (`.10` asks again after a growing delay) | N |

**`HINT`** *(slice 2's draft, HEAL 2.6, 3.2; `planner-hints.1` to `.6`)*, a planner hint a server routes to the leaders of the groups it names. It rides member links only. Its flags are zero.

| # | Field | Bytes | Meaning | State |
|---|---|---|---|---|
| 1 | kind | `u8` | 1 gone, 2 lead, 3 place. Any other does not decode | N |
| 2 | resource | `id16` | Whose groups | N |
| 3 | groups | `varint` count, then a `u16` each, rising | The groups it names, 1 or more | N |
| 4 | machines | `varint` count, then a peer id `u64` each | Gone and lead name exactly one; place names one or more, in placement order | N |

Rules that depend on it: `link-pings`, `writer-time`, `cluster-version`, `fold-version`, `cluster-credentials`, `soft-directory`, `planner-hints`.

### 7.4 The Raft family (L1)

Every Raft message starts with the same fields. They are the ported Raft's message, which is etcd's *(checked: BUILD 3.3, P1)*. The field list is etcd's; the bytes are this page's. A Raft term or log index at or above 2^62 is not legal in a peer's frame: the frame does not decode (`links.7`, V5-29).

| # | Field | Bytes | Meaning | State |
|---|---|---|---|---|
| 1 | group | 18, as section 2 | Which group | S (every Raft verb carries its group), P (encoding) |
| 2 | from | `u64` | The sender's peer id | S (etcd), question 5 |
| 3 | to | `u64` | The receiver's peer id | S (etcd), question 5 |
| 4 | term | `u64` | The sender's term | S (etcd), P (size) |
| 5 | incarnation | `varint` | *Slice 2's draft (HEAL 2.15, 3.3):* the group's incarnation (section 2) as the sender holds it. A message of an incarnation below the receiver's is dropped, never stepped: a copy of an earlier life of a recovered group cannot vote in or append to the new one (`meta-directory.2`). *Since G0's review:* one of an incarnation above the receiver's is not stepped either: the receiving copy stops and comes back as a new copy, as `meta-directory.3` has it for the home log (HEAL 2.15). Slice 1 sends 0. In the bytes it comes after field 1 | N |

In the bytes, since slice 2's draft: fields 1, 5, 2, 3, 4. The peer ids in fields 2 and 3 are section 2's (question 5, closed for them).

Then, by verb:

| Verb | Slice | Fields after the common four | State |
|---|---|---|---|
| `VOTE` | 1 | last log term `u64`; last log index `u64`. Flag bit 0: this is a pre-vote. Flag bit 1: sent for a leader transfer | S (pre-vote is a `VOTE` with a flag), P (bytes) |
| `VOTED` | 1 | Flag bit 0: answers a pre-vote. Flag bit 1: refused | S (etcd), P (bytes) |
| `APPEND` | 1 | previous log term `u64`; previous log index `u64`; commit `u64`; a `varint` count of entries; each entry its term `u64` and its type `u8` (0 Raft's own empty entry, 1 a batch, 2 a member change, as 6.3), and for type 1 its batch exactly as 5.3; *slice 2's draft (HEAL 3.3)*, for type 2 its change: the change's kind `u8` (etcd's numbers: 0 add a voter, which is how a learner is promoted, 1 remove, 3 add a learner; 2, etcd's update, does not decode) and the peer id `u64` it names. An entry's index is the previous index plus its place, counted from 1. Flag bit 0: a heartbeat, with no entry. Flag bit 1: a batch here holds a `replicated` write (built second). Flag bit 3: asks for a read index (etcd's `MsgReadIndex`), with no entry. Flag bit 4: a context follows the verb's fields: a `varint` length, then its bytes (a heartbeat's, and a read index's) | S (carries a batch with its one checksum; the `replicated` flag, LAYERS 7), P (entries, and bits 0, 3 and 4; question 11) |
| `APPENDED` | 1 | index `u64`; hint index `u64`; hint term `u64`. Flag bit 0: refused. Flag bit 1: answers a heartbeat. Flag bit 2: an early report, "handed to the operating system" (built second). Flag bit 3: gives a read index, the index in its index field (etcd's `MsgReadIndexResp`). Flag bit 4: a context follows the verb's fields: a `varint` length, then its bytes (a heartbeat's answer's, and a read index's). *Slice 2's draft (HEAL 2.8, 3.3):* flag bit 5: the sender's main thread is not healthy (`watchdog.3`), on any answer; Raft's own fields are unchanged | S (etcd), P (bits 3, 4 and 5; question 11), O question 11 for the early report |
| `SNAPSHOT` | 2 | *Slice 2's draft (HEAL 2.10, 3.3):* one chunk a message. Flag bit 0: the first chunk, with the head before it: the snapshot's last index `u64` and term `u64`, the members at that index as section 9 field 5, and the size in bytes `u64` of what the chunks carry. Flag bit 1: the last chunk. Then each chunk: its place `u64` in what the chunks carry, and its bytes as `bytes`, at most 64 KiB. The chunks carry the snapshot file from section 9's field 2 on; the receiver writes its own file header (6.2) before them, in a part file (6.1). *The chunks' order, since G0's review:* their places rise, the first chunk's is 0 and each later one's is where the last ended, and the last chunk ends at the head's size. A chunk that does not start where the last ended, a later chunk with no part file open for its group, or a last chunk that does not end at the size, makes the receiver unlink its part file, if it has one, and step nothing into Raft, as when the whole file's checksums fail (HEAL 2.10); it sends no answer. The leader, told the send ended, probes again, its next append is refused, and it sends the snapshot again, as Raft does after any send *(reasoned)*. A first chunk for a group while a part file for it is still open unlinks that part file and starts a new one: the sender gave up on its last send, or a new leader sends its own. It takes the old one's place, so it is never counted a third snapshot. Flag bit 2, sent back by the receiver with no head and no chunk: it refuses a third snapshot at a time (`healing-self.18`); the answer's name is the owner's (HEAL 7.3 item 9) | P (question 22, closed for the verb) |
| `TIMEOUT-NOW` | 1 | None. It serves hand-overs, the hand-back and lead hints. In slice 1 it serves only a leadership transfer that a test setting starts (a draft edit of slice 1b, spec/SHELL.md 2.6 and 3.2; its rules, `raft-leader-transfer.3` and `.4`, were slice 1's already). *Slice 2's draft (HEAL 2.6, 3.3):* flag bit 0: a hand-back's (`handback.3`, `.4`). A hand-over's or a hint's has it clear and is taken as before; a hand-back's is dropped by a group's thread that holds no place for its group. The preferred member's ask to its leader that comes before a hand-back (HEAL 2.6) is `TRANSFER`, below | S (LAYERS 7), P (bit 0, slice 2's) |
| `QUIET` | 2 | *Slice 2's draft (HEAL 2.9, 3.3):* a kind `u8`, then by kind. 1 "quiet at i" (`quiet-groups.3`): index `u64`. 2 a follower's ask to wake the group (`.4`): nothing more. 3 the log's end of the header's group on the sender, sent for each group two servers share when a link comes back (`.7`): last index `u64` and its term `u64`. Any other kind does not decode | P (question 11, closed for it) |
| `REPAIR` | 2 | *Slice 2's draft (HEAL 2.12, 3.3):* the bad batch's index `u64` and term `u64`, from its row's head, never from the bad bytes (`par-repair.5`) | P (question 11, closed for it) |
| `REPAIRED` | 2 | *Slice 2's draft (HEAL 2.12, 3.3):* the index `u64` and term `u64` the `REPAIR` named, then the batch exactly as 5.3. A copy keeps it only if the term is the one its row's head names and the batch's checksum passes. A peer that cannot answer sends nothing; the asker asks another | P (question 11, closed for it) |
| `TRANSFER` | 2 | *Slice 2's draft, since G0's review (HEAL 2.6, 3.3):* none. A voter's ask to its group's leader for the group's leadership, the hand-back's ask (`handback.1`): etcd's `MsgTransferLeader` as a follower forwards it to its leader, field 2 the asker, who is the one to lead. Its flags are zero. The preferred member's thread sends it only while it holds a place under the hand-back's cap (HEAL 2.5). The leader takes it as HEAL 2.6 says, only from a voter and never from one that says draining or retiring, and answers by a transfer, whose `TIMEOUT-NOW` carries bit 0; it sends no other answer, so an ask it does not take is dropped | N |
| `LEAVE` | 2 | *Slice 2's draft, since G0's review (HEAL 2.7, 3.3):* a kind `u8`, then by kind. 1, the ask: from a leaver to its group's leader, "may I go?" (`clean-stop.2`), nothing more; sent again while it waits. 2, the yes: from the leader to the leaver, the index `u64` HEAL 2.7 item 1 names. The leaver goes only while its own copy holds no entry past that index, and else drops the yes and asks again. The leader sends no "no": an ask it cannot answer yes waits unanswered (HEAL 2.7 item 2). Any other kind does not decode. Its flags are zero | N |

An `APPEND` is written as a small header and then the batch's own bytes, untouched *(checked: LAYERS 1.4)*. Since slice 1b's draft edit each entry's term and type come before its batch; they are not batch bytes, so the frame's checksum covers them (7.1 field 5). `wire`'s Raft verbs and their golden files are built at step H4a (spec/SHELL.md 3.2, "As built at H4a"), with three draft edits in words. A reader finds the batches the frame's checksum leaves out by walking each `APPEND`'s fields, each batch by its own length; where an `APPEND` cannot be walked so, the checksum covers the rest of that message, so it is still checked before the messages are read. A context (flag bit 4) goes only with a heartbeat or a read index, or their answers, and holds at least one byte: no context is bit 4 clear. Refused (`APPENDED`'s bit 0) goes only on a plain answer. No byte of a legal message changes.

Rules that depend on it: `raft-log`, `raft-term-vote`, `raft-commit`, `raft-config`, `raft-prevote-checkquorum`, `raft-leader-transfer`, `raft-readindex`, `raft-snapshot`, `learners`, `quiet-groups`, `handback`, `clean-stop`, `par-repair`, `ack-stages` (later), `bulk-rate-cap`.

### 7.5 The ask family (L2 to L4)

**`ASK`** carries everything that asks a member to do something: a write, a call, an `alter`, a recover, a hint *(checked: LAYERS 7)*. Slice 1 builds the write and one call.

| # | Field | Bytes | Meaning | State |
|---|---|---|---|---|
| 1 | ask number | `varint` | This link's count of its asks. The answer names it. An answer is taken only on the link its ask went out on. *Since the shell's step HT* (a draft edit of slice 1b, the builder's, spec/SHELL.md 2.15 item 3, "Relays and forwards"): on a member link a forward's number is its kernel thread's number times 2^40, plus that thread's count of its forwards on the link from 1, so the link thread routes the answer by the bits from 40; a value of this field, not a new field, and on member links only. A client's numbers do not move | S (rule), N (field) |
| 2 | ask kind | `u8` | 1 a write, 2 a call, 3 an `alter`, 4 a recover, 5 a hint. A hint asks only for the resource check's answer: it carries field 4, and fields 3, 6, 7, 10, 13 and 19 are 0. *Slice 2's draft, since G0's review (HEAL 2.2, 3.2):* 6 a system record, a group leader's group record sent to its home group (`meta-directory.1`); see below | S (the kinds), P (codes; 6, slice 2's) |
| 3 | resource id | `id16`; zero on a client's first contact | Which resource | S (field), P (encoding) |
| 4 | resource check | when flag bit 0 is set: resource name `text`, protocol version `u8`, home group incarnation `varint`, 0 on a first contact | Rides a resource's first `ASK` on a link: a hint (kind 5) before a first `SUB`, or the first write. In slice 1 it never rides a `SUB` (7.6 field 2). A check that fails (a name not held, a version not spoken, another incarnation) is answered `wrong-cluster` with flag bit 1 clear, and the ask goes no further. In slice 1, with one version and no incarnation raised, only a test script fails one *(reasoned)* | S (a reading of LAYERS 7; question 26, closed for slice 1) |
| 5 | stream | `u64` | The writer's stream (`stream-numbers.1`): the id of the session that made the ask, a client's or a server life's own, of a run's stream (`stream-numbers.15`), or of a deriver reader's stream, bit 63 set, as 5.2 field 5. With the slot of the ask's partition (section 2) it names one stream. The same on every copy. A root call has no partition, so no slot and no stream: it carries its session's id here and 0 in fields 6, 7 and 10 | S (field: V5-30, `stream-numbers.1`), P (size, as 5.2 field 5; question 9, closed for the ask), O question 5 (who makes a session's id) |
| 6 | number | `varint` | The ask's number in its stream, a write's or a call's: rising in the order the writer makes them (`stream-numbers.1`, `stream-numbers.2`), from 1 on a session's or a run's stream. A deriver's numbers are its marks (5.2 field 6), so they skip. The same on every copy, so the leader knows a resend as a repeat (`stream-numbers.7`, `stream-numbers.8`). The leader copies it into the record (5.2 field 6) | S (field, `stream-numbers.2`), P (encoding; question 9, closed for the ask) |
| 7 | floor | `varint` | The writer's lowest number in this stream not yet answered, so at most field 6 (`stream-numbers.9`). Worked out again for each copy, so a later copy may carry a higher floor. The leader copies the taken copy's floor into the record (5.2 field 7) | S (field, `stream-numbers.9`), P (encoding; question 9, closed for the ask) |
| 8 | copy number | `varint` | 0 for a first send, then 1, 2, … The client takes only the answer to its latest copy | S (field), P (0 means "not sent before") |
| 19 | call id | `varint` | The writer's count of its attempts under field 5's id in its life, from 1 (section 2): with field 5 it names one attempt, a call on a whole resource too. The same on every copy. 0 on a hint, and only there (*since slice 2's draft*, on a hint and a system record): a write's or a call's call id of 0 does not decode, nor a hint's of any other value, each refused with field 13's count, before any write's key; a refusal met earlier in the ask, such as a hint's flags or a stage not 0 (field 11, refused as it is read), is the one given. The leader does not judge it; the tape keeps it with the frame (10.4), so a `FeroError`'s text names what a server's trace holds. It sits here, after field 8, in the table's order; field numbers are never moved or reused | S (field, V5-49 item 2), P (encoding) |
| 9 | time left | `varint`, milliseconds | The attempt's budget. Every hop takes off the time it held it | S (field), P (encoding) |
| 10 | number before | `varint` | The last number below field 6 that this writer made in this stream and that was neither refused outside the log (a first send's refusal leaves no record, `client-sessions.7`, but a marked write's refusal on the row does, `srchi-marks.6`: V5-49 item 5; a resend's refusal is logged, `bad-shape` below bytes among them since V5-50) nor a call answered `unknown` (`stream-numbers.2`, `stream-numbers.14`; a write so answered goes again with the same number, so its number stays: V5-49 item 6). 0 before the writer's first ask to this slot in its life (`stream-numbers.3`). Worked out again for each copy, since a number can drop out between copies. The leader takes the ask only if the stream's high mark is at or above it and below field 6 (`stream-numbers.4`), and refuses `gap` when it is above the mark (`stream-numbers.6`), so writes sent together commit in the order made. Judged at the leader and not logged (5.2) | S (field, `stream-numbers.2`), P (encoding; question 9, closed for the ask) |
| 11 | stage wanted | `u8` | Section 11.6. Built second; 0 in the first step | S (field), P (encoding) |
| 12 | path | as a key, 5.1 field 2, two lists; both counts 0 for a root call, a write and a hint | For a call, the lens's path. The leader refuses a path the method did not declare, `bad-path` | S (field), P (encoding) |
| 13 | count | `varint` | How many writes follow. They share one partition, or the ask is refused `cross-partition`. *Since slice 4's batches* (spec/SURFACE.md 5.8): 2 or more is a batch, judged as one, all or none (`writer-judging.6`); none of its writes is marked (bit 6) and none is a bare mark (`srchi-marks.15`), each refused by name | P; N (a batch, drafted at slice 4's batches) |
| 14 | per write: the change | a kind byte as 5.2 field 2, then the change as 5.1 (its key as two lists). With bit 7 set, a more-flags byte follows the kind byte at once, as a record's does (5.2 field 3). *Since slice 4's step A2* its bit 5 says an op follows the guard (field 16); its other bits are refused until their fields are drawn (bits 1 and 2 at slice 4's A3, section 0's open fields), and a more-flags byte of 0 is refused, so a write has one form. *Since slice 4's A3* (spec/SURFACE.md 5.13 pick 8) its bit 0 says the write's ttl follows the guard (field 20). Bit 5 is the ask's alone: a record holds an op's result, never the op (`writer-judging.4`), so a record's bits 5 and 6 stay free. *Since slice 4's merges and rooms* (spec/SURFACE.md 5.9) its bit 6 says the write is a room's (below, "A room write"), the ask's alone as bit 5 is; a more-flags byte is exactly bit 5 or exactly bit 6, and any other byte, bits 5 and 6 together among them, is refused `BadKind`, so a write still has one form. Since A3 the legal bytes are 0x01 (a ttl), 0x20 (an op), 0x21 (an op and a ttl) and 0x40 (a room write); any other, 0x41 among them, is `BadKind`. Its record kind is 0, a data change, with bit 6 set for a marked write (field 5's bit 63); or 2, a bare mark, with bit 6 set, then the output slot as a `u16`, and no key, change or field 15: a bare mark has no guard. *Slice 2's draft, since G0's review:* or 4, a system record, in an ask of kind 6 and only there, with bits 5 to 7 clear, then the body code `u8` and the body as section 8 draws them, and no key, change or field 15 | What to change. The change's bytes are a record's field 11 as they stand, so the leader copies them into the record once (`crates/kernel/DESIGN.md` 5.5, CP2) | S (field), P (encoding: this page's two lists, question 34) |
| 15 | per write: guard | `u8` kind, then its operand: 0 none; 1 `version`, a position; 2 `equals`, a value; 3 `absent`; 4 `present`; 5 `lock`, the lock's name as `text`, then its token as a position; 6 `expired`, no operand | Judged at the leader. A failed guard answers `conflict`, and a stale lock token `fenced`. Slice 1 judges `version` and refuses the other five by name until slice 4. A guard code the leader does not know is a frame that does not decode (`links.3`), never a write taken unguarded | S (the six conditions, `judged-writes.1`), P (codes) |
| 16 | per write: op | with more-flags bit 5 only, after field 15: a `u8` kind, 1 add, 2 max, 3 min, 4 add with bounds, 5 merge (drawn at slice 4's batches, spec/SURFACE.md 5.8 pick 13, and built at its merges' step, 5.9: its operand an object, one field record a key on a row there that is an object, the whole row on a row not there, `field-records.1`; the bytes are any op's, so the read takes kind 5 as it takes 1 to 3, and the judge leaves out an operand that is not an object with a key); 6 `touch` (drawn at slice 4's A3, spec/SURFACE.md 5.13 picks 7 and 8: no operand; the change an update of a whole row with no `at` and the value `undefined`, in an ask of count 1, else `BadOp`; the leader logs the row's value at the log end with a new end); any other kind, 7 and up or 0, refused `BadOp`; for 4, a `u8` that says which bounds follow, bit 0 `min`, bit 1 `max` (0, or any other bit, refused), then each bound as a value (section 4), `min` first | The leader computes the op on the field's or the row's value at the log end and logs the result as a plain set, an update of the same key (`judged-writes.2`, `writer-judging.4`); the done answer carries the result in field 10. The operand is the change's value (field 14, an update, with no `at`), so it is not written twice. The bytes say nothing of the operand's kind: the leader judges it (slice 4's A2 takes numbers, for each kind) | N (drafted at slice 4's A2, spec/SURFACE.md 5.6; question 20) |
| 17 | not used | | Was a write's mark, as 5.2 fields 8 to 10. A marked write is now bit 6 of its kind byte with the ask's stream and number (fields 5 and 6). The number is not reused | dropped |
| 18 | call: method and argument | `text`, then a value | For ask kind 2 | S (field), P (encoding) |
| 20 | per write: ttl | with more-flags bit 0 only, after field 15 and before field 16: a `varint`, milliseconds, 1 to 2^53 − 1 (0, or 2^53 and more, refused `BadTtl`) | The row's time to live. The leader stamps the end, its writer time at its last seal plus the ttl, into the record's field 12 (5.2; `writer-time.4`; spec/SURFACE.md 5.13 pick 1). On an update of a whole row, a touch among them; a ttl on a remove, an insert or with `at` is refused `BadTtl`. A field write may carry one, and the leader refuses it `field-ttl` (`field-records.2`). It sits after field 18 in the table; field numbers are never moved or reused | N (drafted at slice 4's A3) |

**The ask's order and flags** (a draft, for slice 1's codec). The fields come in the table's order. Fields 1 to 3, 5 to 8, 19 and 9 to 13 are in every ask, in that order; field 4 only with flag bit 0. Then field 13's writes, each field 14 then field 15, then field 20 when the write's more-flags bit 0 is set (since slice 4's A3), then field 16 when its bit 5 is set (17 is dropped); then field 18, for a call. A write (kind 1) has a count of 1 in slice 1, and from slice 4's batches 1 or more (field 13), a call (kind 2) and a hint (kind 5) a count of 0. Kinds 3 and 4 have no fields drawn yet, so a slice 1 reader does not decode them; kind 4's are drawn at HEAL's G14 (HEAL 7.2 item 12).

**A system record ask** (kind 6; *slice 2's draft, since G0's review*, HEAL 2.2 and 3.2). A group's leader sends its group record to the home group by it, as an own ask of call 1's kind (HEAL 2.2), routed as a server's own ask is: to the home group's leader, in its own process or forwarded on a member link. Fields 5 to 8, 10 and 19 are 0, field 4 is absent, field 11 is 0 and field 12's counts are 0; field 3 names the resource, field 9 is its time left as any ask's, and field 13 is 1, one field 14 of record kind 4. In slice 2 its body code is 2, the group record, and any other does not decode. It is routed to the resource's home group, group 0, never by a slot. It is taken only from a member link or from the server's own Node: on a client link it is refused `forbidden`, as an outside ask in stream 0 is. The home group's leader appends the record to its next batch as 5.2 draws a system record (section 8) and answers `done` once that batch commits, with no version, or `no-leader`, `moved` or `retry` as any ask. The apply makes a record sent again, or one that comes late, change nothing (HEAL 2.2), so the sender never needs the answer: it keeps comparing (`meta-directory.1`). Flag bit 0, the resource check, is refused `BadFlags`, since field 4 is absent; so is bit 1, kept for the trace context of slice 7: its flags are 0.


**The ask's numbers** (fields 5, 6, 7 and 10; question 9, closed for slice 1). An ask other than a root call is one step of one stream: one write or one call, with one number. The four fields are always present, each at its place in the table's order: field 5 a `u64`, least significant byte first, and fields 6, 7 and 10 each a shortest-form `varint` (section 1). They are the four numbers the leader-path model's ask carries, `stream`, `number`, `floor` and `before` *(checked: `crates/sim/src/lead.rs`, `Ask`)*. How an ask of more than one write (field 13 above 1) takes its numbers was not drafted in slice 1, whose kernel left such an ask out. *Drafted at slice 4's batches* (spec/SURFACE.md 5.8 pick 1): it takes one number, the ask's. Every record of it carries field 5's stream, field 6's number and field 7's floor, its stream's mark moves once, at the batch, and its kept answer is its last write's, so a resend is one repeat.

**A room write** (drawn at slice 4's merges' and rooms' step, spec/SURFACE.md 5.9; `room-write.1`). An ask of kind 1 and count 1 (field 13), one write whose kind byte has bit 7 set and whose more-flags byte is exactly bit 6 (0x40). `room.set(rows)` is change type 0, an update: its row key the room's one step, no field path, no `at`, and its value an object (section 4), each own key a row's key, in the order the bytes hold them, and its value the row. `room.remove()` is change type 2, a remove of the room's one step, no field path, no `at`. The guard is kind 0, none, and no field 16 follows. So its bytes are a plain write's with the more-flags byte between, and nothing new is drawn after the guard. The leader reads the room's rows at the log end and logs a plain row record a row (5.2), so no record carries bit 6. The strict read refuses by name: a room write not in that form is `BadRoom` (a row key of more steps than one, where one of no step is `EmptyKey` as any write's is, a field path, `at` or an insert, an update whose value is not an object, a guard other than none, a room write in an ask of count above 1, or a hand-in's change that is a room write, 10.2); a marked room write is `BadMark` (`srchi-marks.15`). A room write's value is one value, so its rows nest at most 59 deep, the object of the rows counting one of section 4's 60. No new field in the answer: a room write taken is answered done with its last record's version (field 4).

A deriver's bump and the admin asks take their fields in their own slices (O). So does the W3C trace context OPS-11(b) wants on every ask: it takes flag bit 1 when slice 7 drafts it.

**`ANSWER`**.

| # | Field | Bytes | Meaning | State |
|---|---|---|---|---|
| 1 | ask number | `varint` | Which ask this answers | S (rule), N (field) |
| 2 | stage | `u8` | Section 11.6: received, replicated, or the committed result | S (LAYERS 7), P (codes) |
| 3 | code | `u8` | 0 for done, else a refusal code of section 11.7. The code says which fields follow, so it is must-understand (11.11): a code that is neither 0 nor one of 11.7's does not decode | S (names), O question 19 |
| 4 | version | a position, 3.1; with flag bit 3 | The row's version at this write: on a done answer to a write, but for a skipped one and a bare mark's | S (`ack.version`, V5-13), P (encoding) |
| 5 | skipped | flag bit 0 | A write at or below its stream's high mark whose answer is no longer kept: handled before, not applied | S (`stream-numbers.8`), P (encoding) |
| 6 | retry after | `varint` milliseconds; with `no-leader`, `moved`, `retry` and the "not now" codes (70 to 89), and only with them | When to try again; 0 for at once | S (field), P (encoding) |
| 7 | where | `text`, an address; with `moved`, and only with it | The server to ask instead | S (field), P (encoding) |
| 8 | current | a position; with `conflict` and `fenced`, and only with them | The version or token the leader holds | S (field), P (encoding) |
| 9 | reason | `text`; with `rule`, `invalid`, `schema`, `threw`, and only with them | The author's own words | S (field), P (encoding) |
| 10 | result | a value; with flag bit 2, on a done answer to a call or to an op (7.5 field 16, since slice 4's A2), or to a batch (7.5 field 13 above 1, since slice 4's batches) | What the method returned, or the value the op made. For a batch, an array with one entry a write, in its order, each an array of the write's version as bytes, as field 4 writes a version, and, for an op, its result; field 4 is then the last write's version. A repeat, answered from its kept answer, carries field 4 alone (spec/SURFACE.md 5.8 pick 2) | S (field), question 2 |
| 11 | method table version | `varint`, in every answer; 0 until `methods.6` (slice 4) | A newer number tells the client to fetch the table again | S (a reading of LAYERS 7), O question 26 |
| 12 | resource check answer | when flag bit 1 is set, in order: (1) the resource id `id16`; (2) the protocol version `u8`; (3) the home group's incarnation `varint`; (4) the method table: a `varint` count, 0 until `methods.6` (slice 4); (5) the layout: a `varint` count of runs, each a slot table run as section 8 draws it: first slot `u16`, length `varint`, group number `u16`, then the slot's version as four zero bytes until question 13 settles it; (6) the groups: a `varint` count, each as section 8's group record: group number `u16`, incarnation `varint`, a `varint` count of members, each its peer id `u64`, member id `id16` and address `text`; then the leader hint, a member index `u8`, 255 for none. The layout is the whole map, in one legal form: its runs start at slot 0, each where the last ended, and end at exactly 4,096; two touching runs never name one group; and every run's group is in (6), whose group numbers rise strictly. It names the home group's slots too, though section 2 says the home group is 0, since a map that could name them or leave them out would have two forms for one meaning. In each group, the members rise strictly by peer id, so a group has one form and its leader hint one index | Answers field 4 of the ask, on the answer to a hint or to a write that carried the check, whatever the write's code but `wrong-cluster`. Slice 1 has no home log records (section 8), so the answer carries the layout. About 250 bytes for two groups of three *(arithmetic, 8-byte addresses)*, once a link a resource. It stays after slice 2 (BUILD 3.2 guard 2). *Slice 2's draft (HEAL 2.2, 3.2), no byte moves:* a group's members in (6) are its voters and learners, each with its member name and address from the home log's members record (section 8); the placement and the preferred member are not sent, and (6) keeps its form as drawn here though section 8's group record in the log names its members by peer id alone | N (slice 1's form; question 26, closed for slice 1) |
| 13 | home incarnation | `varint`; with `wrong-cluster`, and only with it | *Slice 2's draft (HEAL 2.15, 3.2):* the incarnation of the answering server's home group for the checked name, 0 when it holds no copy, so a client holding an older incarnation learns the resource was recovered | N |

**The answer's flags and order** (a draft, for slice 1's codec). The bytes say which fields follow, so a reader needs no memory of the ask. Bit 0: skipped (field 5). Bit 1: the resource check's answer follows (field 12). Bit 2: a result follows (field 10). Bit 3: a version follows (field 4). Fields 1 to 3 and 11 are in every answer; the others follow in the table's order when their bit or code says so. One legal form: bits 0, 2 and 3 only with code 0; bit 0 with bit 3 clear; bits 2 and 3 both only on an op's done answer, which names its version and its result (since slice 4's A2), and a reader cannot tell an op's answer from a call's, so it takes both bits on any done answer; bit 1 never with `wrong-cluster`, since a failed check is answered with it clear; *since slice 2's draft,* field 13 instead. A check that passed puts field 12 on the ask's answer whatever its code: a write that carried the check and met `conflict` still tells the client the layout.

Rules that depend on it: `stream-numbers`, `client-sessions`, `caller-keys`, `writer-judging`, `slot-table`, `route-smart`, `route-forward`, `srchi-marks`, `fence-tokens`, `ack-stages` (later), `cluster-version`, `soft-directory`, `restore-mark` (later).

### 7.6 The flow family (L3)

Slice 1 builds three selectors: the whole resource, one partition (since V5-49 item 3) and a one-time read. A state link resumes from the ring; a log reader in the server's own process resumes from the ring or, below its floor, from the group's log (since V5-49 item 4). Fan-out sends committed bytes from the log to links inside Rust, many records per socket write *(checked: BUILD 2.2, 3.4)*.

**`SUB`**.

| # | Field | Bytes | Meaning | State |
|---|---|---|---|---|
| 1 | sub number | `varint` | This link's count of its subscriptions. Later frames name it | N |
| 2 | resource id | `id16` | Which resource. In slice 1 no resource check rides a `SUB`: a hint `ASK` goes first on a new link (7.5 field 4), and a `SUB` with a flag bit set does not decode (`links.3`) | S (field) |
| 3 | selector kind | `u8` | Section 11.8: the whole resource, a partition, and later kinds | S (the kinds), P (codes) |
| 4 | mode | `u8` | 1 `state`: a picture, then changes. 2 `log`: records from a place. In slice 1, mode 2 comes only from a reader in the server's own process (10.1 call 3), with selector 1; over a link it is slice 4's. Selectors 2 and 3 are state mode alone in slice 1: a `SUB` naming either with mode 2 does not decode. A place below the ring's floor is read from the group's log (V5-49 item 4); only a place the log no longer holds ends `expired` | S (a mode), P (codes) |
| 5 | group number | `u16` | Which group's part of the resource this link serves | N, question 6 |
| 6 | cursor | as 3.3 fields 4 to 6 | Where the reader is. Empty for "from now". For a partition (kind 2), it names the partition's slot alone: a cursor of two or more slots does not decode, refused as the cursor is read, before field 7's key. A slot that is not the key's slot decodes; the server ends that `SUB` `bad-cursor`, as a one-time read of a partition not the group's | S |
| 7 | selector body | by kind: for kinds 2 and 3, a partition's key as 5.1's row-key list of exactly one step, the partition (`record-key.1`): a count of 1, then the step; later, a view's method and argument, a page, a scan's pin | | S (partition), O for the later kinds |

**`SNAP`**, a picture: the rows at one place. It names its format and holds rows as key, version and bytes, never a dump of one engine's objects (V5-21 item 1). The subscriber clears its view, puts in the rows, then sets its cursor *(checked: `subscribe.11`, `subscribe.12`, `subscribe.13`)*.

| # | Field | Bytes | Meaning | State |
|---|---|---|---|---|
| 1 | sub number | `varint` | | N |
| 2 | format | `u16` | Section 11.9. 1 is "rows as key, version and bytes" | S (a picture names its format), P (size) |
| 3 | part | the message's flags (7.2 field 2), no body byte: bit 0 first, bit 1 last; a picture in one part sets both. Bit 2 cut: the part ends inside a row. Bit 3 piece: it begins with the next piece of a row cut before (field 9). Bit 3 is never on a first part, and bit 2 never on a last one. A part of no row is refused unless it is the last, which may hold none, since its cursor says where the picture stands, or has bit 3; an empty resource's picture is one part, first and last, of no row | A picture too big for one frame comes in parts, between a first and a last; a row too big for one part is cut across parts (question 27) | S (begin and end markers, DESIGN-V5 4.1), P (encoding), N (bits 2 and 3, question 27) |
| 4 | cursor | as 3.3 fields 4 to 6; with flag bit 1, the last part | The picture's place, one position per slot it covers | S |
| 5 | count | `u32` | Rows that begin in this part, a cut row's head among them; a leading piece (field 9) is no row. Fixed size, so a server can fill it in last, as a batch's count (5.3 field 8), and need not hold a part's rows before it writes them | P |
| 9 | leading piece | `bytes`, one byte or more; with flag bit 3 only, here, after field 5 | The next piece of the row the part before cut. With flag bit 2 and a count of 0 the part is this piece alone, a middle piece; else it ends the row. Numbered after field 8, since field numbers are never moved or reused | N (question 27) |
| 6 | per row: key | as the row key's list of 5.1 field 2: a `varint` count, then the steps | The row's key | S (field), P (encoding: this page's two lists, question 34) |
| 7 | per row: version | a position | The row's version | S |
| 8 | per row: bytes | `bytes`, holding a value | The row | S (field), question 2 |
| 10 | cut row: whole length | `varint`, at most 64 MiB (section 1); with flag bit 2 and a count of 1 or more, in place of the last row's field 8 | The last row is a head: its key and version, then its bytes' whole length | N (question 27) |
| 11 | cut row: first piece | `bytes`, one byte up to the whole length less 1 | The row's first bytes. The parts after it carry the rest as leading pieces | N (question 27) |

**A row cut across parts** (a draft, for slice 1's codec; question 27). A reader joins the pieces in order: a part with bit 3 must follow a part with bit 2, and a part with bit 2 be followed by one with bit 3. A middle piece leaves the joined bytes short of the whole length, and the piece that ends the row brings them to it exactly. The joined bytes are one value (section 4), read as field 8's would be. A row is never cut but at a part's end, so the format stays 1 (11.9).

**`DELTA`**, the changes of commits.

| # | Field | Bytes | Meaning | State |
|---|---|---|---|---|
| 1 | sub number | `varint` | | N |
| 2 | slots touched | `varint` count, then per slot: slot `u16`, epoch `varint`, last sequence `varint` | The position of each slot this frame touched. On a partition's link, the partition's slot alone, at the slot's last sequence in the frame's batches, the records of other partitions in that slot counted, so the cursor moves past them | S (field, V5-13), P (encoding), question 8 |
| 3 | runs | `varint` | How many runs follow. A run is one batch: on a whole-resource link its records are the batch's, in order and unchanged; on a partition's link (selector 2) they are the batch's records of that partition, in order, each unchanged, and a batch with none of them is no run | N |
| 4 | per run: time step | `varint`, milliseconds | The run's writer time less the last writer time sent on this subscription; on a subscription's first run, milliseconds since 1970. Never below 0: a subscription serves one group, and a group's writer time never goes back (`writer-time.3`) | S (field: `subscribe.41`, the API's `e.time`), P (encoding) |
| 5 | per run: count | `varint` | Records in the run, at least 1: a leader seals no batch of no record (5.3 field 7) | P |
| 6 | per run: records | as 5.2, the log's own bytes | Each with its slot sequence, so each record's version | S (records with slot sequences), O question 17 |

Why runs *(reasoned)*: the API gives every log entry its batch's writer time (`e.time`), and a record's own bytes do not hold it; the batch header does. A run costs one time step and one count, 2 to 5 bytes a batch: the step is 1 byte under 128 ms, 2 under 16 s and 3 under 35 minutes, and the count 1 byte up to 127 records and 2 up to 16,383. A subscription's first step is 6 bytes, once. A `u64` on each record would cost 8 bytes a record. At 256 records a batch a run is under 0.02 bytes a record; at one record a batch, a quiet resource, it is 2 to 4 bytes a record. The fan-out already sends whole batches, so Rust keeps one last time per subscription and cuts no record.

**`END`**, either way. From a server it ends a subscription. From a subscriber it is the unsubscribe *(a reading of LAYERS 7)*.

| # | Field | Bytes | Meaning | State |
|---|---|---|---|---|
| 1 | sub number | `varint` | | N |
| 2 | code | `u8` | Section 11.7: `moved`, `expired`, `retry`, `end`, `backpressure` (a link past its byte cap, before it is cut, `subscribe.31`), `bad-cursor`, and for views `redeployed`, `view-too-big` | S (names), O question 19 |
| 3 | where | `text`; with `moved` | The server that serves it now | S (field), P (encoding) |
| 4 | earliest | as 3.3 fields 4 to 6, as `SUB` field 6; with `expired`, and only with it | The oldest place still kept | S (field), P (encoding) |

**`CREDIT`** paces a link. It is built in slice 4. In slice 1 a slow link is cut with `END backpressure` on each of its subscriptions (question 18, closed for slice 1). Fields: sub number, credits as a `varint` (O).

Rules that depend on it: `subscribe`, `slot-sequence`, `slot-move`, `admission-credits`, `fold-version`, `restore-mark` (later), `meta-directory`, `client-sessions` (a writer's read of `#sessions`).

## 8. System records: the home log and every group's log

Shape state: **draft**. Slice 1 writes none of it: its two groups and its slot table are fixed at founding and held in memory, and the open's answer carries the layout to a client (7.5 `ANSWER` field 12). The records open in slice 2, the moves in slice 3, and the slot move's entries and carried set are on the list of fields that stay open past slice 1 (section 0).

A system record is a record of kind 4 (11.3); its first body byte says which (11.11). Most live in the home log and say how the resource is laid out. Some live in every group's log, because each group must take a change up at one offset of its own: the fold version (`fold-version.1`) and the settings version (`meta-catalog.5`). A slot move's entries live in the logs of the two groups it joins. So a reader of any group's log can meet kind 4, not only a reader of the home log.

| Record | Log | Fields | Slice | State |
|---|---|---|---|---|
| members | home | *Slice 2's draft (HEAL 2.1, 3.4):* every member the resource has had: its peer id, member name, disk id and address, and whether it is gone. A removed member stays, marked gone, so a peer id is never read as two machines | 2 | P (bytes below) |
| settings | home | The first open's options as a value; the allowed code hashes; the write gate, open or read-only | 2 | S (fields), P (bytes below) |
| settings version taken up | every group | The settings version this group takes up from this offset (`meta-catalog.5`) | 2 | S (field), P (bytes below) |
| slot table | home | Runs of: first slot `u16`, run length `varint`, group number `u16`, then the slot's version: epoch, move name, writer incarnation, step. Nothing at all while every slot is in the home group | 2 (fixed), 3 (moves) | S (run-length coded; 56 to 196 B, E-36), P (slice 2's bytes below), O question 13 for the slot's version |
| group record | home | Per group: its members (its config, as peer ids), its leader as a hint, its incarnation. *Slice 2's draft (HEAL 2.2, 3.4):* and its placement and preferred member, or none; *since G0's review*, a kind, saying which of four writers made the entry, and `at`, the group's own log index the entry reflects | 2 | S (fields), P (bytes; placement, preferred member, kind and `at`, slice 2's draft) |
| version | home | The protocol version the resource's entries and frames use | 2 | S (field), P (`u8`) |
| resource version taken up | every group | *Slice 2's draft (HEAL 2.14, 3.4):* the resource's version this group takes up from this offset | 2 | P (bytes below) |
| fold version | every group | `data`'s schedule version and fero's L2 version in force from this offset (`fold-version.1`) | 2 | S (field, OPS-12), P (bytes below) |
| recover | the recovered group's | *Slice 2's draft (HEAL 2.15, 3.4):* the operator's command as taken: the group, its new incarnation, the copies it kept | 2 | P (bytes below) |
| placement | every group | *Slice 2's draft, since G0's review (HEAL 2.4, 2.5, 3.4):* the machines the group should be on, in order, as its leader writes them into the group's own log before any add (`healing-self.15`, `growth.1`); a group's stored placement | 2 | P (bytes below) |
| move entries | the source's and the target's | The early copy, the fence, the final copy with its `END`, an abort, a reopen; the carried set. The slot's row stays in the home log's slot table | 3 | O, question 13 |

**In bytes** *(slice 2's draft, HEAL 3.4)*. A system record is 5.2's fields 1, 2 and 4: field 2 with change type 0, record kind 4, and bits 5 to 7 clear, so no `at`, no mark and no more flags; field 4, the slot sequence, 0, since a system record is in no slot and a reader's cursor does not move for it. Fields 5 to 7 are absent. Then the body code `u8` (11.11), then the body. A reader that knows the code and finds bytes past its body skips them, by the record's length (11.11 rule 1).

| Code | Record | Body |
|---|---|---|
| 1 | slot table | a `varint` count of runs, then each run as 7.5 `ANSWER` field 12's (5) draws it, with the slot's version as four zero bytes until question 13 settles it. A count of 0: every slot is in the home group. Otherwise the runs start at slot 0, each where the last ended, and end at exactly 4,096 |
| 2 | group record | group `u16`; incarnation `varint`; voters: a `varint` count, then a peer id `u64` each, rising; learners: the same; the leader hint, a peer id `u64`, 0 for none; the placement: a `varint` count, then a peer id `u64` each, in its order, no peer twice; the preferred member, a peer id `u64`, 0 for none; *since G0's review*, the kind `u8` and `at` `u64`, last, as below. A copy reads a group's record from its applied table, never from an entry's bytes: the home group's apply makes the table from the entries, as HEAL 2.2 says |
| 3 | version | the version `u8` |
| 4 | fold version | `data`'s schedule version `varint`, then fero's fold version `varint` |
| 5 | members | the whole table, each time: a `varint` count, then each member, rising by peer id: its peer id `u64`, member name `id16`, disk id `id16`, address `text`, state `u8` (0 a member, 1 gone; any other does not decode) |
| 6 | resource version taken up | the version `u8` |
| 128 | settings | the settings version `varint`; the options as a value (section 4); the allowed code hashes, a `varint` count then 16 bytes each, as `HELLO` field 8; the write gate `u8` (0 open, 1 read-only, then its reason `text`) |
| 129 | settings version taken up | the settings version `varint` |
| 131 | recover | group `u16`; the new incarnation `varint`; the copies kept: a `varint` count, then a peer id `u64` each, rising |
| 132 | placement | *since G0's review:* a `varint` count, 1 or more, then a peer id `u64` each, in the placement's order, no peer twice |

**The group record's kinds** (code 2; *since G0's review*, HEAL 2.2). One body serves four writers, so its kind says which it is and which fields it carries. A field its kind does not carry is 0 or an empty list, and keeps what the record holds; an entry of that kind with anything else there does not decode. Every kind carries the group and the incarnation its sender holds.

| Kind | Who writes it | Carries | Does not decode with |
|---|---|---|---|
| 1 founding | the founder, in the resource's first entry (`genesis-conditional-create.4`) | every field; it makes the record, so its 0s and empty lists are values (no learner, no preferred member), and `at` is 0 | no voter, or an empty placement |
| 2 first placement | a group's leader, once its placement first names three machines or every listed one (HEAL 2.2) | the placement, in no order: the apply orders it and picks | an empty placement |
| 3 update | a group's leader, while its record differs from its group (`meta-directory.1`) | its committed config (voters and learners), its leader hint (itself), its placement as its own log holds it (the placement record, code 132), and `at`: the Raft index, in the group's own log, of the newest config or placement entry the update reflects | no voter, a leader hint of 0, an empty placement or an `at` of 0 |
| 4 lead hint | the leader of a group a lead hint names (`planner-hints.3`; HEAL 2.6) | the preferred member | a preferred member of 0 |

Any other kind does not decode. The kind and `at` go at the body's end, after the fields the record settled, as 11.11 rule 1 asks; the record keeps the highest `at` it took within an incarnation: an update of a higher incarnation is taken whatever its `at`, since after a recover the group's log may be shorter (HEAL 2.2, 2.15).

Codes 5 and 6 are must-understand, as 1 to 4 are: a client that does not know the members cannot follow the group's addresses, and a resource version it has not taken up may change the bytes that follow. Recover is may skip: a client learns its effect from the new incarnation (7.5 field 13). So is the placement, a group's own: a client follows a group by its members and leader, never by where it should be. The group record's two new fields, the placement and the preferred member, go at its body's end, after the fields the record settled (its members, leader hint and incarnation), as 11.11 rule 1 asks.

Rules that depend on it: `slot-table`, `slot-move`, `move-policy`, `meta-members`, `meta-catalog`, `meta-directory`, `cluster-version`, `fold-version`, `genesis-conditional-create`.

## 9. A snapshot

Shape state: **draft**. A picture on the wire (7.6) is built in slice 1. A local snapshot file is built in slice 2. A layer in the store comes later. All three name their format and hold rows the same way (V5-21 item 1). On a server the rows are copied from the kernel's row store, never made from `data`'s objects (`row-store.5`, V5-42).

| # | Field | Bytes | Meaning | State |
|---|---|---|---|---|
| 1 | file header | 6.2 | For a file | N |
| 2 | format | `u16` | Section 11.9 | S (field), P (size) |
| 3 | group | 18 | Whose rows | S (field), P (encoding) |
| 4 | last index and term | `u64`, `u64` | The log place the snapshot stands at, for Raft | S (etcd), P (bytes) |
| 5 | members | *Slice 2's draft (HEAL 3.3, 3.5):* the voters, a `varint` count then a peer id `u64` each, rising; then the learners, the same. A joint config is not drawn: slice 2 makes one change at a time | The group's voters and learners at that place (etcd's config state) | S (etcd), P (question 11, closed for it) |
| 6 | cursor | as 3.3 fields 4 to 6 | One position per slot held. It is also each slot's sequence, so field 8 does not repeat it | S |
| 7 | rows | in blocks: `varint` count, then per row its key, version and bytes as 7.6 fields 6 to 8, then a `crc` per block. *Slice 2's draft (HEAL 3.5):* a block of count 0, with its `crc`, ends the rows. The rows are in slot order, rising, and within a slot in the order of their keys' encoded bytes, so two copies' snapshots of one index are byte for byte equal (the `snapshot-equal` monitor). *Since G0's review:* a block's cut comes from the rows alone. The writer puts the rows into blocks in that order and ends a block after the first row that brings the block's row bytes (key, version and bytes, as encoded) to 64 KiB or more, or after the last row; so each block but the ending one holds 1 or more rows, and two copies cut the same rows into the same blocks. A block's `crc` covers its count's bytes and its rows' bytes, from the count's first byte to the last row's last byte; the ending block's covers its one count byte. *Since G2's review:* an absent row. A remove that takes a row out leaves its key's place in the row store, holding the remove's version: a later remove of the key finds nothing and answers that version (`judged-writes.4`), and a write guarded at a version is judged against it. So a snapshot carries such a key as an absent row: its key and version as any row's, then a `bytes` of length 0 in place of the value. A value is one byte or more (section 4), so a length of 0 is never one. An absent row takes its place in the rows' order and in a block's cut as any row does, its one length byte counted. A key no remove reached and no write made, one never written, is no row | The folded rows, and the keys a remove took out, each with its remove's version | S (key, version, bytes), N (blocks, absent rows) |
| 8 | L2's tables | *Slice 2's draft (HEAL 2.10, 3.5; `judging-state.1`):* seven tables, each in blocks cut and checked as field 7's, an entry in place of a row, a block of count 0 ending each. (1) The streams: per stream its slot `u16`, stream `u64`, high mark `varint`, floor `varint`, then its kept answers, a `varint` count and each, by number rising: its number `varint`, the Raft index `u64` of the entry that holds its record, its code `u8` (11.7), its flags `u8` (bit 0 skipped; bit 1 the version follows, as `ANSWER` field 4; bit 2 the current version follows, as field 8; not both; others zero) and the position (3.1) bit 1 or 2 names; the streams in slot order, then stream order. (2) The fence table: per lock its slot `u16`, name `text` and highest token as a position; empty until slice 4. (3) The caller keys: per slot `u16`, a once name `text` and its answer's code `u8`; empty until slice 6. (4) The last writer time: one entry, `u64` milliseconds since 1970. (5) *Since G0's review:* the sessions that ended in the group (`client-sessions.5`): per session its id `u64`, rising; the ends this copy has applied, as the kernel keeps them (`crates/kernel/src/lapse.rs`, `Lapses.applied`). (6) *Since G2's review:* the sessions lapsed: in a group of `#sessions`, per session its id `u64`, rising, each a session whose lease row a whole-row remove in the group's log took out, which is what Node reads as the session's lapse (server/DESIGN.md 2.12); empty in any other group. (7) *Since G2's review:* the leases' writer times: in a group of `#sessions`, per lease row there its session id `u64` and the writer time `u64` of the batch that last wrote the row, by id rising; empty in any other group | What sits beside the rows: the stream tables (high marks, kept answers and floors), the highest fence tokens, the last writer time, and the sessions the group's log has ended. A copy loaded from a snapshot after a trim has no log below it to find a session's end in, so without table (5) it would take a lapsed session's later attempts. Tables (6) and (7) are what Node keeps of `#sessions` from its log, a replay's to rebuild: without (6) a copy restarted after a trim never feeds a session that lapsed below the snapshot to a resource it opens later (`client-sessions.5`), and without (7) the leases it loaded would never lapse (`writer-time.6`). Each slot's sequence is field 6's | S (they ride a snapshot), P (question 22, closed for slice 2's tables) |
| 9 | digest | `u64` | *Slice 2's draft (HEAL 2.10, 3.5):* FNV-1a 64 over field 7's bytes, blocks and checksums included, for the history window's snapshot (`past-reader.1` reads it later). Written last, in place in the part file before it is sealed | N |
| 10 | head checksum | `crc` over fields 2 to 6 and 9 | *Slice 2's draft:* the head's own check; the rows and tables keep theirs. Written last with field 9 | N |

*Owed before G6 sends a snapshot (HEAL 2.2's "Owed", 2.10; found at G5 and its review):* field 8 has no table for the home records, so a copy loaded after a trim would hold neither the home table nor its group's own records. Owed: a table for the home table (the resource's first entry's index and the index it stands at, the members record's bytes, the settings, the slot table's runs, the version, and each group's record with every field, its first-placement mark among them) and one for the group's own records (its stored placement, the settings and resource versions it took up and its fold version, each with its entry's index, its incarnation and kept copies, and the index it stands at). A group other than the home group carries the home table at the home log's index, apart from its own. The counts of preferred members and the list of each slot's group are rebuilt at the load, not carried.

*Slice 2's draft:* in the bytes, fields 9 and 10 follow field 6, before the rows, so a reader checks the head before it reads a row; the writer leaves their 12 bytes and fills them once the rows are written. On the wire (`SNAPSHOT`, 7.4) the chunks carry fields 2 to 10 as the file holds them; a picture (7.6) is not changed by this draft, and never holds an absent row: its field 8 is a value.

Rules that depend on it: `raft-snapshot`, `subscribe`, `stream-numbers`, `client-sessions`, `srchi-marks`, `fence-tokens`, `tier`, `fold-version`, `forks` (later).

## 10. Across the line: the calls, the recorder and health

On a client nothing crosses: the client is TypeScript. On a server, Rust holds the journal, Raft, the links, the fan-out, the rows in its row store and the built-in checks; JavaScript runs app code, and `data` reads the rows through one backing (V5-42). Bytes cross in batches, into buffers the caller owns, and JavaScript is woken once per take, never once per record *(checked: BUILD 2.2; V5-42)*. A plain write never crosses: the kernel judges, commits and answers it, and JavaScript hears of it only as a notice (10.6), and only in full when something listens *(measured, provisional: probe P4-perf)*.

### 10.1 The calls

Shape state: **draft**. Built in slice 1. The list is short and lives in one checked file; adding a call fails the build until a layer page names it.

| # | Call | Goes in | Comes out | State |
|---|---|---|---|---|
| 1 | hand in | A buffer of the writes app code made (10.2), and of the main thread's own asks: each a local link number `u32`, then an `ASK` body (7.5). An own ask is a write or call a server's own code makes that is not a hand-in, such as a handler's write to another group's slot (`stream-numbers.12`); its answer comes up as kind 9 (10.3) | How many were taken | S (the call, BUILD 2.2), N (what it carries, V5-42) |
| 2 | take | A buffer the caller owns | Items filled in (10.3), and how many bytes; the last item is kind 13 when items were left behind (a draft edit of slice 1b, spec/SHELL.md 3.4). With nothing new it reads one counter and returns | S (the call), P (what comes up: question 24, closed) |
| 3 | open or close a subscription | A `SUB` or `END` message as 7.2 draws it, its verb saying which, and the link. In slice 1 it serves a reader in this process (`changes()`), on local link 0: a `SUB` in mode 2 (`log`), selector 1, from a cursor. Its batches come up as kind 1 and its end as kind 11 (10.3) | A sub number, or a code | S (the call), P |
| 4 | read health | A buffer the caller owns | Health rows (10.5) | S (the call), O question 25 |
| 5 | drain the recorder | A buffer the caller owns | Tape events (10.4) | S (the call), P |
| 6 | read rows | One of five forms, and a buffer the caller owns: (1) by key, keys; (2) by number, row numbers; (3) a pass, from a cursor, over one partition or the whole resource; (4) a count; (5) marks, a reader's 51-bit name part | (1) per key: its row number, version (3.1) and bytes (section 4), or "no row"; (2) per number: the place's key, whether a row is there, then its version and bytes if it is; (3) rows as (1) gives them, then the cursor to go on from; (4) the count of rows; (5) the reader's streams, each as its output slot `u16`, stream `u64` and applied mark `varint` (server/derive/DESIGN.md 2.4). Forms 1 to 4 as they stood at the last take (`row-store.3`); form 5's marks as they stand at the call, which may be past the last take: a mark only rises, and it is applied state, never the uncommitted tail (`srchi-marks.14`) | N (`data-backing.1`) |
| 7 | listen | A resource; whether anything listens to its rows; the fields its listeners read, or "the whole row" | Nothing. The kernel switches its notices at the next take (`row-store.4`) | N (`data-backing.3`) |
| 8 | open or close a resource | To open: the resource's name `text` and its options as a value (section 4). To close: its resource number `varint` | To open: the resource number the other calls name it by, then kind 10 (10.3) once its groups are held and applied (`open.2`). To close: nothing | N |
| 9 | a fresh point | A resource's number. Node asks Raft for a read index of each of the resource's groups on this server (server/DESIGN.md 2.13) | The point's number, from 1 in a life. Then kind 12 (10.3), once this server's copy of every group has applied the read index Raft gave for it, or once the point ended first | N |

**The calls at a kernel thread a group** (in words, no byte; spec/SHELL.md 2.15 item 3, "The line's calls"). Since the shell's step HT the calls go through the line's hub, which splits each among the kernel threads and merges what they give, so the bytes above are as they were. Call 8's open returns its number once every link thread holds the routing table that names it; call 5 in the world drains the front thread's tape, whose record holds every line call (10.4, kind 24).

**The calls' inputs in bytes** (a draft; the tape records each as it was, 10.4). Calls 2, 4 and 5: the buffer's size `varint`. Call 3: the link `u32`, then the message. Call 6: the resource number `varint`, the buffer's size `varint`, the form `u8`, then by form: 1, a `varint` count of keys, each a row key as 5.1's row-key list; 2, a `varint` count of row numbers, each a `varint`; 3, the pass's cursor `varint`, 0 to start, then `u8` 0 for the whole resource, or 1 and a partition's key as 5.1's row-key list (a pass gives the cursor to go on from, and 0 once it is done); 4, nothing more; 5, the name part `u64`, below 2^51. Call 7: the resource number `varint`; `u8` 1 when something listens, 0 when nothing does; then a `varint` count of the fields the listeners read, each a field path as 5.1's field-path list, with 0 for the whole row and always 0 when nothing listens; a field path of no step does not read, since the whole row is a count of 0. Call 8: `u8` 1 to open, then the name `text` and the options as a value (section 4); or 2 to close, then the resource number `varint`. Call 9: the resource number `varint`. Call 1's buffer is 10.2's.

**Call 6's output in bytes** (a draft; forms 1 and 2 as built at the server page's S3, form 3 over one partition and form 5 at the deriver's R4a, form 3 over the whole resource and form 4 at the server page's S6). Form 1, per key in the order asked: `u8` 1, then the row number `varint`, the version (3.1) and the row's bytes (section 4); or `u8` 0 for no row. Form 2, per row number in the order asked: the place's key as 5.1's row-key list, a count of 0 when the number names no place as of the last take; then `u8` 1, the version and the bytes, or `u8` 0 when no row is there. Form 3 over one partition: from the place the cursor names (0 for the first), in the order places were given, each row of the partition there as of the last take, as `u8` 1, the row's key as 5.1's row-key list, the row number `varint`, the version (3.1) and the row's bytes (section 4); then `u8` 0 and the cursor `varint` to go on from: the place of the next row not given, or 0 once the pass is done. A pass gives as many whole rows as fit with room left for the longest end (6 bytes), at least one, and fills nothing when its first row does not fit; a cursor past its group's places ends a pass over one partition at once. Form 5: each stream of the name part with an applied mark, group 0's then group 1's, each in the order its group first held it, as the output slot `u16`, the stream `u64` and the applied mark `varint`, to the end of the bytes; nothing for a name part with none. Form 3 over the whole resource: as over one partition, each row of the resource there as of the last take, group 0's places in the order given, then group 1's; the cursor names a place by its index in its group's order of places, plus 2^32 for a place of group 1, so it is below 2^33 and its `varint` fits the 6 bytes kept for the end. A cursor past its group's places goes on at the next group's first place, so one past group 0's places gives group 1's rows from its first; one past group 1's places, or a group number of 2 or more, ends the pass at once. Form 4: the count of the resource's rows there as of the last take, both groups', as a `varint`.

A **row number** is a row's place in a server's row store (`row-store.1`). It is not one of the 4,096 slots, and it never leaves the process: no frame, record or snapshot carries it. Only the recorder's tape does (10.4), for a replay of that same run, where the kernel places rows the same way. A key removed and added again within one take keeps its row number, so one take never names one key at two numbers (`data` 5's B6); in slice 1 a removed row keeps its place and key for good (spec/ROWSTORE.md part 6). *Since the shell's step HT* (a draft edit of slice 1b, the builder's, spec/SHELL.md 2.15 item 2): each group's region has a number space of its own, its places numbered from 0 in its own list of chunks, and the row number the line carries for a group's place p is 2p + g, g the group's number, still a `varint`: unique across the resource, its group its lowest bit. Node makes it wherever a number goes up the line (kinds 7 and 8, call 6's answers) and reads it back at call 6's form 2. So a number may reach 2^32 − 3, five bytes as a `varint` from 2^28 as before, and a reader takes it as a whole number, never through a 32-bit operator. Under the test setting `one` (2.15 item 1) the one list and its numbers stay as before.

**Slice 2's calls are not drawn** (HEAL 3.6). `hint` (HEAL 2.6), `recover` (HEAL 2.15) and `stop` with a leave flag (HEAL 2.7) are drawn at the step that builds each, once the owner has named them, since users and the platform call them (HEAL 7.3 items 2 and 3). G0 leaves them out on purpose.

### 10.2 A write app code made, going down

Shape state: **draft**. Built in slice 1, with the kernel's stage D (`crates/kernel/DESIGN.md`, section 6).

JavaScript hands down the writes app code made, each with the ask it answers, at the end of each main-thread turn (10.7). A call's handler hands down the writes it has made so far each time it yields, at an `await` or at its end, so a handler may await its own write's commit. Rust judges each write at the log end like every write, stamps the slot's next sequence and the writer time (`writer-time.2`, `writer-time.3`), and adds the term, the base offset and the checksum *(reasoned from V5-42 and probe P4-perf)*. A plain write never comes this way, since it never went up.

**A call** brings up no row and holds none, and each write its handler makes is an ordinary write, judged with only the guard it carries (`writer-judging.9`). It is the method's whole form (V5-43 item 3), built in slice 1, and it gives no write a guard its author did not write. **From slice 4** a write with a synchronous app rule goes up with its row, holds the row, and comes back here whole (`app-judging.1` to `app-judging.4`). Only such a write holds a row: a method is an awaited handler and holds nothing. *Since V5-69 (2026-12-22):* also from slice 4, a method called on a row or a partition is a step. Its writes come back here together at its end, with a check for each thing it read, taken whole or not at all (`method-steps.3`, `method-steps.4`; the bytes are SURFACE 3 item 11's, not drawn here yet), and one that has clashed three times holds its partition's slot (`method-steps.8`). The form above stays for a method on the root.

| # | Field | Bytes | Meaning | State |
|---|---|---|---|---|
| 1 | group | 18 | Which group's log takes it. A root call's end names group "none", 18 zero bytes: no group logs it, and the kernel answers it at once | P |
| 2 | link and ask number | `u32`, `varint` | The ask this answers. From slice 4, a held row's hold ends once this write is judged (`app-judging.4`) | N |
| 3 | outcome | `u8` | 0: the handler goes on; changes follow. 1: the handler or the rule ended; changes and the return value follow. 2: the app code refused; a refusal code and its reason follow. *Since slice 4's batches* (spec/SURFACE.md 5.8 pick 7; section 3 item 11 there): bit 7 set, the hand-in is taken whole or not at all, and field 7 follows field 5; the low bits are the outcome as above | N |
| 4 | refusal code | `u8`, with outcome 2 | The code (11.7) the app code gave, such as `threw`, `rule` or `invalid`. With `threw`, the changes a handler made before it threw still follow, and those it handed down before stay (`methods.10`); with any other code, no changes follow. The kernel answers a refusal once the log end it was judged on has committed (`writer-judging.2`) | N (field), O question 19 (its number, from 11.7) |
| 5 | reason or result | a value (section 4) | With a refusal, the author's own words (7.5's `ANSWER` field 9); with outcome 1, a call's return value. The kernel sends the answer once every write the call made has committed (`writer-judging.10`; field 10) | N |
| 6 | changes | `varint` count, always there, 0 when no change follows; then each change: its number in the run, a `varint` from 1, rising across the run's hand-ins; then one write as 7.5's fields 14 to 16, a data change with bit 6 of its kind byte clear, and bit 7 only for an op (since slice 4's A2) or a ttl (since its A3) | What to write. A write a call's handler made is judged as an ordinary write, with only the guard it carries (`writer-judging.9`). From slice 4, a write with a synchronous app rule is judged against the version its row came up at as well (`app-judging.3`) | S (the writes), P (encoding) |
| 7 | checks | `varint` count, then each check: a kind byte and its fields; with field 3's bit 7 only, after fields 4 and 5 and before field 6, as 7.5's field 19 sits after its field 8 | What a step read, each checked at the log end before any change is judged (`method-steps.4`). Slice 4's A9 draws the kinds; until then the count is 0, and a reader refuses any other by name, so a batch's hand-in is the whole bit and a count of 0 | N (drafted at slice 4's batches; the kinds A9's) |

**One hand-in in bytes, and its one legal form** (a draft, for the kernel's stage D). The table draws one hand-in: one turn of one ask's app code. Its fields come in the table's order, each at its place, with nothing between them. Field 1 is the resource id, then the group number as a `u16`, as in a batch (5.3 field 2). Field 2 is the link the ask came up with (10.3 kind 2), then the ask's own number on that link (7.5 field 1). The outcome says which of fields 4 and 5 follow it: neither after outcome 0; the return value after 1; the refusal code, then the reason, after 2. The two carry no flag of their own. A handler that returns nothing hands down `undefined` (section 4, tag 2), so outcome 1 always has its value. Field 6's count is always there, after a refusal too, so a reader finds where a hand-in ends without knowing any code's number.

**One change** is its number in the run, then one write as an ask holds it (7.5 fields 14 to 16): the kind byte, its more-flags byte when bit 7 is set, the change, the guard, then the ttl when more-flags bit 0 is set (field 20, since slice 4's A3), then the op when more-flags bit 5 is set (since slice 4's A2, so a handler's `ctx.at.stock.set(op.incr(-n, { min: 0 }))` goes down whole; since slice 4's merges, a merge, kind 5, too). *Since slice 4's A3* a change may have more-flags bit 0 and its ttl (field 20), so a handler's set carries a ttl as a client's does; a change is never a touch (op kind 6), which a reader refuses `BadOp`, since a hand-in's cap is reckoned before any row is read (spec/SURFACE.md 5.13 pick 7). A change never has more-flags bit 6, a room write: a handler's room write goes as an own ask (10.1 call 1), since its removes are known only once the leader reads the room, and a reader refuses such a change `BadRoom` (spec/SURFACE.md 5.9). The change's bytes are a record's field 11 as they stand, as an ask's are, so the kernel copies them into the record once. A change here has none of an ask's own numbers (7.5 fields 5 to 10): it goes in the slot leader's stream, not in its run's (`stream-numbers.12`). The changes of one hand-in need not share a partition, as an ask's writes must (7.5 field 13): each is one write, judged alone (`writer-judging.9`). A hand-in taken whole (field 3's bit 7, since slice 4's batches) is judged as one: its changes share a partition, or the judge refuses them `cross-partition`; each is still numbered in the slot leader's stream and answered on its own when taken, and when one is refused nothing of it is logged and only that change is answered (`writer-judging.6`; spec/SURFACE.md 5.8 picks 7 and 8).

**A hand-in holds no mark.** A change's kind byte holds record kind 0, a data change, with bit 6 clear (and bit 7 only for an op or a ttl). Bit 6 says the write's stream is a deriver reader's, with bit 63 set (5.2 field 2). A handler's write goes in the slot leader's stream (`stream-numbers.12`), which keeps bit 63 clear (5.2 field 5). A deriver's writes and its bare marks go down as own asks (10.1 call 1; server/derive/DESIGN.md, pick 4), never in a hand-in, and no page has a handler hand a mark in *(checked: server/DESIGN.md 2.9; server/derive/DESIGN.md)*. So a marked write (bit 6 set) and a bare mark (record kind 2) are no hand-in's change, and a reader refuses each by name.

**The number in the run** (field 6; server/DESIGN.md, E2). It names the write in its answer: 10.3's kind 9 answers a handed-in write by the call's link and ask number, then this number. The numbers start at 1, so none is 0, and they rise: each later write a run hands in has a higher number, in the same hand-in and in the run's later ones. The reader of one hand-in checks what one hand-in's bytes can show: no number is 0, and each number is above the one before it in the same hand-in. That they are also above the numbers of the run's earlier hand-ins needs the run's last number, which no hand-in carries, so the kernel checks that, not the reader of the bytes. The numbers need not be next to each other. The leader-path model's world numbers every write a server's main thread hands down in one count, whichever run made it, so a run's numbers there rise and skip *(checked: `crates/sim/src/lead.rs`, `next_hand`)*; a reader that asked for the very next number would refuse them.

**Group "none"** (field 1; server/DESIGN.md, E3). A reader reads field 1 as "none" only when all 18 bytes are zero. No group has that name: a resource id is random and made once (section 2), and zero stands for an id not known yet (7.5 field 3). Any other 18 bytes name a group, and the reader of the bytes does not ask whether that group exists. A root call has no group. Each of its writes is an own ask (10.1 call 1), so it hands down no change, only its end (server/DESIGN.md 2.9). So a hand-in of group "none" has one legal form: outcome 1 or 2, with a count of 0. A reader refuses by name group "none" with outcome 0, which could only say nothing, and group "none" with a change, which no log could take. That holds after `threw` too. The check sits in the reader of the bytes, so no caller has to remember it. The simulator's world still gives every group a zero resource id *(checked: `crates/sim/src/lead_kernel.rs`, `RESOURCE`)*, so its group 0 has this name today. That must change before its adapter writes a hand-in for that group: an open point of the kernel's stage D.

As for a record (5.2), one hand-in has one form in bytes, so a reader refuses by name: an outcome other than 0 to 2; a refusal code of 0, since 0 means done (11.7); a refusal code 11.7 does not name; a change after a refusal code other than `threw`; a change's number of 0, or one not above the number before it; group "none" with outcome 0 or with a change; field 3 with any bit set but 7 and the outcome's, and bit 7 on group "none"; a count of checks above 0, until A9 draws a kind; a marked write and a bare mark; bytes after the last change, where the bytes hold one hand-in, as the kernel's door takes them; and all that the readers of a value (section 4), a change (5.1) and an ask's write (7.5 fields 14 and 15) refuse. A hand-in of a group with outcome 0 and no change says nothing. JavaScript hands none down; the bytes of one still read, as an empty batch's do (5.3). The names a reader refuses by are a decoder's, inside one process: none is a refusal code of 11.7.

**The refusal code is one 11.7 names, and only `threw` comes with changes.** The reader of the bytes holds both. With outcome 2 the code goes out in an `ANSWER`, whose reader refuses any code 11.7 does not name: the code says which fields follow, so it is must-understand (7.5 field 3). So a hand-in's code must be one 11.7 names, and a reader refuses any other by name, as it refuses 0. With outcome 2 and a code other than `threw`, the count of changes must be 0 (field 4: with any other code, no changes follow), and a reader refuses a change after such a code by name. So a hand-in keeps one legal form, and no caller has to remember either rule. An earlier draft of this paragraph left both to the kernel, since a code's number is question 19's. That reason is gone: the reader of an `ANSWER` already reads by 11.7's draft numbers, so the reader of a hand-in reads by the same table, and if question 19 moves a number both move with 11.7. Field 4's state letter stays as it is, since the numbers are still draft picks. The bytes do not change: the count is still always there, and the reason is still always there after outcome 2, whatever the code.

**Not drawn yet**, each named so no reader takes it as settled. How hand-ins and own asks ride the one buffer of call 1 (10.1), and how a reader tells one from the other: the kernel's door takes one hand-in's bytes at a time (`crates/kernel/DESIGN.md`, 2.4). That comes with the threads, in slice 1b; until then the simulator gives the kernel each hand-in alone and takes the answers as the kernel's effects. A hand-in names its ask by link and number alone, and carries no term. The two can be enough to name one call: links are numbered once in a server's life and ask numbers rise, so no two calls share a link and ask number *(reasoned: server/DESIGN.md 2.2)*. How the kernel tells a run it did not start in its current term (`stream-numbers.13`) is its stage D's to say. And two things about a refusal's reason. It is a value here and a `text` in an `ANSWER` (7.5, field 9). And a hand-in carries a reason with every code, where an `ANSWER` has a reason field only with `rule`, `invalid`, `schema` and `threw`: with any other code the reason handed down has no field to go out in. Which form gives way, and what becomes of a reason with no field, are settled before a link carries a call's refusal, in slice 1b.

### 10.3 Items coming up

Each item is a `u8` kind, a `u32` length and a body.

| Kind | Body | State |
|---|---|---|
| 1 committed batches | the sub number `varint` (call 3), the group, then batches as 5.3, in offset order. It names no link: in slice 1 call 3 serves local link 0 alone, so the sub number is enough; a second local link would need a link field here and in kind 11 (server/DESIGN.md 2.11, 7.2). On a server they come up only for a reader of the log in this process (`changes()`): the fold is the kernel's | S (committed batches in offset order), P (only for a log reader, V5-42) |
| 2 an ask to run | link, then an `ASK` body (7.5). A call, with no row (V5-43 item 3). From slice 4, a write with a synchronous app rule, sent once the writes ahead of it on its row have committed, then the row as it came up: its row number `varint`, its version (3.1) and its bytes (section 4), or "no row" (`app-judging.1`) | P (the ask), N (the row, slice 4) |
| 3 leadership | the group (18 bytes), `u8` 1 gained or 0 lost, then the term `varint`: on a loss, the term the copy led in. On a loss, waiting answers become `unknown` | S (the event, LAYERS 2.4), P |
| 4 a picture installed | group. The kernel has replaced that group's rows in its row store from a snapshot (section 9); `data` drops what it was told of them | S (the event), N (the rows stay in Rust, V5-42), slice 2 |
| 5 a served-view `SUB` to allow | link, then a `SUB` body | slice 5 |
| 6 not used | Was the peers' clock readings, for L2 to make writer time from. The kernel stamps writer time now (V5-42), so nothing crosses. The number is not reused | dropped |
| 7 notices | the group (18 bytes), then one notice a row whose version the window's records moved, in the order of each row's first such record, none for a row made and removed in the window (V5-72), each as 10.6 draws it, back to back to the item's end: fields 1 to 3, field 4 when something listens and flag bits 3 and 5 are clear, field 5 with flag bit 2. A take may give one group's notices in parts: items of this kind and group in a row, each with whole notices, in that order across them (spec/SHELL.md 2.8, "A resource's notices told in parts", 2026-12-18) | N (`row-store.4`) |
| 8 read again | group, then each row a window changed, once, in row number order: its row number `varint`, then `u8` 1, the version (3.1) and the bytes (section 4) `data` was last told, or `u8` 0 when it was told no row. A row a window changed is one whose version a record of the window moved: a record the fold left as nothing (a field edit it refuses, a remove of nothing) names none, while a whole set of a value equal to the row's makes a notice with the same flag (10.6, field 1, bit 3) and names its row. In slice 1 it comes at a take something listens to whose window had nothing listening at any moment since the take before (call 7): the take that turns listening on, and one after listening went off and came back between two takes. It comes in place of that window's notices, so `data` reads again each row they named (`row-store.4`). The kernel keeps a flag beside the listen flag: listening was off since the last take. From slice 2 it also comes in place of a window's notices once they passed a set size; `data` reads each row again (call 6) and tells its listeners one change a row (`row-store.8`). A take may give it in parts, as kind 7's: items of this kind and group in a row, each with whole rows, in row number order across them (spec/SHELL.md 2.8, 2026-12-18) | N. The drop past a set size is slice 2's; until then slice 1b's kernel waits past the set size, a stand-in (spec/ROWSTORE.md part 5) |
| 9 answers | the answer to an ask the main thread made. For an own ask (call 1): its local link number `u32` and its ask number `varint`. For a write a call's handler handed in: the call's link `u32` and ask number `varint`, then the write's number in the run `varint` (10.2 field 6). Then an `ANSWER` body (7.5). The main thread has no socket (`links.1`), so this is how a server's own code and a handler hear their writes' answers | N |
| 10 opened | call 8's open, done: the resource number `varint`, its id `id16`, its layout as slot runs (a `varint` count, then each run as 7.5's `ANSWER` field 12 draws it), and its row count `varint`. Sent once the resource's groups are held and applied (`open.2`) | N |
| 11 a subscription ended | the sub number `varint` (call 3), then an `END` body (7.6): a local reader's subscription ended, as `expired` once the ring no longer holds its place | N |
| 12 a fresh point ended | call 9's point: its number `varint`, then `u8` 0 when this server's copy of every group of the resource has applied the read index Raft gave for it, or 1 when the point ended first, since some group knew no leader at the call or the point passed its deadline (server/DESIGN.md 2.13). A close of the resource ends its points with no item | N |
| 13 more | no body: the last item of a take that stopped because the next item did not fit the caller's buffer. A take with no kind 13 left nothing behind (a draft edit of slice 1b, spec/SHELL.md 2.8, cut 4, and 3.4). Built at step H4c, with the world's line, so seed lines move once. Its rule, picked at H4c (spec/SHELL.md 5.1, "As built at H4c"): a take puts an item in only while kind 13's 5 bytes still fit after it, unless it is the last item there is; so kind 13 never comes alone, and a buffer that cannot hold the first item so is the caller's fault, as before; but a first item of kind 7 or kind 8 is given in parts, each with whole entries, kind 13 after each but the last (spec/SHELL.md 2.8, "A resource's notices told in parts", 2026-12-18) | N |

### 10.4 The recorder's tape

Shape state: **draft**. Built in slice 1, in the simulator first.

Every kernel input is recorded whole, in order, before the kernel steps on it. An input is a whole frame, never a socket chunk. Bulk bytes are recorded as a pointer into the journal, which holds them in arrival order, and the journal keeps what the tape's window points at *(checked: `input-recorder`; E-42)*. A recorded run replays in the simulator.

A tape file is a file header (6.2), file kind 3 and format version 1 in slice 1, then events. A tape is one life's: one process's, from its start to its end. *Since the shell's step HT* (a draft edit of slice 1b, the builder's, spec/SHELL.md 2.15 items 3 and 4): a tape is one kernel thread's of one life, from the thread's first step to its end; under the test setting `one` the one kernel thread's tape is the life's, as before. Under a test world, which has no dir, the header's lease epoch names the life, and its member id is the world's id for the server.

| # | Field | Bytes | Meaning | State |
|---|---|---|---|---|
| 1 | kind | `u8` | Section 11.10 | S (the inputs, LAYERS 1.4), P (codes) |
| 2 | length | `varint` | Bytes of the body | N |
| 3 | body | by kind, below | | |

| Kind | Body | State |
|---|---|---|
| frame received | link `u32`, then the frame's bytes; for a frame that carries batches, the batches are left out and field "journal pointer" stands in. Since slice 1b's draft edit, a member frame's batches are left out, and in place of one journal pointer a strictly rising list of chain numbers, as kind 21's form 4 writes one, names each left-out batch's journal row: one for each entry of type 1 (6.3, 7.4), in the frame's order. Every entry, an empty one too, now has a row, so a count of rows is not a count of batches; the list names batches only. Where the list sits, as picked at step H4c (spec/SHELL.md 5.1, "As built at H4c"; R12's, spec/RECORDER.md 7.2 item 1): the frame goes on whole before its step, and after the step, when the step wrote a row for each batch of the frame's `APPEND`s, in the frame's order with rising chain numbers, the event is put in its pointer form in its place: the link with bit 31 set (a frame received never has it: only Node's local links do, and they take no frames), then the list (a `varint` count, at least 1, the first chain number a `u64`, each next a `varint` step up of at least 1), then the frame's bytes with each named batch left out, all its bytes. A frame any of whose batches the step did not write stays whole | S |
| journal pointer | first chain number `u64`, count `varint`; the last it names, first + count − 1, fits a `u64`. It names only batches the journal holds. In slice 1a they are written before the pointer's event, and a batch the step does not write is never named by one; slice 1b's form for a follower's `APPEND` stays open (spec/RECORDER.md 7.2 item 1) | S (by reference), P (encoding) |
| tick | the steady clock in nanoseconds `u64`; the wall clock in milliseconds `u64` | S (a tick is an input), P (encoding) |
| fsync done | the durable mark, a `u64`: since slice 1b's draft edit, the chain number of the last row the flush covers. The byte offset the fsync started from goes, since one stream gives the order (before the edit, and in `wire` until step H4b, the body is that offset). *Since the shell's step HT*: the number of the kernel thread's own last row the flush covers, its rows numbered from its own first (spec/SHELL.md 2.15 item 3); under `one`, the chain number, as before. No byte moves | S (the durable mark), P (as a chain number) |
| store call done | call number `varint`, result code `u8` | S (the input), slice 2 or later |
| boot replay | since slice 1b's draft edit, one piece of the rows boot read, or a reopen's restore read (spec/SHELL.md 2.6, "H4b's review fixes"): its first and last chain numbers `u64`, then a `u8`, 1 on the read's last piece and 0 on any other. The rows are in the journal (before the edit, and in `wire` until step H4b, the body is the last chain number read `u64`). *Since the shell's step HT*: a restore's pieces hold only the thread's own group's rows, still named by their chain numbers; boot's rows from the lives before are chain numbers, as before | S (the input), P |
| bad batch found | group, offset `u64` | S (the input), P |
| writes handed in | call 1's buffer as it was handed in: 10.2's writes and the main thread's own asks (10.1 call 1). Not a journal pointer: the batches do not exist before the kernel steps on the input (`input-recorder.1`) | N |
| link up, link down | link `u32`; for up, the peer's `HELLO` body | N |
| a take, a listen, a read of rows | the call's input in bytes (10.1): a take's buffer size; a listen's resource, flag and fields; a read's resource, buffer size and form `u8` (1 by key, 2 by row number, 3 a pass from a cursor, with or without one partition, 4 a count, 5 marks by a reader's name part), then that form's operands. A take and a listen change what the kernel sends next; a read changes nothing, but every crossing is an input (`input-recorder.6`) | N (V5-42) |
| an open or close of a resource | call 8's input in bytes (10.1) | N |
| a drain of the tape | the buffer's size `varint` (call 5) | N |
| a read of health | the buffer's size `varint` (call 4). Built in slice 1b, with call 4 | N |
| the effects digest | not an input: the count of inputs so far `u64`, then the digest so far `u64`, a running FNV-1a 64 over every effect the kernel handed out, in order (spec/RECORDER.md 2.4). A replay makes the effects again and compares the digest | N |
| a Raft fact | while Raft sits outside the kernel: the group (18 bytes), a fact code `u8` (1 appended, 2 committed, 3 an entry to apply, 4 leadership gained, 5 leadership lost, 6 dropped, 7 cut, 8 the leader known, 9 a read index), its numbers (index, term, target) as `varint`s, then its entries as a journal pointer. Each fact has the numbers the kernel's door takes with it: appended and an entry to apply, the index and term; gained, the index its tail starts at and the term; committed and cut, the index; dropped, the index its tail starts at and the target as Raft names it, the server's number plus one, 0 for no transfer, so at most 2^32; lost, none; the leader known, the term and the target as the leader this copy now knows, the server's number plus one, 0 for none, given whenever Raft's leader or term for the copy changes, so a follower can relay an ask to the leader or name it in a redirect (`route-forward.1`, `client-sessions.14`), and in an open's answer, so a client learns the leaders (`open.2`); a read index, the index Raft's read state gives as its index and the fresh point's number (10.1 call 9) as its target, which stays in Node as the leader known does (server/DESIGN.md 2.13). In 1b Node's own Raft gives the same, with no tape event. A number a fact has not is 0, and so is the index of an empty tail. Three facts carry entries, as the kernel's door takes them: an entry to apply (one), gained (its tail) and dropped (the tail that remains); their pointer names their batches, with a count of 0 only when they hold none. Then, for gained and dropped, a `varint` count of the tail's entries that hold no batch, such as Raft's own empty entry, each its index and term as `varint`s, the indexes strictly rising and inside the tail, which runs from the fact's index for as many places as its batches and listed entries together, so a replay puts each batch at its index: the tail runs from the fact's index, and its batches fill, in order, the places those entries leave. The other six facts (appended, committed, lost, cut, the leader known, a read index) name no batch: their pointer's count is 0. Written in slice 1a only, a stand-in counted in slice 1's count of stand-ins; retired in slice 1b, at step H4c, when the world moved onto Node's own Raft (spec/SHELL.md 5.1), and its number is not used again. Since H4c's step 4 (2026-12-18) `wire` neither writes nor reads it: a tape that holds one is refused as a kind the reader does not know | N |
| a local subscription | call 3's input: the link `u32`, then the `SUB` or `END` message (7.2) | N |
| bytes sent on a link | the link `u32`, then the count of bytes `varint`, for `flow`'s queue on that link | N |
| a log read | what Node feeds `flow` from the log for a reader below the ring (V5-49 item 4; server/DESIGN.md 2.11): the link `u32`, the sub number `varint`, then a form `u8`. 1, where the log starts (`LogFrom`): the log's first kept index `varint`, then a `varint` count of the cut's positions, each its slot `u16` and sequence `varint`, the slots strictly rising, each below 4,096, and a count of 0 when the log was never cut. A position here has no epoch: in slice 1 every slot's epoch is 0 (`row-version.1`), so `flow` builds `END expired`'s places with epoch 0; once an epoch can rise (`slot-table.7`, slice 3), the cut's positions, and `flow`'s `LogFrom`, gain it. 2, an entry (`Past`): its index `varint`, then its batch as a journal pointer, with a count of 0 and a first chain number of 0 for an entry that holds no batch, as inside a Raft fact; since slice 1b's draft edit an empty entry has a row too (6.3), and form 2 still gives it a count of 0. 4, Raft's read-back, since slice 1b's draft edit (spec/SHELL.md 2.6): the group (18 bytes), the first index `varint`, a count of entries `varint`, then each entry's row by its chain number, as a strictly rising list: the first a `u64`, then each next as a `varint` step up from the one before. One group's rows sit among the other group's and among hard-state rows, so a journal pointer, a first chain number and a count, names only rows side by side and cannot name these. A read-back serves Raft's storage and no subscription, so its link and its sub number are both 0, and a reader refuses any other (drawn at step H4b, spec/SHELL.md 2.6, "As built at H4b"). It names at least one entry, and its last index, the first plus the count less one, fits a `u64` | N |
| a fresh point | call 9's input in bytes (10.1): the resource number `varint` | N |
| a hand-off | *Since the shell's step HT* (a draft edit of slice 1b, the builder's, spec/SHELL.md 2.15 item 3; `wire` and the kernel at HT1), under `group` alone: what crosses from one kernel thread to another, or from `io` to a kernel thread, as an input of the thread that takes it. A form `u8`, then its body. A resource number is the number `io` gave the open (from 1 in a life, never used again in it); a group is 18 bytes, as section 2; a list of sessions is a `varint` count, then each session's id `u64`. 1, a group's leader known: the resource number `varint`, the group, the term `varint`, the leader `varint` (its server number plus one, 0 for none). 2, a lapse coming, and 3, a lapse held everywhere: the `#sessions` open's resource number `varint`, then a list of sessions. 4, a thread's lapses: two lists of sessions, the life's lapsed sessions, then those whose lapse waits. 5, a group's half of an open: the resource number `varint`, the group's slot run as 7.5 field 12 draws a run (first slot `u16`, length `varint`, group number `u16`, four zero bytes), its leader `varint` (as form 1's), and its row count `varint`. 6, a group's half of a fresh point: the resource number `varint`, the point's number `varint`, then `u8` 0 applied or 1 ended first. 7, a lapse applied: the resource number `varint` and a list of sessions, as form 2's, then `u8` 1 applied, or 0 never applied in this life. 8, kind 10 gone: the resource number `varint`. 9, a sub dropped: the link `u32`, then the sub number `varint`. 10, a group's open or close: `u8` 1, the resource number `varint`, the group number `u16`, the name `text` and the options as a value (section 4), as call 8's open carries them; or `u8` 2 and the resource number `varint`. 11, a fresh point asked: the resource number `varint`, then the point's number `varint`. 12, a gather: no body. 13, a link paused, and 14, a link go, are reserved for slice 4's credits (spec/SHELL.md 2.15 item 3; spec/SURFACE.md 2.3), each the link `u32` when built. A form past 12, a `u8` flag other than those named, or a group number past 1 is refused | N |
| a line call recorded | *Since the shell's step HT* (as kind 23's row), under `group` alone: the front thread's record of a line call, whole, in the main thread's order (`input-recorder.6`; spec/SHELL.md 2.15 item 3, "Every call on a tape"). The call's number `u8` (1 to 9, as 10.1), then its input as 10.1's inputs in bytes give it (call 1 its buffer, as kind 8's body; call 3 as kind 19's; call 8 an open or a close as kind 14's; call 9 as kind 22's); for a take, after its buffer's size, the threads it gathered from: a `varint` count, then each thread's number `varint`, strictly rising, a count of 0 for a take served from what an earlier take gathered. The front's Node steps it as its record and nothing more | N |
| a frame received in part | *Since the shell's step HT* (as kind 23's row), under `group` alone: a frame of which the thread takes some messages, not all (`input-recorder.2`; spec/SHELL.md 2.15 item 3, "Routing"). Kind 1's body with the thread's list after the link: the link `u32`, a `varint` count of at least 1, then each message's place in the frame from 0 as a `varint`, strictly rising and each below the frame's count of messages, then the frame's bytes whole. A reader holds the list to what a thread that takes some messages and not all can write: no place at or past the frame's count of messages, and not every message (a frame all of whose messages a thread takes is kind 1's). Its pointer form is kind 1's: the link with bit 31 set, the list, then kind 1's list of chain numbers, here the thread's own row numbers, which names only the batches of the messages on the list, then the frame's bytes with each named batch left out; the batches of messages not on the list stay in, unnamed. The same two checks hold in this form, the frame's messages counted by walking it as it stands: a listed `APPEND` by its entries and its context (its batches are not there), any other message by its length. A thread that takes every message of a frame records kind 1, as before | N |

**Slice 1b's draft edits** (spec/SHELL.md 3.3, made at its step H0). Kinds 1, 4, 6 and 21 above take new bodies, and kind 18 retires. `wire::tape` and its golden files follow at steps H4b and H4c, where Node first takes these inputs with Raft inside it (spec/SHELL.md 5.1, 6). Until then `wire` reads and writes each body as it was before the edit, as each row says, and the world still writes kind 18. *Done at H4c*: the world wrote kind 18 last before H4c's switch, and step 4 took it out of `wire` (spec/SHELL.md 5.1, "Step 4's kernel half, the picks").

**The shell's step HT's draft edits** (spec/SHELL.md 2.15 item 6, made at its step HT0). Kinds 23, 24 and 25 are new, each under `group` alone; kinds 4 and 6 say whose numbers they carry; kinds 1, 11, 14 and 22 keep their bytes; and under the test setting `one` no event's bytes move. `wire` and the kernel take the three new kinds at HT1, with golden files; `io` and the world make them from HT3 and HT4 (2.15 item 9).

**Slice 2's tape kinds** (HEAL 3.6). Each new input slice 2 makes is a tape kind, drawn at the step that first makes it, from 26 on in 11.10: a dial's answer, a snapshot written, a snapshot chunk received, a snapshot send ended, a snapshot piece loaded, free space and a directory message. A store's answer is kind 5, store call done, as drawn. Kind 7, bad batch found, will name the batch by the index and term from its row's head in place of an offset, as `REPAIR` does (HEAL 2.12), at the step that builds repair. A snapshot's cut makes effects, folded into the digest, not inputs. The front thread's counts for the two-snapshots cap and the hand-back's cap (HEAL 2.5) take kind 23 forms from 15, numbered at G6 and G9, and the watchdog's judgement handed to each group's thread (HEAL 2.8) its own form at G12; forms 13 and 14 are slice 4's.

**One legal form** (a draft, for slice 1's reader). An event's body is exactly its length. A kind the reader does not know is refused, never skipped, since a replay must take every input. A journal pointer's count is at least 1, but inside a log read's entry (kind 21), and a Raft fact's until kind 18 retired at H4c, where a count of 0 has a first chain number of 0; a log read's entry names one batch or none, so its count is 1 or 0. In slice 1a no frame received carries a batch (Raft sits outside the kernel, and a Raft verb closes the link), so a frame is recorded whole: its 12 bytes of header and the body its length gives, which is all a reader checks, since a frame with a bad magic or checksum is still an input. A journal pointer as an event of its own comes in slice 1b, with the frames that carry batches. A boot piece's first chain number is at most its last (since step H4b; a boot that reads no row hands Node no piece).

In slice 1 the tape has no checksum of its own: a torn last event at a file's end, one that ends inside its kind, its length or its body, is cut on read and the cut reported, as a torn journal row is (`journal.5`); a whole event whose body does not read is refused. Its window is a size in bytes, a dial of the shell, with no config key in slice 1 (question 23, closed for slice 1). The kernel's effects are not on the tape, but their digest is (the effects digest): a replay makes them again and compares.

### 10.5 Health

Shape state: **draft**. Slice 1 builds the least of it; health is whole in slice 2 (OPS-02). *Slice 2's rows* (HEAL 2.1 to 2.17, 3.6) are not drawn at G0: each step adds its rows' fields at a row's end, or a row kind after these, as the paragraph on slice 1's least allows, and question 25 closes at HEAL's G15, health in full; the rows' names are the owner's (HEAL 7.3 item 9).

What users see is settled *(checked: API 6)*: `cluster.value` with `writable`, `me`, `members`, `groups`, `links` and `health`, where a health row is `{ kind, severity, since, message, fix }` and severity is `info`, `warn` or `down`. The text of `message` and `fix` is made in JavaScript. Rust hands up plain numbers.

One raw row, as Rust fills it:

| # | Field | Bytes | Meaning | State |
|---|---|---|---|---|
| 1 | row kind | `u8` | 1 a group, 2 a link, 3 the journal, 4 a wait | N |
| 2 | length | `varint` | Bytes of the rest | N |
| 3 | group row | group; role `u8` (leader, follower, candidate, learner); term; leader's peer id; commit offset; last offset; live voters `u8` of voters `u8`; per peer, its lag in records | Who writes, how many copies are live, lag | S (the facts, OPS-02), O question 25 |
| 4 | link row | link `u32`; up `u8`; milliseconds since last heard; bytes queued | Is the peer there, is the link slow | O, question 25 |
| 5 | journal row | durable mark; bytes written; free disk bytes; condemned `u8` | Is the disk keeping up, is it full, did an fsync fail | O, question 25 |
| 6 | wait row | what waits `u8`; reason code `u8` (11.7); since, milliseconds | Every wait with its reason | S (OPS-02), O question 25 |

**Slice 1's least, in bytes** (a draft edit of slice 1b, picked at its step H8, spec/SHELL.md 2.8, "As built at H8"; question 25 stays open for slice 2's whole form). Call 4 fills whole rows, each field 1, then field 2, then its body, in this order, and leaves out the first row that does not fit the caller's buffer and every row after it. First the journal row: the durable mark, the chain number of the last row a flush covers, `varint`. Then one group row for each copy this server holds, by resource id and then group: the group (18 bytes, as 10.2's field 1), the role `u8` (1 leads, 2 does not; a candidate and a learner are slice 2's), the term `varint`, the leader its Raft knows as that server's place in `hosts` plus 1, 0 for none, `varint`, then the commit index and the applied index, each a `varint`. Then one link row for each member link that is up, by link: the link `u32` and up `u8`, always 1. No wait row in slice 1. Field 3's live voters and lags, field 4's last heard and queued bytes and field 5's written, free and condemned are slice 2's. The fields come in this order and a reader passes over a row kind it does not know, by its length, so slice 2 adds fields at each row's end and kinds after these.

### 10.6 Notices

Shape state: **draft**. Built in slice 1. A notice tells JavaScript that the kernel applied records to a row since the last take: one notice a row a take (V5-72). `data` uses notices only for its listeners; every read goes to the row store (call 6) *(measured, provisional: probe P4-perf, its main thread's page)*.

| # | Field | Bytes | Meaning | State |
|---|---|---|---|---|
| 1 | flags | `u8` | Bits 0 to 1: the change type of the row's last record, as 5.1. Bit 2: the bytes before follow (field 5). Bit 3: each of the row's records left it as it was, so no bytes follow. Bit 4: the bytes hold only the fields the listeners read. Bit 5: the row was there as the last take left it and its last record took it out, a whole remove, so no bytes follow | N |
| 2 | row number | `varint` | The row's place in the row store (10.1). `data` keys the row by it (`data-backing.2`) | N |
| 3 | version | a position (3.1) | The row's version after its last record | P |
| 4 | the bytes | as section 4; when something listens, and bits 3 and 5 are clear | The row as the take leaves it: whole, or only the listeners' fields. Made on the kernel's thread at the take | N |
| 5 | the bytes before | as section 4; with flag bit 2, on every notice while something listens. The single byte 0, which is no value's tag (11.2), says the row was not there | The row as the last take left it, as `data` was last told it, for a listener that takes `prev` from the change | N |

- **While nothing listens** to a resource's rows, a notice is fields 1 to 3 alone, and `data` is told nothing per row (`row-store.4`); the backing need not read them. Alone, this took a batch from 0.158 to 0.028 ms at the 99th percentile at a million rows *(measured, provisional)*.
- **When a listener comes or goes**, `data` says so with call 7, and the kernel switches at its next take, so every notice of one take is of one kind. At a take something listens to whose window had nothing listening at any moment since the take before, the window's notices give way to one read-again item (10.3 kind 8), so `data` reads each row they named before it tells a listener anything. That is the take that turns listening on, and also one after listening went off and came back between two takes, as when the last view is dropped and a new one made: some of that window's records were applied while nothing listened, so their notices hold no bytes. The probes chose the form once, at setup. The kernel's switch is built since slice 1a (`Input::Listen`, crates/kernel); nothing outside the simulator calls it yet.
- **Past a set size** of notices the main thread has not taken, a window's notices are dropped and its take gives one read-again item instead (10.3 kind 8, `row-store.8`, slice 2), so a stalled main thread costs the kernel bounded memory (spec/ROWSTORE.md part 5).
- **A record that leaves the row as it was** sets bit 3, which its row's notice keeps while each record does. It still moves the row's version (`row-version.1`), as on a client, where `data` 5's lane moves the version and tells no listener *(checked: data 5's `kernel/node.ts`, `write`, at `92b96c9`)*. A field write leaves the row so when its leaf already is the value written, by `Object.is`, and a field remove when it finds nothing to remove (NOTES 50). A whole-row set leaves it so when the row is there and its whole value is the value set, by `Object.is`: a null over a null, or the same boolean, number or text. A number is the same by `Object.is` exactly when its bytes are, since a float has one legal form (section 4): a NaN over a NaN leaves the row as it was, and -0 over 0, or 0 over -0, is a change. An object or bytes set over an equal one is a change, at the root as at a leaf, since `Object.is` never finds a new object equal. A whole-row set on a row that is not there makes the row, and a whole remove takes it out, so neither sets bit 3.
- **A record that takes the row out** sets bit 5: a whole remove of a row that is there. A field remove has the same change type and leaves the row there, so it leaves bit 5 clear. So a reader tells a row gone from its flags alone, whether or not something listens; without the bit it could tell only from the missing bytes, which come only while something listens. A remove of a row not there changes nothing and makes no notice, and a row made and removed in one take gets none: it was not there as the last take left it and is not now (its row stays in kind 8's list).
- **Two records on one row in one take** give one notice, as the fields above say; `data` tells a listener the same change as from a notice a record (its check C7). So one merge's listened take holds its row's bytes twice, whatever its size.
- **Only the listeners' fields** (flag bit 4, field 4) is a proposal, not built: the probe's notices carried whole bytes, and its backing made rows with only the declared fields in JavaScript *(checked: its backing.mjs and make.mjs)*. Whether the kernel cuts the bytes first is slice 1's to time; until then the notice carries the whole row.
- **No text key** rides a notice: `data` keys a server's rows by row number, and code that names a key reads it through call 6. The probe's notice carried the key and never read it *(checked: its backing)*.

### 10.7 The wake

Shape state: **draft**. Built in slice 1b, with the threads; in the simulator the main thread's turn is a step of the seed. The wake has no bytes of its own: it is one call from the kernel's thread into Node's event loop *(measured: Node's thread-safe function and the loop's own handle cost about the same)*.

- **The kernel wakes the main thread only when the main thread has taken since the last wake** (`main-wake.1`), so a main thread that is behind is not woken again. Kind 13 (10.3) leaves this as it is: an item made after a turn's last take brings the next wake.
- **The main thread waits for its wake and never polls.** Woken, it takes (call 2) until a take ends without kind 13 (10.3; a draft edit of slice 1b, spec/SHELL.md 3.4, in place of "until nothing is left"), tells `data` from the notices if something listens, runs the asks that came up, and hands their writes in (call 1) in one crossing. Flat out, this took the process from about 2 cores to 1.2 at the same rate *(measured, provisional)*.
- **A busy kernel may wake it at most once in a set time**, and an idle one at once. The time is a dial of the latency budget, not a rule: 200 µs in the probe, where it gave 14 % more rate flat out and changed nothing paced *(measured, provisional)*. Its size waits on PERF-08's split (spec/NOTES).

Rules that depend on section 10: `input-recorder`, `journal`, `writer-judging`, `fold-all`, `subscribe`, `link-pings`, `slow-leader-self` (later), `healing-self`, `row-store`, `main-wake`, `app-judging`, `data-backing`.

## 11. The one list of names and codes

Every number here is a draft pick (P). Every name is from the record unless marked. Numbers are never reused. A new name takes the next free number in its block.

### 11.1 Verbs

| Code | Verb | Family | Layer | First slice |
|---|---|---|---|---|
| `0x01` | `HELLO` | link | L0 | 1 |
| `0x02` | `DOOR` | link | L0 | 7 |
| `0x03` | `PING` | link | L0 | 1 |
| `0x04` | `DIAG` | link | L0 | 7 |
| `0x05` | `ANNOUNCE` | link | L0 | 2 (draft, HEAL 3.2) |
| `0x06` | `WITHDRAW` | link | L0 | 2 (draft, HEAL 3.2) |
| `0x07` | `LOOKUP` | link | L0 | 2 (draft, HEAL 3.2) |
| `0x08` | `LISTING` | link | L0 | 2 (draft, HEAL 3.2) |
| `0x09` | `HINT` | link | L1 | 2 (draft, HEAL 3.2) |
| `0x10` | `VOTE` | Raft | L1 | 1 |
| `0x11` | `VOTED` | Raft | L1 | 1 |
| `0x12` | `APPEND` | Raft | L1 | 1 |
| `0x13` | `APPENDED` | Raft | L1 | 1 |
| `0x14` | `SNAPSHOT` | Raft | L1 | 2 |
| `0x15` | `TIMEOUT-NOW` | Raft | L1 | 1 |
| `0x16` | `QUIET` | Raft | L1 | 2 |
| `0x17` | `REPAIR` | Raft | L1 | 2 |
| `0x18` | `REPAIRED` | Raft | L1 | 2 |
| `0x19` | `TRANSFER` | Raft | L1 | 2 (draft, HEAL 3.3) |
| `0x1A` | `LEAVE` | Raft | L1 | 2 (draft, HEAL 3.3) |
| `0x20` | `ASK` | ask | L2 to L4 | 1 |
| `0x21` | `ANSWER` | ask | L2 to L4 | 1 |
| `0x30` | `SUB` | flow | L3 | 1 |
| `0x31` | `SNAP` | flow | L3 | 1 |
| `0x32` | `DELTA` | flow | L3 | 1 |
| `0x33` | `END` | flow | L3 | 1 |
| `0x34` | `CREDIT` | flow | L3 | 4 |

20 verbs *(checked: LAYERS 7)*. *Slice 2's draft* (HEAL 3.2) adds five in the link block: the directory's four (question 12, closed for them) and `HINT`, a planner hint between servers, which rides member links but is a link verb since it names a resource and groups, not one group's Raft. *Since G0's review* it adds two in the Raft block: `TRANSFER`, the hand-back's ask (HEAL 2.6), and `LEAVE`, a leaver's ask and its yes (HEAL 2.7). 27 verbs. One more is open: a follower's early report (question 11). `SYNC` and `PAGE` ride the flow family and are not verbs of their own; they come in slice 5.

### 11.2 Value tags

Section 4. 1 null, 2 undefined, 3 false, 4 true, 5 int, 6 float, 7 text, 8 object, 9 array, 10 bytes. 0 is never a value.

A tag past this base set, 11 and up, is followed by a `varint` length of its body, so a reader can step over a value it does not read. Kept by name, with no layout yet: 11 a sealed value, 12 a blob reference, 13 a typed number array. Every value tag is must-understand (11.11).

### 11.3 Record kinds

| Code | Kind | First slice | Class (11.11) |
|---|---|---|---|
| 0 | a data change | 1 | must understand |
| 1 | an outcome with no change: a resent attempt's refusal (a session's end in a group among them, its first `lapsed`, since V5-54), a remove of nothing, a call taken, or (since slice 4's room writes) a room write that made no record | 1 | may skip |
| 2 | a bare mark | 1 | may skip |
| 3 | an expiry: a remove the writer makes when writer time passes a row's end; its fields drawn at slice 4's A3 (5.2 fields 4 to 7 and 11) | 4 | must understand |
| 4 | a system record (section 8), in the home log or in any group's log; its first body byte says which (11.11) | 2 | by its body code |
| 5, 6 | not used: kept for kinds a client may skip | | may skip |
| 7 | not used: kept for a kind a client must understand | | must understand |

Change types: 0 update, 1 insert, 2 remove. All three are must-understand, and so is 3, the one free code: a client that skipped a change would show a wrong row.

### 11.4 File kinds

1 boot record, 2 journal segment, 3 recorder tape, 4 local snapshot, 5 group segment, 6 resource id. *Slice 2's draft* (HEAL 3.1): 7 bad marks, 8 unsure mark, 9 the store's id object. A part file has no kind of its own: its header holds the kind of the file it becomes (6.1).

### 11.5 Journal row kinds

1 an entry (a batch, or Raft's own empty entry, 6.3), 2 a term and vote, 3 a cut. *Slice 2's draft* (HEAL 3.1): 4 a repair, 5 an install (6.7).

An entry's type (6.3 field 8, and each entry of an `APPEND`): 0 Raft's own empty entry, 1 a batch, and *slice 2's draft* (HEAL 3.3) 2 a member change.

### 11.6 Answer stages

| Code | Stage | Meaning | Built |
|---|---|---|---|
| 0 | committed | On disk at a majority. The only stage in the first step | slice 1 |
| 1 | `received` | The leader has appended the write | second |
| 2 | `replicated` | A majority holds it in memory | second |

A stage is a progress report. It changes nothing the servers do (V5-11). Only a plain write may take an early stage. Until stages 1 and 2 are built, an `ASK`'s field 11 is 0 and an `ANSWER`'s stage is 0, and a stage of 1 or 2 does not decode. What an early answer carries, and whether "a plain write" leaves out a guarded or a marked one, are drawn when the stages are built.

### 11.7 Refusal codes

The names and their groups are settled *(checked: API section 8)*. The numbers are draft picks, in blocks by what the caller should do. Whether the wire carries the number or the name, and which codes never travel, is question 19.

| Block | What to do | Codes, in number order |
|---|---|---|
| 1 to 49 | Fix the call | 1 `invalid-key`, 2 `unencodable`, 3 `bad-key`, 4 `bad-path`, 5 `bad-shape`, 6 `bad-name`, 7 `bad-arg`, 8 `field-ttl`, 9 `bad-target`, 10 `bad-position`, 11 `too-large`, 12 `room-too-large`, 13 `cross-partition`, 14 `no-rows`, 15 `absent-row`, 16 `absent-path`, 17 `sparse-hole`, 18 `schema`, 19 `invalid`, 20 `methods-only`, 21 `forbidden`, 22 `no-such-method`, 23 `derived`, 24 `too-many-outputs`, 25 `stale-client`, 26 `no-undo` |
| 50 to 69 | An expected answer: branch on it | 50 `conflict`, 51 `fenced`, 52 `rule`, 53 `rule-threw`, 54 `rule-timeout`, 55 `call-diverged`, 56 `threw`, 57 `locked`, 58 `limited`, 59 `no-answerer`, 60 `lapsed` |
| 70 to 89 | Not now: slow down | 70 `read-only`, 71 `disk-full`, 72 `backpressure`, 73 `too-many-views`, 74 `too-many-keys`, 75 `busy` |
| 90 to 99 | It may have committed | 90 `timeout`, 91 `unknown`, 92 `destroyed`, 93 `restored` |
| 100 to 119 | A read threw, or a link ended | 100 `not-held`, 101 `not-ready`, 102 `ended`, 103 `aborted`, 104 `expired`, 105 `bad-cursor`, 106 `redeployed`, 107 `view-too-big`, 108 `scan-lost`, 109 `schema-changed` |
| 120 to 139 | At open, to an admin, or in health | 120 `config`, 121 `config-differs`, 122 `dir-held`, 123 `wrong-project`, 124 `wrong-cluster`, 125 `bucket-collision`, 126 `no-server-here`, 127 `unbound`, 128 `admin-only`, 129 `dir-condemned`, 130 `group-tainted`, 131 `dir-version`, 132 `journal-unreadable` |
| 140 to 159 | Inside fero only: the client acts on them by itself | 140 `no-leader`, 141 `moved`, 142 `retry`, 143 `end`, 144 `gap`, 145 `stale-attempt`, 146 `empty` |

77 names. 0 means "done". Slice 1 can meet these on a wire *(reasoned from BUILD 3.4's "in" column)*: `conflict`, `absent-row`, `bad-shape` (since V5-50, for a field write whose path steps below bytes by a name that is not an index or `length`, `shape-rule.3`; since V5-59 the rest of its rule, `shape-rule.2`, is slice 1's too, with `bad-key` and `sparse-hole`, not built yet: the kernel's design 7.3 item 18), `too-large`, `unencodable`, `cross-partition`, `no-such-method`, `threw`, `unknown`, `timeout`, `bad-cursor`, `expired`, `wrong-project`, `wrong-cluster`, `no-leader`, `moved`, `retry`, `end`, `gap`, `backpressure`, and since V5-54 `lapsed` (a write of a lapsed session that its group will never take: the client page 2.7). Since V5-54 `unknown` no longer answers a lapse. Since V5-30 no rule makes `stale-attempt`: a copy below the floor answers `skipped` (`stream-numbers.8`), and slice 1 never sends it. Its number stays taken, since numbers are never reused. Each thing slice 1 leaves out is a named refusal too; their names are owed to the slice's page. A field write below bytes by a name is not left out since V5-50: it is refused `bad-shape`, and logged on a resend as any final refusal is (`client-sessions.7`).

**Four disk stops** (since V5-59, the owner's answer to card 0018's question 4; spec/SHELL.md 2.14). Each ends a server's process with its name and its number in a sentence on the error stream, and exit status 1 (since V5-61, as for every named stop), as `dir-held` does; none travels on a wire. `dir-condemned`: a dir marked condemned after a flush failed (`journal.12`), or one that holds a file of another dir (6.2 field 6). `group-tainted`: a group whose journal has a row that cannot be read with rows after it (`journal.16`). `dir-version`: a file whose kind or version boot cannot read (`journal.17`). `journal-unreadable`: a restore or a read-back the journal reader cannot read. They take the next free numbers of the block for what is met at open, to an admin or in health, 129 to 132, in the order the card named them *(a builder's pick: the names are the owner's, the numbers this page's draft picks, as every number here is)*. A process's exit status from 129 up is also how a shell shows a process a signal ended (128 plus the signal's number), so a status that was a refusal's number read `group-tainted` (130) as an interrupt. The owner's answer (V5-61) is one status, 1, for every named stop; the name and the number on the error stream tell the stops apart (spec/SHELL.md 7.3 item 19). *Also since V5-61:* a start that fails on the system, such as a dir that does not exist, is refused `config` (120), with the system's own words in its sentence (spec/SHELL.md 7.3 item 17).

### 11.8 Selector kinds and modes

| Code | Selector | First slice |
|---|---|---|
| 1 | the whole resource | 1 |
| 2 | one partition: a `SUB` in state mode that stays after its picture; in slice 1 state mode alone, as kind 3, and its cursor names the partition's slot alone (7.6 field 6); its body is the partition's key, as kind 3's | 1 (V5-49 item 3) |
| 3 | a one-time read: a `SUB` in state mode that ends after its picture (`subscribe.28`); its body is the partition's key, as 5.1's row-key list (`get.1`) | 1 |
| 4 | a log read from a place | 4 |
| 5 | a served view | 5 |
| 6 | a page | 5 |
| 7 | a partial's feed to its merger | 8 |
| 8 | a scan's page | 8 |
| 9 | the home group's records | 2 |
| 10 | a slot move's copy | 3 |

Modes: 1 `state`, 2 `log`.

### 11.9 Snapshot and picture formats

1: rows as key, version and bytes. No other format exists in the first build. Column blocks may come later as a second format (V5-21).

### 11.10 Tape event kinds

1 frame received, 2 journal pointer, 3 tick, 4 fsync done, 5 store call done, 6 boot replay, 7 bad batch found, 8 writes handed in, 9 link up, 10 link down, 11 a take, 12 a listen, 13 a read of rows, 14 an open or close of a resource, 15 a drain of the tape, 16 a read of health, 17 the effects digest (not an input), 18 a Raft fact (a stand-in of slice 1a; retired in slice 1b at step H4c, and the number is not used again; it stays in this list so no later kind takes it), 19 a local subscription, 20 bytes sent on a link, 21 a log read, 22 a fresh point, 23 a hand-off, 24 a line call recorded, 25 a frame received in part (23 to 25 since the shell's step HT, spec/SHELL.md 2.15 item 6).

Slice 2's kinds take 26 on, each at the step that first makes its input (10.4); kind 23's forms 13 and 14 are slice 4's, and slice 2's front-thread counts take forms from 15.

### 11.11 How the bytes clients read grow

Shape state: **draft**, built in slice 1, so the first public release can add to the bytes without breaking an old client. Before that release no old client exists, but the decoder and its fuzz test are built in slice 1, and a planted new code tests the rules there (`subscribe.42`).

A `DELTA` sends the log's own record bytes (`subscribe.32`), so a server cannot strip a new field for an old client. The client must cope by itself. Servers never need these rules: a resource's version is raised only once every copy runs a kernel that can speak it (`cluster-version.2`). Four rules *(reasoned)*:

1. **New fields go at a record's end.** A record's length (5.2 field 1) lets a reader skip every byte after the fields it knows. A more-flags field (5.2 fields 12 to 14) is always one a client may skip: it adds a fact, it never changes what the change does. Anything a client must understand comes as a new record kind, change type, system body code or value tag, never as a flag.
2. **Every code has a class: may skip or must understand.** A client may pass over a may-skip item it does not know, still moving its cursor by the record's slot sequence. It never passes over a must-understand item.
3. **The class is in the number.** An old client cannot look up a code it does not know, so each block says which numbers are which: record kinds 5 and 6 may skip and 7 must understand (11.3); change type 3 must understand; system body codes 1 to 127 must understand and 128 to 255 may skip (below); every value tag must understand (11.2). A must-understand code wins over a may-skip one in the same byte: change type 3 must be understood in a record of any kind, so a record of kind 5 or 6 with change type 3 stops a reader (rule 4), and a reader never steps over it.
4. **An old client that meets a must-understand item it does not know stops.** A state link ends its subscription and subscribes again, once, so it takes a fresh picture, which holds the item already folded. If the picture holds such an item too, as a row with a new value tag would, it stops for good; it never loops. A log reader stops. Neither skips the item and reads on. What an old client that stops then tells the app is a name users read, so it is the owner's (question 33).

A value tag past the base set carries its own length (11.2), so the server's side and a reader of other fields can step over a value; a client that shows or folds the row still must understand it.

**System body codes** (the first body byte of a kind-4 record, section 8):

| Code | Record | Log | Class | Why |
|---|---|---|---|---|
| 1 | slot table | home | must understand | It routes writes and reads |
| 2 | group record | home | must understand | Members, leader hints and incarnations |
| 3 | version | home | must understand | A raised version may change the bytes that follow |
| 4 | fold version | every group | must understand | A client folds rows too; a fold version it cannot run would fold them wrong |
| 5 | members | home | must understand | *Slice 2's draft* (HEAL 3.4): a client follows the group's addresses by it |
| 6 | resource version taken up | every group | must understand | *Slice 2's draft* (HEAL 3.4): a raised version may change the bytes that follow, as code 3's |
| 7 to 127 | free | | must understand | |
| 128 | settings | home | may skip | Servers judge by it; a client learns its effects from answers |
| 129 | settings version taken up | every group | may skip | The same |
| 130 | move entry, with its own kind byte (question 13) | the source's and the target's | may skip | A client follows a moved slot by `END`, `moved` and the slot table |
| 131 | recover | the recovered group's | may skip | *Slice 2's draft* (HEAL 3.4): a client learns its effect from the new incarnation |
| 132 | placement | every group | may skip | *Slice 2's draft, since G0's review* (HEAL 3.4): where the group should be; a client follows its members and leader |
| 133 to 255 | free | | may skip | |

## 12. The open questions

Each closes by a model, a probe of slice 0, a timing in slice 1, or an owner's card. The draft pick stands until then.

| # | Question | Draft pick | What closes it |
|---|---|---|---|
| 1 | Is the base encoding least-significant-byte-first with shortest-form varints? | Yes | Slice 1's codec guard between the Rust kernel and the TypeScript client |
| 2 | The value's encoding: a tagged binary form, or JSON with a tagged escape (V5-9 put it off; READY says decide before the shapes are fixed)? Do object keys keep their order? Does a field set to `undefined` come back? | **Closed: tagged binary, keys in JavaScript's own order, `undefined` kept** (section 4). The encoding by probe P4-perf's timing; it changes no value a user can store. The other two parts are the builder's since V5-43 item 4: by its reading fixed before the run, the probe [probes/p4-perf/values/](../probes/p4-perf/values/README.md) found no clear winner on either, so the draft picks stand. `undefined` is kept with `data` 5's two laws: a field write of it to a field the row lacks writes nothing, and a remove of a field that holds it removes nothing | Closed 2026-11-30. Under V5-40 it opens again only on new evidence, such as apps that write one resource's rows in many key orders |
| 3 | One shared log per process, or a journal plus group segments (V5-9 put it off; as drafted every entry is written twice)? Does slice 1 write group segments at all? | Slice 1 writes the journal only and never cuts it; segments are drafted in slice 2 | An owner's card before slice 2, with slice 1's write timings. *Closed by slice 2's draft (2026-12-21, HEAL 2.10 and 3.1): a journal plus group segments, slice 2's since V5-62 moved `journal.9` there; the group segment, the reserve and the snapshot are named in 6.1 and drawn in 6.9* |
| 4 | Is a batch one Raft entry with its own index, with offsets counting records apart? Or is each record an entry? | **Closed for the batch: one entry per batch, offsets counting records apart, and the batch carries its base offset but not its index** (5.3 field 4, dropped). The leader makes a batch's bytes when it seals it, before Raft gives the entry an index, and Raft names each entry's index itself: an `APPEND` names the index before its entries (7.4) *(reasoned)*. models/leader-path's world proposes each batch to the Raft port as one entry *(checked: `crates/sim/src/lead.rs`)* | Closed 2026-12-03 for the batch, for slice 1's kernel. **The journal's half closed 2026-12-16** by a draft edit of slice 1b (spec/SHELL.md 3.1). Before it, neither a batch nor its journal row held an index, so boot had to find each batch's index from its place among its group's rows since the last cut, or from a field the row added. Now a row of kind 1 is an entry and carries its index, term and type (6.3), so boot reads each batch's index from its row; and a cut row keeps its index (6.5 field 2), which boot cuts by. `wire` follows at step H3 |
| 5 | How long are the ids: resource, member, peer, session? Who makes a session id, the client or the `#sessions` registry? How is a Raft peer id tied to a disk incarnation? | 16 random bytes for a resource and a member; 8 random bytes for a peer and a session; the registry refuses a session id already taken. A session's id keeps bit 63 clear, which marks a deriver reader's stream, and is never 0, the id of a slot leader's own stream (5.2 field 5). In slice 1 (a draft edit of slice 1b, spec/SHELL.md 2.7) a member's peer id is not random: it is the first half of the member name a member's `HELLO` carries (7.3 field 5), worked out from `hosts`. The disk incarnation is drawn once a dir (6.2 field 6), and nothing ties the two before slice 2 | The founding model; a model of sessions; slice 1. Still open after slice 1b's draft edit, for the disk incarnation and for sessions *Found at HK's review (2026-12-18): while a client may pick its session id, the kernel's stream table, which starts its probe by an unkeyed mix of the stream and the slot, can be crowded into one place by ids picked for it; the answer to who makes a session id closes it, before SHAPES is fixed at slice 1's end, or the table's start is keyed (crates/kernel/DESIGN.md 7.2, "The stream table's `start` is unkeyed").* *Answered on 2026-12-20 (V5-61 item 3): the table's start is keyed, under the group's own key, whoever makes a session id (crates/kernel/DESIGN.md 2.2, "The stream table's start, keyed").* *Closed for the peer id by slice 2's draft (2026-12-21, HEAL 2.1, 3.1 and 3.3): a peer id is a hash of the member name and the disk id (section 2), in the boot record, `HELLO` and every Raft verb. Still open: who makes a session id* |
| 6 | Does a journal row or a Raft message name its group in full (18 bytes), or by a short number agreed per process or per link? | In full | Slice 1's counted pin on bytes per record |
| 7 | How are a version's 63 bits split between epoch and sequence? (The alphabet is settled: Crockford's base 32, CONNECT 3.) `data` 5 keeps a row's version in a 64-bit float column, exact only up to 2^53; with 16 and 47, a version passes 2^53 once a slot's epoch reaches 64. So either the split keeps versions under 2^53, or `data` keeps two 32-bit columns, or a bigint form | 16 and 47 | **Slice 1**: a timed pin ([slices.json](slices.json)) reads a version's text for a slot at epoch 0 and at a raised one, and the split stands unless it misses. E-62 missed its 50 ns bar once a slot had moved, when a move raised the epoch, and came back near it with the epoch's digits made once per slot. Now only a recovery, a lost give-up (`slot-table.11`) and a restore raise the epoch *(reasoned)*, and 47 bits keep a mark's 2^45 room (3.2) |
| 8 | Where does a slot's epoch ride: in every record, once per batch, or only in the slot's open entry and once per slot in a `DELTA`? | The open entry and the `DELTA` | The slot move's model (slice 3); it is on the list of fields open past slice 1 |
| 9 | Write numbering: one number per stream, or the five high marks (P5)? Which fields does a record and an `ASK` carry for it? | **One number per stream: settled by P5 (V5-30).** A write carries its stream, its number, the number before it and the floor (`stream-numbers.2`, `stream-numbers.9`). **Closed for slice 1.** A record carries its stream `u64`, its number `varint` and the floor `varint` (5.2 fields 5 to 7). An `ASK` carries its stream `u64`, its number `varint`, the floor `varint` and the number before `varint` (7.5 fields 5, 6, 7 and 10), as the leader-path model's ask does. The number before is judged at the leader and not logged | Closed 2026-12-03 for slice 1's kernel: a record, then the ask, before the ask's golden files. Closed 2026-12-07 for a deriver reader's stream: bit 63, the name part, the source slot (5.2 field 5). Drafted 2026-12-07 at the kernel's stage D for a slot leader's own stream: the id 0, and a floor of the record's own number (5.2 fields 5 and 7), the leader-path model's picks. Still owed: how a run's stream gets its `u64` (5.2 field 5), by the server's build; the name the link refuses an outside ask in stream 0 by (11.7; slice 1b); and how an ask of more than one write takes its numbers (7.5) |
| 10 | Does the frame's checksum cover message bodies that hold no batch? | Yes: everything but batch bytes, which have their own. A `DELTA`'s records are not a batch (7.6), so the frame's checksum covers them. Slice 1 builds on this reading | Slice 1's link timing; the decoder's fuzz test |
| 11 | How do etcd's message types map onto the seven Raft verbs (heartbeat, its answer, read index, snapshot status)? Is the follower's early report a flag on `APPENDED` or a verb? What are a member change's bytes? What do `QUIET`, `REPAIR` and `REPAIRED` carry? | Flags on `APPEND` and `APPENDED`; etcd's own member change. **Closed for slice 1 for the flags** (a draft edit of slice 1b, spec/SHELL.md 3.2): a heartbeat is `APPEND`'s bit 0 and its answer `APPENDED`'s bit 1; a read index is asked by `APPEND`'s bit 3 and given by `APPENDED`'s bit 3; bit 4 on either says a context follows (7.4). Still open: snapshot status, with `SNAPSHOT` (slice 2); the early report; a member change's bytes, since slice 1 writes no member change; and what `QUIET`, `REPAIR` and `REPAIRED` carry | Closed 2026-12-16 for slice 1's flags. The rest: P1's port; the repair model with lost and doubled messages (slice 2); the answer-stage step. *Closed but the early report by slice 2's draft (2026-12-21, HEAL 3.3): a member change is Raft's own entry of type 2 with etcd's change (7.4), never a batch; `QUIET` takes a kind byte, `REPAIR` and `REPAIRED` name the batch by index and term; snapshot status is the receiver's `APPENDED` after its install, as etcd's, or a `SNAPSHOT` sent back with its refused bit (7.4). Still open: the early report* |
| 12 | Do the directory's announce, take back and look up need verbs of their own? | Not drafted. *Slice 2's draft (HEAL 2.13, 3.2): four verbs of their own in the link block, `ANNOUNCE`, `WITHDRAW`, `LOOKUP` and `LISTING` (7.3, 11.1), on links of role 3* | The model of founding and the directory together (slice 2). *Closed by slice 2's draft (2026-12-21)* |
| 13 | The bytes of the home log's records: settings, the slot table's version, the fold version, the move entries and the carried set. Do a move's order and its `ready` need a verb? | Not drafted beyond section 8. *Slice 2's draft (HEAL 3.4): section 8's bytes for every record but the move entries* | The one-commit slot move's model (READY M6), slice 3. *Closed but the move entries, the carried set and the slot's version by slice 2's draft (2026-12-21); those stay slice 3's* |
| 14 | How big is the journal row's own checksum, and does it also cover a small body? Does a term and vote row keep etcd's commit index? | 4 bytes, the same algorithm; yes; yes | Slice 1; the power-cut test |
| 15 | How big is a journal segment, how many are made ahead, and what does its name carry? | 64 MiB *(a guess)*; one ahead; the epoch and the first chain number | P7 on real disks |
| 16 | Are the lock file, the boot record and the resource id file text or binary? | The lock is one line of text, as v4's; the others are binary with a checksum | Slice 1 (the lock's rules are v4's code and tests). *Closed for the resource id file by slice 2's draft (2026-12-21, HEAL 3.1): binary with a checksum (6.10). The lock's encoding stays as slice 1 leaves it* |
| 17 | Does a `DELTA` carry the log's record bytes untouched, session and call ids included, or a form made for readers? | Untouched; old clients cope by 11.11 | **The bytes: slice 1**, by PERF-11's pin. **The privacy half stays open past slice 3**, plainly because no reader is untrusted before the door: v5 runs on a trusted network until slice 7 (V5-24 item 2), and the door's model is owed there. If it finds a reader must not learn a writer's stream, the likely fix is a rule that ties a stream to the link that made it, not a byte change *(reasoned)* |
| 18 | Which code cuts a slow link in slice 1, before credits exist? `busy` has two meanings in the record | **Closed for slice 1: `backpressure`**, on an `END` for each of the link's subscriptions, then the link closes (`subscribe.31`) | Closed 2026-12-07 for slice 1 (client/DESIGN.md 3.2). `busy`'s two meanings stay an owner's card |
| 19 | Does a refusal travel as a number or as its name? Which codes never travel? | A number, one byte. Slice 1 builds on this reading (client/DESIGN.md 3.2) | Slice 1's codec guard |
| 20 | How is an op encoded? Slice 1 builds no op: its one conditional write is the `version` guard (7.5 field 15) | **Closed at slice 4's A2**: 7.5 field 16 behind the ask's more-flags bit 5, the operand the change's value; the record holds the result; the done answer carries it in field 10 (spec/SURFACE.md 5.6) | Slice 4, with `judged-writes.2` |
| 21 | Where do a row's expiry time and `while: 'session'` ride in a record? | **Closed here**: more-flags bits 0 and 1; the expiry time is a field after the change (5.2 field 12), and `while: 'session'` needs none | **Slice 1**: fixed for the build with the record; slice 4 builds them |
| 22 | How are L2's tables laid out in a snapshot? How is a big picture or snapshot cut into parts, and is each part checked? | Rows in blocks with a checksum each; tables not drafted. *Slice 2's draft (HEAL 3.5): each table in blocks as the rows; a snapshot sent in chunks of 64 KiB or less, each with its place, inside a frame's checksum* | Slice 2; each table's own model. *Closed for slice 2's tables and the `SNAPSHOT` verb by slice 2's draft (2026-12-21; section 9, 7.4). The fence table's and the caller keys' entries are drawn empty, and fill in slices 4 and 6* |
| 23 | Does the tape checksum its events? How long is its window, and which config key sets it? | **Closed for slice 1: no checksum of its own**; a torn last event at a file's end is cut on read, as a torn journal row is (`journal.5`). The window is a size in bytes, a dial of the shell, with no config key in slice 1 (10.4) | Closed 2026-12-07 for slice 1 (spec/RECORDER.md, its pick 19). Slice 1's two recorder pins time the window; a checksum or a config key comes back only on their evidence |
| 24 | What exactly crosses the line: the log's own batch bytes, or a leaner form for the fold? Who stamps writer time? | **Closed by V5-42 and probe P4-perf.** On a server the fold is the kernel's: notices cross (10.6), lean while nothing listens, and an ask to run crosses, with its row only for a write with a synchronous app rule, from slice 4 (10.3); committed batches cross only for a log reader in this process. The kernel stamps writer time (`writer-time.2`, `writer-time.3`), so no clock reading crosses | Closed 2026-11-30 |
| 25 | Which raw health numbers does Rust hand up, and in what layout? | Section 10.5 | Slice 1 (the least), slice 2 (whole, OPS-02) |
| 26 | Where do the resource check and the method table ride? The record's reading is not modelled | On a resource's first `ASK` on a link, and its answer (7.5 fields 4 and 12). In slice 1 a hint `ASK` goes before a first `SUB`, and no check rides a `SUB`. The answer carries the layout and the groups, since slice 1 has no home log records | **Closed for slice 1** (2026-12-14): slice 1's client model takes two resources on one link (`orders` and the deriver's `totals`), and it passes (models/client), so the answer here stands for slice 1. The method table's version (7.5 field 11) still waits, on `methods.6` (slice 4) |
| 27 | A record may be 1 MiB and a batch 1 MiB. What is the largest record that fits a batch with its header, and is a bigger one cut across frames or refused? *Widened 2026-12-07, at the server page's S3f:* nothing yet holds a `flow` message under the 4 MiB frame cap (`links.4`): a picture's part holds whole rows, and a row may be 64 MiB (section 1), so a part can pass the cap; the peer refuses the frame, and the client subscribes again into the same picture, for ever. What does an oversize message become? | A record: refused `too-large`. A message: `flow` holds each under 2 MiB, half the frame cap; a picture's part cuts a row past its budget across parts (7.6 `SNAP` fields 3, 5 and 9 to 11; client/DESIGN.md 2.10, "Every message under the frame cap"); a `DELTA` is not cut, and a batch too big for one faults its group | **Messages: closed for slice 1.** A row past the 8 MiB queue cap still ends its subscription `backpressure`: open (client/DESIGN.md 7.2 item 7), before 1b's real runs |
| 28 | The fields of `DOOR` and `DIAG`; how a frame sits in a WebSocket message; what TLS changes in "encode once" | One frame per WebSocket message; the rest not drafted | Slice 1b's TLS timing; slice 7 |
| 29 | The text of an attempt id; a tighter cursor for runs of slots | **The text, closed by V5-49 item 2**: the stream id in hex, a dash, the call id, which every `ASK` carries (7.5 field 19). The cursor: no run packing | Slice 1; the read-cost timing |
| 30 | Does a mark name its reader as text in every record, or by a number set once? | **Closed for slice 1: a number set once, the stream id** (5.2 field 5). One name holds each name part for good: a `claim:{h}` row, written once under a version guard of 0, names it, and a life that finds another name there stops before its first record (server/derive/DESIGN.md 2.3). A marked record is now a plain one's size, about 12 bytes less near sequence 300 *(reasoned from the field widths)* | Closed 2026-12-07 for slice 1, with the deriver page's counted pin on bytes per record (its 5.6). E-61's run under stream numbers (its 5.5) checks the three rules again before the deriver's sign-off |
| 31 | Does a `moved` answer, and an `END` with code `moved`, carry the slot's row and its version, so that a client that keeps only the newest row (`slot-table.6`) takes it? Which version does a target that gave a move up name (`slot-move.23`)? A leader's refusal during a transfer is a `moved` with no row, whose `where` a client takes as the leader of the slot's group (`route-smart.1`, `writer-judging.11`; 2026-12-03). So if a slot that moved is answered with no row too, the client cannot tell the two apart, and the transfer's refusal needs a code of its own | Not drafted | A model of versioned routes with a give-up, slice 3 |
| 32 | How does a picture list the slots its group handed off and where each went (`subscribe.39`)? | Not drafted | Slice 3 |
| 33 | An old client that meets a must-understand item it does not know stops (11.11): a log reader at once, a state link when its fresh picture holds the item too. What does it tell the app? | Not picked | The owner, before the first public release: it is a name users read (V5-40). Before that release no old client exists |
| 34 | Where does a key's row end in a record and an ask: a count in the bytes, or the resource's depth (`record-key.1`, `call-path.1`)? | A count in the bytes: 5.1 field 2 is two lists, the row key's steps, then the field path's steps. The simulator's world holds rows at depth 1 and at depth 2 in one resource, so its readers cannot take the depth from the resource (5.1). A draft that gets hard to undo (section 0). The two lists do not settle every case: an ask's path for a call aimed at a whole partition at depth 2 is one row-key step, which reads like a depth-1 row's key. So `call-path.1`, which checks a call's path against the place its method declares (a row or a partition), still needs the resource's depth either way | Before this page is fixed for the build, at slice 1's end: keep the two lists, or bring the simulator's world to one depth per resource (its keys and the partition digests, then a new record run of models/leader-path) and keep one list |

## 13. What this page did not do

- No byte on this page has been through a write. That is slice 1's job.
- No golden byte file exists yet. Each frame and journal batch gets one when it is fixed for the build.
- The store's objects are not drafted but one: the resource id object, drawn in 6.12 as slice 2's draft (`genesis-conditional-create.1`; HEAL 3.1). Old segments, snapshot layers and the restore mark come after the first build ([later.json](later.json)).
- The fields of served views, pages, scans, the merger's feed, sagas, locks, queues and forks are not drafted. They come with their slices.
- The mechanism names under each shape are the ledger's. A name marked (later) is not in the first build: its rules are in [later.json](later.json), or not written yet, and the shape only keeps room for it. A rule id in backticks, such as `journal.3`, is checked against the ledger by `tools/ledger-gate.mjs`. The ledger's `touches` field is the checked form of the same links.

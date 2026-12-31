# wire

The bytes of [SHAPES](../../spec/SHAPES.md), and nothing else: this crate writes and reads the byte forms the page draws, and holds the edit laws on a value's bytes (a field set or removed inside a row). It keeps no state, makes no decision and holds no rule marker: its caller gives any cap or bound, and judges whether a term or a group is right. `kernel`, `flow`, `directory` and `io` call it, and so do the simulator, the codec guard and the benches. The TypeScript side has its own codec, held to the same golden files.

## The files

Each file's head has its fields, its legal form and what it refuses.

| In `src/` | Holds | SHAPES |
|---|---|---|
| `lib.rs` | `Refused`, the reasons bytes are refused | |
| `code.rs` | the refusal codes fero's own code writes or acts on, each number once | 11.7 |
| `num.rs` | whole numbers, the strict `Reader`, the one bridge to `usize` | 1 |
| `text.rs` | runs of bytes, and text | 1 |
| `crc.rs` | the checksum, and that of two runs from each one's own | 1 |
| `slot.rs` | a partition's slot, from its hash | 2 |
| `version.rs` | a version, as a position and as a number | 3.1, 3.2 |
| `cursor.rs` | a cursor, and the slots that messages hold | 3.3 |
| **Rows and the log** | | |
| `value.rs` | a value: written, read, walked, compared; `Keys`, the room a read needs | 4 |
| `edit.rs` | a field set or removed inside a value's bytes, by `data` 5's laws | 4 |
| `change.rs` | a change: its key, `at` and the value | 5.1 |
| `record.rs` | a record in the log | 5.2 |
| `batch.rs` | a batch: sealed under one checksum, read once, opened again | 5.3 |
| `system.rs` | system records, and the `ASK` that carries one | 7.5, 8 |
| **Links** | | |
| `frame.rs` | a frame, and the walk of its messages | 7.1, 7.2 |
| `parts.rs` | a peer's frame read into its parts, for a server's link thread | 7 |
| `link.rs`, `link_heal.rs` | `HELLO`, `PING`; the soft directory's verbs, `HINT` | 7.3 |
| `raft.rs`, `raft_heal.rs` | votes, appends, `TIMEOUT-NOW`; snapshots, quiet, repair, transfer, leave | 7.4 |
| `ask.rs`, `op.rs` | an `ASK` and the parts the judge reads; an op and its number work | 7.5 |
| `again.rs` | an `ASK` with one meaning but not in its legal form, made legal (`links.5`) | 7.5 |
| `answer.rs` | an `ANSWER`, and the resource check's answer | 7.5 |
| `flow.rs` | `SUB`, `SNAP`, `DELTA`, `END`, `CREDIT` | 7.6 |
| **Disk, and the line to JavaScript** | | |
| `file.rs` | the header each binary file starts with | 6.2 |
| `journal.rs`, `rows.rs` | a journal segment and its rows; repair, install and member change rows | 6.3 to 6.7 |
| `snapshot.rs`, `groupseg.rs` | a local snapshot; a group's own segment | 6.8, 6.9, 9 |
| `ids.rs`, `marks.rs` | the store's id object; a copy's bad marks and unsure mark | 6.11, 6.12 |
| `start.rs` | a group's `start`: what a hold stands on | [DISK](../../spec/DISK.md) 2.4, 3 |
| `tape/` | the recorder's tape: `event` and its writer, `read` the strict reader, `hands` the hand-offs, `lists`, `pointed` a frame with its batches left out, `fnv` the digest | 10.4 |
| `step.rs` | what a handler hands down: a root call's end, a step's questions and what is said to them | 10.2 |
| `line.rs` | the line's numbers: its calls, a take's item kinds, the kinds of health row | 10.1, 10.3, 10.5 |

`link_heal`, `raft_heal`, `system` and `rows` have readers of their own. The frame's walk takes the directory's four verbs, and `parts` a `LISTING` from a directory (role 3) alone; a log's batch takes a system record, checked by `system`'s reader and walked as one to skip; the walk, `parts` and the plain readers of a record, an `ASK` and a journal row still refuse the other verbs, kinds and rows ([HEAL](../../spec/HEAL.md) 6 says what joins them).

## Using it

- **Writers** append to a buffer the caller owns and mostly write what they are given, legal or not. The strict read is the check.
- **Reads** take one legal form (only `again` takes more). They never panic: a refused read names its reason and leaves the reader where it was.
- **Keep the `Keys` room** from read to read. A warm one makes no heap call.
- **Read strictly once, then walk.** `batch::read` checks every record; `Batch::records` steps over them by structure. `batch::open` takes bytes this process has read before, by the mark that read gave.

## Golden files

They catch a mistake that a writer and its reader share. Each `golden/*.txt` is one case:

    = {"form":"varint","value":"128"}
    80 01  # SHAPES 1 varint: 128, the low seven bits (0) with "more" set, then 1

First the meaning, after `= `. Then hex bytes, each line with `#` and its SHAPES field.

**Making one.** Edit SHAPES first if a byte changes. Lay the bytes field by field from its tables, by hand or by a throwaway script that uses no code of `wire`. **Never paste what a writer here printed.** Take a checksum from elsewhere (Python's `zlib.crc32`), and a hash from its definition. A `bad-` file holds bytes the page makes illegal, with **one fault only** and the rest right, the checksum too: SHAPES fixes no order of checks, so two readers may name two faults differently. (`bad-frame-too-big` alone has two.) Then add the case to its test.

**Checking.** A good file's meaning must write its bytes, and its bytes must read as its meaning. A `bad-` file must be refused by the name it gives. A file with no case fails, as does a case with no file. When a test and a file disagree, SHAPES says which is wrong.

| Names, also after `bad-` | Cases in `tests/` | Second reader, sharing no code |
|---|---|---|
| all not named below | `golden.rs` | the [plain codec](../sim/tests/plain_shapes.rs), the [client's codec](../../client/test/golden.test.ts); for values, texts and varints the [world's](../../world/test/bytes.test.ts) |
| `root-end-`, `step-` | `step.rs` | the [server's tests](../../server/test/ask.test.ts); for `step-` the plain codec too |
| `frame-`, `msg-`, `cursor-` | `golden_link.rs` | the client's codec |
| `raft-` | `golden_link.rs` | none |
| `tape-` | `tape.rs` | the world's, for line calls |
| `again-`, `journal-` | `again.rs` (keeps no list), `journal.rs` | none |
| `heal-` | `golden_heal.rs` | none |

Run the second readers too. A new `form` fails the plain codec's test until its `ELSEWHERE` lists it, and a new value, text or varint moves a count in the world's test.

**The meaning** is one JSON object: `form` names the bytes, then come its fields (as the tests print them), or `refused` and the reason. A whole number is a decimal string, since some pass 2^53; bytes are lowercase hex, a float its 64 bits in hex, text ASCII with `\u` escapes. A value, step, guard, op, outcome or record body is an array that starts with its kind: `["object",[["a",["int","5"]]]]`. An absent field is `null`, but rare ones (`ttl`, `op`, `room`, `whole`, `reason`, `cut`, `piece`, `log`) are left out. An `again-` file gives the legal message and the strict read's answer to it. A `heal-` file names its form in `shape`. A `change-` file starts with its record's kind byte.

## Tests

`cargo test --release -p wire` runs all; `--test golden` runs one file.

| In `tests/` | Holds |
|---|---|
| golden tests | above; `journal` and `tape` also cut a torn end at every byte |
| `num`, `text`, `crc`, `slot`, `version`, `cursor`, `value`, `change`, `record`, `batch`, `ask`, `op`, `ttl`, `room` | each form written and read back, each refusal by name, and for most, seeded bad bytes |
| `frame`, `messages`, `raft`, `parts` | the same for frames and messages |
| `line` | `line.rs`'s numbers are the page's |
| `edit` | each law of `data` 5 by hand, then seeded edits against a model of it |
| `strict`, `fuzz` | random and changed bytes: no panic, one legal form. After changing a reader, run `fuzz` long (`WIRE_FUZZ_ROUNDS`, `WIRE_FUZZ_SEED`) |
| `alloc` | the hot writers and reads make no heap call once warm |
| `equals_time`, `speed_heal` | timed, so ignored; each head has its command |

`value.rs` has one unit test, a count of the bytes a compare reads. `node world/guard.ts` holds the edits to what `data` does, and `crates/sim/tests/step_readers.rs` holds two readers of a step's question to each other.

## Walls

`tests/rules.rs` reads the source and the manifest: `no_std` with `alloc`, no dependency or build script, no `unsafe`, float or hashed container, no `usize` outside `num.rs`, nothing read at build time, no code picked by the target. The native build (64-bit) and the WASM one (32-bit) must write the same bytes. No scan sees a `usize` the compiler infers, so `sh crates/wasm/compare.sh` compares the two builds.

## Why

The kernel's [design](../kernel/DESIGN.md) 2.1, 3.5 (golden files, fuzz), 3.6 (edits) and 3.7 (checksum); [SHELL](../../spec/SHELL.md) 2.7 and 3.2 (links, Raft verbs); [HEAL](../../spec/HEAL.md) 3; [SURFACE](../../spec/SURFACE.md) 5 (ops, batches, rooms, ttls); [RECORDER](../../spec/RECORDER.md) (the tape).

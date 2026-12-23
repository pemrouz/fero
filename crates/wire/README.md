# wire

The bytes of [SHAPES](../../spec/SHAPES.md), and nothing else. This crate
writes and reads the byte forms the page fixes: numbers and text, a
partition's slot, a version, a cursor, a value, a change, a record, a batch
and its checksum, on the wire a frame and the link messages of slice 1a,
the parts of an ask the judge reads among them, the Raft verbs members send
each other (since step H4a), and a hand-in. It also
holds the edit laws on value bytes: setting or removing a field inside a
value.

It holds no state and makes no decision. The kernel decides and calls this
crate for bytes, so the rule markers live in the [kernel](../kernel), and
this crate needs no dependency at all. Its own unit test build alone
(`cfg(test)`, never shipped and never seen by another crate) counts the
bytes every reader steps over, in `src/num.rs`: E3, the crate's one unit
test, at the end of `src/value.rs`, reads that count around each compare
of `equals`, so a compare cannot step over bytes it does not count.

The forms come in slice 1a, a few at a time, in the order of the kernel's
[design](../kernel/DESIGN.md) (section 6, stage A). Built so far:

| File | SHAPES | Holds |
|---|---|---|
| `src/num.rs` | 1 | `u16`, `u32`, `u64`, `varint` (the shortest form only), zigzag; the strict `Reader`; the one bridge to `usize` |
| `src/text.rs` | 1 | `bytes` and `text`: a length, then the bytes; text must be UTF-8 |
| `src/crc.rs` | 1, 5.3, 7.1, 9 | CRC-32/IEEE, slice-by-8, its tables built at compile time; `combine`, the CRC of two runs of bytes from the CRC of each and the second's length, for a frame's checksum over parts that several links share; `update_fnv` (slice 2's), the CRC and FNV-1a 64 carried on over the same bytes in one pass, for a local snapshot's blocks and digest |
| `src/version.rs` | 3.1, 3.2 | a version: as a position (two varints) and as a number below 2^63; the epoch and sequence split as one constant, `SEQ_BITS` (question 7, the owner's) |
| `src/slot.rs` | 2 | a partition's slot: FNV-1a 64 over its payload, masked |
| `src/value.rs` | 1, 4 | a value: tags 1 to 10, written, read strictly (one legal form: an int within `i32`, no key twice, at most 60 deep; past 16 keys, an object's keys are sorted in the caller's room, `Keys`), stepped over, walked one level at a time, and compared deeply (`find_tag`, the search for a tag at any depth the judge used until step B11, went at B11's review with no caller left); the float (tag 6) since step B11, its 8 bytes read as bits, never as a float, in its one legal form (a NaN only as `0x7FF8000000000000`, refused `OtherNan` in other bits; no whole number of `i32` but -0, refused `IntAsFloat`), so two values `by_value` takes are the same by `Object.is` exactly when their bytes are. The walk that reads a value also gives the tags it met at any depth (`Reader::value_tags`), which a change keeps (`Change::holds`), so the kernel needs no second walk to know a value holds bytes |
| `src/edit.rs` | 4 | `set_at` and `remove_at`: a field set or removed inside a value's bytes, each giving `Changed` or `Same`, by `data` 5's laws (NOTES 50) and its three edges (the kernel's design, 3.6); a step that names what a value inherits is refused; a path is a slice of steps or a change's `Steps`, walked in place (`FieldPath`); `leaf_span`, where a field write's old leaf sits, for a write in place (2.3); `set_each`, a run of one-step field sets on an object written in one pass, the bytes `set_at` of each in turn gives (spec/SURFACE.md 5.12) |
| `src/change.rs` | 5.1 | a change: its key as two lists of steps (each step a tag, 1 text or 2 number, then its payload), `at`, the value; a number step at or past 2^53 refused by name (`StepTooBig`), and a row key with no step (`EmptyKey`); the key's slot |
| `src/record.rs` | 5.2 | a record: written straight into a batch's buffer, its length worked out first, and read strictly in place; a change, an outcome (a key, then 1 a refusal and its code, 2 a remove of nothing, 3 a call taken, 4 a room write that made no record, its key the room's one step), an expiry (since slice 4's A3: a remove of a whole row and its reason, 1 to 4, in one form alone; `put_expiry_record`, `Record::reason`) or a deriver's bare mark, which names its output slot (`put_mark_record`); bit 6 on exactly the records of a deriver's stream (bit 63), from the stream alone when written, and either without the other refused at the read (`BadMark`); kinds 5 and 6 stepped over, and kinds 4 and 7 and change type 3 refused as things a reader must understand (11.11); the bytes after the known fields kept as the record's tail; `put_set_record` writes an update whose key is a change's and whose value is given apart, the plain set an op is logged as (slice 4's A2) |
| `src/batch.rs` | 1, 5.3 | a batch: `begin` reserves the 51-byte head, records go in place, `seal` fills the length and the count and adds one CRC over the rest; the read takes one Raft entry's bytes and checks, in order, the length, the CRC, the head, then each record strictly; once read, its records are walked by their structure, never strictly again, and `open` takes bytes read before, with the mark the read gave (`Checked`), checking only the length and the head and that the bytes carry the mark's length and checksum; `check` (since H4b's review) runs the length and the CRC alone, on a batch a member's `APPEND` carries, as it comes |
| `src/ask.rs` | 7.5 | the parts of an ask the judge reads, `AskParts`: the stream, the number, the floor, the copy number, the number before, the count, and one item, `ask::Item`: a write (the kind byte, the change's bytes as a slice of the frame, the guard, and whether bit 6 marks it a deriver's) or, since the kernel takes marks (the deriver's design, M2), a deriver's bare mark, kind byte `0x48` and its output slot, which `ask_item` reads; `check_mark`, the rule that bit 6 and the stream's bit 63 agree; and the whole `ASK`: `begin_ask`, `put_item` and `put_call` write it, `ask` reads it in its one legal form by kind (a write, a call or a hint; field 19, the call id, after field 8: 1 or more on a write and a call, 0 on a hint), and `Ask::parts` gives the judge's parts of a write, its item a write or a bare mark; since slice 4's A2 a write may carry more-flags bit 5 and then an op, field 16 (`ask::Write::op`, `put_ask_op_write`), only on an update with no `at` (`BadOp`); since its A3 bit 0 and then a ttl, field 20, before an op (`ask::Write::ttl`, `put_ask_more_write`), on the same (`BadTtl`); and bit 6 alone, a room write (`ask::Write::room`, `put_ask_room_write`), in one form (`BadRoom`) |
| `src/op.rs` | 4, 7.5 | an op (since slice 4's A2): field 16 written and read strictly (`Op`: add, max, min, an add with bounds whose bounds byte names a min, a max or both, never none, merge, and since slice 4's A3 touch), and the numbers an op works on: a value of tag 5 or 6 taken as a binary64 by its bits, written back in its one legal form, and add, max, min and JavaScript's `<` worked in whole-number arithmetic, since the kernel holds no float (round half to even, subnormals, infinities, NaN as its one canonical form, `-0` as JavaScript keeps it) |
| `src/again.rs` | 1, 4, 7.5 | the read that encodes again (`links.5`; server/DESIGN.md 2.11, as built at S3a): `again::ask` walks an `ASK`'s body in 7.5's field order, field 19 after field 8 since S3c, and writes its legal form into the caller's buffer, a long `varint` (1 to 10 bytes) in its shortest form, a float holding a whole number of `i32` other than -0 as tag 5, a NaN in any bits as the one NaN, every other byte as it stands; it refuses by name what has no single meaning (`BigVarint`, `IntTooBig`, `BadTag`, `BadCode`, `BadKind`, `MustUnderstand`, `BadGuard`, `BadStep`, `TooDeep`, `PastEnd`), and leaves every other fault, a key named twice among them, to the strict read of what it writes; a legal body comes out the same. Golden files `again-*` and `bad-again-*`, read by `tests/again.rs` |
| `src/frame.rs` | 7.1, 7.2 | a frame: `begin` reserves the 12-byte header, each message goes in place (`begin_message`, `end_message`, its length filled last), `seal` fills the header and one CRC over it and the messages, leaving out the batches an `APPEND` carries (`body_crc`, since step H4a); a part several frames share, such as a `DELTA`'s records, can be left as a gap and named by a `Splice`, whose CRC `seal` combines in; `head` reads the header alone, `read` a whole frame: the header, the cap its caller gives, the CRC, then the walk of each message's verb, flags and length; a verb listed but not read yet (`DOOR`, `DIAG`, `SNAPSHOT`, `QUIET`, `REPAIR`, `REPAIRED`, `CREDIT`) is refused as `VerbNotYet`, one not listed as `BadVerb`, and a flag bit the verb does not name as `BadFlags` |
| `src/cursor.rs` | 3.3 | a cursor, and its run of slots that messages hold (`slots`): a count of at most 4,096, slots strictly rising and below 4,096, each with a position; a count of 0 only where the caller allows it (a `SUB`'s "from now"); format 1, the one slice 1 reads |
| `src/link.rs` | 7.3 | `HELLO` (a role of 1 or 2, a client's member id zero) and `PING` (the clock, and draining and retiring in its flags) |
| `src/raft.rs` | 7.4 | the Raft verbs of slice 1 (since step H4a): `VOTE`, `VOTED`, `APPEND`, `APPENDED` and `TIMEOUT-NOW`, each with the common four (the group, from, to, the term); a writer each (`put_vote` and so on; an `APPEND`'s entries go in place between `begin_append` and `end_append`); `read`, each in its one legal form, every term and index at most the bound its caller gives (`links.7`, `MOST` = 2^62 - 1), past it `RaftTooBig`; an `APPEND`'s entries walked by their structure, each with its index; `covered`, the bytes of an `APPEND` a frame's checksum takes |
| `src/answer.rs` | 7.5 | `ANSWER` in its one legal form (a code 0 or one of 11.7's 72; which flags go with which code; fields 6 to 9 present exactly with the codes that carry them; field 11 in every answer; a done answer may carry both a version and a result, an op's since slice 4's A2), and the resource check's answer: the layout as the whole map (runs from slot 0 covering every slot once, in order, two touching runs never of one group, every run's group listed), and the groups, their numbers strictly rising, each with its members and a leader hint that names one of them or none |
| `src/flow.rs` | 7.6 | `SUB` (selectors 1, 2 and 3: the whole resource, a partition's link and a one-time read, the last two in state mode alone, with the partition's key of one step, and a partition's link with a cursor of one slot at most; modes 1 and 2, the cursor), `SNAP` (format 1, its part in its flags, its place with its last part, a `u32` count of rows filled in last, rows of key, version and one value; a row cut across parts, its whole length and first piece in one part, its next pieces each at the start of the next, flag bits 2 and 3, question 27), `DELTA` (the slots touched, at least one, then at least one run: a time step, a count of at least one and the records, each read strictly as 5.2, then walked by their structure) and `END` (the codes 7.6 names, `where` with `moved`, the earliest place with `expired`) |
| `src/tape.rs` | 6.2, 10.1, 10.4, 11.10 | the recorder's tape (`spec/RECORDER.md`): the file's header (file kind 3, version 1), each event as a kind, a length and a body, written and read strictly, every call's input as 10.1 draws it (a listen's field paths, a read's operands by its form, an open's name and options); a log read, kind 21, in its three forms: where the log starts, its first kept index and the cut's positions, each slot named once, rising, below 4,096, an entry by its index, and since step H4b Raft's read-back (form 4: a group, its first index and a count of entries, at least 1, each entry's row by its chain number in a strictly rising list, `chains` and `put_chains`, link and sub number 0); since step H4b, slice 1b's bodies of kind 4, the durable mark as a chain number, and kind 6, a boot's piece of rows, its first and last chain numbers and whether it is the last; a frame, a `HELLO`, a `SUB` or `END` message and the hand-in buffer carried whole, a frame and a message checked only for being one whole one by their length; an entry's batch, one at most, by journal pointer in a log read, kind 21, since R1b (a pointer is made from a pair, `(first, count).into()`, so the kernel need not name its type); kind 18, a Raft fact of slice 1a, retired at H4c's step 4: neither written nor read, it is refused as a kind the reader does not know (`kind::RETIRED`, `bad-tape-kind-18`); the whole file's read cuts a torn last event and says how many bytes it cut, and refuses any other wrong byte, saying where; a running FNV-1a 64 for the effects digest. Since slice 1b's HT1 (spec/SHELL.md 2.15), three kinds for kernel threads a group: kind 23, a hand-off between threads (`Hand`, its 12 forms, `put_hand` and `read_hand`; a list of sessions by `put_sessions` and `sessions`), kind 24, the front thread's record of a line call (`Called`: the call's number, its input as 10.1 draws it, and for a take the threads it gathered from), and kind 25, a frame a thread takes in part (`Part`, and `PartPointed` in kind 1's pointer form: the frame with the thread's list of its messages, rising, `put_rising` and `rising`); the file that held the first kind not known is now `bad-tape-kind-26`. Its reasons for refusal are its own, `tape::Bad`, with a field's refusal inside. Golden files `tape-*` and `bad-tape-*`, read by `tests/tape.rs` |
| `src/file.rs` | 6.2 | the file header every binary file starts with, one writer and one reader for each kind: the magic, the file kind and format version the reader is given, the reserved byte, the lease epoch, the member id and the CRC; every field read before any is judged (since R4; the tape's header goes through it) |
| `src/journal.rs` | 6.3 to 6.6, 11.5 | a journal segment and its rows (since R4; `spec/RECORDER.md` 5.1, as built at R4): a segment's head (6.2's header, file kind 2, version 1, the first chain number, never 0, and the "from the reserve" byte, 0 or 1), and a row's 40-byte head (kind 1 to 3, the reserved bytes zero, the body's length, the chain number, the group, the CRC over the head, and over the body too for a term and vote, 24 bytes, or a cut, 16), then its body; a batch's body is carried whole, not read. A kind 1 row's head CRC is checked before its body is taken, so a length gone wrong is refused, not read as a torn end. The whole segment's read wants each chain number one more than the last, cuts a torn last row and says how many bytes it cut, and refuses any other wrong byte, saying where. Its reasons are `journal::Bad`. Golden files `journal-*` and `bad-journal-*`, read by `tests/journal.rs`, their checksums worked out apart from this crate |
| `src/boot.rs` | 6.2, 11.4 | the boot record (since slice 1b's H2; spec/SHELL.md 2.4, as built at H2): 6.2's header (file kind 1, version 1), then the project (`text`), the retired folder's epoch (0 for none), the end, a bound in that folder (`u64`), and the peer id, with a CRC over those four fields; the whole file's read refuses bytes after the record. Its reasons are `boot::Bad`. Golden files `boot-*` and `bad-boot-*`, read by `tests/boot.rs`, their checksums worked out apart from this crate |
| `src/hand.rs` | 10.2 | a hand-in, what one turn of one ask's app code hands down: the group (18 bytes; all zero is group "none", a root call's end), the ask it answers, how the turn ended (0 goes on, 1 ended with its return value, 2 refused with its code and its reason), a count that is always there, then each change as its number in the run and one write of an ask; `put_hand_in` and `put_number` write it, with `ask::put_ask_write` for each write; the read is strict and in place and takes one legal form (`BadHand` for an outcome past 2, a refusal code of 0 or one SHAPES 11.7 does not name, a change after a code other than `threw`, a number of 0 or not above the one before it, and group "none" with outcome 0 or with a change; `BadMark` for a marked write; `BadRoom` for a room write; `BadOp` for a touch; `BadKind` for a bare mark; `Trailing` for a byte after the last change, where the bytes hold one hand-in); once read, its changes are walked by their structure, with no room for keys |
| `src/parts.rs` | 7.1 to 7.6 | a frame from a peer read into its parts (since slice 1b's H5; spec/SHELL.md 2.7, as built at H5), what a server's link thread hands the kernel: `read` takes the frame under the cap its caller gives, its version, then each message by its verb's strict reader, and gives each one's verb, flags and where its legal body lies, in the frame or in the parts' own buffer, and an `ASK`'s kind and stream; from any peer `PING`, `ASK`, `SUB` and `END`, from a member also `ANSWER` and the five Raft verbs, and never `HELLO`, `SNAP` or `DELTA` (`BadVerb`); the caller's `Limits` give the version, the frame's cap, each `APPEND` batch's cap (`TooBig`), the Raft bound (`links.7`) and whether an `ASK` in a form with one meaning is written again (`links.5`). A batch's checksum and the link's own state are left to the caller. `tests/parts.rs` |
| `src/rows.rs` | 6.3, 6.7, 7.4 | slice 2's journal rows (step GW's first half): a repair (kind 4), an install (kind 5) and an entry of type 2, a member change; `Reader::any_journal_row` reads a row of any kind as strictly as slice 1's reader, which is left as it was and still refuses them |
| `src/raft_heal.rs` | 7.4 | slice 2's Raft verbs, `SNAPSHOT`, `QUIET`, `REPAIR`, `REPAIRED`, `TRANSFER` and `LEAVE`, each with the group's incarnation after the group; and the two new bits on slice 1's verbs, `APPENDED`'s bit 5 and `TIMEOUT-NOW`'s bit 0, read by `read_said`, which reads slice 1's bytes as `raft::read` does. Apart from `raft::Raft`, which the kernel matches in full |
| `src/link_heal.rs` | 7.3 | slice 2's link verbs: the soft directory's `ANNOUNCE`, `WITHDRAW`, `LOOKUP` and `LISTING`, and `HINT`, whose place list, as a placement record's, names no machine twice |
| `src/system.rs` | 7.5, 8, 11.11 | slice 2's system records (a record of kind 4, codes 1 to 6 and 128 to 132; codes a reader may skip given back whole; a newer writer's tail kept), one record read alone; and the `ASK` of kind 6 that carries a group record to the home group |
| `src/snapshot.rs` | 6.8, 9 | a local snapshot's file (file kind 4): its head and the head's checksum, the digest, the rows and L2's five tables in blocks cut at 64 KiB by one rule. The writer takes the rows as an iterator, sizes each block from their lengths and writes each row once, into its output, its block's checksum and the digest carried on as it goes; the read's `rows()` walks the bytes it checked by their structure, with no second check |
| `src/groupseg.rs` | 6.9 | a group segment (file kind 5): a group's own rows, copied as they are, with an index by entry that their replay must give |
| `src/ids.rs` | 6.10, 6.12 | the resource id file (file kind 6) and the store's id object (file kind 9) |
| `src/marks.rs` | 6.11 | a group copy's bad marks (file kind 7) and its unsure mark (file kind 8), which a failing checksum does not refuse |
| `tests/golden_heal.rs` | 6 to 9 | the golden files of slice 2's shapes, `heal-*` and `bad-heal-*` (below) |

Tags 9 and 10 (an array and bytes) came in step A3, ahead of the
design's B11, because the edits' laws need values that hold them. Step A4
brought the change, the record, the batch and the ask's parts, step
B11 the float, and step D2's wire half the hand-in. The server's step S3a brought the read that encodes again.

## Changes, records, batches and asks

A change's bytes go from the ask to the record once, as they stand: the
ask's reader gives them as a slice of the frame, and the record's writer
copies that slice into the batch (the kernel's design, 5.5, CP2). Two
lists of steps read from different bytes compare equal when their own
steps are the same.

The record's writers append to the buffer a batch was begun in, and
nothing else. They write no more-flags byte, but for a row that has an end
(`put_change_record_ending`, `put_set_record_ending`). A deriver's records carry
bit 6, its marks (SHAPES 5.2, "Marks in slice 1"): the writers set it
from the stream number alone, so every record of a bit-63 stream has it
and no other does. The readers work in place, and every part
they give back is a slice of the bytes read. A strict read checks that
no object names a key twice. It compares the first 16 keys of an object
pair by pair on the stack. Past 16 it sorts the keys in a room the
caller gives (`wire::Keys`), which the read empties and fills. A new
room has no block. It takes one at the first wide object and keeps it,
so a room kept from read to read makes no heap call once it has held as
many keys as a read needs. That is not the widest object met: while a
wide object is open, a wide object inside it keeps its keys after the
outer one's, so a read needs room for the keys of every wide object open
at once along one path. A room warm from objects of 300 keys still grows
once for an object of 300 keys inside another of 300. `tests/alloc.rs`
checks all of this. The crate
forbids `unsafe`, in its tests too, so no counting allocator can watch
for a heap call. In its place the test scans the files these writers
and readers run through, `value.rs` among them, for any word that makes
a heap block, the stable sorts and `concat` among them. It leaves out by
name the few items that make one on purpose: the owned `Value` tree and
its reader, the room's type and its maker, and `equals(a, b)`, the deep
compare with a room of its own for a caller with none (since slice 4's
`equals` step; the judge calls `equals_in`, which keeps its members in
the caller's room, so a warm compare makes no heap call; a member for each
key of an object out of step, 16 bytes, and 16 more for its place in the
order past 16 keys, and none for an array's items, since its review; the
caller may give those blocks back past a size, `Keys::give_back_past`,
which no read calls), and the
crate's one unit test module, E3's, never shipped. An item is
left out from its first line to the bracket that
closes it, so the room's other methods, its push and its sort, are
scanned.
No read makes a room for keys of its own: such a room takes a block at
the first wide object, and no caller could keep it warm. The scan refuses
every way to make one in the files it reads, by the shape of the code.
`Keys` is named only as the room a caller gives (`&mut Keys`), in a `use`
line that gives it no second name, and at the head of its own `impl`; no
line says `default` but the few the test lists, none of which makes a
room; none says `mem::`; and the room's `impl` says `Self` only in its
one maker. So `Keys::new()`, `Keys::default()`, `Default::default()`, a
literal, `mem::take` and a second name for the type are all refused, and
the test plants each to show it. The scan reads text, so a maker in a
file it does not read is not seen.
It checks that a writer given a buffer with room keeps the buffer's
block and capacity, and that a warm room keeps its block across reads
of objects 17, 40 and 300 keys wide and of objects within objects.

A batch is checked once by each receiver (`batch-checksum.1`): `read`
runs the CRC and reads every record strictly. The walk over a read
batch's records steps over each value by its structure, with no UTF-8
check and no check for a key named twice, since the read made both. Bytes
this process read before, such as an entry a link thread checked on
receipt, are opened with `open`, which checks the length and the head
only, and walked the same way. `open` takes the mark the read gave
(`batch::Checked`, from `Batch::checked`), and refuses bytes that do not
carry the mark's length and checksum. Only `read` makes a mark, and none
lives past the process, so bytes no read took here, such as a journal's
after a restart, cannot be opened by mistake: they are read. No walk
checks as it goes: a batch is applied whole or not at all, so every
record is checked before any is walked. Since H4b's review a batch a
member's `APPEND` carries is checked as it comes too, by `check`, its
length and CRC alone, before the kernel keeps it: the frame's checksum
leaves batches out (spec/SHELL.md 2.6, "H4b's review fixes"). It gives no
mark, so for now the apply reads that batch again, its CRC with it.

The readers do not check the 1 MB caps of SHAPES 1: how a record of
nearly 1 MB fits a batch is SHAPES question 27, settled in slice 1.

Each reader has a seeded test over random bytes and over bytes mutated
from good ones: a read is refused by name, or it took the one legal form
its writer gives (`tests/change.rs`, `record.rs`, `batch.rs`, `ask.rs`,
`frame.rs`, `messages.rs`, `hand.rs`).

## The link messages

A frame's reader checks what is the frame's: its header, the cap its
caller gives, its checksum, then each message's verb, flags and length.
It checks the checksum before it walks the messages, so a byte changed on
the way is named `BadCrc`, not the fault it happens to make. Each verb's
reader then takes the message's flags and body (`link::hello`,
`ask::ask`, `answer::answer`, `flow::sub` and so on), checks its one
legal form, and must take the whole body. Every part it gives back is a
slice of the frame.

Each writer appends one whole message, its length filled last. A
`SNAP`'s rows are put in place between `begin_snap` (or `begin_part`,
for a part with a leading piece or a cut row) and `end_snap`, which
fills in their count, so a server writes rows as it reads them and never
holds a part. A `DELTA`'s runs are put in place between `begin_delta` and
`frame::end_message`, so a fan-out
copies a run's records once, straight from the log's bytes, or leaves
them out of the buffer and splices them in (`frame::Splice`): a run's
count and records are one part for all the group's subscribers, while
each subscriber's frame holds its own time step, and the frame's
checksum takes the part's own CRC (`crc::combine`), so no link reads
them again.

The Raft verbs (SHAPES 7.4; `src/raft.rs`, since step H4a) are what
members send each other. A frame's checksum leaves out the batches an
`APPEND` carries, since the log checked each when it was made: the frame
walks each `APPEND` loosely to find them, and where the walk cannot go on
(the bytes end, or a batch's length is below 4 or past the message) it
covers the rest of that message. `raft::read` takes each verb in its one
legal form: a flag bit the verb does not name, or two that do not go
together, is `BadFlags`; an entry count on a heartbeat or a read index is
`BadCount`; an entry type past 1 is `BadCode`; a batch shorter than an
empty one is `BadLength`. Every term and index must be at most the bound
the caller gives, or the read is `RaftTooBig` (`links.7`): the kernel
gives `MOST`, 2^62 - 1, and its switch for the rule lives there, since
this crate holds no rule. An entry's index is the previous index plus its
place, so an `APPEND` whose last entry would pass the bound is refused
too. `tests/raft.rs` holds each field at 2^62 and at the bound, each
refusal by name, and the walk of an `APPEND`'s entries.

`tests/messages.rs` holds a corpus with every message and form: each
reads and, written again from what the read gave, gives the same bytes,
so a message has one legal form. Each refusal has a case by name. Each
byte of each message is changed to eight values, 40,000 seeded cuts,
insertions and changes with the length made right are read, and seven
huge whole numbers (up to 2^64 - 1, as ten-byte varints) are put in at
every place: every one is refused by name or read in its one legal form,
and none panics. `tests/frame.rs` does the
same for frames, `tests/cursor.rs` for cursors, and `tests/alloc.rs`
checks that the writers keep the buffer's block and the reads a warm
room's.

The link messages' golden files are read by `tests/golden_link.rs`:
`frame-*`, `msg-*`, `cursor-*`, and since step H4a the Raft verbs,
`raft-*` (one whole message each, form `raft`) and `raft-frame-*` (a frame
of them, form `raft-frame`), each also after `bad-`. The Raft files hold
each verb with a term and each index at 2^62, refused `RaftTooBig`, and at
2^62 - 1, read. Their bytes and checksums were worked out apart from this
crate. The client's codec has no Raft verb: it reads none of these.

## A hand-in

A hand-in is what one turn of one ask's app code hands down to the kernel
(SHAPES 10.2): the group whose log takes it, the ask it answers, how the
turn ended, and the changes the handler made, each with its number in the
run. The kernel's stage D reads one at its door (the kernel's design, 2.4
and section 6, step D2). `src/hand.rs` holds the bytes only. The kernel's
half of step D2 is `crates/kernel/src/hand.rs`: it reads a hand-in with
`hand::read`, judges its changes and ends its call.

The writers lay a hand-in in parts. `put_hand_in` writes fields 1 to 5 and
the count of changes. The caller then writes each change: `put_number`,
then `ask::put_ask_write`. The writers write what they are given, legal or
not; the strict read is the check.

The read takes one legal form. SHAPES 10.2 gives the reason for each law:

- The outcome is 0, 1 or 2, and it says which fields follow it.
- A refusal code is one SHAPES 11.7 names (`answer::is_named`), and never
  0: it goes out in an `ANSWER`, whose reader refuses any other code. And
  only `threw` comes with changes: after any other code the count is 0.
  Both are refused `BadHand`. The read goes by 11.7's draft numbers, which
  `answer.rs` holds; if SHAPES question 19 moves one, it moves there. The
  count and the reason are still always in the bytes after outcome 2.
- A change's number in the run is 1 or more, and above the number before
  it in the same hand-in. The numbers may skip. That they also rise from
  one hand-in of a run to the next is the kernel's to check: no hand-in
  carries the run's last number.
- A hand-in holds no mark. A marked write is refused `BadMark` and a bare
  mark `BadKind`, the names they have in a record and an ask.
- A hand-in holds no room write (`BadRoom`) and no touch (`BadOp`): each is
  an ask of its own (spec/SURFACE.md 5.9, and 5.13 pick 7).
- Group "none" is field 1 with all 18 bytes zero: a root call's end. It
  hands down only an end, so outcome 1 or 2 and no change. The read
  refuses the rest, so no caller has to remember it.
- `hand::read` takes bytes that hold one hand-in, as the kernel's door is
  given them, and refuses a byte after the last change (`Trailing`).
  `Reader::hand_in` reads one from the front of longer bytes.

One new name, `BadHand`, covers the faults of a hand-in's own fields, as
`BadOutcome` does for a record's. Like every `Refused`, it names a fault
in the bytes, inside one process. It is no refusal code of SHAPES 11.7.

Once read, a hand-in's changes are walked by their structure
(`HandIn::writes`). The read checked every value, so the walk checks none
again and takes no room for keys. For that, `ask.rs` holds a twin of the
strict read of an ask's write and one of its guard, which step over
values (`ask_write_by_structure`). The strict readers stand apart from
the twins and are as they were, so an ask on the plain write path is read
by the code that read it before.

The walk never panics. Were a twin ever to refuse what the strict read
took, the walk would end early, with fewer changes than `count()` says,
and name no fault. Every walk of the crate over bytes already read ends
so (`batch.rs`, `change.rs`, `cursor.rs`, `flow.rs`), and this one
follows them. It cannot happen: a `HandIn` is made only by the strict
read, which read every change, and a twin steps over the bytes the
strict reader checked. Three tests hold the walk's length to the count.
`the_walk_gives_what_the_strict_read_gave` walks the values a twin
steps over without the strict checks. The three seeded tests walk every
hand-in they take, and fail on a walk that falls short. `tests/golden.rs`
does the same for every good file.

`tests/hand.rs` checks each outcome with and without changes, each
refusal by name, that a refused read leaves the reader where it was, that
every part read is a slice of the bytes, and that the walk gives what the
strict read gave. It holds every refusal code of the byte against a table
of its own, typed from SHAPES 11.7: a named code reads, only `threw` reads
with changes, and `answer::is_named` names the same codes. Every hand-in
a method sends (server/DESIGN.md 2.9) reads. Three seeded tests read
random bytes, good bytes with one byte changed, cut or added, and good
hand-ins whose code is drawn from the whole byte: each is refused by name
or is the one legal form. `tests/alloc.rs` scans `hand.rs` and checks that the writers
keep the buffer's block and the read a warm room's. The golden files of
the form `hand-in` (`golden/hand-*.txt` and `golden/bad-hand-*.txt`, 47
files) are read by `tests/golden.rs` and by the simulator's plain codec,
whose reader is written from the page alone. The simulator also holds the
two readers to each other over 1.2 million seeded hand-ins, legal and
bent, with ttls and ops and taken whole: they must take the same bytes,
refuse the same bytes, and give one bent law the same name
(`crates/sim/tests/hand_readers.rs`).

## The edits and `data` 5

A server applies a field write to a row's bytes; a client applies the
same record through `data`'s lane, to objects. Both must give the same row
(`fold-all.1`), so `src/edit.rs` copies `data` 5's `write` and `remove`:
a write that leaves the leaf as it was changes nothing (`Object.is`), so a
write of undefined to a missing field writes nothing; a remove of a field
that holds undefined removes nothing; a parent that is not an object
becomes a clean `{}`; a new key goes last. It copies two of `data` 5's
edges: a whole row that is a text spreads into keys `0`, `1`, ..., and
bytes spread into keys holding their numbers, for a step that is an index
or `length`. The third edge is a named split: below an array, `data` 5
keeps the array, and a write here makes a clean `{}` (the kernel's design,
7.2).

Names a value inherits in JavaScript are refused (`Inherited`). `data` 5
reads a step as a property, so on a prototype's name it finds a function,
or a number a getter gives, and the two sides split both ways: a write of
undefined to `toString` changes the row there, and a write of 0 to
`toString.length`, or of 3 to three bytes' `byteLength`, does not. So the
edits refuse, at any step of a write or a remove, the twelve names every
value inherits from `Object.prototype` (`names_inherited`, from the path
alone, so the judge can refuse the ask before it is logged); and, in a
write, a step below bytes that is not an index or `length`, since every
other name reads a `Uint8Array`'s prototype, which differs between
engines. Below a number or a text, the names their own prototypes add
(`toFixed`, `charAt`, ...) still split on a write of undefined; the shape
rule refuses such a parent from slice 4 (`shape-rule.2`).

`tests/edit.rs` pins each law, edge and refusal with rows written by hand
from `data` 5's code, naming the lines. Then it checks 40,000 seeded edits
against a model of `data` 5's `leafAt`, `pathCopy` and `pathDelete`, with
the array split and the refusals marked, and checks that a write's leaf
reads back as the value written.

It also pins what a field write of the same length may lean on, for the
kernel's fold, which writes such a leaf over the old one in place (the
kernel's design, 2.3). Where every step walks into an object that holds
the field, `set_at`'s row is the old one with the leaf's bytes written
over; some 7,000 seeded writes of the same length, from 200,000 draws,
check it. Through an array it is not, since
`set_at` makes a clean `{}` there, and a leaf of the same length can
still nest past 60, which `set_at` refuses.

`edit::leaf_span` is what the fold calls for it (since the kernel's step
B4). It makes `set_at`'s own checks in its order (a new value that does
not parse, an inherited name, a leaf that is the new value already, a
write that would nest past 60), then gives the start and length of the
old leaf's bytes, but only where every step walks into an object that
holds the field. Anywhere else it gives `Span::Copy`, and only `set_at`
says what the write gives. 100,000 seeded draws check each answer against
`set_at`'s: a refusal is the same refusal, `Same` is `Same`, and a span is
where `set_at` puts the new leaf, at the same length or not.

An edit takes its path as a slice of steps, or as the `Steps` of a change
read strictly (`edit::FieldPath`). It walks a change's path where it sits
in the change's bytes, so an apply makes no copy of it and no heap call
for it. 20,000 seeded edits check that a change's path gives the same
answer and the same bytes as its steps in a slice, and `tests/alloc.rs`
scans `edit.rs`.

`edit::set_each` writes a run of field sets, each one step deep, on an
object in one pass (since spec/SURFACE.md 5.12, for the kernel's walk
after a merge): each name and value is copied once into a room the
caller keeps (`EachRoom`), the names are sorted with no hash, so no
choice of names makes it slower than `n log n`, and the row is read once
and copied once. Its row is the one `set_at` of each set in turn gives,
byte for byte, a refusal changing nothing (an inherited name, a value
that would nest past 60, a new field set to `undefined`): 2,000 seeded
runs check it, with keys set twice and three times, values 58 to 60 deep,
the twelve inherited names, number steps and bytes (`tests/edit.rs`). A
warm room makes no heap call (`tests/alloc.rs`). Since spec/SURFACE.md
5.14 the room also says what each set did (`EachRoom::did`): refused,
left its field as it was, or changed it, as `set_at` of each in turn
gives it, so the kernel's apply can fold a merge's records in one pass
and still give each record its own notice; the same 2,000 runs check it.

Every read is strict. It never panics and never reads past the end: it
gives a `Refused` that names what was wrong (`PastEnd`, `LongVarint`,
`NotUtf8` and so on), and leaves the reader where it was. `tests/strict.rs`
checks this over seeded random bytes, and that an accepted read took
exactly the bytes the writer gives for what it read: a value has one legal
form. `tests/fuzz.rs`, the fuzz loop (the kernel's design, 3.5; step B11),
checks it over values of every tag, the float's edges among them, and over
changes, records, ask writes and batches, as written, mutated and as
random bytes: nothing panics, a refusal leaves the reader where it was,
an accepted value is in its one form (each float in it checked a second
way, in `f64` in the test, since a float's bits write back as read) and
every reader takes the same bytes with the same tags, and `equals`, `by_value` and `Object.is` agree. It runs
40,000 rounds in the gates; `WIRE_FUZZ_ROUNDS` and `WIRE_FUZZ_SEED` run it
long.

## Golden files

`golden/*.txt` holds one case a file. The first line is `= ` and the
case's meaning as one line of JSON; each line after it is hex bytes, then
`#` and the SHAPES field they hold. The bytes are written by hand from the
page's tables, never by an encoder, so a mistake this crate's writer and
reader share still shows. `tests/golden.rs` encodes each case's meaning and
compares the bytes, and decodes the bytes and compares the meaning; a file
whose name starts `bad-` holds bytes the page makes illegal, which must be
refused by name. Each `bad-` file holds one fault, so every reader must
name it as the file does. SHAPES fixes no order in which a reader checks,
so two readers may name bytes with more than one fault differently, as
`wire` and the plain codec do (a record's kind against its flags, an
outcome key's step against the outcome, and an ask's write and a hand-in,
which `wire` checks as it reads and the plain codec reads whole and then
judges); they must still refuse the same bytes. Every file has a case there, and every
case a file. The
simulator's plain codec reads the same files with a reader of its own
(`crates/sim/tests/plain_shapes.rs`, since step A5), and the
TypeScript client's codec does too. The link messages' files are told
apart below.

The meaning line is there so a reader in another language can check
what it read without this crate's table. Its form: an object whose
`form` names what the bytes are (`varint`, `value`, `change`, `record`,
`batch`, `ask-write` and so on), then the meaning's fields, or `refused`
and the name a reader must refuse the bytes by. Every whole number is a
decimal string, since some pass 2^53. Bytes are lowercase hex. A text is
ASCII, with any other character as `\u` escapes of its UTF-16 units. A
value, a step, a guard, an outcome and a record's body are each an array
whose first item names the kind: `["int","5"]`, `["text","u1"]`,
`["object",[["a",["null"]]]]`. A record's and an ask write's `mark` is
`true` when bit 6 is set, and a bare mark's body is `["mark","9"]`, its
output slot; an ask's bare mark is its own form, `ask-mark`. An expiry's
body is the remove it reads as, and its `reason` (`ttl`, `max`, `where` or
`session`) comes after `tail`; no other record has one. A hand-in
(`hand-in`) gives its group as `resource` and `group`, then `link` and
`ask`, then `"whole":true` when it is taken whole and only then, its outcome as
`["goes"]`, `["ended", value]` or `["refused", code, value]`, and each
change as its `number`, `change` and `guard`, with no `mark`: a hand-in
holds none. A write's more flags follow, each only when it is there, in an
ask write's file and in a hand-in's change: `ttl` (milliseconds), `op`
(`["add"]`, `["max"]`, `["min"]`, `["bounded",{"min","max"}]`, each bound a
value or `null`, `["merge"]` or `["touch"]`), and `room`, always `true`,
for a room write, which a hand-in never holds. The lines were first printed from the
test's table of meanings, which is written by hand, and the test checks
each file's line against that table (`tests/golden.rs`, module `json`).

A change's file starts with its kind byte (SHAPES 5.1 field 1, which rides
in the record's kind byte, 5.2 field 2): the change's type and the flag
for `at`, with record kind 0, no mark and no more flags. A reader then needs
nothing past the file to read a remove, which has no value, or an insert
with `at`. A record's file and an ask's write carry the same byte in their
own place.

The three sealed batches' checksums (`batch-empty`, `batch-one`,
`batch-three`) were worked out without this crate's code: by a short
script outside the repo, which computed each with a common library's
CRC-32 and again with a plain bit-at-a-time loop over the IEEE
polynomial, and the two agreed. At step A4's finish all nine batch
files were checked outside the repo, with a common library's
CRC-32. Eight hold the right checksum, so the five other `bad-batch-`
files are refused for the fault their names give, not for the checksum.
`bad-batch-crc` holds a wrong one on purpose. `batch-long`'s checksum was
worked out the same two ways after the review of step A4, and they agreed.
`bad-batch-short` has no checksum at all: its length is the bytes it
holds, 51, fewer than an empty batch's 55, so it is refused `BadLength`.

Three files hold the forms where a codec most often breaks.
`record-long`'s length is 147, a `varint` of two bytes. In
`record-wide-numbers` the sequence is 2^32, the number 70,000 and the
floor 300, each a `varint` of more than one byte, and the stream is
2^53 + 1, which a JavaScript number does not hold exactly, so a client
must read it as a `bigint`. `batch-long` holds the two.

`record-own-stream` is a handler's write to its own group, in the slot
leader's own stream (SHAPES 5.2 fields 5 and 7): its stream is 0, its
number the slot sequence the record takes, 12, and its floor that number.

### The link messages' files

The files of the link messages (SHAPES 3.3, 7.1 to 7.6) are named
`frame-`, `msg-` and `cursor-`, each also after `bad-`: a frame, one
whole message (its verb, flags and length, then its body) and a whole
cursor. `tests/golden_link.rs` holds their cases; `tests/golden.rs` and
the plain codec leave them out, since the simulator's links carry no
frame, and the client's codec is their second reader. Both the bytes and
the meaning lines were made from SHAPES's tables by a script outside the
repo that shares no code with this crate: it writes each field's bytes
from the page, the CRCs with a common library's CRC-32, and takes an
ask's writes and a `DELTA`'s records from the files above, bytes and
meanings as they stand. So this test reads each file's bytes, prints what
the read gave as a meaning line, and compares it with the file's; then
writes what the read gave and compares the bytes.

Their meaning lines, by form (`null` where a field is absent; a `slots`
list is `[{"slot":"3","at":{"epoch":"0","seq":"7"}},...]`):
- `frame`: `version`, then `messages`, each `verb`, `flags` (as numbers)
  and `body` (hex); a frame's reader walks the messages but reads no body.
- `cursor`: `resource` (hex), `incarnation`, `slots`.
- `hello`: `project`, `version`, `lowest`, `role` (`member` or
  `client`), `member` and `nonce` (hex).
- `ping`: `clock`, `draining`, `retiring`.
- `ask`: `ask`, `kind` (`write`, `call` or `hint`), `resource`, `check`
  (`name`, `version`, `incarnation`), `stream`, `number`, `floor`,
  `copy`, `call_id`, `time_left`, `before`, `stage`, `rows` and `path`
  (field 12's two lists), `count`, `items` (each
  `["write",{change, guard, mark}]` with its more flags after, as an
  `ask-write` file's, or `["mark","9"]`), `call` (`method`, `arg`).
- `answer`: `ask`, `stage`, `code`, `version`, `skipped`, `retry_after`,
  `where`, `current`, `reason`, `result`, `methods`, `check`
  (`resource`, `version`, `incarnation`, `layout` of `first`, `len` and
  `group`, `groups` of `number`, `incarnation`, `members` of `peer`, `id`
  and `address`, and `leader`). The flags are not in the line: the
  fields say them.
- `sub`: `sub`, `resource`, `selector`, `mode`, `group`, `cursor`
  (slots), `key`.
- `snap`: `sub`, `first`, `last`, `cut` only when set (`true`), `place`
  (slots), `piece` (hex) only when the part begins with one, `rows`,
  each `key`, `version` and `value`, or for a cut row `key`, `version`,
  `whole` and `piece` (hex), its first piece. The format is 1, the only
  one. The files `msg-snap-cut-first`, `-middle` and `-last` are one
  picture in order, whose pieces join to the row `u3`.
- `delta`: `sub`, `touched` (slots), `runs`, each `time_step` and
  `records`, each as a `record` file's.
- `end`: `sub`, `code`, `where`, `earliest` (slots).

One file holds two faults by need: `bad-frame-too-big` gives a body
length past the cap and holds a short body, since a file of 4 MiB would
serve no one. A reader checks the cap from the frame's head alone
(`frame::head`), before it waits for the body, so every reader names it
`TooBig`. A file's slots are its records' and rows' own (a partition's
slot by SHAPES 2's hash, a bare mark's output slot), though no reader
here checks that, so a client that checks its fold against the files
learns true pairs.

The slot's two files carry the page's check values (SHAPES 2). The
simulator's world takes its slot from the same hash, and
`crates/sim/tests/slot.rs` checks the two agree.

## Slice 2's shapes

Step GW's first half (spec/HEAL.md 6) built the shapes of slice 2 that
slice 1 never writes or sends: new rows, verbs, records and files. Each
lives in a module of its own, beside slice 1's, and no reader or writer
of slice 1's changed, so no byte slice 1 sends or writes moved. The
shapes that would move them (the incarnation in slice 1's Raft verbs,
`HELLO`'s new fields, the boot record's peer id, `ANSWER`'s field 13,
and slice 1's readers taking the new rows, verbs, bits and records) wait
for the second half.

The first half's review added four to that list, each in slice 1's code:

- `frame::body_crc` leaves only `APPEND`'s batches out of a frame's
  checksum, but SHAPES 7.1 field 5 leaves `REPAIRED`'s batch out too.
  That batch sits after a `varint` incarnation, so `raft`'s loose walk,
  which steps a fixed 66 bytes, cannot find it, and the 66 itself moves
  when slice 1's Raft verbs gain the incarnation.
- `parts::read` must learn the new verbs.
- `crates/io/src/link.rs` maps every `TooBig` to `too-large`, so a
  `SNAPSHOT` chunk past 64 KiB would close the link as too large, not as
  a frame that does not decode.
- After step HT, slice 1's journal rows (`journal.rs`) can take their
  checksum as slice 2's rows do, one pass over the head and the bytes
  under it (`crc::update`), in place of two checksums combined. No byte
  moves; it is a speed cut, left until HT ends so that slice 1's code
  does not change under it.

Their golden files are `golden/heal-*.txt` and `golden/bad-heal-*.txt`,
read by `tests/golden_heal.rs`: 85 good and 200 bad. None is typed by
hand: Python scripts kept outside the repo write them, one script a
group of shapes. A script writes each field as SHAPES's table draws it,
one line a field, its bytes in hex and the field named after `#`, and
the meaning line from the same values. It takes each CRC-32 from
Python's `zlib.crc32` and each FNV-1a 64 from the hash's definition,
byte by byte, and shares no code with this crate, so a fault in the
crate's writer and the same fault in a file cannot come from one
source. A bad file is a good one's values with one fault put in, and
its meaning line names the refusal the reader must give. A meaning
line's `form` is one that the readers of slice 1's files already leave
alone (`journal-row`, `raft`, `journal`), and its second field, `shape`,
names the new shape the test reads the bytes as. So `tests/golden.rs`, the plain codec and the client's codec
pass over them until they learn the shapes. The test also changes each
good file at random, 2,000 times: each change is refused by name, with
the reader where it was, or read and written back as the same bytes.

## Rules the crate keeps

- `#![no_std]`, with `alloc`. No dependency of any kind and no build script.
  Its root is `src/lib.rs`: the manifest names no other path for it, nor
  any other target.
- No `unsafe`.
- No `HashMap` or `HashSet`.
- No floats, not even a float literal such as `1.5`.
- No `usize` or `isize` outside `src/num.rs`, the one bridge to slice
  positions. The WASM build is 32-bit and the native build is 64-bit, and
  both must write the same bytes.
- No build-time setting and no file read while building (`env!`,
  `option_env!`, `include!`, `include_bytes!`, `include_str!`). The
  kernel's fold calls this crate's edits and takes a partition's slot from
  it, and the fold never reads local settings (`fold-all.3`).
- No `#[path = ...]` on a module: like `include!`, it brings in a file the
  check never reads.
- A file's unit test module is not shipped and is not scanned. The one
  there, E3 in `src/value.rs`, takes the test cases it shares with
  `tests/` by `include!`.
- No code picked by the target or the build, in any file: a `cfg` reads
  only a feature or `test`. So no `cfg` on `target_pointer_width`,
  `target_arch`, the target's other settings, `unix`, `windows`, `panic`
  (it differs between the two builds) or `debug_assertions`, and no
  `cfg_select!`. So both builds should run the same code and write the
  same bytes.

These scans make a split between the two builds less likely, not
impossible: a scan of words cannot see a `usize` the compiler infers, such
as `v.len()`. The backstop is a compare of the two builds with the kernel
inside, which can run once the simulator runs the kernel; it is not a gate
yet (the kernel's [design](../kernel/DESIGN.md), 7.1, risk 10).

`tests/rules.rs` reads the source and the manifest and fails if a rule is
broken. It also plants a bad line of each kind and checks that the scan
sees it.

## Run the tests

    cargo test --release -p wire

# kernel

The kernel of one group on one copy: the row store, the judge and the apply.
A **group** is one Raft group's share of a resource. The kernel judges the
asks that reach the group's leader, writes the taken ones as records into
batches, and applies committed batches to the rows.

It has no I/O and no clock of its own. Raft is driven from outside: the
kernel takes Raft's facts (an index, a term, a commit) as plain numbers and
the log's entries as bytes, from the [wire](../wire) crate. So the same
inputs give the same bytes, and the [simulator](../sim) can run it on seeded
schedules. The simulator runs it natively. The kernel also compiles for
wasm32, inside the simulator's WASM build, but nothing in that module calls
it yet: the module's byte ABI reaches only probe P2's world, so the linker
drops the kernel's code (DESIGN 7.2).

Above its groups, a server's kernel state is **Node**: since the server's
step S3a it takes a server's inputs, links and frames, and records each on
the tape before it steps on it; since S3b it opens resources as groups,
routes asks to them, relays answers and takes what Raft says and the
line's calls into them; since S3f it owns the live link's server half, the
[flow](../flow) crate, and feeds it (below, "Node, the tape and the
links").

Since slice 1b's step H4b, Node drives Raft itself
([spec/SHELL.md](../../spec/SHELL.md) 2.6), as `NodeOpts.consensus`'s one
form, `Inside` (1a's door, `Outside`, where the world drove Raft and
stepped its facts in, went at H4c's step 4, with `NodeIn::Raft`): one
etcd `RawNode` a group from the [raft](../raft) crate, in async storage
writes, whose words Node steps into the group itself. It hands
out rows for the journal and holds each answer until the durable mark
(an input) reaches the rows it needs; it reads a member's Raft verbs
under `links.7`'s bound, each batch an `APPEND` carries checked as it
comes (`batch-checksum.1`), sends pings, a member link's first frame
among them, stamps writer time from the members' clocks, refuses writes
during a test's transfer, and keeps each log in memory above a floor,
with read-backs below it for voters recently active. Since H4b's review
a resource closed and opened again in one life restores its copies from
the journal: Node asks for its rows (`NodeOut.restores`) and replays the
answer, boot's input (tape kind 6), before its copies start. Only
`src/consensus/` names the `raft` crate (`tests/rules.rs`, which reads the
word outside strings, so a marker's id such as `raft-config.15` may
name it anywhere), and
`tests/raft_door.rs` is its table. Under `Inside` the kernel stays
deterministic: the copies' election timeouts come from a source seeded by
the life's seed.

Its parts come in slice 1a, one file at a time, each rule in its code
wrapped in a `rule!` marker with the rule's id. Their design, and the order
they come in, is [DESIGN.md](DESIGN.md); code cites it by section, as
"DESIGN 2.7".

## The door

Built so far: the door, step B1 of DESIGN 6, the row store's parts,
step B2, the fold and the apply from bytes, step B4, the judge with
its tables and the open batch, step B5, the seal, the tail, the
commit and the apply from tail rows, step B6, the gain, the loss,
the drop and the cut, step B7, the take, the listen and the reads
as of the last take, step B8, a deriver's marks, stage M's M2 and M3,
a call's take, step D1, the hand-in, step D2, and `retry` behind a
live call, step D3 (below).

- `Group::step(chunks, input, effects)` is the one way in that changes a
  group. It clears the `Effects` it is given (keeping their room), matches
  the `Input` and calls one function. There are thirteen inputs, for the
  events of the leader-path page from E2 to E13: `Asks`, `Call`, `HandIn`,
  `Seal`,
  `Appended`, `Dropped`, `Committed`, `Apply`, `Gained`, `Lost`, `Cut`,
  `Take` and `Listen`.
- Of the inputs' functions `Asks`'s, `Seal`'s, `Appended`'s,
  `Committed`'s and `Apply`'s are built, since step B7 `Gained`'s,
  `Lost`'s, `Dropped`'s and `Cut`'s, since step B8 `Take`'s and
  `Listen`'s, since step D1 `Call`'s, and since step D2 `HandIn`'s. So
  every input's function is built, and no step panics as not built.
- The read views (`rows`, `table`, `log_end`, `read`, `read_pass`,
  `key_at`, `marks`, and `tally` with that feature) take `&self` and show nothing
  until a step builds the state they read. `rows` shows the applied rows
  since step B4. Since step B8, `read` (by key), `key_at` (by row number)
  and `read_pass` (every row) show the rows as the last take left them. Since step B5, `table` shows the applied layer of the
  stream table, the slot sequences and the writer time, and `log_end`
  their layer at the log end with each key's facts there; `open` shows
  the open batch's bytes and `waiting` the answers that wait, in the
  order judged; `waiting_hands` gives each with its number in the run
  when it answers a handed-in write. With `tally`, `window` shows the notices made since the
  last take and `room` each buffer's room (CP1).
- `Chunks`, the resource's list of chunks of places, is passed into each
  step and view, never held by a group.

`tests/door.rs` holds the door:
a step clears the effects first, the hand-in's parts among them, a group's slots are a power of two from 1
to 65,536, and it holds one run of them open (`GroupOpts.held`: the judge
answers a write to any other slot `moved` at once, `slot-table.1`, held by
a unit test in `tests/judge.rs`; a call for such a slot and a handler's
write to one in a hand-in are `moved` the same way, since the stream
check is one for a write and a call, held by
`a_call_for_a_slot_the_log_does_not_hold_open_is_moved_at_once_and_none_runs`
in `tests/calls.rs` and
`a_handed_in_write_for_a_slot_the_log_does_not_hold_open_is_moved_at_once_and_the_run_goes_on`
in `tests/hand.rs`), and a new group shows no row, only a sequence of 0 for each
slot and a writer time of 0, as ModelPath's new copy does (`lead_path.rs`).

## The row store's parts

Built in step B2. The apply reaches them since step B4.

- `place.rs`: one **place**, a row's fixed spot, 128 bytes held as sixteen
  `u64` words (DESIGN 2.3). Words 0 to 4 are the row's facts: the version
  as applied, the version at the log end, the take mark (step B8), the long
  row's buffer, and the two lengths with the flags, two of them since step
  B11 for bytes: whether bytes may sit in the applied value (`ba`, kept by
  the apply) and whether a record judged past it may hold bytes (`bp`,
  kept by the judge and a gain's fold). Words 5 to 15 hold 88
  bytes: the key's first bytes always, and the value after the key when
  both fit. The words are lean: a key is packed once (`KeyWords`) and
  compared word by word, a write touches only the words it covers, a
  field write of the same length can go in place (`write_at`; from step
  B4, and only where every step of its path walks an object, DESIGN
  2.3), and a read copies the words that hold the bytes to the stack and
  appends them in one copy.
- `big.rs`: a region's **long rows**. A row whose key and value do not fit
  in 88 bytes keeps both in a buffer of its own. A buffer a row no longer
  needs goes on a free list, last in first out, and keeps its room.
- `index.rs`: a region's **key index**, from a key's 32-bit hash to its row
  number, or to its overlay id while it has no place yet. It is 64 small
  tables picked by the hash's top 6 bits, each open addressing with linear
  probing, at most half full, growing alone, with backward-shift delete.
  It never compares keys: a find asks the caller about each id of the
  hash, and a miss gives back the hole where a put goes, so a key costs one
  probe. Since step HK the hash is SipHash-1-3 under the group's key
  (`GroupOpts.key`, made by Node from the life's `NodeOpts.index_key`),
  folded to 32 bits, so keys a client picks cannot crowd one table
  (DESIGN 2.2, "The key index's hash, keyed").
- `chunks.rs`: the resource's **chunks** of places. A row number is the
  chunk's number times 1,024, plus the place's index in it. The list grows
  by a chunk and never moves a place. A region takes whole chunks through
  its `Share`, so row numbers stay small and dense.

`row-store.1`'s first marker is in `place.rs`: a new place takes its key's
version and presence at the log end, not only its first record's.
Switched off, it takes the record's own (plant X1). `tests/store.rs` shows
that marker bite: with the `switch` feature, a test runs the named check in
a copy of its own binary with `row-store.1` off, and wants it red there
(DESIGN 5.4, gate 10). The test stays after step B4, which puts the id's
second site in `apply.rs`. Switching the id off turns off both sites, and
the one in `apply.rs` turns the apply's event tables red alone, so a red
table says nothing of the site here.

`tests/store.rs` and `tests/index.rs` hold the parts: the place's layout
and its edges at 87, 88 and 89 bytes, a key of 88 bytes with no value,
and a shorter value that writes only the words it covers; keys longer
than a place; the free list; the chunks' growth with no move; the index's
runs that wrap past a table's end, deletes that must and must not shift,
keys that share a table or a whole hash, a find that asks only about the
ids of its key's whole hash (CP3), a hole a remove or a grow makes stale,
a remove whether or not it shifts entries back, a find that goes on from
a hole or past the first entry of its hash, room reserved for a step's
keys at once, and ids at the top; and seeded runs of the index, and of
two regions on one list, against a `BTreeMap`, and of steps that go on
from their warming against finds from the start.

## The fold and the apply

Built in step B4.

- `apply.rs`: `Input::Apply` applies the next committed entry from its own
  bytes. An entry with no bytes, Raft's own at a new leader, moves only the
  applied index. Otherwise `wire::batch::read` reads the batch: its
  length, its checksum, its head and every record, strictly. That is the
  one check this copy makes of the bytes (`batch-checksum.1`). Then the
  head must match the entry and the group: the resource, the group, the
  entry's term, and the offset of the next record to apply (offsets count
  from 1). An entry out of order, bytes that do not read, or a head that
  does not match is a kernel fault: a panic that names it. `Input::Opened`
  applies a member's batch that the link's read read strictly, by that
  read's mark: `wire::batch::open` checks the length, the head and the
  mark's length and checksum, so a follower runs each batch's checksum
  once (since the cuts before H4c's switch).
- An entry this copy did not judge in the term it leads in applies from
  its bytes: the apply hashes every
  change's key in the batch first, then applies the records in order. A
  record's key is its row-key list with its count first, as SHAPES 5.1
  writes it, which is also what a place holds. A whole-row set looks its
  key up in the key index before it makes a place, so a key has one place
  (`row-store.1`'s second marker). A record on a key with no row changes
  nothing. An outcome record takes an offset and changes no row. A key
  the judge took with no place is in the overlay, and the key index names
  its overlay id: its first whole-row set applied makes its place, with
  the overlay's log-end facts, the index entry then names the place with
  no new hash, and the key leaves the overlay (DESIGN 2.6). The judge takes no insert (DESIGN 2.5), so an
  insert in an entry is a kernel fault.
- Each record, a change or an outcome, moves its slot's applied sequence
  and notes its number in its writer's stream, with the answer a repeat
  of it gets (`stream-numbers.5`); the batch's writer time moves the
  applied time. Only the applied layer moves there.
- `fold.rs`: one change folded into its row's place. It takes the
  change's field path and value, not the change, so a tail row's spans can
  feed it at step B6. A whole-row set sets the value; it leaves the row
  as it was when the row is there and its whole value is the value set,
  by `Object.is` (a null over a null, the same boolean, int or text; never
  an object). A whole remove empties the value and keeps the place and
  its key. A field write or a field remove runs `wire`'s edits, which copy
  `data` 5's laws, so the row is the one a client's `data` makes
  (`fold-all.1`). The version moves even when the value does not
  (`row-version.1`). Where every step walks into an object that holds the
  field, `wire::edit::leaf_span` says where the old leaf sits: a new leaf
  of its length is written over it in place (`Place::write_at`), and one
  of another length is spliced in, with no second walk. Every other write
  goes through `set_at`, so the row and each refusal are `set_at`'s. A
  field edit `wire` refuses (an array's item removed, an inherited name,
  past 60 deep) changes nothing, not even the version.
- Each record that moved a row's version makes one notice: the change's
  type, whether the row is as it was, the row number and the version
  (SHAPES 10.6), and its row's bytes only while something listens
  (step B8, below). The notice also says whether the record took the
  row out (flag bit 5, read by `removed()`): only a whole remove does,
  though a field remove has the same change type. The notices wait in
  the group's window for the take, and `Effects::made` counts a step's. The apply sets each found
  place's log-end facts to its applied ones unless they are past the
  record, which happens only on a copy that judged past what it applied:
  a follower's log end is its applied state.

`tests/apply.rs` holds them, through the door: rows made, found and
removed; every edit law `wire`'s tests pin, applied to a stored row and
checked against `set_at`'s and `remove_at`'s bytes; a same-length write
through an array index, and one that would nest past 60; wide rows, and
rows that cross the 88-byte line; a seeded run of 3,000 batches against a
plain model of rows; and each head check's fault. After every entry
they check that each place's log end is its applied state. Unit tests in
`apply.rs` check each notice's flags, row, version and removed bit on
every way a fold can go, whole-row sets of the row's own value included;
one in `fold.rs` checks which way each field edit went (the same, in
place, spliced, or a whole new row) and that its bytes are `wire`'s. The
simulator's event tables for E7 and E11 drive the apply too, long rows,
refused edits and removed rows included, and each of the three markers
turns them red when switched off (`sim-run kernel-events --off <id>`).

Since slice 4's apply step ([spec/SURFACE.md](../../spec/SURFACE.md)
5.14), a merge's run, two or more field sets one text step deep on one
row in one entry, is folded in one pass while nothing listens
(`fold_run`, through `wire::edit::set_each`): the row read once and
written once, and each record then given its version, notice, kept
answer and log-end facts as its own fold gives them. A run is looked
for only in a batch that may hold one: on the leader a batch a merge
was judged into, on a follower an entry with two records in a row on
one key; every other batch walks a loop with no look. While something
listens each record is folded alone, as above. `tests/runs.rs` holds it:
seeded runs against a plain model that folds each record alone, and
against a twin copy that always listens.

## The judge and its tables

Built in step B5.

- `judge.rs`: `Input::Asks` judges a step's asks. First it warms them:
  their keys hashed, then their first key index entries found, then both
  cache lines of the places found touched, each pass over all the asks
  before the next, so their cache misses overlap (DESIGN 0, pick 3). Then
  it judges each ask in turn at the log end, in `writer-judging.7`'s
  order:
  1. the stream: an ask at or below its stream's mark is a repeat,
     answered from its kept answer and never judged again
     (`stream-numbers.4`, `.7`, `.8`), or `skipped` once the writer's floor
     dropped that answer (`.9`); one whose number before is above the mark
     is refused `gap` at once (`.6`);
  2. what slice 1 leaves out, refused at once with an internal code
     (`judge::LEFT_OUT`, 255, never sent): a count of items not 1, a bit 6
     that does not match the stream's bit 63, which is wrong in any slice
     (a deriver's marked write is judged since stage M's M2: below), a
     guard past `version` (but, since AV, a whole row's `absent` and
     `present`, and since A2 a field's too, and since A2's last part
     `equals` on a row and on a field; `lock` and `expired` stay left
     out), an op whose operand or bound is not a number (since A2), an
     insert or an order step, a write that would nest past 60, whatever the path
     names; then, since SR2b, a step `__proto__` is refused `bad-key`
     (`shape-rule.2`); then a name every JavaScript value inherits but
     `__proto__` is left out too (the order since SR2b's review). A
     left-out ask changes nothing, not even the mark. Floats, arrays and bytes are taken since
     step B11, with no walk of the value: the strict read says which tags
     a change holds (`Change::holds`);
  3. once the key's facts are found, on a row there, a field write whose
     path steps below bytes by a name that is not an index or `length`,
     which `wire`'s edits refuse and `data` 5 does not, is refused
     `bad-shape` (`shape-rule.3`, since V5-50; it was left out before).
     The judge reads the log end exactly: the applied value, walked only
     when `ba` says bytes may sit there, and where a record judged but not
     applied may hold bytes (`bp`, or the overlay's flag), the value the
     walk folds (below). Then, since SR2b, `shape-rule.2`: a field write
     below a text, a number or null, or on an array by a name, `length` or
     an index past its end, is refused `bad-shape`, and a remove of an
     array's item or its `length` `sparse-hole`, read by `wire`'s
     `shape_at` a step at a time on the row's log-end value (DESIGN 2.5).
     Then a field write to a row not there at the log end is refused
     `absent-row` (`judged-writes.6`). Since A2 (spec/SURFACE.md 5.6) one
     read of the log end gives all of this, and also whether a field is
     there and the number an op works on (`Group::read_end`);
  4. the version guard against the log-end version, else (0, 0)
     (`judged-writes.1`); since AV (spec/SURFACE.md 5.5) a whole row's
     `absent` and `present` against the row's presence at the log end
     (the applied row and every record judged on it, sealed or not),
     under the same id, and since A2 a field's against the field there,
     as JavaScript reads it, a field holding `undefined` not there
     (`field-guards.1`); a failed one is refused `conflict` with the
     version the row holds;
  5. a remove of nothing writes a record with no change, answered with the
     row's version (`judged-writes.4`);
  6. since A2, an op (`judged-writes.2`): add, max, min or the bounded
     add, worked out in JavaScript's double arithmetic (`wire::op`) on
     the number the path holds at the log end; what is missing starts
     from the op's identity (`judged-writes.3`); a bound crossed, or a
     path holding what is not a number, is a final `conflict`; the
     record and the row after it are held to 1 MiB and 64 MiB
     (`writer-judging.8`), else `too-large`;
  7. the take: the record into the open batch (an op's as a plain set of
     its result), the key's log-end facts on its place, or in the overlay
     for a key with no place yet, the mark raised and the answer kept. An
     op's result waits in the tail beside its row (`tail::Made`) and goes
     out with the answer, at the commit, beside the version.
- A final refusal (`client-sessions.7`: `conflict`, `absent-row`,
  `bad-shape`, since SR2b `bad-key` and `sparse-hole`, and since A2 an
  op's `too-large`): a first send's leaves no record
  and its answer rests on the log end it was judged on; a resend's is
  logged as an outcome record. A deriver's marked write refused on the
  row is logged on every copy, its first send too (`srchi-marks.6`).
- An answer that rests on the open batch's records waits in the group
  (`Group::waiting`); one that rests on no record goes at once. Until
  step B6, nothing counted as committed; since B6 the answers wait in
  the tail (below).
- `shape.rs` (since SR2b): how a walk finds a key's log-end value. A key
  at its applied version is read in place. Else an index over the tail
  rows chains each key's records newest first, and the walk folds them
  with `wire::edit` from the last whole-row record, else the applied
  value, else `{}`, keeping the fold for the next walk of that key. A
  record in the open batch is read from the group; one in a batch sealed
  and not yet applied is read through the door: the caller steps the
  group by `Group::step_held` and a view of the batches it holds
  (`kernel::Held`; index 0, the sealed batch waiting for its place). A
  walk that needs a batch the view does not give panics, naming
  `shape-rule.2`. It replaced the bytes log (B11b's), which went at SR2b.
- `end.rs`: a key's log-end facts, its place's (`writer-judging.1`), else
  the overlay's (`fold-all.2`), else not there. The find the warming made
  is the ask's one probe of the key index: when its first entry is not the
  key, or it found a hole, the judge goes on from there, as a find from
  the start would go, since the warming gave each table room for the
  step's keys first and nothing in a step moves an entry (CP3).
- `overlay.rs`: the keys judged with no place yet, in a ring in the order
  judged, with their bytes in one arena. A key leaves at its first
  whole-row set applied, the take that put it there, so the overlay keeps
  no count of records still to apply.
- `streams.rs`: per slot and stream, the mark and the kept answers, as
  applied and at the log end, in an open addressing table of its own.
  Since step B9a's cuts a stream is two cache lines of 64 bytes: the
  slot, the stream number and the log-end layer, which the judge reads,
  in the first, and the applied layer in the second. Each layer keeps
  its first `HOME` kept answers, 32 bytes each, in the stream's own
  record, and the rest in a spill a stream apart, read only when the
  layer holds more (`HOME` is a dial, first value 1, DESIGN 2.2 and
  7.2). So a steady record's answer needs no block of its own, and the
  judge and the apply no longer wait on one. The unit tests in
  `streams.rs` pin the layout and the order of a layer's answers across
  its home and its spill, and, with the `tally` feature, CP10: a long
  run of steady answers on both layers of 64 streams makes no new room
  anywhere in the table, so no answer reached a block of its own. With
  the tally, a test also takes each way to a stream's layers in turn
  (`note`, `kept`, `settle`, `reset_end`, `each`, `mark`, and `all` and
  `reset_ends` for every stream) and wants each to count the streams it
  hands out (PK7). The list is not held by its names alone:
  `tests/rules.rs` reads `streams.rs` and wants every function that
  names the table's streams or their spills to count as it lists and to
  be called by that test, or to be named there with why it hands out no
  layer, so a new way that counts nothing turns it red. A `{:?}` of the
  table walks every stream uncounted; no step makes one.
- `seq.rs` and `time.rs`: each slot's sequence and the writer time, as
  applied and at the log end. A new copy shows a sequence of 0 for each
  slot and a time of 0.
- `batch.rs`: the open batch and the record writer. Each record takes its
  slot's next sequence at the log end (`slot-sequence.1`) and carries the
  writer's stream, number and floor (`stream-numbers.5`); its change is
  copied from the ask's bytes once (CP2). With the `tally` feature it
  counts its records, their bytes and the bytes of the changes it copies,
  as it writes them. The seal is step B6's (below).

`tests/judge.rs` holds them, through the door: a write at the mark, one
above it with a gap, a repeat until the floor drops its answer, a stale
guard first sent and resent, a repeat that waits until its kept answer
commits, a field write to a row not there, a remove
of nothing, each thing left out, floats, arrays and bytes taken at any
depth, a field write below bytes refused `bad-shape` each way it is read
(the applied value, a judged record, the overlay, a gain's fold) and
logged on a resend, `shape-rule.2`'s kinds (a parent made an array, a
text, a number or null by a record in each place it can sit, with the
door and without it; an index inside an array and an append kept;
`__proto__`; a walk that needs a batch not given) and its seeded test
against a model that keeps every row's full log-end value, so a late earlier copy gets the kept refusal, a new key in the overlay until its first
record applies, a log end kept through an apply of part of what was
judged, an applied entry's numbers, sequences and time, and asks
given in one step judged as if one at a time; and a seeded run, with
floats, arrays and bytes, judged, sealed and applied at random points,
checks that the judge takes no write the log end refuses, against a log
end folded with `wire`'s edits beside it (since B11's review, which found
four bugs in the bytes flags that only such a run caught). With the
`tally` feature it counts CP2 and CP3. The simulator's event tables for E2 and E4, and a
seeded test against the model's path, ask by ask and then in steps of
several asks with part of what was judged applied, on nine keys and on
1,200, drive the judge too ([sim](../sim/README.md)).

## The seal, the tail and the commit

Built in step B6.

- `batch.rs`: `Input::Seal` fills the open batch's head (the term this
  copy leads in, its first record's offset), writer time, at least the
  clock given (`writer-time.3`), and the checksum over the batch
  (`batch-checksum.1`). Then it swaps the sealed bytes into
  `Effects::batch` and takes the buffer the caller left there, so the
  caller keeps the free list of batch buffers and takes each batch out by
  swap. A seal of no record gives no batch. A seal panics on a copy that
  leads in no term, and while the batch sealed before it has no index.
- `tail.rs`: a **tail row** for each record judged (its slot, sequence,
  stream and numbers, its kind, where its key sat, the spans of its field
  path and value, and who waits for its answer), a **batch row** for each
  sealed batch, and the **rests**, answers with no record of their own.
  `Input::Appended` gives the newest batch row its index.
  `Input::Committed` walks the batch rows at or below the commit and sends
  their answers, and the rests now due, in the order judged
  (`writer-judging.2`, `.10`). A rest rests on the open batch if it holds
  records, else on the newest batch not committed, else goes at once.
- A kept answer names what holds its record in one unit on both layers:
  an entry's index, or a batch number tagged `BATCH` until the commit
  reaches it (DESIGN 2.6).
- `apply.rs`: an entry that is the oldest batch this copy sealed in its
  term applies from its tail rows (`row-store.9`): no key hashed and no
  record read (`row-store.2`, CP4); the fold takes the field path read
  over its span and the value's span. A key that left the overlay since
  it was judged is found at its place. The rows, versions, notices and
  tables are those the apply from bytes makes.

`tests/tail.rs` holds them, through the door: a seal of nothing, a seal
with no term, the sealed bytes read strictly and the same as `wire`'s
writers give and as `wire`'s golden batch three, `Appended`, answers sent
in the order judged at the commit, each place a rest can wait, a seal
before the last batch has an index, a repeat that waits on its kept
answer's batch, the overlay's move with a field write judged before it,
and the apply from tail rows against the apply from bytes on seeded
batches: the same rows, tables and notices, the tables as sets, since a
stream's place in the table is when that copy first made it, at the judge
on a leader and at the apply on a follower; a test of two streams shows
the two orders differ. With the `tally` feature it
counts CP4, across each apply the leader makes from its tail rows, by the
counters inside the key index's hash and the apply's one read of a batch;
CP3 there, no find of a key or a stream across the leader's commit and
its apply; and CP9, in two frames: with no take, and with a take each
step, as slice 1a runs, where a record whose row is new to its window
also saves a copy of the row and nothing more. `tests/alloc.rs` holds
CP1: a scan of the files a record runs through for words that make a
heap block, the conversions `Vec::from`, `from_iter` and `.into()`
among them, and `Vec::<`, `Default::default` and a slice's `.repeat(`,
and, since a review of step D2, for words that give a block back
(`shrink_to_fit`, `shrink_to`, `split_off`, `drop(`),
with a test that it can fail, and, with the `tally` feature, every buffer's room
through 8,000 steps of steady records, which must not grow after the
warm-up it names. The simulator's event tables for E5, E6 and E7 from tail
rows, and the seeded test against the model's path from the seal to the
apply, drive them too ([sim](../sim/README.md)).

## The gain, the loss, the drop and the cut

Built in step B7.

- `lead.rs`: `Input::Gained` builds the log end again before any
  judgement: every stream's log-end layer, every slot's sequence and the
  writer time go back to their applied layers, never the places, then
  each entry of the tail, the log past the applied state, is folded from
  its own bytes into the log end, with a tail row for each record and a
  batch row for each entry (`writer-judging.5`). An entry of an earlier
  term applies from its bytes later; one of the term the copy leads in,
  which only a drop folds, applies from the fold's rows (`row-store.9`).
- `Input::Lost` lets every answer waiting go as `unknown`, in the order
  judged (`writer-judging.3`); puts the log end back to the applied state
  where the tail names it, each tail row's place, stream and slot, and
  the writer time (`writer-judging.5`); drops the overlay with its key
  index entries; and drops every tail row, batch row and rest, so a row
  judged in one term never applies in another (`row-store.9`). The term,
  the open batch's records and the next batch's offset go with them.
- `Input::Dropped` answers what rests on the batch dropped, or on the
  open batch, as `moved` with the transfer's target or `no-leader`, keeps
  every other answer as a rest on its entry's index, and builds the log
  end again as a gain does from the tail it is given
  (`writer-judging.11`).
- `Input::Cut` changes nothing: a cut reaches only a follower, which
  holds nothing past what it applied but the log.
- The apply keeps its log-end writes in step B5's form on every copy
  (DESIGN 2.6): a place keeps a log end past its record's version, and a
  key leaving the overlay takes the overlay's facts.

`tests/lead.rs` holds them, through the door: a gain on seeded steps
builds the log end the old leader judged at, then judges and seals as it
does; a leader's log end holds through an apply after a gain; a loss
answers every answer waiting `unknown` in the order judged; an entry a
new leader wrote at an index judged here applies from its bytes; a copy
that lost gains again as a new copy does; a drop answers what rests on
its batch, builds the log end a gain builds, and, with the `tally`
feature, applies the leader's own entries from rows; a cut changes
nothing; and the faults panic: a gain on a leader or with answers
waiting, a loss on a copy that leads in no term, a drop with no batch
waiting for its place. With the `tally` feature it counts PK7: a reset
puts back one place, one stream and one slot a tail row at most, never
every place, stream or slot, counted where any place is read or written
(`Chunks::reads`, `Chunks::writes`) and where the stream table hands out
a stream or a slot's sequence is read or written (the tally's
`streams_reached` and `slots_reached`).
The simulator's event tables for E5's drop, E8, E9 and E10, and its
seeded test of gains, losses, drops and cuts against the model's path,
drive them too ([sim](../sim/README.md)).

## The take, the listen and the reads

Built in step B8.

- `window.rs`: the **window** is the notices made since the last take,
  with their rows' bytes in an arena beside them. `Input::Take` hands
  them on by swap: the window's two buffers and the caller's emptied
  `Effects::notices` and `Effects::arena` change places, so two blocks
  of each go back and forth and steady takes make no heap call (CP1).
  `Effects::listened` says whether the notices carry bytes. Then the
  next window opens; windows are numbered from 1 in 64 bits.
- `Input::Listen(on)` asks for a listener to come or go. It takes effect
  at the next take, so every notice of one window is of one kind. While
  something listens a notice carries its row's bytes after the record,
  unless its flags say the row is as it was (bit 3) or gone (bit 5).
  The notice made while something listens carries `row-store.4` (off: no
  notice is made while something listens, M7's kernel form). While
  nothing listens the arena stays empty (CP5).
- **Since S6's kernel half** (DESIGN 6, "S6k as built"). While something
  listens, a row's first notice in a window has bit 2 and the row as the
  last take left it: its saved copy's bytes, or no row, a span of length
  0, for a place made in the window or saved while not there
  (`Effects::before`, one span a notice with bit 2). A take something
  listens to, whose window had nothing listening at some moment since the
  take before, gives `Effects::again` in place of the notices: each row
  they named, once, in row number order, with its saved copy's version
  and bytes, or none. That is the take that turns listening on, and one
  after listening went off and came back, which a flag beside the switch
  notes; the choice is `row-store.4`'s second site (off: the notices, as
  at B8). The window also counts the rows there, moved by the apply when a
  row comes or goes, and keeps the count at each take (`Group::count`).
- **Reads as of the last take.** Before the apply first edits a found
  place in the open window, it saves a copy of the place's applied
  version, its presence and its value's bytes, read through the place's
  key and value, never its words; then it marks the place, word 2 the
  window's number and word 3's high 32 bits the copy's (DESIGN 2.3). A
  place made in the window gets the mark and no copy. A read finds the
  copy when the mark names the open window. The read by key carries
  `row-store.3` (off: the row as applied now, M6's form); `read_pass`
  and `key_at` read the same copies with no marker of their own. A take
  frees the open window's copies. A row saves one copy a window, so with
  a take each batch and each record's row new to its window, one a
  record: CP9's second frame counts it (the tally's `saved`).

`tests/window.rs` holds them, through the door: a read between takes, by
key, by row number and as a full pass, shows each row as the last take
left it, long rows and rows made or removed since included, and with the
`tally` feature one copy a row edited in the window; a listener comes and
goes at the next take, with each notice's flags, row, version and bytes
exact; since S6's kernel half the take that turns listening on and one
after listening went off and came back give rows to read again, and a
key removed and added again in one take keeps its row number; and a
seeded run against a plain model of rows that keeps a copy of its rows
at each take, whose field writes hold ints, floats, bytes and arrays,
and which works out bit 2, the bytes before, kind 8 and the count. `window.rs`'s own tests count CP5: with nothing
listening, no notice has bytes and the arena stays empty; with a
listener, the arena holds exactly each changed row's bytes. The
simulator's E13 tables and its seeds on the kernel's path drive them too
([sim](../sim/README.md)).

## A call's take

Built in step D1, the first step of stage D.

- `calls.rs`: a call comes by its own input, `Input::Call`, one call a
  step, between two steps of `Asks`, in arrival order. It goes through
  the stream check a write goes through, the same code and the same
  markers (`Group::stream` in `judge.rs`): at or below its stream's mark
  it is a repeat, and with a number before above the mark it is refused
  `gap`. Past both it is taken. The take puts the **take record** in
  the open batch (`stream-numbers.5`; off: no take record, the number
  kept in memory alone): SHAPES 5.2's record kind 1, an outcome with no
  change, with the slot's next sequence, the call's stream, number and
  floor, its path's row steps and the outcome byte 3. It holds no
  method, no argument and no value. The same step pushes a tail row with
  no place and no answer, raises the stream's mark at the log end and
  keeps `skipped` as the number's answer. The judgement is `Call`,
  stamped with the record's version. The take answers nothing: a call's
  answer is its run's.
- **No table of running calls** (DESIGN 2.5 step 1). A copy of a taken
  call is looked up nowhere: the take record has put the call's number
  at the mark, so the copy is a repeat, told `skipped` once that record
  has committed and never before. No judgement says an ask waits:
  `Verdict::Waits` left with this step.
- **The running calls.** For each call taken in the term it leads in,
  the kernel keeps the reply token, the copy number and what the take
  record rests on, in the order taken, in room it uses again. A loss
  answers each `unknown`, after the answers that waited, in the order
  taken. A dropped proposal answers `unknown` each call whose take
  record is in the batch dropped or in the open batch behind it, and a
  copy of a call that rests there, where a plain write is refused
  `moved` or `no-leader`; a call whose take record was appended before
  stays. The third way out, the handler's end, comes in a hand-in
  (below).
- **A take** hands up in `Effects::calls` each call taken since the last
  take and still running, once, with the term.
- The apply of a take record, from tail rows or from bytes, moves the
  applied mark and keeps `skipped`; it writes no row and makes no
  notice. A gain's fold of one does the same at the log end and makes no
  running call.
- **An ask behind a live call** is refused `retry` since step D3
  (below). Until then the kernel judged it as any other ask, which is
  the control `ka-c0`'s form.

`tests/calls.rs` holds them, through the door: a call's take, with its
record's bytes, its mark and its going up at the next take; a follower's
apply of a take record from its bytes; a copy's `skipped` at the take
record's commit and not before; a call that meets `gap`, refused at once
with nothing kept; a loss and a dropped batch, each answering `unknown`
in the order taken; a call not yet handed up whose batch drops, which
never goes up; a call's floor, which drops the answers kept below it,
at the log end and then in the applied table, from the leader's rows
and from a follower's bytes; with the `tally` feature, the running
calls' room used again; the panics for a root call, for a call
on a copy that leads in no term and, since the reviews of step D3, for
a call whose row steps were walked (the slot and the partition are read
from the list's next step); and a call for a slot the group's log
does not hold open, `moved` at once, with no take record and none
running (`slot-table.1`). The simulator's five call tables and
its seeded tests with calls against the model's path drive them too
([sim](../sim/README.md)).

## The hand-in

Built in step D2: what a call's handler hands down. DESIGN 2.5 has the
rules, each written before its code.

- `hand.rs`: a hand-in comes by `Input::HandIn`, one a step, as SHAPES
  10.2's bytes. The kernel reads it whole and strictly, with
  `wire::hand::read`, before it changes anything. Bytes that do not
  read, a hand-in for group "none", and one for another resource or
  group are the caller's fault: each panics by name.
- **It finds its call** by the link and the ask number of the reply
  token the call was taken with, by a walk of the running calls. So no
  two running calls may share both: a call taken with a running call's
  two numbers panics.
- **A late hand-in** (`stream-numbers.13`; off: judged all the same
  while the copy leads). When the copy leads in no term, or no running
  call has the hand-in's two numbers, the hand-in is dropped: each
  change is answered `unknown` at once, to a token of those two numbers
  alone, and judged `Dropped`. Nothing is logged and no call is
  answered. A loss empties the running calls, so a hand-in of a call of
  an earlier term is late.
- **A handed-in write.** Each change is made an ask of one write and
  given to the judge's own code, so the same lines judge it. Its stream
  is the slot leader's own, stream 0, its number the slot's next
  sequence and its floor that number (`stream-numbers.12`; off: the
  call's stream and number, so it is a repeat). Its guard is the one it
  carries and no other (`writer-judging.9`; off: no guard). Stream 0 and
  that floor are the model's picks, which SHAPES 5.2 drafts (its fields
  5 and 7).
- **The own stream is a hand-in's alone.** An ask from outside that
  names stream 0, a write or a call, is left out: refused at once by
  the code that never ships (255), before the stream check, with no
  record, so it neither reads nor moves that stream's state. Else an
  outside ask could make a handler's write a repeat that is never
  logged, or be told a handler's record's answer. A plain write pays
  one test of its stream's id for it, 1.0 to 9.0 instructions a record
  by how the bench is built (DESIGN 7.2). The model takes such an ask
  as any other; the world never sends one (DESIGN 2.5).
- **Its answer** is an `Answer` like any other, with the call's reply
  token and copy number 0. `Effects::hands` names it by its place among
  the answers, with the change's number in the run. One that waits is a
  rest of the tail: a commit sends it in the order judged, and a loss
  and a dropped batch answer it `unknown`, never `moved`.
- **Numbers in a run** are 1 or more and rise inside one hand-in, which
  the read checks. They must rise from one hand-in of a run to the
  next too: a first number not above the run's last panics.
- **The handler's end.** An outcome of 1 (ended, with a return value) or
  2 (refused, with a code and a reason) ends the run, after its changes
  are judged. The call's answer leaves once every record of the run has
  committed (`writer-judging.10`, its second site; off: at the end): at
  once when all have, else at the commit that reaches the newest one.
  It goes to the reply token and the copy number of the ask taken, with
  code 0 or the refusal's code as the hand-in gave it. The kernel reads
  nothing into that code: the read holds it to SHAPES 11.7's names and
  lets only `threw` come with changes. `Effects::ends` names it by its
  place, with its value's bytes in `Effects::results`. One commit
  answers the calls it frees in the order taken. The value waits in a
  buffer that is used again.
- **A drop and a loss.** A call whose newest record, its take record or
  a handed-in write's, is in the batch dropped or in the open batch
  behind it answers `unknown` and leaves, ended or not. A call whose
  records were all appended stays, and its end still waits for their
  commit. A loss answers each handed-in write that waited `unknown`,
  then each running call, and an ended call gets no value.

`tests/hand.rs` holds them, through the door: a hand-in's writes, their
records' bytes in stream 0, their answers and a follower's apply; a
refusal at once; a write to another slot; numbers that skip; a remove of
nothing; the end at once and at a later commit, two ends in the order
taken; a refusal's code and reason; a hand-in after the end, and a
second end; the late hand-ins; a copy that never led; a drop, with a
refused write that waited and an ended call whose record went, each
`unknown`; a loss; each panic; and, with the `tally` feature, the kept
values' room used again. Since a review of step D2 it also holds: an
ask from outside that names stream 0, a set and a call, each left out
while a handed-in write still passes; an end for a call no take has
handed up yet, after which a take hands up only the calls not yet
handed up; a commit that answers an ended call while a newer call
waits to go up; and, with `tally`, a kept value's buffer that comes
back after a second end, a loss and a drop, so the calls' room is the
same each round. And a handed-in write for a slot the group's log does
not hold open is `moved` at once among the hand-in's answers, with its
number in the run, while the run goes on (`slot-table.1`).
`tests/alloc.rs` takes a call and ends one by a hand-in in
each step of its steady run (CP1). The simulator's six hand-in tables
and its seeded tests with hand-ins against the model's path drive them
too ([sim](../sim/README.md)).

## `retry` behind a live call

Built in step D3, the last step of stage D's code. DESIGN 2.5 has the
rules, each written before its code.

- `run_stream.rs`: while a run of a writer's call to a partition is
  **live**, a later ask of that writer to that partition is refused
  `retry` (SHAPES 11.7's 142), at once (`stream-numbers.16`; off: the
  ask is judged by the steps below, as any other). A writer is a stream.
  A run is live while it is among the running calls and no hand-in has
  ended it. So it is live from its take until its handler's end, not
  until its answer leaves, and a run gone at a loss or at a drop holds
  nothing back. The running calls hold only the calls taken in the term
  the copy leads in, so a call taken under an earlier leader is never
  live.
- **A partition's name** is the tag and the payload of the first step of
  a row key (SHAPES 5.1). Two partitions can share a slot, so the slot
  alone would refuse too much; and a text step and a number step can
  hold the same bytes, so the tag is part of the name. Each running call
  keeps its partition's name beside its stream (`calls.rs`). The names
  sit end to end in one buffer of the running calls' own, in the order
  taken, and when a call leaves, the names after it move down. The room
  is used again.
- **Where the check sits.** It is step 4 of the judge's order (DESIGN
  2.5): after the stream check's repeat and `gap`, before a call's take,
  before the asks slice 1 leaves out and before the shape check. A write
  and a call from outside are checked alike. A hand-in's write is never
  checked: it is the run's own.
- **The answer** goes to the ask's own reply token and copy number, with
  no version and no server, and rests on nothing. The judgement is
  `Retry`, with no stamp and the stream's mark as it stands. Nothing
  changes: no record, no sequence, no mark, no kept answer, no tail row,
  and for a call no run. So a copy of the ask is judged afresh: `retry`
  again while the run is live, and by the steps below once it is not.
- **The cost.** With no call running the check makes no walk. In the
  source it is one test, that the running calls are empty. As compiled
  a plain write pays two tests, the hand-in's flag and then the running
  calls' count, five instructions, in each of the three builds gate 9
  reads (DESIGN 2.5, point 3). While calls run, an ask from
  outside walks them once: a run's stream is compared first, then
  whether its handler has ended, then its name's bytes. Before the walk
  the ask's own partition name is read from its row key, whether or not
  a run has its stream: the first running call costs a taken plain write
  about 244 instructions as built, counted outside the repo. A cut of
  that read was counted under a rule written first and not kept (DESIGN
  2.5, "The walk an outside ask pays"). When a run leaves, every staying
  run's name is copied, so the names sit end to end: a cost named there
  too, with no number.
- **The control.** With `stream-numbers.16` off for a whole run the
  kernel is the leader-path page's control `ka-c0`. Off in a run of
  `kag-c0` it is that page's plant s19.

`tests/run_stream.rs` holds them, through the door: the refusal field by
field, and that it changes nothing the door shows; a copy of a refused
ask, judged afresh; a run live until its handler's end and not until its
answer leaves; another writer and another partition, which wait for
nothing; a name of many bytes, of no byte and of a number, and a text
and a number of one byte; each run's own name when another run leaves; a
later run's name that moves down when an earlier run leaves, in three
tests of calls that overlap for 60 rounds, one for each way a run leaves
(an end answered at once, a commit, a drop), each way alone, which hold
the answers and, with the `tally` feature, the names' room; a
run gone at a loss, and a call of an earlier term; a run gone at a drop,
and one that stays; a repeat and a `gap`, answered first; an ask slice 1
leaves out, refused `retry` first; a hand-in's write, never refused,
also under `stream-numbers.12`'s off form, in a copy of the test's
binary; the rule switched off; and, with the `tally` feature, the names'
room given back each way a call leaves. The simulator's four `retry`
tables and its seeded tests under `kag-c0` and under the control drive
them too ([sim](../sim/README.md)). `tests/alloc.rs`'s steady run (CP1)
sends its calls in two streams in turn, so no call comes behind a live
call of its own stream, and it is green. With one stream each call came
behind the one before: the test was red from this step's code until
that draw changed (DESIGN 5.5). Since the reviews of this step each of
its steps also sends one ask behind the live call, in that call's
stream and to its partition, and asserts the `retry`: so the steady
state walks the running calls, compares a name and makes the refusal,
with no room grown after the warm-up.

## A deriver's marks

Built in stage M's M2 and M3, with the deriver's design
([server/derive/DESIGN.md](../../server/derive/DESIGN.md) 2.9). A
deriver's reader writes on a stream of its own, bit 63 set and its name's
part in bits 12 to 62, and its numbers are its marks.

- **A marked write**, bit 6 on a bit-63 stream, is judged as any write; its
  record carries bit 6, which `wire`'s record writer sets from the stream.
  A bit 6 that does not match the stream's bit 63 is left out, as the
  whole ask's read refuses it.
- **A marked write refused on the row** (`conflict`, `absent-row`, and
  since V5-50 a shape check's `bad-shape`, `shape-rule.3`) is logged on
  every copy, its first send too, so the refusal raises the
  mark and a later copy gets it kept (`srchi-marks.6`, in `refuse`,
  beside `client-sessions.7`, since the owner read that rule as a limit,
  V5-49 item 5). Off, it is logged as a plain refusal, never on a first
  send.
- **A bare mark**, an item with an output slot and no change, takes its own
  path (`judge.rs`'s `bare`): its slot from the item, a slot at or past the
  smaller of the group's count and `wire`'s 4,096 (`GroupOpts::bare_slots`,
  since stage M's review) left out before the stream table, a slot below
  that bound outside the run the group's log holds open `moved` at once,
  as a write's is (`slot-table.1`, since `v5`'s S3b came into stage M),
  then the repeat and `gap` checks, then a record of its own, kind 2, with no key
  (`srchi-marks.12`; `batch.rs`'s `Put::Mark`, `tail.rs`'s `Kind::Mark`).
  Its answer is done with no version, sent when its record commits. The
  warming passes over it, so it makes one stream probe and no key index
  probe (CP3).
- **Its apply**, from tail rows or from bytes, raises its slot's sequence
  and its stream's mark, keeps its answer and makes no notice; a gain's
  and a drop's fold give it a tail row. A committed bare mark to a slot at or
  past that bound is a kernel fault, and the panic names `srchi-marks.12`.
- **`marks(h, f)`**, a view, gives each deriver's stream of name part `h`
  with its slot and its applied mark, never a mark still in the tail
  (`srchi-marks.14`, in `streams.rs`'s `marks_of`, which PK7 counts as a
  walk of every stream). Since stage M's review it gives only a stream
  whose mark is above 0, so a stream the judge made for an ask left out,
  a `gap` or a lost tail is not given, and a leader gives what a follower
  of the same log gives. Its form at the WASM seam
  comes with the server's step S6.

`tests/judge.rs`, `tests/lead.rs` and `apply.rs`'s and `streams.rs`'s
unit tests hold them; the simulator's tables KM1 to KM7 drive them
through the door ([sim](../sim/README.md)).

## A session's lapse

Built in stage L's L1 (V5-54; DESIGN 6, stage L). Once `#sessions` has
committed a session's lapse, Node feeds each other group it holds the
session's id (`Input::Lapsed`, from the server's S5b). `lapse.rs` keeps
the sessions fed, on every copy, and the sessions ended in two layers, as
the streams' are: those this copy applied, and those at the log end only.

- **The check**, in the stream step a write and a call share, after the
  repeat check and before the gap check (`client-sessions.5`). Only a
  stream with bit 63 clear is read: a deriver reader's has no lease, and
  a feed of one, or of the slot leader's own stream, 0, panics. While
  nothing was ever fed or ended, it is one load and one branch; after, a
  lookup in two sets and in the short list of ends not yet applied.
- **The end.** The first attempt past its repeats of a fed session the log
  end has not ended ends it: a record of the refusal outcome with code 60
  (`wire::answer::LAPSED`) and the attempt's numbers, logged on a first
  send too. Its answer, `lapsed`, waits for the record's commit; a call's
  waits as an answer to a copy of a call, so a drop answers it `unknown`.
- **Every later attempt** of an ended session, not taken before the end,
  is `lapsed` with no record, its answer resting on the log end, so it
  never goes before the end has committed (`client-sessions.9`). The end
  raises no mark and keeps no answer, so an attempt numbered below it and
  never taken is `lapsed` too, never `done`; a copy of an attempt taken
  before the end is a repeat and keeps its answer.
- **The apply**, from tail rows or from bytes, and a replay, put the
  session in the applied layer, fed or not; a gain's and a drop's fold put
  an end still in the tail in the log end's; a loss, a drop and a gain's
  start empty the log end's layer.

`tests/lapse.rs` holds them, through the door, each row shown red on a
planted mistake of the code it covers, with one session across both
slots, several asks in one step and a drop whose fold meets the end in
an earlier batch, and `client-sessions.5` and `.9`
with each switch off, in a copy of the test's binary: no world of the
simulator feeds a lapse, so neither id bites there (DESIGN 4.3).

## Node, the tape and the links

Built in the server's step S3a, with the recorder's step R3, S3b and
S3f ([server/DESIGN.md](../../server/DESIGN.md) 2.4, 2.5 and 2.11, and
[spec/RECORDER.md](../../spec/RECORDER.md) 2.1 to 2.4 and 5.2, each "as
built").

- `node.rs`: `Node`, a server's kernel state above its groups.
  `Node::step(NodeIn, &mut Tape, &mut NodeOut)` is its one way in: it puts
  the input on the tape whole (`input-recorder.1`), runs Node's code, then
  folds the step's effects into the tape's digest. An input is a link up
  (with the peer's `HELLO`), a link down, a frame, bytes sent, a tick, a
  boot's piece of rows, a durable mark, a read-back, a log read below the
  ring or a call over the line (a Raft fact, 1a's stand-in, was one until
  H4c's step 4). `Node::hello` gives Node's
  own `HELLO` frame for a link, with a nonce made from the life's seed and
  the link's number; `Node::asks` the last step's asks in their legal
  form; `Node::resource` an open resource's number by name and
  `Node::group` a group by number. All are views: they change nothing and
  are not on the tape. `NodeOpts.members` is the cluster, a server's
  number its place there. Since S3b what Raft says goes to its group's
  door, but the leader known (fact code 8, since S3c), which Node keeps:
  the leader its Raft names, or who leads next while this copy leads, Raft's
  word winning over a relayed `moved` or `no-leader`; and each step ends with a seal of each group this copy leads whose last
  batch has its place, its batch proposed, then the frames out, then the
  wake: the main thread is woken when Node holds an item and the main
  thread has taken since the last wake (`main-wake.1`). An open resource is
  two groups of 4,096 slots, split at 2,048, over one `Chunks`; its id is
  `resource_id(project, name)`.
- `line.rs`: the line's calls (SHAPES 10.1) as Node takes them. A call
  that fills a buffer carries it. A take gathers the leadership events,
  each group's notices and each resource held and applied, as items
  (SHAPES 10.3 kinds 3, 7 and 10), and hands whole items; a read gives
  forms 1 and 2 as of the last take (`Group::read_row`, `Group::key_at`);
  a listen switches both groups; an open and a close make and forget a
  resource. A drain does nothing in Node. Call 3, a local reader's `SUB`
  or `END` on local link 0, goes to `flow` (`live.rs`), and one on any
  other link is the caller's fault, since items name no link; a take
  gathers each local reader's batches and ends as items of kinds 1 and
  11, after the notices. Since S5a a hand-in, call 1, holds a server's own
  asks, each local link 0 then one whole `ASK` message, read strictly and
  routed as a client's ask; their answers come up as kind 9 items (the
  local link, the ask number, the whole `ANSWER`), after the notices and
  before the local readers' items. A buffer that does not read so is the
  caller's fault. Since the deriver's R4 form 3 passes over one
  partition, from a place, and form 5 gives a name part's marks as they
  stand. Since S6's kernel half form 3 passes over the whole resource
  too, group 0's places then group 1's, its cursor holding the group
  above bit 32, and form 4 gives the count of rows there as of the last
  take, both groups' (`Group::count`); a take writes a notice's bytes
  before after its bytes (SHAPES 10.6 field 5), and a group's rows to
  read again as one kind 8 item in place of its notices.
- `route.rs`: each `ASK` of a frame, in order: its resource check
  (`wrong-cluster` when it fails), a hint answered at once, a call
  dropped until S7, and a write routed by its slot, and since S5a a bare
  mark by the output slot it carries: to
  the judge when this copy leads its group, forwarded once to the leader
  known when it came from a client or the line and its forwarded copy
  fits the frame's cap, and else refused at once, `moved` or `no-leader`
  (`route-forward.1`). Inside Node a local link, the line's, is named with
  bit 31 set, and an answer to it goes up as a kind 9 item, not on a
  link. Each answer a group gives goes as an `ANSWER`, a
  refusal too (`slot-table.3`), with field 12 when the ask's check passed,
  whose hint names this server only while it leads. The kernel answers
  a field write below bytes `bad-shape` itself (V5-50), and that goes as
  it is; its `LEFT_OUT`, what slice 1 still leaves out, goes as
  `bad-shape` only on a session's first send, and a resend or an ask on a
  deriver's stream gets no answer, the strict reading Node keeps until
  slice 1's end (V5-51). None of Node's own messages past the frame's
  cap is ever sealed; one `flow` message alone still can be, in a frame
  of its own (open, server/DESIGN.md 7.2).
- `relay.rs`: the relays. A forwarded copy carries every field of the
  client's but its ask number, its check and its resource id, the call id
  (field 19) among them, and keeps an entry by its member link and Node's
  ask number there; the leader's answer goes back under
  the client's ask number, a `moved` with its `where` (`route-forward.2`)
  and never forwarded again (`client-sessions.14`), and one that would
  pass the frame's cap as `unknown`; at the deadline, or when the
  leader's link goes down first, the answer is
  `unknown` (`route-forward.3`), and a deadline made before a life's
  first tick counts from that tick.
- `tape.rs`: the tape: its header first, then one event an input, each
  written with `wire::tape`'s writer, a frame whole (`input-recorder.2`)
  but a member frame's batches, by the rows that hold them (kind 1's
  pointer form, since H4c), and a log read's entry (kind 21, since S3f),
  by one journal pointer (`input-recorder.3`, at both sites; a Raft
  fact's batches were its first, until kind 18 went at H4c's step 4);
  after each step the effects folded into a running FNV-1a 64 digest, in
  RECORDER 2.4's order, and the digest put on every `every` steps and once
  more at a clean stop. `Tape::off` records and folds nothing.
- `link.rs`: the links and frames. One link a peer, a member's keyed by
  its id, so a newer link from a member closes its older one `ended`
  (`links.1`); a peer's `HELLO` read strictly, of version 1 and of this
  project, else the link closes `bad-shape` or `wrong-project`
  (`links.2`); a frame read whole, its version 1 and each message's body
  strictly, before any of it goes on, else the link closes `bad-shape`
  (`links.3`), a second `HELLO`, a `SNAP`, a `DELTA` and an `ANSWER` on a
  client link among the faults; an `ASK` in a form with one meaning
  written in its legal form with `wire::again` (`links.5`); a frame's
  asks, and a member's answers, kept in order for the routing and the
  relays; a `SUB` and an `END` read strictly and passed to `flow`; and
  the one frame sealer, which writes Node's version
  (`cluster-version.1`) and seals a frame over the parts `flow` shares.
- `live.rs` (since S3f): Node with `flow`. One `flow::Links` a Node, made
  with `NodeOpts.dials`, a `flow` group for each group of an open
  resource, fed each applied entry in order, Raft's own empty ones too,
  and told `Loaded` once the entries committed at the open are applied
  (`subscribe.4`, Node's half). What `flow` gives back is read in the same
  step: a local reader's batch copied into its item when its effect comes
  (`subscribe.6`, Node's half), a picture walked from the group's rows, a
  reader below the ring given a feed of the log, which the world reads
  from `Node::feeds` and hands in as `NodeIn::Log`, and each fault kept
  for `Node::faults`. At the step's end `flow`'s messages go after Node's
  own in a link's frame, `Sent` gives `flow` the share of the bytes that
  were its, and its `Close` closes a link `backpressure`.
- `sessions.rs` (since the server's S5b; server/DESIGN.md 2.12, S5b's
  picks): `#sessions`' leader half. For each group of the resource opened
  as `#sessions`, a table of each lease row's version and its batch's
  writer time, read from each entry the group applies, so a replay
  rebuilds it; a lease row's key is one text step of 16 lower-case hex
  digits, not 0 and with bit 63 clear. At each tick, a group this copy
  leads, once `election_ms` has passed since its gain
  (`presence-rows.3`), removes each lease whose end, writer time and
  `session_ms`, the writer time a batch sealed now would carry has passed
  (`writer-time.6`), guarded at the version held, in a stream made from
  the life's seed (`presence-rows.2`); its answers go on link
  `u32::MAX`, to it alone. An applied remove of a lease row feeds the
  session to every group of every other open resource (`Input::Lapsed`,
  `client-sessions.5` and `.9`, Node's halves), and a resource opened
  later is fed every session the life has lapsed.
- `hub.rs` (since slice 1b's HT1; [spec/SHELL.md](../../spec/SHELL.md)
  2.15, "As built at HT1: the picks"): the line's hub, pure. `merge` lays
  the threads' gathered items out by kind in pick 16's order, a
  resource's two groups side by side; `take` is Node's take, moved out
  whole, over any such list; `Router` names each message's thread from
  the routing table; `split_hand_in` and `split_read` split call 1 and
  call 6 by group; `tag` is a forward's ask number, thread times 2^40
  plus its count. Under `Threads::One` Node's take runs `hub::take` over
  its own list, the same bytes as before.
- `handoff.rs` (since HT1): Node over a set of groups. Under
  `NodeOpts.threads = Threads::Group { thread }` a Node holds one group
  of each resource it holds, or none (the front, thread 0), and numbers
  its rows 2p + g on the line (`line::up`). What spans two threads goes
  as a hand-off, tape kind 23 (`NodeOut.hands`, `NodeIn::Hand`), in 12
  forms: a leader known, a lapse in two phases (an attempt of a lapsing
  session held until form 7, and let go at a lost lead or dropped at a
  close), a thread's lapses at its open, group 1's half of an open and
  of a fresh point, kind 10 gone, a sub dropped, an open or close, a
  fresh point asked and a gather. Under `Threads::One` no hand-off is
  made, and every byte is as before.
- Own row numbers (since HT2; [spec/SHELL.md](../../spec/SHELL.md) 2.15,
  "As built at HT2: the picks"): Node numbers its rows from
  `Dials.first_chain`, the life's first chain number under `one` and 1
  under `group`, and the journal thread gives the chain numbers; `held`
  says whether the journal held rows at boot. A restore under `group`
  names its group (`Restore.group`), and its pieces hold only that
  group's rows, rising inside their chain range. A frame taken in part
  (kind 25) gets the pointer form at `input-recorder.3`'s site, its own
  messages' batches left out and named by its own row numbers.

`tests/tape.rs` holds the tape's tables: each input Node takes goes on the
tape as `wire`'s golden file of its event says, byte for byte; the header
and a tape of two inputs; the digest worked out apart, with `every` 1 and
3; a tape off changes no effect (wall 2); and the fault table, whose last
event is the input that panicked, a batch with a wrong checksum among them.
`tests/node.rs` holds N-link and N-frame: every link message of `wire`'s
golden files in a frame, on a client link and on a member link, every
frame file, and every `again-` file; and N-route, N-relay, N-refuse,
N-wake and N-flow, on a cluster of three. `tests/sessions.rs` holds
N-sessions. `tests/hub.rs` holds the hub's merge, take, router and
splits; `tests/threads.rs` holds HT1's rows 1, 2, 10 and 12's merge half
on Nodes of `Threads::Group`, each form driven between them by hand, and
the bites of `input-recorder.2` at kind 25 and `client-sessions.5` at
the lapse's two phases; since HT2, row 13's kernel part, kind 25's
pointer form and the bite of `input-recorder.3` at kind 25. With the `switch` feature each of the seventeen markers above
(`input-recorder.3` at both its sites), and the five of `sessions.rs`, is
switched off in a copy of its test binary, which must fail.

## Slice 2's parts, before Node calls them

Pure state, no I/O, time as an input; Node calls them once step HT ends
([spec/HEAL.md](../../spec/HEAL.md) 6).

- `members.rs` (step G4's kernel half; HEAL 2.1): the table of machines,
  a row a peer id, made at a `HELLO`, a members record or a listing and
  never taken away in a life; any frame a sign of life, a machine silent
  past `evict.after` gone, its reached time for a pick, and one link of
  two kept the same way on every kernel thread. `tests/members.rs` runs
  its rows (`tests/machines/`), `tests/members_plants.rs` switches each of its
  five marked ids off in turn (`--features switch`),
  `tests/members_room.rs` holds its hot path to no heap call and, with
  `tally`, a tick at rest to look at no row; `tests/members_speed.rs` is its timed reading, ignored
  in the suite.
- `snap.rs` (step G2's kernel half; HEAL 2.10): a group's snapshot cut at
  its applied index, read a piece a step; the load; the install row's
  apply; the trim floor. `tests/snap.rs` runs its rows (`tests/snaps/`),
  `tests/snap_plants.rs` switches each of its seven marked ids off in turn,
  `tests/snap_room.rs` and `tests/snap_speed.rs` hold its heap calls and
  time it.
- `home.rs` (step G5's home records; HEAL 2.2): the home table a thread
  keeps for a resource (`Home`: the members, the settings, the slot
  table, the version and each group's record, by its four kinds, with
  the first placement's order and pick, and each peer's count of
  preferred groups) and a group's own records (`Own`), each applied one
  system record at a time in log order, with lookups by group number,
  by slot and by peer id. `tests/home.rs` runs its rows
  (`tests/homes/`, a plain model of the page's rules among them),
  `tests/home_plants.rs` switches each of its six marked ids off in
  turn, `tests/home_room.rs` holds its lookups to no heap word and, with
  `tally`, a warm table's room and a small table's, and
  `tests/home_speed.rs` is its timed reading, ignored in the suite.
- `heal.rs` (step G5's later part, G8's and G9's kernel halves; HEAL
  2.4, 2.5 and 2.6): growth and healing, the step a group's leader
  takes, and the hand-back. A `Heal` for each group this copy leads
  reads the group's config, its own records, the home table, the table
  of machines, the code hashes each machine said it can run and when a
  directory last listed it (`Codes`) and the time, and gives at most one
  change (a placement entry, an add as learner, a promotion, a voter
  made a learner again, a removal, a first placement or an update for
  the home group, or a dial), none for the group's log while one is in
  flight; then, with nothing else to do, a transfer of the leadership,
  a lead hint's or a hand-back's (`Heal::asked`, `Heal::lead_hint`), or,
  while its server's main thread is stalled, the watchdog's hand-away
  (`Heal::stalled`, step G12; HEAL 2.8), and
  a lead hint's record for the home group; at rest a tick gives nothing
  at once, and `Heal::at_rest` says so before Node builds the facts.
  `Pull`, one a copy of a group, is the preferred member's ask: it
  settles, asks the front for a place, sends `TRANSFER` once granted,
  gives the place back once won, at its time or once it no longer
  wants, withdraws an ask that waits when the copy goes, and checks each
  `TIMEOUT-NOW`'s bit (`Pull::takes`). `Cap`, on the front thread,
  counts the places held, at most the cap, and grants the busiest
  waiting ask first, by a rank fixed when it takes the ask. `tests/heal.rs` runs its rows
  (`tests/heals/`: a plain model of the page's order among them, and
  apart from it the page's safety properties on drawn runs of inputs,
  `heals/props.rs`; the hand-back's in `heals/backs.rs`, and a member's
  threads and front on drawn runs in `heals/pulls.rs`),
  `tests/heal_plants.rs` switches each of its 35 marked ids off in turn,
  each named row red by a failed check, a panic counted apart,
  `tests/heal_room.rs` holds the step, `Pull` and the cap's lookups to
  no heap word and, with `tally`, a warm heal's room and a warm cap's,
  and `tests/heal_speed.rs` is its timed reading, ignored in the suite.
- `quiet.rs` (step G11's kernel half; HEAL 2.9): each copy's quiet state
  (`Quiet`), fed what its Raft says as plain numbers (`Facts`) and each
  voter's ping time, giving its effects in `Fx` (the `QUIET`s to send,
  an empty heartbeat and made-up answers to step into Raft, slept or
  woke), whether Node ticks the copy (`ticks`), when a quiet copy
  next needs a look (`due`) and, for health, how many inputs read a
  list not one a voter (`bad_lists`). `tests/quiet.rs` runs its rows
  (`tests/quiets/`, a small world of three voters on a plain Raft
  stand-in among them, over drawn seeds), `tests/quiet_plants.rs`
  switches each of its eight marked ids off in turn,
  `tests/quiet_room.rs` holds every input to no heap word and, with
  `tally`, warm copies' room, and `tests/quiet_speed.rs` is its timed
  reading, with what parked threads cost, ignored in the suite.
- `repair.rs` (step G13's kernel half; HEAL 2.12): each copy's bad
  batches, its unsure mark and the repair's steps (`Repair`), fed what
  its Raft says as plain numbers (`Facts`), boot's findings, a read-back's
  bad batch, each `REPAIR` and `REPAIRED` as `wire` reads them, a repair
  row's flush, a leader's append and snapshot, and the time, giving its
  effects in `Fx` (the `REPAIR`s and `REPAIRED`s to send, the marks'
  files to write, the voter a marked leader hands over to); whether the
  copy may vote (`votes`) and stand (`stands`), one field read each,
  when it next needs a look (`due`, never while it may stand), the
  lowest index above the applied one Node may not apply (`first`),
  whether an unsure copy takes a leader's message of a term (`takes`)
  and whether a repair row's flush cleared its mark (`flushed`). `tests/repair.rs` runs its
  rows (`tests/repairs/`, a small group drawn at random on a plain Raft
  stand-in among them, with the page's properties read from the world's
  truth), `tests/repair_plants.rs` switches each of its seven marked ids
  off in turn and lists the page's six changes left out by hand,
  `tests/repair_room.rs` holds every input to no heap word but the one
  that takes a new mark and, with `tally`, warm copies' room, and
  `tests/repair_speed.rs` is its timed reading, ignored in the suite.
- `watch.rs` (step G12's kernel half; HEAL 2.8): the watchdog. `Watch`,
  one a process on the front thread, judges the main thread from each
  line call's record, each wait and each tick, and gives a verdict
  only when it changes: stalled once a wait has gone W with no take,
  healthy again at the next take. `Told`, one a kernel thread, is the
  verdict as the front last told it, and each record is one field read
  of it: hand the groups away (`hands_away`, which Node gives each
  `Heal`) and keep them awake until then (`keeps_awake`, which Node
  gives as quiet's busy fact), stand for none (`stands`), say so in
  each `APPENDED` (`unhealthy`) and answer a call `busy` (`busy`).
  `Watch` also counts the verdict's changes (`flips`), for health.
  `tests/watch.rs` runs its rows (`tests/watches/`, a small world of
  three servers on a plain Raft stand-in among them, over drawn seeds,
  and the model's gap scripted), `tests/watch_plants.rs` switches each
  of its four marked ids off in turn, `tests/watch_room.rs` holds its
  code and the hand-away to no heap word and, with `tally`, warm heals'
  room, and `tests/watch_speed.rs` is its timed reading, ignored in the
  suite.
- `found.rs` (step G5's founding parts; HEAL 2.3 and 2.5): founding's
  kernel half, with the time and 16 random bytes as inputs. `Opener`,
  one a name being opened whose id this server does not know yet, made
  from what the dir holds, decides each step (a candidate written, the
  store asked, found or adopt, the id kept, the open; across boxes the
  directories asked with a growing delay and an address checked) and
  asks one thing at a time of `io`'s store thread and Node; what the
  journal holds of the home group (`Held`: nothing, a copy, or its first
  entry) tells it a founding from an earlier life. `one_box` reads the
  settings' hosts, compared whole and without case. `check` is one check
  of the whole founding, run before an opener may write a candidate or
  ask the store. `first_entry` writes the home group's first entry with
  `wire`'s writers (the members, the settings, the slot table, the
  version, a founding record of every group, the home placement and the
  home share's seed rows); `makes` names the groups this machine makes
  whose opening the journal does not hold, and `opening` writes each
  one's opening entry; `Seed` indexes the seed's rows by slot. `born`
  says whether a frame for a group the server does not hold makes a copy
  (a leader's append, a heartbeat among them, or a snapshot's first
  chunk, of an incarnation not below the one known), and `votes` whether
  a copy may vote and stand. `tests/found.rs` runs its rows
  (`tests/founds/`, the entries read back by `wire` against the page's
  words, a drawn world of openers with restarts, lost and late answers
  and one store, and scripted runs of the Raft port),
  `tests/found_plants.rs` switches each of its nine marked ids off in
  turn, `tests/found_room.rs` holds the opener and the checks to no heap
  word and, with `tally`, the seed's index to a list a row, and
  `tests/found_speed.rs` is its timed reading, ignored in the suite.
- `stop.rs` (step G10's kernel half; HEAL 2.7): a clean stop, a drain
  and a leave. `Stop`, one a process on the front thread, holds the
  stop's kind, its due time and each kernel thread's last report, and
  says the pings' flags (`flags`: draining or retiring, and drained once
  no thread has an ask out or a call running), whether the threads'
  parts may start (`goes`, once a ping said it), whether the server
  takes a new ask (`takes`; `refusal` gives `moved` or `no-leader`), and
  the exit (`exit`: wait, clean, or due). Each group's part: `free`,
  whether a draining follower may go; `carried`, whether a hand-over can
  still finish a leave's group, and `keeps`, whether a group keeps the
  leaver waiting past `leave.ms`, each also by the voters' row numbers
  (`free_rows`, `carried_rows`, `keeps_rows`), the forms a report calls,
  which look up no peer id; `writes`, whether a leader takes a write;
  and `Going`, a leaver's ask of the group's leader and the yes it
  takes, kept only while its log holds no more than the yes's index. In
  `heal.rs`, a stopping leader hands each group over once its calls end
  (`Heal::stopping`, `Heal::calls`), a leaving only voter promotes a
  learner first, and a kept `LEAVE` ask (`Heal::leave`, with its
  thread's dials) gets a yes (`Heal::yes`); every marker sits here.
  `tests/stop.rs` runs its rows (`tests/stops/`, a drawn world of
  machines and groups through stops, cut links and crashes among them),
  `tests/stop_plants.rs` switches each of its eight marked ids off in
  turn and lists the clean-stop model's fixes left out by hand,
  `tests/stop_room.rs` holds this file, `version.rs` and the stop's
  sites in `heal.rs` to no heap word and, with `tally`, warm heals' room
  through a stop, and `tests/stop_speed.rs` is the timed reading of both
  files, ignored in the suite.
- `version.rs` (step G10's kernel half; HEAL 2.14): settings, versions
  and the fold version. `Build` is what this server's build speaks and
  runs. `Gate`, one a group, is read again at each change of what it
  reads and gives a field a check: a write's refusal (`writes`:
  `read-only` or `retry`), whether the copy stands (`stands`), and the
  fold version in force with whether this build runs it (`fold`,
  `applies`). `raise`, `fold_raise`, `fold_due` and `take` are a
  leader's checks before it appends a raise or a take-up; `joins`,
  `check`, `open` and `alter` the checks at a join, a resource check, an
  open and an alter; `raised` and `taken_up` are the guards `home.rs`
  calls, so no version or take-up is lowered. Each machine's versions
  and fold pairs, from a `HELLO` of its life now, sit in `heal.rs`'s
  `Codes` (`spoke`, `down`). `tests/version.rs` runs its rows
  (`tests/versions/`, a drawn world of three copies on changing builds
  among them) and `tests/version_plants.rs` switches each of its eleven
  marked ids off in turn and lists the format model's fixes left out by
  hand.
- `full.rs` (step G3's kernel half and G13's full follower; HEAL 2.11):
  a full disk. `Space`, one a kernel thread, holds the free space `io`
  last posted, the reserve's size and the snapshot room, and says
  whether space is short: free space below the reserve plus the room,
  never before a post. Each group keeps one flag, set by `Group::short`:
  while it is set, a data write (`data`: every change but a remove; a
  batch or a hand-in taken whole if any of its changes is) is refused
  `disk-full` (71) at once at the door in `judge.rs`, and a hand-in
  taken whole beside its `too-large` in `hand.rs`. A full follower:
  `says`, whether a machine's pings say full, which `heal.rs` reads so it
  does not answer now, and `gone`, whether they have said so for longer
  than `evict.after`, which the table of machines finds at a tick
  (`Machine::full`, `Machine::full_past`, told once as `Change::Full`)
  and `heal.rs` reads as it reads a silent machine's gone mark; every
  marker sits here. `tests/full.rs` runs its rows (`tests/fulls/`, two
  drawn checks among them), `tests/full_plants.rs` switches
  `journal.15` off and lists the mistakes planted by hand,
  `tests/full_room.rs` holds this file to no heap word but a refusal's
  answer and, with `tally`, a short group's room through its refusals,
  and `tests/full_speed.rs` is its timed reading, ignored in the suite.

## Rules the crate keeps

- `#![no_std]`, with `alloc`. It depends on `wire`, `rule` and `flow`
  only, with no build script. Its root is `src/lib.rs`: the manifest names no other path
  for it, nor any other target.
- No `unsafe`.
- No `HashMap` or `HashSet`.
- No floats, not even a float literal such as `1.5`.
- No `usize` or `isize` in any file. A slice position comes from `wire`'s
  number bridge, so the kernel names no machine-sized type.
- No file names the simulator, Raft, a clock, a random source, a
  build-time setting or a file read while building (`include!`,
  `include_bytes!`, `include_str!`). A clock reading comes in as a
  number. This holds `fold-all.3` and the structural part of
  `writer-judging.4`.
- No state outside the group, no lock and no address (CP7 of DESIGN 5.5):
  no `static` (a `'static` lifetime is fine), nothing from `core::sync`, no
  atomic or its orderings, no lock or once-cell type, and no way to a
  pointer's address (`ptr`, `addr`, a raw pointer, `as_ptr`, `into_raw`,
  `UnsafeCell`, a `{:p}` format). A `{:p}` is seen with any width or
  precision (`{:w$p}`, `{:1$p}`) and through a string's escapes
  (`"{:\x70}"`). No `concat!` or `stringify!`, which build a format from
  pieces, and no `*` in a `use`, which brings in names the check never
  reads. A static keeps state from seed to seed in one process, and an
  address differs from run to run and between the two builds. A scan of
  words cannot see a function pointer's address: a function cast to a
  number, or printed with `{:?}`.
- No `#[path = ...]` on a module: like `include!`, it brings in a file the
  check never reads.
- No code picked by the target or the build: a `cfg` reads only a feature
  or `test`. So no `cfg` on `target_pointer_width`, `target_arch`, the
  target's other settings, `unix`, `windows`, `panic` (it differs between
  the two builds) or `debug_assertions`, and no `cfg_select!`. The native
  build is 64-bit and the WASM build 32-bit, and the two must run the same
  code.
- The take copies an ask's change once (CP2 of DESIGN 5.5). In its six
  files, `judge.rs`, `batch.rs`, `tail.rs`, `calls.rs`, `hand.rs` and
  `run_stream.rs`, a word that copies bytes or makes a
  buffer (`to_vec`, `extend_from_slice`, `push`, `Vec`, `wire`'s writers
  and the like) stands only at the sites the check lists, each with how
  many times and why it is no second copy. A copy into a buffer of its
  own, which no counter sees, turns the check red.
- The leader's apply from its tail rows hashes no key and reads no record
  (CP4 of DESIGN 5.5). In the files it runs through (the door, `apply.rs`,
  the tail, the fold, and the tables and buffers it writes, the key index
  among them), a word that hashes a key or reads a record (the key hash,
  `wire`'s FNV-1a, the slot's hash, `wire`'s batch readers, the walk of a
  batch's records, its `Reader`) stands only at the sites the check lists,
  each with how many times and why it is no hash or read on that apply. A
  word counts where it is called, where a function is made under it,
  where a `use` brings it in and where a path names it (`Index::hash`);
  in a file whose `use` brings it in, it counts wherever it stands but
  after a `.`, so `let rd = read;` counts. A hash or a read made with
  `wire`'s or the index's own functions, which the counters inside
  `Index::hash` and the apply's read do not see, turns the check red. The
  check cannot see one made in a file it does not read, or through a name
  it does not list. The slot's hash of a key's partition step is `wire`'s
  `slot_of`, which no counter sees: the judge and the apply from bytes make
  it, and the apply from tail rows takes the slot from its tail row.

These scans make a split between the two builds less likely, not
impossible: a scan of words cannot see a `usize` the compiler infers, such
as `v.len()`. The backstop is a compare of the two builds with the kernel
inside, which can run once the simulator runs the kernel; it is not a gate
yet ([DESIGN.md](DESIGN.md) 7.1, risk 10).

`tests/rules.rs` reads the source and the manifest and fails if a rule is
broken. It also plants a bad line of each kind and checks that the scan
sees it.

## The features

- `switch` turns on the `rule` crate's `switch`: one rule marker can be
  switched off while a test runs. Only the simulator turns it on, once it
  takes the kernel. `kernel::SWITCHED` is true only with it.
- `tally`: the counters the simulator's coverage minima read. Off, they
  compile to nothing. `kernel::TALLIED` is true only with it, so the bench
  against best can check that it times no counter (DESIGN 5.5, CP6).

None is on by default. A build that ships must not have `switch`. A test in
this crate cannot check that: Cargo builds one copy of the kernel for every
crate in one build, with each feature any of them asks for, so a
workspace-wide `cargo test` gets the simulator's `switch` too. So
`node tools/kernel-switch.mjs` reads the kernel's own graph instead and must
end `ok kernel-switch`.

The same unification gives a workspace-wide test run the runner's
`switch-env` too, and then the first marker reached reads `RULE_OFF` from
the shell. So every test here makes its group through `tests/common`'s
`group`, which switches every rule on first, and a stray `RULE_OFF` cannot
turn a test red. `tests/rules.rs` fails a test file that calls `Group::new`
itself. `tests/door.rs` runs a copy of its own binary with `RULE_OFF` set,
and fails if a group so made has a rule off; it needs no shell variable. A
test that reaches a marker with no group must call `common::arm` first. No
wall holds that; the store tests in `tests/store.rs` do it, since making a
place reaches `row-store.1`'s marker. A workspace run never builds the
kernel without the switch, so the gates run `cargo test --release -p
kernel` alone as well (DESIGN 5.4, gate 2).

## Run the tests

    cargo test --release -p kernel
    cargo test --release -p kernel --features switch,tally
    cargo test --release -p kernel --features switch,tally --test alloc
    node tools/kernel-switch.mjs

The second line runs `row-store.1`'s bite test too; alone, it is
`cargo test --release -p kernel --features switch --test store`. It
runs the bites of Node's seventeen markers too, in `tests/node.rs` and
`tests/tape.rs`; alone, `--features switch --test node --test tape`. The
third is CP1 alone, as DESIGN 5.4's gate 12 runs it.

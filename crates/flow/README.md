# flow

The server's half of the live link: it sends each group's committed
batches to the subscriptions that hold them. Its design is the client's
page, [client/DESIGN.md](../../client/DESIGN.md) 2.10; when Node feeds it
is the server's page, [server/DESIGN.md](../../server/DESIGN.md) 2.11.

A **subscription** comes in a `SUB` (SHAPES 7.6). In **state mode**, from a
client over a link, it gets a picture (`SNAP`) when it needs one, then each
later batch as a run of a `DELTA`: of the whole resource, or, on a
partition's link (selector 2), of the batch's records of that partition.
In **log mode**, from a reader in the server's own process over the local
link, it gets each later batch whole, in offset order, and no picture; a
reader below the ring is first fed the log below it by Node. `END` ends
either, from either side.

It has no I/O, no clock and no `unsafe`, and is `no_std`, as the kernel
is: Node owns one `Links` for the whole process and feeds it inside its own
step, so a replay makes every message again. Its bytes come from the
[wire](../wire) crate, and each rule in its code is wrapped in a `rule!`
marker with the rule's id.

## The door

`Links::group` makes a group before its first input, and refuses a slot
count that is not a power of two from 1 to 4,096, the wire's. `Links::step` takes one input and gives
effects in buffers Node owns; `Links::seal` ends Node's step. Both clear
the effects first.

| Input | What flow does |
|---|---|
| `Loaded` | The fold holds every committed entry: the group's slots and each one's applied sequence. Nothing is served before it. |
| `Unloaded` | The fold held nothing and begins to take a save's rows, which flow does not see: every subscription of the group ends `retry`, and nothing is served until `Loaded` comes again. |
| `Sub` | A `SUB`'s checks, then where it joins (below). |
| `End` | Drops the subscription and what waits on it (`subscribe.27`). |
| `Applied` | Opens the batch with the kernel's read mark when Node passes one, or reads it once; notes each slot it touched and that slot's last sequence (`positions.1`), puts it in the group's ring, and gives it to every live subscription of the group (`subscribe.6`): on the local link at once, a remote one from the ring at a seal. Raft's empty entry is skipped, and so is a batch of system records alone, the home group's first entry, which no reader sees (spec/HEAL.md 2.3), and an index at or below the last one applied. |
| `Sent` | The network took this many bytes of flow's frames on the link: their pieces' bytes (`Effects::frame_len`), not Node's own messages beside them. |
| `Down` | Drops the link's subscriptions and its queue. |
| `LogFrom` | After `NeedLog`, at once: the log's first kept index and each slot's last change below it. Ends the reader `expired` where a change past its place was cut; else its feed starts there. |
| `Past` | One entry of the log below the ring for a reader, read strictly: see the log read below. |
| `Paused` | Tape form 13: the link's thread holds a frame of it past its credit. See a paused link below. |
| `Go` | Tape form 14: the thread holds nothing of it again. Its runs go on from the ring, and each subscription that skipped takes a fresh picture (`NeedPicture`) on the same sub. |
| `Over` | The group's rows stand still here from now on: each remote subscription of it ends with the code it gives, and a local one stays. `moved` names the server that serves them ([DISK](../../spec/DISK.md) 2.6); a table that closes or is removed here ends its readers so too ([DROP](../../spec/DROP.md) 2). |
| `SubOver` | A remote link's `SUB` of such a group: it ends with that code too. |
| `Gone` | The group is held here no more: its ring goes, and its local subscriptions, with nothing told. |

| Effect | What Node does |
|---|---|
| `Frame` | From `seal`: flow's messages for a remote link this round. Node puts them after its own in one frame (`Effects::put_frame`), seals it with its protocol version, and sends it with each shared part in its gap. |
| `Batch` | Log mode: copies the batch out at once (`Links::batch`) into a kind 1 item. |
| `Ended` | Log mode: the subscription ended; a kind 11 item. |
| `NeedPicture` | Walks the group's rows into `Links::picture` in the same step, stopping early when `row` gives false, then ends the picture; a picture dropped unended ends all the same. |
| `NeedLog` | A log reader is below the ring: Node keeps a feed for it, shown in `Node::feeds()`. The world, reading that view, gives the `LogFrom` with its next inputs, then the group's committed entries below log index `to` as `Past`, oldest first, paced under `Dials::past_cap` (`Links::dials`), and Node hands each to flow. A second one for the same reader moves the feed's end and owes a `LogFrom` again. |
| `Past` | Log mode: the batch the last `Past` fed goes up whole; copies it into a kind 1 item. |
| `Close` | Closes the link `backpressure`, after the frame before it. |
| `Fault` | Node gave what flow cannot take. It does happen: on a leader, flow's read is the only check of the applied bytes, since the kernel applies the leader's own batch from its rows; and a log read can give bytes flow cannot read. Node keeps each fault in `Node::faults()` and does not panic. Its `Cause`: bytes that did not read, a batch too big for one `DELTA` (`TooBig`), or an index `Applied` skipped. After an `Applied`, every subscription of the group ended `retry` and the group serves no more; after a `LogFrom` or a `Past`, that reader alone ended `retry`. |

**A `SUB`** ends `bad-cursor` when it names another resource, a mode the
link does not take in slice 1 (log mode only on the local link), a cursor of
another epoch, a cursor slot that is not the group's, a partition that is
not the group's (a partition's link or a one-time read), or a partition's
cursor slot that is not the partition's. It ends `retry` while the group is not
loaded (`subscribe.1`, `subscribe.4`) or its fold is behind the cursor in
some slot (`subscribe.2`, `subscribe.5`); the `END` is `subscribe.7`'s.
Then:

- state mode: a one-time read, an empty cursor, or a cursor below the
  ring's floor in some slot needs a picture; else it joins the ring at its
  first batch with a record past the cursor. A partition's link reads its
  own slot alone, its floor and its cursor;
- log mode: an empty cursor joins at the ring's end; a cursor at or above
  the last change the ring dropped in every slot joins as above, since a
  dropped outcome or bare mark is nothing missed; else it needs the log
  below the ring (`NeedLog`).

**The ring** keeps a group's last batches under a byte cap, with each
slot's floor: the highest sequence of the slot it may not hold. A floor
rises when the ring drops a batch, and when the fold took records flow
never saw. The cap counts what the ring keeps: each batch's bytes, 16
bytes for each slot it touched and 256 for its entry, and each part's
records and partition key and 160 for the part, fixed charges for what a
64-bit build lays out, so the ring drops the same batches on every
machine (`Links::ring`). A part a later walk builds counts from then, and
the ring drops to fit at its next batch. Node feeds `Applied` for every
committed index, so the ring has no hole: an index past the next is a
`Fault` of the group.

**The log read below the ring** (`src/log.rs`): `NeedLog`'s `to` is the log
index of the ring's first entry, one past the last applied when the ring
holds none, 0 when none was. `LogFrom` ends the reader `expired` when a
cursor slot (0 for one it leaves out) is below its last change under the
cut, with the cut's places, or when the log starts past `to` and names
none, with the last changes the ring dropped. Each `Past` from `first` on is
read strictly; none goes up before the first with a record past the cursor,
and from it on each batch goes up whole (`subscribe.6`); an empty entry, or
a batch of system records alone, goes nowhere. A replayed index is passed over; one past the next, or a `Past`
before `LogFrom`, ends the reader `retry` (`subscribe.7`); one that does not
read, or a `LogFrom` whose cut flow cannot read, ends it `retry` with a
`Fault`. Once every index below `to` is fed, the reader joins the ring at
its first entry at or past `to`. A ring drop during the
feed raises `to`, with `NeedLog` again; a later `LogFrom` that finds the
log cut past the feed's next index ends a reader that had a batch go up
`expired`, and checks one that had not as at the first. A `LogFrom` or
`Past` for a reader not reading the log is passed over.

**A log reader over a link** (`src/reader.rs`, spec/LOG.md): a `SUB` of
selector 4 on a remote link gets a `SNAP` of no row at now's place at
once; below a row, that `SNAP` holds the row, as `NeedPicture` walks it
for a one-time read, and all that follows waits for its last part. A
start in the past is looked for: a count back or a version walks the
ring back, then the log a top part at a time (`NeedLog` with
`Ask::Top`); a time is a halving search over the log, one entry a probe
(`Ask::From`), which ends `expired` at the log's first kept entry past a
cut where the reader reads, since the cut's times are not known, and
past every batch waits at now for the first stamped after it. A
found start gets a second `SNAP`, at the place before it, and the
reader is fed from it, below a row from the last record before it that
gives the lens's whole value, below the ring from the
log, as its partition's runs or whole batches. It ends `END end` at its end place. Its
own `CREDIT` paces it: past its window it is framed nothing, but a
message alone while nothing is out. It never
skips: a batch the ring drops that it is owed is read again from the log.
The seal frames readers in a pass of their own, only while there are any.

**A partition's link** (`src/part.rs`) gets, of each batch, the records
of its partition: a change or an outcome whose row key's first step is the
partition's, tag and bytes both. They are copied once into a part the
batch keeps, shared by every subscriber of the partition, its checksum
worked out once. The group keeps the partitions its members hold, each
hold numbered as it begins; the walk that reads a batch's slots builds
their parts, reads a record's partition only while one is held, and
notes how many holds had begun. A part a later subscriber needs, of a
batch last walked before its partition's hold began, is built in one
more walk of that batch, which builds the part of every partition held
then, so subscribers that join in one step share a walk and a partition
no member holds gets no part (`Counts::walks`). A batch keeps only the
parts that hold a record (`Links::parts`), and a part's run holds the
part alone, not its batch. A part names the partition's slot alone, at
the batch's last sequence there, so a bare mark there moves the cursor
too; a kind a reader may skip names no slot. A batch with no record of the
partition is no run.

**A `DELTA`** is one a subscriber a round: the runs it has waiting, the
slots they touched, each run's time step from the last one sent on the
subscription (`subscribe.41`) and its count, and each run's records as the
ring holds them or its partition's part, shared by every subscriber with
no copy (`subscribe.32`).
Its length is known byte for byte as each run joins it. A batch that
touched no slot is no run.

**A picture** goes in parts, each holding at most the part cap of bytes
after its count (`subscribe.37`); its last part names the place: each slot
it covers at its applied sequence. A row that does not fit what is left of
its part goes whole into the next one, when it fits a part. A row larger
than a part is cut (SHAPES question 27): its key, its version, its whole
length and its first piece end a part flagged cut, starting in the part
being written when it has room; its next pieces each begin the next part,
flagged piece, alone in a part flagged both while the row goes on past it.
So the pieces come in order with nothing between them, and the last part
never ends inside a row. A one-time read keeps the rows its key names only, a
partition's or one of a room's, and ends `END end` after its picture.

**A picture goes across steps** (client DESIGN 2.10, "A picture across
steps"). Its place and its place in the ring are taken at `NeedPicture`,
and Node gives each row as it stood then, so every batch applied since
goes as a `DELTA` run after the last part. A row is taken only while the
link has room for it (`subscribe.31`): the link's held bytes, the part's
rows so far, the row, two parts' heads and the place within the queue
cap, or nothing is on the link's way. Else `Picture::row` answers
`Took::Wait`, Node pauses the writer and gives the row again at a later
step; the last part waits the same way and goes at a later seal. A batch
the ring drops while a picture waits is kept for it, counted in the
link's queue, and goes after the last part. `Picture::limit` stops a cut
row between its pieces once Node's bound a step is spent, and
`Counts::waited` counts each picture that waited for room.

The bytes kept for waiting pictures (the runs owed, and the copies of
rows Node's hold keeps, which Node reports by `Links::copies` and
`Picture::copies`) count in the link's queue against its cap but are not
on their way: no seal frames them while their picture waits. The link
counts them apart (`Link::kept`), and a picture's room and its wait look
at the bytes on their way, the kept bytes aside, so a picture whose link
holds only them still moves: served while what it owes and its next part
fit the cap, else its link ends `backpressure`. Copies that take a link
past its cap cut it the same way. `Counts::reads` counts the applied
batches flow read itself, given no mark (`batch-checksum.1`).

**No message passes 2 MiB** (`MESSAGE_CAP`), half the frame cap, so a
frame stays under the cap with Node's own messages beside flow's.
`Links::new` lowers a frame budget above it to it, and a part cap above it
less 64 KiB (`HEAD_ROOM`, a head's room) to that. A run is one batch and is
not cut, so an `Applied` batch whose records pass 2 MiB less 64 KiB faults
its group. A picture larger than the queue cap goes across steps (above);
a part larger than it, a part cap above the queue cap, still ends its
subscription `backpressure`.

**The queue** of each remote link counts its subscriptions' waiting
messages and what was framed and not yet taken, under a byte cap
(`subscribe.31`). A remote subscription's runs wait in the ring, from its
place there, and cost the link nothing until a seal frames them; a seal
adds a run to a `DELTA` only while the link stays within its cap, and the
rest of that subscription's runs wait for `Sent` while the others go on. A batch the ring drops while a subscription is still
owed it moves into that subscription's queue and counts. Past the cap,
every waiting item goes, each subscription ends `backpressure`, and the
link closes; so too when a round holds runs back and frames nothing with
nothing in flight, since no `Sent` will come to make room. A link past its
cap takes no new `SUB`. A link's subscriptions take turns in its frames.

**A paused link** ([SURFACE](../../spec/SURFACE.md) 5.19 pick 5), between
forms 13 and 14, is framed nothing (`subscribe.33`): its subscriptions
stay listed for the seal after form 14, and their runs wait in the ring.
A link past its cap still sends its `END`s and closes. When the ring
drops a batch a live subscription of it is owed as a run, the
subscription skips (`subscribe.34`): its runs go, their bytes with them,
it is owed nothing more, and at form 14 it takes a fresh picture on the
same sub. A picture under way is kept, its owed runs counted in the
queue under its cap. `Links` counts its paused links, so while none is
a batch's steps and a seal look no link up for it (`tests/count.rs`).

The dials, each a guess: the ring's cap 4 MiB (it counts what the ring
keeps, as above), the queue's 8 MiB, a picture's
part 1 MiB, the bytes of flow's messages a frame takes, 2 MiB of the
frame's 4 MiB, and the bytes of `Past` Node feeds a reader a step, 1 MiB.
The part cap and the frame budget are lowered to fit the message cap, as
above.

## Tests

`tests/plants.rs` runs the F-flow event table (`tests/common/rows.rs`, the
log read's rows in `tests/common/log.rs` and `tests/common/found.rs`
(the rows the test world found), a paused link's in
`tests/common/pause.rs`, and question 27's in
`tests/common/cut.rs`, which join each picture's cut rows as a client
does, strictly, and run 300 seeded pictures of rows of many sizes, values
of one byte and keys near the cap among them, under part caps from 0 to
300 bytes, each part held to its cap but a part of one thing no cut makes
smaller): each row a few inputs in one
state and what flow must give, six of them byte for byte against `wire`'s
golden files. One row runs 120 seeded rounds of batches, joins, partition
links and the network taking a link's bytes, and checks that each
subscription gets every record of its selection from where it joined, once
and in order, and that no link passes its cap. Another runs 150 seeded
rounds of log readers on a small ring, Node feeding them from a model log
that is cut now and then, and checks that each reader gets every batch it
is owed once and in order, and ends `expired` only when the log no longer
holds one. Then it switches each of the
fourteen markers off in turn and checks that a row it names goes red, and
that every marker has a plant ([rule](../rule/src/plants.rs)). `tests/rules.rs` reads the source for what
the crate must not use. Three unit tests in the source hold a part's run
to its part alone, the ring's charges to what a 64-bit build lays out,
and the count of paused links to the links that are. `tests/count.rs`,
ignored, is what a batch costs, read under callgrind (SURFACE 5.19, "The
lines").

```
cargo test --release -p flow
```

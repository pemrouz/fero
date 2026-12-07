# flow

The server's half of the live link: it sends each group's committed
batches to the subscriptions that hold them. Its design is the client's
page, [client/DESIGN.md](../../client/DESIGN.md) 2.10; when Node feeds it
is the server's page, [server/DESIGN.md](../../server/DESIGN.md) 2.11.

A **subscription** comes in a `SUB` (SHAPES 7.6). In **state mode**, from a
client over a link, it gets a picture (`SNAP`) when it needs one, then each
later batch as a run of a `DELTA`. In **log mode**, from a reader in the
server's own process over the local link, it gets each later batch whole,
in offset order, and no picture. `END` ends either, from either side.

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
| `Sub` | A `SUB`'s checks, then where it joins (below). |
| `End` | Drops the subscription and what waits on it (`subscribe.27`). |
| `Applied` | Opens the batch with the kernel's read mark when Node passes one, or reads it once; notes each slot it touched and that slot's last sequence (`positions.1`), puts it in the group's ring, and gives it to every live subscription of the group (`subscribe.6`): on the local link at once, a remote one from the ring at a seal. Raft's empty entry is skipped, and so is an index at or below the last one applied. |
| `Sent` | The network took this many bytes of flow's frames on the link: their pieces' bytes (`Effects::frame_len`), not Node's own messages beside them. |
| `Down` | Drops the link's subscriptions and its queue. |

| Effect | What Node does |
|---|---|
| `Frame` | From `seal`: flow's messages for a remote link this round. Node puts them after its own in one frame (`Effects::put_frame`), seals it with its protocol version, and sends it with each shared part in its gap. |
| `Batch` | Log mode: copies the batch out at once (`Links::batch`) into a kind 1 item. |
| `Ended` | Log mode: the subscription ended; a kind 11 item. |
| `NeedPicture` | Walks the group's rows into `Links::picture` in the same step, stopping early when `row` gives false, then ends the picture; a picture dropped unended ends all the same. |
| `Close` | Closes the link `backpressure`, after the frame before it. |
| `Fault` | A committed batch did not read. It never happens: the kernel read the same bytes. |

**A `SUB`** ends `bad-cursor` when it names another resource, a mode the
link does not take in slice 1 (log mode only on the local link), a cursor of
another epoch, a cursor slot that is not the group's, or a one-time read of
a partition that is not the group's. It ends `retry` while the group is not
loaded (`subscribe.1`, `subscribe.4`) or its fold is behind the cursor in
some slot (`subscribe.2`, `subscribe.5`); the `END` is `subscribe.7`'s.
Then:

- state mode: a one-time read, an empty cursor, or a cursor below the
  ring's floor in some slot needs a picture; else it joins the ring at its
  first batch with a record past the cursor;
- log mode: an empty cursor joins at the ring's end; a cursor at or above
  the floor in every slot joins as above; else it ends `expired`, with the
  ring's floors as the earliest place.

**The ring** keeps a group's last batches under a byte cap, with each
slot's floor: the highest sequence of the slot it may not hold. A floor
rises when the ring drops a batch, and when the fold took records flow
never saw.

**A `DELTA`** is one a subscriber a round: the runs it has waiting, the
slots they touched, each run's time step from the last one sent on the
subscription (`subscribe.41`) and its count, and each run's records as the
ring holds them, shared by every subscriber with no copy (`subscribe.32`).
Its length is known byte for byte as each run joins it. A batch that
touched no slot is no run.

**A picture** is cut into parts once its rows pass the part cap
(`subscribe.37`); its last part names the place: each slot it covers at its
applied sequence. A one-time read keeps its partition's rows only and ends
`END end` after its picture.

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

The dials, each a guess: the ring's cap 4 MiB, the queue's 8 MiB, a
picture's part 1 MiB, and the bytes of flow's messages a frame takes, 2 MiB
of the frame's 4 MiB.

## Tests

`tests/flow.rs` runs the F-flow event table (`tests/common/rows.rs`): each
row a few inputs in one state and what flow must give, six of them byte for
byte against `wire`'s golden files. One row runs 120 seeded rounds of
batches, joins and the network taking a link's bytes, and checks that each
subscription gets every record from where it joined, once and in order,
and that no link passes its cap. `tests/plants.rs` switches each of the
twelve markers off in turn and checks that a row it names goes red, and
that every marker has a plant. `tests/rules.rs` reads the source for what
the crate must not use.

```
cargo test --release -p flow
```

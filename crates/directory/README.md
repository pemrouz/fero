# directory

The soft directory's table: who holds which resource. Its design is
[spec/HEAL.md](../../spec/HEAL.md) 2.13; its bytes are SHAPES 7.3's
(`ANNOUNCE`, `WITHDRAW`, `LOOKUP`, `LISTING`), written and read by the
[wire](../wire) crate (`wire::link_heal`).

An **entry** is made by an announcement on a link and lives only while
that link lives. A resource entry is one address of one resource name in
one project; a machine entry is one machine of a project, with its room,
its copies and the code it can run. A lookup is answered on the asking
link with a `LISTING` of the link's project. The table decides nothing: a
client checks every address it is given against the resource itself.

It has no I/O, no clock and no `unsafe`, and is `no_std`, as the kernel
is. Time comes in as a beat (`Input::Tick`). Its indexes hash with a seed
the caller gives, and nothing it gives depends on the seed, so a replay
gives the same effects. Each rule in its code is wrapped in a `rule!`
marker with the rule's id.

This is step G7's first half (HEAL 6). The host that runs it (`io`'s
directory thread and its port), the `HELLO` of role 3 that names a link's
project, a server's announcements, the client's finding and the world's
part are later steps.

## The door

`Directory::new(seed)` makes an empty table. `Directory::step` takes one
input and gives effects in buffers the caller owns (`Effects`), which it
clears first and whose room it keeps.

| Input | What the directory does |
|---|---|
| `Up { link, project }` | A link is up, its `HELLO` naming `project`; every message on it is that project's. An `Up` for a link number already up ends the old link first, as a `Down` does. |
| `Down { link }` | Drops the link and every entry it made (`soft-directory.4`). |
| `Message { link, verb, flags, body }` | One message, read by `wire`: `ANNOUNCE`, `WITHDRAW` and `LOOKUP` by `wire::link_heal::read`, `PING` by `wire::link::ping`. Any message is a sign of life. A message that does not decode, or a verb a directory link does not carry (SHAPES 7.3), ends the link. A message on a link that is not up, or was ended, is passed over. |
| `Tick` | One of the host's beats: each link heard nothing for 20 beats is ended (`soft-directory.4`). |

| Effect | What the host does |
|---|---|
| `Send { link, bytes }` | Sends the message, a `LISTING`, whole on the link. |
| `End { link, why }` | Closes the link: silent, bad bytes, or a verb it does not carry. The table has already dropped the link and its entries. |

`counts()` and `entries()` are the listing for health; `room()` sums what
the table's lists and texts hold. `Takeover` is a server's, not the
table's: the waits before it tries to take the host's place, drawn from a
seed, so `io` and the world draw them by the same code.

**An announcement** of a resource names its project by its link, its name,
its id and its address. The same name and address again updates the id and
takes the entry for this link (`soft-directory.11`); a new address is a new
entry. A machine is one a link: the same peer again updates it in place,
and another peer on the same link replaces the first (SHAPES 7.3).
**A withdrawal** takes out only the entries this link announced.
**A listing** gives every address of the name, whatever its id, in the
order first announced (HEAL 7.2 item 8, the crate's half); a name with
none, or not known, is listed with none.

## The rules

| Id | Where | What it holds |
|---|---|---|
| `soft-directory.4` | `Table::close`, `Table::tick`, `Table::full` | A link's end drops every entry it made, and a link silent for 20 beats is ended. A wheel of 32 lists keeps each link under the beat it was last heard, so a beat looks only at the links heard 20 beats before. A link holds at most 4,096 entries (`MAX_ENTRIES`, V5-83): an announcement that would add one more, a new entry or one taken over from another link, is passed over and counted (`Counts::passed`), and the link stays. |
| `soft-directory.6` | `Takeover::failed` | Each time a server's link to the host ends or its dial there fails, it tries to bind the address after a wait drawn from 50 to 249 ms, the range doubling for each further failure before a link is up, at most 5 s (HEAL 2.13, "The take-over"). |
| `soft-directory.11` | `Table::claim`, `Table::withdraw` | A later announcement takes the entry over, and only its announcer may withdraw it, so an old link's end or withdrawal leaves the new entry. |
| `soft-directory.12` | `Table::own_new` | An entry is tied to its announcer's link in the step that makes it, so a server that leaves cleanly, even in the same beat, leaves no address behind. With entries kept by link, the tie is the "seen" mark (the design's E-51). |

## Tests

`cargo test --release -p directory` runs:

- `tests/plants.rs`, the crate's table (`tests/common/rows.rs`, 37 rows,
  written before the code): every input and record, the golden files of
  `wire` byte for byte, each of the 10 bad link files, the rules'
  cases, a link's cap, the take-over's waits, and that any seed gives the
  same effects; then each rule switched
  off in turn, with the rows it must turn red, and a check that every
  marker has a plant ([rule](../rule/src/plants.rs));
- `tests/model.rs`, 700,000 seeded steps held to a plain model of lists
  and maps, in three shapes: small, wide (300 links, 3,000 names) and deep
  (a listing past 64 addresses and 64 machines);
- `tests/room.rs`, that a lookup takes no room and a table of steady size
  stops taking room once warm;
- `tests/rules.rs`, the wall: no `std`, no hashed container, no float, no
  machine-sized integer, no `static`, no clock, and only `wire` and `rule`;
- the index's own checks (`src/index.rs`).

## Speed

A lookup and an announcement are the hot paths. Every input does work
bounded by what it touches, never by the table's size: one or two probes
of a seeded index (open addressing, kept under half full, removes by a
backward shift), and a walk of the one name's addresses or the one link's
entries. A slot freed is used again with the room its texts had. A lookup
gathers its listing on the stack (in a list of 8, or of 64) and `wire`
writes it into the caller's buffer.

`tests/speed.rs` is the timed reading, ignored in the suite
(`cargo test --release -p directory --test speed -- --ignored --nocapture`):
200 links in 50 projects of 4, each name at 4 addresses. Each case is run
until the table takes no more room, then timed, and after each timed run
`wire` alone reads the same messages: the box is shared and its speed
swings, so compare the time of an input over the time of a read, not the
nanoseconds. Its numbers on the cloud box at `2b1af967`, the median of 30
runs of the whole test, each the median of 5 *(measured, provisional)*:

| Case | 1,000 entries | over a read | 100,000 entries | over a read |
|---|---|---|---|---|
| fill, from empty | 194 ns | 4.44 | 228 ns | 4.42 |
| announce again | 96 ns | 2.23 | 141 ns | 2.79 |
| take over | 102 ns | 2.22 | 135 ns | 2.50 |
| withdraw, announce | 91 ns | 2.59 | 140 ns | 3.66 |
| lookup, 4 found | 105 ns | 3.74 | 176 ns | 5.05 |
| lookup, none | 70 ns | 2.87 | 87 ns | 3.05 |
| lookup machines, 4 | 107 ns | 6.49 | 99 ns | 6.62 |
| ping | 12 ns | 1.23 | 10 ns | 1.17 |
| beat, 200 links (read: one ping) | 337 ns | 34.6 | 345 ns | 35.7 |
| leave, return (each input) | 101 ns | 2.26 | 196 ns | 3.83 |

Tried and not kept, each measured against the table without it, run in
turn: a machine's fields in a list of their own (fill 6 to 11 % faster at
100,000 entries, a lookup of machines 7 % slower), and a stored hash of an
address compared before its text (fill 7 to 16 % slower).

Heap calls, counted by a counting allocator outside the workspace (which
forbids the `unsafe` one needs; the kernel's DESIGN 7.3 item 12) over the
same cases: 0 an input in every case once warm, at both sizes; the fill
makes 1.25 an entry, and the table holds about 200 bytes an entry at
100,000. Warm means each slot has held the largest texts it will hold: in
`leave, return` a slot freed by a resource and used again by a machine
takes room for the machine's hashes once, so its first few rounds grow.

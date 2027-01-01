# Rows in groups

A resource can hold its rows in groups: a key is then a group, such as a chat room, and a row in it. This page says what a user writes, how each part of fero knows of it, what is fixed before the code, and the checks. [SURFACE.md](SURFACE.md) 5.9 holds the room writes, [METHODS.md](METHODS.md) and [STEPS.md](STEPS.md) the methods.

**State.** The choice of `rows: 'grouped'`, and of two levels and no more, is V5-88. It is all built: the word is in the answer and in the log, the kernel and the server refuse another, the kernel finds a room's rows by the room, a client reads and writes them, a server's handle and its methods read them, and TypeScript knows them ([TYPES.md](TYPES.md)). `fero.world` and the command line take them too, the big world draws them (`grouped`), and [example 17](../examples/17-rooms/README.md) shows them. Section 6 says what is left for later.

## 1. What a user writes

```ts
type Msg = { by: string; text: string; at: number }

// server.ts
const chat = await fero.of<Msg>()('chat', { server: true, rows: 'grouped' })

// client.ts, or a page
const chat = await fero<Msg>('chat', { rows: 'grouped' })
await chat.data.general.m1.set({ by: 'ana', text: 'hi', at: Date.now() })
const one = await chat.data.general.m1.get()          // Msg | undefined
const room = await chat.data.general.get()            // every row of the room, or undefined

chat.data.general.connect((rows, c) => {              // one room, live
  for (const e of c.diff) console.log(e.type, e.partition, e.key)   // add general m1
})
await chat.data.general.remove()                      // empties the room, all or none
```

The first key is the partition: one leader orders all its writes, `batch` can change several of its rows at once, and a method called on it acts alone there. SURFACE calls it a room. **When to use it:** things that are read, ordered or emptied together, such as a room's messages, a cart's lines or a board's cards. A row that stands by itself stays as it is, with no option.

- `m1` is a row: it has a version, a `ttl`, a `touch` and a `while: 'session'` of its own, and a field below it is `chat.data.general.m1.text`.
- `room.set(rows)` replaces a room and `room.remove()` empties it. No other write takes a whole room (SURFACE 5.9).
- `chat.data.connect(...)` is every room, live: `rows.general.m1`.
- A method says where it is called: `at: 'row'` on `chat.data.general.m1`, `at: 'partition'` on `chat.data.general`.

## 2. Fixed before the code

1. **The word is the resource's own, for good** (`resource-shape.1`, a new rule). `rows` is `true` (the default), `false` (a stream) or `'grouped'`. The first open writes it in the resource's log, in the settings record HEAL 2.14 draws. A server's open that says another is refused `config`, naming both, and the resource is closed on that server. Until now two servers could open one name in two ways, and each made its own table of one log.
2. **A client learns it from the resource check's answer**, which it waits for before anything it asks goes out. The answer gains one byte after its groups (SHAPES 7.5 field 12): 0 rows, 1 a stream, 2 rows in groups. Any other does not decode.
3. **A client may say it too, and then it is checked.** An open that says another word than the answer is refused `config`. An app that says it can write before any server has answered, and TypeScript takes its types from it.
4. **A client that says nothing and is not answered within `connect.wait`** goes on, as today (`open.4`). It takes the resource for one with plain rows. When the answer says otherwise, all it had asked of a key is refused `config`, not sent, its hint the form above, and each such link ends so. A link on the whole and a `hold` name no key, so they go on. What it asks after that is right. Refused, and not waiting: a write waiting for its shape would need its value copied, its checks made late and its refusals given twice, all for an app that starts with no server and leaves out one word.
5. **A leader refuses a key of the wrong length** `bad-path`, a write's and a call's: one step in groups, two in a plain resource. fero's own client never sends one. A foreign one could, and a server's own rows would then break on it (`data-backing.5`).
6. **What a room's reads give.** A link on a room gives a live view of its rows, as the whole resource's link gives (READS pick 13): a function that looks at one row pays for one. After the link's end it throws `ended` (`link-ends.7`). `get()` gives the room's rows as one frozen object, or `undefined` when it has none. The whole's view gives a room for each first key, itself a view.
7. **`c.diff` in groups**: an entry a row, `partition` the room and `key` the row's own key. `c.recs()` keeps the full key, `['general', 'm1']`. A room's `c.version` is the version of its last change there.
8. **A room's rows are found without walking the group.** The kernel keeps, for each room, the places of its rows in the order given. A room's picture, `get()`, a server's own read of one room and a room write's list of what to remove then cost the room's size. A row's place is never given back alone (`row-store.7` is slice 3), so the list only grows. It costs 4 bytes a row and one lookup when a row's key is first seen, nothing on a later write, and nothing at all in a plain resource.
9. **`get()` on one row of a room is a read of its room.** The one-time read names the partition, as all links do (V5-12 pick 2). A room of 10,000 rows is then 10,000 rows on the wire for one. The client keeps the row and lets the rest go. A selector for one row is a new byte shape, so it is the owner's and is not in this step (section 6).
10. **A stream's client** (`stream-rows.2`) refuses `get`, `connect`, `set(fn)` and `hold: 'all'` with `no-rows` once it has the answer. Its writes and `changes()` go on, those made before the answer too.

## 3. What each part does

| Part | What changes |
|---|---|
| `wire` | the answer's byte |
| `flow` | nothing: a link was always a partition's |
| the kernel | the shape from the log; its refusals; each room's places; the picture, call 6's form 3 and the room write by them |
| the client | the shape on the resource, not a list of names; its store on `data`'s source of two levels; the views; `no-rows` for a stream |
| the server | the option; its rows through `data`'s backing of two levels (`data-store.6`); the refusal of another word |
| types | `rows: 'grouped'` on either open; the lens of a room and of a row |
| `fero.world` | `rows` of a resource in groups, a room at a time |
| the command line | `fero get chat general m1`, `fero ls chat` |

There before this page: the room writes, a step on a room, the log reader's cut to one row, a commit cut to one row (`commit-object.3`), and the key's two lists in every record.

## 4. The checks

Written before the code. Each plant must turn the named check red.

- **G1, the byte** (`crates/wire`, `client/test/codec.test.ts`): the answer at each of the three words, golden bytes, a fourth refused, the byte missing refused.
- **G2, the log's word** (`crates/kernel/tests/nodes/`): a second server's open with another word, at a copy that founded, one that joined and one that restarted; each write and call of the wrong length at a leader. Plant: the open's own word taken.
- **G3, each room's places** (`crates/kernel/tests/`): 300 seeds of writes, removes, room writes, a snapshot cut and installed, on a plain model. After each step every room's picture and pass equals the model's, and the places walked equal the places the room was given. Plants: a place left out at an install; the list of another room.
- **G4, the client's rows** (`client/test/grouped.test.ts`): `get`, `connect`, the loop, `changes`, `set(fn)`, `ttl`, `while`, a batch, on a row, a field, a room and the whole, against a plain object of objects, seeded. The window with no server: each kind of ask made before the answer, with the word and without. Plants: the diff's `partition` and `key` swapped; a row link handed another row's commit (`commit-object.3`).
- **G5, a server's rows** (`server/test/`): the handle's `data` in groups against the kernel's rows; a method at a row and at a room; the other word refused.
- **G6, the big world** (`world/`): a configuration `grouped`: rooms written by row, by field and whole, by batches and by methods, links on a row, a room and the whole, with kills and moves of leaders, both thread settings, 1 to 1,000. The plain model holds each room. `judge` gains `room`. No kept line of another configuration moves by the client's half.
- **G7, one app** (`examples/17-rooms`): rooms, a method on a room and on a row, a link on one; its check run as the others.

**`grouped`'s frame**, written before its code (`world/rooms.ts`, `world/judge.ts`).

- *Its world* is `judge`'s (SURFACE 5.1), with `orders` for what the apps do on `base` and two resources in groups beside it. Each server life opens both with `rows: 'grouped'`. Client 0 says the word at its opens; client 1 says nothing and learns it.
- *`rooms`* gets `judge`'s writes: four rooms, two in each group, three rows in each. A batch's items each draw their row. One write in six takes the room whole: three rows or fewer set, or in one of three the room emptied. The plain model holds a room, so each write is judged on all its rows, and `log-end` and `ttl` read a room's log as `judge`'s read a row's. A room write sets the rows given, in the order given, then removes each row held and not given, in any order.
- *`halls`* takes methods only, four halls, each call with a number of its own, `v`. `fill` reads the hall and sets it whole, `empty` reads and empties it, `swap` reads it, sets one row, reads that row back and removes another, and `turn`, on a row, reads the row and sets it. Each row written holds `v` and the numbers of the rows read.
- *`alone`*, at the seed's end, reads each hall's log: each call is there at most once, and its records together are what its method makes of the hall right before them, where the numbers it read are the numbers held. A call told done is there, and was told the numbers it read; one told refused is not.
- *`room-live`*: each client opens and ends links on a row, a room and the whole of either resource, and each server life holds one on the whole of `rooms`. Each call's diff must fit the rows the link had, and make the rows it gives. At the seed's end each room a link showed is that room in the log after some whole write, at the version told and never an older one than before, and a link still open shows the log's end.
- *`room-read`*: a `get()` of a room or of a row gives what the log had after some whole write, at or past the last version the client was told `done` there.
- *Must be met* in seeds 1 to 200: what `judge` must, each kind of room write on a room with rows and on one with none, a batch over several rows, each method, each kind of link, and each kind of read with rows and with none.
- *Plants*, each red within 20 seeds: a room write that leaves the rows not given; the places of a room's rows with one left out; a row's link handed another row's commit; a step that reads the room after its own writes; a picture of a room cut in two commits.
- *As run.* Seeds 1 to 1,000 green under each thread setting, all of the above met by seed 200. They found one fault in fero: a batch whose last write is of a row with an older version was seen at that version, so a read after it could miss the batch (SURFACE 5.8 pick 2). Four more reds were the checks', which did not know what an app, a lapse or a whole's picture does to a room's link and calls. The plants are red within three seeds: the first is `room-write.1` switched off, the third `commit-object.3`.

**The costs, each before and after.** A write to a plain resource: instructions counted at 64 writers, no more than now. A new row in a room: one lookup, timed at 100,000 rooms of 10 rows. A room's `get()` at 100 rows in a group of 100,000: within twice a plain `get()` of a 100-row value. `data`'s fold at two levels: its own bars (D3).

*As read*, on the build box:
- A plain write is 4,912 instructions at 64 writers, and was 4,918.
- A new row of a room takes a follower 0.70 µs where the same row with a key of one step takes 0.52, and 6 bytes of tables more (`crates/kernel/tests/rooms_speed.rs`).
- A room's `get()` is 0.21 ms at the middle of 2,000, and the row that holds the same 100 is 0.18: 1.2 times (`perf/rooms/bench.ts`, a real server). One row of that room is 0.19.

## 5. The order

1. This page and the rule. 2. The byte, the log's word and its refusals. 3. Each room's places. 4. The client. 5. The server, and the types. 6. The test world, the command line, the big world. 7. The example, and one line each to the pages that say "not built".

## 6. Left for later

- **One row of a room on the wire** (pick 9), and any selection below a partition: V5-12 put the work pushed below a partition off, and this keeps to it. A reading of what a room's `get()` of one row costs goes to the owner with this step's numbers.
- **A room past one server's memory** is slice 3's.

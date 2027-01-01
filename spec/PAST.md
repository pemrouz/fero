# Reading the past

`lens.past(pos)` gives a row, or a room, as it was: a value read once from the log. This page is step A13 of [SURFACE.md](SURFACE.md) (2.12): what a user writes, what is fixed before the code, and the checks. A deriver's rows are A13's second half, on [the deriver's page](../server/derive/DESIGN.md) (2.10). Words are as SURFACE's "Before you read" has them.

**State.** It is all built. It builds on the log over a link ([LOG.md](LOG.md)), whose reader it is a user of.

## 1. What a user writes

```ts
const tea = shop.data.tea
const ack = await tea.set({ left: 3 })

const was = await tea.past(ack.version)          // tea right after that write's commit
was.value                                        // { left: 3 }
was.step(-1)?.value                              // and right before it
await tea.left.past(-3)                          // a field, before its last three changes

const day = await tea.past(new Date('2026-12-31T00:00:00Z'), { to: 'latest' })
for (const [row, c] of day) console.log(c.time, row?.left, c.diff)   // each commit since, and the row after it
```

**When to use it:** what was here before this write, who changed it and when, an undo, a report as of midnight. To follow a row as it changes, `connect()`; to handle each record of a whole resource, `changes()`.

- It is there on a row, on a room and a row of one ([GROUPED.md](GROUPED.md)), and on a field below either.
- It is a value. It keeps no link and never changes, so there is nothing to end.

## 2. Fixed before the code

*What it gives.*

1. **The positions are `changes()`'s** (`positions.6`): a version, a cursor, a count back, a `Date`, `'earliest'`, `'latest'`, or a promise of a cursor. A version names a commit, and `past` reads right after it. Writes that one server logs together, as it does under load, are one commit here as for a link, so a past of a write may hold a later one to the same row; `c.recs()` has each. The others name a place between two commits, and `past` reads there. So `past(v)` holds `v`'s write, and `past(-3)` is before the last three.
2. **`to` is the window's end**, as `changes()` takes it. Unset, or before the position, the window ends where the position is.
3. **A past has** `value`, `version`, `cursor`, `step(n)` and a walk. `value` is what `get()` would have given then. `version` is the commit that made it, none for a place before the first. `cursor` is the place right after it, for `changes({ from })`.
4. **A walk** (`for (const [value, c] of p)`) gives exactly the commits `changes({ from: pos, to })` gives records of, each with the value after it and its commit object, as a link is handed one: `diff` with `prev`, `version`, `cursor`, `time`, `recs()` and `text()`. From a version it begins with that version's commit. A stepped value's begins with the commit it is at.
5. **`step(n)`** gives the value n commits on, or back for a negative n: a new past that shares the window, so it asks nobody. It is `undefined` past the window's edge. The far edge is `to`. The near edge is the log's start for a room, and else the commit that set or removed the row whole, the last one before the position, so a step back from a version's commit is always there where the lens had a value. That commit counts as having made what it left, a field too, and its `c.first` is true, since what it changed is not known. A step counts the commits `changes()` gives the lens records of.
6. **A room's value is a view fixed at its place**: it reads as a link's view does, and never ends. It is `undefined` where the room had no row, as `get()` gives it. A row's is the frozen row.
7. **`signal` and `timeout`** end the wait `aborted`, as `get()`'s do. There is no time limit unless one is given.
8. **Refused:** on the whole resource, `bad-arg`, with `changes({ from: new Date(…) })` as the way; on a resource with no rows, `no-rows`; a position that is none, `bad-position`; past what the log keeps, `expired` with the earliest place, as `changes()` is. In a method, `bad-arg`, as `connect()` and `changes()` are there; a server's own handle has no lens yet.

*How it is read.*

9. **One `SUB` a past** (`past-reader.1`): selector 4 in mode 2, the lens, the start and the end as `changes()` sends them, and flag bit 3 (`past`), which stands beside selector 4 alone and on a lens of one partition or below. It says three things. The feed begins early enough that the lens's value before the start is known. An end of none, or before the start, is the start, a version's right after its commit. A time past every batch is now, for the start and the end, so a past never waits for a write. A server that does not know the bit refuses the frame, as any it does not know.
10. **The whole value.** LOG pick 6 walks back from a field's start to the last record that gives the field whole. With the flag the walk goes back to the last record before the start that sets or removes the whole row, for a field too, since each commit's `diff` gives the row. Nothing ever gives a room whole, so its feed begins where the log does. A log that was cut there ends `expired`. Its first `SNAP` holds no row, since the feed gives all there is.
11. **The client folds the window once** (`past-reader.2`), with `data`'s own fold, in a store of its own that goes when the promise resolves. It keeps each commit object, and for a room each row's states in order, so a read of a row at a step is one search. A lost link begins the read again, its start fixed at the first answer. One that depends on now is asked of another server while the answer's now is older than what this client has seen.
12. **Until saves are read** (section 5) a past costs the log between the start and now, and back to the whole value. A row that is set whole is near. A room reads its group's log from the beginning.

## 3. The checks

Written before the code; each plant must turn the named check red.

- **P1, the bytes** (`crates/wire/tests`, `client/test/codec-flow.test.ts`): the flag's golden bytes, read and put by both halves; the flag beside another selector, and on the root, refused.
- **P2, the feed** (`crates/flow/tests/common/past.rs`): on 400 seeds of a model log, a past of a row, a row of a room, a room and a field from each start, in the ring and below it, with cuts: what is fed folds to the model's value at the start, and every record after it follows to the end. Plants: the walk stopped at a field write; the last record at the start taken for one before it; a cut log read on.
- **P3, the value** (`client/test/past.test.ts`): each position and end; each refusal; `step` both ways and past both edges; a walk beside `changes()`'s records from the same place (`past-reader.5`); a room's view kept while later steps are read; the state rule on a field; a link lost mid-window; `signal` and `timeout`. Against a plain model, seeded. Plants: a step that moves the value it was taken from (`past-reader.3`, `.4`); a room's view that reads the newest row.
- **P4, a real server** (`server/test`): a past of a row and a room over a link, on one server started again over its folder.
- **P5, the big world** (`world/`): a configuration `past`, so no kept line moves: `grouped`'s world, whose clients ask pasts of a row, a room, a row of a room and a field, from each position, to each end, while leaders are killed and moved. Monitor `past-exact`: the walk is the log's commits from the start to the end on the lens, and each value is the plain fold's there; a step back before the start too. Seeds 1 to 1,000 under each thread setting.
- **P6, one app** (`examples/18-past`): an undo and a day's changes, its check run as the others.

**`past`'s frame**, written before its code (`world/past.ts`).

- *Its world* is all of `grouped`'s ([GROUPED.md](GROUPED.md) 4), with `flow`'s ring at 1 KiB, so a past is read below it as often as in it. The pasts draw from a stream of their own.
- *What is drawn.* At each tick before the heal a client asks a past with a chance of 60 in 1,000, at most 3 not answered: of a row of `orders`, or of a room, a row or a field of `rooms` or `halls`. Three times in ten it asks one of a room of `rooms` as soon as it is told of a write there, when the server it asks may not hold it yet. It is asked from now, the log's start, one to six commits back, a time of the last few seconds, a version or a cursor; half of them to an end, which is now, a version, a cursor or a time. Versions and cursors are those its earlier pasts of that partition gave, or the last version it was told there, so a past of a row may name another row's commit.
- *`past-exact`*, at the seed's end, works each past out on the log as the page says, batch by batch, from the plain fold. There is a now, no older than the last version the client was told in that partition, or shown there by a link, as it asked, with which all of it fits: the value, its version and its cursor; the walk, each commit's value, version, cursor, time, diff and count of records; each step back to the near edge, and none past it or past the end. A past is never refused, since nothing here cuts a log.
- *Must be met* in seeds 1 to 200: each lens from each position and to each end, a walk of several commits, one of none, a step back over a remove, and a past that went to another server before its answer.
- *Plants*, each red within 20 seeds: `past-reader.2`, `.4` and `.5` switched off; a feed that begins at its start, with no walk back to a whole value; a client that takes a now older than what it has seen.
- *As run.* Seeds 1 to 1,000 green under each thread setting, all of the above met by seed 200 and the rest of `grouped`'s reach by seed 400, the plants red at seeds 1, 1, 1, 1 and 15. They found two faults in the client. The version told for a remove of nothing could not be read from, by `changes()` too: it is now the place before every write of the row (LOG.md pick 10). And a past whose first commit wrote a field and then the row whole put the field on a row it did not hold.

**The costs, set before any run, and as read** by [perf/past/bench.ts](../perf/past/bench.ts) on the cloud box *(provisional)*.
- A past of a row whose last whole write is in the ring: at most twice a plain `get()` of the row that makes the trip, at the middle of 2,000. 1.3 and 1.2 times, 0.12 and 0.11 ms, with 2,000 writes to other rows since. The ring is walked back by slot, so the writes beside cost about a nanosecond each: 9,000 of them took 1 ms before that, and 0.02 after.
- A window of 1,000 commits of a row: at most 6 µs a commit, from the call to the value. 4.0.
- A step: under 1 µs. 0.03.
- A past of a room of 100 rows in a log of 64 MiB: no bar. 148 ms, and 1.1 ms with nothing beside it in the log. Section 5 is what makes it less.

## 4. The order

1. This page. 2. The bytes. 3. `flow`'s feed. 4. The client's value, its types. 5. A real server and the speed. 6. The world. 7. The example, and the pages of record.

## 5. Left for later

- **From the nearest saved rows** (`past-reader.1`'s second half). A server saves each group's rows after every 64 MiB it logs ([DISK.md](DISK.md) 2.7), and the last save stands below most positions asked. Read from it, a room's past costs the save and at most the log since it. It needs a read of one partition out of a saved rows file, and the history window's own save for a log that is cut ([HEAL.md](HEAL.md) 3.5).
- **A deriver's first rows** (`rows: true`), from the same saves: it reads its source's whole log today ([the deriver's page](../server/derive/DESIGN.md) 2.10).
- **On a server's own handle**, with the lens it has not yet (LOG pick 12).
- Views over a past: a walk gives each commit's diff, which feeds one.

# A test world for an app's own tests

`fero.world()` puts a test in a world of its own: one server and any number of clients in the test's own process, with no socket, no disk and a clock that the test moves. The app's code runs in it unchanged. This is step A11 of [SURFACE.md](SURFACE.md) (its 2.10; `world.1` to `world.6`). Built: the world (W1, sections 1 to 5) and its shuffle (W2, section 9). Names bound to a file (6) are not.

It is not [world/](../world/README.md), where fero tests itself: three servers whose disks, links and lives fail by a seed. An app's test wants its own code under test and fero working, so nothing fails here but what the test makes fail.

## 1. What a user writes

```ts
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { fero } from 'fero'
import { openSeats } from './seats.ts'

test('a hold on a seat ends after ten minutes', async () => {
  const w = fero.world()
  await openSeats()                              // the app's own open of its server, as it runs live
  const seats = await fero('seats')              // a client, as any other program has
  await seats.data.a1.hold('ada')

  await w.advance('10m')                         // ttls, leases and timers end in their order
  assert.equal(await seats.data.a1.get(), undefined)
  await w.close()
})
```

| Word | What it is |
|---|---|
| `fero.world({ seed, start, shuffle, rows })` | puts the world on, and gives it. `seed` is a whole number, 1 unless given; `start` is the time it begins at, a `Date` or milliseconds, the start of 2030 in UTC unless given; `shuffle: false` tells every reader all changes in the log's order (9); `rows` are rows it begins with, by name (4) |
| `w.now()`, `w.id()` | what `fero.now()` and `fero.id()` give in it: its time, and ids from its seed |
| `w.advance('10m')` | moves its time on, and is done once all that was due by then has happened |
| `w.close()` | ends it. What waits is told `closed`; the process's own clock is back; another world may be made |
| `w.seed` | its seed, for a test that fails to print |

- **The same seed runs the same.** Two runs give the same ids, versions, times and order. A test that wants many tries a loop of seeds.
- **A client's link may be behind a server's write**, as live (9), and a `get()` beside the link gives what the link holds. A test that wants the newest row asks `get({ fresh: true })`, or calls `advance(0)` first.
- **A process has one world at a time**, made before its first open. A second `fero.world()`, or one in a process that has a live server or client, throws `config` and says which.
- **Each world starts empty**, but for its `rows`, and nothing of it is kept. A resource closed and opened again in one world has its rows.
- **An app opens its resources in a function**, which its server's file calls and each test does. Node.js runs a file once a process, so a second test that imports the server's file again opens nothing; its client's open is then refused `unbound` (4). Example [16](../examples/16-test-world/README.md) shows the form.

## 2. Time

**Time stands still but in `advance`.** An open, a write, a read, a call and what a link shows of them take no time in a world, so `fero.now()` is the same before and after them, and a test never waits for one by moving the clock. That holds for whatever fero can finish without time passing. What needs time waits for `advance`: a row's `ttl`, a `timeout`, a read that waits for a row nobody writes.

**In `advance`, each thing happens at its own time.** The clock goes to the next thing due, that thing happens, and what the app does about it happens too, writes and all, before the clock goes on (`world.6`). Two things due at one time go in one order: fero's own first, then the app's timers as they were set. An hour with nothing in it costs next to nothing: the clock goes from one due time to the next and passes over the rest.

`advance(0)` moves nothing and is done once all that can happen now has. A second `advance` made while one runs goes after it. A length below 0, or one that does not read, throws `config`.

**A row goes at its end**, not a millisecond past it. Live, a clock gives the last whole millisecond, so a server waits for the next before it calls a row ended. A world's clock is the time itself, and Node is told so (`Node::whole_clock`).

**What a world does not wait for** is work outside it. A handler that awaits a real `fetch` or a file goes on when that answers, at whatever world time it is then.

## 3. The clocks in app code

**They follow the test's clock** (V5-117): `Date`, `setTimeout`, `setInterval`, `performance.now`, `Math.random` and `crypto`'s `getRandomValues` and `randomUUID` follow the world for the whole process, from `fero.world()` to `close()`. A test's own code, the app's and a library's all read one clock, and a timer the app sets fires in `advance`.

- `setImmediate` and `queueMicrotask` stay as they are: they read no clock.
- What is taken from a module is not replaced: `node:timers/promises`, `process.hrtime`, `AbortSignal.timeout`. The page says so rather than reach into Node.js.
- fero's own code names none of these (the clock lint), so this changes nothing in it.

## 4. Names

A name is bound in a world once a server of the world opens it, from the moment it asks. A client's open of any other name is refused `unbound` at once (`world.1`): live it would wait for a server, and in a world where time stands still that wait would never end. So a test opens its servers first.

What an open says of the place it runs in is passed over in a world: `project`, `hosts`, `me`, `dir`, `rendezvous`, `listen`, and `copies`, since one server stands for however many the app has. So is every flag, variable and file (SURFACE 5.7): a test runs the same on every machine. A misspelled or unbuilt option is still refused.

**Rows a world begins with** (`world.4`). A test often needs rows that are there before it begins, or a resource whose server is another app's. `rows` gives both, by name:

```ts
import orders from './orders.json' with { type: 'json' }   // fero get orders --json > orders.json

const w = fero.world({ rows: { orders, prices: { tea: { cents: 310 } } } })
```

- **It is one plain object a name**, from each row's key to the row: what `fero get orders --json` prints. So rows saved from an app that runs are a file a test imports, and a file needs no way of its own.
- **With its rows in groups** ([GROUPED.md](GROUPED.md)) it is an object of rooms, `{ chat: { general: { m1: msg } } }`, as the same command prints them. The name's first open then says `rows: 'grouped'`, a client's too where the test opens no server of it, since the object alone does not tell a room from a row.
- **The name is bound from the start.** A client of it finds the rows with no server opened: the world serves them itself, with no methods and no check. It reads, links and writes as anywhere; what it writes stays in the world, never in the file.
- **A server of the app's that opens the name finds them there**, as rows it had before it stopped: its methods and its `check` are on top, and the `check` is not asked about them, as live it is not about old rows. Its close closes the name, and it opens again with its rows as any other. A test opens its servers first here too: one that comes after a client's open joins the world's own serving of the name, so it is refused `config` if it brings methods or a check, as any second open beside a first is.
- **They are written before the first open of the name is answered**, each a write of its own, a partition's in the object's order. So a `changes()` reader from the earliest and a deriver get them, their versions are the first of the log, and no time passes. A row of them has no end: `ttl` is a write's.
- **What is no rows is refused** where it is given: `fero.world()` throws `config` for anything but an object of objects. A row that no write could write (a value fero cannot hold, a key past its cap) refuses the first open of the name, in the write's own words.

## 5. How it is made

A live process has three things of its own: a clock with its timers (client/src/world.ts), a line to its server's Rust (server/line.ts) and sockets to other servers (client/src/live.ts). Each is already behind one seam. The world gives its own three, and everything above them is the code that runs live: the client, the main thread, methods, checks, derivers, `data`.

| Piece | What it holds |
|---|---|
| `crates/solo` | one Node of the kernel with a journal in memory: it takes a line call, a link's frame or a time to run to, carries out what Node asks (rows durable at once, reopens and log readers fed from the journal) and gives back frames and wakes. No `unsafe`, no clock, no thread |
| `crates/wasm`, its feature `solo` | the same behind plain numbers and two buffers, as the simulator's module is; the one crate that holds `unsafe` beside the addon stays so |
| `server/test-world/core.ts` | the module as the two ends a live process has: the addon the line runs over, and what a client dials |
| `server/test-world/clock.ts` | the world's time, what is due in it, and the clocks of 3 |
| `server/test-world/world.ts` | `fero.world`: puts the ends in place, moves the time, takes them away |

**How time jumps.** A live server's shell asks every 10 ms whether a step is due, and a live client ticks as often. Each now also says when it is next due (`every`'s third argument), so a world goes from one due time to the next. A session's lease is a day in a world, where no process dies, so its renewals are few. Together these took an idle hour from 155 ms to 2.

**Why WebAssembly and not the addon.** The addon is Linux's and starts threads, sockets and a disk; a world wants none of them. The module is one file for every machine Node.js runs on, 1.4 MB, or 0.5 MB zipped; the package carries it at `native/world.wasm`. A process keeps one instance and gives it a fresh server for each world, since making an instance is most of a small world's cost.

**Why the kernel and not a model of it.** What a test finds in a world must be what a server does: the refusals, the versions, `ttl`, a check's order, a method that acts alone. A second implementation would drift.

**One copy.** A lone copy commits as soon as its row is written, and a journal in memory is written at once. So a commit takes no time, and none of the group's timing shows.

## 6. The steps

- **W1, the world**: sections 1 to 5. Built.
- **W2, the shuffle** (`world.3`, TEST-12): section 9. Built, but for what it does not part yet.
- **W3, stand-ins** (`world.4`, TEST-04): section 4's rows. Built. The live service and the tape join with tapes (slice 6), since both need the outside.

## 7. The checks, fixed before the first run

In `server/test/test-world.test.ts` unless said. Each is red with the piece it names taken out.

- **T1** An open, a write, a read, a method's call, a `check`'s refusal, a `changes()` reader, a deriver and a client's link each finish with the world's time unmoved.
- **T2** A row with a `ttl` is there 1 ms before its end and gone at it, on the server's `data`, a client's `get()` and a client's link.
- **T3** Three timers of the app's, a `ttl` and a call's `timeout`, set out of order, happen in time order, and each sees the time it was due at. A write made in a timer has been answered before the next one fires (`world.6`).
- **T4** Two worlds of one seed running a scenario of 200 mixed writes and calls give equal ids, versions, answers and journal bytes; a world of another seed gives other ids.
- **T5** A client's open of a name no server opened is `unbound`, makes no frame, and names the way out; one made after the server's ask is taken (`world.1`).
- **T6** `close()` tells what waits `closed` (a reader's loop ends, as at any close), puts back every clock of 3, and lets another world be made with none of the first's rows.
- **T7** A second world, and a world in a process with a live client, throw `config`.
- **T8** A server's file with `hosts`, `me`, `dir`, `project` and `copies: 3` in its open runs unchanged; no file is made and no port is opened.
- **T9** A resource closed and opened again in one world has its rows (the reopen from the journal); a reader from `earliest` gets every change, past what the kernel keeps in memory.
- **T10** In Rust (`crates/solo`): the driver's time jump equals a tick a millisecond: over 100 seeds of writes with ends, both give equal journal bytes.
- **T11** The example of 1 runs as written (`examples/`).
- **T16** A resource closed while a client holds it, and opened again a second later: the client's write made between, and its link, go on within 2 s of world time.
- **T17** A name with rows and no server: a client's `get()` and link give each row; a `changes()` reader from the earliest gives each once, a partition's in the object's order; its write is told to a second client and is not in the next world; a method call on it is refused; the object given is as it was (`world.4`).
- **T18** A server that opens a name with rows, with methods and a `check` that would refuse one of them, finds them all, and a method on one reads it; the next write the `check` refuses is refused. Closed, the name is not served, and opened again it has its rows.
- **T19** `rows` that is no object of objects throws `config` and names what it is. A row that holds a function refuses the open of its name alone, and another name opens.
- **T20** A resource with its rows in groups: a link on a room, on the whole and on one row, a row's `ttl`, a room's method and a room emptied, each as live, over the seeds.
- **T21** Rooms a world begins with: a client that says `rows: 'grouped'`, with no server, finds each row; so does a server, its methods on top. A room that is no object refuses the open of its name.
- **T22** `fero.drop(name)` of a name the world began with rows for: a link on it ends `closed`, a later write is refused so, and a second drop resolves. Opened again the name has none of its old rows, and the next server finds only what was written since.

**The speed lines**, read alone on a quiet box and judged on the owner's laptop:
- TEST-01's: a fresh world, an open, a method's call, ten writes and the close, at most 5 ms at the 99th percentile of 200, the first 20 left out.
- `advance('1h')` over a world with one server and one client that do nothing: at most 20 ms.

Read on the build box (`perf/test-world/bench.ts`): the first line 4.7 to 5.6 ms at the 99th percentile and 2.6 at the median over fourteen runs, the slowest worlds those where the engine frees memory twice; the first world of a process 45, the second line 1 to 2.

## 8. What it is not

- **It breaks nothing by itself.** A server that dies, a link that drops, a disk that fills: an app meets those as `outcome: 'unknown'` and as links that come back, and fero's own world tries them. Letting an app's test ask for them is a later step.
- **It says nothing of speed.** One copy in memory, stepped by the test, is no reading of a server.
- **It is Node.js's.** A page has no server to stand in for.

## 9. The shuffle

fero keeps the order of one partition's changes, and promises none between two partitions. Live they come apart, since each of a resource's groups has its own log, leader, thread and links. In a world one thread does it all, so every reader would see every change in the log's order. An app that leans on that passes all its tests and fails once it is live: it adds a document, then points `latest` at it, and a reader of `latest` looks the document up and does not find it yet.

So a world holds changes back on their way to a client, by draws of its seed (`world.3`). `fero.world({ shuffle: false })` holds none, for a test that wants the log's order while it looks for something else.

- **A lane** is one group's changes on one link: the pictures, the changes and the ends of the live links and `changes()` readers the client has there. A lane keeps its order, as live.
- **What a lane does.** A change that comes to an empty lane goes on at once or is held, one or the other as often. One that comes to a lane with something held waits behind it.
- **When a held change goes on**: once nothing else is left to happen at that time. The world then draws one lane that holds something and lets it go, the app does what it does about it, and so on until no lane holds any. No time passes, and nothing is held when an `advance` ends.
- **What is never held**: an answer to a write or a call, and a one-time read's. So a server's write can be answered, and its app go on from it, while a client's link still waits to show it, as live. A read that may not be behind such a write waits for its lane, and gets it. Nor is a picture, a link's first rows, held: it takes along what its lane holds. A client that gets one behind its own answered write asks for another 200 ms later, and in a world that time would never come.

**Where.** `crates/solo` keeps each subscription's group by the `SUB` that asked for it, and parts a frame it is to send by its messages: what a lane holds back stays, all else goes on in its order.

**What it does not part yet**, so that this half of `world.3` is unmet:

- *Two partitions of one group.* They share a log, and live too every reader gets them in its order. A key alone says which group a partition is in, so for two rows that share one no seed shows an app's mistake. It takes a world that draws where its slots lie, which it can once slots can move (slice 3).
- *A server's own copy*, which its `data`, its handlers and its derivers read: it takes both groups together, in the log's order. Live each group has a kernel thread of its own, and one group's copy here may be behind its leader elsewhere. It takes a `solo` with a Node a group.

**The checks, fixed before the first run**, beside section 7's:

- **T12** The app above, its two rows in different groups, written by its server, each write awaited (a client's own write is not told before its own links show it), a client's link on `latest` that looks its document up on another link: of 100 seeds at least 20 and at most 80 do not find it at first, and with `shuffle: false` none. With both written to one row, as two of its fields, none of 100.
- **T13** Over 100 seeds of 100 mixed writes to 12 rows: each link and each `changes()` reader sees each row's versions rise, and all end with the rows a `get()` gives.
- **T14** After each write's answer a `get()` of the row, on the client that wrote it, gives that write or a later one: 100 seeds.
- **T15** Two worlds of one seed tell their readers the same things in the same order; one of `shuffle: false` tells a reader of the whole resource each group's in the journal's order, with nothing between.
- **T1 to T9** hold with the shuffle on, over 20 seeds each.
- **The speed lines** of section 7 stand as they are, with the shuffle on.

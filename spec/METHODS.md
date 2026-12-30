# Methods in full

Step A9 of the full API (slice 4), but for the method that acts alone, which is [STEPS.md](STEPS.md). It was section 2.7 of [SURFACE.md](SURFACE.md), whose words it uses. This page is the frame: what is not under **Built** is not built yet.

**Built.** What runs today is slice 1's form ([server DESIGN](../server/DESIGN.md) 2.9): a handler is `(arg, ctx)`, `ctx` holds `at`, `data` and `batch`, and each of its writes lands on its own. A run that ends by an uncaught `FeroError` hands down that error's code and reason, so a caller two levels up sees why (`methods.10`). In a handler, `connect`, `touch` and a write to a room of its own group are refused `bad-arg`. Picks 1 to 13 and 20 below are built: a method's place and its name, `call()`, a call's `timeout` and `retry` ([client DESIGN](../client/DESIGN.md) 2.6), the line of a failure nobody reads (its 2.1), a handler's `get()` with its waits, its `set(fn)`, `ctx.signal`, `ctx.now()` and `ctx.id()` (server DESIGN 2.9), the replay of a call that has them (RECORDER 2.8), and the places of a run in its answer (pick 20).

```ts
const shop = await fero('shop', { methods: {
  sell: { at: 'row', async run(n: number, ctx) {
    const row = await ctx.at.get()                               // this server's copy: no trip
    if (row === undefined) throw new Error('not sold here')
    await ctx.at.stock.set(op.incr(-n, { min: 0 }))
    ctx.data[ctx.id()].set({ sold: n, at: ctx.now() })
    return (await ctx.at.stock.get())                            // never behind the handler's own write
  } },
  ping: () => 'pong',                                            // a bare function: called on the root
} })
await shop.data.tea.sell(2, { retry: true, timeout: '5s' })
await shop.data.tea.call('sell', 2)
```

**The pieces**, each merged on its own:

| Piece | What | Where | Waits on |
|---|---|---|---|
| A9a, the door | picks 1 to 5: a method's place, its name, `call()`, `timeout` and `retry`, a failure nobody reads | the client's and the server's TypeScript | nothing |
| A9b, inside a handler | picks 6 to 13: reads, `set(fn)`, `ctx.signal`, `ctx.now()`, `ctx.id()`, the replay | the server's TypeScript; an entry of call 1 | A9a |
| A9c, the table | picks 14 to 19: the method table on an answer, `methods-only` by the server (SURFACE 5.10 pick 10; `methods.6` to `.8`) | SHAPES 7.5, `route.rs`, the client | 7.3 item 55 for the table's bytes |
| A9d, the rest of a handler | `touch` and a room write of its own group in a hand-in (SURFACE 7.2 items 20 and 28), a lease, `connect()` and `changes()` | the kernel's hand-in; the line | A9b; its own frame |
| A9e, the step | a method on a row or a partition acts alone (V5-69) | [STEPS.md](STEPS.md) | A9b, A4's hold, AN |

## A9a: the door

1. **A method says where it may be called** (`call-path.1`; V5-12 pick 13). A bare function is called on the root. `{ at, run }` is called where `at` says: `'row'`, `'partition'` or `'any'`. At depth 1 a partition is the row. `'any'` is the root, a partition, or a row, and a lens on a field counts as its row. Any other key or value there is `config` at the open; `{ view }`, `{ pages }` and `{ fold }` are too, their hint saying that they are not built yet.
   - The server checks the call's path before the handler runs, and ends the call `bad-path`. Nothing of the handler ran.
   - Until A9c the client has no table, so its refusal comes with the answer. The hint names the way to declare it.
   - This changes what runs today, where a bare function may be called anywhere: the examples, the world's `totals` and every test that calls one on a path take `{ at, run }` in the same commit.
2. **A method may not take a fero word where it would be called** (`methods.5`). The open refuses it `bad-name`, naming the method, before anything starts. For the root, `'partition'` and `'any'`: each verb of a lens, `call`, `batch`, the words not built yet, the operators and the seven probe names. For `'row'`: the same but the operators, which are free names there. The words stand in one place, `client/src/lens.ts`, which the server's open asks.
3. **`lens.call(name, arg, opts)`** (`methods.4`) is the call `lens.name(arg, opts)`, for a name held in a variable. `call` is a verb of every lens from then on. A name that is not text, or is empty, is `bad-arg`.
4. **Two call options**, the call's second argument. `once` stays `bad-arg` (slice 8), its hint saying so.
   - `timeout`, a Duration as a wait's is, from 1 ms to 24 h: the call's deadline in place of 10 s (`error-shape.3`).
   - `retry: true` (`methods.11`, `.13`): where the call would end `unknown` because its server or its link was lost, it goes again as a new ask with a new number, until its deadline. An `unknown` that the call's own handler let through is `threw` (V5-55), so it never goes again. The attempt that is lost is a hole, as today. A call sent twice may run twice, which is what the word says. After a lost ask a refusal keeps its code and reason but has outcome `unknown`, since the lost one may have run: so an app tests `e.code` first, and `e.outcome` last.
   - A handler's own nested calls take both.
5. **A failure nobody reads is one line** (`error-shape.2`; `client/src/unread.ts`). A write or a call that ends refused or unknown, whose handle no one has awaited, prints one line on stderr: the verb, the path, the code and the hint. It never stops the process.
   - *When.* 1 s after it ended, by the ticks of the client or the server's main thread, so that `const a = ..., b = ...; await a; await b` prints nothing. A handle read by then is let go. `then`, `catch` and `finally` count as reading.
   - *An assignment and a `delete`* have no handle, so no one can read them: theirs prints at the next tick. Until now only an assignment's `set(fn)` said how it ended.
   - *Alike, once.* Failures of one verb, resource and code that fall due at one tick are one line, which names the first and says how many more there were. A loop that fails on every row is a line a second, not a line a row.
   - *Bound.* At most 64 failures wait. Those read since make room; past that a new one is only counted, and the line of the last that waits says so. The first ones wait and not the last: a loop that fails faster than 64 a second would push each out before its second had passed, and never print.
   - In a handler it is the same: the run ends with its value, and the line says what its unread write came to. The run does not fail for it: `methods.10` says what ends a run.
   - *At the end.* A failure that no one has read holds the process, a second at most. After a last `close()`, a client's or a server's, no tick comes: what waits is said once the code that closed it has had its turn, and what fails later so too.
   - Not a deriver's marked write, which has its own line (`derive-loop.3`), nor a `get()`, whose promise is the host's own.

## A9b: inside a handler

6. **A read goes to this server's own copy** (SURFACE pick 7): `ctx.at.get()` and `ctx.data...get()` are call 6 on the line, one a read, answered in the same turn, the value frozen (V5-43). No trip, no subscription, and nothing kept. The options are the client's, by the same reader (`getArgs`): `version`, `when`, `signal`, `timeout`, and `fresh`. On the root it is a pass over every row. An array stepped into by a name is `bad-path`, by the client's `leafAt`. A read made after the run ended is answered while the resource is open; after a close it is `closed`.
7. **Never behind what the handler has seen** (`positions.2`, on the server). This server's copy may lag an answer the run already has: its own write's, or a nested call's. A copy that follows lags by the way the record comes; one that leads answers once two others hold the record, and applies it once its own disk does. So a read holds the place it must be at: the highest its server was told in the row's slot, by a run's hand-in or by the life's client.
   - The row comes with its version. At or past the place: that is the answer, and nothing waits, the usual case in the run's own group.
   - Else the read waits for the first of two. **The row itself**, read again after each take that told of its group, once its version is at the place: the usual lag, over as soon as the write's record is here. **A fresh point** (call 9), asked as the wait begins: once it is reached the copy holds all that was committed before it was asked, so the row then is the answer, whatever its version. That is the only end where the row is gone.
   - A read of another row of the slot looks first at the row a run was told of: a slot is applied in its order, so with that record here nothing waits. The place a point or a row proved is kept for the slot, so a later read there does not ask again.
   - An answer to a **nested call** says where its run wrote (pick 20), so a read after it waits for those places alone. One that says it wrote more than it names, or that refused, may have written anywhere: after it the run's next read waits for a point, once.
   - On the root, any place not proved yet asks a point, then the pass.
   - Reads of one turn that ask share one point. One not reached, as while a group knows no leader, is asked again 200 ms later while a read waits.
   - *Not* a form of call 9 that names a slot and a version and takes no Raft round: it needs the kernel, the wire and a tape kind, and it saves only that round, which no read waits for in the usual case.
   - A wait ends as pick 9 says.
8. **`get({ fresh: true })`** is a fresh point (call 9), then the read. It needs no byte on a link.
9. **`get({ when })`** reads, tests, and reads again after each take that told of the row's group, until the test passes. Only a new version of the row is tested.
   - **How a wait ends** (picks 7 to 9), as a client's `get()` (READS pick 7): `aborted` at its signal, or at its `timeout`, none unless given; `closed` at the resource's close; and `aborted` at the run's end, for a value no one is left to use. One left at the run's end and never awaited is no unhandled rejection.
10. **`set(fn)`** is the client's, `setfn.ts` as it stands, over the run as its host: it reads by picks 6 and 7, and writes as the run's `set` does, in the hand-in or as an own ask. After a `conflict` its next read is at the refusal's `current`, by pick 7. The run's end waits for it, through each of its tries, as for an own ask, so one the handler never awaited lands before the call is answered.
11. **`ctx.signal`** (`methods.3`) is made at its first read, so a handler that never asks pays nothing. It aborts once, when the handler has settled, or when the run's group or resource goes first. Its reason is a `FeroError` `aborted` that says so. An `AbortController` is named in `client/src/world.ts` alone.
12. **`ctx.now()` and `ctx.id()`**, with `fero.now()` and `fero.id()` (`world.2`, `world.5`; V5-106):
    - `ctx.now()` is the wall clock in milliseconds, read at the first ask and the same until the handler next waits.
    - `ctx.id()` is a new id at each call: 16 bytes, 48 bits of the time and 80 random bits, as 26 letters and digits of Crockford's base 32. So ids sort by the millisecond they were made in, and two of one millisecond in no order.
    - **Both are written down, as notes.** A note is what the main thread gave a run by itself, which no other event of the tape shows. There are five: a time, an id's 16 bytes, the id of the run's own stream, that a read waits (its number in its run), and that it ended (the number, how many takes and hand-ins came before that end, and by what). A wait has two, since a read that still waits when the tape ends must be told from one answered at once.
    - **A note rides call 1.** The notes a step made go down as one entry of the next hand-in, with a verb of its own (SHAPES 10.2). The tape holds call 1's input whole, so a note needs no call, no event and no trip of its own, and Node counts the entry and does nothing else with it. Notes that no hand-in follows are never written, and nothing the run did after them was either. Past 16 KB they go down alone, so a run that only reads keeps no more.
    - *Not* a call of its own. It would cost a trip to a kernel's thread at each `ctx.now()`, 3.5 µs, and lie among the line's calls without its run's name.
    - `fero.now()` and `fero.id()` are for code outside a handler, and write no note.
13. **The replay of one call** (RECORDER 2.8) gives a run its notes back in their order: its next time, its next id, its stream. A run that asks for one its call was not given, or in another order, is a difference, and so is a note it never asked for.
    - **A read** that did not wait is answered from the bytes call 6 gave for that row since the last take. One that waited is answered, or refused, at the place its note names, from the call 6 there. So what made it wait is not played again: a run depends on what it was told, and when.
    - A read the life never made there is a difference. Past the life's last hand-in, whose notes were never written, a read waits for ever: the run did nothing after it, or a hand-in would hold that.
    - Not played again: a wait ended by the handler's own timer, and a handler that reads a clock, a random source or a row by another way than its `ctx`.
    - A run **ends its stream** when it ends: the life's client lets its id go (server DESIGN 7.2), since no more asks come on it.

**No time budget** for a handler, beyond its caller's `timeout` (V5-106): one past its caller's deadline runs on, and its later writes land.

## A9b: a call's answer says where its run wrote

A client's read after its own write is never older than the write, since the write's answer brings its version. A call's answer brought none: on three servers, 194 of 2,000 reads made right after a call gave the row as it was before it.

20. **The places of a run** (V5-106 item 3). A call's done answer carries each slot its run wrote with the last version it gave there, rising by slot, up to 16 (SHAPES 7.5 field 15). The caller takes each as a position seen (`positions.2`), so its next read of any row there is at or past what its method wrote.
   - **More than it names**: past 16 slots, or where a write of the run ended `unknown`, or was a repeat whose version is no longer known, or where a nested call did not end done, since its writes may stand, the count is 0. It says that the run wrote more, and names nothing. A caller that must see those writes asks for a fresh read; a handler does so by itself (pick 7).
   - **Nothing** is said by a run that wrote nothing, so a call that only reads has the answer it had. Nor by a refusal: a `threw` leaves its writes, but its caller has no answer to build on.
   - **Who knows them.** The kernel knows a write of the run's own group as it logs it, though the handler never waits for its answer: it keeps, for each running call, a slot and a version for each slot, on a list of its own whose room is used again. The main thread knows the rest, each an own ask of the run: a write to the other group by its answer's version, a nested call by its answer's own places. It hands those down with the run's end (SHAPES 10.2 field 8), and the kernel's answer names both. A root call has no group, so its places are the end's.
   - *Not* the slot's place as it stands when the answer goes: that one may rest on another writer's record, not committed yet, and a read held to it could wait for a record no one will ever have. Nor the row's version alone: a method writes other rows.

## A9c: the method table

A client knows no method of a resource, so a wrong name costs a trip, and a plain write to a resource that takes calls alone is checked by nobody but tests (`methods.6` to `.8`, `write-surface.14`, `.15`). The table goes to the client on the answer it gets anyway: the check's, once a link a resource.

14. **What the table says**: each method's name, and where it may be called. SHAPES 7.5 field 12 part 4, after its count, for each: the name, a `text`, then a `u8`. Bits 0 to 2 are the place: 1 the root, 2 a row, 3 a partition, 4 any. Bits 3 to 7 are the kind: 0 a method; slices 5 and 8 name a view, pages and a fold. The names rise strictly by their bytes, so a table has one form. At most 1,024 methods, each name at most 256 bytes, or the open is `config`. *(The bytes: SURFACE 7.3 item 55.)*
15. **How Node has it.** Call 8's options, a value, gain `methods`: those bytes, count first, read strictly there, and kept beside the resource. Every answer that carries a check writes them. No byte is added elsewhere, and a resource with no methods is as it was.
16. **The version** (field 11, `methods.7`): 0 with no table, else 1 to 16,383 made from the table's bytes (FNV-1a), so at most 2 bytes, and only on answers of a resource with methods, which are a call's. It names the table of **the server the link goes to**: Node writes its own on an answer it relays too. So a link has one table, the one its check brought. An answer on it that names another says that server opened the resource again, with other methods: the client asks the check on that link once more.
   - *Not* a number that rises. No one hands out such numbers over a cluster, and two servers in a roll each have their own table, neither the newer for both.
17. **What a client holds**: the table of each link, by the check there. While servers with different tables run, as in a roll, a name counts as known when any of them has it, and a place as taken when any of them takes it there. What the call then meets is the word of the server that runs it.
18. **What is refused here, nothing sent** (`methods.6`): a call by a name no table has is `no-such-method`, its hint the names, and one at a place its method does not take is `bad-path`, its hint the place. Neither can name what a server added since: roll the servers first, then the clients.
   - A call made before any table is known waits, as it waits for its route (`methods.8`), and is checked when the check's answer comes.
   - A server's own calls are checked against the server's own table, in the same way.
19. **`methods-only` by the server that receives the write** (SURFACE 5.10 pick 10): in `route.rs`'s `ask`, an ask on a client's link that is no call and no hint, for a resource with a table, is answered `methods-only` at once, no record made and nothing forwarded. A server's own asks, on the line, pass: a handler's plain write to another group is one.

**The tests.** *Bytes:* golden files for a check's answer with a table, both languages; each wrong form refused by name (a name twice, out of order, empty, too long; place 0 or past 4; a kind not named). *Kernel:* T1, the options read strictly, an open with none as before; T2, a plain write, a bare mark, a batch and a room write from a link `methods-only`, no record, the next number taken; a call, a hint and a line ask pass; T3, field 11 on own and relayed answers. *Client:* T4, a wrong name and a wrong place with no frame sent; a call made first waits; T5, two servers with two tables, and one that opens again with another. *World:* `methods` writes `totals` through its methods alone, and one client's plain write in a hundred is held to `methods-only`. Plants: a table sent to a link once a client, not once a link; the relay's version left; the check after the forward.

**The lines**: a plain write's count, the same but for one test of the resource; a call's answer, at most 2 bytes more; a check's answer, with ten methods, some 120 bytes more, once a link.

## The tests

Written before the code; each plant turns its test red, and each new marker bites switched off.

- **D1** (`server/test/door.test.ts`): each `at` against each place, at depth 1 and at the test-only depth 2; a call elsewhere is `bad-path` and its handler never ran; each wrong form of a method. Plants: a field's lens taken as a row for `'row'`; the check after the handler has begun.
- **D2** (same file): each word of each list, on each place, `bad-name` with the method named, and no server started; the lists against the lens's own switch, so that a new verb cannot be left out. Plant: a verb missing from the list.
- **D3** (`client/test/call.test.ts`): `call()` against the call by name, byte for byte; `timeout` at, below and past its range; `retry` over a lost link before and after a copy left, over `unknown`, over `threw`, past the deadline; numbers never used again. Plants: the lost number sent again; a retry after `threw`; a retry past the deadline.
- **D4** (`client/test/unread.test.ts`): awaited late within 1 s, never awaited, past 64, a refused and an unknown one, a call, a batch, a `set(fn)`; none for a done write; an assignment and a `delete` at the next tick; those alike as one line; a flood that never lets up still prints; a handler's own, of its group and of the other. In a live process: the line comes, the process runs on, and one with nothing left ends after the line. Plants: the line at once; the list without its bound; the oldest let go, not the newest.
- **H1** (`server/test/reads.test.ts`): each form of `get` against a model of the rows, seeded, both groups; the value frozen; a line call a read and none after. Plant: a read of the take before.
- **H2** (same file): a write to the other group, then a read, the copy held back: the read waits, and gives the write once its record is here, before the point is. A row at the place asks no point. By the point alone: the row removed, another row of its slot, after a nested call, the root. A point not reached is asked again; reads of one turn share one; a slot proved asks none. Each end of a wait: a signal, a timeout, a close, the run's end awaited or not. Plants: a read that skips the place; a point asked before the answer taken as proof; a wait left after the run ended.
- **H3** (`server/test/waits.test.ts`, `run-setfn.test.ts`): `when` over a row that comes, goes and changes back; a wait ended by each end; `set(fn)`'s table F1 to F7 run in a handler, on a row of its own group and on one of the other's; one never awaited, and one whose read waits past the handler's end. Plants: a wait left after the run ended; an end that does not wait for a `set(fn)`.
- **H4** (`run-setfn.test.ts`): `ctx.signal` at a return, a throw, a lost group, a close; never made when never read. Plant: an abort before the handler settled.
- **H5** (J12; `server/test/given.test.ts`, `client/test/id.test.ts`): `ctx.now()` the same through a turn, another after an `await`; ids never the same twice, and in order over milliseconds; a seed gives the same ones twice; each on the tape once, its run named. Plants: `world.5` off; a note left out; a note of another run.
- **P1** (`crates/wire/tests`, golden both ways): `ANSWER` field 15 and a hand-in's field 8, with 0, 1 and 16 slots; each other form refused by name (17, out of order, a slot twice, bit 5 on a refusal, beside a version or a skipped; bit 6 on outcomes 0 and 2).
- **P2** (`crates/kernel/tests`): a run's places are its records', each slot once at its last version, in the order of their slots, from one hand-in or many, a write refused leaving none and each record one, a remove of a row that is not there too; the end's joined with them, the later version kept; 16 named and 17 not; a refused end none; a call that comes after in its place starts with none. Plants: the first version kept; the end's left out; a list not given back.
- **P3** (`client/test/get.test.ts`, `server/test/run-own.test.ts`, `server/test/waits.test.ts`): a read after a call waits for its place, on a link held behind and with none; a run's own asks, a nested call, one `unknown` and one over 16 in its end; a handler's read after a nested call asks no point where the row is there. Plants: the places dropped on the relay; a nested call's; `unknown` left out.
- **P4** (the world, `methods`): `look` and `bump` give the two rows they wrote with the version of each, one in the run's own group and one in the other; the caller takes both as seen and reads one at once, so M-mono holds that read and each later one. Plant: the client takes no place.
- **The world**: `totals`' methods gain a read after a write to each group, a `set(fn)`, a time and an id, so the lines of `methods` move and are kept again. Monitor `run-reads`: each read of a run gives its row at or past every version the run was told of before. `call-replay` holds every one of them. Seeds 1 to 200 twice, the same lines, then 1 to 1,000.
- **A real server** (`server/test/live.test.ts`): a handler that reads its write to a row another server leads, over three servers, 1,000 times.

**The lines**, set before any run; none is a bar, each is read before and after in one sitting:
- a call whose handler does nothing, and one that makes one write (`perf/addon`): no slower than the base;
- a handler's `get()` of one row, held at its place, and of a row the copy lags for;
- a turn's tape bytes, for a call with and without `ctx.now()`;
- a plain write's count: the same, since no plain write meets any of this.

**The build**, about 1,900 lines with tests *(a guess)*. A9a: 1, picks 1 and 2 (350); 2, picks 3 and 4 (300); 3, pick 5 (200). A9b: 4, pick 6 (200); 5, pick 7 (300); 6, picks 8 to 10 (250); 7, picks 11 and 12 (150); 8, the replay and the world (150, and the lines kept again). Step 7 touches `crates/kernel`, where call 1's entries are read, so gate 9 is read after it.

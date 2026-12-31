# Methods in full

Step A9 of the full API (slice 4), but for the method that acts alone, which is [STEPS.md](STEPS.md). It was section 2.7 of [SURFACE.md](SURFACE.md), whose words it uses. This page is the frame: what is not under **Built** is not built yet.

**Built.** What runs today is slice 1's form ([server DESIGN](../server/DESIGN.md) 2.9): a handler is `(arg, ctx)`, `ctx` holds `at`, `data` and `batch`, and each of its writes lands on its own. A run that ends by an uncaught `FeroError` hands down that error's code and reason, so a caller two levels up sees why (`methods.10`). In a handler, `connect` and `changes` are refused `bad-arg`. Picks 1 to 25 below are built: a method's place and its name, `call()`, a call's `timeout` and `retry` ([client DESIGN](../client/DESIGN.md) 2.6), the line of a failure nobody reads (its 2.1), a handler's `get()` with its waits, its `set(fn)`, `ctx.signal`, `ctx.now()` and `ctx.id()` (server DESIGN 2.9), the replay of a call that has them (RECORDER 2.8), a refusal that names the methods and `methods-only` (picks 14 to 19), and the places of a run in its answer (pick 20).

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
| A9c, the server says | picks 14 to 19: the names on a refusal, `methods-only` by the server (`write-surface.14`, `.15`) | SHAPES 7.5, `route.rs`, both TypeScript halves | A9a |
| A9d, the rest of a handler | picks 21 to 25: `touch` and a room write of its own group in a hand-in; what stays refused | the kernel's hand-in; `wire`; the server's TypeScript | A9b |
| A9e, the step | a method on a row or a partition acts alone (V5-69) | [STEPS.md](STEPS.md) | A9b, A4's hold, AN |

## A9a: the door

1. **A method says where it may be called** (`call-path.1`; V5-12 pick 13). A bare function is called on the root. `{ at, run }` is called where `at` says: `'row'`, `'partition'` or `'any'`. At depth 1 a partition is the row. `'any'` is the root, a partition, or a row, and a lens on a field counts as its row. Any other key or value there is `config` at the open; `{ view }`, `{ pages }` and `{ fold }` are too, their hint saying that they are not built yet.
   - The server checks the call's path before the handler runs, and ends the call `bad-path`. Nothing of the handler ran.
   - The refusal comes with the answer (pick 14). The hint names the way to declare a place.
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

6. **A read goes to this server's own copy** (SURFACE pick 7): `ctx.at.get()` and `ctx.data...get()` are call 6 on the line, one a read, answered in the same turn, the value frozen (V5-43). No trip, no subscription, and nothing kept. The options are the client's, by the same reader (`getArgs`): `version`, `when`, `signal`, `timeout`, and `fresh`. On the root it is a pass over every row, and `version` there is `bad-arg`: Node keeps no place of its copy in each group's log. An array stepped into by a name is `bad-path`, by the client's `leafAt`. A read made after the run ended is answered while the resource is open; after a close it is `closed`.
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

## A9c: the server says

A client may call a method its server does not have, or write plainly to a resource that takes calls alone. The server it reaches says no, and says which methods there are.

14. **An app holds no list of a resource's methods** (V5-109). It sends the call, and the server that gets it runs the method, or ends the call `no-such-method`, or `bad-path` at a place the method does not take (pick 1). So a wrong name costs one trip, a right one nothing, and in a roll the word is that of the server that has the code.
    - A `no-such-method` carries the names of the methods there are, and so does a `methods-only` (pick 19): the answer's reason (SHAPES 7.5 field 9), the names joined by `, `, the first 1,000 characters of them. The client's error tells them as its hint: `Call one of its methods: add, close.`
    - An app's own `no-such-method`, thrown by a handler, such as an operator not built yet, names no methods.
15. **How Node has the names.** Call 8's options, a value, gain `methods`: that text, left out with no methods. Node holds it beside the resource, for pick 19 alone: a call goes up to the main thread, which has the methods. The founding leaves it out (HEAL 2.3): the settings in the log are the resource's, its methods are one server's.
    - The names are those of the first open in the server's life. An open beside it brings no methods, and one after its last close brings the same names; else it is `config`, as with another `rows`.
16. *Not* a list sent to each client with the check's answer, as the design had it (`methods.6` to `.8`, gone from the ledger). It saved one trip of a call that is a mistake. It cost a table a server on each client, a version on every answer or a rule that it never changes, calls that wait for it, and in a roll a client that refuses what the next server has.
17. **`ANSWER` field 11 goes**, which was that list's version, and field 12's part for the list: an answer is a byte shorter, and one with a check two.
18. **With no names to give**, from a server whose resource has no methods, the client's hint is the code's own: `Call a method the resource declares.`
19. **`methods-only` by the server that receives the write** (`write-surface.14`, `.15`; SURFACE 5.10 pick 9): in `route.rs`'s `ask`, an ask on a client's link that is no call and no hint, for a resource with methods, is answered `methods-only` at once, no record made and nothing forwarded. A server's own asks, on the line, pass: a handler's plain write to another group is one.

**The tests.** *Bytes:* golden files for both codes with their names, both languages; a reason beside a code that has none refused. *Kernel:* T2, a plain write, a bare mark, a batch and a room write from a link `methods-only` with the names, under each thread setting, no record, the next number taken; a call, a hint and a line ask pass; with no names a plain write goes; none in the founding's settings. *Server:* T1, a wrong name ends with the names, and no handler runs; T3, a later open with methods, and one after a close with others, `config`. *Client:* T4, each code's names in the hint and as the reason. *World:* `methods` writes `totals` through its methods alone, and one client's plain write in a hundred is held to `methods-only`. Plants: the check after the forward; the names left out.

**The lines**: a plain write's count, the same but for one test of the resource; each answer, one byte less.

## A9d: the rest of a handler

`touch()` and a room's `set` and `remove` are writes, and go where a run's other writes go. `connect()` and `changes()` do not come.

21. **`touch()` in a handler** (`judged-writes.5`) is a change of the run's hand-in, or an own ask on a row of the other group, as `set` is: `await ctx.at.touch({ ttl: '1h' })`. Its forms, its checks at issue and its answer are the client's (SURFACE 5.13 pick 7), by the client's own `touchAtIssue`. `run-writes` holds it. A row tied to a client's session (SURFACE 5.17) is untied by it, as by any writer's touch but that session's.
22. **A room's `set` and `remove` in the run's own group** (`room-write.1`, `.2`) is a change of the hand-in too, in its place among the run's writes, so it can no longer land in another order than it was made. In a batch it stays refused, as a client's is.
23. **How a hand-in with one is measured.** A hand-in is measured by its bytes before a row is read, and these two hold rows their bytes do not: a touch logs its row's value, a room write a remove for each row not given. So the judge measures each as it comes to it, as it does a client's: one that does not fit what is left of the open batch stops the hand-in there, its place said, the batch is sealed, and the rest is handed in again (kernel DESIGN 2.4, the way a hand-in past one batch's room goes today). Nothing of it was logged by then, so nothing lands twice.
    - A hand-in **taken whole** (`ctx.batch`) holds neither, so it is still never split.
    - The change before is judged first, so a touch after a `set` in one hand-in logs the row that `set` made.
24. **No `connect()` and no `changes()` in a handler** (V5-109). Each stays `bad-arg`, and the hint names what does the work: `get()` for a value, `get({ when })` to wait for one, and the handle the open gave for a link that lives as long as the server. A link made in a handler would be made and ended once a call, would have to be held to the run's own writes as `get()` is (pick 7), and one the handler forgets would live on. No example and no app of the series wants one.
25. **No `while: 'session'` in a handler** (V5-109). A tied row is tied to the stream that wrote it (SURFACE 5.17), and a run's is its own. To tie it to the caller's session a record must name that session: a new field of 8 bytes on such a record. Until then presence is a resource of its own, with no methods, which its clients write.

**The tests.** *Bytes* (`crates/wire/tests/hand.rs`, golden both ways): a hand-in with a touch and with each room write; either in one taken whole refused; the plain model's reader the same. *Kernel:* G1, seeded, a hand-in of sets, touches, merges and room writes against the same writes judged one by one as a client's, the rows, versions and ends alike; G2, a touch and a room write at, one below and one past what is left of the batch, the rest handed in again and each change logged once; G3, a touch after a set of its row in one hand-in, and one whose row is not there. *Server:* G4, each form in a handler on both groups, in order beside `set`; what stays refused, with its hint. *World:* `methods`' `bump` touches its row with a ttl past the seed's end, so the replay and `run-writes` hold one. Plants: the touch measured by its bytes alone; the hand-in taken up again from its start; the room write sent as an own ask.

**The lines**: a hand-in of one set, a run's usual end, the same count of instructions to within 5; a touch in a handler against a client's.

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

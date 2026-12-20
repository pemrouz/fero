---
name: fero-v5-apps
description: Build, run and replay a small app on fero v5 as it stands today (servers, clients, methods, the deriver). Use when asked to write app code on fero v5's branch.
---

# Building an app on fero v5 (agent guide)

fero keeps your app's data on a small cluster of servers. Each **resource** (think: a table) holds
**rows** by key. Every write is copied to a majority of servers before it counts, so a server can
crash and nothing that was answered `done` is lost. Clients read rows live: they see each change
as it commits.

This guide matches fero v5 at commit `8e0fa66b` (slice 1 nearly done). It was tried by agents
building four apps; their fixes are in. Much of the full API is not
built yet. Section 7 lists what is missing. When something here is wrong, say so in your notes.

## 1. Set up once

You need Linux x64, Node 22.18 or later, Rust (the repo pins 1.97) and a checkout of fero's `v5`
branch. Call its top folder `FERO`.

```sh
cd $FERO
# data 5, the library that holds rows as objects, at the commit fero pins:
PIN=$(grep -o "PIN = '[0-9a-f]*'" tools/data.mjs | cut -d"'" -f2)
git clone https://github.com/pemrouz/data ../data && git -C ../data checkout $PIN
node tools/data.mjs                         # ends: ok data: <pin> linked at node_modules/data
cargo build --release -p node               # the server's native addon (about 1 minute)
cargo build --release -p io --example trace # only for replay (section 6)
node examples/01/check.ts                   # 3 servers + a client + a kill; ends: ok (~16 s)
```

`DATA_DIR=<path>` names a data checkout that is not at `../data`.

Node runs `.ts` files as they are, by stripping the types. So: import with the `.ts` ending, use
`import type` for types, and do not use `enum`, `namespace` or constructor parameter properties.

Import everything from `FERO/server/index.ts` (in a packed install, from `fero`):

```ts
import { fero, FeroError, type ServerOpened } from '/abs/path/to/fero/server/index.ts'
```

## 2. Servers

One server is one Node process. A cluster is 1, 3 or 5 servers. Each process knows every
server's address (`hosts`), its own place in that list (`me`) and its own folder (`dir`).

```ts
import fs from 'node:fs'
const HOSTS = ['127.0.0.1:47101', '127.0.0.1:47102', '127.0.0.1:47103']
const me = Number(process.argv[2])            // 0, 1 or 2
const dir = `/tmp/myapp/data/${me}`
fs.mkdirSync(dir, { recursive: true })

const server = await fero.server({ project: 'myapp', hosts: HOSTS, me, dir })
process.on('SIGINT', () => { server.stop(); process.exit(0) })

// Open each resource this server serves. Give methods at the first open only.
const rooms = await fero('rooms', { server: true, methods: { /* section 4 */ } }) as ServerOpened
```

- `fero.server(...)` gives `{ stop(), health() }`. `health().groups` lists each group:
  `{ name, group, role: 'leads'|'follows'|'none', leader, term, commit, applied }`. It lists fero's
  own groups too (`#groups`, `#sessions`): filter by your names. `commit` shows which groups took
  writes. `health()` works only inside the server process: to see it from outside, print it (as
  `FERO/examples/01/server.ts` does every 100 ms) or write it to a file.
- Each resource is split into **two groups** by a hash of the row key. Each group has its own
  leader. You do not choose which.
- A single server (`hosts` of length 1) works, and is the quickest to test with. Three is the real
  shape, and the only way to see a crash survived.
- A server's own handle has `set`, `remove`, `destroy` and `data` (section 5). It has **no lens**:
  a server process calls no methods through its handle.
- One project per process. Only one `fero.server` per process.
- `health().groups[].leader` counts servers from 1 (0 means none known), while `me` counts from 0.
- A server killed hard can start again on the same `dir`. It first waits up to about 10 s for its
  old lease on the dir to run out. **Never delete one server's dir while the others run**: a
  server with an empty dir must not join again. To start over, stop all and delete every dir.

**Start order matters.** Start the servers, wait until each has opened its resources (print a
line, wait for it), then start clients. A client whose open reaches a server that has not opened
that name yet is refused `wrong-cluster`. A client started with no server up may hang or exit
without a word.

## 3. Clients

A client is a Node process too (the live link runs on Node only today).

**Keep a timer running in every client until `link.close()`.** fero's client timers do not keep
Node alive. While its link is down (a server killed), a script that only `await`s writes has
nothing holding the event loop, and Node exits with code 13 ("unsettled top-level await") in the
middle of a write, with no error. A `setInterval(() => {}, 500)` you clear at the end avoids it.

```ts
const link = await fero.connect('myapp')                 // the project's name; link.close() at the end
const rooms = await fero('rooms', { hosts: HOSTS })      // a client open: only hosts (or server: false)
```

Writes. A path is an array: the row key, then field names. Each write gives a handle you can
`await`. It resolves to an ack `{ key, version, attempt }` once the write committed, or rejects
with a `FeroError`.

```ts
await rooms.set(['r1'], { name: 'Blue', seats: 4 })   // whole row
await rooms.set(['r1', 'seats'], 5)                   // one field: the row must exist (else 'absent-row');
                                                      // missing objects below the row are made
await rooms.remove(['r1'])                            // the row
// The lens form says the same thing:
const d = rooms.data as any
await d.r1.set({ name: 'Blue', seats: 4 })
await d.r1.seats.set(5)
d.r1.seats = 5            // an assignment: a set with no handle; a refusal at issue throws here
```

A version guard: write only if the row is still at the version you know.

```ts
const ack = await rooms.set(['r1'], { seats: 4 })
await rooms.set(['r1'], { seats: 3 }, { if: { version: ack.version } })  // or FeroError 'conflict' (e.current = its version now)
await rooms.remove(['r1'], { if: { version: ack.version } })             // remove takes the guard too
```

**No read gives a version.** `get()` and `connect()` give values alone. You learn a version only
from an ack of your own write, or from a deriver's entry (`e.version`). Versions are text, the same
form in both places. So to guard a read-modify-write today:

- keep the version from your own last ack, or
- add a deriver that copies each source row with its version into a mirror resource
  (`mirror.set([e.partition], { ...row, v: e.version }, { from: e })`), and read value and
  version together from the mirror. It lags the source a little: on `conflict`, wait for the
  mirror to move, then try again.
- `if: { version: '10' }` (version 0) passes only for a row **never written**: a row that was
  written and removed fails it too. It is the nearest thing to "only if absent".
- Versions seen so far are a length digit, then base-32 digits, so within one group "shorter
  first, then as text" is commit order. This is seen, not promised: do not build on it lightly.

**`unknown` means "maybe".** When a leader dies, a write can end `unknown` within milliseconds,
not only after a timeout. fero does not send it again. Make writes safe to repeat (key them by an
id you choose), read the row back for a few seconds, and write again only if it is not there.
Most failovers are invisible to clients (no error at all), so a check must not require retries.

Reads:

```ts
await d.r1.get()                       // one row (or d.r1.seats.get() for a field)
const live = d.connect((rows) => {     // the whole resource, live: called with the picture, then once per commit
  console.log(rows)                    // { r1: {...}, r2: {...} }: a plain object keyed by row key
})
await d.get()                          // every row: only while a whole-resource connect is live, else 'not-held'
d.r1.connect((row) => {})              // one row, live
live.disconnect()
```

`connect` gives `{ value, ready, closed, cursor, disconnect }`. `value` throws `not-ready` until the
first picture is in.

## 4. Methods

A method is code that runs on the server that leads the row's group. Give it in `methods` at the
server's first open of the resource. Call it from a client through the lens.

```ts
// server
const rooms = await fero('rooms', { server: true, methods: {
  async book(arg, ctx) {
    // ctx.at is a lens on the row the call was made on; ctx.data the resource's root lens.
    await ctx.at.bookedBy.set(arg.who)
    ctx.data['log-' + arg.who].set({ room: String(ctx.at) })   // a write to another row
    return { ok: true }                                         // the caller's answer: plain data
  },
} })

// client
const answer = await (rooms.data as any).r1.book({ who: 'ana' })   // a call on row r1
const rootAnswer = await (rooms.data as any).stats()                 // a root call: no row
```

- `String(ctx.at)` is `'<resource>.<key>'` (the path joined by dots), not the key. There is no
  `ctx.key`: pass the key in the argument, or strip the resource's name.
- A handler may be `async` and may `await` its writes; the ack carries the version:
  `const ack = await ctx.at.msgs[id].set(m); return { v: ack.version }`.
- A plain `throw new Error('why')` reaches the caller as `FeroError` code `threw`; writes made
  before the throw **stay**.
- A method name that the resource does not declare: `no-such-method`.
- Names fero keeps for itself cannot be methods on the root: `set remove get connect at changes
  past batch scan` and the operator names (`eq in gt gte lt lte between az za by group distinct
  length sum avg min max median filter map limit reverse byFn lookup`).
- **Not built: reading inside a handler.** `ctx.at.get()` and `connect()` there are refused
  `bad-arg`. A handler can write blind and use version guards. The one read it has: the server
  process's own handles' `data` (section 5), the rows as this server has applied them, which may
  be a little behind. A version-guarded write on top of such a read is safe; the read alone is not.

## 5. Derived resources and server-side reads

A **deriver** runs on every server, for each record of a source resource, and writes a target
resource. Each write it makes carries `{ from: e }`, so fero can track it.

```ts
const orders = await fero('orders', { server: true }) as ServerOpened
const totals = await fero('totals', { server: true }) as ServerOpened
fero.derive(orders, totals, (e: any) => {
  // e.partition: the source row's key; e.version: the record's version (text)
  // e.value: the whole row, ONLY for a whole-row set; undefined for a field write and a remove
  // e.rec: { type: 'update' | 'remove', rows: [key], path: [field, ...], value }: the edit itself
  if (e.rec.type === 'remove') { totals.remove([`o:${e.partition}`], { from: e }); return }
  if (e.value === undefined) return
  totals.set([`o:${e.partition}`], e.value, { from: e })
}, { name: 'totals' })       // gives { lag, stop() }: lag = records read, not yet given to fn
```

A field write's entry, copied to a target row with its version:

```ts
// source write: src.set(['run-a', 'calls', 'c0001'], { tool: 'grep' })
// entry: e.partition 'run-a', e.value undefined, e.rec.path ['calls', 'c0001'], e.rec.value { tool: 'grep' }
feed.set([`${e.partition}:${e.rec.path.join('.')}`], { ...e.rec.value, v: e.version }, { from: e })
```

- `fn` may depend only on `e`. A deriver restarts from its marks, not from the first record, so
  state kept in memory is lost at a restart. It cannot read; it sees one record at a time, so it
  cannot keep a count in one row: write one row per fact and count when you read.
- A derived write that fero refuses (say `absent-row`) is printed on the server's error stream and
  the deriver goes on. Watch for it.
- The target lags the source. A client that writes the source and then reads the target may not
  see its own write yet: wait until the target shows the ack's version.

A server handle's `data` is a read-only `data` 5 source over that server's applied rows. It may
be a little behind the leader.

```ts
const view: any = {}
;(rooms.data as any).connect(view, 'rows')        // view.rows is kept as { key: row, ... }
;(rooms.data as any).length().connect(view, 'n')  // data's views work here: filter, map, length...
```

## 6. Run, check, replay

Scripts that start processes use `fero.spawn(file, args, { stdin: 'pipe' })`. It gives
`{ pid, out, exited, stop(), write(line), child }`: `out` is everything the child printed so far
(it also echoes each child line to your own output, prefixed `[name pid]`: write big dumps to a
file, not stdout);
`stop()` sends Ctrl-C then a kill; `write` types a line into its input. Look at
`FERO/examples/01/check.ts` for a full check: start, wait for a printed line, kill, restart, compare
(it finds leaders from the lines `examples/01/server.ts` prints from `health()`).

Write each app so a check runs it end to end with no hand steps and ends with `ok` or
`FAIL <why>` and exit code 1.

**Every server records a tape** of every input it took, in its `dir`. After a run, stop the
servers (Ctrl-C or a kill), then:

```sh
./target/release/examples/trace --out /tmp/myapp/trace /tmp/myapp/data/0 /tmp/myapp/data/1 /tmp/myapp/data/2
#   replays each server's life natively; ends: ok trace: 3 servers, 3 lives, 0 gaps
node world/view.ts --real /tmp/myapp/trace             # follows the first write, hop by hop
node world/view.ts --check --real /tmp/myapp/trace     # every write found once, in order: ok view: ...
```

A server killed with SIGKILL loses the end of its tape (the last buffer, under 64 KiB, is not
written). `trace` still ends `ok`, but `view --check --real` can fail on a write the killed
leader sealed just before it died ("no batch proposed holds it"). Run the view check on a run
with no kill, or expect that line.

What the view follows: client `set`/`remove` writes and servers' own writes. Not method calls,
the writes their handlers make, or derived writes, so an app made mostly of methods gets little
from it. With no `--write` it follows the first write `done`, which is often fero's own session
lease, not yours; `--write <server>/<life>/<link>:<n>` picks another.

Replaying your own app's traffic: fero cannot yet replay recorded calls against changed method
code. To backtest, have your client read its actions from a file (one JSON line each), record a
run's actions and answers, then run the same file against a fresh cluster and compare the
answers and the end state. Replay at another pace than the recording (say, full speed): a
missing guard often shows only then.

## 7. Not built yet (refused, or missing)

- Operators on a client's lens (`filter`, `az`, `eq`, `sum`, ...): refused `no-such-method`.
  Read whole rows with `get`/`connect` and compute in your code. (They do work on a server
  handle's `data`, section 5.)
- `at()`, `changes()`, `past()`, `batch()`, `scan()`; options to `get()` or `connect()`.
- Reads inside a method (`get`, `connect`): refused `bad-arg`.
- A version on a read (`get`, `connect`). A counter or "add" write.
- Write conditions other than `if: { version }`: no "only if absent now" (see section 3 for
  version `'10'`), no field conditions, no locks or leases.
  Write options other than `if` and `from`.
- On a server's open: no `data` seed, `validation`, `schema`, `rules`, `load`, `rows` or `shape`;
  `standbys` only 0; `copies` 1, 3 or 5 and equal to the number of hosts.
- Transactions over several rows; a write to a field below an array (refused); removing one array
  item by path (refused `sparse-hole`).
- Users, sign-in, permissions; a directory (clients must be given `hosts`); TLS.
- Health over the network, a list of a project's resources, and which group holds a key.
- Adding, removing or replacing servers; snapshots and log trimming (the log grows); a hosted
  service; a debugger page (only `world/view.ts`).
- A browser client's live link.

## 8. Errors you will meet

Every refusal is a `FeroError` with `code`, `outcome` (`refused`: it never committed; `unknown`:
it may have), `resource`, often `key`, `hint` (the next step to try) and, for `threw`, `reason`.

| code | means |
|---|---|
| `conflict` | the version guard failed; `e.current` is the row's version now |
| `threw` | your method threw; `e.reason` |
| `no-such-method` | no such method, or a lens verb not built |
| `bad-arg` | an option or argument not built yet |
| `not-held` | `get()` of every row with no whole-resource `connect` live |
| `absent-row` | a field write to a row that does not exist: write the whole row first |
| `invalid-key` | an empty key step, or a name like `__proto__` |
| `unencodable` | not plain data (a Date, Map, bigint, function, ...) |
| `bad-path` / `bad-shape` / `sparse-hole` | the path does not fit the row (the root, below an array, ...) |
| `unknown` / `timeout` | it may have committed: read the row to learn; fero did not send it again |
| `wrong-cluster` | the server does not serve that name (yet): start order |
| `config` | an option the open does not take |

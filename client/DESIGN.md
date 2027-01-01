# The client's design: the client and the live link

How it came to be: [the page before 2026-12-23](https://github.com/pemrouz/fero/blob/06104b4d/client/DESIGN.md).

This page is the design of fero's TypeScript client (`client/`) and of the live link, both halves: the client's selections and fold, and `flow` ([crates/flow](../crates/flow/README.md)), the Rust crate that sends a server's committed bytes to its subscribers. Code cites it by section, as "client DESIGN 2.5". The numbers of section 2 have gaps, since a number once used is never given to another subject.

What sits beside it has its own page:

- the server, Node and the line: [server/DESIGN.md](../server/DESIGN.md); the deriver: [server/derive/DESIGN.md](../server/derive/DESIGN.md);
- the judge and the rows: [crates/kernel/DESIGN.md](../crates/kernel/DESIGN.md);
- sockets and a live process: [spec/SHELL.md](../spec/SHELL.md);
- the full read and write surface: [spec/SURFACE.md](../spec/SURFACE.md);
- the bytes: [spec/SHAPES.md](../spec/SHAPES.md).

Words used throughout:

- A **link** is one connection to one server, shared by every resource the two share (`links.1`). A **local link** is a reader in a server's own process.
- A **selection** is what a `connect` names: a whole resource (one `SUB` a group) or one partition of it.
- A **picture** is a `SNAP`: one group's rows at one place, with a position for each slot. A **run** is one batch's records in a `DELTA`. A **cursor** is, for each slot, the last position applied here.
- An **attempt** is one write or one call. A **copy** is one send of it. A **hole** is a number of a stream that its writer will never name as the number before.
- A **hint** is an `ASK` of kind 5: it asks where a resource's groups and leaders are.
- A **slot** is one of a resource's 4,096 shares of its partitions. Each group holds some of them.

## 1. Where it sits

**Process.** The client is TypeScript on one JavaScript main thread, with no addon and no worker; a browser loads `client/` alone. `flow` is Rust: one `Links` in each Node, called inside `Node::step`, so every input it sees is on the tape (`input-recorder.1`). The link threads only cut, check, read and write frames ([SHELL](../spec/SHELL.md) 2.7). A server's JavaScript never sees a subscriber.

**Files.**

```
client/src/   index.ts (the open)  opening.ts (what a server's open checks too)  web.ts (a page's entry and its sockets)
              client.ts (the step object)  live.ts (drives one on the sockets it is given)
              world.ts (clock, ids, timers, collector)  node.ts (sockets, child processes)
              rule.ts (marker)  rule-env.ts (RULE_OFF, loaded by a runner)  fault.ts (fault printer)
              unread.ts (failures nobody read)
              data.ts (the one seam onto data 5)
              net link opens route stream attempt attempts queue behind lease (each keeps its part's state)
              types.ts (what app code's TypeScript sees: spec/TYPES.md)
              lens key size write op change batch room setfn call handle error (the verbs)
              select reads subs picture fold connect get positions (the reads)
              codec/ num text crc version slot value change record batch frame cursor link ask answer code flow
client/test/  node --test; golden.test.ts reads crates/wire/golden; server-half.ts, the messages the kernel writes
crates/flow/  lib.rs (the door)  effect.rs  ring.rs  delta.rs  part.rs  log.rs  snap.rs  queue.rs
```

`client.ts` joins the parts: `opens.ts` keeps the resources and their hints, `stream.ts` the session and the other streams, `attempts.ts` the writes and calls not ended (one of them is `attempt.ts`'s `Attempt`), `queue.ts` the queue of 2.3, `silence.ts` which link has said nothing for too long, `behind.ts` what waits for a selection. `select.ts` keeps one read side a resource (`reads.ts`: its store, its selections, what each frame does; `kept.ts`: the rows closed selections leave under a size; `view.ts`: the rows as a link's function gets them, a server's too); `subs.ts` puts the subscriptions on their links, and `picture.ts` joins a picture's parts. `net.ts` is what `client.ts` gives them all: the time, the links, the ways out. `codec/link.ts` is the twin of `wire`'s link.rs (`HELLO`, `PING`); `link.ts` is the link itself. The server imports the client's marker, `world.ts`, `fault.ts`, errors, handles, stream code, step object and codec. The client imports nothing of the server's.

**Walls**, held by `tools/walls.mjs`, and `flow`'s by its `tests/rules.rs`:

- `client/` imports nothing from `server/`, `world/`, `crates/` or a native module.
- Only `world.ts` names `Date`, `performance`, `Math.random`, `crypto` or a timer. Only `node.ts` names `net` or `child_process`, and only `web.ts` a `WebSocket` ([BROWSER](../spec/BROWSER.md) 4).
- The import cone of `web.ts` names no `node:` module and has no top-level `await`, so a browser can load it.
- Only `data.ts` imports `data`. No fero table keeps `data`'s rows or compares them by identity (`fold-all.6`), with two exceptions on a client (V5-61): one fold compares a row's object before and after its own `lane()` call, and a field's link keeps the last value it gave.
- No `WeakRef`, and `FinalizationRegistry` in `world.ts` alone, for the line in development (2.9): the collector never ends a link (`link-ends.1`).
- `flow` has no std, no `unsafe`, no I/O, no clock and no randomness. It depends on `wire` and `rule` only, never on `kernel`.

## 2. How it works

### 2.1 The step object

`Client` reads no clock of its own, sets no timer and opens no socket, so a seed can step it and a replay gives the same frames.

| Call | What it does |
|---|---|
| `up(link)`, `down(link)` | a link is up, or gone |
| `deliver(link, bytes)` | one frame that came |
| `tick(now)` | the monotonic clock, in ms. Between ticks a deadline starts at the `clock` its driver gave, since a server's ticks can be seconds apart; with none given, as in a test, at the last tick |
| `drain()` | gives the links to dial, each link's frames and the links to close |

A write asks for one drain through `wake`: a microtask on a live client, the step's end in the world. Every copy is put on its link inside `drain()`, and only on a link that is up. A link's messages go in this order: `END`s and `SUB`s, its window just before its first `SUB`, hints, attempts in the order they were made, then the `CREDIT` of what it freed (2.8). They share one frame a link a turn, more only past the frame cap (`write-surface.13`).

A process has one client and one session, shared by every resource. `useClient` names it, and `open`'s third argument names another; with neither, `open` rejects with a fault.

`live.ts` drives one client on Node's sockets (`startClient`, `stopClient`; [SHELL](../spec/SHELL.md) 2.12). It ticks every 10 ms (`TICK_MS`) and keeps the process alive while `waits()` says so: an open, a write or a call, a failure of one that no one has read yet, a held answer, a `get()`, a `set(fn)` or an open `connect()` link. The lease's own writes do not hold the process. A shell that ticks only when something is due asks `due()`: the lease's next renew, the earliest wait or deadline of 2.4, a failure's second, or the next lookup of find.ts. The client counts its frames, encodes, `lane()` calls and commit objects in a tally that the counted pins read (5.5).

Two printers are options: `fault` for a link's faults (link -1 is a fault of no link), and `print` for what app callbacks throw. The second is the fault printer (`fault.ts`): one line for each place and kind of throw, never the message or a row. It reads the stack of the first 64 throws of a place and kind, then of one in 64, picked by a hash of the count, so a second bug in the same place still shows.

**A failure nobody reads** (`error-shape.2`; [METHODS](../spec/METHODS.md) pick 5; `unread.ts`). Every handle app code gets comes through the client's one `Unread`, whose `given` asks the handle to tell it of an error that no one awaits. It keeps the first 64 for a second each, on the client's ticks, and says those still unread through `say`, the ones alike as one line. An assignment's and a `delete`'s are said at the next tick, since no one can read them. At a done write it costs one closure, some 25 ns *(measured, provisional)*. A server's main thread has one of its own, for its handles and its handlers' (server page 2.9). A deriver's marked write tells its own maker first, so `derive-loop.3`'s line is the only one.

#### Links

One link an address (`links.1`), which carries every resource. The first message each way is `HELLO` (`links.2`): the client's names the project, protocol 1, the role client, no member id or disk id, 16 random bytes, and no code hash or fold version. The server's must name the same project and the role member. These close the link with a named fault (`links.3`): a bad checksum, bytes that do not decode, a message a client is never sent (a second `HELLO`, an `ASK`, a `SUB`, a `CREDIT`), and anything before the server's `HELLO`. `PING` is read and dropped; a client sends none. Ask numbers start at 0 on each link, and an answer is taken only on the link its ask went out on.

### 2.2 Open

`open(name, opts)` is a client when `opts` has no `server`, or `server: false` (`open.1`). On Node `server/open.ts` picks the role and calls this one for a client. Under a test world it first refuses, `unbound` and with no frame, a name the world does not bind (`world.1`); a direct call of the client's own `open` makes no such check.

Refused at issue:

- `bad-name`: a name that is empty, starts with `#`, is too long for a frame, or has no UTF-8 form.
- `config`: both `hosts` and `rendezvous`; an empty list, or an address that is not text, in either; a reading key out of its form or range, or a `hold` that is neither `'all'` nor a size from 1MB (below); a `rows` that is not `true`, `false` or `'grouped'`, or that another open of the name or its log says otherwise (below); any key but those, `server: false`, `linger`, `connect`, `hold` and `rows` (a server's keys and unknown ones alike).

The steps (`open.2`):

1. A link to a seed, in `hosts` order; with no `hosts`, the seeds a directory lists (below).
2. One hint with the resource check. At the client's first open the hint of `#sessions` goes beside it, and the lease's first write (2.7).
3. Once both hints are answered the open resolves: the layout and the leaders are known, and no rows are loaded. With `hold: 'all'` it waits for the rows, and with no answer within `connect.wait` it goes on without a server (both below).

| What comes back | What the open does |
|---|---|
| the link is lost | the next seed after 200 ms (`AGAIN_MS`), for as long as it takes |
| no answer in the resend span (2.4) | the same seed again |
| `retry`, `no-leader`, a not-now code (70 to 89) | the same seed after its retry-after |
| `moved` | the address it names; if that link is lost, the seeds again |
| `wrong-cluster` | the address is dropped and the next tried (`soft-directory.8`); once every `hosts` address is dropped, the open ends `wrong-cluster` |
| any other refusal | the open ends with that code. On `#sessions`' hint, every open that waits does |

A failed open is forgotten, so the next open of the name starts again.

**No server within `connect.wait`** (`open.4`; spec/READS.md pick 19). The wait runs on the client's ticks from the first open of the name that waits, until both hints are answered. When it passes, the client prints one line naming the project and who is missing: each address its hints go to, or the directory that gave none. A server of another project is named sooner: its `HELLO` closes the link, with one line an address, however often it is dialed. Every open that waits resolves, with no layout, and a later open of the name resolves at once. What is asked then waits for the layout: a write is held, and still ends `timeout` after `WRITE_MS` if no copy left (2.4); a `get()`, a `get({ when })`, a link and a `changes()` send nothing, and a handle's `value` throws `not-ready`. Once a server answers, each goes on as if asked then. A root `get()` with no whole held stays `not-held`. The hints go round as before; a refusal that would have ended the open ends with its code what waits and what is asked of the handle after it, and the resource is forgotten.

**`hold: 'all'`** (`open.3`). The open asks for a whole selection on the resource (2.8) at the call, holds it until its handle's `close()`, and resolves once the first picture of every group is folded, however long that takes once a server has answered. With no server within `connect.wait` it resolves as any open does, and the pictures come when they come. `f.data.connect()` and every link share that whole with no `SUB` of their own, and `get()` answers from the store. It is a link with no callback, so it costs the others nothing, holds the process as a link does ([SHELL](../spec/SHELL.md) 2.12), and at its `close()` the whole lingers if another handle of the resource stays open. A stop ends it as it ends any link: before the pictures the open rejects with the code, with no line; after, one fault line says so, and every row is held no more (2.9, "On the root"). `hold` as a size, such as `'200MB'`, keeps closed selections' rows (2.8); the open resolves as any.

**How its rows are kept** ([GROUPED](../spec/GROUPED.md) 2; `opens.ts`). `rows` is `true`, `false` (a stream) or `'grouped'`, and the log's word is the one that counts: the check's answer brings it (`resource-shape.1`). An open may say one too, and then an app that starts with no server asks with it at once; where the log says another the open, or its handle if it went on, ends `config`, naming both. An open that says none and goes on without a server is taken for plain rows. Where the answer says otherwise, each ask and link made of a key ends `config`, unsent, its hint the open that works; a link on the root and a hold name no key, so they go on, and what is asked after that is right. A stream keeps no rows to read, so once it is known `get()`, `connect()`, `set(fn)` and `hold: 'all'` are `no-rows` (`stream-rows.2`), and what waited of them ends so; writes and `changes()` go on.

**A check on every link.** The first `ASK` for a resource on a new link carries the resource check. A check that did not pass, as `retry` from a server whose app has not opened the resource yet, rides the next copy there again. Until one passes there, `wrong-cluster` to an ask with no check is no verdict: the attempt goes again after the not-now wait. A `SUB` never carries one, and goes only on a link where the check was answered: a hint goes first. Told `moved` there, the `SUB` goes to the server it names, as at an `END moved`. A check on a `SUB` would have nothing to answer it, since a resume gets no `SNAP`.

**The handle** is `{ name, data, set, remove, touch, batch, close }`, one an open. `close()` gives true the first time. It answers only this handle's writes and calls in flight, `closed`: outcome `unknown` once a copy left, else `refused`, and their numbers become holes (2.4). The resource ends with its last handle: its selections end, reads in flight reject `closed`, and a later write is `closed` at issue. Links close only with the client's last resource, closed or refused at its open; then `#sessions` is forgotten and the lease stops, and the next open starts as the first did (`open.6`).

**Config.** The one reader of flags, variables and files is `server/config.ts`, never `client/`: a browser's cone names no Node module, so a browser reads its call alone. On Node `hosts` and `server` come from the first of a flag, the call, a variable, then a `fero.opt.ts` file, and in each layer but the call the resource's own name comes first (`--fero.orders.hosts`, `FERO_ORDERS_HOSTS`). A `false` for `server` on any rung keeps the resource a client, and a `true` above it is refused `config`. `FERO_CONFIG=off` gives the call alone. The project is read so too, at the open that starts the process's client ([SHELL](../spec/SHELL.md) 2.12); while that client runs, another project is refused `config` (`config-cascade.3`).

**The reading keys** (spec/READS.md pick 15). `linger: { ms }` is how long a selection with no link stays subscribed (2.8): whole milliseconds from 0 to 60000, 1000 unless given. `connect: { wait }` is how long an open looks before it says who is missing: a Duration from 100 ms to 10 minutes, 10 s unless given; passed, the open goes on without a server (above). Anything else in either is `config`. A resource takes both at its first open; a later open of the name changes neither. On Node each comes from the first of a flag, the call, a variable, then a file, as `hosts` does, the resource's own name first in each layer but the call (`--fero.orders.linger.ms`, `FERO_ORDERS_LINGER_MS`). The names, defaults and ranges are V5-108's, in `opening.ts`: `KEYS`, and `READING`, the one table of both keys that the call and the config reader read.

**Finding** (`find.ts`, [HEAL](../spec/HEAL.md) 2.13). With no `hosts`, a resource's seeds come from a directory: its `rendezvous` addresses (`127.0.0.1:3376` unless given) are dialed in turn as role directory, each link's `HELLO` must name the role directory and no project, and one `LOOKUP` asks for the name. The `LISTING`'s addresses are the seeds, in order. The first lookup goes at once; after a listing of none or a lost link, as one that gave no listing in 5 s is taken to be, the next waits 100 ms, then twice the last, at most 5 s, and never gives up (`soft-directory.10`). A link to a directory closes once no lookup waits on it. A check answered `wrong-cluster`, or naming another id than the first check gave (`soft-directory.13`), drops its address; once every listed one is dropped, the client looks up again. Once a check is answered, the members it names are the seeds, and a lookup goes again only when each has failed since, while they are still tried (`soft-directory.9`). With `hosts`, a hint goes to those then, after 200 ms, if one of them is no member it knows: a server just started names itself alone, and its group may have other members by the time it dies. An attempt's answer whose check names another id is a fault of its link.

Not built yet: a group's incarnation read from an answer, and a link again after `wrong-cluster` (HEAL 2.15).

### 2.3 The lens and a write

`f.data` is a `Proxy` over a frozen path. A step makes a new lens, and sends and keeps nothing (`lens.1`). A call reads its last step as the verb (`lens.2`): `set`, `remove`, `touch`, `get`, `connect`, `changes`, `at`, `call`; any other name is a method call (2.6). Seven names that other code probes for (`then`, `toJSON`, `constructor`, `$$typeof`, `asymmetricMatch`, `nodeType`, `subscribe`) read `undefined` (`lens.3`). `String(lens)` is the resource and its path, dot-joined. `at(...keys)`, on the handle and on every lens, builds the lens the steps build, with no `Proxy` (`lens.4`): a finite number key is its text, a probe name a key like any other, and any other kind, or `__proto__`, is `bad-key` at the call. An assignment is a `set` and `delete` a `remove`; with no handle to give, a refusal at issue throws there.

#### What is checked at issue

A write is checked in full before it takes a number (`write-surface.3`). One that fails sends nothing, takes no number, and its handle rejects with the outcome `refused`. In order:

1. `closed`.
2. The options, the guard, the op, the key and the ttl (2.23 to 2.29).
3. The value's one encode: `unencodable`, `too-large`.
4. The queue: `backpressure`.

**The key.** A row's key is one step, or two with its rows in groups, the room and the row (`record-key.1`), and its first step names its partition and slot. The steps after are the field's. A number step becomes its text (`write-surface.1`). `invalid-key`: an empty step, one of the twelve names every object inherits (`INHERITED`), a number of 2^53 or more in size, and a step `String` cannot read. The names are refused here so that a user meets one code; the kernel's `bad-key` is for clients that do not check. A write on the root is `bad-path`, and its hint names the ways that work (`write-surface.5`).

**The value** is `unencodable` when the codec has no form for it (a bigint, a function, a lens, a `Date`, a `Map`) or when it nests past 60, its path counted. A `Proxy` cannot be told from the plain object it shows, so it is written as that object.

**Once.** The change is encoded once (`write-surface.2`). Each copy is a fresh head and the same bytes.

**Bounds** (`write-surface.4`), both `too-large`:

- One write's records stay under the kernel's batch cut of 1 MiB, reckoned as the kernel reckons it: the change's bytes, `RECORD_MOST` 52, `OP_MORE` 8 for an op, `TTL_MORE` 19 for a ttl or a touch, `TIE_MORE` 1 for a tie. A batch sums its items. A merge counts, a key, `RECORD_MOST`, the row key's and the path's bytes and `KEY_MORE` 1; a push, an item, the same with `INDEX_MOST` 10.
- One ask stays under the frame cap of 4 MiB.

A row's own bound of 64 MiB is not checked here: the client does not see the row. The kernel answers `too-large` to an op or a plain field write that would pass it ([SURFACE.md](../spec/SURFACE.md) 5.16 pick 5).

**The queue** (`write-surface.12`, `admission-credits.4`; [SURFACE.md](../spec/SURFACE.md) 5.19 pick 9). At 512 unanswered writes (`QUEUE_MOST`), or when a write would take their bytes past 64 MiB (`QUEUE_BYTES`), a write is refused `backpressure` with a retry-after of 50 ms. It counts a set, a remove, a touch, an op, a batch or a room write (as one), each write of a `set(fn)`, and a deriver's marked write; those waiting for a grant are among them. It never counts bare marks, the lease's writes, calls, or a server's asks.

**The line** (`srchi-marks.13`; 5.19 pick 12). A marked write is never refused `backpressure`: past the limit it waits in line, unsent, in the order made, in the state `line`. A caller's number is checked at issue, so none below it can be given, but it is kept only as the write leaves the line; a drawn one is drawn then. A bare mark waits behind a lined write of its stream. A freed place goes to the line first. While the line holds a write, a plain write is refused `backpressure` though it would fit, with the text of the limit the line met. The line is short when it holds none: `client.short`, and `whenShort()` resolves then, which a `changes()` reader waits on (2.30).

**Methods only** (`write-surface.14`, `write-surface.15`). A client knows no method of a resource. The server that gets its plain write or its bare mark refuses it `methods-only` where it has methods, and one that gets a call of a name it does not have, `no-such-method`; each brings the names, which the error's hint tells ([METHODS.md](../spec/METHODS.md) picks 14 and 19; `write.ts`'s `refusalOf`).

#### The handle and the answer

A write gives a handle, `PromiseLike`, whose promise is made at the first `then`: a refusal nobody awaits raises no unhandled rejection. `received` and `replicated` read as handles that end `bad-arg`.

It resolves with an `Ack`: `{ key, version, attempt, skipped?, value? }`. When a selection on this client holds the write's partition, a lingering one too (2.8), or is still fetching its picture, the write resolves once that selection's cursor has passed the version, or once the selection ends (`subscribe.25`, `subscribe.26`), so a reader sees its own write. With no such selection it resolves at the answer (`subscribe.24`). No row shows before its commit is folded (`write-surface.10`): there is no optimistic row to roll back.

A version reaches users as text only ([SHAPES](../spec/SHAPES.md) 3.2): `ack.version`, an error's `current`, `c.version`, and back in as `if: { version }`, which is read strictly, else `bad-position`.

#### Errors

Every failure an app sees is a `FeroError` (`error-shape.1`): `code`, `outcome`, `resource`, `key`, `attempt`, `retryAfter`, `current`, `reason`, `cause`, `path` and `hint`, one line that names the next call.

`outcome` is `refused` when the ask did not land, and `unknown` when it may have:

- an answer with a code of block 90;
- a refusal that leaves no record (a not-now code, `wrong-cluster`), told to a later copy when an earlier one may have been taken;
- once a copy has left: `timeout`, `closed`, a call's lost link, and an attempt of a stream's old life (2.4).

The client gives two leader refusals words of their own (`write.ts`, `refusalOf`): a touch's `bad-arg` with no ttl (2.29) and a stream's `no-rows` (SURFACE 5.18), each a detail that names the write and a hint.

Codes of block 140 are fero's own routing and never reach app code, but as a `timeout`'s `cause`.

`attempt` is its stream id in 16 hex digits, a dash and its call id (V5-49).

### 2.4 The session, its streams and the answers

A session is 8 random bytes with bit 63 clear, new at each process life (`client-sessions.2`). For each resource and slot a stream keeps its last number, its open numbers and the numbers it made. Numbers are taken at issue and rise (`stream-numbers.1`).

Each copy works out afresh, at its send:

- **the number before it**: the highest lower number that is not a hole (on a deriver's stream, hole or not), else 0, and 0 at a life's first ask to a slot (`stream-numbers.2`, `stream-numbers.3`);
- **the floor**: the lowest number still open, below which the server may forget (`stream-numbers.9`);
- its copy number, and its time left: a call's deadline less now, or a write's resend span, drawn once a client from 1,000 to 2,000 ms so that clients do not resend together.

#### A stream the caller gives

`client.stream(id, given)` makes a stream of the caller's own id: a deriver's, bit 63 set, or a server run's. With `given` the caller names the numbers, rising: below 2^53 on a plain stream, up to 2^64 on a deriver's. Without it the stream numbers itself. No lease covers it. A client holds an id once: a second stream of a held id is a `RangeError`.

`newLife(id)` ends the old life's open attempts with the code `unknown` and forgets their numbers, so they leave no holes. A deriver keeps its id across lives, so its call ids go on, and no two attempts share a text.

#### What each answer does

Only the latest copy's answer counts (`client-sessions.1`).

| Answer | A write | A call |
|---|---|---|
| `done` | resolves; with no leader known, the server that answered is asked who leads, by a hint on its link, as it may have passed the copy on | the same |
| `done`, skipped | resolves with `skipped` and no version | resolves |
| `gap` | goes again after 1 ms (`GAP_MS`), after every lower open write of the stream and slot, in order (`stream-numbers.6`); behind a call it waits for (below), with it | goes again alone; the same behind a call |
| `retry` | goes again after the wait below; also for a write behind its writer's own live call (`stream-numbers.16`) | the same, but behind no call (V5-112) |
| `no-leader` | the same, to the member after the one that answered (`route-smart.2`) | the same |
| `moved` | the leader is the address named (`route-smart.1`), and it goes at once, but on the line | the same |
| `unknown` | goes again with the same number, after the wait below | final, a hole (`stream-numbers.14`); with `retry`, asked anew after the same wait (2.6) |
| any other refusal | rejects; a hole if it left no record | the same |
| link lost | goes again at once, to the next guess | `unknown`, a hole; with `retry`, asked anew at once |

An answer that the ask cannot get is a link fault: `end`, `stale-attempt` or `empty`, a write's `done` with neither a version nor `skipped`, a mark's `done` with a version. Answers to different asks come in no promised order (V5-61): they are matched by session, stream and number.

#### The wait after not now

- A copy told `retry` or `no-leader` waits its retry-after when that is above 0. The kernel gives none, so it waits 50 ms (`NOT_NOW_MS`), one Raft tick.
- That wait ends at once when a check's answer or a `moved` names another leader for the group than the one held, the answering copy included. A retry-after above 0 is waited in full, and a root call has no group, so it waits too.
- Without the wait, a group with no leader was sent hundreds of copies of one write.
- **Behind a call.** A write is refused `retry` while the run of a call before it, of its stream and to its partition, is live (`stream-numbers.16`), and each ask behind that one meets `gap`. No time ends that, only the call's end, so none of them goes on a clock: they go when the call ends, a write with the writes after it, and a call alone, since what follows it would wait for it in turn. Each ask still goes once at once, as the run may be over when it gets there. A call behind a call is taken at once, and its server runs the two one after the other (V5-112).
- On the line (2.15) the wait is `lineWait`, 50 ms on the live shell. It covers `retry`, `no-leader`, `moved` and `unknown`, and `resend()` ends it, which the main thread calls when it hears that a leader moved. A hint told `retry`, `no-leader` or `moved` there waits as long, as for a resource that another server of a shared root holds; `resend()` leaves its wait. Every other answer sends a line copy again at once.

#### The wait after `unknown`

A write told `unknown` waits the same 50 ms and goes again with the same number: if an earlier copy was taken, the stream's table answers this one (`stream-numbers.7`, `stream-numbers.8`).

#### Resends and deadlines

- A write that left and has no answer goes again after the resend span. A call that left never does.
- A failed dial waits 200 ms (`AGAIN_MS`), and while a link dials an attempt waits with no copy made.
- A write that never left within 10 s (`WRITE_MS`) ends `timeout`, outcome `refused` (`admission-credits.2`), one in line or waiting for its grant too. One that left ends only at a definite answer, `lapsed` among them, or at `close()`.
- A write with a `timeout` has that in place of the 10 s ([SURFACE](../spec/SURFACE.md) 5.10 pick 12). Past it once a copy left, its handle alone ends, `timeout`, outcome `unknown` (`error-shape.3`): the attempt stays open and is asked till it has its answer, which then ends nothing the app holds.

#### A server that says nothing

A server that is frozen, or whose machine left the network without a word, keeps its socket open, so nothing fails. The client ends such a link itself (`link-pings.5`; `silence.ts`).

- **What waits.** A link waits while it is up with no `HELLO` read, while an ask on it has no answer, or while a subscription is on it. One that nothing waits on is left alone. Any byte read is a sign of life (`link-pings.2`), a part of a frame too, so a large frame on a slow line keeps its link.
- **The question.** A link that waits and has read nothing for 1 s, or for 5 s when no ask went out on it since the last question, sends one `PING`. The server's Node answers a client's `PING` with one of its own, whatever its groups do.
- **The end.** With nothing read for 2 s more, the patience, the link is lost: the client closes it, and all that was on it goes on as after any lost link (the table above; 2.8). A link that is up and gives no `HELLO` within the patience ends the same way. So an app that writes to a frozen leader is with another server 3 s later, when the others have elected one.
- **A line that is slow, and no more.** When an address whose last link ended so gives its `HELLO`, the patience was too short: it doubles, up to 32 s, and halves again with each minute that no such `HELLO` comes. So a line that needs 10 s for one answer ends with a link that stays.
- **A client that slept.** A program that was stopped or busy finds its times long past, with the answers unread in its sockets. So a link ends at the second tick that finds it past its time: between two ticks the sockets are read.

The live client alone does this (`live.ts` gives it the times). In a test world no server is silent but by the world's own doing, and the server's line is no socket.

The four times are fixed for now. By V5-93's rule the 5 s is a key's candidate, since its right value is the app's: a quiet page finds a frozen server later when it is longer, and costs its server less, one small frame each way a time. Its name is the owner's (SURFACE 7.3).

#### The grant

A group's leader hands its grant with each answer to a write ([SURFACE.md](../spec/SURFACE.md) 5.19 picks 7, 8 and 11). The client keeps at most that many writes out to the group (`admission-credits.1`): 256 (`GRANT_FIRST`) until a server hands one, then the last handed, read from any answer that carries one, until the resource ends at its last handle. An app's write and a marked one hold a place from their first copy, or from the freed place that lets them go if they waited for one, to their end; a call, a bare mark and the lease's writes take none. Off the server's line only: a server's own writes have no limit. Past the grant a write waits in the state `grant`, unsent, as a tied write waits in `lease`, and so does each later attempt of its stream, resource and slot, so none meets `gap`. An end, or a higher grant, lets the oldest waiting go; a lower grant recalls none.

#### Holes

A hole is a number the server will never have, so the next copy's "number before" passes over it. These make one:

- a refusal of copy 0 (`client-sessions.7`, the writer's half);
- a not-now code (70 to 89) or `wrong-cluster`, on any copy: the leader gives it before it reads the stream's table, and logs nothing;
- `methods-only`, on any copy: the server that receives the write gives it, and logs nothing ([METHODS](../spec/METHODS.md) pick 19);
- a call's `too-large`, on any copy: no batch can hold its record, so the leader logs none ([SHELL](../spec/SHELL.md) 2.6);
- a call's `unknown`, its deadline or its lost link;
- an attempt that never left, and one answered `closed`.

A hole that turns out to be in the log does no harm: it only lowers the next ask's number before.

A deriver's stream passes over none. A write of its that left no record will be made again, by the next life, under the same number; a later one that landed first would raise the mark over it, and the write made again would read as a repeat and be lost. So the later ones name it, meet `gap`, and end with the life.

#### Routing

A slot's group comes from the hint's layout. Its leader comes from the check in the hint, then from later checks and from `moved`; with none known, the members in turn. A root call goes to any link that is up to a server that answered the resource's check, else to a member's, else to the seeds in turn. One told `moved` by a server that lost the table goes to the address named, and one told `no-leader` to the member after ([DISK](../spec/DISK.md) 2.6); when that link does not come up, to any again.

### 2.5 Writer time

A client stamps nothing; the leader stamps each batch (`writer-time.3`). A run in a `DELTA` carries its batch's time as a step from the run before, the first from 1970 (`subscribe.41`), and the client puts it on the commit object. The client's own timers run on the monotonic clock. `fero.now()` and new ids come from `world.ts`: the wall clock and random bytes on a live client, the world's clock and seeded bytes under a test world (`world.2`).

### 2.6 One method call

A name on a lens that is not one of its verbs is a method call: an `ASK` of kind 2. On a path it goes to its slot's leader, numbered in the session's stream. On the root it goes to any linked server, with 0 in the numbers' fields (`methods.1`). `lens.call(name, arg, opts)` is the call `lens.name(arg, opts)`, for a name held in a variable (`methods.4`); a name that is not text, or is empty, is `bad-arg`.

A call goes again only after an answer that says it was not taken (`retry`, `no-leader`, `moved`, `gap`), since a second copy could run it twice.

**Its options**, after its argument ([METHODS.md](../spec/METHODS.md) pick 4), are a plain object of `timeout` and `retry: true`. Anything else in it is `bad-arg`, `once` too, which is not built yet: dropping it in silence would let a call meant once run twice. Its name and its place are its server's to judge (METHODS pick 14).

**`retry: true`** (`methods.11`, `methods.13`): a call lost with its server or its link is asked anew until its deadline. That is a new ask, of the session as it is then, with a new number and call id; the lost number is a hole, and the one handle ends with the last ask. The method may then run twice. An answer that says how the call went (`threw`, any refusal) ends it, as without `retry`; after a lost ask its outcome is `unknown` whatever the code, since the lost one may have run.

**Its deadline** is its `timeout`, a Duration from 1 ms to 24 h, or 10 s (`CALL_MS`; `error-shape.3`). Past it the call ends `timeout`: outcome `refused` when no copy left, else `unknown`, with `cause` the last answer's code, or `unknown` when none came. Its number becomes a hole. A call whose every copy was answered "not taken" still ends with the outcome `unknown`, wider than the truth (7.2 item 12).

**The call id.** Every write, mark and call takes its stream's next call id at issue, from 1 a life, and every copy carries it. A hint has 0. A method gets it as its idempotency key.

### 2.7 The session's lease and a lapse

A client holds its session by a row in `#sessions`: the key is the session id in 16 hex digits, the value a count, 0 at the register and n at the n-th renew, so each renew changes the row's version. The leader's half is the server page's ([2.12](../server/DESIGN.md)).

- **Register**: a plain write at the client's first open. No other write waits for it, so writes may commit before the lease does.
- **Renew**: every span, a third of `session.ms`, after the last `done`, guarded by that `done`'s version, one out at a time (`presence-rows.1`). `session.ms` is 10,000 (`SESSION_MS`) and is no option of the client's (V5-61): each server ends leases at its own span, and a client's own value would only end sessions early.
- A `done` that came more than a span after its renew was made is followed by the next at once. The lease counts from the time the log gives the renew, and that may be long past: a leader that lost its majority logged it, and the next leader committed it after the outage. That leader ends leases a second after its gain (`presence-rows.3`).
- A renew that ends in any other way than `done` or `conflict` goes again a span later, with the next count and the same guard; one that ended `timeout`, never sent in 10 s, goes again at the next tick, so that one is always on its way while no server is there.
- A session is registered once. When a register ends without `done`, the next one, at the time a renew would go again, is a new session's.

**A lapse** is a renew told `conflict` (`presence-rows.2`): the row was removed; or any attempt of the session now told `lapsed`, which may come up to a span sooner. The client makes a new session at once and registers it; new writes go on it. The old session's open attempts go on under their own stream and numbers, each to its group's own answer, `done` or `lapsed` (`client-sessions.5`, `client-sessions.9`). `lapsed` is final and means the write never landed, so an app can write again. The old stream is let go with its last open attempt.

**A clean end** is the client's last `close()`, or its process's `exit`: a program that ran out, a `process.exit()`, an error nothing catches, Ctrl-C or `SIGTERM` ([SHELL](../spec/SHELL.md) 2.12). The client removes its lease row, so its session ends as at a lapse and its tied rows go at once. It sends one copy, once the register is `done` and only on a link that is up, then closes its links; it waits for no answer, so an end is held up by nothing. A copy that does not land leaves the lease to lapse, as after a hard kill or a lost network. What is in flight is told `closed` first, as at any last `close()`, and one that meets the session's end at its group never lands (`client-sessions.5`).

On the line there is no lease unless its maker asks (`lease: true`), as a server life's main thread does.

**A tied write** (`while: 'session'`; [SURFACE](../spec/SURFACE.md) 5.17) ties its row to the session, so the row goes at the session's lapse. A whole row's set takes it, plain or an op, and so does a batch's row item. A field write or item is `field-ttl`; a remove, `set(fn)`, a touch, a merge, a room write, a marked write, a caller's stream, a handler and a client with no lease are `bad-arg`, since no lease covers what they ride. A tied write waits in the state `lease` until its session's register is `done` (`presence-rows.5`, the writer's half), and so does any later attempt of its stream, resource and slot, so the numbers still go in the order made and none meets `gap` behind it. When the session moves on, at a lapse or a span after a register with no `done`, a tied write with no copy sent yet goes under the new session: a new number and the new session's next call id, its old number a hole, and it waits for the new register. Each attempt with no copy sent made after it in its resource and slot goes with it, in the order made, so none lands before it; one made before it stays. A tied write with a copy out goes on under its own session, to `done` or `lapsed`. Past 10 s unsent, it ends `timeout` as any write.

### 2.8 The live link: the client's half

Every `connect` on the same whole resource, or on the same partition, shares one selection, by a count of links (`hold.1`). The last `disconnect` ends it with an `END` (`subscribe.27`) `linger.ms` later, by the client's ticks, so `due()` names it, and the rows no other selection holds go then (`share.2`; spec/READS.md pick 16). A link made in that time takes the selection back with no trip, its picture the rows kept, and the selection lingers again after its next last link. Where the selection is behind the floor ("Never behind", below), it waits as a new one does, so no link shows a row older than one seen here: a whole, and a partition that reads its rows, until their `DELTA`s get there; a partition with its own `SUB`, which carries its row's records alone, for a fresh picture. One that was going again, after a lost link or an `END`, still goes to another server with its cursor first (`subscribe.18`, `.20`), and takes the fresh picture there, both `SUB`s in one drain. A lingering selection is not held on purpose: `get()` never answers from it, a root `get()` is `not-held`, and no link watches. `close()` ends it at once, and so does a stop. With `linger.ms` 0 the `END` goes at once. A `connect` after the `END` takes a fresh picture, but under a hold as a size:

**A hold as a size** (`share.3`; spec/READS.md pick 17; `kept.ts`). While a handle whose open gave `hold: '200MB'` is open, a selection's rows leave the store with its `END` as ever, and are kept beside it with the place they were good at. No read is served from them: a `get()` makes its trip, and a root `get()` is `not-held`. The next link on the selection takes them back into the store, and its `SUB`'s cursor is their place, so the server sends what came since, or a picture where it cannot, folded as one change. It is ready at once with the kept rows as its picture, however old they are. A `get()` is not answered from them yet: the `SUB` asks for the server's word (SHAPES 7.6 field 3 bit 2), an empty `DELTA` once it has sent all it holds past the place, and until it, or a picture, is in, a row's `get()` makes its trip and a root `get()` waits, for every group's; so does the value a `get({ when })` tests. From then on they are held as any link's rows are. A `SUB` that goes again before its word asks for it again. Never behind the floor: there a whole waits for its `DELTA`s as one taken back inside its linger does, and a partition's kept row is dropped for a fresh picture; so is one that a live whole covers. Beside a whole taken back, a partition ahead of it leaves its own row, as at a whole's picture ("The handover").

The size counts `data`'s bytes a row (`bytesPerRow`, `data-store.9`) times the rows, counted once, as the selection ends: a whole's over its store, a partition's over its own rows. The sum is kept, not walked. Past the size the selection whose last link ended first goes first; one past the size alone is not kept and pushes none out. One with no row, not ready yet or stopped is not kept. With several opens of one resource, the largest size of the handles still open counts, and the resource's last `close()` lets all of them go.

| Selection | Its `SUB`s |
|---|---|
| whole | one a group, whole (selector 1), state mode (`selection.1`) |
| partition | one for its slot (selector 2); none while the whole's picture of its group is in (`selection.4`) |

A selection's first `SUB` has an empty cursor. A later one, and a partition's first after a whole that covered it, has the place it holds.

A `SUB` goes to a member of the group, the members turned by the session id so that clients spread, a linked one first, and never to one it left until it has left them all. `SUB` numbers rise from 1 a link, since 0 names the link, and are never used again. A late frame for a number let go is dropped; one for 0 or a number never named is a link fault.

#### A picture

Its parts are counted as they come, so that a long picture is told from silence, and kept until the last. Then they go in as one change, but for a whole's first, whose rows no link sees yet: 1,024 at a time, so that no second copy of them is made (`subscribe.10`, `subscribe.11`, `subscribe.12`, `subscribe.13`, `subscribe.37`): held rows of its slots that it lacks go, rows whose version differs are put, and each slot takes its place. A part out of order, or a slot or key that is not the subscription's, closes the link.

**On a live subscription** a fresh picture comes on its own number, a skip's ([SURFACE.md](../spec/SURFACE.md) 5.19 pick 5, `subscribe.34`), and folds as any, so the app sees one change a row. The subscription stays live; its last run's writer time is kept, so the next `DELTA`'s time counts from the last run sent on that number. A `DELTA` between a picture's parts closes the link.

**Never behind.** The client keeps the highest position it has seen in each slot, its floor (`positions.2`), and never shows a picture behind it. A whole that is not ready takes such a picture and is ready only once `DELTA`s bring it to the floor. Any other subscription drops it and goes to another member.

A whole is ready when every group's picture is in and the floors are reached. A picture names the slots something was written to; any other slot of the group stands at 0. A partition is ready at its own picture, or, when it reads a covering whole's rows, once the whole is at the floor held when it began.

#### A `DELTA`

For each record, against its slot's cursor (`selection.3`):

- On a whole's link: at or below the cursor, dropped; the next, taken once (`subscribe.14`, `subscribe.15`), and the cursor moves by one (`subscribe.16`); past the next, a gap.
- On a partition's link the server sends only the partition's records, so they skip sequences: one past the cursor and at or below the slot's listed sequence is taken, and the cursor then moves to the listed sequence (V5-61).
- On a whole's link, a slot still behind its listed sequence once the whole `DELTA` is read is a gap too.
- A refusal (kind 1) and a bare mark (kind 2) move the cursor only. A bare mark on a partition's link is a link fault.
- An expiry (kind 3) removes the row.
- A kind the client does not know and may skip: on a partition's link it moves the cursor only; on a whole's its slot cannot be read (7.2 item 13), so the client asks the same server for a fresh picture at once.
- A kind or a value it must understand and does not (`subscribe.42`): it asks again once with an empty cursor, and one in that fresh picture stops the subscription.

#### How a subscription ends

| End | What the client does |
|---|---|
| `retry`, `backpressure`, a gap, a lost link | leaves that server (`subscribe.18`) and, after 200 ms, subscribes at another member with its cursor (`subscribe.20`) |
| `moved`, or its check told `moved` | the same, at the address it names |
| `end`, `bad-cursor`, `expired` (`subscribe.22`), `redeployed`, `view-too-big`; a refused check; a version past 2^53; a number step in a key | stops: its selection's links end with the code, or `ended` with none |

A cursor is each slot's position as the server gave it, never a count of what came (`selection.2`). A lost link is never read as `expired` (`subscribe.21`). A stop ends its selection's links for its reason: `closed`, and `ready` if the picture had not come, reject with the code, or with `ended` for a stop with no code of its own (`connect.8`; V5-108 item 4), and its named fault line is printed once, where some link never had `closed` read (`connect.7`). With its last link the selection ends at once, with no linger: `END` on its other subscriptions, the rows no one holds let go, what a whole covered subscribed again (`selection.5`). A later `connect` is a new selection.

#### The link's credit

[SURFACE.md](../spec/SURFACE.md) 5.19 picks 1 and 6. A link's first `CREDIT`, put just before its first `SUB`, is its window, W: 2 MiB (`WINDOW`, `flow`'s `FRAME_BUDGET`), fixed (`subscribe.33`). A link that carries no `SUB`, as the line's or a directory's, sends none. Each of `flow`'s messages (`SNAP`, `DELTA`, `END`) counts from its verb to its end. Its bytes are freed once its frame's fold has returned, the sinks it called included (`subscribe.17`), and a late one is freed as it is dropped, so a sub that left a server leaves no credit there (`subscribe.19`). The link keeps one count (`freed`), with no allocation a message. It puts a `CREDIT` of that count, last in its frame, at a drain once the count reaches a quarter of W (`CREDIT_AT`), a drain from inside a sink too, of what was freed before it, and at the drain a tick asks for when it finds the count unchanged since the tick before, so a link that goes quiet frees all within two ticks, and a busy one sends one a quarter of W, not one a frame; a link that put no window sends none, so `subscribe.33` off sends no `CREDIT` at all. A link that ends takes its count with it; a new link, to the same address too, starts with its window. The server paces the link by it: its link thread keeps the count and holds `flow`'s frames past W (pick 2); Node passes over a `CREDIT`.

#### The handover

A partition and the whole of its resource never hold a row twice (`selection.4`, `selection.5`).

- As the whole's picture of its group comes, a partition with a `SUB` of its own sends `END` and reads the whole's rows.
- Where the picture is behind the partition, the partition's row stays, with its own place, and the whole passes over that row's records up to there. The whole's floor is at or past that place, so it is ready only once it is there: no row it shows is newer than its cursor. The partition stays as it is meanwhile, and its cursor names its row's place.
- The whole ends or stops: a ready partition that it covered subscribes from its row's place, which is the whole's for its slot unless its row is ahead; one not ready takes a fresh picture.

### 2.9 The fold, the commit object, the callback and `get()`

A client has one `data` Runtime and one store a resource (`whole-hold.1`), which only `fold.ts` writes. With its rows in groups the store is `data`'s source of two levels (`data-store.6`): `data.ts` holds both kinds behind one interface, so nothing else asks which it is but where a room differs from a row. The store is made at the resource's first read, when its word is known or taken for plain. Rows are read by reference (`data-store.5`) and versions from the version column (`data-store.2`). `data.ts` reads a row with `rowOf(target, key)`, which makes no lens and no node. A row is frozen deeply when it is first handed out, but a byte array in it cannot be (7.2 item 15). Rows that no selection holds go as one change. `tools/data.mjs` links `data` at its pin.

**The fold.** Each run is one `lane()` call, with its versions as numbers, epoch × 2^47 + sequence (`data-lane.2`): exact below epoch 64, and one past 2^53 stops the subscription. A throw from `data` goes to the fault printer and the fold goes on (`fold-all.1`, `fold-all.4`). A run that changes no row makes no commit.

**The commit object** `c` is one a selection a commit, shared by its links (`commit-object.1`, `commit-object.2`): `first`, `diff`, `time`, `version`, `cursor`. `diff` has one entry a changed row: `type`, `key`, `partition`, `row`, `prev` and `version` (`data-sink.4`; none for a remove that a picture makes). `c.version` is the row's version on a partition's link, a room's the version of its last change there, absent on a whole. It and `c.cursor` are getters on the prototype, made at the first read (`connect.9`), so a spread or `JSON` leaves them out and nobody pays for a text nobody reads. `c.recs()` gives the commit's records as the log holds them, read from the frame, each frozen; on a first commit or a skip's picture, each row put as a whole-row set and each row gone as a remove (V5-103). `c.text()` is their JSON text, and `unencodable` where a value holds bytes. Each is made once, at its first call (`commit-object.4`). Where keys have two steps, a row's link and a field's link are handed the commit cut to their row, one object for the links of a row (`commit-object.3`), its `version` the row's own; a commit that leaves their row alone does not call them.

**`connect(fn?, opts?)`** throws its refusals at issue: `()`, `(fn)`, `(opts)` or `(fn, opts)`, `fn` a function that is no lens (`connect.6`), `opts` a plain object of `signal` and `until`; `from`, `at` and `once` are `bad-arg` with a hint naming the word for each. The link's own first commit comes in a microtask, once `connect()` has returned and the selection is ready (`link-ends.4`); then `fn(value, c)` at every commit (`connect.3`). Which commits it is called for is the state rule's, one function in [fold.ts](src/fold.ts), `moved` (`state-rule.1`; SURFACE 5.21 pick 11), which `get({ when })` and the loop ask too: a write at or below the lens calls it, a write above it only when the lens's value is another by `Object.is` (a new object is), a write beside it never. Data keeps a subtree no write touched as the same object, so that is one `Object.is` (`state-rule.2`); a row's or the root's link is called at every commit that reaches it. A callback that throws costs one line of the fault printer (`fault.1`). A callback may end its own selection; later runs of that message are then not folded.

The handle has:

- `value` and `cursor`, which throw `not-ready` before the first picture (`connect.2`). On the root, and on a room, `value` is the link's own live view, made at its first read; in groups the root's gives a view for each room. After the link's end `value` throws `ended`, and so does a read through its view taken before: at the end each trap of the view is shadowed by one that throws, so a live read tests nothing for it (`link-ends.7`; spec/READS.md pick 13). A row taken from either stays the app's. `cursor` still says the place the link ended at.
- `ready`, which resolves behind the callback's first call, so code that waited for it finds what the callback wrote. Every link's first step, with a callback or none, comes a microtask after `connect()` returned, held here or not, so a link that ends in that turn, or before its picture, rejects it: `aborted` at an end by the app, any of them (`connect.10`; SURFACE 7.3 item 47's lean), else with the reason.
- `closed`, which resolves when the app ends the link (`disconnect()`, its signal, its `until`, its resource's `close()`) and rejects with the reason at any other end (`connect.8`): a stop's code, or a name into an array's `bad-path`. Each promise is made when first read, with a quiet handler, so no rejection is ever unhandled; an end for a reason with `closed` never read prints one fault line (`connect.7`), one a stop however many links it ends.
- a bound `disconnect`, safe twice, which holds the handle.
- no `then` (`connect.5`).

**A loop over the handle** (`connect.4`; spec/READS.md pick 9): `for await (const [value, c] of lens.connect())`. The loop is the link's callback. Each call hands it the value and the commit, and it keeps the newest value and the changes since its last turn: one commit as it came, with no copy, or past one, a row's first entry and its last, merged when the turn is made (the first `prev` and the last row; an add then a remove leave none). So a slow loop holds one entry a changed row and skips to the newest. A turn comes for changes, and on a field for a value not `Object.is` the last turn's (`moved`); the first is the picture, on a handle whose picture came before the loop began too. A turn waited for is made a microtask after the call, so the commits one frame folds make one turn. Its `c` has `first`, `diff` and the last commit's `time`, `version` and `cursor`, and no `recs()` or `text()` (API 3.10). One loop a handle: a second, or a loop over a handle made with a callback, is `bad-path`. `break`, `return()` or a throw in the loop ends the link by the app. An end by the app ends the loop; an end for a reason rejects its next turn with it, once, and prints no line, since the loop reads it.

**The line in development** (`link-ends.6`; spec/READS.md pick 14). A link holds its handle only while `ready` waits. `connect()` puts the handle of a link with no signal and no `until` into the client's registry (`collected` in [world.ts](src/world.ts), null under a world), and the link's end takes it out. A handle collected before that gives one line with the path, and the link runs on. A loop over the link gives none, and its bound `disconnect` holds the handle. The registry is made only when the client's maker says `development`, which on Node is `developing()` in [config.ts](../server/config.ts) (V5-108 item 2); the command line's client has none.

**How a link ends** ([ends.ts](src/ends.ts); spec/READS.md pick 12). A link ends at the first of `disconnect()`, its `signal`, its `until`'s close and its resource's `close()`. Each end runs once, however often it comes, and drops the other ends' listeners (`link-ends.2`). A signal carries one `abort` listener however many reads name it, links, readers and waiting `get()`s alike: a map from the signal to its set of ends, the listener dropped with the last (`link-ends.5`); an `until` target carries one close listener so. `until` takes, by shape, a Node socket, stream or response (`once` and `destroyed`), a `ws` socket (`once` and a number `readyState`) or a WebSocket (`close`, `readyState`, `onclose` and `addEventListener`); an HTTP request, which has a `method` as text, and anything else are `bad-target` at the call (`link-ends.3`). A signal already aborted, or a target closed or closing, ends the link at once, with nothing sent. A signal's join costs 0.08 to 0.18 µs and its leave 0.02 to 0.06 µs, at 1,000 and at 10,000 reads on it (recorded, not a bar).

**`get()`** answers from the store, with no trip, when a selection holds the row and is at the floor (`get.2`). Else it is one `SUB` of selector 3 with the floor as its cursor, and the client keeps nothing of it (`get.1`, `subscribe.28`). A room's `get()` gives a frozen object of its rows, or `undefined` with none; a row's in a room reads the room, since the selector names a partition, and keeps that row. A lost link, `retry`, `backpressure`, `moved` and an `end` before its picture send it to another member after 200 ms; any other code rejects it, outcome `refused`. A stop that has no wire code, such as a value the client must understand and does not, rejects `ended` until SHAPES question 33 gives it a name.

A read that steps into an array by a name, not an index's text (`'01'`, `'-1'` and `'length'` are names), is `bad-path` (`lens.6`): `get()` rejects with it, and a link ends with it, its `ready` and `closed` rejecting, at its picture or at the first commit that makes it so; `value` throws it. A step past an array's end reads `undefined`. A log reader below a row reads such a name as a field.

`get({ version: true })` on a row's or a field's lens gives a frozen `{ value, version }`, or `undefined` with no row (`get.3`). On a room it is `bad-arg`: each row has its own. On the root the version is the resource's place, the text `c.cursor` gives (V5-110). Two row version texts compare with `<` only inside one partition.

`get({ fresh: true })` always makes the trip, a held row's too (`get.3`; spec/READS.md picks 2 to 6). Its `SUB` has flag bit 0 and goes where an attempt of its group goes (2.4, "Routing"): to the leader, else to the next member in turn. The leader answers once its copy holds every write answered before the `SUB` came. `moved`, `retry` and a lost link send it on as they do a plain read, and teach the routes, so the next one goes to the right server. With `version` it gives both. On the root it is `bad-arg`: there is no one leader to ask.

**Its options** have one reader, `getArgs` in [get.ts](src/get.ts) (spec/READS.md pick 7): nothing, or a plain object of enumerable data properties named `version`, `fresh`, `when`, `signal` and `timeout`, each left out, `undefined` or its one form: `version: true`; `when` a function; `signal` an `AbortSignal`; `timeout` a Duration, read as a `ttl` is. `when` beside `version` or `fresh` is `bad-arg`, and so is anything else. A signal that has aborted rejects `aborted` at the call, with nothing sent; one that aborts later, or a timeout that passes, ends a read that waits (its `SUB`, or a root read's wait for the floor) and rejects `aborted`. A timeout is a deadline on the client's ticks, so `due()` names it.

**`get({ when: test })`** (`get.4`; pick 8) is a link on the lens, so it shares a selection's `SUB` with the links there. Its callback calls the test where the state rule gives the lens a change (2.9's `connect`): at the picture, then never for a write beside the lens. Where the link is behind the floor (M-mono), it tests a plain `get()`'s answer in the value's place, a trip, so a value older than one this client has seen never passes. The first truthy answer resolves with that value (on the root, its rows once, as `get()` gives them) and lets go, as a last `disconnect()` does. A test that throws rejects with its throw, and prints nothing. Its signal and its timeout reject `aborted`, a `close()` rejects `closed`, and a name into an array `bad-path`. A group that cannot be reached keeps it waiting.

**On the root**, `get()` gives a plain frozen object of every row, from a whole that a link or an open's `hold: 'all'` holds, once each group's picture is in and it is at the floor in every slot. Until then it waits: a group that is down keeps it waiting, and it never answers from the groups that came (`selection.6`). With no whole held it is refused `not-held`, and so is one that waits when a stop ends the whole; the hint names `connect()` and `hold: 'all'`. Whether it should scan instead is the owner's (7.3 item 6).

### 2.10 The server's half: `flow`

`flow` sends each group's committed batches to its subscribers: a picture and `DELTA`s to a remote link (state mode), whole batches to the server's local link (log mode). Node feeds it and puts its frames after its own messages.

**The door.** `Links::new(dials)`, `group(no, opts)`, `step(input, effects)` and `seal(effects)`; `picture(link, sub)` for Node's walk, `batch(at)` for a log reader's bytes, `counts()` for tests.

| Input | Says |
|---|---|
| `Loaded` | the group's fold is loaded, with each slot's sequence. After a restart it comes once every replayed entry has been given as `Applied` |
| `Applied` | one applied entry, an empty one too, with the mark of its strict read |
| `Sub`, `End` | a subscriber came, or ended |
| `LogFrom`, `Past` | the log's start and an entry of it, for a reader below the ring |
| `Sent` | the network took so many of `flow`'s bytes |
| `Down` | a link is gone |

Its effects are `Frame` and `Close` (from `seal` alone), `Batch` and `Past` (up to a log reader), `Ended`, `NeedPicture`, `NeedLog` and `Fault`, whose cause is either bytes that do not read or an index skipped.

| Dial | Default | Bounds |
|---|---|---|
| `RING_CAP` | 4 MiB | a group's ring |
| `QUEUE_CAP` | 8 MiB | what one link holds |
| `PART_CAP` | 1 MiB | a picture's part |
| `FRAME_BUDGET` | 2 MiB | a frame of `flow`'s |
| `PAST_CAP` | 1 MiB | the log Node feeds a step |

All five are the builder's guesses (7.2 item 1). The ring counts its entries' bytes and a fixed charge for each entry (`ENTRY_COST` 256), slot touched (`TOUCHED_COST` 16) and part (`PART_COST` 160). The charges are fixed so that every machine's ring drops the same batches, which a replay needs.

#### Taking a `SUB`

Checked in this order:

1. A link past its cap takes none. A number still live is dropped.
2. An unknown group: `END retry`.
3. Another resource, a mode that is not the link's (the local link takes log mode but not selector 4; a remote one, state mode or selector 4), or an epoch past 0: `bad-cursor`.
4. The group's fold is not loaded, or it faulted: `retry` (`subscribe.1`, `subscribe.4`).
5. A slot or partition that is not the group's: `bad-cursor`.
6. The fold is behind the cursor: `retry`, so the reader finds a copy that is not (`subscribe.2`, `subscribe.5`, `subscribe.7`). A slot that a cursor leaves out reads as sequence 0.

Then it joins. In state mode a one-time read, an empty cursor, or a cursor below the ring's floor in some slot gets a picture; any other starts at the first batch with a record past its cursor. In log mode an empty cursor joins at the ring's end, from now on; one at or past the last change the ring dropped in every slot starts in the ring, since a dropped outcome or bare mark is nothing missed; one below it reads the log.

#### Reading the log below the ring

Only the local link does this, for a deriver. `NeedLog` names `to`, the ring's first entry. Node gives `LogFrom` (the log's first kept index and each slot's last change below it), then `Past` for every index up to `to`, empty entries too.

- A cursor below a change that was cut: `END expired`, with those places. An outcome or a bare mark under the cut is no change, so a reader past the changes goes on: from the log's start, or from the ring when the log starts past `to`.
- From the first batch with a record past the cursor, each goes up whole and in order (`subscribe.6`).
- An index already fed is passed over, and so is a repeated `LogFrom` that starts at or below the next index. An index past the next, or a `Past` before `LogFrom`: `retry`. An entry that does not read: `retry` and a `Fault`, and the group is served on.
- When the ring drops a batch meanwhile, `to` rises and `NeedLog` comes again. At `to` the reader joins the ring.

Not built yet: the live server reads no log for `flow`, so there a local reader below the ring waits and gets nothing ([the server page](../server/DESIGN.md) 2.11). Only the world and the tests feed one.

`Applied` must come for every index in order. A skipped one is Node's own fault, and the group serves no more. Not built yet: an input that says a copy installed a snapshot and so skipped indexes (7.2 item 19).

#### The ring and the runs

- One walk of an applied batch finds the slots it touched (`positions.1`). Every subscriber gets the same records' bytes, made once (`subscribe.32`), with its own count and time step. A batch that touches no slot makes no `DELTA` but goes to log readers.
- A remote subscriber is a place in the ring and costs its link nothing until its runs are framed. When the ring drops a batch that a subscriber is still owed, the batch moves to that subscriber's queue and counts there.
- **A partition's link** gets only the records whose row key's first step is its partition, in bytes and in kind (the text "5" is not the number 5). A partition's part of a batch is copied once, whatever its subscribers, and counts in the ring's cap. A bare mark is in no partition's run, but the slot's last sequence still counts it.

#### The queue and the seal

`seal` makes one frame a remote link a round. A subscription's own messages go before its runs, and subscriptions take turns, so a busy one does not starve the rest. Runs are framed while the frame budget and the link's cap have room. After its last run a live link that resumed and asked for the word gets it, once: a `DELTA` of nothing (SHAPES 7.6; V5-116). A picture in its place says as much, so none follows one.

**One `DELTA` for a place.** In a seal, subscriptions that would get the same `DELTA` but for its sub number share it: the same group, the same part (the whole, or one partition), the same place in the ring, the same last writer time sent, and nothing in their queues. The first of them plans its `DELTA` as above. When its runs reach the ring's end, all that follows its sub number (the slots, the count of runs, and each run's step, count and records) is kept for the seal as one shared part, its checksum combined from the records' own, so a batch's records are still checksummed once (CL4). Each of the others takes that part whole when its frame's budget and its link's cap would let in all of it, and writes only the message's head and its sub number; else it plans its own. Its bytes are the same either way. Off (`subscribe.32`), each plans its own.

A link's queue never passes its cap (`subscribe.31`): it counts what waits and what is framed but not yet taken, `flow`'s bytes only. Past it, what is unsent is dropped, every subscription of the link ends `backpressure`, and the link closes after that frame. The readers come back with their cursors. A link whose held-back runs could never go, since nothing of it is on its way, is past its cap too: no `Sent` would come to make room.

#### The wait before a frame

A server may hold a client link's deliveries a short while, so one socket write carries several batches (V5-87). The wait is the link threads' dial `wait_ns`, 5 ms by default (V5-92); the dials' test switch sets it in µs (`wait=`, at most a second). With a wait of T, a frame for a client link whose messages are all `DELTA`s is not written while the link's last write is less than T old; it goes once T has passed, with every frame queued behind it. Any other frame for the link, such as an answer or a picture, goes at once, and what is held goes with it, in order. Under several kernel threads the held frames join into one ([SHELL](../spec/SHELL.md) 2.15, "Joining"), so a frame carries several batches. A delivery after a quiet spell goes at once, and none waits more than T and the poll's millisecond. PERF-11's run records what it costs, the deliveries' ages ([SHELL](../spec/SHELL.md) 5.5). A server's config sets it: `deliver.wait.ms` ([CONFIG](../spec/CONFIG.md), V5-93).

#### Every message under the frame cap

No message of `flow`'s passes 2 MiB (`MESSAGE_CAP`), so a frame with Node's own messages stays under the 4 MiB cap; larger dials are lowered.

- A picture goes in parts of at most the part cap (`subscribe.37`). A row larger than a part is cut across parts ([SHAPES](../spec/SHAPES.md) question 27 and 7.6): its head and first piece end one part, and each next piece begins the next part. Each piece holds at least a byte, and the whole row at most 64 MiB.
- A `DELTA` is not cut. The kernel's batch cut keeps a batch under it; an applied batch whose records pass 2 MiB less 64 KiB (`HEAD_ROOM`) is a `Fault` of its group.

#### The reader's half of a cut row

The client joins the pieces before the row goes in. Its buffer starts at 64 KiB at most and doubles as pieces come, so a small head cannot make it hold 64 MiB. These close the link: a piece with no row cut before it, a cut row with no piece after it, a middle piece that reaches the whole length, a last piece that does not end exactly there, and joined bytes that are not exactly one value. A half-joined row goes with its subscription.

#### A picture across steps

A large picture is walked while its link has room, over many steps, and is still a cut at one position (V5-63).

- **At the start** Node holds a place in the group's rows, and `flow` notes each slot's sequence and the ring's end.
- **Rows as they stood.** Before an entry applies, Node saves a copy of each row it changes that the walk has not passed. The walk reads a copy where there is one. A leader change does not matter: only applied rows are read.
- **After the last part** come the batches since the start, each once, as `DELTA`s. A batch that the ring drops meanwhile is kept for the picture.
- **Room.** A row is taken only when what the link holds, the parts its pictures are writing, the row, two parts' heads and the place stay within half the queue cap, so the rest is for what comes while it is walked, or when the link has nothing on its way and writes no part, so a picture always moves. Two pictures that together pass the cap take turns.
- **What counts.** The kept batches and the copies (each row's bytes and 128 more, `COPY`) count against the cap, apart from the bytes on their way. A picture that waits while many rows change can so end its link `backpressure`.
- **A step's bound**: 4,096 places (`WALK_PLACES`) and 64 KiB of rows (`WALK_BYTES`) over all pictures, which take turns. Both are guesses. A walk stopped at the bound makes `Node::walk_owed` true, and the shell steps a `Tick` at once.
- A hold goes when its walk ends, or when `flow` no longer waits for it: an `END`, a link gone, `backpressure`, a fault.

**One row.** In a resource of one level a partition is one row. So a picture of it, and a one-time read, find the row's place by its key and walk that place alone: a `get()` costs the same whatever the table holds. In groups a partition is a room, and both walk the room's own places, which the kernel keeps in a list (`rooms.rs`): a write to another room saves no copy under them.

#### What a delivery costs (PERF-11's round)

PERF-11 counts a follower's deliveries over its processor time, against 3,000,000 a core-second ([SHELL](../spec/SHELL.md) 5.5). Every link gets a frame for every batch, so a delivery's cost is its frame's cost shared by the writes in its batch. This round finds what each part costs, then what a frame could carry, before any code (V5-85).

**The look.** PERF-11's run on the cloud box (provisional), with the meter, shared threads, and server 2 on half the processors alone (`PINS_OWN=1`), three runs each:

1. Links: 16, 32 and 64 at 20,000 writes a second (`PINS_LINKS`). Server 2's processor time a second against the links gives a link's share, the slope, and what server 2 pays once a batch, the rest.
2. Batch size: 5,000, 10,000, 20,000 and 40,000 writes a second at 64 links (`PINS_RATE`). With the batches server 2 built, it splits a link's share into a part a frame and a part a write.
3. Each thread's share of server 2: the link threads, and the kernel threads' work and spin.

A run counts only where PERF-11's own checks hold: the writer at 95 % of its rate, no `END`, no link broken. The model is server 2's time a second = its idle time + B × (once a batch + L × (a frame + w × a write)), for B batches a second of w writes each and L links.

**What it decides.** Each candidate's gain is read off the model before it is built: a frame of k batches saves (k − 1)/k of the part a frame; a `DELTA`'s plan made once for the links that share it saves that plan on all but one; a kernel thread that does not spin when it leads no group saves the spin. A candidate whose bound is under 5 % of server 2's time is not built. What users would see, such as a wait before a delivery, goes to the owner.

**What the look found** (2026-12-25, 33 runs, provisional). At 64 links and 20,000 writes a second, server 2 used 1.12 to 1.20 cores for 1,280,000 deliveries a second, 1.07M to 1.15M a core-second, at 27 to 32 writes a batch and about 650 batches a second over both groups:

- **Its kernel threads, 0.62 cores, of which 0.26 is spin.** About 0.14 is the wake's window ([SHELL](../spec/SHELL.md) 2.2), which each apply opens, since it owes the main thread a wake; about 0.10 is the spin before a park. Their work, 0.36, is about 0.55 ms a batch at 64 links. Against links and batch size it fits about 0.1 ms once a batch, 2 to 3 µs a link and frame, and 0.1 to 0.2 µs a link and write.
- **Its link threads, 0.41 cores**: about 7 µs a frame, one socket write each, and about 0.13 cores whatever the frames.
- The journal 0.07, the rest 0.03.
- The runs at 40,000 writes a second do not count: the writer reached 28,000 to 31,000.
- **Links cost less than they seem.** At 16 links server 2 used about the same, 1.07 to 1.21 cores, since spin filled the time the frames left: 0.45 of it. **Smaller batches cost more**: at 5,000 writes a second, 4.6 writes a batch, 1.38 to 1.42 cores.
- **Server 2 with no spin** (`PINS_DIALS_MEASURED=spin=0,wake=0`) read 1.37M to 1.43M, each run above each of the code's three beside it (1.07M to 1.13M), at the same batches. With only the window off it read 1.24M to 1.31M; with only the spin before a park off, 1.17M to 1.28M.

**What each part could gain**, at 64 links:

1. **No spin on a kernel thread that leads no group**: up to 24 % of server 2, in two steps, each kept only by the rule (SHELL 5.5). First the wake's window: it keeps a thread awake for the calls its wake brings, and under several threads the take is already made ahead, so on a thread that leads no group only a read would find it parked (1.24M to 1.31M above). Then the spin before a park, which keeps such a thread's Raft answers quick, so PERF-08 and P4 must be no worse. No user sees either.
2. **A `DELTA` made once for the links that share it** ("One `DELTA` for a place" above): the work a link and write is at most about 0.2 cores here, 18 %, an upper bound, since the apply's own work a write is in the fit too. So instructions were counted first, on `flow`'s seal and the kernel's frame of it alone, 26 records a batch at 64 links: about 14,700 a link and batch at one batch a frame, 13,000 at two, about 2 µs. At PERF-11's 50,000 links and batches a second that is 0.09 to 0.11 cores, 8 to 10 % of server 2. The plan, the head and all but one checksum combine a frame are about 70 % of it, so sharing could save 5.5 to 7 %: over the bound, so it is built (V5-91).
3. **Several batches in a frame.** The part a frame costs, the link threads' write and the kernel's work a link, is about 0.40 cores, 36 %. A frame of k batches saves (k − 1)/k of it. At PERF-11's pace a follower applies 1.1 batches a step, so with no wait a frame carries no more; each group's thread frames its own batches, so the two groups' frames cannot join either. Only a wait helps: each link gets about 310 batches a second from each group, so a wait of T ms gives about 1 + 0.31 T batches a frame, 17 % at 3 ms and 27 % at 10 ms. A wait before a delivery is what users see, so the owner chose ([card 0028](../spec/cards/0028-delivery-wait.md), V5-87): a setting, 5 ms by default (V5-92, "The wait before a frame" below).
4. **Fewer `Sent`s**: about 38,000 a second, 3 % of server 2, under the bound. Not built.

Together, 1 and 2 could take the cloud's reading from about 1.1M to between 1.4M and 1.9M a core-second. 3,000,000 needs most of the part a frame costs gone as well, so it needs the wait, or a cheaper write than one socket call a frame.

### 2.11 What is left out, each by name

An option or a form that is not built is refused at issue by name, never dropped in silence. Nothing is sent, and the hint says that it is not built yet, naming no slice and no build step: those are this repo's words, not a user's.

| Code | For |
|---|---|
| `config` | an open's keys but `hosts`, `rendezvous`, `server: false`, `linger`, `connect` and `hold` |
| `bad-arg` | an `if` that is not one of 2.23's; a write's `while`, `once`; a `timeout` that is no Duration from 1 ms to 24 h, and one in a handler; `lease` on a touch; a call's `once`; `received`, `replicated`; `op.max` or `op.min` of text; `op.push` of no item; `op.now` of no Duration; a ttl on `set(fn)`; a `from` that is not a running deriver's; any other argument of `connect` (`connect.6`) |
| `field-ttl` | a ttl or a `while` on a field; a ttl on a merge |
| `bad-path` | a second loop over a link, or a loop over a link made with a callback; a write on the root; a call of the root lens itself; a key of one step where rows have two |
| `no-such-method` | with no trip: `past`, `scan`; `batch` on a lens (the hint names `f.batch`); on the root lens where every row is held, a server's handler's, an operator of plain data (`filter`, `map`, `group`, `sum` and the rest) |

A write's refusal rejects its handle. These have no handle to reject, so they throw at the call: `connect`'s, `at()`'s, a call of the root lens itself, the `no-such-method` ones and an operator's below.

**Left of `connect()`** (`lens.ts`'s `leftOf`; spec/READS.md pick 18). On the root lens `limit`, `reverse`, `byFn` and `lookup`, which run right of `connect()` alone, and an operator given a function as an argument (a lens is none), are `unencodable` (`line.1`): code cannot travel. Any other operator is `not-held` where the lens's host does not hold every row on purpose, as a client does only while an open of the resource here has `hold: 'all'` (`line.2`), whatever its links hold; its hint names a served view and `f.data.connect()`. Where every row is held it is `no-such-method`. The words are gone through before the release (V5-108 item 7); the types' half of `line.1` has no typed lens to live in yet.

An operator's name below the root is a method call. A write of a field by a name below bytes cannot be refused here, since the client does not see the row: the kernel answers `bad-shape` (`shape-rule.3`), which the client reads as final, as `conflict` is (V5-50).

Not built yet on the live link:

- the guards that a moved slot needs (`subscribe.38`, `whole-hold.2`).

### 2.15 The line's client and a deriver's writes

A server life has one client of its own for the asks its JavaScript makes (`line: true`). It has one link, up from the start, with no `HELLO` and no close, and every address leads to it. The step's frames go into one hand-in ([server](../server/DESIGN.md) 2.7). Copies go again at once, but for the wait of 2.4: the leader is a call away.

A deriver ([its page](../server/derive/DESIGN.md)) uses three things that no app sees:

- `Handle.awaited`, whether app code awaits a write.
- A marked write. The lens's `from` option (the `FROM` symbol) checks and encodes the write once, and `writeGiven(at, write, { stream, number })` sends those bytes, on a deriver's stream only. A touch, a batch, a room write and a `set(fn)` take no mark (`bad-arg`, `srchi-marks.15`): a deriver writes row by row.
- `mark(...)`, a bare mark, which moves a slot's mark with no row.

### 2.23 Guards and ops

**A guard** is `if` with exactly one key, on a write, a batch's item or a handler's write. The leader judges it at the log's end.

| `if` | Passes when |
|---|---|
| `{ version: text }` | the row's version is this one. A removed row still has a version, so the one read before the row was first written fails on it |
| `{ absent: true }` | nothing is there: never written, or removed |
| `{ present: true }` | something is there |
| `{ equals: value }` | the value there is deeply this one, `undefined` allowed |
| `{ expired: true }` | the row is not there, or is past its end |
| `{ lock: { name, token } }` | the token is at least the lock's fence: the highest token the group has seen for that name in the row's slot (SURFACE 5.16) |

It reads the row on a row's lens (`judged-writes.1`) and the field on a field's (`field-guards.1`); `version` and `expired` always read the row, and `lock` reads no row. An `equals` value is encoded once with the write, and one with no form is `unencodable`. A guard that fails is `conflict`, with the row's version as `current`. A lock's `name` is a string and its `token` one version's text, as `version`'s (`bad-position` else); a write under it is refused `fenced` below the fence, with the fence as `current`, which is no position of the write's slot (`positions.2`), since a token is another row's version. A lock's bytes count in a record's bound. Any other key, or two, or another lock form, is `bad-arg`.

**An op** stands for a value that the leader works out at the log's end: `op.incr(n, { min, max })`, `op.max(x)`, `op.min(x)`, numbers only; `op.now(plus)`, the leader's time and maybe a Duration more; `op.push(...items)`, items put at an array's end, whose result is the new length. It is a frozen value that never throws; it is checked where it is issued, and only as a set's whole value (inside a value it is `bad-arg`). The result comes back as `ack.value`. A repeat's answer has none, since the server keeps no result (SURFACE 7.3 item 12).

### 2.25 `f.batch`

`f.batch(writes)` writes several rows of one partition, all or none. An item is `{ key, value }` or `{ key, remove: true }`, with its own `if` and, on a row, `ttl` and `while` (2.7). The call takes no option.

- `bad-arg`: an item with both or neither of `value` and `remove`, a function as a value, a merge. A key that is not an array is `bad-path`. An op is taken.
- Items of two partitions are `cross-partition` (`write-surface.6`).
- An empty list resolves `[]` with nothing sent, and a list of one is that one write, answered `[ack]`. Two or more are encoded once and go as one attempt with one number.
- It resolves to one `Ack` an item, in order. An answer whose list does not match is a link fault, and the batch goes again. A repeat's list may have an item with no version, and a repeat may have no list, once the log is gone (SURFACE 5.8 pick 16): those `Ack`s have none.
- A refusal is one `FeroError`, its `key` the item's that was refused (SURFACE 5.8 pick 12), and none when the batch was refused whole.

### 2.26 Merges and room writes

The rules on the bytes and the kernel's expansion are [SURFACE](../spec/SURFACE.md) 5.6 to 5.9's.

**A merge**, `op.merge(fields)`, sets the named fields of a row and leaves the rest: a row's lens only, one field at least, no key empty or inherited (`invalid-key`). It is judged as one, and its `Ack` has no `value`. A merge and a push are taken as a batch's items too, and neither takes a `ttl` (`field-ttl`) or a `while`: they write fields.

**A room write** replaces or empties a room, the rows under one first step of a two-step key: `room.set(rows)` and `room.remove()`, one ask and one `Ack` with the key `[room]`. It takes no `if`, `ttl`, `while` or `from`. Past one frame it is `room-too-large`. Every other write on a whole room is `bad-path`, and its hint names these two (`write-surface.5`).

### 2.27 `set(fn)`

`set(fn)` reads the row or field with its version, calls `fn` with the frozen value, and writes the result guarded by what it read (`write-surface.7`, `write-surface.8`, `write-surface.9`): by the row's version, by `absent` when there was no row, or, on a field, by `equals`.

- `fn` that gives `undefined` writes nothing. What it throws rejects the handle as it is.
- On `conflict` it reads again, at or past the refusal's `current`, and calls `fn` again: from the store when a selection holds the row and has folded that far, else by a one-time read. After 8 tries (`TRIES`) the last `conflict` rejects.
- `fn` may run several times, so it must only work out a value. A promise is `unencodable`, and a function as its result `bad-arg`.
- It takes no `if`, `from`, `ttl` or `while` (`bad-arg`), and does not run on a server's line, a caller's stream or the lease. A full queue refuses it before its first read.
- An assignment of a function is `set(fn)` too. It has no handle, so its failure is a line at once (2.1, "A failure nobody reads").

### 2.29 `ttl` and `touch`

`set(value, { ttl })` on a row gives it an end: the leader's time plus the ttl. The client sends a length, never a time, so no client's clock is trusted.

A ttl is a number of ms above 0, rounded up, or text: a number and `ms`, `s`, `m`, `h` or `d`, its decimals read exactly. It is from 1 to 2^53 - 1 ms, else `bad-arg`. A plain row write, a batch's row item and a handler's `set` take one. On a field or a merge it is `field-ttl` (`field-records.2`); on a remove or a `set(fn)` it is `bad-arg`.

`touch({ ttl, if })` on a row's lens, or `f.touch([key], opts)`, moves the row's end and keeps its value (`judged-writes.5`); on a row that is not there the leader refuses it `absent-row`. With no ttl the ask carries none (op kind 6, no field 20), and the leader resets the end by the length the row's ttl had (V5-81); on a row with no end it refuses it `bad-arg`, which the client shows with a hint to give a ttl. On a field it is `bad-path`. In a method's handler it goes as the handler's other writes do ([METHODS.md](../spec/METHODS.md) pick 21).

A row past its end is removed by the leader's own record (kind 3), which a reader folds as any remove. A write that must not depend on when that record comes asks `if: { expired: true }`.

### 2.30 The log over a link: `changes()`

The client's half of [spec/LOG.md](../spec/LOG.md) (SURFACE 5.20), picks 9 to 13: [log.ts](src/log.ts) is one read of the log and its `SUB`s, [changes.ts](src/changes.ts) its loop and entries, and [logs.ts](src/logs.ts) opens each, a past's (2.31) too, and keeps them. `lens.changes(opts)` is a reader: a `for await` loop of entries, `cursor`, `closed` and a bound `disconnect` (`break` ends it too). Its options are a plain object of data properties, as `get()`'s and `connect()`'s are (`optionsOf`, lens.ts): `from`, `to`, `credit`, `signal` and `until`, the last two taken as a link takes them (ends.ts); any other key, or one of the wrong kind, throws `bad-arg` at the call, an `until` `bad-target`, and so does a start or an end the lens cannot take (`positions.6`, `position-args.2`, `log-reader.2`, `subscribe.35`). A cursor of another resource, or of another incarnation of it than the one the open learned (one from before a restore, whose log starts again), is `bad-cursor`. A `from` that is a promise of a cursor is read first: its refusal rejects the loop's first `next()` and `closed`.

**Its `SUB`s.** One a group on the root, one on a row or below it: selector 4, mode 2, its start and end as SHAPES 7.6 field 7, its cursor the place it has given up to, and its own `CREDIT` just behind it, its window: `credit` as a size (`'1MB'` is 1,048,576 bytes), 1 MiB unset, from 64 KiB to 64 MiB (V5-102). The server answers with a `SNAP` of no row at now, and for a version, a count back or a time a second one at the start's place. A part is placed once its `SNAP`s are in. A retry (`retry`, `backpressure`, `moved`, a lost link) goes again from its place once it has one, else with its start again, a count back counted from the now its first `SNAP` named.

**An entry** is frozen: `rec` (the record as the log holds it, frozen once), `value`, `partition`, `version`, `time`, `source` and, on a remove fero made, `reason`. Each record carries its own version, its slot's epoch and its own sequence (`positions.4`). At a row or wider `value` is what a whole-row record wrote, else `undefined`, never looked up (`changes.2`). Below a row the reader keeps the row in a store of its own, never read by a diff: its first `SNAP`'s row, when the start's place is that `SNAP`'s, or else the records from the feed's start, those at or below the start folded and not given; it gives an entry, with the lens's value, at the lens always, below it when the value moved, and above it when the value is an object or another value (`log-reader.7`, the client's half). `cursor` throws `not-ready` until every part is placed.

**Its end.** `END end` ends the loop, once the entries before it are taken; `expired` rejects it with `e.earliest`, a cursor of the earliest place the log keeps; `bad-cursor` after a version is `bad-position`; any other code is its name, outcome `refused`. `signal`'s abort, `until`'s close (a Node socket, a `ws` socket or a `WebSocket`, already closed too), `disconnect()` and the resource's `close` end it as a `break` does.

**The bound.** The client holds a reader's window and one message: a message's bytes are freed once the loop has taken its entries, a `SNAP`'s and an `END`'s at once, and a drain puts the sub's `CREDIT` of them once they reach a quarter of the window.

**The write hold** (`changes.1`, pick 9, V5-104). A write issued while a reader of its slot (any slot, for a reader of the root) waits for the first `SNAP` of a part that starts or ends at now in the write's group waits unsent, in the state `new`, until each such part is open or ended, so the reader sees it, and an end at now leaves it out. A part starts at now from `'latest'`, a count back, or a cursor naming none of its group's slots; it ends at now at `'latest'`, or at a cursor naming none. A reader whose promise of a cursor is not in yet holds every write to its selection. The readers are taken at the write's issue; a later reader holds no write already issued.

**The line's gate** (`srchi-marks.13`'s reader, pick 13). An entry names its reader. A reader whose entry is the `from` of a marked write that waits in line (2.3, "The line") gives nothing more until the line is short; other readers go on.

### 2.31 Reading the past: `past()`

The client's half of [spec/PAST.md](../spec/PAST.md), picks 1 to 11: [past.ts](src/past.ts). `lens.past(pos, { to, signal, timeout })` on a row, a room or a field is a promise of a value, and every refusal rejects it. It is one read of the log as 2.30's are ([log.ts](src/log.ts)), its `SUB` flagged `past`, its window 1 MiB and freed as its frames come, and it holds the process and this process's later writes as a reader does.

**The window** is folded a commit at a time, as the frames come, in a store of its own. A record is folded as a link's run is, so a commit here is the object a link would be handed, with its `diff`, its `recs()` and its `cursor`. It keeps, for each commit that gave the lens a record as `changes()` would (2.30), that object, the place after it, and the lens's value: a row's or a field's as it is, a room's as each row's states in order with the commit each came at. A commit counts as before the start when its last record does, so none is split. A version's own commit comes after the start, and the place asked is after it.

**The value** ([`Past`](src/past.ts)) is the window and a place in it, a count of commits. A room's value is a [view](src/view.ts) whose reads search a row's states for its place, so making one costs nothing and a later step changes none. `step(n)` is another place of the same window, and a walk goes from the start the past was asked at, or, on a stepped one, from the commit it is at.

**Going again.** A `SUB` that ends `retry`, `backpressure` or `moved`, or whose link is lost, goes again from the start its first answer fixed, a version as itself, into an empty window. A past whose start or end depends on now is also sent again, elsewhere, when its first `SNAP`'s place is before what this client had seen of the slot as the `SUB` went (`positions.2`'s floor), since its answer would leave out writes the app knows of. A start that names its place needs no such check.

### 2.32 What an app sees of it: `f.cluster`

The client's half of [spec/CLUSTER.md](../spec/CLUSTER.md), picks 1 to 8: [cluster.ts](src/cluster.ts). Nothing is kept for it that the client does not hold already, but how the last 100 writes ended that did not simply commit.

**A pulse** says that something changed: a count, and a microtask for who listens. The client has two. One beats as a route, a connection or an open link changes, or the session; the other as a write or a call is issued, ends, or is told `timeout` with its answer still to come. A place that beats says no more than that, so it costs a write two counts and a look at who listens.

**A value** is made when it is read. While its pulse is still it is the object it was; else it is made anew, and given only where it says something else, so a beat of another resource, or a link that came and went, changes nothing an app sees. A listener is told by the same test, a microtask after the beats it covers. While `cluster` has one, a hint with the resource's check goes each second on one link that is up, which is how it hears of a leader it never wrote to.

### 2.33 What a process may hold: the guard

[spec/MEMORY.md](../spec/MEMORY.md): [memory.ts](src/memory.ts) decides, [reads.ts](src/reads.ts) holds the wholes it may end, and [node.ts](src/node.ts) reads what the process uses. A page has no such reading, so there it has no guard.

**One guard a client**, so one a process (SHELL 2.12), over the wholes of all its resources. A whole is asked about before its first `SUB`, and is told of its end as a stop is (2.8), each of its links with one error. It answers two things of itself: what its rows weigh, those of pictures still coming too (their bytes and 200 a row), and the largest piece its store asks for next, a doubled map.

**What no link uses goes first**: `#spare` ends every selection that only lingers, and lets go of the rows kept by a size (2.8).

**A whole's rows leave 1,024 at a time**, and without a list of every key: an end for want of memory must ask for none.

## 3. Bytes

### 3.1 What the client writes and reads

| SHAPES | Writes | Reads |
|---|---|---|
| 1, 3 | all of it, a version's text too | all of it, strictly |
| 4 | every value tag; a NaN in its one form (`links.5`) | every tag; one it does not know is `MustUnderstand` |
| 5.1, 5.2 | a change, or a deriver's bare mark, inside an `ASK` | record kinds 0 to 3, an expiry read as the remove of its row; steps over kinds 5 and 6; stops at kinds 4 and 7 and at change type 3 |
| 5.3 | nothing | a batch, for a deriver's log reader in a server's process |
| 7.1 to 7.3 | frames, `HELLO` | frames, `HELLO`, `PING` |
| 7.5 | `ASK`: one write, a batch of writes, a room write, a call, a hint | `ANSWER`, whole |
| 7.6 | `SUB` for a whole, a partition and a one-time read, in state mode, and for `changes()` and `past()`, selector 4 in log mode (2.30, 2.31); the deriver's log reader in a server's process ([reader.ts](../server/derive/reader.ts)); `END`; `CREDIT`, sub 0, the window and then the bytes freed (2.8), and a reader's own, its window and then the bytes freed (2.30) | `SNAP`, `DELTA`, `END` |
| 11.11 | | its four rules for items a reader does not know (`subscribe.42`) |

### 3.2 How the client reads SHAPES where it leaves a choice

- The resource check's incarnation is 0 on a first contact, then the one learned. The check rides an `ASK`, never a `SUB` (2.2).
- A one-time read is a `SUB` of selector 3: a picture, then `END end` (`get.1`, `subscribe.28`).
- A `DELTA` run is one batch, its records in order and unchanged.
- A retry-after (7.5 field 6) is the earliest time to go again, so 0 is not an order to go at once: the client waits 50 ms (2.4).
- A slow link ends with `backpressure` (question 18). What `busy` means stays the owner's.
- A refusal travels as one byte (question 19). The frame's checksum covers a `DELTA`'s records (question 10).
- A session's id keeps bit 63 clear; a set bit 63 marks a deriver's stream (question 5).
- Nothing sends `stale-attempt`: a write handled before is answered `skipped` (`stream-numbers.8`).
- Still open in SHAPES 12: question 33 (7.3 item 5) and question 34 (7.2 item 4).

### 3.3 The codec and its golden files

[client/src/codec/](src/codec) is the client's own codec. Each file is the twin of a file of `wire`: what a client or a server's TypeScript puts and reads. What only the kernel writes (a record, a batch, a `SNAP`, a `DELTA`, a `PING`) is put by [client/test/server-half.ts](test/server-half.ts), with a `CREDIT`'s read, for the scripted server, the test world and the golden files, so no app loads it.

- **The oracle is `wire`'s golden files.** `golden.test.ts` writes each good file's meaning, compares the bytes and reads them back; each `bad-` file must be refused by the name it gives. A file of a form the client does not build (the tape, the journal) is counted, not failed; raise `BUILT_AT_LEAST` with each form added. `codec-mutate.test.ts` changes every good link file byte by byte: each change is refused by name or reads in its one legal form.
- **Refusals** carry `wire`'s names, found in `wire`'s order. Three names are the client's own: `UnsafeNumber`, `Unencodable` and `BadVersionText`.
- **Numbers.** A field of 8 fixed bytes (a stream, a member's peer id) is a bigint. So are a mark's number, its floor and its number before: past source sequence 2^45 a mark passes 2^53, and a derived record must read on every client however long its source has run. A plain stream's number and floor in a record are numbers, and bigints from 2^53 on: a client of another make may write one, and it must keep no client off its group. Every other whole number is a JavaScript number, refused `UnsafeNumber` from 2^53 on, but only once every check `wire` makes has passed, so bytes that `wire` refuses get `wire`'s name.
- **Writers** refuse what the reads refuse, and are stricter than `wire`'s: a field given without the code or flag that carries it is `Unencodable`. A refused write leaves the writer as it was.
- **Encoded once** (`write-surface.2`). A write's items, or a call's method and argument, are encoded where they are issued, and each copy puts a fresh head before those bytes (`beginAsk`, then `putAskBody`). The head checks its stream against the mark bit the bytes carry, never against a second copy of it. `HEAD_MOST` (104 bytes, [size.ts](src/size.ts)) bounds a head: a field added to the head must raise it.
- **No shared parts.** For a server's fan-out `wire` seals frames over shared parts and joins their checksums (`crc::combine`). The client leaves both out: a spliced frame's bytes are a whole one's.

Equal bytes are half of it. The other half is that the kernel's apply, into bytes, and the client's fold, into objects, give the same rows (`fold-all.1`). [world/guard.ts](../world/guard.ts) holds it on drawn records ([SHELL](../spec/SHELL.md) 5.6) and M-rows on the world's (5.1).

## 4. Rules

### 4.1 The marker

[rule.ts](src/rule.ts) wraps the code that holds a rule: a block, a guard or a value. Switched off, the body is not run and the third argument stands in for it. [rule-env.ts](src/rule-env.ts), which only a runner loads, reads `RULE_OFF=<id>[:rust|:ts]`; no suffix switches both sides. It also makes the file `RULE_HIT_FILE` names once the switched marker is reached, so a runner can tell a rule no test reaches from one whose tests stay green.

It lives in `client/` because the server imports the client's stream code, and a browser loads `client/` alone. `flow` uses `rule!`.

### 4.2 Ids held here

The code is the list. `node tools/rule-scan.mjs --list` names every site in `client/src` and `crates/flow`, and the comment beside each says what it does when off. `node tools/bite.mjs client` turns each TypeScript id red, [crates/flow/tests/plants.rs](../crates/flow/tests/plants.rs) each of `flow`'s, and [world/tally.ts](../world/tally.ts) names the seeded catches (5.4).

These ids have no switch. A test holds each:

| Id | Held by |
|---|---|
| `lens.1` | `write.test.ts`: a million steps keep and send nothing |
| `subscribe.24`, `.26` | `write.test.ts` and `behind.test.ts`; no test names `.26` alone |
| `subscribe.12` | `fold.test.ts` |
| `subscribe.28` | `get.test.ts`; `flow`'s table |
| `subscribe.3` | `flow`'s table |
| `write-surface.10`, `whole-hold.1` (the client's half) | `fold.test.ts`: only `fold.ts` writes the store, and a resource has one store |
| `connect.1` | `fold.test.ts` |
| `connect.5` | the handle's class has no `then`; no test names it |
| `links.2` (the client's half) | `open.test.ts` |
| `link-ends.1` | wall 7 of `tools/walls.mjs` |

Rules with a half elsewhere:

- Server page: `open.1`, `.2`, `.6`, `world.1`, `links.2`, `.3`, and Node's halves of `subscribe.4`, `.6` and `.31`.
- Kernel's page: `client-sessions.5`, `.7`, `stream-numbers.6`, `.9`, `fold-all.1`, `presence-rows.5`.
- Deriver's page: `subscribe.21`, `.22`.
- One half in `client/` and one in `flow`: `subscribe.27`, `.37`, `.41`.
- One half in `client/` and one in `io` or `flow` ([SURFACE.md](../spec/SURFACE.md) 5.19): `subscribe.17`, `.19`, `.33`, `.34`.

`world.1`'s client half is `binds` in [world.ts](src/world.ts), the one client file that may ask what a world binds; the open on Node reads it (2.2). The write surface's later ids (`write-surface.4` to `.9`, `.12`, `.14`, `.15`, `srchi-marks.15`, `field-records.2`, `get.3`, `connect.9`) are designed in [SURFACE](../spec/SURFACE.md) 5.5 to 5.13.

### 4.3 Ids leaned on

Each rule of slice 1 has one owner, named in the server page's tally (its 4.4). The client leans on these:

- kernel: `stream-numbers.4` to `.9` and `.16`, the logging in `client-sessions.7`, `slot-table.1`, `writer-time.3`;
- server: `links.1`, `.5`, `cluster-version.1`, `route-forward.1` to `.3`, `client-sessions.5`, `.9`, `presence-rows.2`, `.3`, `methods.2`, `.10`;
- deriver: `srchi-marks.6`; `data` 5: `data-lane.1` to `.3`, `data-store.2`, `.5`.

## 5. Tests

### 5.1 Monitors

These run at the end of every seed that has the TypeScript clients, on every configuration of the test world (server page 5.1; this page's own is `churn`, 5.5). They read the seed's history (5.2), each client's frames ([watch.ts](../world/watch.ts)) and each group's committed log with a plain fold ([log.ts](../world/log.ts)), all apart from the client's code. M-ryw and M-inside run in the app, at each reaction. Porcupine (5.2) and the pins CL1 to CL7 but CL4 (5.5) run beside them. The kept reading is 1,000 seeds a configuration ([world/sweep](../world/sweep)).

| Monitor | It holds |
|---|---|
| F-02 | An attempt applies at most once, and never after its refusal's record. A write told `done` has its record at that version; one told `refused` has none. A remove of a row that is not there is a record with no change (`judged-writes.4`), and is told the version the row stood at. A path call told `done` or `threw` has exactly one take record, one that sent no copy has none, and a root call has none |
| `taken` | A write's answer is the one given to the copy that was then its latest |
| F-04 | At each callback a link's place never goes back, and its entries are the rows whose version moved since the last callback, every row whose value changed among them, each with its right type, row, `prev` and version |
| M-rows | A link's rows are the plain fold at its place, at each callback and after the heal |
| `total` | The sum of the rows, the sum kept from `c.diff` and the fold's sum agree |
| M-cover | A ready whole's place names an entry of every group, and its slots are the fold's at that entry |
| M-ryw | A write told `done` finds the selection that holds its row at or past its version, and so is the cursor of the app's link over it, a whole link's read beside the log at the seed's end |
| M-mono | A `get` never gives a row older than one this process saw, or than what a method it called says it wrote |
| M-order | A stream's changes in a slot commit in number order; a write whose number it skips was told `refused`; and a slot leader's own stream numbers a change by its slot sequence. A call on a row told `done` or `threw` changed it before its writer's later asks to that row did (`O1Def` of [models/call-stream](../models/call-stream/README.md)) |
| M-inside | No code of block 140 reaches app code, and every rejection has a code, an outcome and a hint |
| M-finish | After the heal every write, read and call has had one reaction, and every link is ready |
| M-lease | A session lapses only when its client could not have kept it (below), and a renew told `conflict`, or an attempt told `lapsed`, is followed at once by a new session's register |
| M-flow | Each subscription's picture is the fold at its place, each part under the part cap; after it the subscription gets each record of its selection once, in order, byte for byte the log's |
| M-time | A commit is one batch's, at that batch's writer time |
| M-move | After `END retry` or `backpressure`, or a lost link, a selection does not go back to the server it left while another member is untried, and it carries the place it held (after `moved` too) |

**M-lease's rule.** Take each lease removed of a session that a world client wrote and did not stop. Let W be the writer time of its last lease write. One of these must hold:

- a renew was made after W, and before both W + `session.ms` and the remove, so it was on its way;
- the answer the client took to the write at W was none, or not `done`, or `done` no sooner than a third of `session.ms` before the lease's end, too late to renew in.

World clients run with a `session.ms` of 1,500, so that leases end inside a seed. In the kept sweep the only clients that lapse are ones stopped on purpose, so no kept seed takes either excuse; the plant of `presence-rows.1` holds the monitor red. It cannot see a client that renews late but before its lease ends. Two more monitors hold what a lapse does to the log, `after-lapse` and `lapse-writer`; they are the server page's (5.2).

No monitor sees a client that stops reading: its configuration, `slow`, is not built yet (7.2 item 1).

### 5.2 Histories and the outside checker (TEST-13)

[history.ts](../world/history.ts) keeps what the apps asked and saw, as JSON lines: `{ process, type, f, key, value, version, stream, slot, number, at }`. `type` is `invoke`, `ok`, `fail`, or `info` for an outcome not known. `f` is `write`, `cas` (a guarded write), `remove`, `read` or `call`; a field write adds its `path`. `stream`, `slot` and `number` name the attempt, and the viewer joins a write's hops by those three names ([RECORDER](../spec/RECORDER.md) 2.10). `at` is the world's tick. A callback is a line `{ process, type: 'commit', positions, at }`. `--history <dir>` writes it, and a kept trace holds it.

**Porcupine**, in the Go program [world/porcupine](../world/porcupine) (its release is pinned in `go.mod`), checks each row's writes as a register with versions, at the end of every seed. A run on a machine without Go fails. An `unknown` may have applied, at any time from its call on. A row that a writer outside the history also touched (a server's own writes, a deriver's, the scripted frames) keeps only a bound on its version, since such a write may come before any other. Reads and calls are left out: F-04, M-mono and F-02 hold them. A faster check beside it (`realTime`, [monitor.ts](../world/monitor.ts)) holds each row's answered versions to real time. Not built yet: fresh reads in the history, which come with `get({ fresh: true })` in slice 4.

### 5.3 Event tables

A table holds inputs against outputs, with no world. The client's run on `client/test/script.ts`, a scripted server on the client's own codec.

- **C-open**, **C-link** and **C-fold** are the files of those names in `client/test/`; `lease.test.ts` is C-open's too.
- **C-select** is `select.test.ts`, and beside it `picture`, `delta`, `subs`, `get` and `behind`, one file a subject.
- **C-write** is `write.test.ts`, and beside it `issue`, `size`, `guard`, `op`, `ttl` and `queue`: what a write says, and what is refused where it is called.
- **C-answer** is `answer.test.ts`, 2.4's table row by row, and beside it `wait`, `stream`, `call` and `mark`.
- **C-codec** is `golden.test.ts` and `codec-*.test.ts` (3.3).
- **F-flow** ([crates/flow/tests/common](../crates/flow/tests/common)) gives `flow` each input in each state, in both modes, holds its frames byte for byte to `wire`'s golden files, and holds CL4.

A change to behaviour adds or changes a row here first. A fix ships the row that fails on the old code.

### 5.4 Planted mistakes

A rule switched off must turn a test red, and each half of a rule with two is planted apart. The event tables catch every id.

Slice 1 also has a bar on seeds: of its 62 sites with a switch (50 in TypeScript, 9 in `flow`, 3 in both), a seed must catch at least 39 (V5-61). `node world/tally.ts --page client` reads it: seeds 1 to 20 on `base`, then `churn`, then `solo` (`methods` for a call's ids, `lapse` first for `presence-rows.1`). A catch counts only on a seed that is green with every rule on. It reads 40 ([tally.txt](../world/sweep/tally.txt)). Do not tune `churn` until a plant goes red: write down the case it should reach first.

Nine no seed catches:

- `subscribe.4` and `.5`: log mode, a deriver's only;
- `stream-numbers.3`: only a deriver's new life meets it, and that keeps its id;
- `stream-numbers.6`, `route-smart.1`, `selection.3` and `subscribe.14`: no seed makes the case;
- `subscribe.1`: an `END retry` from a fold not yet loaded is rare;
- `subscribe.32`: its frames are the same bytes either way, so CL4 holds it in `flow`'s table.

#### `subscribe.11`'s case, drawn by design

A picture must take away a row that was removed while its reader was away. Chance alone hardly ever makes that, so `churn` draws it once a seed. Before the heal, at the first tick at which client 0's hold of row `p3` is away (its store holds the row, and its last covering `SUB` ended by a lost link, `retry`, `backpressure` or `moved`), no app writes `p3` again, and client 1 removes it once no write to it waits. The picture on client 0's return lacks the row, so with `subscribe.11` off M-rows sees a row kept in error.

### 5.5 Pins

Counts, which hold on every machine:

| Pin | Bar |
|---|---|
| CL1 | one frame a link a turn |
| CL2 | one encode an attempt, over all its copies |
| CL3 | one `lane()` call a run; one commit object a run handed to links; one `SUB` a group with no fault, and none for a second `connect` or for a row inside a ready whole |
| CL4 | a batch's records checksummed at most once, however many subscribe (`flow`'s table alone) |
| CL5 | a link's queue in `flow` never past its cap |
| CL6 | no trip for a `get` of a held row |
| CL7 | in a still world a call sends one copy, a path call's to the leader the client knew |

CL2 and CL6 read the client's own counters and CL5 reads `flow`'s, so none can catch a counter that is wrong. A run of `methods` in which no call was still fails, so that CL7 is never green on nothing.

**PERF-11**, `flow`'s deliveries a core-second, is [SHELL](../spec/SHELL.md) 5.5's.

#### `churn`, the configuration that strains the live link

It is `base` with `flow`'s dials made small, so pictures come in parts and a client away a while finds the ring gone past it: a ring of 1 KiB, a part cap of 24 bytes, a frame budget of 64 bytes, and a queue cap of 256 bytes on one kernel thread, or 128 a thread on several. Its rows are `{ n }`, and its apps also:

- remove rows, set the one field `n`, and write a row again before its last write is answered;
- as client 0, hold row `p3` inside a whole of `orders`, by two links, then end the whole and keep the row;
- as client 1, end the link on `p3` and make it again.

Each of its clients draws its `linger.ms` for the seed, 0 or the default, one as likely as the other, from a stream of its own, so no other draw moves. With 0 a selection's `END` goes with its last link, so its next `SUB`s are new ones; with the default most links made again find their selection still subscribed (2.8). `short`, which is about disks, keeps the default.

#### Reach counts

They say that a run met the rare cases, and go on the error stream as `client reach <config>: ...`:

- (a) an `END retry`;
- (b) after one, a `SUB` of the same selection with a cursor on another link;
- (c) a partition's first `SUB` with a cursor, after the client ended its whole;
- (d) a picture in more than one part;
- (e) an `END backpressure`.

The line `lease <config>: ...` counts (f), a renew told `conflict`. With `--reach`, a run of `churn` fails when any of (a) to (d) is 0, and a run of `lapse` when (f) is, or when no lease was removed or no session ended. (e) is 0 everywhere, for want of `slow`.

#### E-62's small cut round

**E-62** is a version's text made and read, each in 50 ns. [version-text.ts](bench/version-text.ts) times epochs 0, 1,000, 65,535 and the last two in turn; its worst line is judged. On the laptop: 45.5 ns made and 29.2 read at epoch 0, and 55.1 to 61.4 on the raised lines, a miss (7.2 item 23). The split stays 16 bits of epoch and 47 of sequence (V5-63).

Two cuts, a text built flat and a text read unrolled, were not kept: readings on the cloud box spread by more than the gain. A new cut stays only if three readings, taken in turn with the base's three, are all below them on every raised line and none is above the base's worst at epoch 0, with the text byte for byte the same (`version-text.test.ts`, against `version-frozen.ts`, which is never edited).

### 5.6 Gates on every change

The gates are rows of [tools/gates.mjs](../tools/gates.mjs): the quick set before each commit, `--full` before a tip is named for merging. Code cites this page's by number: 18 is `ts-client`, `typecheck` and `walls`; 19 the golden files (3.3), inside `ts-client`; 20 `bite`; and 21 `flow`'s, inside `test`, `fmt`, `clippy`, `rule-scan` and `kernel-switch`. What the rows cannot say:

- `ts-client`'s glob stays quoted: Node 22's test runner takes no folder there.
- `typecheck` allows only syntax that Node's type stripping can erase.
- The client's tests need `data` linked ([tools/data.mjs](../tools/data.mjs)). The world's need Go too.
- A change that moves a seed's line shows in `world-group` and `world-one`. Say which lines move and why. `churn` is not among the configurations they run, so after a change to the live link run `node world/sweep.ts --kept --configs churn` too.
- `node world/tally.ts --page client` is in neither set, only in `--nightly` (`world-plants`). Run it, with the ids named, after a change to a site that has a seeded catch.

## 6. Order of work

What this page designs is built, but for: `slow`, a world link that holds back what its client has not read (7.2 item 1); E-62's miss at a raised epoch (7.2 item 23); the live server's log read for a reader below the ring (2.10); and an input to `flow` for a copy that installs a snapshot (7.2 item 19). The rest of the read and write surface is ordered in [SURFACE](../spec/SURFACE.md) 6.

## 7. Risks, open points and owner points

### 7.1 Risks

- **The codec is TypeScript on the hot path.** PERF-09's client half is advice, not a bar.
- **The two applies may still part.** The codec guard draws its cases, so a class it does not draw can split a client's rows from a server's, and M-rows sees only what the world's apps write.

### 7.2 Open points (the builder's)

1. `flow`'s dials are guesses (2.10's table). Closes when a world link can hold back (`slow`) and PERF-11 is read at more than one value of each.
2. Joining checksums (`crc::combine`) has not been timed against reading the bytes again at small batches. If it loses, a `DELTA`'s body gets a checksum of its own, a byte edit to make before SHAPES is fixed.
4. A number step in a key the client reads: no TypeScript writer makes one, since numbers become text (2.3), and the client ends the selection with a named fault. Closes with SHAPES question 34.
8. A `Proxy` of a plain object is written as the object it shows, though `write-surface.3` refuses one. Node can tell a `Proxy` and a browser cannot. Closes when the client checks it on Node alone, or the clause is restated.
12. A call whose every copy was answered "not taken" (`retry`, `no-leader`, `moved`, `gap`) cannot have run, but past its deadline it is told outcome `unknown`, by V5-49's letter. The narrower `refused` is something users read, so it is the owner's; it has not been asked yet.
13. A record of kind 5 or 6, which a reader may skip, does not say its slot in the bytes a client reads. So on a whole's link the client cannot move that slot's cursor and takes a fresh picture. Nothing writes such a record yet. Closes when SHAPES says how a reader finds the slot.
14. A record of a newer epoch reads as a gap on a whole's link: the client subscribes again with its cursor, and a server that resumes it sends the same record again, every 200 ms (`AGAIN_MS`), for ever. On a partition's link it is taken as the next. Nothing raises an epoch yet. Closes in slice 3, whose page must say how a reader crosses one.
15. Bytes in a row are not frozen, since JavaScript cannot freeze them: app code that writes into them changes what every reader of the row sees until its next write. A copy on each read would break `data-store.5`. Closes when `data` or the platform gives bytes that cannot be written, or the API says a reader must not.
16. A partition with its own `SUB` that hands over to a whole connected later meets only the scripted server. The world reaches the other way, a whole that ends under a held row (`selection.5`), on `churn`. Closes when a world client connects a partition first and its whole after.
19. `flow` reads an index past the next as a fault of the whole group. A copy that installs a snapshot skips indexes, so `flow` needs an input that gives each slot's sequence at the snapshot and starts its ring and floors again there. Closes with slice 2's snapshots ([HEAL](../spec/HEAL.md) 2.10).
23. E-62 misses its bar at a raised epoch: 55 to 61 ns on the laptop, against 50 (5.5). Every epoch in use today is 0. Closes with a cut judged by 5.5's rule on a quieter box, or with a laptop reading of the code as it is that holds 50 ns.
24. The client model's lapse part ([models/client](../models/client/README.md)) catches 16 of its 20 planted mistakes, below its bar of 17. It misses a renew's answer matched to the wrong ask (two mistakes), every waiting answer of `#sessions` sent at one commit, and the last renew sent again. The owner took 16 for slice 1, and the bar stays, as missed (V5-56, V5-57; [card 0016](../spec/cards/0016-lapse-plants-bar.md)). Closes when a step that widens the model reads it again and catches 17 or more.
25. A client learns a group's members again only when a link is new or each member it knows has failed (`soft-directory.9` says when they change). One that learned a single member from a server just started (2.2, "Finding"), and stays linked to it while that server is cut from the others, sends its writes there and nowhere else until the cut heals. Closes when a client hears of a change, with slice 2's member changes.

### 7.3 Owner points

5. **What an app is told when its link stops.** A subscription stops for good on `END end`, `bad-cursor` or `expired`, on an item it must understand and does not in a fresh picture, on a version past 2^53, on a number step in a key, and on a refused resource check. Built in slice 4 (spec/READS.md pick 10; 2.8): its links end, `closed` rejecting with the code, or `ended` when it has none, as a one-time read does, and `ready` too if no picture had come; the fault line is printed where some link never had `closed` read. Still open: a name for the item not understood (SHAPES question 33).
6. **`get()` on the root with no whole held** is refused `not-held`, and its hint names `connect()`. (A) Keep the refusal. (B) Run it over `scan()` once slice 8 builds that, and refuse until then.

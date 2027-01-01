# The servers, seen from an app

`f.cluster` says what this process knows of a resource's servers, and what of its own it has open there. This page is step A10 of [SURFACE.md](SURFACE.md) (2.8): what a user writes, what is fixed before the code, and the checks. Words are as SURFACE's "Before you read" has them.

**State.** Its first part is built: what a process knows with no byte more on the wire (`cluster.1` to `.4`). So is health's first row, this process's memory ([MEMORY.md](MEMORY.md)). The numbers only a server has are section 5.

## 1. What a user writes

```ts
const shop = await fero('shop')

shop.cluster.value
// { id: '7c0e…',
//   me: { id: '18d3…', role: 'client', peers: ['127.0.0.1:3376'] },
//   members: ['127.0.0.1:3376', '127.0.0.1:3377', '127.0.0.1:3378'],
//   groups: { 0: { leader: '127.0.0.1:3376' }, 1: { leader: '127.0.0.1:3377' } },
//   links: [{ path: ['tea'], kind: 'connect', count: 2, since: 1798768800000 }] }

shop.cluster.connect((now) => draw(now))         // again at each change
shop.cluster.writes.value                        // the writes on their way, and those that were refused

try { await shop.data.tea.left.set(3, { timeout: '1s' }) } catch (e) {
  if (e.outcome === 'unknown') await shop.cluster.writes.lookup(e.attempt)   // how it ended after all
}
```

**When to use it:** to show who leads, to find a link nobody ended, to show a write that waits, and to learn how a write ended whose answer never came. To look at a whole project from a terminal, `fero ls`.

## 2. Fixed before the code

1. **`value` is this process's own state** (`cluster.1`). Reading it makes no trip and asks no server, so it is as new as the last answer that said who leads, or as the second when something listens (pick 7). It is frozen, deeply, and it is the same object until something in it changes, then a new one. It is made when it is read, so an app that never reads it pays nothing for it.
2. **`id`, `members` and `groups` are `undefined` until a server has answered** (`cluster.2`), never an empty list. Then they are what the last answer said: `members` are the servers that hold a copy, and, of those that share a folder, each that lives, in an order that stays. A `leader` is the one this process sends to: what an answer said last, or `null` from the moment it was found not to lead until another is known. A server this process could not reach stays `null` while the others still name it, as they do for a second or so after a leader dies: it is shown again once this process has a connection to it, or a write of its group was taken. After `close()` the value throws `ended`, as a link's does.
3. **A server is named by its address**, `host:port`, as `hosts` and `fero ls` name it. `peers` are the ones this process has a connection to now.
4. **`links` is what this process has open** (`cluster.3`): each path once for each kind, with how many there are and the time the oldest was opened. The kinds are `connect`, `changes` and `hold`, an open's `hold: 'all'`. They stand in the order of their paths. A `get()` or a `past()` on its way is none: it ends by itself. A link fero opened for itself is none either.
5. **`writes.value` is a list of the writes and method calls that are not committed** (`cluster.4`): `{ attempt, key, state, code? }`, and `method` on a call. First those that ended, then those on their way, each the oldest first. `state` is `pending` from the call on; `refused`, with its `code`; or `unknown`, when its caller was told so, and its answer is still to come or never will. One that commits leaves the list, since its caller was told. The last 100 that ended so stay.
6. **`lookup(attempt)`** takes the `attempt` an error carries, and gives a promise of that write's row once it has ended: `committed`, with its `version`, or `refused`. It waits while fero still asks. An attempt this process did not make, or has forgotten, gives `undefined` at once: this process cannot say. It forgets one that simply committed as it ends, since its caller was told, and of the others all but the last 100.
7. **`connect(fn)`**, on `cluster` and on `writes`, follows a link's rules: the first call a microtask after it returns, then one a microtask after something changed, for all that changed before it, with the value then. While something listens to `cluster`, the client asks one server it is connected to, once a second however many listen, who leads and who the members are: the question each link begins with. Otherwise an app that only watches would never hear of a leader that died, or of a server that came. `signal`, `until`, `disconnect()` and `close()` end it. A throw in `fn` is one line of the fault printer.
8. **What is not known is not there.** Which servers vote in a group, `writable`, each copy's lag, memory and clients, and all of `health` but this process's own row come from a server (section 5). Until they do, no field stands for them, so none reads as a good state that nobody checked.
9. **On a server's handle** `id`, `members` and `groups` are read from its own health at each read of `value`, with no trip, so they are never `undefined`. A server that reads along names the one of its folder that leads. `me` is `{ id, role: 'server' }`, its `id` this server's address, so `groups[0].leader === me.id` says whether it leads. Each group has the `lag` of this server's copy too: how many committed entries its rows do not show yet, 0 but for a moment, or while it catches up. There are no `links`, as a server's handle opens none, and no `peers`, as health names no address. Health tells nobody when it changes, so `connect(fn)` looks once a second too. A person watches it, so a second is no key. `writes` are those of the process's server, its handlers' among them.

## 3. The checks

Written before the code; each plant must turn the named check red.

- **C1, the value** (`client/test/cluster.test.ts`): the fields before a server answers, after, after a leader moves and after a link is lost; the same object while nothing changed and a new one after; frozen to its leaves; `ended` after `close()`. Plants: `cluster.1` off, the one object changed in place; `cluster.2` off, empty lists for what is not known.
- **C2, the links**: seeded opens and ends of links on rows, fields, rooms, the whole and logs, against a plain count by path; a loop that broke; a link ended by its signal. Plant: `cluster.3` off, a path counted once however many are open.
- **C3, the writes**: one on its way, one committed, one refused, one that timed out and then committed, one that timed out and then was refused, a method call; the last 100; `lookup` of each, before and after its end, of another process's and of one long gone. Plant: `cluster.4` off, a refused write leaves the list.
- **C4, `connect(fn)`**: one call however many changes came before it; none when nothing changed; each way it ends; a throw in `fn`; one question a second while something listens and none else, and a leader that moved heard by it alone.
- **C5, a real server** (`server/test/cluster.test.ts`): three servers and a client that only watches: one is killed, and the client names the next leaders the servers name. The same with three servers of one folder: client and servers name all three, then the two left, and who leads each group.
- **C6, one app** (`examples/19-cluster`): a page of who leads, and a link that was forgotten, found.

**The costs, set before any run, and as read** by [cluster.bench.ts](../client/test/cluster.bench.ts) on the cloud box *(provisional)*.
- A `get()` and a link's commit run no line of this. A write that commits runs one check at its start and one at its end, whether anyone looks, and makes nothing.
- Reading `value` when nothing changed: under 0.1 µs. 0.01.
- Making it anew with 1,000 links open: under 0.5 ms. 0.37.
- On a server, a read of `value` asks each of its kernel threads: 0.15 ms with 21 tables, at no bar.

## 4. The order

1. This page. 2. The client's value and its links. 3. The writes and `lookup`. 4. `connect(fn)` and the types. 5. A server's handle, and the real servers. 6. The example, and the pages of record.

## 5. Left for later

- **What only a server knows**: who votes in a group, whether its writes are open, each copy's lag, memory and clients, writes a second, and health's rows with what to do about each. A client has to hear it. Two ways are open (SURFACE 7.2 item 8): a field of the answer to a ping, sent only to a client that looks; or a system resource it links to. Either is a shape of bytes, and health's rows are slice 2's.
- **The memory guard's end on a server**: slice 2's shut writes ([MEMORY.md](MEMORY.md), "Left for a server").

# What a process may hold

A link on a whole resource keeps every row of it in this process, and no feature has a fixed limit of rows. The limit is this process's memory. This page is the second half of step A10 of [SURFACE.md](SURFACE.md) (2.8): the guard that ends such a hold, with an error the app can read, before the computer or Node ends the process (`memory-guard.1` to `.7`). Words are as SURFACE's "Before you read" has them; a **whole** is a resource's rows held by a link on its root or by an open's `hold: 'all'`.

**State.** Not built yet.

## 1. What a user writes

```ts
const shop = await fero('shop', { hold: 'all', memory: '2GB' })       // or FERO_MEMORY=2GB
// does not fit: the open rejects, not-held

const all = shop.data.connect()
all.closed.catch((e) => e.code)                                       // 'not-held', if it grows past it later

shop.cluster.value.health
// [{ kind: 'memory', severity: 'warn', since: 1798768800000,
//    message: 'this process uses 1.7 GB of its 2 GB', fix: 'End links …' }]
```

**When to use it:** give `memory` where a process holds a whole resource and shares its computer, or runs in a container with a limit. With none given the guard still keeps Node's own limit (pick 1). A process that links rows and rooms needs neither.

## 2. Measured before the code

On the cloud box with Node 22.23 *(provisional)*, over 500,000 to 1,000,000 rows of five fields.
- Node's `gc()` frees the heap and gives the computer nothing back: with 490 MB used and 121 MB live it stayed at 490. The collection V8 makes when it is told that memory is low took it to 198. So the guard asks for that one. It took 0.3 s for 1,000,000 rows, twice the other.
- After many writes the process used 2 to 2.6 times what was live. So a reading at the line says little until a collection has run.
- Reading what the process uses takes 2.3 µs.

## 3. Fixed before the code

1. **Two limits.** What the computer sees the process use (RSS) against `memory` (`memory-guard.1`); and V8's heap against the most this Node gives it, since past that Node ends the process whatever `memory` says. The guard goes by the one that is nearer. With no `memory` in any layer the second is the only one. *Without it* a whole that outgrows the heap kills the process, and no code of the app's runs.
2. **When it looks:** as a whole is opened; while one is open, after each 256 KiB taken from the links; and once a second while one is open or `memory` is given, since an app makes garbage of its own. A process with neither never looks.
3. **The line is 95 %**, as the number a user gives is the most, and some room is used between two looks. Health warns from 80 %.
4. **At the line, in this order:** what no link uses goes first, the rows that closed selections left (`share.3`) and the selections that only linger (`share.2`). Then one collection (`memory-guard.5`). With less than 90 % used after it, nothing ends. Else one whole ends, and it begins again from the collection, until it is under 90 % or no whole is left. 90 and not 95, so that a whole that only just fits is not collected at every look.
5. **The whole opened last ends first** (`memory-guard.6`): most often it is the one that did not fit, and the order of the calls is the app's own, the same in each run. By size, two that grow side by side would swap places from run to run.
6. **A whole that will not fit is refused as it opens** (`memory-guard.2`). Where the process is past the line already, and pick 4's first two steps do not help, nothing is asked of a server. Where the line comes inside its first picture, it is the last opened, so it ends before it was ready. Both reject the open, or the link's `ready` and `closed`, with `not-held`. No server says beforehand how big a resource is, so the second is the common one.
7. **What ends with it** (`memory-guard.3`): each link on that root, with one error; its `closed` rejects, a loop over it throws, and its `value` throws `ended`. Its rows go in the same turn, but for those another link holds, which subscribes for itself (`selection.5`). The resource stays open: writes, `get()` of a row and links on rows go on. fero does not open the whole again by itself, as it would only end again.
8. **With no whole left** the guard ends nothing more: a link on a row is the app's choice of rows. Health goes on warning.
9. **`health`** in `f.cluster.value` is a list, empty when all is well: rows `{ kind, severity, since, message, fix }`. It says what this process knows of itself, so it is there before a server has answered. A `memory` row stands while 80 % or more is used as of the last look.
10. **`memory` is the process's key**, a size from `'64MB'` up, read as its client starts; a later open that gives another is refused `config`, as for `project`. A browser tells a page nothing of its memory, so there the key is refused and nothing is guarded.

**Left for a server.** On a server every row stands in the row store, outside JavaScript, and a whole read there shares it, so ending one frees almost nothing. Its `memory` warns only; what ends growth there is to refuse writes `read-only` (`memory-guard.4`'s second half), by slice 2's write gate. So do the rules for a process that leads groups: it skips the collection (the end of `memory-guard.5`), and warns of one that took over 0.5 s (`memory-guard.7`).

## 4. The checks

Written before the code; each plant must turn the named check red.

- **M1, seeded runs** (`client/test/memory.test.ts`): 200 seeds of a process with three to six wholes that grow and shrink, kept rows, and the app's own garbage, over a modelled memory where a collection frees exactly the garbage. Against a plain model of pick 4: what is live never stays past the line once a look is over while a whole is left; none ends where a collection would have been enough; they end the last opened first; and no row of an ended one is left. Plants: each of `memory-guard.1`, `.3`, `.5` and `.6` off.
- **M2, one of each** in the same file: refused at its open, in its first picture, and long after; the links and the loop that end, the row's link that goes on; the warning, its `since`, and its end; no look at all with no whole. Plant: `memory-guard.2` off.
- **M3, a real process** (`server/test/memory.test.ts`): a client with `memory: '160MB'` opens 300,000 rows with `hold: 'all'`: the open rejects `not-held`, the process lives on, and a smaller whole beside it stays. Without the key and with a small heap (`--max-old-space-size`) the same, where Node would have ended the process.

**The costs, set before any run:** a process with no whole pays one check for each run of bytes it takes. With one, under 5 µs for each 256 KiB taken.

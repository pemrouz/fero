# What the agent apps found

**Throwaway sketch.** A top-down sketch (card 0021's light track) on fero v5 at `8e0fa66b`. Nothing
here is product code, a promise or a gate. Times are from the cloud box and provisional.

## What ran

An agent guide ([guide/SKILL.md](guide/SKILL.md)) says how to build on fero v5 today. Four
coding agents were each given the guide and one app idea, and nothing else. Each built the app on
three real servers, wrote a check that kills a leader mid-run, recorded its traffic and replayed
it on a fresh cluster, and ran `trace` and the viewer on the servers' dirs. Two ran at a time.
The guide was fixed after the first two, and again after the last two.

| app | guide | agent time | fero source reads | check | replay on a fresh cluster |
|---|---|---|---|---|---|
| [bookings](bookings/NOTES.md): rooms, slots, races | first | 15 min | 6 | `ok`, 17 s, a leader killed | same answers and end state |
| [stock](stock/NOTES.md): stock, orders, a job queue, a worker killed | first | 17 min | 4 | `ok`, 21 s, a worker and a leader killed | same answers and end state |
| [chat](chat/NOTES.md): rooms, live posts, unread counts, a project page | second | 10 min | 2 | `ok`, 15 s, 5 runs in a row | same answers; order differs (by design of the replay) |
| [agentlog](agentlog/NOTES.md): an agent's tool log, shared memory, a backtest | second | 12 min | 4 | `ok` 7 of 8 runs (the eighth: bug 1 below) | backtest names what a changed deriver moves |

All four apps work. The guide was enough to start; each agent read fero's source where the
guide was silent, fewer times with the fixed guide. Each check bites: planted mistakes (a
missing version guard, a double booking, a broken order) turn it red.

## Bugs in what is built (slice 1)

1. **A client process can exit in the middle of a write.** The client's timers never keep Node
   alive (`client/src/world.ts`). While its link is down, a script that only awaits a write has
   nothing holding the loop, and Node exits with code 13, with no answer and no error. All three
   agents of one run died this way after a leader kill. Example 01's client hides it with a
   `setInterval`. The hosting sketch saw the same cause at a client's start. Ask: hold the loop
   while a write, a call or an open is in flight, and let go at `close()`.
2. **The viewer's check fails on a run with a kill.** A killed server loses its tape's last buffer
   (SHELL 2.9 says so), and `view --check --real` then fails on a write the killed leader sealed
   just before it died. Seen by three of the four apps, on some kill runs. `trace` still says ok.
   The lost part is the one most wanted after a crash.
3. **The viewer follows only part of an app.** It follows client writes and servers' own writes,
   not method calls, their handlers' writes or derived writes: 94 to 111 of about 250 writes in
   the chat app.

## Asks of later stages

| ask | who hit it | stage |
|---|---|---|
| **A version on every read** (`get`, `connect`). The biggest ask: all four apps built a mirror deriver only to learn versions, which doubles writes and makes clients wait for the mirror. | all four | read surface (4) |
| Reads inside a method. A booking or an order cannot check and write in one step on the leader. | bookings, stock, chat | read surface (4), or say where |
| An "only if absent" guard and field guards. Seeding slots, a safe retry after `unknown`. | bookings, chat | read surface (4) |
| Operators on a client's lens (`filter`, `length`), or a partial connect. Each client holds every row to count unread messages. | chat, agentlog | read surface (4) |
| A browser client's live link. The project page needs a Node process in between. | chat | read surface (4) |
| Counts kept for you. A deriver sees one record and cannot read, so each count is "one row a fact, every reader counts again". | all four | served views (5) |
| A queue with leases tied to client sessions, so a dead worker's job comes back when its session lapses, not by a wall-clock guess. Locks with fencing. | stock | libraries (6) |
| Once calls: a retry after `unknown` that cannot land twice. | chat, agentlog | libraries (6) |
| Writes to two rows at once. Each app reshaped its rows to avoid it. | stock, bookings | libraries (6), sagas |
| Health over the network, a project's list of resources, which group holds a key. | chat, agentlog | groups that heal (2): health in full, soft directory |
| The viewer on killed runs, and on methods and derived writes (bugs 2 and 3). | all four | debugger, recordings half (4) |
| A live tail of writes, calls and refusals as data. A derived write fero refuses shows only on a server's error stream. | chat, bookings | debugger, live half (7) |
| A project console: the eight pieces in [chat's notes](chat/NOTES.md#project-view). | chat | hosted (9) |
| Replay recorded calls in their commit order against changed code. Two apps built a weaker one by hand. | chat, agentlog | agent platform (10); the AI sketch's asks |
| An "add" write and an append that answers a position. | agentlog, chat | not placed in any stage we found |

Smaller points for slice 1's pages: a method has no `ctx.key` (`String(ctx.at)` is
`resource.key`); a deriver's `e.value` is undefined for a field write; `fero.spawn` always echoes
child output; `health().leader` counts from 1 while `me` counts from 0.

## Do agents need a project view?

Yes. The chat agent built a mock console on the box (`chat/view.ts`, a sample in
`chat/view-sample.html`): servers up or down, each group's leader, term, commit and applied
point, deriver lag, and every resource's rows live. It was the quickest way to see a kill and the
new leader. Only the rows came from the public API. Leaders, terms, the resource list and up or
down came from files each server wrote, since `health()` works only inside a server. A real
console needs the eight pieces in [chat's notes](chat/NOTES.md#project-view). A mock on the
laptop works the same way, with the same faked parts.

## Fixes made to the guide

After the first two apps:

- A field write needs the row to exist (`absent-row`); objects below it are made.
- No read gives a version; the mirror deriver pattern; `if: { version: '10' }` means "never
  written".
- `String(ctx.at)` is `resource.key`; a method's one read is the server's own `data`.
- A deriver's entry: `e.value` only for whole-row sets, `e.rec`'s shape, no state in memory,
  refused writes on the error stream, the target lags.
- `fero.spawn` echoes output; the viewer on killed runs; replay at another pace.

After the last two:

- Keep a timer in every client until `close()` (bug 1).
- `unknown` can come fast; the keyed-retry pattern; failovers are mostly invisible.
- `health()` lists fero's own groups and works only in the server process; where example 01
  prints it.
- What the viewer follows, and how to pick a write; a field write copied with its version.
- Versions seen so far sort by length, then as text, but that is not promised.

Not settled, for the owner or slice 1's pages: whether versions may be compared, whether a
method may read its server's own `data`, and whether `if: { version: '10' }` is meant for users.

# chat: group chat on fero v5, and a local project view

## What I built

A group chat with rooms, members and messages, and a small local web page that shows the running
project.

- `server.ts`: one of 3 servers. Resources: `rooms` (one row per room, each message a field
  `msgs.<id>` of that row, written by the method `post`), `members` (`<room>~<client>`), `reads`
  (`<client>~<room>`: the client's read mark), and `feed`, which a deriver makes from `rooms`: the
  same messages, each with `v`, the version of the record that wrote it. Every message of a room
  is a field of one row, so it goes through one group, and the versions of that group give the
  room one order. Each server also writes its `health()` to `<root>/health-<n>.json` every 250 ms
  for the page.
- `client.ts`: reads its actions (JSON lines: make, join, post, read, pause), does them one at a
  time, writes each answer (with its time in ms) as a JSON line. Holds `feed`, `reads` and
  `members` live and keeps an unread count per joined room: messages by others ordered after its
  read mark, the mark as fero holds it. A post answered `unknown`/`timeout` is read back from the
  row (up to 3 s) and posted again with the same id if not there.
- `gen.ts`: the traffic, from a seed (3 clients, 3 rooms, 60 posts each, reads and pauses).
- `promises.ts`: promises 1 to 3 over the clients' end states and answers. `bite.ts` breaks each
  promise in a recorded run's files and checks that the check catches it (6 of 6 caught).
- `check.ts`: 3 servers, 3 clients, the traffic, a SIGKILL of the leader of `rooms/0` a third of
  the way in, a restart, the promises, the servers agreeing on each group's applied point, then
  the project view (one fetch: it must name the 4 resources and each group's leader).
  `--replay` runs the recorded actions on a fresh cluster at full speed and compares.
- `view.ts`: the project view on 127.0.0.1:47439, plain `node:http`. `view-sample.html` is one
  copy of its page, saved by a record run.

## How to run it

From this folder (the box already has fero built and `data` linked):

```sh
node check.ts              # record: new traffic, a leader killed and restarted; ends ok (~15 s)
node check.ts --replay     # the recorded actions on a fresh cluster at full speed; ends ok (~5 s)
node check.ts --no-kill    # the same traffic, no kill (a clean tape for the view check)
node bite.ts               # the promises catch 6 broken copies of the recorded run; ends ok bite
# the tapes (from the fero folder):
./target/release/examples/trace --out /tmp/fero-sketch-chat/trace-record /tmp/fero-sketch-chat/run-record/{1,2,3}
node world/view.ts --check --real /tmp/fero-sketch-chat/trace-record
# the page by hand, on a running cluster (servers from check, or started by hand):
node view.ts /tmp/fero-sketch-chat/run-record     # then open http://127.0.0.1:47439/
```

Run data: `/tmp/fero-sketch-chat/rec` (the recording: actions, answers, end state),
`/tmp/fero-sketch-chat/run-<mode>` (server dirs, health files, client answers and states).

## Results

Record run (with the kill), last lines:

```
chat record: 180 posts, 180 done, 0 refused; rooms dev 84, lobby 48, ops 48;
leaders at start {"rooms/0":3,"rooms/1":2,"feed/0":1,"feed/1":3}; server 3 (leader of rooms/0) killed at 95/275 answers; rooms/0 led by server 2 989 ms later; server 3 up again in 7543 ms;
unread {"c1":{"dev":1,"lobby":0,"ops":0},"c2":{"dev":1,"lobby":0},"c3":{"dev":9,"ops":3}}; view named 4 resources and 8 leaders;
14.7 s
ok
```

Five record runs passed. A new leader took over in 0.7 to 1.0 s; the killed server came back in
about 7.5 to 8 s (the lease wait). Posts stalled up to about 1 s at the kill (median 3 ms). In one
run a post came back `unknown` after only 2 ms; the read-back did not find it, the client posted
it again with the same id, and it was then done (3 s in all). Before I added that read-back, the
same case made the replay's end state differ from the recording (the message was in the replay
and not in the recording): see Wrong first.

Replay (`--replay`, same actions, fresh cluster, full speed, no kill):

```
replay: 275 answers the same, 0 differ; end state (messages per room, members) the same;
room order the same in 0 of 3 rooms; unread recorded {"c1":{"dev":1,...}}, now {"c1":{"dev":9,...}}
ok
```

The promises hold in the replay too, but the interleaving of the three clients differs, so each
room's order and the unread counts differ from the recording. That is right for this app (the
order is whatever fero committed), but it means this replay is not a backtest of order. Each
sender's own posts stay in its order in both runs (checked).

Trace and view on the servers' dirs:

```
record (with the kill):  ok trace: 3 servers, 4 lives, 0 gaps
  view: 111 writes done (27 own), each found once and in time order ... ok view: 1 traces, 111 writes
replay:                  ok trace: 3 servers, 3 lives, 0 gaps
  view: 94 writes done (19 own) ... ok view: 1 traces, 94 writes
no kill:                 ok trace: 3 servers, 3 lives, 0 gaps; ok view: 1 traces, 94 writes
```

`view --check --real` passed on both kill runs I tried it on, too. But its count (94) is far
below the app's traffic (180 posts + 71 other writes + the feed's derived writes): as far as I
can tell it follows the clients' `set` writes (3 makes, 7 joins, 61 reads = 71, plus about one
session write per client) and the servers' own writes. The 180 method calls, the writes their
handlers make and the derived writes do not seem to be checked by it.

## Stuck

Not stuck for long anywhere; the guide was enough to get a working app on the first run.

- About 5 min: how to order a room's messages. The guide says versions are text but not how they
  compare. I probed: `'11', '13', ..., '19', '1B', '1D', '1F', '1H', '1K', '1N'` (a length digit,
  then base-32 digits that skip I, L, O). I compare by length, then as text. It works, but it
  rests on a form the guide does not promise.
- About 3 min: where a check gets each group's leader. The guide points at
  `examples/01/check.ts`, but the lines it parses are printed by `examples/01/server.ts`.
- About 3 min: what `view --check --real` counts (see Results and Source reads).

## Wrong first

- My replay first failed on a post the recording had answered `unknown` in 2 ms, at the kill: it
  had not committed, the replay's had. My client did nothing on `unknown`. The guide's line
  ("it may have committed: read the row to learn; fero did not send it again") was right and led
  to the fix (read back, then post again with the same id). The guide could show that pattern.
- My replay compare first counted "who made the room" (`made: true/false`) as an answer
  difference; that is a race by design. Mine, not the guide's.
- An `if / else if` slip in check.ts that made a record run look for a recording. Mine.
- Nothing the guide led me into. One thing it did not warn about: `health().groups` also lists
  fero's own groups `#groups/0..1` and `#sessions/0..1`.

## Missing API

- **One order for a room's messages.** No append, no counter, no sequence. Workaround: every
  message is a field of the room's row (one group), and a deriver copies each with its record
  version into `feed`; clients sort by that version. Ask: an append verb that answers a position,
  or a documented, comparable version on reads.
- **A version on reads.** The `feed` resource exists only to carry versions to clients: every
  message is stored twice. Ask: `connect` / `get` that give each row's (or field's) version.
- **An idempotent retry.** After `unknown`, a second post with the same id cannot double the
  message (it is keyed by id), but if the first did commit, the second moves it to a new place in
  the order. There is no "only if this field is absent" condition. Ask: field conditions, or
  fero resending with the same attempt so the server can drop the copy.
- **Membership checks in `post`.** A handler cannot read, so `post` cannot refuse a non-member.
  Workaround: the client only posts in rooms it joined. Ask: reads inside methods.
- **Unread counts without holding everything.** Operators are refused on a client's lens, so each
  client holds every room's whole history and counts in its own code. Ask: client operators
  (`filter`, `length`) or a partial connect (a row's fields after a version).
- **A replay that keeps the order.** My replay reruns the clients at full speed, so the
  interleaving (and so each room's order and the unread counts) differs. Ask: replaying recorded
  calls in their commit order against changed method code (section 6 says not built).
- **Server state over the network** (for the project view, below).

## Source reads

- `examples/01/server.ts` and `client.ts`: the guide points at `check.ts` for finding leaders,
  but the `leads <res>/<g> (term T)` lines it parses are printed by `server.ts` (from
  `health()`); I copied that print loop. Also looked at how the client prints its record.
- `world/view.ts` (around `writes()` and `checkTrace`): to learn why the view check counted 94
  writes in a run of 180 posts. It follows client writes arriving on a link and the servers'
  own writes; method calls do not seem to be among them.

No other source reads: the method's ack (`await ctx.at.x.set()` gives `{ version }`), the field
write's deriver entry (`e.rec.path`, `e.rec.value`) and the deriver's `lag` (a number, 0 when
caught up) I learned by running them.

## Guide fixes

1. Section 2: `health().groups` also lists fero's own groups (`#groups/0`, `#groups/1`,
   `#sessions/0`, `#sessions/1`); filter by your resource names.
2. Section 3, "Versions are text": say whether versions of one group compare, and how. Seen:
   a length digit then base-32 digits, so "shorter first, then as text" is commit order. If that
   is promised, say so (it is what lets an app give a room, a log or a queue one order). If not,
   say "do not compare versions".
3. Section 4: show that a write inside a handler can be awaited for its ack and its version
   returned: `const ack = await ctx.at.msgs[id].set(m); return { v: ack.version }`.
4. Section 5: show a field write's entry and how to copy it: `e.value` is undefined, so use
   `e.rec.path` and `e.rec.value` (`feed.set([e.partition, ...], { ...e.rec.value, v: e.version }, { from: e })`).
   Say what `lag` is (a number; what unit?).
5. Section 6: "look at `examples/01/check.ts`": add "and the print loop in
   `examples/01/server.ts`, which the check reads leaders from".
6. Section 6: say what `view --check --real` covers. As far as I can tell, client `set` writes
   and server-own writes, not method calls, their handlers' writes or derived writes; an app
   whose traffic is mostly methods gets little from it. (Also: it passed on both of my SIGKILL
   runs, so "can fail" is right but not "will".)
7. Section 3 or 8: show the `unknown` pattern in code: read the row back for a few seconds, and
   write again only if it is not there, with a write that is safe twice (keyed by an id). Note
   that `unknown` can come back in milliseconds when a leader dies, not only after a timeout.
8. Section 7: add "no health or status over the network: `health()` works only inside a server
   process; no list of a project's resources; no way to learn which group a key is in".

## Project view

The owner asked whether a developer needs a way to see a fero project, like a hosted console, and
suggested mocking it locally. I built one: `view.ts` (port 47439), one copy in
`view-sample.html`. It shows the servers (up or down), each group's leader and term with each
server's role, term, commit and applied point, the deriver and its lag, and every resource's rows
live (the page swaps in a new part every second; the feed shows each room's last 8 messages in
the agreed order). Yes, a developer needs this: it was the quickest way to see the kill and the
leader moving, and which server had caught up.

What I could get from the public API, and what I faked:

| piece | from | how |
|---|---|---|
| rows, live | public API | a client process: a whole-resource `connect` on each resource |
| row counts, last change | public API | counted from the rows the page holds |
| list of resources | FAKED | each server writes its list to `<root>/health-<n>.json`; no API lists a project's resources |
| groups, leader, term, commit, applied per server | FAKED | `server.health()` works only inside the server process; each server writes it to its health file every 250 ms and the page reads the files |
| server up or down | FAKED | its health file is older than 2 s |
| deriver lag | FAKED | `fero.derive(...).lag` is in-process only; written to the health file |
| a row's version | partly | only for messages, because the app's deriver copies them into `feed` |
| which group (so which leader) holds a row | not shown | no API maps a key to its group |
| methods of a resource, recent calls, errors | not shown | not exposed; refused derived writes go only to a server's error stream |

What a real console would need from fero:

1. Health over the network: per server and group, role, leader, term, commit, applied, lease,
   and the server's own up time. Today it is an in-process call.
2. A project directory: its resources, their methods and derivers (and the hosts), so a console
   (and a client) does not need them handed over.
3. Key to group: which group, so which leader, holds a row.
4. Versions on reads, so a console can show each row's version and when it last changed.
5. Paging or `scan` on a client: the page holds every row of every resource in memory; a real
   project is too big for that. Client operators (`filter`, `limit`, `length`) would do too.
6. A live tail of writes and calls per group (who, what, answer, time), and refusals (derived
   writes fero refused) as data, not only on a server's error stream. Today the tape gives this
   only after the servers stop, through `trace` and `world/view.ts`.
7. Deriver status over the network: lag, last mark, errors.
8. A browser client's live link (not built): my page needs a Node process in between and polls
   it. Sign-in and permissions too, before it could be hosted.

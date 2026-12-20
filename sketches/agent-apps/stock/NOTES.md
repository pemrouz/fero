# stock: a shop's stock and its job queue, on fero v5

## What I built

A shop on three fero servers. Five resources:

- `items`: a row per item, `{ stock, taken: { <order>: qty }, last }`. Its method `order` takes
  stock for one order, at most once per order, and never below zero.
- `itemsv` (derived from `items`): the same row plus `v`, the version of the record it copies.
- `low` (derived from `items`): the low-stock list, a row per item whose stock is under 5.
- `jobs`: a row per accepted order. `what` comes from a deriver on `items`; `claim` and `done`
  come from the workers.
- `jobsv` (derived from `jobs`): the same row plus `v`, so a worker can guard its writes.

Files: `server.ts` (one server), `shop.ts` (runs a JSON-lines actions file, writes a JSON-lines
answers file), `worker.ts` (takes jobs, works each 150 ms, marks it done), `shared.ts`,
`check.ts`.

How an order works: the shop calls `items.data[item].order({ order, qty })`. The method runs on
the row's leader. It reads the row and its version from that server's `itemsv` (a method cannot
read its own row), answers at once if the order was already taken, refuses if stock is short,
and else writes the whole new row with `if: { version }`. On `conflict` it waits for the mirror
to move and tries again. The stock and the list of orders it was taken for are in ONE row, so
one guarded write both takes the stock and records the order: there is no two-row step that can
go half wrong. A deriver on `items` then makes the job row for the order named in `last`.

How a job is taken and given back: see "Missing API".

## How to run it

From this folder (fero built, `data` linked):

```sh
node check.ts /tmp/stock-run           # about 20 s; ends `ok` or `FAIL <why>`
# then, from FERO, trace and the viewer on run A (with the kills) and run B (the replay):
./target/release/examples/trace --out /tmp/stock-trace-a /tmp/stock-run/a/1 /tmp/stock-run/a/2 /tmp/stock-run/a/3
node world/view.ts --check --real /tmp/stock-trace-a
./target/release/examples/trace --out /tmp/stock-trace-b /tmp/stock-run/b/1 /tmp/stock-run/b/2 /tmp/stock-run/b/3
node world/view.ts --check --real /tmp/stock-trace-b
```

By hand: `node server.ts <1|2|3> <root>` three times (wait for `ready` in each), then
`node shop.ts <actions.jsonl> <answers.jsonl> [<pace ms>]`, `node worker.ts w1` and
`node worker.ts w2`. Type `dump <file>` into the shop to get its live view of items, low and
jobs as JSON in that file.

What the check does. It writes a seeded actions file: 6 items with start stock 20 to 59, then
100 orders of 1 to 4. **Run A**: three servers, the shop (40 ms between actions), workers w1
and w2. When w1 prints `working <job>`, the check kills w1 with SIGKILL and starts w3. When the
shop has answered 30 actions, it kills the leader of `items` group 0 with SIGKILL and starts it
again on its dir. At 70 answers it checks the low list against the stock mid-run. When the shop
is done and every job is done, it checks:

1. Every answer equals a one-at-a-time model of the shop (so no answer shows stock below zero);
   each item's end stock is its start minus its accepted orders; each item's `taken` is exactly
   its accepted orders.
2. The jobs are exactly the accepted orders, each with the right item and qty; every job is
   done; no job has two `done` lines from workers; a job marked done by a worker that never said
   so must be the killed w1's; the job w1 held when killed was done by another worker.
3. The low list is exactly the items with stock under 5: at the end, and in some picture within
   a second at 70 answers.
4. All of the above, after the leader's kill and restart (both happen inside run A).

**Run B** (the replay): a fresh cluster, the same actions file, no pause between actions, two
workers, no kills. It checks 1 to 3 again, then that the answers file is byte for byte run A's
and the end state is run A's (items, low, each job's `what` and whether it is done; not who did
it).

## Results

The check's last lines (two runs in a row, both green, then once more after a change):

```
run A: 88 accepted, 12 refused, 88 jobs done once, low 4 items; w1 killed on o1; server 2 (leading jobsv/1 low/1 jobs/0 itemsv/0 items/0 jobs/1) killed and ready again in 9.6 s; 0 shop retries
run B (replay): 88 accepted; answers and end state equal run A's
20.8 s; dirs in /tmp/fero-sketch-stock/run
ok
```

The check bites. Two planted mistakes, each run once, then put back:
- Workers with no version guard on `claim` and `done`: `FAIL a: job o23 was marked done by w3
  and w3`. With no guard, a worker took again a job it had just done, because its mirror was
  behind.
- The `order` method with no version guard: run A still PASSED (40 ms between actions gave the
  mirror time to catch up), and the REPLAY caught it: `FAIL b: answer 14 is {... "stock":21},
  the model says {... "stock":18}`, a lost update at full speed. Replaying at another pace is
  what found it.

Replay: answers and end state equal between run A (kills, 40 ms pace) and run B (no kills, no
pace). This works because the shop runs one action at a time, so its answers do not depend on
timing. Who did each job differs between runs, by design. The leader kill caused no `unknown`
answer at the shop in these runs ("0 shop retries"), so the retry path is written but not
exercised.

trace and the viewer:
- Run A: `ok trace: 3 servers, 4 lives, 0 gaps`. `view --check --real`: **FAIL**
  `server 0 life 1 link 3's write 12, to jobs: its ask: no batch proposed holds it`. The same
  kind of failure in two separate runs. Viewing that write (`--write 0/1/3:12`) shows it was
  answered code 0 and committed at about 1.8 s, just before the leader of `jobs/0` was killed;
  "judged and sealed: none". My guess: the killed leader sealed it, and its tape lost its last
  part at the SIGKILL. So `--check` may not pass on a run with a SIGKILL. Not checked further.
- Run B (no kills): `ok trace: 3 servers, 3 lives, 0 gaps`;
  `ok view: 1 traces, 772 writes` (581 own: most writes are the four derivers').

## Stuck

1. The method answered `no such item` for every order (about 2 min). `String(ctx.at)` is
   `items.apple`, not `apple`. Found by returning it in the method's answer, then read the lens
   code (source read 2).
2. Job rows never appeared (about 1 min). The deriver's field write `jobs.set([order, 'what'],
   ...)` to a new row was refused `absent-row`; the server printed it. Made it a whole-row set.
3. The killed worker's job was never done, then workers spun on `conflict` (about 6 min, the
   longest). The `jobsv` mirror never showed a claim: for a field-write record `e.value` is
   `undefined`, and my deriver skipped such records. Found by printing each record: `e.rec` is
   `{ type: 'update', rows: [key], path: [field], at: null, value }`. Now the mirror makes the
   same field edit, then sets `v`.
4. The check's output flooded with 60 KB of JSON (about 1 min): `fero.spawn` echoes every child
   line, and the shop printed its state on stdout. Now the shop writes it to a file.

## Wrong first

- `String(ctx.at)` as the row key: the guide's method example uses it that way.
- A field write to make the job row: the guide says "missing objects on the way are made", which
  I read as "the row too".
- `e.value` in a deriver on a resource that takes field writes: the guide says it is "its value
  now". It is `undefined` for a field write.
- My own: a worker that retried a `conflict` at once, with no wait: about 200,000 conflicts in
  30 s. Now it waits until the mirror's version of that job moves (or 500 ms).
- My own: a random draw from the low bits of a small LCG gave every order qty 1.
- My own, caught before running: my first plan kept the method's view of each row in memory,
  fed by the deriver. A restarted server's deriver starts from its marks, not from the first
  record, so that map would miss old rows. A derived resource (`itemsv`) read through the
  server handle's `data` survives restarts.

## Missing API

**Take a job so no other worker takes it.** fero has no queue, no lock and no read that gives a
version. What I did: a deriver mirrors `jobs` into `jobsv` with each row's version as a field
(`v`). A worker reads `jobsv` live, picks a job with no `done` and no live claim (none, or
`claim.until` has passed), and writes `jobs[job].claim = { by, until }` with
`if: { version: v }`. Of two workers that read the same version, one wins and the other gets
`conflict`. It marks the job done with `if: { version: <its claim's ack version> }`, so a worker
whose claim ran out, and whose job another worker took, is refused: a job is never done twice.

**Give a dead worker's job back.** A lease by wall clock: `claim.until` is now + 2 s. A worker
that dies just stops. Once `until` passes, the job looks open again, and another worker claims
it with a guard on the version that holds the dead claim. Costs: the job waits up to 2 s; all
workers' clocks must agree; a slow (not dead) worker whose lease runs out loses the job and its
work is wasted. No renewals are needed here because a job takes 150 ms.

**On `unknown`/`timeout`** (a write that may have committed), a worker waits for the mirror to
move past the version it guarded on, then reads whether the claim or `done` there is its own.

What I would ask fero for:
- A version with every read: `get()`/`connect()` giving each row's version beside its value, so
  no mirror deriver is needed just to learn versions. Two of my five resources exist only for
  this, and every worker write costs two more derived writes.
- Reads inside a method (`ctx.at.get()` with its version), so the order method need not read a
  derived copy on the same server.
- The guards SHAPES already names for slice 4: `absent`, `lock` with a fencing token, and
  `expired`. A claim is then a write with `if: { expired: ... }` judged by the leader's clock,
  not the workers'.
- Better still, a queue: `take()` that gives a job and a lease, `done(job, lease)`, and the job
  back on the queue when the lease lapses. fero already has client sessions whose leases lapse:
  a claim tied to the worker's session could come back the moment that session lapses, with no
  wall-clock guess.
- Writes to two rows at once (an order row and its job row). I avoided it by keeping each
  item's order list inside the item row and deriving the job from it.
- In a method: the row key (`ctx.key` or `ctx.path`), not only a lens whose text is
  `resource.key`.
- In a deriver: the row after the record (`e.value`) for field writes too.
- A field write that makes a missing row, or a clear refusal documented.
- `fero.spawn(..., { quiet: true })`, or a way to see output without the echo.

## Source reads

1. (min 3) Needed: how to say "only if the row is absent" for a first claim, since the guide
   says there is no such condition. Read `client/src/write.ts` (the guard takes only
   `version`), then `server/derive/DESIGN.md` pick 22: "a guard of 0 passes only for a row never
   written". Then `client/src/codec/version.ts` for the text of version 0: `10` (a length digit
   `1`, then the digit `0`). Tried it later on three servers: the first `set(['zz'], 1,
   { if: { version: '10' } })` is `done` (version `11`); a second is `conflict` (current `11`);
   after a remove, a third is `conflict` too (current `12`). So `'10'` means "only if never
   written", not "only if absent now". My app did not need it in the end: the deriver makes
   each job row before any worker can see it.
2. (min 5) Needed: the row key inside a method. `String(ctx.at)` gave `items.apple`. Read
   `server/run.ts` (ctx has only `at` and `data`) and `client/src/lens.ts` line 77 (a lens's
   text is the resource name and the path joined by dots). So I strip the `items.` prefix. A key
   with a dot in it would be read wrong this way.
3. (min 8) Needed: a way to stop `fero.spawn` echoing each child line. Read `server/spawn.ts`:
   it always echoes, prefixed `[name pid]`; `SpawnOpts` has only `stdin`.
4. (min 16) Needed: how to read the viewer's failure on run A. Read `world/view.ts`: its usage
   lines (`--write <server>/<life>/<link>:<n>` on a real run) and `check()`, where "no batch
   proposed holds it" means no sealed batch was found for that write's ask.

## Guide fixes

- Section 4: `String(ctx.at)` is `<resource>.<path joined by dots>`, not the key. Say how to get
  the key (today: strip the prefix, or pass the key in the argument).
- Section 3: "missing objects on the way are made" holds below an existing row. A field write to
  a row that is not there is refused `absent-row`. Add `absent-row` to the table in section 8.
- Section 5: `e.value` is the row now only for a whole-row set. For a field write it is
  `undefined`, and the edit is in `e.rec.path` and `e.rec.value`. Show `e.rec`'s shape.
- Section 5: a deriver's fn must not keep in memory state it expects to rebuild: a new life
  starts from its marks, not the first record. Say it.
- Section 3: "You learn a version only from an ack of your own write (or a deriver's entry)".
  Add the pattern that follows from it: a deriver that copies `e.version` into a target row, so
  clients and methods read a value and its version together. It is the only way I found to
  guard a read-modify-write.
- Section 4: a handler can read the server's resources through a server handle's `data`
  (section 5), since it runs on a server. Say whether that is meant to be used; it is the only
  read a method has today.
- Section 7: "no only if absent": `if: { version: '10' }` (version 0) means "only if never
  written" (a removed row fails it). If that is meant to be used, say it.
- Section 6: `fero.spawn` echoes every child line; say so, and that big output belongs in a
  file.
- Section 6: `view.ts --check --real` failed twice on runs where a leader was killed by SIGKILL
  ("its ask: no batch proposed holds it", for a write committed just before the kill), and
  passed on the same app with no kill. If a killed life's tape can lose its end, say so next to
  the kill advice.
- Section 2: `health().groups[].leader` is the server's place counted from 1, while `me` counts
  from 0 (example 01's printing shows it). One line would help.
- Section 6: worth a line that the replay should run at another pace than the recorded run:
  here only the full-speed replay caught a missing guard.

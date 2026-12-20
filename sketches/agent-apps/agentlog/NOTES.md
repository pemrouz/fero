# agentlog: notes

An AI agent's memory and tool log, built on fero v5 from the guide (`../guide/SKILL.md`).
Work took about 25 minutes of the 40 minute box. Nothing in fero was changed.

Top finding: **a client process can exit in the middle of a write when the server it is linked
to is killed.** fero's client timers never keep Node alive, so while its link is down and it
waits to dial again, a script that only `await`s a write has nothing holding the event loop.
Node exits with code 13 ("unsettled top-level await"), no error, no answer. It hit all three
agents at once in 1 of 8 check runs. Workaround: any `setInterval` in the client.

## What I built

- `server.ts`: one of three servers. Four resources:
  - `runs`: one row a run, `{ agent, team, calls: { c0001: { tool, input, output, at } }, ended }`.
    The agent makes the row whole, then logs each call as a field write `['run-a', 'calls', 'c0001']`.
    A call's key is its number, so a call written twice is still there once.
  - `summary`: a deriver from `runs`. A deriver sees one record at a time and cannot read, so it
    cannot keep a count. It writes one row a call, `run-a:c0001 -> { run, tool, err }`, and
    readers count. The rule for `err` is v1 (output has `error`) or, for the backtest, v2 (an
    empty search, `{ hits: 0 }`, is an error too), picked by the server's third argument.
  - `memory`: one row a fact, `red:visits -> { value, ops: [update ids], by }`, written whole.
  - `memv`: a deriver from `memory` that copies each fact with its version (`v`), and
    `{ gone, v }` after a remove. It is the only place a client can read a fact's version.
- `agent.ts`: a fake agent. It reads its actions from a JSON-lines file, writes each answer to
  another, and prints what it was told was logged. A `remember` reads the fact and its version
  from `memv`, "thinks" for a few ms, then writes with `if: { version }`. On `conflict` it counts
  a lost race, waits for `memv` to move, and tries again. The update's id is kept in the fact, so
  an `unknown` answer that did land is found and not applied twice.
- `watch.ts`: the watcher. It shows each run's calls as they appear and each run's summary, and
  on `stop` waits until the derived resources have caught up, then dumps everything to a file.
- `shared.ts`: hosts, the summary rule, and the agents' scripts (`script()`).
- `check.ts`: three servers, the watcher, three agents (a and b share team `red` and race on
  `red:visits`), the leader of `runs/0` killed with SIGKILL a few calls in and started again on
  its dir while the agents still run. It checks promises 1 to 4 and keeps agent a's actions and
  answers for the backtest.
- `backtest.ts`: replays agent a's recorded actions at full speed on two fresh clusters, v1 and
  v2 of the summary deriver, and says in plain words what changed (promise 5).

## How to run it

From the folder (each command under about 25 s; run the check first, the backtest reads its record):

```sh
node check.ts                              # ends: ok   (data in /tmp/fero-sketch-agentlog/check)
node backtest.ts                           # ends: ok   (data in /tmp/fero-sketch-agentlog/bt-v1, bt-v2)
# then, from FERO:
S=/tmp/fero-sketch-agentlog
./target/release/examples/trace --out $S/tr-bt    $S/bt-v1/data/1 $S/bt-v1/data/2 $S/bt-v1/data/3
./target/release/examples/trace --out $S/tr-check $S/check/data/1 $S/check/data/2 $S/check/data/3
node world/view.ts --check --real $S/tr-bt
node world/view.ts --check --real $S/tr-check
```

By hand: `node server.ts 1 /tmp/x` (and 2, 3), `node watch.ts /tmp/x/dump.json`, then
`node agent.ts <actions.jsonl> <answers.jsonl> 60`; an actions file is one JSON action a line
(see `shared.ts`).

## Results

The check passed 7 of 8 runs; the failure is the exit-13 finding below (fixed in the app).
Last lines of run 6:

```
agentlog: 3 agents, 360 calls logged and found once in order; red:visits 80 from 80 updates,
2 lost races retried; summaries run-a 120/5/11, run-b 120/5/11, run-c 120/5/11 agree on the
deriver, the agents and 3 servers; server 3 (leader of runs/0) killed at 20 calls, runs/0 led by
server 1 909 ms later, back up at 230 calls, commits runs/0 368 runs/1 1, retries 0/0/0; 19.0 s
ok
```

- All three runs' rows hashed to `runs/0` (368 commits there, 1 in `runs/1`), so the kill hit
  the group that held every log. Still no agent saw an error: every write in flight was answered
  `done` after the new leader took over (about 0.6 to 0.9 s). The agents' retry code never ran.
- The killed server took about 8 s to come back (it waits out its old lease), then agreed.
- Lost races on `red:visits`: 1 to 5 a run. With a fixed think time (60 ms) the two agents fell
  into step and lost 0 or 1; a think time that varies by step makes the race happen every run.
  The check fails if no race was lost, so the promise is really tested.

The backtest (its whole output):

```
backtest: agent a's run, 178 actions, recorded at 60 ms a step beside two other agents and a leader kill;
replayed at full speed on fresh clusters: v1 (rule as recorded) in 5013 ms, v2 (an empty search counts as an error) in 5079 ms.
1. The recording against the v1 replay (same code, other agents absent):
  39 'remember' answer(s) differ, for example:
    action 8 (remember red:visits): the recording answered {"fact":"red:visits","value":3}, v1 answered {"fact":"red:visits","value":2}
  12 'recall' answer(s) differ, ...
2. The v1 replay against the v2 replay (one deriver changed):
  1 'summary' answer(s) differ, for example:
    action 176 (summary): v1 answered {..."errors":11}, v2 answered {..."errors":16}
3. End state, v1 against v2:
  runs: the same
  memory: the same
  summary of run-a: v1 120 calls, 11 errors; v2 120 calls, 16 errors
  5 calls counted differently, all search with output {"hits":0}: run-a:c0009, run-a:c0049, run-a:c0069, run-a:c0089, run-a:c0109
4. End state, the recording against the v1 replay:
  run-a's log: the same
  run-a's summary: the same
  red:visits: recorded 80 (agents a and b), replayed 40 (agent a alone)
ok
```

In plain words: replaying one agent alone gives the same log and summary, but every memory
answer is lower, because the other agent's updates are not there. Changing the summary rule
changes one answer (the run's summary: 11 errors become 16) and five summary rows (the five
empty searches), and nothing else. Full speed found no missing guard.

trace and view:

- `trace` on the backtest's dirs (clean Ctrl-C stop): `ok trace: 3 servers, 3 lives, 0 gaps` (0.4 s).
- `trace` on the check's dirs (one SIGKILL, so 4 lives): `ok trace: 3 servers, 4 lives, 0 gaps` (1.3 s).
- `view --check --real` on the backtest: `ok view: 1 traces, 542 writes` (542 done, 374 own).
- `view --check --real` on the check, with the kill: on run 6 `ok view: 1 traces, 1388 writes`
  (5.6 s); on run 8 (server 1 killed) `FAIL ... server 1's own write 30, to 17b0...: its ask: no
  batch proposed holds it`, the line the guide says to expect after a SIGKILL. The backtest's
  dirs (no kill) passed both times (`ok view: 1 traces, 548 writes`).
- `view --real` (no `--write`) follows the first write of the run, which is fero's own
  `#sessions` lease write, not one of the app's. It shows the ask arriving at each server in
  turn for about 500 ms (the client trying copies until a leader is known), then one commit.

What fero gave for the backtest, and what I built:

- fero gave: the tapes, `trace` (each server's life replayed natively) and `view --check`
  (each write found once, in order), which tell me the cluster did its part. Derived writes
  carry `{ from: e }`. A version guard that refuses a stale write, so a race shows as an answer.
- I built: the agent reading its actions from a file and writing every answer to another; the
  server's switch between the two deriver versions; fresh clusters for each replay; a watcher
  that waits for the derived resources to catch up and dumps the end state; and the compare
  that names what changed. fero cannot replay recorded calls against changed code, and has no
  way to dump a resource's rows from outside but a live `connect`.

## Stuck

- About 4 minutes on run 7 of the check: `FAIL agent b finished: not within 45 s`. All three
  agents printed `Warning: Detected unsettled top-level await` at their `await answer(a)` just
  after the kill, and exited (code 13) with no answer and no error. The killed server was
  server 1, the first host. fero's client sets its timers with `unref()` ("the timer never keeps
  a Node process alive", `client/src/world.ts`), so while the link is down nothing holds the
  loop. My agents await each write in a plain loop with no timer of their own (examples/01's
  client has a `setInterval`, which is why it never shows this). Fixed in the app with a 500 ms
  watchdog interval that also prints `stuck at action ...`; with it, two more killed-server-1
  runs passed and no write was stuck even 5 s. This is fero's to fix (or to document): a write
  or call in flight should hold the process, or reject.
- Nowhere for long. The longest: about 3 minutes making the race happen (promise 2). The first
  check passed every promise but found no lost race: both agents read, then wrote at once,
  then waited on the mirror, so they never overlapped. Fixed in the app: a think time between
  read and write that varies by step.
- About 2 minutes on promise 4: I could not tell whether the group I killed held any of my rows
  (the guide: "you do not choose which"). The agents saw no errors at all, which could mean
  fero hid the failover or that I killed an idle group. I printed each group's `commit` from
  `server.health()` at stop to find out: all runs were in `runs/0`, the killed group.

## Wrong first

- The agent as a plain loop of `await` writes with no timer of its own. The guide's section 3
  shows exactly that style, and it is what exits with code 13 when the linked server dies (see
  Stuck). The guide led me there; examples/01's client happens to avoid it.
- My own check: the shared fact kept only its last 60 update ids, and the check looked for the
  wrong 60. Mine, not the guide's.
- Waiting for a live picture: I first wrote a poll on `data.get` before I saw that `connect`
  gives `ready`. I used `await live.ready`. The guide lists `ready` but does not say it is a
  promise that settles at the first picture; I guessed and it worked.
- `remove` with `{ if: { version } }`: the guide shows the guard only on `set`. I guessed it
  works on `remove` too; it does (the `forget` action uses it).

## Missing API

- **A write in flight should keep the process alive** (or reject). Workaround: a `setInterval`
  in every client. Ask: the client holds a ref on Node's loop while any write, call or `ready`
  is open, and drops it at `link.close()`.
- **A version on a read.** Every guarded update needs the version, so `memory` needs a mirror
  `memv`: a second deriver, a second resource, twice the writes (memory 126 commits, memv 254
  in run 6), and a client that must wait for the mirror after each write and after each
  conflict. Ask: `get`/`connect` that give the version with the value (or `e.current`'s value
  with a conflict).
- **A count a deriver can keep.** The summary is "one row a call, count when you read". Every
  reader (watcher, each server, the agent) counts again. Ask: an add write, or a deriver that
  can read its target, or a served `group`/`length` view on the client lens.
- **Which group holds a key.** To kill the group that holds a run I needed to know where its
  row is. Workaround: print each group's commit index at stop. Ask: `health()` or the client to
  say a key's group, or `fero.spawn`-side help to kill "the leader of the group holding key k".
- **A list append.** A run's log is a map keyed by call number, not a list, since a write below
  an array is refused and there is no append. That turned out to be the right shape anyway (a
  retried write lands once), but order comes only from the numbers.
- **Replay of recorded calls against changed code** (the guide says so): built by hand.
- **A dump of the end state.** Only a live whole-resource `connect` reads every row; the
  watcher keeps four live and dumps on `stop`.

## Source reads

- `client/src/world.ts` (a grep for `unref`, then lines 70 to 115): to learn why the agents
  exited mid-write with "unsettled top-level await" after a kill. Found: every client timer is
  `unref()`'d on purpose.
- `examples/01/check.ts`, `server.ts`, `client.ts`: the guide points there for the check's
  shape (spawn, find the leader from printed lines, kill, restart). Copied the leader finding
  and the server's group lines.
- `server/index.ts` exports (one grep): to see the import line's names before writing code. The
  guide already had them right.
- `world/view.ts` with no arguments, for its usage line, to learn how to follow one write.
- No other source was read.

## Guide fixes

- Section 3 (most important): say that a client process is not kept alive by fero while its link
  is down. A script that only awaits writes can exit with code 13 mid-write when its server dies.
  Keep a timer of your own (a `setInterval`) running until `link.close()`. Better: fix it in fero.
- Section 3: say that `connect(...)`'s `ready` is a promise of the first picture
  (`await live.ready`), and that `remove` takes `{ if: { version } }` too.
- Section 3: after a `conflict`, say what to do when the mirror is the read path: wait until the
  mirror shows `e.current` (or any version but the one you read), then read and try again. And
  that a retry after `unknown` needs the write to carry its own id (or be keyed) so a landed
  write is not applied twice: give the pattern.
- Section 5: say plainly that a field write's record has `e.rec.path` relative to the row
  (`['calls', 'c0001']` for a set at `['run-a', 'calls', 'c0001']`) and `e.rec.value` the value
  written there. I guessed it right from the type line, but an example would help.
- Section 5: "a deriver can't keep a count" is the biggest design push in this app. Show the
  pattern in full: one row a fact, then count with the server's `data` views (or the client's
  own code), and say a summary will be recounted by every reader.
- Section 2: mention `health().groups[].commit` as the way to see which groups took writes,
  since you cannot choose a key's group (useful before picking a leader to kill).
- Section 6: say a failover is usually invisible to the client (here, 0 errors over 360 writes
  with the leader of their group killed), so a check should not require retries to happen.
- Section 6: `view --real` with no `--write` follows fero's own `#sessions` lease write, not the
  app's. Say how to pick an app write (`--write <server>/<life>/<link>:<n>`, and how to find the
  numbers).
- Section 6: the backtest paragraph could say what a replay can and cannot match: one agent
  replayed alone gives different memory answers by design. Compare the answers that depend only
  on that agent (its log, its summary) and explain the rest.

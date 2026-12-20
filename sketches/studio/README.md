# Studio sketch (throwaway)

A design prototype of fero studio, the page a developer or an operator opens to see what a
fero project did. It runs on one real recording: the first example's three servers and a client
on one machine, the leader of `orders` killed with `SIGKILL` at about 21 s and started again
10 s later. Nothing here is a promise, an API or a shape, and nothing imports it.

## The idea

The studio is a recording you move through, not a wall of gauges. fero records every input of
every server, so any moment of a run can be opened down to the hop. It has three views on one
time axis.

- **Overview** answers "is it all right?" first: one sentence (here, recovered from one
  incident, nothing lost), then a chart with each write's and call's latency (the slow ones as
  dots), the app's mistakes as ticks, each group's leader (a red hatch where there was none),
  the servers, and how many records each server was behind. Under it, the incident: what
  happened from the kill on, what waited and for how long, the answers the dying server's
  recording lost, and how long the project ran on two of its three copies. Beside it, the
  app's mistakes (writes fero refused, calls whose method threw) and the slow writes outside
  the incident.
- **Explore** is every write and call in a list with a filter (`slow`, `refused`, `threw`,
  `orders/1`, `server:2`, `>100ms`, `21s..23s`, a key), a line under it that says what the
  filter shows, and the log of each group record by record. One write opens with its time split
  into where it went (a bar to scale), a sentence that says why, the hops across the client
  and the servers in order, and what it caused (the deriver's writes, a late apply). A moment,
  a server (with its catch-up drawn) and a group open the same way.
- **Changes** runs every recorded `stamp` call against changed code and says what callers
  would see, what would no longer be written downstream, the diff, each call that moved, and
  the same result as JSON with an exit code for a coding agent (proposed). The changes are
  samples; the replays are real.
- **The look**: one ink on a white or near-black ground, hairlines, one red kept for faults and
  one amber for what the recording lost. Dense rows, numbers in a monospace face. `/` finds,
  `j` and `k` step. On a phone the list and the detail are two screens.

## The files

- `server.ts` and `client.ts`: the dashboard sketch's server and client, with `stamp`
  refusing a value below 0 (`threw`) and every 40th order also setting a field on a row that
  holds a number (`bad-shape`), so the recording holds both kinds of mistake.
- `capture.ts [<out.json>]`: starts them, kills the leader with `SIGKILL` and starts it again,
  stops the run, runs `io`'s example `trace` on the dirs, reads them with the debugger
  (`world/debug.ts`), and replays every `stamp` call against four changes (the change sketch's
  `compare.ts`). About a minute.
- `prepare.mjs <capture.json> <out.json>`: makes the file the page reads. Server numbers
  become 1 to 3 everywhere, and each hop's time moves onto the run's one clock.
- `index.html`: the prototype. It reads `data.json` beside it.

## Run it

Needs the addon (`cargo build --release -p node`), `io`'s example `trace`
(`cargo build --release -p io --example trace`) and `data` linked (`tools/data.mjs`).

```
node sketches/studio/capture.ts target/studio/capture.json
node sketches/studio/prepare.mjs target/studio/capture.json sketches/studio/data.json
```

Then serve `sketches/studio/` with any static file server and open `index.html`.
`data.json` is left out of git.

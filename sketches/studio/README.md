# Studio sketch (throwaway)

A design prototype of fero studio, the page a developer or an operator opens to see what a
fero project did. It runs on one real recording: the first example's three servers and a client
on one machine, the leader of `orders` killed with `SIGKILL` at about 21 s and started again
10 s later. Nothing here is a promise, an API or a shape, and nothing imports it.

## The idea

The studio is a recording you move through, not a wall of gauges. fero records every input of
every server, so any moment of a run can be opened down to the hop.

- **One time axis.** Each write and call is a dot: when it was sent, and how long it took on a
  log scale. Under it, a lane for each server (up, killed, down, catching up) and a lane for
  each group's leader (who led in which term, and a red hatch where no one did).
- **One sentence on top** says what happened. The panel on the right starts at the incident:
  what waited and for how long, how long each group had no leader, the answers lost with the
  dying server's tape, how it came back, and that every life replays the same.
- **Every dot opens.** A write or a call shows its hops across the client and the servers,
  ordered by cause, with a sentence that says why it took what it took. Empty space opens that
  moment; a lane opens its server or its group.
- **Log** lists every record by its place. **Changes** runs every recorded `stamp` call
  against changed code and shows how many answer differently, the diff, and each call that moved.
- **The look**: one ink on a white or near-black ground, hairlines, and one red kept for faults
  only. Dense rows, numbers in a monospace face. `/` finds, `j` and `k` step, `Esc` goes back.

## The files

- `capture.ts [<out.json>]`: starts the dashboard sketch's servers and client
  (`sketches/dashboard/`), kills and restarts the leader, stops the run, runs `io`'s example
  `trace` on the dirs, reads them with the debugger (`world/debug.ts`), and replays every
  `stamp` call against three changes (the change sketch's `compare.ts`). About a minute.
- `prepare.mjs <capture.json> <out.json>`: makes the small file the page reads. Server numbers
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

# Hosting sketch (throwaway)

The third sketch of the top-down track (card 0021, question 4): what hosting a project would ask
of v5, tried by hand on today's code. It lives outside the product's folders, nothing imports
it, and nothing it shows is a promise. Its output is [FINDINGS.md](FINDINGS.md): eleven asks,
each of a named stage.

## The files

- `server.ts <n> <root> <build> [<port base>]`: the first example's server, with a build number
  standing in for new code. Its deriver writes `b:<order>`, the build that derived the order; its
  `orders` has a method `stamp(v)` that writes v and answers `b<build>`; it prints its applied
  index when it changes.
- `client.ts [<port base>] [<orders>] [<from>]`: the first example's client, plus a call each
  250 ms (`SKETCH_CALL_MS` changes it), each write's and call's answer and time kept, and its
  first `done` timed from its start. `stop` on its input settles it and prints its record.
- `roll.ts [--order 1,2,3 | --leaders-last] [--kill] [--gap <ms>] [--flap] [--out <file>]`:
  three servers on build 1 and the client; then each server stopped (Ctrl-C, or SIGKILL with
  `--kill`), started on build 2 and waited for until it has caught up, one at a time. It checks
  every write and call answer, every `done` order in the total once, and the servers' totals
  agreeing; it reports the roll's time, the longest waits and which build derived each order.
- `sleep.ts [--door proxy | --door hand] [--quiet <ms>] [--out <file>]`: a project woken by a
  front door at the first dial, 40 orders, a quiet watch and the idle CPU by thread, a sleep (a
  Ctrl-C to each server), the disk it leaves, then two more wakes with 20 and 10 orders, each
  checked to hold every order before it. `proxy` (the default) holds each client until the
  servers have opened their resources; `hand` gives the servers the door's ports at the first
  dial (finding 6).

## Running it

From the repo's top, with the addon built (`cargo build --release -p node`) and `data` linked
(`node tools/data.mjs`):

```sh
node sketches/hosting/roll.ts                 # about 15 s
node sketches/hosting/roll.ts --kill          # about 45 s
node sketches/hosting/sleep.ts                # about 25 s
```

Each ends `ok roll` / `ok sleep`, or says what it found. `runs/` holds the summaries the
findings quote, one JSON file a run. Ports 47201 to 47203 and 47301 to 47313 on loopback.

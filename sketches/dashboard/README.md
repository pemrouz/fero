# Dashboard sketch (throwaway)

A top-down sketch (card 0021): the hosted service's page for one project, mocked on one
machine. A small host starts the first example's three servers and a client, reads what they
print, and serves a page that shows the project live. Nothing here is a promise, an API or a
shape, and nothing imports it. Its output is [FINDINGS.md](FINDINGS.md) and the screenshots in
`shots/`.

## What the page shows

- **Servers**: each one's state (up, starting, down, catching up), pid, life, the groups it
  leads, its peer links, applied entries and durable mark, its total, CPU, memory and disk. A
  **Kill** button (`SIGKILL`, as a crash) and **Start again** (on the same dir).
- **Resources, groups and leaders**: `orders` and `totals`, two groups each, with each group's
  leader and term, its commit, and how far each copy has applied (a bar when one lags).
- **Live writes and calls**: writes done and refused, calls answered, write times, the live
  total, and writes and calls a second over the last 90 seconds with the kill and start marked.
- **Timeline**: kills, starts, leaders lost and won, a restarted server caught up.
- **Recorded inputs, replayed**: copies the three dirs, runs `io`'s example `trace` on the copy
  (each life replayed and checked to replay the same), lists every recorded write, and follows
  one hop by hop with the viewer (`world/view.ts`'s real mode, called in process).

## The files

- `server.ts <n> <root> [<port base>]`: the first example's server with the hosting sketch's
  method `stamp(v)` on `orders`, printing `health {...}` (call 4 plus CPU and memory) every
  250 ms.
- `client.ts [<port base>]`: an order every 50 ms and a `stamp` call every 250 ms, a line an
  answer.
- `host.ts [--port 4180] [--base 47401]`: the mock host and the page's few calls.
- `index.html`: the page.
- `shots.mjs [<out dir>]`: with the host up, drives a run (20 s, kill the leader of `orders/0`,
  10 s down, start again, wait for catch-up, take the recordings, follow a write) and takes the
  screenshots; it writes `run.json`, the numbers FINDINGS.md quotes.

## Running it

From the repo's top, with `data` linked (`node tools/data.mjs`) and the addon and `trace` built
(`cargo build --release -p node`, `cargo build --release -p io --example trace`):

```sh
node sketches/dashboard/host.ts         # then open http://127.0.0.1:4180/
node sketches/dashboard/shots.mjs       # in a second terminal, for the screenshots (about 75 s)
```

Ctrl-C stops the host and its four processes. Ports 47401 to 47403 and 4180, on loopback.

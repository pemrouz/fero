# Studio sketch (throwaway)

A design prototype of fero studio, the page a developer opens to see their app running on fero.
It runs on one real recording of a small app, Bramble (a bakery's click-and-collect orders and
the kitchen's tickets), on three servers and four clients on one machine, with server 1 killed
with `SIGKILL` at about 21 s and started again 10 s later. The app's code has mistakes in it, as
real code does. Nothing here is a promise, an API or a shape, and nothing imports it.

## The idea

Every screen answers a question about the developer's own app, in the app's words: what went
wrong in my code and why, what is in my data and how it got that way, did my users notice when
a server died, and what would my change do. fero's insides (servers, leaders, copies) are one
tab at the bottom.

- **Home**: one line of verdict ("4 problems in your code"), the server stop in one line, then
  the issues (each tied to a line of `orders.ts`), the changes ready to try, things to check,
  the stop as a short timeline, and each client.
- **Issues**: each one with the code around its line, what sets the failing calls apart from
  the ones that worked (fields and values), the calls or rows it touched, a suggested fix, and
  a copy for a coding agent.
- **Data**: each resource as a table; a row opens with its value and its history (who wrote
  each field, through which call, refused writes in place).
- **Functions**, **Requests**: every method and the deriver with how their calls ended; every
  request with what it wrote and what the deriver did with it.
- **Changes**: every recorded call replayed against a changed `orders.ts`, with what it does to
  each issue, the diff, and each call that would end differently.
- **Servers**: the stop, who ordered each part's writes, the catch-up, and the recording's own
  coverage.
- **The time bar** at the bottom sets the moment every view shows, from the recording.

## The files

- `app/orders.ts`: the app (methods `place`, `pay`, `cancel` on `orders`, and `kitchen`, which
  derives the kitchen's tickets). `app/changes/`: two proposed changes to it.
- `server.ts <n> [<root>]`: one of three servers running the app, printing each error with its
  stack, each ticket write, and each row as it changes.
- `client.ts <name>`: one of four clients (two web checkouts, a staff tablet, the kitchen's
  screen), each a seeded mix of calls and writes.
- `capture.ts [<out.json>]`: starts them, kills a leader and starts it again, stops the run,
  runs `io`'s example `trace` on the dirs, reads them with the debugger (`world/debug.ts`), and
  replays every recorded call against the two changes. About a minute.
- `prepare.mjs <capture.json> <out.json>`: makes the file the page reads, in the app's terms
  (requests, ticket writes, each row's history, the replays). It rebuilds every row from its
  history and stops if any differs from the servers' rows.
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

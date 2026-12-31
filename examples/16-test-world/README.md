# 16: a test world

Test your app with hours of its time in a moment of yours. A test gets a **world** of its own: your
servers and clients run in the test, nothing else has to be started, and the test moves the clock.

```sh
node --test          # no server to start first
```

```text seats.test.ts
a hold ends after ten minutes
a paid seat stays
a held seat is nobody else's, until its hold ends
a timer of your own runs in the world's time
```

## What to look at

- `fero.world()` puts the test in a world, and `world.close()` ends it. Between the two, each open works
  as it does live. The rows are kept in memory and go with the world.
- It starts empty, or with rows of yours: `fero.world({ rows: { seats: { a1: { by: 'ann', paid: true } } } })`. What
  `fero get seats --json` prints of an app that runs is such rows, so a test can import it from a file.
  A name with rows needs no server, so it stands in for a resource that another app serves.
- [seats.ts](seats.ts) opens the resource in a function. [server.ts](server.ts) calls it, and so does
  each test, so what you test is what you run. (Node.js runs a file once, so a second test that
  imports `server.ts` again would open nothing.)
- Time stands still until `world.advance('9m')` moves it. A write, a read or a call takes none, so a test
  never sleeps. Whatever was due on the way happens at its own time and in its order: a row's end, a
  timeout, your own timers.
- `new Date()`, `Date.now()`, `setTimeout` and `Math.random()` follow the world until it is closed.
- Two runs give the same ids, times and order. `fero.world({ seed: 2 })` gives others.
- A client may hear of two rows' changes in another order than they were made, as it may live. The seed
  draws the order, so try a few seeds on code that writes one row and then another that points to it.
- Open the server first. A client's open of a name that no server of the world has opened is refused at
  once, `unbound`.
- Nothing breaks here: no server dies and no link drops. Example
  [20](../20-kill-a-server/README.md) is for that.

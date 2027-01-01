# 19: the servers, seen from an app

`f.cluster` says what an app knows of its servers, and what it has open there itself: who leads, its
links, and its writes that are not committed. Here a shop's screen finds a link it forgot to end, and
learns how a write ended after nobody had answered it in time.

```sh
node server.ts      # terminal 1
node client.ts      # terminal 2
```

The client asks you to freeze the server with Ctrl-Z, and later to let it go on with `fg`.

```text client.ts
servers: 1 connected to: 1
one leads both groups: true
still open: [ 'apple' ] connect 1
now: []
press Ctrl-Z in terminal 1, then Enter here
timeout unknown
the write on [ 'plum' ] is unknown
type fg in terminal 1
it ended: committed
{ price: 3 }
```

## What to look at

- `cluster.value` is there at once: it asks no server. It is the same object until something in it changes,
  so a screen can compare it with `===`. `cluster.connect(fn)` gives it again at each change, and asks a
  server once a second who leads.
- `members`, `groups` and `id` are `undefined` until a server has answered. Nothing is guessed.
- `links` is what this app has open, each path once, with how many and since when. One that grows is a link
  nobody ends.
- A `timeout` says how long the caller waits. It does not take the write back: the outcome is `unknown`, and
  fero goes on asking. `writes.lookup(e.attempt)` waits for the answer.
- `writes.value` lists the writes on their way, and the last that were refused. A write that commits leaves
  it: its caller was told.
- `health` is an empty list while all is well. A row in it warns that this process nears the memory it may
  use, its Node's own limit or what `fero('shop', { memory: '2GB' })` gives it. At the limit a link on a whole
  resource ends with `not-held`, and the app goes on.
- A server's own handle has `f.cluster` too. There `me.id` is the server's address, and each group has a
  `lag`: what this server's rows do not show yet.

To look at a whole project from a terminal, use `fero ls` ([20](../20-kill-a-server/README.md)).

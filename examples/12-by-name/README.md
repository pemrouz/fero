# 12: found by name

So far each client was told its server's address. Here it knows a name, and this machine's
**directory** tells it where to go.

```sh
node server.ts      # terminal 1
node client.ts      # terminal 2
```

```text client.ts
tea: { price: 3 }
```

## What to look at

- The server's `rendezvous: '127.0.0.1:3376'` is the directory's address. The first server on the
  machine runs the directory itself, and the next ones tell it what they hold. If that server stops,
  another takes over.
- The client gives no address at all: `await fero('shop')`. It asks the directory at that same
  address, which is the default.
- Start the client first, if you like. It waits until a server has `shop`.
- Every fero server of this machine can use one directory, whatever its project.

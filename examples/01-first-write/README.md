# 01: the first write

A **server** keeps your data. A **client** reads it and writes to it. Here is one of each.

```sh
node server.ts      # terminal 1
node client.ts      # terminal 2
```

The client looks at the row `tea`, writes it, and looks again:

```text the first run
before: undefined
after: { price: 3, stock: 10 }
```

Now press Ctrl-C in the server's terminal, start it again, and run the client again. The row is
still there, since the server keeps it on disk:

```text the second run
before: { price: 3, stock: 10 }
after: { price: 3, stock: 10 }
```

## What to look at

- `fero('shop', ...)` opens the **resource** `shop`: a table of rows, each with a key of its own.
  With `server: true` this process serves it. Without, it is a client. That is all either needs:
  what it takes to serve or to connect is started by the first open, and ends with the last close.
- The server says where it keeps the rows: in `.fero/`, a folder beside the file.
- The client finds the server of the folder it is in. No address is written anywhere. If you start
  the client first, it waits until a server is up.
- `shop.close()` ends the client's use of `shop`. Nothing else is open, so the program ends. A
  program that watches rows, as in [02](../02-live/README.md), leaves it out and goes on.
- `shop.data` is the whole table, and `shop.data.tea` is the row with the key `tea`. It is only an
  address: nothing is sent until you ask it to `get()` or `set()`. For a key held in a variable,
  write `shop.data[key]`.
- `await ... .set(...)` waits until the write is on disk. When it returns, the write is safe.
- fero can know what a row holds, so that TypeScript checks it: [03](../03-rows/README.md) shows how.

You can look at the rows without a program of your own. In another terminal:

```sh
fero get shop            # every row
fero watch shop          # each change, as it happens
fero set shop tea price 4
```

While you work on a server file, `fero run` in place of `node server.ts` starts it again at each save.

To start from nothing, stop the server and delete `.fero/`.

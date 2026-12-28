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
  With `server: true` this process serves it. With `hosts` it is a client, and `hosts` says where
  the servers are. A client started first waits until its server is up.
- `shop.data` is the whole table, and `shop.data.tea` is the row with the key `tea`. It is only an
  address: nothing is sent until you ask it to `get()` or `set()`. For a key held in a variable,
  write `shop.data[key]`.
- `await ... .set(...)` waits until the write is on disk. When it returns, the write is safe.
- `market` is the **project**: everything of yours that belongs together, with `shop` as one resource
  in it. The server says it in `fero.server({ project })`, a client in `fero.connect('market')`.
  Write the same name on both sides. For now a client with a wrong one waits, and is not told why.
- `me: 0` says which of the `hosts` this server is, counted from 0. Here there is one.
- `any` is there because fero does not give types to rows yet.

To start from nothing, stop the server and delete `data/`.

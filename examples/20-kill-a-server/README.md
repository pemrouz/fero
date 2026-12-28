# 20: kill a server

Three servers keep the shop together. Every sale is copied to all three, and it counts once two of
them have it on disk. So any one can die, and the shop stays open.

```sh
node server.ts 1      # terminal 1
node server.ts 2      # terminal 2
node server.ts 3      # terminal 3
node till.ts          # terminal 4: sells a tea every 50 ms
```

Each server prints its pid, and what it leads. It says so again whenever that changes:

```text a server
server 1 is up, pid 4242
server 1 leads nothing
server 1 leads sales/0, sales/1, totals/0
```

Now kill the server whose last line names `sales/0`, the hard way, as a crash would:

```sh
kill -9 4242
```

The till goes on. In a second or two the two servers left have agreed on a new leader, and the
total climbs again:

```text the till
sold 212, failed 0, total 212
sold 212, failed 0, total 212
sold 240, failed 0, total 240
```

Start the dead server again with the same command. It catches up from the other two by itself. Then
you can kill another one.

Type `stop` in the till's terminal to end the day. It compares its own list of sales with what the
servers kept:

```text the end
the day: sold 412, failed 0, on the books 412, total 412, lost 0
```

The books keep the earlier days too, so on a second day they hold more than you sold.

## What to look at

- `hosts` names all three servers, in the same order everywhere, and `me` is a server's own place
  in that list, from 0. A client gets the whole list too, and finds its way when one is gone.
- The rows of a resource are kept in two **groups**, `sales/0` and `sales/1`, and a server **leads**
  each: it decides the order of writes there. When it dies, another takes over.
- A sale not yet answered when the leader died may end `failed`, with the code `unknown`: it may
  be on the books or not. Read the row to know.
- The total counts each sale once, though the server that was adding it up has died.
- A server started again after a crash waits up to 10 seconds before it is `up`, to be sure the old
  process is gone.
- With two of three servers dead nothing can be written, since no majority is left. Writing goes on
  when one is back.
- **Never delete one server's folder while the others run.** To start from nothing, stop all three
  and delete `data/`.

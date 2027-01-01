# 20: kill a server

Three servers keep the shop together. One of them holds the sales and writes each to disk, and the
other two read along. So any one can die, and the shop stays open.

```sh
fero run --servers 3     # terminal 1: three servers
node till.ts             # terminal 2: sells a tea every 50 ms
```

Ask in a third terminal how the servers of `sales` are doing:

```text fero ls sales
server  pid   state  leads             behind
1       4242  up     sales/0, sales/1  nothing
2       4243  up     -                 nothing
3       4249  up     -                 nothing
fine, 1 copy: on server 1, and another takes over if it stops
```

Now kill the one that leads, the hard way, as a crash would:

```sh
kill -9 4242
```

The till goes on. In less than a second one of the two servers left has taken the sales over, and
the total climbs again:

```text the till
sold 212, failed 0, total 212
sold 212, failed 0, total 212
sold 240, failed 0, total 240
```

`fero run` starts the dead server again, and it reads along as the others do. Then you can kill
another one.

Type `stop` in the till's terminal to end the day. It compares its own list of sales with what the
servers kept:

```text the end
the day: sold 412, failed 0, on the books 412, total 412, lost 0
```

The books keep the earlier days too, so on a second day they hold more than you sold.

## What to look at

- `fero run` starts `server.ts` as often as you say, starts one again when it dies, and starts them
  again one by one when you save a change to the file.
- `server.ts` says nothing of three servers. All three run the same file, and the till finds its way
  when one is gone.
- The rows of a resource are kept in two **groups**, `sales/0` and `sales/1`. The server that
  **leads** a group decides the order of writes there, and when it dies, another takes over with
  the rows it has read already. One server may lead both, or two of them one each.
- A sale not yet answered when the leader died may end `failed`, with the code `unknown`: it may
  be on the books or not. Read the row to know.
- The total counts each sale once, though the server that was adding it up has died.
- With two of three servers dead the last one goes on alone.
- The sales are on this computer's disk, once. Copies on other computers are not built yet.
- To start from nothing, stop `fero run` and delete `.fero/`.

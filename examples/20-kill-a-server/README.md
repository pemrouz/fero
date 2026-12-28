# 20: kill a server

Three servers keep the shop together. Every sale is copied to all three, and it counts once two of
them have it on disk. So any one can die, and the shop stays open.

```sh
fero run --copies 3      # terminal 1: three servers
node till.ts             # terminal 2: sells a tea every 50 ms
```

Ask in a third terminal how the servers of `sales` are doing:

```text fero ls sales
server  pid   state  leads    behind
1       4242  up     sales/0  nothing
2       4243  up     -        nothing
3       4249  up     sales/1  nothing
fine: a write needs 2 of 3 servers, and 3 are up
```

Now kill the one that leads `sales/0`, the hard way, as a crash would:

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

`fero run` starts the dead server again. It takes a while to come up, to be sure that the old process
is gone, and then it catches up from the other two by itself. Then you can kill another one.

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
- The rows of a resource are kept in two **groups**, `sales/0` and `sales/1`, and a server **leads**
  each: it decides the order of writes there. When it dies, another takes over.
- A sale not yet answered when the leader died may end `failed`, with the code `unknown`: it may
  be on the books or not. Read the row to know.
- The total counts each sale once, though the server that was adding it up has died.
- With two of three servers dead nothing can be written, since no majority is left. Writing goes on
  when one is back.
- To start from nothing, stop `fero run` and delete `.fero/`, never one server's folder in it alone.

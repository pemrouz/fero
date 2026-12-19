# Example 01: three servers, a client, and a server killed

Three fero servers on this machine keep one resource, `orders`, as a cluster: each order is
copied to all three, and a majority must have it before it counts. Each server also runs a
deriver: for every order it writes the order's amount into a second resource, `totals`. A
client writes orders at a steady pace and shows the live total.

Then you kill the server that leads `orders` and watch the total keep counting. You start that
server again, and it catches up.

You need Linux on x64, Node.js 22.18 or later (Node runs the `.ts` files as they are), and the
addon built once: `cargo build --release -p node` at the repo's top.

## By hand, in four terminals

Run each from the repo's top. The servers listen on `127.0.0.1`, ports 47101 to 47103, and keep
their data in `examples/01/data/<n>`.

```sh
node examples/01/server.ts 1      # terminal 1
node examples/01/server.ts 2      # terminal 2
node examples/01/server.ts 3      # terminal 3
node examples/01/client.ts        # terminal 4
```

Each server prints `server <n> up in <ms> ms, pid <pid>`, then which groups it leads or follows. A resource is split
into two groups (`orders/0` and `orders/1`), and each group has its own leader:

```
leads orders/0 (term 1)
follows orders/1 (leader 3, term 1)
total 1485 from 297 orders
```

The client prints the total it sees, how many orders it made, and the highest order such that
every order up to it is in the total (and how many writes were answered `done`):

```
total 1485 from 297 orders; made 300; all to 297; done 297
```

Now find the server that says `leads orders/0` and kill it hard, as a crash would:

```sh
kill -9 <its pid>
```

Within a second or two the other two servers pick a new leader, and the client's total goes on
counting. Start the killed server again with the same command. It first waits for the old
server's lease on its dir to run out (up to about 10 seconds), then prints `up`, catches up, and
its total agrees with the others.

To end, type `stop` and Enter in the client: it stops writing and waits until every write has its
answer. Then press Ctrl-C in each terminal. Each stops cleanly.

To start from nothing, stop everything and delete `examples/01/data/`. Never delete one server's
dir while the others still hold the cluster: a server with an empty dir must not join again.

## The check

```sh
node examples/01/check.ts
```

It does all of the above by itself, with `fero.spawn`, in about 16 seconds, with its own fresh
dirs. It checks that the total keeps counting within 10 seconds of the kill, that every write the
client saw answered `done` is in the total exactly once, and that the restarted server's total
agrees. It ends with a summary and `ok`, or with `FAIL example 01: <why>` and exit code 1.

In your own project, import from `fero` where these files import `../../server/index.ts`.

What the files use from `fero`: `fero.server(settings)` starts a server and gives a handle with
`stop()` and `health()`; `fero.connect(project)` links a client process and gives a handle with
`close()`; `fero.derive(...)` runs the deriver; `fero(name, opts)` opens a resource; and
`fero.spawn` starts a child process.

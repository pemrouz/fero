# 46: an auction

A lot closes by itself, and the highest bid taken before the close wins. The winner is decided once,
also when the server that decides it dies at that moment.

```sh
fero run --copies 3               # terminal 1
node watch.ts                     # terminal 2: every price, live
node sell.ts teapot 100 10 60     # terminal 3: from 100, in steps of 10, for 60 seconds
node bid.ts ann teapot            # terminal 3, once the seller is done
node bid.ts bob teapot            # terminal 4
```

Type an amount in a bidder's terminal, and Enter:

```text ann
ann may bid on the teapot
100: taken
120: refused, bid 130 or more
130: taken
```

The watcher sees each bid that was taken, and then the end:

```text the watcher
teapot: 100, 60 s left
teapot: 100 from ann, 48 s left
teapot: 120 from bob, 41 s left
teapot: 130 from ann, 35 s left
teapot: sold to ann for 130
```

The first line may come twice: once for the name, once for the opening.

Now sell another lot, and bid on it. The server that takes the bids says so:

```text fero run
2        took 100 from ann for cup
```

`fero ls lots` shows the pid of server 2. Kill it with `kill -9` just before the end. Within a second
or two the other two agree on who leads, and the watcher shows the winner. When the dead server is
back, the winner stays.

## What to look at

- An open lot is one row in `lots`, with a **ttl**. When the ttl ends, fero removes the row, and that
  is the close. It has one place in the log among the bids, so each bid came before it or after it.
- `bid` is a **method**: the server checks the step, not each bidder's own code. With methods, `lots`
  is changed through them alone, so a lot is opened by one too, `start`.
- `bid` is called on a lot, so it **acts alone** there: it reads the lot, checks the bid and writes it,
  and no other bid comes in between. If the lot closes in between, fero runs it again, and it says
  `not open`.
- A bid near the end writes the row with a longer ttl. The lot stays open for 5 more seconds.
- `board` is a **derived** resource. When a lot goes, the board gets `sold: true` beside the last bid,
  once, though each of the three servers runs that code.
- `{ retry: true }` on the call asks again if the server died before it answered. That is safe: the
  method knows the highest bid. If someone has bid more by then, the answer is `refused`: bid more.
- If the leader dies near the end, no bid is taken until another leads, and the lot may close a
  little late. A lot whose time runs out in that gap may close before the next bid gets in.
- Anyone who can reach the servers can bid under any name, and write `board` by hand. Rules for who
  may do what are not built yet.

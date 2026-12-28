# 42: wallets

Ann, ben and cat send money to each other. What must change together is in one row, so one batch
moves the money and writes the history: all of it happens, or none of it.

```sh
node server.ts 1      # terminal 1
node server.ts 2      # terminal 2
node server.ts 3      # terminal 3
node watch.ts         # terminal 4: adds up all wallets at each change
node wallet.ts ann    # terminal 5
node wallet.ts ben    # terminal 6
```

Type `ben 5` in ann's terminal, then `ben 500`, then `history`:

```text ann
ann has 100
ann has 95
sent 5 to ben
not sent: too little money, or no such wallet
history: -5 to ben
history: 100 at first, 95 now
```

The watcher saw one change, and no money made or lost:

```text the watcher
300 in all: ann 100, ben 100, cat 100
300 in all: ann 95, ben 105, cat 100
```

Each server prints its pid and what it leads. Kill the one that leads `bank/1`, where the wallets
are, and send again at once:

```sh
kill -9 4242
```

The send takes a second or two, and the money moves once. If the server died with a send in hand,
the wallet says `no answer, asking again`. Start the dead server again with the same command.

## What to look at

- The bank is one row, `all`, with `money` and `sends`. A batch writes one row only, and a reader
  sees all of a batch or nothing of it. So the sum is right at every read.
- `op.incr(-amount, { min: 0 })` keeps a wallet from going below zero, however many send at once.
- `{ if: { present: true } }` on the other wallet stops a send to a name that is not there.
- **A call is sent once.** If its server dies nobody knows whether it ran. So the wallet gives each
  send an id, and asks again with the same one. `{ if: { absent: true } }` on that id lets it
  happen once, and `{ if: { equals: send } }` then tells the same send from another with its id.
- The list of sends is the history, and also how the bank knows an id it has seen.
- `send` is a method, so the servers check the amount. Else a wallet could send -5, and take money.
- The row keeps every send, so each one makes the next a little slower. That is fine for some
  thousands. A bank with more must move old sends out of the row.

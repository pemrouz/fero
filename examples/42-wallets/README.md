# 42: wallets

Ann, ben and cat send money to each other. What must change together is in one row, so one batch
moves the money and writes the history: all of it happens, or none of it.

```sh
fero run --copies 3   # terminal 1
node watch.ts         # terminal 2: adds up all wallets at each change
node wallet.ts ann    # terminal 3
node wallet.ts ben    # terminal 4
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

`fero ls bank` shows which server leads `bank/1`, where the wallets are, and its pid. Kill it with
`kill -9`, and send again at once.

The send takes a second or two, and the money moves once, also if the server died with it in hand.

## What to look at

- The bank is one row, `all`, with `money` and `sends`. A batch writes one row only, and a reader
  sees all of a batch or nothing of it. So the sum is right at every read.
- `op.incr(-amount, { min: 0 })` keeps a wallet from going below zero, however many send at once.
- `{ if: { present: true } }` on the other wallet stops a send to a name that is not there.
- If a server dies nobody knows whether a call it had ran. So a call is sent once, unless it says
  `{ retry: true }`: then fero asks again, and the method may run twice. The wallet gives each send an
  id, and `{ if: { absent: true } }` on that id lets the money move once. The second time the method
  reads the send it finds there, and answers as the first time.
- The list of sends is the history, and also how the bank knows an id it has seen.
- `send` is a method, so the servers check the amount. Else a wallet could send -5, and take money.
- The row keeps every send, so each one makes the next a little slower. That is fine for some
  thousands. A bank with more must move old sends out of the row.

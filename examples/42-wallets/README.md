# 42: wallets

Ann, ben and cat send money to each other. What must change together is in one row, so one method
moves the money and writes the history: all of it happens, or none of it.

```sh
fero run --servers 3  # terminal 1
node watch.ts         # terminal 2: adds up all wallets at each change
node wallet.ts ann    # terminal 3
node wallet.ts ben    # terminal 4
```

Type `ben 5` in ann's terminal, then `ben 500`, then `history`:

```text ann
ann has 100
ann has 95
sent 5 to ben
not sent: too little money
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

- The bank is one row, `all`, with `money` and `sends`. `send` is a **method** called on that row, so
  it acts alone there, and a reader sees all it wrote or nothing of it. The sum is right at every read.
- `send` reads the money, checks it, and writes. However many send at once, nothing changes between
  the read and the write, so no wallet goes below zero. If it throws, nothing it wrote is kept.
- If a server dies nobody knows whether a call it had ran. So a call is sent once, unless it says
  `{ retry: true }`: then fero asks again, and the method may run twice. The wallet gives each send an
  id, and the method looks for that id first. The second time it finds the send there, and answers as
  the first time.
- The list of sends is the history, and also how the bank knows an id it has seen.
- The servers check the amount, not the wallet's own code. Else a wallet could send -5, and take money.
  They cannot check yet who calls: rules for who may do what are not built.
- `send` reads two parts of the row, the send it was given and the money, so it is as quick with a
  long list of sends as with a short one. But the row grows with each send, and `history` reads all
  of it: a bank with many thousands must move old sends out of the row.

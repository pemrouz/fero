# 13: wait

Read a row once it is as you want it. Nobody asks again and again, and nothing stays open after.

```sh
node server.ts          # terminal 1
node order.ts tea       # terminal 2, with no kitchen yet
```

```text order.ts
you asked for tea
no tea in 5 seconds: is the kitchen open?
```

Open the kitchen, and ask again:

```sh
node kitchen.ts         # terminal 3
node order.ts cake      # terminal 2
```

```text order.ts again
you asked for cake
your cake is ready
```

The kitchen made the tea too: it was still there to make.

## What to look at

- `order.get({ when })` calls your test with the row, and again after each change, until it says yes.
  Then you have the row, and the wait is over.
- `timeout: '5s'` ends the wait with the code `aborted`. Without one it waits as long as it takes.
- If the server stops and starts again meanwhile, the wait goes on.
- The test sees the newest row. If a row changes twice in a moment, it may never see the one between.
  For every change there is [12](../12-changes/README.md).
- A plain `order.get()` answers at once. It may be a moment behind what someone else was just told.
  `order.get({ fresh: true })` is never behind: it asks the server that decides about that row.
- The two programs never talk to each other. The row is all they share, so either may stop and come
  back.

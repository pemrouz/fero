# 11: streams

Some things happen too often to keep: a visit to a page, a click, a reading from a sensor. A
**stream** passes them on and keeps no rows. Here the server counts the visits and keeps the counts.

```sh
node server.ts      # terminal 1
node client.ts      # terminal 2
```

```text client.ts
sent 1000 visits in 110 ms
a visit, read back: no-rows
counted 1000 more
```

## What to look at

- `fero('visits', { server: true, rows: false })` makes the stream. You write to it as to any
  resource, and each answer means the visit is safe on disk. But there is nothing to read back: a
  `get()` is refused `no-rows`.
- `fero.derive` works on a stream as it does on rows (example 10), and counts each visit once.
- The client sends 100 at a time. A client may have 512 writes waiting for their answers; the next
  is refused `backpressure`.

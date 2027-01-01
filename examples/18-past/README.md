# 18: reading the past

fero keeps every write in its log, so a row can be read as it was: before someone's write, at some
time, or some changes ago. Here a wrong price is put right, and the day's changes are listed.

```sh
node server.ts      # terminal 1
node client.ts      # terminal 2
```

```text client.ts
bob wrote { price: 45, by: 'bob' } over { price: 4, by: 'ana' }
tea now: { price: 4, by: 'ana' }
this morning: { price: 3, by: 'ana' }
then: { price: 4, by: 'ana' }
the slip: { price: 45, by: 'bob' }
then: { price: 4, by: 'ana' }
three prices ago: 3
```

## What to look at

- `tea.past(slip.version)` is the row right after that write. Its `value` is what `get()` gave then.
- `step(-1)` is one change earlier, and `step(1)` one later. Neither asks the server again. Each gives
  `undefined` where there is no more to step to.
- `tea.past(morning, { to: 'latest' })` is the row as it was at that time, with each change from there to
  now. A `for` loop gives each change: the row after it, and what a live link would have been told,
  `c.diff`, `c.time` and `c.version`.
- A position is a version, a cursor, a `Date`, `-3` for before the last three changes, `'earliest'` or
  `'latest'`.
- A past is a value. It never changes and holds nothing open, so there is nothing to end.
- It works on a row, a field of one, and a room ([17](../17-rooms/README.md)). To read what every row did,
  use `changes()` ([12](../12-changes/README.md)).

Use it for an undo, for who changed what and when, or for a report as of midnight. To follow a row as it
changes, use `connect()` ([02](../02-live/README.md)).

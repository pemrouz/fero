# 17: rooms

Things that belong together, such as a room's messages, are a group of rows. You read a room, watch
it, empty it, or call a method on it, and the other rooms take no part.

```sh
node server.ts      # terminal 1
node client.ts      # terminal 2
```

```text client.ts
ana, bob and cy got the numbers 1, 2, 1
message 2: yes please, green
in tea: m1, m2
tea, cleared: undefined
cake: { m1: { by: 'cy', text: 'lemon or plum?' } }
heard in tea: add m1, add m2, update m2, remove m1, remove m2
```

## What to look at

- `rows: 'grouped'` stands beside `server: true`. A row then has two keys, its room and its own:
  `chat.data.tea.m2`. The client needs no such word: it learns it from the server.
- `chat.data.tea` is the room. `get()` gives all its rows, or `undefined` when it has none, and
  `connect` tells you of each change there and of none elsewhere. `chat.data.connect` tells of every
  room.
- `say` is called on a room, and nobody else writes in that room between its read and its write. So Ana
  and Bob, who speak at once, get 1 and 2. Cy, in another room, waits for neither.
- `edit` is called on one message. `at` says which: `'partition'` is a room, `'row'` a row in it.
- `ctx.at.remove()` empties the room, whole or not at all. `ctx.at.set({ ... })` gives it these rows and
  no others.
- With no methods, a client writes the rows itself: `tea.m3.set({ by: 'ana', text: 'bye' })`, or
  `tea.remove()`. Each row may have its own end, as in [08](../08-expiry/README.md).
- A resource says this once, at its first open, and keeps it. One with `rows: 'grouped'` cannot go back
  to plain rows.

Use it when rows are read or emptied together: a room's messages, a cart's lines, a board's cards. A row
that stands by itself needs no room.

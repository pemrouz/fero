# 02: live

Every client sees every change, as it happens. Nobody asks again, and nobody refreshes.

```sh
node server.ts      # terminal 1
node board.ts       # terminal 2
node board.ts       # terminal 3
```

Type a name and a price at one board, and Enter. Both boards show it:

```text a board
no prices yet
tea 3
tea 4
```

## What to look at

- `shop.data.connect(fn)` calls `fn` with all the rows now, and again after each change. It is a
  **live link**: it stays until you call `disconnect()` on what it gives back.
- Connect to less and you hear less: `shop.data.tea.connect(fn)` is one row, and
  `shop.data.tea.price.connect(fn)` one field.
- The rows are read-only. To change one, `set()` it: your own board hears of it the same way the
  other one does.
- `fn` has a second argument, the change itself: `c.diff` lists the rows that came, went or
  changed.
- Stop the server and start it again while the boards run. They find it by themselves.

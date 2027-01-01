# 06: all or nothing

Moving tea from the shelf to the window is two changes. If one cannot happen, neither may.

```sh
node server.ts      # terminal 1
node client.ts      # terminal 2
```

```text client.ts
moved 4: { shelf: 6, window: 4 }
moving 7: conflict at tea.shelf, nothing changed: { shelf: 6, window: 4 }
```

## What to look at

- `shop.batch([...])` sends several changes as one. Each names its `key`, a list: the row's key,
  then the fields down to the place.
- Only 6 teas are left on the shelf, so taking 7 is refused, and the window's `+7` with it, though
  it comes first in the list. The error's `key` names the change that was refused.
- Nobody ever sees one change without the other: a board on `tea` is told once.
- A batch changes one row. So keep what must change together in one row, as the two counts are here.
  Changes to two rows in one batch are refused `cross-partition`.

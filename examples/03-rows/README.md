# 03: rows, whole or in part

A row is any plain value: a number, a text, or objects and arrays inside each other. You can write
all of it, or any part.

```sh
node server.ts      # terminal 1
node client.ts      # terminal 2
```

```text client.ts
whole: { price: 3, from: { country: 'Kenya' } }
by field: { price: 4, from: { country: 'Kenya', farm: 'Kericho' } }
merged: { price: 5, from: { country: 'Kenya', farm: 'Kericho' }, stock: 10 }
a field removed: { price: 5, stock: 10 }
the row removed: undefined
a field of no row: absent-row
```

## What to look at

- `tea.set({ ... })` replaces the whole row. `tea.price.set(4)` changes one field and leaves the
  rest, so two people can change two fields of one row at once and both changes stay.
- `op.merge({ ... })` sets several fields at once, all or none.
- `tea.price.set(6)` needs the row to be there. Else it is refused `absent-row`. `op.merge` makes the
  row if there is none.
- A refused write rejects with a `FeroError`. Its `code` says why, and its `hint` what to try.
- A plain assignment works too: `tea.price = 5`, or `delete tea.from`. You get no answer to wait
  for, and nothing tells you if it was refused. Use it where that does not matter.

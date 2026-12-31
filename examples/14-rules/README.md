# 14: rules

A **check** is your function on the server. It sees each change before it lands and says whether it
may. So a rule about your data holds whoever writes, and however.

```sh
node server.ts      # terminal 1
node client.ts      # terminal 2
```

```text client.ts
order 0 cups: rule, order 1 cup or more
order 2 cups: done
make it 3: done
pay: done
make it 4: rule, it is paid: order again for more
take it back: rule, a paid order stays
bob pays: done
bob cancels: rule, a paid order stays
the order: { cups: 3, paid: true }
```

## What to look at

- `check(next, now)` stands beside `server: true`. `next` is the row as the write would leave it, and
  `now` is the row as it is. `next` is `undefined` when the write removes the row, and `now` is
  `undefined` when there is none yet. Both are the whole row, whichever field was written.
- It gives `true`, and the write lands. Or it gives a text, and the write is refused `rule`: nothing
  changes, and the writer reads your text in `reason`.
- Nothing comes between the check and the write. Bob pays and cancels at once, and the cancel is
  checked against the paid order, not the one his program last saw.
- Every writer is checked: clients, methods, and the server's own code. A batch lands whole or not at
  all, so one row turned down turns it all down. A method's writes are checked together, at its end.
- Keep it a plain function of the two rows. It cannot wait for anything, and fero may run it more than
  once for one write. If it throws, the write is refused `rule-threw`, and the server prints why.
- What fero does itself is not checked: a row that ends by its ttl still goes. Nor are rows written
  before you added the check, until someone writes them again.

A guard ([04](../04-guards/README.md)) is for what one writer thinks the row is. A method
([07](../07-methods/README.md)) is for how a change is made. A check is for what a row may be, whoever
changes it.

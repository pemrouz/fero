# 10: totals

Each sale is a row of its own. The server adds the sales up, and keeps the totals right while new
sales come in from every till.

```sh
node server.ts      # terminal 1
node till.ts        # terminal 2
node till.ts        # terminal 3
```

Type `tea 2` at one till and `cake 1` at the other. Both show both:

```text a till
sold: nothing yet
sold: 2 tea
sold: 1 cake, 2 tea
```

## What to look at

- `fero.derive(sales, totals, fn)` runs `fn` for each change to `sales`, and `fn` writes to
  `totals`. `{ from: sale }` says which sale the write came from. That is how fero counts each sale
  exactly once, even if the server stops half way and starts again.
- Each sale is a row with a key of its own, and `fero.id()` makes the key.
- `op.incr(n)` on a row that is not there yet starts from 0.
- Nobody reads all the sales to show a total, so it stays fast however many there are.
- The totals come a moment after the sale.
- `fn` may use only the change it is given: no clock, no random number, nothing kept in a variable.

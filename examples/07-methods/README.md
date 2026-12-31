# 07: methods

A **method** is your code, running on the server. Clients call it and get its answer, so a rule
lives in one place and not in every client.

```sh
node server.ts      # terminal 1
node client.ts      # terminal 2
```

```text client.ts
sell 2: { left: 3 }
sell 4: conflict 
sell 0.5: threw sell a whole number, 1 or more
the row: { stock: 3, sold: 2 }
```

## What to look at

- `sell: { at: 'row', run(n, ctx) { ... } }` declares it, and `shop.data.tea.sell(2)` calls it on the
  row `tea`. A method takes one value, then `ctx`. In the method, `ctx.at` is that row and `ctx.data`
  the whole table.
- `at` says where it may be called: a call elsewhere is refused `bad-path`, and your code does not
  run. A plain function, `sell(n, ctx) { ... }`, is called on the whole table: `shop.data.sell(2)`.
- What the method returns is the caller's answer. It comes once the method's writes are safe.
- With methods, a table is changed through them alone: a client's own `tea.set(...)` is refused
  `methods-only`, and the answer names the methods. The server's own writes go.
- What it throws reaches the caller as a `FeroError` with the code `threw`, and your words in
  `reason`.
- Always `await` a write in a method. Then, if it is refused, the caller gets its code, as the sale
  of 4 does here. Without `await` nobody hears of it.
- What a method wrote before it threw stays. So check first, and write after.
- A method can read too: `await ctx.at.get()` gives the row as this server holds it, the method's own
  writes in it. `sell` needs no read: the `op` counts down on the row as it is, and stops at 0.

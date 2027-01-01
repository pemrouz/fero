# 07: methods

A **method** is your code, running on the server. Clients call it and get its answer, so a rule
lives in one place and not in every client.

```sh
node server.ts      # terminal 1
node client.ts      # terminal 2
```

```text client.ts
sell 2: { left: 3 }
sell 4: threw only 3 left
sell 0.5: threw sell a whole number, 1 or more
the row: { stock: 3, sold: 2 }
```

You can call them without a program of your own, too: the row, the method, its value.

```sh
fero call shop tea sell 1
fero call shop tea fill 5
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
- A method called on a row **acts alone** on it. Two clients may sell the last tea at once, and one
  of them is told `only 0 left`: nothing changes between what `sell` reads and what it writes.
- What it throws reaches the caller as a `FeroError` with the code `threw`, and your words in
  `reason`. Then nothing it wrote is kept.
- fero may run a method again before it answers, when something else changed the row meanwhile: the
  server's own write, or the end of a ttl. So keep to the row, and send no mail from it.
- It reads and writes its own row only. For more than one, declare a plain function: it runs on the
  whole table, and calls the methods of the rows.
- `export type Shop = typeof shop` is all a client needs to know the rows and the methods, so
  `tea.sell('two')` does not compile. TypeScript works the methods out by itself, and is told only
  what a row holds: `fero.of<Goods>()`, and then the call as ever.

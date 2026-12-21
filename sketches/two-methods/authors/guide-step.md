# Writing methods (the guide)

A **resource** holds **rows** by key. A row's value is plain data. A **method** is a function you
write that runs on the server that leads the row, when a client calls it on a path:

```ts
export const counters = {
  async bump(by, ctx) {
    const row = await ctx.at.get()            // { n: 4, note: 'x' }, or undefined for no row
    ctx.at.n.set(row.n + by)                  // a field
    return row.n + by                         // the caller's answer
  },
}
// a client: await counters.data.home.bump(2)       ctx.at is then the row `home`
```

**Reading.** `await ctx.at.get()` gives the value at the path the call was made on; step further
with `ctx.at.n.get()` or `ctx.at[id].get()`. What you get is frozen: to change it, set a new value.

**Writing.** `x.set(value)` sets a whole row or one field, and makes what is missing on the way
inside a row. `x.remove()` removes a row or a field. A field of a row that is not there cannot be
set: set the whole row.

**Refusing.** Throw: `throw new Error('no such thing')`. The caller gets those words.

**A key of two steps.** In some resources a row's key has two steps, such as a list and an item.
All rows under one first step are one **partition**. A method called on `lists.data.home` has the
whole partition at `ctx.at`: `await ctx.at.get()` gives every row in it as `{ [id]: value }`, and
`ctx.at[id]` is one row.

## A method acts as if it ran alone

A method called on a row or a partition **acts as if nothing else ran there at the same time**:

- What it reads is the newest there is, and does not change under it.
- Its writes are kept back until it returns. Then all of them land together with its answer, or none.
  It sees its own writes when it reads again.
- If it throws, none of its writes land.
- If something it read did change before it ended, it is run again from the start, and nobody sees
  the first run. So its code may run more than once: change nothing outside it.

So read, decide and write, in plain code:

```ts
async move({ from, to, n }, ctx) {                    // called on a partition of accounts
  const a = await ctx.at[from].get(), b = await ctx.at[to].get()
  if (a.cents < n) throw new Error('too little')
  ctx.at[from].cents.set(a.cents - n)
  ctx.at[to].cents.set(b.cents + n)
}
```

Calls on one partition go one after the other at its leader, so many calls on one row do not get in
each other's way. Other code's plain writes can: a call that was run again 8 times and still found
something changed is refused, with an error whose `e.code` is `'conflict'`, and nothing of it is
stored. That is rare, since a call that is run again goes with fewer others beside it. Read only
what you need: a method that reads a whole partition is run again if any row of it changed, and one
that reads a single row only if that row did.

Two limits come with it:

- **It reads and writes only what it was called on**: its row, or the rows of its partition.
- **It may not wait for anything outside**: no fetch, no timer, no other method. It is refused if it
  does.

## Methods on the root

A method called on the root, `r.data.sync(arg)`, is ordinary code. It may wait for anything, takes
as long as it needs, and has none of the promises above. It calls methods on rows through
`ctx.data`, as a client does, and an error of theirs reaches it with its words in `e.reason`:

```ts
async sync({ id }, ctx) {
  const rate = await fetchRate(id)                    // outside work, first
  return ctx.data[id].apply({ rate })                 // then a method on the row, which acts alone
}
```

If you do not catch a row method's error in the root method, the root method's caller gets the same
words.

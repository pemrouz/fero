# Writing methods (the guide)

A **resource** holds **rows** by key. A row's value is plain data. A **method** is a function you
write that runs on the server that leads the row, when a client calls it on a path:

```ts
export const counters = {
  async bump(by, ctx) {
    const a = await ctx.at.n.set(op.incr(by))        // a field, changed by an op
    return a.value                                   // the caller's answer
  },
}
// a client: await counters.data.home.bump(2)       ctx.at is then the row `home`
```

**Reading.** `await ctx.at.get()` gives the value at the path the call was made on, or `undefined`;
step further with `ctx.at.n.get()` or `ctx.at[id].get()`. `get({ version: true })` gives
`{ value, version }`. What you get is frozen: to change it, set a new value.

**Writing.** `await x.set(value)` sets a whole row or one field; `await x.remove()` removes one. A
field of a row that is not there cannot be set. An error thrown out of a method is its refusal:
the caller gets its words.

**A key of two steps.** In some resources a row's key has two steps, such as a list and an item.
All rows under one first step are one **partition**. A method called on `lists.data.home` has the
whole partition at `ctx.at`: `await ctx.at.get()` gives every row in it as `{ [id]: value }`, and
`ctx.at[id]` is one row.

## A method is not a transaction

A method may wait for anything. **Other calls and writes run between its lines**: what it read may
have changed by the time it writes, and each write lands on its own, so an error or a crash between
two writes leaves the first. A plain read, then a plain set, loses updates. The database closes the
gap for you in four ways (`import { op } from './op.ts'`):

- **An op** is worked out by the leader on the newest value: `x.set(op.incr(-n, { min: 0 }))`. Its
  answer's `value` is the result. Past a bound it is refused. A missing row or field counts as 0.
- **A condition**: `x.set(value, { if: { version } })`, or `if: { equals: v }`, `{ absent: true }`,
  `{ present: true }`, is checked by the leader on the newest value. `version` is the row's. On a
  field, the others test that field.
- **`x.set(fn)`** reads, calls `fn(value)` and writes what it returns if nothing changed since; if
  something did, it does so again, up to 8 times. `undefined` from `fn` writes nothing. An error
  thrown in `fn` ends it. On a field it looks at that field alone.
- **A batch**: `await ctx.batch([{ key: ['home', 'a'], value: 1 }, { key: ['home', 'b'], remove: true }])`
  lands whole or not at all. Its writes are in one partition; `key` is a row's key, then a field's
  path; a value may be an op, and a write may have its own `if`. One that fails refuses the whole
  batch. The answer is a list, one for each write.

A refused condition, bound, batch or worn out `set(fn)` throws an error whose `e.code` is
`'conflict'`. Catch it to read again and retry, or to refuse in your own words.

```ts
async move({ list, from, to, n }, ctx) {              // called on a partition of accounts
  try {
    await ctx.batch([
      { key: [list, from, 'cents'], value: op.incr(-n, { min: 0 }) },
      { key: [list, to, 'cents'], value: op.incr(n) },
    ])
  } catch (e) { throw e.code === 'conflict' ? new Error('too little') : e }
}
```

**A rule over many rows.** No condition covers rows you only read, or rows that were not there. If a
write is right only because of what other rows hold, let every such write also change one shared row
of the partition, in the same batch, `if` its `version` is the one you read before you looked.

## Methods on the root

A method called on the root, `r.data.sync(arg)`, has no row at `ctx.at`. It reaches any row through
`ctx.data[id]`, with all of the above, and may call methods on rows.

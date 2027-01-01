# What TypeScript knows of a resource

A resource can be given the type of its rows, and TypeScript then checks each read, write and call on it (A11's `types.1`; [SURFACE.md](SURFACE.md) section 6). **It is built**, and an installed fero brings it. Types change nothing at run time: with none, everything is `any` and works as before.

## 1. What a user writes

```ts
type Item = { left: number; title: string }

const stock = await fero<Item>('stock')              // a client
const row = await stock.data.tea.get()               // Item | undefined
await stock.data.tea.left.set(op.incr(-1))
await stock.data.tea.left.set('one')                 // does not compile

const mine = await fero<Item>('stock', { server: true })   // a server
```

A server with methods says its rows with `fero.of<Row>()`, and its methods' types are worked out from their code. A client takes all of it from the server's handle, with nothing written twice:

```ts
// server.ts
const shop = await fero.of<Item>()('shop', {
  methods: { sell: { at: 'row', run: async (n: number, { at }) => (await at.left.set(op.incr(-n))).value } },
})
export type Shop = typeof shop

// client.ts, or a page
import type { Shop } from './server.ts'
const shop = await fero<Shop>('shop')
const left = await shop.data.tea.sell(2)             // number
```

`import type` is gone before the code runs, so a page that takes `Shop` from the server's file does not load it.

**Rows in groups** ([GROUPED.md](GROUPED.md)) say so in the open, on either side. A client typed by the server's handle needs no word: the type holds it.

```ts
const chat = await fero<Msg>('chat', { rows: 'grouped' })
const room = await chat.data.general.get()           // Rows<Msg> | undefined
const text = await chat.data.general.m1.text.get()   // string | undefined
```

**Why `fero.of<Item>()` has a second pair of brackets.** In one call TypeScript is told every type or works out every type, never some of each. The first call is told the row; the second works out the methods. `fero<Item>('shop', { methods })` does not compile, and its message is the form above.

## 2. What the types say

- **A read may find no row**, so it gives `Row | undefined`. In a link's `rows`, any key may be missing.
- **A write gives the whole row, or a field's own type.** An op fits where its result does: `op.incr` on a number, `op.push('a')` on a list of texts, `op.merge` with fields the row has.
- **A client of a resource with methods writes through them alone** (`method-surface.1`), so its `set` and `remove` are not there to call.
- **A room is written whole** (`rows: 'grouped'`): `set` takes its rows, and `if`, `ttl` and `while` stay a row's. A method `at: 'partition'` is called on a room, one `at: 'row'` on a row of it.
- **A `when` that says a row is there gives a row**: `get({ when: (r) => r !== undefined })` is a `Row`. TypeScript works that out for such a plain test alone; `r !== undefined && r.left > 0` gives `Row | undefined`.
- **They say what is built.** `sum()` over every row, `past()` and `scan()` are not yet: the message says what to write till then.
- **Typed code writes with `set`.** `data.tea = row` compiles only where nothing is typed: TypeScript cannot give what is read and what is written there two types, and the write's answer would be lost.

**A mistake says the right form.** Where fero knows what you meant, the message is what to write:

```text
bolt.changes({ from: Date.now() - 60_000 })
  a time is a Date; a count back is a literal such as -5
```

## 3. Where they are weaker than they look

- **`noUncheckedIndexedAccess`** makes `data.tea` maybe `undefined`, since it is a key like any other. `data.at('tea')` is never that. The types already say that a row read may be missing, with the flag or without it.
- **Below a key held in a variable** a value is not checked: `stock.at(id, field).set(...)` with `field` a `string`. A field written as a text is.
- **A method does not know the others** in `fero.of<Row>()`: on `ctx.data.tea` call one by its name, `ctx.data.tea.call('sell', 2)`, whose answer is `any`. Their types are worked out from the same code, so they are not there yet.
- **A batch's items** are checked for whole rows; a field's value there is not.
- **`fero('shop')` with no type** is `any` all the way down, a wrong field's name too.
- **In a page**, TypeScript shows `fero` as Node's: `server: true`, `fero.spawn` and `fero.derive` compile there. The page's `fero` refuses the first with a line that says why, and has neither of the others.

## 4. How it is held

- **`client/src/types.ts` and `server/types.ts` are the types**, and hold no code. `fero` is given them where each entry names it (`server/index.ts`, `client/src/web.ts`), so the code that opens a resource stays as it is. What fero gives app code has its type there and nowhere else.
- **[`types/right.ts`](../types/right.ts)** holds each form that must compile, with a check that a type is exactly what it says, `any` not among them; `page.ts` a page's. **[`types/wrong.ts`](../types/wrong.ts)** holds the mistakes: each has the words its message must hold, and TypeScript must refuse that line and no other (`types.1`). `node tools/typecheck.mjs types` runs them.
- **An app brings its own TypeScript**, and two of them may work out a type argument in two ways. The gate runs the one on the PATH; `TSC=<path> node tools/typecheck.mjs types` runs another. 5.8, 5.9 and 6.0 pass; 7.1 takes every right line and refuses every wrong one, three of them in other words.
- **The package** (`tools/pack.mjs`): TypeScript writes the declarations of Node's entry, and the few that entry reaches go in, 35 KB; what is marked `@internal` stays out. The same lines are then checked in a fresh folder against the installed package, as Node's code and as a page's behind a bundler.

# The task

Write one TypeScript file that exports five constants: `stock`, `claim`, `rooms`, `order` and
`slow`. Each is an object of methods, `{ async name(arg, ctx) { ... } }`, for one resource. Types
may be loose (`any`). Node runs the file by stripping its types, so no `enum` and no parameter
properties. Read the guide first: it is all there is to know about the database.

**Many callers call these methods at the same moment, on the same rows, and other code of the app
writes to some of the same rows. A server may die at any point. The rules must hold all the same.**
A call that is refused changes nothing. Refuse with exactly the errors named here.

1. **stock**: one row an item, `{ stock: number, seen: number }`.
   - `take(n)`, called on an item: takes `n` from its stock and returns what is left. Fewer than `n`
     left: `throw new Error('sold out')`.
   - `add(n)`, called on an item: adds `n` to its stock.
   - Rules: the stock never goes below zero, and no unit is sold twice or lost. A feed adds one to
     the same `stock` field every few milliseconds, by a write of its own.
2. **claim**: one row a job, `{ owner: string | null, claims: number, seen: number }`.
   - `claim(who)`, called on a job: if it has no owner, `who` becomes its owner, `claims` goes up by
     one, and the new `claims` is returned. If it has one: `throw new Error('taken')`.
   - `release(who)`, called on a job: if `who` owns it, `owner` becomes `null`. If not:
     `throw new Error('not yours')`.
   - Rules: one owner at a time, no two claims get the same number, and `claims` counts exactly the
     claims that were given. Other code sets `seen` to rising numbers: it must never go back.
3. **rooms**: a row's key has two steps, the room and then a booking's id (it starts with `b`). A
   booking's row is `{ from: number, to: number }`. A room may hold other rows too: `note`, which
   other code writes, and any you need.
   - `book({ room, id, from, to })`, called on the room: stores the booking, unless it overlaps one
     that is there: then `throw new Error('taken')`. One may start where another ends.
   - `cancel({ room, id })`, called on the room: removes the booking.
   - Rule: no two bookings of a room overlap, ever.
4. **order**: a row's key has two steps, the day and then the row's name. For each order: `o:<id>`
   is `{ lines: <how many> }`, and `l:<id>:<i>`, `i` from 0, is `{ item, cents }`, its `cents` the
   line's quantity times its price. The row `total` is `{ cents, count }`, the sum and the number of
   all the day's orders. A new day has no rows at all.
   - `place({ day, id, lines })`, called on the day, `lines` a list of `{ item, qty, cents }`:
     stores the order, counts it in `total` and returns its sum. A line whose `qty` is not above
     zero: `throw new Error('bad line ' + item)`.
   - Rules: an order's rows and its share of the total are stored together or not at all, and
     `total` always equals the rows.
5. **slow**: one row an item, `{ stock: number, earned: number }`.
   - `buy({ item, n })`, called on the root of the resource (no row): gets the item's price with
     `await lookup(item)`, takes `n` from the stock, adds `n` times the price to `earned`, and
     returns the stock left. Fewer than `n` left: `throw new Error('sold out')`. `lookup` asks
     another service, takes about 20 ms, and is imported: `import { lookup } from './lookup.ts'`.
   - Rules: as for stock, and `stock` and `earned` always change together.

You may add methods and rows of your own. There is no database to try it on, so read your code
through once more against the rules when it is written.

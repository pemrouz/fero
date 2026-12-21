import { lookup } from './lookup.ts'

export const stock = {
  async take(n: any, ctx: any) {
    const left = await ctx.at.stock.get()           // undefined for no row
    if (!(left >= n)) throw new Error('sold out')
    ctx.at.stock.set(left - n)
    return left - n
  },

  async add(n: any, ctx: any) {
    const row = await ctx.at.get()
    if (!row) ctx.at.set({ stock: n, seen: 0 })
    else ctx.at.stock.set(row.stock + n)
  },
}

export const claim = {
  async claim(who: any, ctx: any) {
    const row = await ctx.at.get()
    if (row?.owner != null) throw new Error('taken')
    const claims = (row?.claims ?? 0) + 1
    if (!row) {
      ctx.at.set({ owner: who, claims, seen: 0 })
    } else {
      // field writes only: `seen` belongs to other code
      ctx.at.owner.set(who)
      ctx.at.claims.set(claims)
    }
    return claims
  },

  async release(who: any, ctx: any) {
    const owner = await ctx.at.owner.get()
    if (owner == null || owner !== who) throw new Error('not yours')
    ctx.at.owner.set(null)
  },
}

// A room's bookings are also kept together in the row `index` ({ [id]: { from, to } }),
// so that booking never reads `note`, and writes to it cannot make `book` run again.
async function bookingsOf(ctx: any) {
  const index = await ctx.at.index.get()
  if (index) return index
  // no index yet: build it from the booking rows that are there
  const rows = (await ctx.at.get()) ?? {}
  return Object.fromEntries(Object.entries(rows).filter(([key]) => key.startsWith('b')))
}

export const rooms = {
  async book({ id, from, to }: any, ctx: any) {
    const bookings = await bookingsOf(ctx)
    const same = bookings[id]
    if (same && same.from === from && same.to === to) return   // a repeat of a stored booking
    const overlaps = Object.values(bookings).some((b: any) => from < b.to && b.from < to)
    if (overlaps) throw new Error('taken')
    ctx.at[id].set({ from, to })
    ctx.at.index.set({ ...bookings, [id]: { from, to } })
  },

  async cancel({ id }: any, ctx: any) {
    const { [id]: gone, ...rest } = await bookingsOf(ctx)
    if (!gone) return
    ctx.at[id].remove()
    ctx.at.index.set(rest)
  },
}

export const order = {
  async place({ id, lines }: any, ctx: any) {
    for (const line of lines) {
      if (!(line.qty > 0)) throw new Error('bad line ' + line.item)
    }

    // an order that is already stored (a call sent again) is not counted twice
    const stored = await ctx.at['o:' + id].get()
    if (stored) {
      let sum = 0
      for (let i = 0; i < stored.lines; i++) sum += (await ctx.at[`l:${id}:${i}`].get()).cents
      return sum
    }

    const total = (await ctx.at.total.get()) ?? { cents: 0, count: 0 }
    let sum = 0
    lines.forEach((line: any, i: number) => {
      const cents = line.qty * line.cents
      sum += cents
      ctx.at[`l:${id}:${i}`].set({ item: line.item, cents })
    })
    ctx.at['o:' + id].set({ lines: lines.length })
    ctx.at.total.set({ cents: total.cents + sum, count: total.count + 1 })
    return sum
  },
}

export const slow = {
  // on the root: the outside lookup first, then one method on the item's row
  async buy({ item, n }: any, ctx: any) {
    const price = await lookup(item)
    return ctx.data[item].sell({ n, price })
  },

  async sell({ n, price }: any, ctx: any) {
    const row = await ctx.at.get()
    if (!(row?.stock >= n)) throw new Error('sold out')
    ctx.at.stock.set(row.stock - n)
    ctx.at.earned.set(row.earned + n * price)
    return row.stock - n
  },
}

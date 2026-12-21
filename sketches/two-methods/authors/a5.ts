import { lookup } from './lookup.ts'

export const stock = {
  async take(n: number, ctx: any) {
    const row = await ctx.at.get()
    if (!row || !(row.stock >= n)) throw new Error('sold out')
    const left = row.stock - n
    ctx.at.stock.set(left)
    return left
  },

  async add(n: number, ctx: any) {
    const row = await ctx.at.get()
    if (row) ctx.at.stock.set(row.stock + n)
    else ctx.at.set({ stock: n, seen: 0 })
  },
}

export const claim = {
  async claim(who: string, ctx: any) {
    const row = await ctx.at.get()
    if (!row) {
      ctx.at.set({ owner: who, claims: 1, seen: 0 })
      return 1
    }
    if (row.owner != null) throw new Error('taken')
    const claims = row.claims + 1
    // Field writes only: `seen` belongs to other code.
    ctx.at.owner.set(who)
    ctx.at.claims.set(claims)
    return claims
  },

  async release(who: string, ctx: any) {
    const row = await ctx.at.get()
    if (!row || row.owner == null || row.owner !== who) throw new Error('not yours')
    ctx.at.owner.set(null)
  },
}

// `slots` is a row of our own that repeats every booking of the room, as { [id]: { from, to } }.
// Booking reads only it, so that other code's writes to `note` do not make `book` run again.
// Its name must not start with `b`, which marks a booking's row.
async function slotsOf(ctx: any) {
  const slots = await ctx.at.slots.get()
  if (slots) return slots
  // First use in this room: gather any bookings that are already there.
  const rows = (await ctx.at.get()) ?? {}
  return Object.fromEntries(Object.entries(rows).filter(([key]) => key.startsWith('b')))
}

export const rooms = {
  async book({ id, from, to }: any, ctx: any) {
    const slots: any = await slotsOf(ctx)
    const overlaps = Object.values(slots).some((b: any) => from < b.to && b.from < to)
    if (overlaps) throw new Error('taken')
    ctx.at[id].set({ from, to })
    ctx.at.slots.set({ ...slots, [id]: { from, to } })
  },

  async cancel({ id }: any, ctx: any) {
    const { [id]: _gone, ...rest }: any = await slotsOf(ctx)
    ctx.at[id].remove()
    ctx.at.slots.set(rest)
  },
}

export const order = {
  async place({ id, lines }: any, ctx: any) {
    for (const line of lines) {
      if (!(line.qty > 0)) throw new Error('bad line ' + line.item)
    }

    // An id that is already stored (a call sent again) is not counted twice: answer with its sum.
    const stored = await ctx.at['o:' + id].get()
    if (stored) {
      let sum = 0
      for (let i = 0; i < stored.lines; i++) sum += (await ctx.at[`l:${id}:${i}`].get()).cents
      return sum
    }

    let sum = 0
    lines.forEach(({ item, qty, cents }: any, i: number) => {
      ctx.at[`l:${id}:${i}`].set({ item, cents: qty * cents })
      sum += qty * cents
    })
    ctx.at['o:' + id].set({ lines: lines.length })

    const total = (await ctx.at.total.get()) ?? { cents: 0, count: 0 }
    ctx.at.total.set({ cents: total.cents + sum, count: total.count + 1 })
    return sum
  },
}

export const slow = {
  // Root method: the slow outside work comes first, then one row method does the sale.
  async buy({ item, n }: any, ctx: any) {
    const price = await lookup(item)
    return ctx.data[item].sell({ n, price })
  },

  // Called on an item by `buy`. Stock and earnings change together.
  async sell({ n, price }: any, ctx: any) {
    const row = await ctx.at.get()
    if (!row || !(row.stock >= n)) throw new Error('sold out')
    const left = row.stock - n
    ctx.at.stock.set(left)
    ctx.at.earned.set(row.earned + n * price)
    return left
  },
}

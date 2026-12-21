import { lookup } from './lookup.ts'

// Methods on rows read only the fields or rows they need, so that other code's
// writes elsewhere do not make them run again.

export const stock = {
  async take(n: number, ctx: any) {
    const have = await ctx.at.stock.get()
    if (have === undefined || have < n) throw new Error('sold out')
    ctx.at.stock.set(have - n)
    return have - n
  },

  async add(n: number, ctx: any) {
    const have = await ctx.at.stock.get()
    if (have === undefined) ctx.at.set({ stock: n, seen: 0 })
    else ctx.at.stock.set(have + n)
  },
}

export const claim = {
  async claim(who: string, ctx: any) {
    const owner = await ctx.at.owner.get()
    if (owner != null) throw new Error('taken')
    const claims = await ctx.at.claims.get()
    if (claims === undefined) {
      ctx.at.set({ owner: who, claims: 1, seen: 0 })
      return 1
    }
    // Field writes only: `seen` belongs to other code.
    ctx.at.owner.set(who)
    ctx.at.claims.set(claims + 1)
    return claims + 1
  },

  async release(who: string, ctx: any) {
    const owner = await ctx.at.owner.get()
    if (owner == null || owner !== who) throw new Error('not yours')
    ctx.at.owner.set(null)
  },
}

// The row `spans` is our own: { [bookingId]: { from, to } }, a copy of the
// room's bookings. Reading it alone, not the whole room, keeps writes to `note`
// from making a booking run again. Bookings must only change through these methods.
export const rooms = {
  async book({ id, from, to }: any, ctx: any) {
    const spans = (await ctx.at.spans.get()) ?? {}
    for (const other of Object.values<any>(spans)) {
      if (from < other.to && other.from < to) throw new Error('taken')
    }
    ctx.at[id].set({ from, to })
    ctx.at.spans.set({ ...spans, [id]: { from, to } })
  },

  async cancel({ id }: any, ctx: any) {
    const spans = await ctx.at.spans.get()
    if (spans?.[id] === undefined) return
    ctx.at[id].remove()
    ctx.at.spans[id].remove()
  },
}

export const order = {
  async place({ id, lines }: any, ctx: any) {
    // The same id again (a caller's retry): count it once, answer with its stored sum.
    const placed = await ctx.at[`o:${id}`].get()
    if (placed !== undefined) {
      let stored = 0
      for (let i = 0; i < placed.lines; i++) {
        stored += await ctx.at[`l:${id}:${i}`].cents.get()
      }
      return stored
    }

    let sum = 0
    for (let i = 0; i < lines.length; i++) {
      const { item, qty, cents } = lines[i]
      if (!(qty > 0)) throw new Error('bad line ' + item)
      ctx.at[`l:${id}:${i}`].set({ item, cents: qty * cents })
      sum += qty * cents
    }
    ctx.at[`o:${id}`].set({ lines: lines.length })

    const total = (await ctx.at.total.get()) ?? { cents: 0, count: 0 }
    ctx.at.total.set({ cents: total.cents + sum, count: total.count + 1 })
    return sum
  },
}

export const slow = {
  // Called on the root: the outside call first, then one method that acts alone.
  async buy({ item, n }: any, ctx: any) {
    const price = await lookup(item)
    return ctx.data[item].apply({ n, price })
  },

  // Called on an item, by `buy`.
  async apply({ n, price }: any, ctx: any) {
    const row = await ctx.at.get()
    if (row === undefined || row.stock < n) throw new Error('sold out')
    ctx.at.stock.set(row.stock - n)
    ctx.at.earned.set(row.earned + n * price)
    return row.stock - n
  },
}

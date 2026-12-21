import { lookup } from './lookup.ts'

// Methods read single fields where they can, so that other code's writes to
// neighbouring fields or rows do not make them run again. They write single
// fields too, so that they never put an old value back over a newer one.

export const stock = {
  async take(n: any, ctx: any) {
    const have = await ctx.at.stock.get()
    if (have === undefined || !(have >= n)) throw new Error('sold out')
    ctx.at.stock.set(have - n)
    return have - n
  },

  async add(n: any, ctx: any) {
    const have = await ctx.at.stock.get()
    if (have === undefined) ctx.at.set({ stock: n, seen: 0 })
    else ctx.at.stock.set(have + n)
  },
}

export const claim = {
  async claim(who: any, ctx: any) {
    const owner = await ctx.at.owner.get()
    if (owner != null) throw new Error('taken')
    const claims = await ctx.at.claims.get()
    // no count yet: there is no row for this job, so set the whole row
    if (claims === undefined) {
      ctx.at.set({ owner: who, claims: 1, seen: 0 })
      return 1
    }
    ctx.at.owner.set(who)
    ctx.at.claims.set(claims + 1)
    return claims + 1
  },

  async release(who: any, ctx: any) {
    const owner = await ctx.at.owner.get()
    if (owner == null || owner !== who) throw new Error('not yours')
    ctx.at.owner.set(null)
  },
}

// The row `index` holds every booking of the room as { [id]: { from, to } }.
// Checking against it, not the whole room, means writes to `note` do not make
// a booking run again. It is always written together with the booking's row.
export const rooms = {
  async book({ id, from, to }: any, ctx: any) {
    const index = (await ctx.at.index.get()) ?? {}
    const overlaps = Object.values(index).some((b: any) => from < b.to && b.from < to)
    if (overlaps) throw new Error('taken')
    ctx.at[id].set({ from, to })
    ctx.at.index.set({ ...index, [id]: { from, to } })
  },

  async cancel({ id }: any, ctx: any) {
    const index = await ctx.at.index.get()
    if (index?.[id] === undefined) return
    const { [id]: _gone, ...rest } = index
    ctx.at[id].remove()
    ctx.at.index.set(rest)
  },
}

export const order = {
  async place({ id, lines }: any, ctx: any) {
    // An id that is already stored is not counted again: answer with its sum.
    const placed = await ctx.at['o:' + id].get()
    if (placed !== undefined) {
      let stored = 0
      for (let i = 0; i < placed.lines; i++) {
        stored += (await ctx.at[`l:${id}:${i}`].get()).cents
      }
      return stored
    }

    let sum = 0
    for (let i = 0; i < lines.length; i++) {
      const { item, qty, cents } = lines[i]
      if (!(qty > 0)) throw new Error('bad line ' + item)
      const lineCents = qty * cents
      ctx.at[`l:${id}:${i}`].set({ item, cents: lineCents })
      sum += lineCents
    }
    ctx.at['o:' + id].set({ lines: lines.length })

    const total = (await ctx.at.total.get()) ?? { cents: 0, count: 0 }
    ctx.at.total.set({ cents: total.cents + sum, count: total.count + 1 })
    return sum
  },
}

export const slow = {
  // Root method: does the outside work, then lets the item's row decide.
  async buy({ item, n }: any, ctx: any) {
    const price = await lookup(item)
    return ctx.data[item].sell({ n, price })
  },

  // Row method: stock and earned land together or not at all.
  async sell({ n, price }: any, ctx: any) {
    const have = await ctx.at.stock.get()
    if (have === undefined || !(have >= n)) throw new Error('sold out')
    const earned = await ctx.at.earned.get()
    ctx.at.stock.set(have - n)
    ctx.at.earned.set((earned ?? 0) + n * price)
    return have - n
  },
}

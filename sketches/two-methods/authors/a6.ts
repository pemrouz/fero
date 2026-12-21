import { lookup } from './lookup.ts'

export const stock = {
  async take(n: number, ctx: any) {
    const row = await ctx.at.get()
    if (!row || row.stock < n) throw new Error('sold out')
    ctx.at.stock.set(row.stock - n)
    return row.stock - n
  },
  async add(n: number, ctx: any) {
    const row = await ctx.at.get()
    if (row) ctx.at.stock.set(row.stock + n)
    else ctx.at.set({ stock: n, seen: 0 })
  },
}

// Only owner and claims are written on an existing row: seen belongs to other code.
export const claim = {
  async claim(who: string, ctx: any) {
    const row = await ctx.at.get()
    if (!row) {
      ctx.at.set({ owner: who, claims: 1, seen: 0 })
      return 1
    }
    if (row.owner !== null) throw new Error('taken')
    ctx.at.owner.set(who)
    ctx.at.claims.set(row.claims + 1)
    return row.claims + 1
  },
  async release(who: string, ctx: any) {
    const row = await ctx.at.get()
    if (!row || row.owner === null || row.owner !== who) throw new Error('not yours')
    ctx.at.owner.set(null)
  },
}

// The row `index` repeats the room's bookings as { [id]: { from, to } }, so that
// book reads one row and writes to `note` do not make it run again.
export const rooms = {
  async book({ id, from, to }: any, ctx: any) {
    const index = await ctx.at.index.get()
    const overlaps = Object.values(index ?? {}).some((b: any) => from < b.to && b.from < to)
    if (overlaps) throw new Error('taken')
    ctx.at[id].set({ from, to })
    if (index) ctx.at.index[id].set({ from, to })
    else ctx.at.index.set({ [id]: { from, to } })
  },
  async cancel({ id }: any, ctx: any) {
    const index = await ctx.at.index.get()
    if (!index?.[id]) return
    ctx.at[id].remove()
    ctx.at.index[id].remove()
  },
}

export const order = {
  async place({ id, lines }: any, ctx: any) {
    for (const { item, qty } of lines) {
      if (!(qty > 0)) throw new Error('bad line ' + item)
    }

    // An id already placed (a call sent again) is not stored or counted twice.
    const placed = await ctx.at['o:' + id].get()
    if (placed) {
      let stored = 0
      for (let i = 0; i < placed.lines; i++) {
        stored += (await ctx.at[`l:${id}:${i}`].get()).cents
      }
      return stored
    }

    const total = (await ctx.at.total.get()) ?? { cents: 0, count: 0 }
    let sum = 0
    lines.forEach(({ item, qty, cents }: any, i: number) => {
      ctx.at[`l:${id}:${i}`].set({ item, cents: qty * cents })
      sum += qty * cents
    })
    ctx.at['o:' + id].set({ lines: lines.length })
    ctx.at.total.set({ cents: total.cents + sum, count: total.count + 1 })
    return sum
  },
}

export const slow = {
  // Called on the root: the outside lookup first, then one method on the item's row.
  async buy({ item, n }: any, ctx: any) {
    const price = await lookup(item)
    return ctx.data[item].sell({ n, price })
  },
  // Called on an item, by buy: stock and earned change together.
  async sell({ n, price }: any, ctx: any) {
    const row = await ctx.at.get()
    if (!row || row.stock < n) throw new Error('sold out')
    ctx.at.stock.set(row.stock - n)
    ctx.at.earned.set(row.earned + n * price)
    return row.stock - n
  },
}

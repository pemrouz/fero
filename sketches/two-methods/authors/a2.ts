import { lookup } from './lookup.ts'

export const stock = {
  async take(n: number, ctx: any) {
    // read only `stock`; if the feed changes it before we end, the method is run again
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
    // fields only: `seen` is other code's, so it is never read or written on an existing row
    const owner = await ctx.at.owner.get()
    if (owner === undefined && (await ctx.at.get()) === undefined) {
      ctx.at.set({ owner: who, claims: 1, seen: 0 })
      return 1
    }
    if (owner != null) throw new Error('taken')
    const claims = (await ctx.at.claims.get()) + 1
    ctx.at.owner.set(who)
    ctx.at.claims.set(claims)
    return claims
  },

  async release(who: string, ctx: any) {
    const owner = await ctx.at.owner.get()
    if (owner == null || owner !== who) throw new Error('not yours')
    ctx.at.owner.set(null)
  },
}

// A room's row `cal` repeats its bookings, { [id]: { from, to } }, so that book() need not
// read the whole room and be run again each time other code writes `note`.
export const rooms = {
  async book({ id, from, to }: any, ctx: any) {
    let cal = await ctx.at.cal.get()
    const fresh = cal === undefined
    if (fresh) {
      // first booking through here: take in any booking rows the room already has
      const rows = (await ctx.at.get()) ?? {}
      cal = Object.fromEntries(Object.entries(rows).filter(([key]) => key.startsWith('b')))
    }
    if (Object.values(cal).some((b: any) => from < b.to && b.from < to)) throw new Error('taken')
    if (fresh) ctx.at.cal.set({ ...cal, [id]: { from, to } })
    else ctx.at.cal[id].set({ from, to })
    ctx.at[id].set({ from, to })
  },

  async cancel({ id }: any, ctx: any) {
    if ((await ctx.at[id].get()) === undefined) return
    ctx.at[id].remove()
    if ((await ctx.at.cal.get()) !== undefined) ctx.at.cal[id].remove()
  },
}

export const order = {
  async place({ id, lines }: any, ctx: any) {
    for (const line of lines) {
      if (!(line.qty > 0)) throw new Error('bad line ' + line.item)
    }

    // An id already stored (a repeated call) is not stored or counted again: give its sum.
    const old = await ctx.at['o:' + id].get()
    if (old !== undefined) {
      let stored = 0
      for (let i = 0; i < old.lines; i++) stored += await ctx.at[`l:${id}:${i}`].cents.get()
      return stored
    }

    const total = (await ctx.at.total.get()) ?? { cents: 0, count: 0 }
    let sum = 0
    lines.forEach((line: any, i: number) => {
      const cents = line.qty * line.cents
      ctx.at[`l:${id}:${i}`].set({ item: line.item, cents })
      sum += cents
    })
    ctx.at['o:' + id].set({ lines: lines.length })
    ctx.at.total.set({ cents: total.cents + sum, count: total.count + 1 })
    return sum
  },
}

export const slow = {
  // on the root: the outside call first, then one method on the row that acts alone
  async buy({ item, n }: any, ctx: any) {
    const price = await lookup(item)
    return ctx.data[item].sell({ n, price })
  },

  // on the item's row; called by buy()
  async sell({ n, price }: any, ctx: any) {
    const row = await ctx.at.get()
    if (row === undefined || row.stock < n) throw new Error('sold out')
    ctx.at.stock.set(row.stock - n)
    ctx.at.earned.set(row.earned + n * price)
    return row.stock - n
  },
}

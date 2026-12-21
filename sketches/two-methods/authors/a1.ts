import { lookup } from './lookup.ts'

export const stock = {
  async take(n: number, ctx: any) {
    const left = await ctx.at.stock.get()             // undefined for no row
    if (!(left >= n)) throw new Error('sold out')
    ctx.at.stock.set(left - n)                        // the field only: `seen` is not ours
    return left - n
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
    if (row && row.owner != null) throw new Error('taken')
    const claims = (row?.claims ?? 0) + 1
    if (row) {
      ctx.at.owner.set(who)                           // fields only, so `seen` never goes back
      ctx.at.claims.set(claims)
    } else {
      ctx.at.set({ owner: who, claims, seen: 0 })
    }
    return claims
  },

  async release(who: string, ctx: any) {
    const owner = await ctx.at.owner.get()
    if (owner == null || owner !== who) throw new Error('not yours')
    ctx.at.owner.set(null)
  },
}

export const rooms = {
  async book({ id, from, to }: any, ctx: any) {       // called on the room
    const rows = (await ctx.at.get()) ?? {}
    for (const [key, b] of Object.entries<any>(rows)) {
      if (!key.startsWith('b')) continue              // `note` and other rows
      if (from < b.to && b.from < to) throw new Error('taken')
    }
    ctx.at[id].set({ from, to })
  },

  async cancel({ id }: any, ctx: any) {
    if (id.startsWith('b')) ctx.at[id].remove()       // never a row that is not a booking
  },
}

export const order = {
  async place({ id, lines }: any, ctx: any) {         // called on the day
    // An id that is already stored (a repeated call) is not counted again.
    const stored = await ctx.at[`o:${id}`].get()
    if (stored) {
      let sum = 0
      for (let i = 0; i < stored.lines; i++) {
        sum += (await ctx.at[`l:${id}:${i}`].get()).cents
      }
      return sum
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
  async buy({ item, n }: any, ctx: any) {             // called on the root: may wait
    const price = await lookup(item)
    return ctx.data[item].sell({ n, price })          // 'sold out' reaches the caller as it is
  },

  async sell({ n, price }: any, ctx: any) {           // called on the item: acts alone
    const row = await ctx.at.get()
    if (!(row?.stock >= n)) throw new Error('sold out')
    const left = row.stock - n
    ctx.at.stock.set(left)
    ctx.at.earned.set((row.earned ?? 0) + n * price)
    return left
  },
}

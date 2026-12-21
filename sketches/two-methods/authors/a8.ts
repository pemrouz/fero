import { lookup } from './lookup.ts'

export const stock = {
  async take(n: number, ctx: any) {
    const row = await ctx.at.get()
    if (!row || row.stock < n) throw new Error('sold out')
    ctx.at.stock.set(row.stock - n) // only this field: the rest of the row is not ours
    return row.stock - n
  },
  async add(n: number, ctx: any) {
    const row = await ctx.at.get()
    if (!row) ctx.at.set({ stock: n, seen: 0 })
    else ctx.at.stock.set(row.stock + n)
  },
}

export const claim = {
  async claim(who: string, ctx: any) {
    const row = await ctx.at.get()
    if (row && row.owner != null) throw new Error('taken')
    const claims = (row?.claims ?? 0) + 1
    if (!row) ctx.at.set({ owner: who, claims, seen: 0 })
    else {
      // field writes, so that `seen` is never written back
      ctx.at.owner.set(who)
      ctx.at.claims.set(claims)
    }
    return claims
  },
  async release(who: string, ctx: any) {
    const row = await ctx.at.get()
    if (!row || row.owner !== who) throw new Error('not yours')
    ctx.at.owner.set(null)
  },
}

// Besides the booking rows, each room has a row `slots`: { [id]: { from, to } }.
// book and cancel read only that row, so writes to `note` do not make them run again.
export const rooms = {
  async book({ id, from, to }: any, ctx: any) {
    const slots = (await ctx.at.slots.get()) ?? {}
    const clash = Object.values(slots).some((s: any) => from < s.to && s.from < to)
    if (clash) throw new Error('taken')
    ctx.at[id].set({ from, to })
    ctx.at.slots.set({ ...slots, [id]: { from, to } })
  },
  async cancel({ id }: any, ctx: any) {
    const slots = await ctx.at.slots.get()
    if (!slots || !(id in slots)) return
    ctx.at[id].remove()
    ctx.at.slots[id].remove()
  },
}

export const order = {
  async place({ id, lines }: any, ctx: any) {
    for (const line of lines) {
      if (!(line.qty > 0)) throw new Error('bad line ' + line.item)
    }
    // An id that is already stored (a call sent again) is not counted twice.
    const old = await ctx.at['o:' + id].get()
    if (old) {
      let stored = 0
      for (let i = 0; i < old.lines; i++) stored += (await ctx.at[`l:${id}:${i}`].get()).cents
      return stored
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
  // Root: does the outside work, then lets the item's row decide.
  async buy({ item, n }: any, ctx: any) {
    const price = await lookup(item)
    return ctx.data[item].sell({ n, price })
  },
  // Row: stock and earned land together or not at all.
  async sell({ n, price }: any, ctx: any) {
    const row = await ctx.at.get()
    if (!row || row.stock < n) throw new Error('sold out')
    ctx.at.stock.set(row.stock - n)
    ctx.at.earned.set((row.earned ?? 0) + n * price)
    return row.stock - n
  },
}

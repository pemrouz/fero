import { op } from './op.ts'
import { lookup } from './lookup.ts'

// Runs fn again for as long as it loses a race. fn must read afresh each time.
async function retry(fn: () => Promise<any>): Promise<any> {
  for (;;) {
    try {
      return await fn()
    } catch (e: any) {
      if (e.code !== 'conflict') throw e
    }
  }
}

// For writes whose only possible conflict is the stock's lower bound.
async function orSoldOut(write: () => Promise<any>): Promise<any> {
  try {
    return await write()
  } catch (e: any) {
    throw e.code === 'conflict' ? new Error('sold out') : e
  }
}

export const stock = {
  async take(n: number, ctx: any) {
    const a = await orSoldOut(() => ctx.at.stock.set(op.incr(-n, { min: 0 })))
    return a.value
  },

  async add(n: number, ctx: any) {
    await ctx.at.stock.set(op.incr(n))
  },
}

export const claim = {
  async claim(who: string, ctx: any) {
    let claims = 0
    // The whole row, so that owner and claims change together. A write to
    // `seen` in between makes set(fn) read again, so `seen` never goes back.
    await retry(() => ctx.at.set((row: any) => {
      if (row?.owner != null) throw new Error('taken')
      claims = (row?.claims ?? 0) + 1
      return { seen: 0, ...row, owner: who, claims }
    }))
    return claims
  },

  async release(who: string, ctx: any) {
    await retry(() => ctx.at.owner.set((owner: any) => {
      if (owner !== who) throw new Error('not yours')
      return null
    }))
  },
}

export const rooms = {
  async book({ room, id, from, to }: any, ctx: any) {
    await retry(async () => {
      // `guard` changes with every booking. Read it before the bookings.
      const guard = await ctx.at.guard.get({ version: true })
      const rows = (await ctx.at.get()) ?? {}
      for (const [key, b] of Object.entries<any>(rows)) {
        if (key.startsWith('b') && from < b.to && b.from < to) throw new Error('taken')
      }
      const unchanged = guard?.value === undefined ? { absent: true } : { version: guard.version }
      await ctx.batch([
        { key: [room, 'guard'], value: op.incr(1), if: unchanged },
        { key: [room, id], value: { from, to } },
      ])
    })
  },

  // Removing a booking cannot make an overlap, so it leaves `guard` alone.
  async cancel({ id }: any, ctx: any) {
    await ctx.at[id].remove()
  },
}

export const order = {
  async place({ day, id, lines }: any, ctx: any) {
    for (const line of lines) {
      if (!(line.qty > 0)) throw new Error('bad line ' + line.item)
    }
    const rows = lines.map((line: any) => ({ item: line.item, cents: line.qty * line.cents }))
    const sum = rows.reduce((s: number, row: any) => s + row.cents, 0)

    // A field of a missing row cannot be set. An empty total is true of an empty day.
    if ((await ctx.at.total.get()) === undefined) {
      try {
        await ctx.at.total.set({ cents: 0, count: 0 }, { if: { absent: true } })
      } catch (e: any) {
        if (e.code !== 'conflict') throw e
      }
    }

    try {
      await ctx.batch([
        { key: [day, 'o:' + id], value: { lines: rows.length }, if: { absent: true } },
        ...rows.map((row: any, i: number) => ({ key: [day, `l:${id}:${i}`], value: row })),
        { key: [day, 'total', 'cents'], value: op.incr(sum) },
        { key: [day, 'total', 'count'], value: op.incr(1) },
      ])
      return sum
    } catch (e: any) {
      if (e.code !== 'conflict') throw e
      // The order is already stored (a call made again): count it once only,
      // and answer with the sum of what is stored.
      const stored = await ctx.at['o:' + id].get()
      if (stored === undefined) throw e
      let total = 0
      for (let i = 0; i < stored.lines; i++) total += (await ctx.at[`l:${id}:${i}`].get()).cents
      return total
    }
  },
}

export const slow = {
  async buy({ item, n }: any, ctx: any) {
    const price = await lookup(item)
    // Ops in one batch: worked out on the newest values, stored together.
    const answers = await orSoldOut(() => ctx.batch([
      { key: [item, 'stock'], value: op.incr(-n, { min: 0 }) },
      { key: [item, 'earned'], value: op.incr(n * price) },
    ]))
    return answers[0].value
  },
}

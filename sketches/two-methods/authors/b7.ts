import { op } from './op.ts'
import { lookup } from './lookup.ts'

export const stock = {
  async take(n: number, ctx: any) {
    // A field of a row that is not there cannot be set, and it has nothing to sell.
    if ((await ctx.at.get()) === undefined) throw new Error('sold out')
    try {
      const a = await ctx.at.stock.set(op.incr(-n, { min: 0 }))
      return a.value
    } catch (e: any) {
      throw e.code === 'conflict' ? new Error('sold out') : e
    }
  },

  async add(n: number, ctx: any) {
    if ((await ctx.at.get()) === undefined) {
      try {
        await ctx.at.set({ stock: n, seen: 0 }, { if: { absent: true } })
        return
      } catch (e: any) {
        if (e.code !== 'conflict') throw e // else: made meanwhile, so add to it
      }
    }
    await ctx.at.stock.set(op.incr(n))
  },
}

export const claim = {
  async claim(who: string, ctx: any) {
    // One write of the whole row, so owner and claims change together and
    // a newer `seen` is never overwritten.
    for (;;) {
      let number = 0
      try {
        await ctx.at.set((row: any) => {
          if (row && row.owner !== null) throw new Error('taken')
          number = (row?.claims ?? 0) + 1
          return { ...row, seen: row?.seen ?? 0, owner: who, claims: number }
        })
        return number
      } catch (e: any) {
        if (e.code !== 'conflict') throw e // worn out by other writes: again
      }
    }
  },

  async release(who: string, ctx: any) {
    const row = await ctx.at.get()
    if (row?.owner !== who) throw new Error('not yours')
    try {
      await ctx.at.owner.set(null, { if: { equals: who } })
    } catch (e: any) {
      throw e.code === 'conflict' ? new Error('not yours') : e
    }
  },
}

export const rooms = {
  async book({ room, id, from, to }: any, ctx: any) {
    for (;;) {
      // `guard` is changed by every booking. Read it before looking at the rows:
      // if another booking lands after this, the batch below is refused.
      const guard = await ctx.at.guard.get({ version: true })
      const rows = (await ctx.at.get()) ?? {}
      const taken = Object.entries(rows).some(
        ([key, b]: [string, any]) => key.startsWith('b') && from < b.to && b.from < to,
      )
      if (taken) throw new Error('taken')
      const fresh = guard?.value === undefined
      try {
        await ctx.batch([
          { key: [room, id], value: { from, to } },
          {
            key: [room, 'guard'],
            value: { n: fresh ? 1 : guard.value.n + 1 },
            if: fresh ? { absent: true } : { version: guard.version },
          },
        ])
        return
      } catch (e: any) {
        if (e.code !== 'conflict') throw e
      }
    }
  },

  // Removing a booking cannot make an overlap, so it leaves the guard alone.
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

    // A new day has no total. A zero total agrees with no rows, so it may land alone.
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
      // This id is stored already (a repeated call): answer its sum, count nothing.
      const stored = await ctx.at['o:' + id].get()
      if (stored === undefined) throw e
      let before = 0
      for (let i = 0; i < stored.lines; i++) before += (await ctx.at[`l:${id}:${i}`].get()).cents
      return before
    }
  },
}

export const slow = {
  async buy({ item, n }: any, ctx: any) {
    const price = await lookup(item)
    if ((await ctx.data[item].get()) === undefined) throw new Error('sold out')
    try {
      // Both fields in one batch, each worked out on the newest value.
      const [left] = await ctx.batch([
        { key: [item, 'stock'], value: op.incr(-n, { min: 0 }) },
        { key: [item, 'earned'], value: op.incr(n * price) },
      ])
      return left.value
    } catch (e: any) {
      throw e.code === 'conflict' ? new Error('sold out') : e
    }
  },
}

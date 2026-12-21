import { op } from './op.ts'
import { lookup } from './lookup.ts'

export const stock = {
  async take(n: number, ctx: any) {
    if (!(await ctx.at.get())) throw new Error('sold out')
    try {
      // an op, so the feed and other takers cannot be overwritten
      const a = await ctx.at.stock.set(op.incr(-n, { min: 0 }))
      return a.value
    } catch (e: any) {
      throw e.code === 'conflict' ? new Error('sold out') : e
    }
  },

  async add(n: number, ctx: any) {
    await ctx.at.stock.set(op.incr(n))
  },
}

export const claim = {
  async claim(who: string, ctx: any) {
    // owner and claims must change in one write. The whole row is written only if its version
    // is unchanged, so a newer `seen` is never overwritten. set(fn) gives up after 8 tries.
    for (;;) {
      const got = await ctx.at.get({ version: true })
      const row = got?.value
      if (row && row.owner != null) throw new Error('taken')
      const claims = (row?.claims ?? 0) + 1
      try {
        await ctx.at.set(
          { seen: 0, ...row, owner: who, claims },
          { if: row ? { version: got.version } : { absent: true } },
        )
        return claims
      } catch (e: any) {
        if (e.code !== 'conflict') throw e
      }
    }
  },

  async release(who: string, ctx: any) {
    const row = await ctx.at.get()
    if (!row || row.owner !== who) throw new Error('not yours')
    try {
      await ctx.at.owner.set(null, { if: { equals: who } })
    } catch (e: any) {
      throw e.code === 'conflict' ? new Error('not yours') : e
    }
  },
}

export const rooms = {
  async book({ room, id, from, to }: any, ctx: any) {
    // every booking also changes the row `guard`, if it is as it was before we looked
    for (;;) {
      const guard = await ctx.at.guard.get({ version: true })
      const rows = (await ctx.at.get()) ?? {}
      for (const [key, b] of Object.entries<any>(rows)) {
        if (key.startsWith('b') && from < b.to && b.from < to) throw new Error('taken')
      }
      try {
        await ctx.batch([
          {
            key: [room, 'guard'],
            value: { n: (guard?.value?.n ?? 0) + 1 },
            if: guard?.value === undefined ? { absent: true } : { version: guard.version },
          },
          { key: [room, id], value: { from, to } },
        ])
        return
      } catch (e: any) {
        if (e.code !== 'conflict') throw e
      }
    }
  },

  async cancel({ id }: any, ctx: any) {
    // removing a booking cannot make an overlap, so the guard is not needed
    await ctx.at[id].remove()
  },
}

export const order = {
  async place({ day, id, lines }: any, ctx: any) {
    for (const line of lines) {
      if (!(line.qty > 0)) throw new Error('bad line ' + line.item)
    }
    const rows = lines.map((l: any) => ({ item: l.item, cents: l.qty * l.cents }))
    const sum = rows.reduce((s: number, r: any) => s + r.cents, 0)

    // make sure a new day has a total row; an empty total agrees with no orders
    try {
      await ctx.at.total.set({ cents: 0, count: 0 }, { if: { absent: true } })
    } catch (e: any) {
      if (e.code !== 'conflict') throw e
    }

    try {
      await ctx.batch([
        // an id already placed refuses the batch, so it is never counted twice
        { key: [day, `o:${id}`], value: { lines: rows.length }, if: { absent: true } },
        ...rows.map((value: any, i: number) => ({ key: [day, `l:${id}:${i}`], value })),
        { key: [day, 'total', 'cents'], value: op.incr(sum) },
        { key: [day, 'total', 'count'], value: op.incr(1) },
      ])
      return sum
    } catch (e: any) {
      if (e.code !== 'conflict') throw e
      // a repeated call: answer with the sum of the order that is stored
      const all = (await ctx.at.get()) ?? {}
      const stored = all[`o:${id}`]
      if (!stored) throw e
      let total = 0
      for (let i = 0; i < stored.lines; i++) total += all[`l:${id}:${i}`].cents
      return total
    }
  },
}

export const slow = {
  async buy({ item, n }: any, ctx: any) {
    const price = await lookup(item)
    if (!(await ctx.data[item].get())) throw new Error('sold out')
    try {
      // one batch of ops: both fields change together, worked out on the newest values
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

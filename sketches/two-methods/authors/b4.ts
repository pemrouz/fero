import { op } from './op.ts'
import { lookup } from './lookup.ts'

export const stock = {
  async take(n: number, ctx: any) {
    try {
      const a = await ctx.at.stock.set(op.incr(-n, { min: 0 }))
      return a.value
    } catch (e: any) {
      // an item that is not there has nothing to sell
      if (e.code === 'conflict' || (await ctx.at.get()) === undefined) throw new Error('sold out')
      throw e
    }
  },

  async add(n: number, ctx: any) {
    await ctx.at.stock.set(op.incr(n))
  },
}

export const claim = {
  async claim(who: string, ctx: any) {
    // owner and claims change in one write of the whole row. The version keeps a
    // newer `seen` from being overwritten; on any change, read and decide again.
    for (;;) {
      const got = await ctx.at.get({ version: true })
      const row = got?.value
      if (row !== undefined && row.owner !== null) throw new Error('taken')
      const claims = (row?.claims ?? 0) + 1
      const next = row === undefined ? { owner: who, claims, seen: 0 } : { ...row, owner: who, claims }
      try {
        await ctx.at.set(next, { if: row === undefined ? { absent: true } : { version: got.version } })
        return claims
      } catch (e: any) {
        if (e.code !== 'conflict') throw e
      }
    }
  },

  async release(who: string, ctx: any) {
    try {
      await ctx.at.owner.set(null, { if: { equals: who } })
    } catch (e: any) {
      if (e.code === 'conflict' || (await ctx.at.get()) === undefined) throw new Error('not yours')
      throw e
    }
  },
}

export const rooms = {
  async book({ room, id, from, to }: any, ctx: any) {
    // every booking also changes `guard`, if it is as it was before we looked
    for (;;) {
      const guard = await ctx.at.guard.get({ version: true })
      const rows = (await ctx.at.get()) ?? {}
      for (const [key, b] of Object.entries<any>(rows)) {
        if (key.startsWith('b') && from < b.to && b.from < to) throw new Error('taken')
      }
      const seenGuard = guard?.value
      try {
        await ctx.batch([
          {
            key: [room, 'guard'],
            value: { n: (seenGuard?.n ?? 0) + 1 },
            if: seenGuard === undefined ? { absent: true } : { version: guard.version },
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
    // removing a booking cannot make an overlap, so the guard stays as it is
    await ctx.at[id].remove()
  },
}

export const order = {
  async place({ day, id, lines }: any, ctx: any) {
    for (const line of lines) {
      if (!(line.qty > 0)) throw new Error('bad line ' + line.item)
    }
    const stored = lines.map((line: any) => ({ item: line.item, cents: line.qty * line.cents }))
    const sum = stored.reduce((s: number, line: any) => s + line.cents, 0)

    // a new day has no total; an empty one agrees with the rows
    if ((await ctx.at.total.get()) === undefined) {
      try {
        await ctx.at.total.set({ cents: 0, count: 0 }, { if: { absent: true } })
      } catch (e: any) {
        if (e.code !== 'conflict') throw e
      }
    }

    try {
      await ctx.batch([
        { key: [day, 'o:' + id], value: { lines: stored.length }, if: { absent: true } },
        ...stored.map((line: any, i: number) => ({ key: [day, 'l:' + id + ':' + i], value: line })),
        { key: [day, 'total', 'cents'], value: op.incr(sum) },
        { key: [day, 'total', 'count'], value: op.incr(1) },
      ])
      return sum
    } catch (e: any) {
      if (e.code !== 'conflict') throw e
      // this id is stored already (a repeated call): count it once, answer its sum
      const head = await ctx.at['o:' + id].get()
      if (head === undefined) throw e
      let before = 0
      for (let i = 0; i < head.lines; i++) before += (await ctx.at['l:' + id + ':' + i].get()).cents
      return before
    }
  },
}

export const slow = {
  async buy({ item, n }: any, ctx: any) {
    const price = await lookup(item)
    try {
      // ops work on the newest values, whatever changed during the lookup
      const [left] = await ctx.batch([
        { key: [item, 'stock'], value: op.incr(-n, { min: 0 }) },
        { key: [item, 'earned'], value: op.incr(n * price) },
      ])
      return left.value
    } catch (e: any) {
      if (e.code === 'conflict' || (await ctx.data[item].get()) === undefined) throw new Error('sold out')
      throw e
    }
  },
}

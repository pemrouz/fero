import { op } from './op.ts'
import { lookup } from './lookup.ts'

export const stock = {
  async take(n: number, ctx: any) {
    try {
      // one op on the newest value, so the feed's writes and other takes are all kept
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
    for (;;) {
      let claims = 0
      try {
        // the whole row is written only if nothing changed, so `seen` cannot go back
        await ctx.at.set((row: any) => {
          if (row?.owner != null) throw new Error('taken')
          claims = (row?.claims ?? 0) + 1
          return { seen: 0, ...row, owner: who, claims }
        })
        return claims
      } catch (e: any) {
        // set(fn) gave up because the row kept changing: start again
        if (e.code !== 'conflict') throw e
      }
    }
  },

  async release(who: string, ctx: any) {
    const row = await ctx.at.get()
    if (row?.owner !== who) throw new Error('not yours')
    try {
      // only the owner field is tested and written; `seen` is left alone
      await ctx.at.owner.set(null, { if: { equals: who } })
    } catch (e: any) {
      throw e.code === 'conflict' ? new Error('not yours') : e
    }
  },
}

export const rooms = {
  async book({ room, id, from, to }: any, ctx: any) {
    for (;;) {
      // `guard` changes with every booking. Its version is read before the bookings,
      // so the batch fails if any booking was added since we looked.
      const guard = await ctx.at.guard.get({ version: true })
      const rows = (await ctx.at.get()) ?? {}
      for (const [key, b] of Object.entries<any>(rows)) {
        if (key.startsWith('b') && from < b.to && b.from < to) throw new Error('taken')
      }
      const unchanged = guard?.value === undefined ? { absent: true } : { version: guard.version }
      try {
        await ctx.batch([
          { key: [room, 'guard'], value: op.incr(1), if: unchanged },
          { key: [room, id], value: { from, to } },
        ])
        return
      } catch (e: any) {
        if (e.code !== 'conflict') throw e
      }
    }
  },

  async cancel({ id }: any, ctx: any) {
    // removing a booking cannot create an overlap, so no guard is needed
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

    for (;;) {
      // already stored (a repeated call): count it once and answer with the stored sum
      const stored = await ctx.at[`o:${id}`].get()
      if (stored) {
        let was = 0
        for (let i = 0; i < stored.lines; i++) was += (await ctx.at[`l:${id}:${i}`].get()).cents
        return was
      }

      // a new day has no `total` row, and a field of a missing row cannot be set
      const total = await ctx.at.total.get()
      const share = total === undefined
        ? [{ key: [day, 'total'], value: { cents: sum, count: 1 }, if: { absent: true } }]
        : [
            { key: [day, 'total', 'cents'], value: op.incr(sum) },
            { key: [day, 'total', 'count'], value: op.incr(1) },
          ]
      try {
        await ctx.batch([
          { key: [day, `o:${id}`], value: { lines: rows.length }, if: { absent: true } },
          ...rows.map((row: any, i: number) => ({ key: [day, `l:${id}:${i}`], value: row })),
          ...share,
        ])
        return sum
      } catch (e: any) {
        // the order or the day's first total appeared meanwhile: look again
        if (e.code !== 'conflict') throw e
      }
    }
  },
}

export const slow = {
  async buy({ item, n }: any, ctx: any) {
    // nothing is read before this wait, so nothing can go stale during it
    const price = await lookup(item)
    try {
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

import { op } from './op.ts'
import { lookup } from './lookup.ts'

export const stock = {
  async take(n: any, ctx: any) {
    // A field of a missing row cannot be set, so say what that means here.
    if ((await ctx.at.get()) === undefined) throw new Error('sold out')
    try {
      // The op works on the newest value, so the feed's writes are never lost.
      const left = await ctx.at.stock.set(op.incr(-n, { min: 0 }))
      return left.value
    } catch (e: any) {
      throw e.code === 'conflict' ? new Error('sold out') : e
    }
  },

  async add(n: any, ctx: any) {
    if ((await ctx.at.get()) === undefined) {
      try {
        await ctx.at.set({ stock: n, seen: 0 }, { if: { absent: true } })
        return
      } catch (e: any) {
        if (e.code !== 'conflict') throw e
        // Someone else made the row first: add to it.
      }
    }
    await ctx.at.stock.set(op.incr(n))
  },
}

export const claim = {
  async claim(who: any, ctx: any) {
    for (;;) {
      let number = 0
      try {
        // Owner and count change in one write of the row. If `seen` moves
        // meanwhile, fn runs again on the newer row, so it never goes back.
        await ctx.at.set((row: any) => {
          if (row?.owner != null) throw new Error('taken')
          number = (row?.claims ?? 0) + 1
          return { seen: 0, ...row, owner: who, claims: number }
        })
        return number
      } catch (e: any) {
        if (e.code !== 'conflict') throw e
        // set(fn) gave up after its tries: start over.
      }
    }
  },

  async release(who: any, ctx: any) {
    if ((await ctx.at.get()) === undefined) throw new Error('not yours')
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
      // `rev` is changed by every booking. Read it BEFORE looking at the
      // bookings, so that any booking made since then fails the batch.
      const rev = await ctx.at.rev.get({ version: true })
      const rows = (await ctx.at.get()) ?? {}
      for (const [key, other] of Object.entries<any>(rows)) {
        if (key.startsWith('b') && from < other.to && other.from < to) {
          throw new Error('taken')
        }
      }
      const unmade = rev?.value === undefined
      try {
        await ctx.batch([
          {
            key: [room, 'rev'],
            value: { n: unmade ? 1 : rev.value.n + 1 },
            if: unmade ? { absent: true } : { version: rev.version },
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
    // Removing a booking cannot make an overlap, so `rev` is left alone.
    await ctx.at[id].remove()
  },
}

export const order = {
  async place({ day, id, lines }: any, ctx: any) {
    for (const line of lines) {
      if (!(line.qty > 0)) throw new Error('bad line ' + line.item)
    }
    const rows = lines.map((line: any) => ({ item: line.item, cents: line.qty * line.cents }))
    const sum = rows.reduce((total: number, row: any) => total + row.cents, 0)

    // A new day has no total row, and its fields cannot be changed until it
    // does. A total of nothing agrees with a day of no orders.
    if ((await ctx.at.total.get()) === undefined) {
      try {
        await ctx.at.total.set({ cents: 0, count: 0 }, { if: { absent: true } })
      } catch (e: any) {
        if (e.code !== 'conflict') throw e
      }
    }

    try {
      await ctx.batch([
        // Fails the whole batch if this id is stored, so it is counted once.
        { key: [day, `o:${id}`], value: { lines: rows.length }, if: { absent: true } },
        ...rows.map((row: any, i: number) => ({ key: [day, `l:${id}:${i}`], value: row })),
        { key: [day, 'total', 'cents'], value: op.incr(sum) },
        { key: [day, 'total', 'count'], value: op.incr(1) },
      ])
      return sum
    } catch (e: any) {
      if (e.code !== 'conflict') throw e
      // A repeat of an order already stored: answer with the stored sum.
      const stored = await ctx.at[`o:${id}`].get()
      if (stored === undefined) throw e
      let before = 0
      for (let i = 0; i < stored.lines; i++) {
        before += (await ctx.at[`l:${id}:${i}`].get()).cents
      }
      return before
    }
  },
}

export const slow = {
  async buy({ item, n }: any, ctx: any) {
    if ((await ctx.data[item].get()) === undefined) throw new Error('sold out')
    const price = await lookup(item)
    try {
      // Nothing read before the lookup is relied on: the leader checks the
      // newest stock, and both fields change together or not at all.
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

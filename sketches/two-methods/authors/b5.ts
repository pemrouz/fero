import { op } from './op.ts'
import { lookup } from './lookup.ts'

const conflict = (e: any) => e?.code === 'conflict'

export const stock = {
  async take(n: any, ctx: any) {
    try {
      // One op on the one field: the leader checks the bound on the newest value.
      const a = await ctx.at.stock.set(op.incr(-n, { min: 0 }))
      return a.value
    } catch (e) {
      // An item with no row has nothing left.
      if (conflict(e) || (await ctx.at.get()) === undefined) throw new Error('sold out')
      throw e
    }
  },

  async add(n: any, ctx: any) {
    for (;;) {
      if ((await ctx.at.get()) !== undefined) {
        await ctx.at.stock.set(op.incr(n))
        return
      }
      try {
        await ctx.at.set({ stock: n, seen: 0 }, { if: { absent: true } })
        return
      } catch (e) {
        if (!conflict(e)) throw e
      }
    }
  },
}

export const claim = {
  async claim(who: any, ctx: any) {
    // owner and claims must land together, so the whole row is one write,
    // conditional on its version so that a newer `seen` is never overwritten.
    for (;;) {
      const got = await ctx.at.get({ version: true })
      const row = got?.value
      if (row && row.owner != null) throw new Error('taken')
      const claims = (row?.claims ?? 0) + 1
      try {
        await ctx.at.set(
          { seen: 0, ...row, owner: who, claims },
          { if: row === undefined ? { absent: true } : { version: got.version } },
        )
        return claims
      } catch (e) {
        if (!conflict(e)) throw e
      }
    }
  },

  async release(who: any, ctx: any) {
    const row = await ctx.at.get()
    if (row === undefined || row.owner !== who) throw new Error('not yours')
    try {
      await ctx.at.owner.set(null, { if: { equals: who } })
    } catch (e) {
      throw conflict(e) ? new Error('not yours') : e
    }
  },
}

export const rooms = {
  async book({ room, id, from, to }: any, ctx: any) {
    for (;;) {
      // Every booking also changes the `guard` row. Its version is read before
      // the bookings, so the batch fails if another booking landed since.
      const guard = await ctx.at.guard.get({ version: true })
      const all = (await ctx.at.get()) ?? {}
      for (const [key, b] of Object.entries<any>(all)) {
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
      } catch (e) {
        if (!conflict(e)) throw e
      }
    }
  },

  // Removing a booking cannot create an overlap, so it needs no guard.
  async cancel({ id }: any, ctx: any) {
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

    for (;;) {
      // An id already stored (a repeated call) is not counted again:
      // the answer is the stored order's sum.
      const stored = await ctx.at[`o:${id}`].get()
      if (stored !== undefined) {
        let old = 0
        for (let i = 0; i < stored.lines; i++) {
          old += (await ctx.at[`l:${id}:${i}`].get()).cents
        }
        return old
      }

      // A field of a missing row cannot be set: start the day's total at zero.
      if ((await ctx.at.total.get()) === undefined) {
        try {
          await ctx.at.total.set({ cents: 0, count: 0 }, { if: { absent: true } })
        } catch (e) {
          if (!conflict(e)) throw e
        }
      }

      try {
        await ctx.batch([
          { key: [day, `o:${id}`], value: { lines: rows.length }, if: { absent: true } },
          ...rows.map((value: any, i: number) => ({ key: [day, `l:${id}:${i}`], value })),
          { key: [day, 'total', 'cents'], value: op.incr(sum) },
          { key: [day, 'total', 'count'], value: op.incr(1) },
        ])
        return sum
      } catch (e) {
        // The same id was stored meanwhile: go round and answer from it.
        if (!conflict(e)) throw e
      }
    }
  },
}

export const slow = {
  async buy({ item, n }: any, ctx: any) {
    const price = await lookup(item)
    try {
      // Ops work on the newest values, whatever happened during the lookup,
      // and the batch changes both fields or neither.
      const answers = await ctx.batch([
        { key: [item, 'stock'], value: op.incr(-n, { min: 0 }) },
        { key: [item, 'earned'], value: op.incr(n * price) },
      ])
      return answers[0].value
    } catch (e) {
      if (conflict(e) || (await ctx.data[item].get()) === undefined) throw new Error('sold out')
      throw e
    }
  },
}

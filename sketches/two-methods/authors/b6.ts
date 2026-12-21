import { op } from './op.ts'
import { lookup } from './lookup.ts'

// Runs `attempt` again for as long as the database refuses it with a conflict (another write got
// in first). A refused write changes nothing, and `attempt` reads afresh each time. Our own
// refusals have no code, so they pass straight through.
async function retry(attempt: () => Promise<any>): Promise<any> {
  for (;;) {
    try {
      return await attempt()
    } catch (e: any) {
      if (e.code !== 'conflict') throw e
    }
  }
}

export const stock = {
  async take(n: number, ctx: any) {
    if ((await ctx.at.get()) === undefined) throw new Error('sold out')
    try {
      const left = await ctx.at.stock.set(op.incr(-n, { min: 0 }))
      return left.value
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
        if (e.code !== 'conflict') throw e
        // someone else made the row: add to it below
      }
    }
    await ctx.at.stock.set(op.incr(n))
  },
}

export const claim = {
  async claim(who: string, ctx: any) {
    let claims = 0
    // One write of the whole row, made only if nothing (owner or seen) changed since it was read.
    await retry(() =>
      ctx.at.set((row: any) => {
        if (row && row.owner != null) throw new Error('taken')
        claims = (row?.claims ?? 0) + 1
        return { seen: 0, ...row, owner: who, claims }
      }),
    )
    return claims
  },

  async release(who: string, ctx: any) {
    const row = await ctx.at.get()
    if (row === undefined || row.owner !== who) throw new Error('not yours')
    try {
      await ctx.at.owner.set(null, { if: { equals: who } })
    } catch (e: any) {
      throw e.code === 'conflict' ? new Error('not yours') : e
    }
  },
}

export const rooms = {
  async book({ room, id, from, to }: any, ctx: any) {
    await retry(async () => {
      // Every booking changes `lock`, so read its version before looking at the bookings.
      const lock = await ctx.at.lock.get({ version: true })
      const all = (await ctx.at.get()) ?? {}
      for (const [key, b] of Object.entries<any>(all)) {
        if (key.startsWith('b') && from < b.to && b.from < to) throw new Error('taken')
      }
      const unmade = lock?.value === undefined
      await ctx.batch([
        {
          key: [room, 'lock'],
          value: { n: unmade ? 1 : lock.value.n + 1 },
          if: unmade ? { absent: true } : { version: lock.version },
        },
        { key: [room, id], value: { from, to } },
      ])
    })
  },

  // Removing a booking cannot make an overlap, so it needs no lock.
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
    const sum = rows.reduce((a: number, row: any) => a + row.cents, 0)

    return retry(async () => {
      const total = await ctx.at.total.get({ version: true })

      // An id already placed (a call sent again) is not counted twice: answer with its stored sum.
      const placed = await ctx.at[`o:${id}`].get()
      if (placed !== undefined) {
        let stored = 0
        for (let i = 0; i < placed.lines; i++) {
          stored += (await ctx.at[`l:${id}:${i}`].get()).cents
        }
        return stored
      }

      const unmade = total?.value === undefined
      await ctx.batch([
        {
          key: [day, 'total'],
          value: unmade
            ? { cents: sum, count: 1 }
            : { cents: total.value.cents + sum, count: total.value.count + 1 },
          if: unmade ? { absent: true } : { version: total.version },
        },
        { key: [day, `o:${id}`], value: { lines: rows.length }, if: { absent: true } },
        ...rows.map((row: any, i: number) => ({ key: [day, `l:${id}:${i}`], value: row })),
      ])
      return sum
    })
  },
}

export const slow = {
  async buy({ item, n }: any, ctx: any) {
    // Ask for the price first, so that no read of the row is held across the slow call.
    const price = await lookup(item)
    let left = 0
    // stock and earned change in one write of the row.
    await retry(() =>
      ctx.data[item].set((row: any) => {
        if (row === undefined || row.stock < n) throw new Error('sold out')
        left = row.stock - n
        return { ...row, stock: left, earned: row.earned + n * price }
      }),
    )
    return left
  },
}

// The apps of the experiment (FRAME.md), each in form A (`step`) and, for form B, the best use of
// the planned tools (`careful`) and what a newcomer writes (`plain`).
import { randomUUID } from 'node:crypto'
import { op } from '../../server/index.ts'

type M = Record<string, (arg: any, ctx: any) => unknown>
interface App { readonly resource: string, readonly deep?: true, readonly step: M, readonly careful: M, readonly plain: M }

/** The price of an item, 20 ms away. */
const lookup = async (item: string): Promise<number> => { await new Promise((ok) => { setTimeout(ok, 20) }); return 100 + item.length }
const clash = (a: { from: number, to: number }, b: { from: number, to: number }): boolean => a.from < b.to && b.from < a.to

// stock ----------------------------------------------------------------------------------------
const put = { put: async (row: unknown, ctx: any) => { await ctx.at.set(row) }, audit: (_: unknown, ctx: any) => ctx.at.get() }
const stock: App = {
  resource: 'stock',
  step: {
    ...put,
    take: async (n, ctx) => {
      const left = (await ctx.at.stock.get()) - n
      if (left < 0) throw new Error('sold out')
      ctx.at.stock.set(left)
      return left
    },
    add: async (n, ctx) => { ctx.at.stock.set((await ctx.at.stock.get()) + n) },
  },
  careful: {
    ...put,
    take: async (n, ctx) => {
      try { return (await ctx.at.stock.set(op.incr(-n, { min: 0 }))).value } catch (e: any) {
        throw e.code === 'conflict' ? new Error('sold out') : e
      }
    },
    add: async (n, ctx) => { await ctx.at.stock.set(op.incr(n)) },
  },
  plain: {
    ...put,
    take: async (n, ctx) => {
      const left = (await ctx.at.stock.get()) - n
      if (left < 0) throw new Error('sold out')
      await ctx.at.stock.set(left)
      return left
    },
    add: async (n, ctx) => { await ctx.at.stock.set((await ctx.at.stock.get()) + n) },
  },
}

// claim ----------------------------------------------------------------------------------------
const claim: App = {
  resource: 'claim',
  step: {
    ...put,
    claim: async (who, ctx) => {
      const job = await ctx.at.get()
      if (job.owner !== null) throw new Error('taken')
      ctx.at.set({ ...job, owner: who, claims: job.claims + 1 })
      return job.claims + 1
    },
    release: async (who, ctx) => {
      if ((await ctx.at.owner.get()) !== who) throw new Error('not yours')
      ctx.at.owner.set(null)
    },
  },
  careful: {
    ...put,
    claim: async (who, ctx) => {
      let n = 0
      await ctx.at.set((job: any) => {
        if (job.owner !== null) throw new Error('taken')
        n = job.claims + 1
        return { ...job, owner: who, claims: n }
      })
      return n
    },
    release: async (who, ctx) => {
      await ctx.at.owner.set((now: string) => { if (now !== who) throw new Error('not yours'); return null })
    },
  },
  plain: {
    ...put,
    claim: async (who, ctx) => {
      const job = await ctx.at.get()
      if (job.owner !== null) throw new Error('taken')
      await ctx.at.owner.set(who)
      await ctx.at.claims.set(job.claims + 1)
      return job.claims + 1
    },
    release: async (who, ctx) => {
      if ((await ctx.at.owner.get()) !== who) throw new Error('not yours')
      await ctx.at.owner.set(null)
    },
  },
}

// rooms ----------------------------------------------------------------------------------------
const rows = { fill: async (list: any[], ctx: any) => { for (const [id, v] of list) ctx.at[id].set(v) }, audit: (_: unknown, ctx: any) => ctx.at.get() }
const booked = (all: Record<string, any>): any[] => Object.entries(all).filter(([k]) => k.startsWith('b')).map(([, v]) => v)
const rooms: App = {
  resource: 'rooms', deep: true,
  step: {
    ...rows,
    book: async ({ id, from, to }, ctx) => {
      if (booked(await ctx.at.get()).some((b) => clash(b, { from, to }))) throw new Error('taken')
      ctx.at[id].set({ from, to })
    },
    cancel: async (id, ctx) => { ctx.at[id].remove() },
  },
  careful: {
    ...rows,
    book: async ({ room, id, from, to }, ctx) => {
      for (let i = 0; i < 8; i++) {
        const g = await ctx.at.guard.get({ version: true })
        if (booked(await ctx.at.get()).some((b) => clash(b, { from, to }))) throw new Error('taken')
        try {
          await ctx.batch([
            { key: [room, 'guard'], value: { last: id }, if: g.value === undefined ? { absent: true } : { version: g.version } },
            { key: [room, id], value: { from, to } },
          ])
          return
        } catch (e: any) { if (e.code !== 'conflict') throw e }
      }
      throw new Error('busy')
    },
    cancel: async (id, ctx) => { await ctx.at[id].remove() },
  },
  plain: {
    ...rows,
    book: async ({ id, from, to }, ctx) => {
      if (booked(await ctx.at.get()).some((b) => clash(b, { from, to }))) throw new Error('taken')
      await ctx.at[id].set({ from, to })
    },
    cancel: async (id, ctx) => { await ctx.at[id].remove() },
  },
}

// order: a day's orders are one partition --------------------------------------------------------
interface Line { item: string, qty: number, cents: number }
const audit = async (_: unknown, ctx: any): Promise<unknown> => {
  const all = await ctx.at.get() as Record<string, any>
  let heads = 0, sum = 0, half = 0, loose = 0
  const lines = new Map<string, number>()
  for (const [k, v] of Object.entries(all)) if (k.startsWith('l:')) {
    const id = k.split(':')[1] as string
    lines.set(id, (lines.get(id) ?? 0) + 1)
    sum += v.cents
  }
  for (const [k, v] of Object.entries(all)) if (k.startsWith('o:')) {
    heads++
    if (lines.get(k.slice(2)) !== v.lines) half++
    lines.delete(k.slice(2))
  }
  loose = lines.size
  return { heads, sum, half, loose, total: all['total'] ?? { cents: 0, count: 0 } }
}
const cents = (l: Line): number => { if (l.qty <= 0) throw new Error(`bad line ${l.item}`); return l.qty * l.cents }
const order: App = {
  resource: 'order', deep: true,
  step: {
    audit,
    place: async ({ id, lines }: { id: string, lines: Line[] }, ctx) => {
      let sum = 0
      lines.forEach((l, i) => { sum += cents(l); ctx.at[`l:${id}:${i}`].set({ item: l.item, cents: cents(l) }) })
      ctx.at[`o:${id}`].set({ lines: lines.length })
      const t = await ctx.at.total.get() ?? { cents: 0, count: 0 }
      ctx.at.total.set({ cents: t.cents + sum, count: t.count + 1 })
      return sum
    },
  },
  careful: {
    audit,
    place: async ({ day, id, lines }: { day: string, id: string, lines: Line[] }, ctx) => {
      const sum = lines.reduce((n, l) => n + cents(l), 0)
      await ctx.batch([
        ...lines.map((l, i) => ({ key: [day, `l:${id}:${i}`], value: { item: l.item, cents: cents(l) } })),
        { key: [day, `o:${id}`], value: { lines: lines.length } },
        { key: [day, 'total', 'cents'], value: op.incr(sum) },
        { key: [day, 'total', 'count'], value: op.incr(1) },
      ])
      return sum
    },
  },
  plain: {
    audit,
    place: async ({ id, lines }: { id: string, lines: Line[] }, ctx) => {
      await ctx.at[`o:${id}`].set({ lines: lines.length })
      let sum = 0
      for (const [i, l] of lines.entries()) { sum += cents(l); await ctx.at[`l:${id}:${i}`].set({ item: l.item, cents: cents(l) }) }
      const t = await ctx.at.total.get() ?? { cents: 0, count: 0 }
      await ctx.at.total.set({ cents: t.cents + sum, count: t.count + 1 })
      return sum
    },
  },
}

// slow -----------------------------------------------------------------------------------------
const slow: App = {
  resource: 'slow',
  step: {
    ...put,
    // A root method: ordinary code, which may wait.
    buy: async ({ item, n }, ctx) => ctx.data[item].take({ n, price: await lookup(item) }),
    take: async ({ n, price }, ctx) => {
      const r = await ctx.at.get()
      if (r.stock < n) throw new Error('sold out')
      ctx.at.set({ stock: r.stock - n, earned: r.earned + n * price })
      return r.stock - n
    },
    // What an author who forgets the rule writes: refused.
    inside: async ({ item, n }, ctx) => { const price = await lookup(item); ctx.at.earned.set(n * price) },
  },
  careful: {
    ...put,
    buy: async ({ item, n }, ctx) => {
      const price = await lookup(item)
      try {
        return (await ctx.batch([
          { key: [item, 'stock'], value: op.incr(-n, { min: 0 }) },
          { key: [item, 'earned'], value: op.incr(n * price) },
        ]))[0].value
      } catch (e: any) { throw e.code === 'conflict' ? new Error('sold out') : e }
    },
  },
  plain: {
    ...put,
    buy: async ({ item, n }, ctx) => {
      const r = await ctx.data[item].get()
      if (r.stock < n) throw new Error('sold out')
      const price = await lookup(item)
      await ctx.data[item].set({ stock: r.stock - n, earned: r.earned + n * price })
      return r.stock - n
    },
  },
}

export const apps: Record<string, App> = { stock, claim, rooms, order, slow }
export const freshId = (): string => randomUUID().slice(0, 13)

// An author's file as the experiment's apps: `AUTHOR` names it. What the driver needs beside the
// author's methods (a row put, a partition read back) is added here.
const m = await import(process.env['AUTHOR'] as string)

const put = { put: async (row: unknown, ctx: any) => { await ctx.at.set(row) }, audit: (_: unknown, ctx: any) => ctx.at.get() }
const all = { audit: (_: unknown, ctx: any) => ctx.at.get(), fill: async (list: any[], ctx: any) => { for (const [id, v] of list) ctx.at[id].set(v) } }
// Rows with their versions; run as a plain method in both forms (outsider.ts).
const seen = async (ids: string[], ctx: any) => Object.fromEntries(await Promise.all(ids.map(async (id) => [id, await ctx.at[id].get({ version: true })])))
const day = async (_: unknown, ctx: any): Promise<unknown> => {
  const rows = await ctx.at.get() as Record<string, any>
  let heads = 0, sum = 0, half = 0
  const lines = new Map<string, number>()
  for (const [k, v] of Object.entries(rows)) if (k.startsWith('l:')) {
    const id = k.split(':')[1] as string
    lines.set(id, (lines.get(id) ?? 0) + 1)
    sum += v.cents
  }
  for (const [k, v] of Object.entries(rows)) if (k.startsWith('o:')) {
    heads++
    if (lines.get(k.slice(2)) !== v.lines) half++
    lines.delete(k.slice(2))
  }
  return { heads, sum, half, loose: lines.size, total: rows['total'] ?? { cents: 0, count: 0 } }
}
const both = (resource: string, methods: object, deep = false): object => ({ resource, ...(deep ? { deep } : {}), step: methods, careful: methods })
export const apps = {
  stock: both('stock', { ...m.stock, ...put }),
  claim: both('claim', { ...m.claim, ...put }),
  rooms: both('rooms', { ...m.rooms, ...all, seen, cancel: (id: string, ctx: any) => m.rooms.cancel({ room: String(ctx.at).split('.')[1], id }, ctx) }, true),
  order: both('order', { ...m.order, audit: day }, true),
  slow: both('slow', { ...m.slow, ...put }),
}

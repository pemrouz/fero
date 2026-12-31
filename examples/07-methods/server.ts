// The shop's server, with two methods: how a sale is made is decided here, not by each client.
import { fero, op } from '../../server/index.ts'

await fero('shop', {
  server: true,
  methods: {
    // Called on a row: `ctx.at` is that row. What it returns is the caller's answer.
    fill: { at: 'row', async run(n: number, ctx: any) { await ctx.at.set({ stock: n, sold: 0 }) } },
    sell: { at: 'row', async run(n: number, ctx: any) {
      if (!Number.isInteger(n) || n < 1) throw new Error('sell a whole number, 1 or more')
      const stock = await ctx.at.stock.set(op.incr(-n, { min: 0 }))
      await ctx.at.sold.set(op.incr(n))
      return { left: stock.value }
    } },
  },
})

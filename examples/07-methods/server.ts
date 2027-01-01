// The shop's server, with two methods: how a sale is made is decided here, not by each client.
import { fero } from '../../server/index.ts'

/** What a row of the shop holds. */
type Goods = { stock: number, sold: number }

const shop = await fero.of<Goods>()('shop', {
  server: true,
  methods: {
    // Called on a row: `ctx.at` is that row. What it returns is the caller's answer.
    fill: { at: 'row', async run(n: number, ctx) { await ctx.at.set({ stock: n, sold: 0 }) } },
    // It acts alone on the row: no other sale comes between what it reads and what it writes.
    sell: { at: 'row', async run(n: number, ctx) {
      if (!Number.isInteger(n) || n < 1) throw new Error('sell a whole number, 1 or more')
      const { stock, sold } = await ctx.at.get() ?? { stock: 0, sold: 0 }
      if (n > stock) throw new Error(`only ${stock} left`)
      await ctx.at.set({ stock: stock - n, sold: sold + n })
      return { left: stock - n }
    } },
  },
})

/** What a client needs to know: the rows, and the methods. */
export type Shop = typeof shop

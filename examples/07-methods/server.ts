// The shop's server, with one method: how a sale is made is decided here, not by each client.
import fs from 'node:fs'
import { fero, op } from '../../server/index.ts'

const dir = `${import.meta.dirname}/data`
fs.mkdirSync(dir, { recursive: true })

const server = await fero.server({ project: 'market', hosts: ['127.0.0.1:26071'], me: 0, dir })
process.on('SIGINT', () => { server.stop(); process.exit(0) })

await fero('shop', {
  server: true,
  methods: {
    // Called on a row: `ctx.at` is that row. What it returns is the caller's answer.
    async sell(n: number, ctx: any) {
      if (!Number.isInteger(n) || n < 1) throw new Error('sell a whole number, 1 or more')
      const stock = await ctx.at.stock.set(op.incr(-n, { min: 0 }))
      await ctx.at.sold.set(op.incr(n))
      return { left: stock.value }
    },
  },
})
console.log('shop is open')

// The shop's server. It keeps `totals` from `sales`: how many of each thing were sold.
import fs from 'node:fs'
import { fero, op } from '../../server/index.ts'

const dir = `${import.meta.dirname}/data`
fs.mkdirSync(dir, { recursive: true })

const server = await fero.server({ project: 'market', hosts: ['127.0.0.1:26101'], me: 0, dir })
process.on('SIGINT', () => { server.stop(); process.exit(0) })

const sales = await fero('sales', { server: true })
const totals = await fero('totals', { server: true })

// Runs once for each sale, on every server; fero counts each sale once.
fero.derive(sales, totals, (sale: any) => {
  if (sale.value) totals.set([sale.value.what], op.incr(sale.value.n), { from: sale })
}, { name: 'totals' })

console.log('shop is open')

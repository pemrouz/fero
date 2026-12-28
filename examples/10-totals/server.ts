// The shop's server. It keeps `totals` from `sales`: how many of each thing were sold.
import { fero, op } from '../../server/index.ts'

await fero.server()
const sales = await fero('sales', { server: true })
const totals = await fero('totals', { server: true })

// Runs once for each sale, on every server; fero counts each sale once.
fero.derive(sales, totals, (sale: any) => {
  if (sale.value) totals.set([sale.value.what], op.incr(sale.value.n), { from: sale })
}, { name: 'totals' })

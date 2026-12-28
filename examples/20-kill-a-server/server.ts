// The shop's server. It adds every sale to the total.
import { fero, op } from '../../server/index.ts'

await fero.server()
const sales = await fero('sales', { server: true })
const totals = await fero('totals', { server: true })
fero.derive(sales, totals, (sale: any) => {
  totals.set(['tea'], op.incr(sale.value), { from: sale })
}, { name: 'totals' })

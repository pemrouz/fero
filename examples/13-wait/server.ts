// The café's server. It keeps the orders.
import { fero } from '../../server/index.ts'

await fero('orders', { server: true })

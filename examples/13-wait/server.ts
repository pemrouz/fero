// The café's server. It keeps the orders.
import { fero } from '../../server/index.ts'

export type Order = { what: string, state: 'asked' | 'ready' }

await fero<Order>('orders', { server: true })

// Orders something, and waits until it is ready: node order.ts <what>
import { fero } from '../../server/index.ts'
import type { Order } from './server.ts'

const [what = 'tea'] = process.argv.slice(2)
const orders = await fero<Order>('orders')
const order = orders.data[crypto.randomUUID()]

await order.set({ what, state: 'asked' })
console.log(`you asked for ${what}`)
try {
  await order.get({ when: (now) => now?.state === 'ready', timeout: '5s' })
  console.log(`your ${what} is ready`)
} catch (e: any) {
  if (e.code !== 'aborted') throw e
  console.log(`no ${what} in 5 seconds: is the kitchen open?`)
}
await orders.close()

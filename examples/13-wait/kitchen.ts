// The kitchen. It makes each order that comes, and takes a second for it.
import { setTimeout as sleep } from 'node:timers/promises'
import { fero } from '../../server/index.ts'
import type { Order } from './server.ts'

const orders = await fero<Order>('orders')

orders.data.connect((rows, c) => {
  for (const { key, row } of c.diff) {
    if (row?.state === 'asked') void make(key, row.what)
  }
})
console.log('the kitchen is open')

const make = async (id: string, what: string) => {
  await sleep(1000)
  await orders.data[id].state.set('ready')
  console.log(`made ${what}`)
}

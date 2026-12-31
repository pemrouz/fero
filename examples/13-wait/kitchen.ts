// The kitchen. It makes each order that comes, and takes a second for it.
import { setTimeout as sleep } from 'node:timers/promises'
import { fero } from '../../server/index.ts'

const orders: any = await fero('orders')

orders.data.connect((rows: any, c: any) => {
  for (const { key } of c.diff) {
    if (rows[key]?.state === 'asked') void make(key, rows[key].what)
  }
})
console.log('the kitchen is open')

const make = async (id: string, what: string) => {
  await sleep(1000)
  await orders.data[id].state.set('ready')
  console.log(`made ${what}`)
}

// A wait ends when the kitchen is done, or at its time. It goes on over a stop and start of the
// server. A fresh read gives the row.
import { fero } from '../../server/index.ts'
import { check, same } from '../lib.ts'

await check(import.meta, async (t) => {
  const server = t.start('server')
  same('with no kitchen', await t.run('order', 'tea'), t.readme('order.ts'))
  const kitchen = t.start('kitchen')
  await kitchen.sees('made tea')
  same('with the kitchen', await t.run('order', 'cake'), t.readme('order.ts again'))
  await kitchen.stop()

  const waits = t.start('order', 'soup')
  await waits.sees('you asked for soup')
  await server.stop()
  t.start('server')
  await t.start('kitchen').sees('made soup')
  same('a wait over a new start of the server', await waits.ends(), ['you asked for soup', 'your soup is ready'])

  const orders: any = await fero('orders')
  const { pie } = orders.data
  await pie.set({ state: 'cold' })
  same('a fresh read', await pie.get({ fresh: true }), { state: 'cold' })
  await orders.close()
})

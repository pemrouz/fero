// A wait ends when the kitchen is done, or at its time. It goes on over a stop and start of the
// server. A fresh read gives the row.
import { fero } from '../../server/index.ts'
import { check, same, until } from '../lib.ts'

await check(import.meta, async (t) => {
  const server = t.start('server')
  same('with no kitchen', await t.run('order', 'tea'), t.readme('order.ts'))
  const kitchen = t.start('kitchen')
  await kitchen.sees('made tea')
  same('with the kitchen', await t.run('order', 'cake'), t.readme('order.ts again'))
  await kitchen.stop()

  // A wait of the check's own: on a busy computer a new start may take more than the 5 seconds of order.ts.
  const orders: any = await fero('orders')
  const { soup, pie } = orders.data
  await soup.set({ what: 'soup', state: 'asked' })
  let looks = 0
  const waits = soup.get({ when: (now: any) => { looks++; return now.state === 'ready' }, timeout: '30s' })
  await until('the wait has begun', () => looks > 0)
  await server.stop()
  t.start('server')
  t.start('kitchen')
  same('a wait over a new start of the server', await waits, { what: 'soup', state: 'ready' })

  await pie.set({ state: 'cold' })
  same('a fresh read', await pie.get({ fresh: true }), { state: 'cold' })
  await orders.close()
})

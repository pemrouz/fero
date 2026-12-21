// The outbox's worker: node worker.ts <first port>. It calls the service for each outbox row it
// sees, with the order's id as the key, and hands the receipt back by a method call. A worker that
// starts again does every row still there again.
import { fero } from '../../server/index.ts'
import { charge, dieAt } from './apps.ts'

const port = Number(process.argv[2])
const hosts = [0, 1, 2].map((i) => `127.0.0.1:${port + i}`)
await fero.connect(`tm-${port}`)
const orders: any = await fero('orders', { hosts }), outbox: any = await fero('outbox', { hosts })
const doing = new Set<string>()
const work = async (id: string, cents: number): Promise<void> => {
  dieAt('before', id)
  const receipt = await charge(id, cents)
  dieAt('after', id)
  for (;;) {
    try { await orders.data[id].charged(receipt); break } catch { await new Promise((ok) => { setTimeout(ok, 100) }) }
  }
  dieAt('saved', id)
}
outbox.data.connect((rows: Record<string, { cents: number }>) => {
  for (const [id, row] of Object.entries(rows)) if (!doing.has(id)) { doing.add(id); void work(id, row.cents) }
})
console.log('ready')
setInterval(() => {}, 1000)

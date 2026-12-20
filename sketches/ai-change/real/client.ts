// The client (a sketch, from examples/01/client.ts): calls `place` on `orders.order-<k>` every
// 20 ms (SKETCH_PACE_MS), k from 1 to COUNT (SKETCH_CALLS, 60), its amount 1 + (k % 9), then waits for every answer and prints them.
//
//   node sketches/ai-change/real/client.ts
import { FeroError, fero } from '../../../server/index.ts'

const PROJECT = 'ai-change-sketch'
const HOSTS = ['127.0.0.1:47201', '127.0.0.1:47202', '127.0.0.1:47203']
const COUNT = Number(process.env['SKETCH_CALLS'] ?? 60)
const PACE_MS = Number(process.env['SKETCH_PACE_MS'] ?? 20)

const link = await fero.connect(PROJECT)
const orders = await fero('orders', { hosts: HOSTS })
type Call = (v: number) => PromiseLike<unknown>
const answers = new Map<number, string>()
for (let k = 1; k <= COUNT; k++) {
  const row = (orders.data as Record<string, Record<string, Call>>)[`order-${k}`] as Record<string, Call>
  ;(row['place'] as Call)(1 + (k % 9)).then(
    (v) => { answers.set(k, `returned ${JSON.stringify(v)}`) },
    (e: unknown) => { answers.set(k, e instanceof FeroError ? `refused ${e.code}` : String(e)) },
  )
  await new Promise((ok) => { setTimeout(ok, PACE_MS) })
}
while (answers.size < COUNT) await new Promise((ok) => { setTimeout(ok, 20) })
const by = new Map<string, number>()
for (const a of answers.values()) by.set(a.split(' ')[0] as string, (by.get(a.split(' ')[0] as string) ?? 0) + 1)
console.log(`calls ${COUNT}: ${[...by].map(([a, n]) => `${a} ${n}`).join(', ')}`)
console.log(`first ${answers.get(1)}`)
console.log('settled')
link.close()
process.exit(0)

// A shop's screen. It sees which servers it has, finds a link it forgot, and learns how a write
// ended that nobody answered in time.
import { once } from 'node:events'
import { fero } from '../../server/index.ts'
import type { Cakes } from './server.ts'

const cakes = await fero<Cakes>('cakes')
const { cluster } = cakes
const { apple, plum } = cakes.data

const { me, members, groups } = cluster.value
console.log('servers:', members?.length, 'connected to:', me.peers.length)
console.log('one leads both groups:', groups?.[0]?.leader === groups?.[1]?.leader)

// Two labels show the apple cake, and one the plum cake. The screen closes, and one is forgotten.
const labels = [apple, apple, plum].map((cake) => cake.connect(() => {}))
labels[0]?.disconnect()
labels[2]?.disconnect()
for (const { path, kind, count } of cluster.value.links) console.log('still open:', path, kind, count)
labels[1]?.disconnect()
console.log('now:', cluster.value.links)

console.log('press Ctrl-Z in terminal 1, then Enter here')
await once(process.stdin, 'data')
try {
  await plum.set({ price: 3 }, { timeout: '1s' })
} catch (e: any) {
  // The server may have it or not: this process can not say yet, and fero goes on asking.
  console.log(e.code, e.outcome)
  for (const { key, state } of cluster.writes.value) console.log('the write on', key, 'is', state)
  console.log('type fg in terminal 1')
  const end = await cluster.writes.lookup(e.attempt)
  console.log('it ended:', end?.state)
}
console.log(await plum.get())
await cakes.close()
process.stdin.pause()

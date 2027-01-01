// Orders some tea, and tries a few things the server's check turns down.
import { fero, FeroError } from '../../server/index.ts'

const orders: any = await fero('orders')
const ann = orders.data[`ann-${Date.now()}`]

/** Says how a write ended: `done`, or the code it was refused with and why. */
const say = async (what: string, write: Promise<unknown>) => {
  try {
    await write
    console.log(`${what}: done`)
  } catch (e) {
    if (!(e instanceof FeroError)) throw e
    console.log(`${what}: ${e.code}, ${e.reason}`)
  }
}

await say('order 0 cups', ann.set({ cups: 0 }))
await say('order 2 cups', ann.set({ cups: 2 }))
await say('make it 3', ann.cups.set(3))
await say('pay', ann.paid.set(true))
await say('make it 4', ann.cups.set(4))
await say('take it back', ann.remove())

// Two at once: whichever is second is checked against what the first one left.
const bob = orders.data[`bob-${Date.now()}`]
await bob.set({ cups: 1 })
await Promise.all([say('bob pays', bob.paid.set(true)), say('bob cancels', bob.remove())])

console.log('the order:', await ann.get())
await orders.close()

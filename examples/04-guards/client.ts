// Two clerks change one price. A guard lets a write land only if the row is as the writer thinks.
import { fero, FeroError } from '../../server/index.ts'

const link = await fero.connect('market')
const shop: any = await fero('shop', { hosts: ['127.0.0.1:26041'] })
const tea = shop.data.tea

/** Says how a write ended: `done`, or the code it was refused with. */
const say = async (what: string, write: Promise<unknown>) => {
  try {
    await write
    console.log(`${what}: done`)
  } catch (e) {
    if (!(e instanceof FeroError)) throw e
    console.log(`${what}: ${e.code}`)
  }
}

await tea.remove()

// Only if there is no such row.
await say('ann adds tea', tea.set({ price: 3 }, { if: { absent: true } }))
await say('bob adds tea', tea.set({ price: 9 }, { if: { absent: true } }))

// Only if the row has not changed since it was read.
const read = await tea.get({ version: true })
await say('bob sets 4', tea.price.set(4))
await say('ann sets 5', tea.price.set(5, { if: { version: read.version } }))

// Only if the field holds this value.
await say('ann sets 5, from 4', tea.price.set(5, { if: { equals: 4 } }))

// A function: read, work out, write with a guard, and again if someone was faster.
await Promise.all([1, 2, 3].map(() => tea.price.set((price: number) => price * 2)))
console.log('doubled three times:', await tea.price.get())

link.close()

// Holds a tea for a customer. A hold has an end: nobody has to remember to let it go.
import { setTimeout as sleep } from 'node:timers/promises'
import { fero, FeroError } from '../../server/index.ts'

const link = await fero.connect('market')
const shop: any = await fero('shop', { hosts: ['127.0.0.1:26081'] })
const hold = shop.data['hold-tea']

const take = async (who: string) => {
  try {
    await hold.set({ who }, { ttl: '2s', if: { absent: true } })
    console.log(`${who} holds the tea`)
  } catch (e) {
    if (!(e instanceof FeroError)) throw e
    console.log(`${who} has to wait: ${e.code}`)
  }
}

await hold.remove()
await take('ann')
await take('bob')

await sleep(1500)
await hold.touch()
console.log('ann asks for more time')

await sleep(1500)
console.log('3 seconds in, the hold is', await hold.get())

await sleep(1000)
console.log('4 seconds in, the hold is', await hold.get())
await take('bob')

link.close()

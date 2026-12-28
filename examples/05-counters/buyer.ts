// Buys tea, one at a time, until none is left. Run several at once.
import { setTimeout as sleep } from 'node:timers/promises'
import { fero, FeroError, op } from '../../server/index.ts'

const link = await fero.connect('market')
const shop: any = await fero('shop', { hosts: ['127.0.0.1:26051'] })

let bought = 0
try {
  for (;;) {
    const { value } = await shop.data.tea.stock.set(op.incr(-1, { min: 0 }))
    bought++
    console.log(`bought one, ${value} left`)
    await sleep(300)
  }
} catch (e) {
  if (!(e instanceof FeroError) || e.code !== 'conflict') throw e
  console.log(`none left: I bought ${bought}`)
}

link.close()

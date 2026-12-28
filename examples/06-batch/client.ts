// Moves tea from the shelf to the window: both counts change, or neither does.
import { fero, FeroError, op } from '../../server/index.ts'

const link = await fero.connect('market')
const shop: any = await fero('shop', { hosts: ['127.0.0.1:26061'] })
const tea = shop.data.tea

const move = async (n: number) => {
  try {
    await shop.batch([
      { key: ['tea', 'window'], value: op.incr(n) },
      { key: ['tea', 'shelf'], value: op.incr(-n, { min: 0 }) },
    ])
    console.log(`moved ${n}:`, await tea.get())
  } catch (e) {
    if (!(e instanceof FeroError)) throw e
    console.log(`moving ${n}: ${e.code}, nothing changed:`, await tea.get())
  }
}

await tea.set({ shelf: 10, window: 0 })
await move(4)
await move(7)

link.close()

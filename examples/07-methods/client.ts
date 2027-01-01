// Fills the shelf and sells tea by calling the server's methods.
import { fero, FeroError } from '../../server/index.ts'
import type { Shop } from './server.ts'

const shop = await fero<Shop>('shop')
const tea = shop.data.tea

await tea.fill(5)

for (const n of [2, 4, 0.5]) {
  try {
    console.log(`sell ${n}:`, await tea.sell(n))
  } catch (e) {
    if (!(e instanceof FeroError)) throw e
    console.log(`sell ${n}: ${e.code}`, e.reason ?? '')
  }
}

console.log('the row:', await tea.get())
await shop.close()

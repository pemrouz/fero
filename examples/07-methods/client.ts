// Sells tea by calling the server's method.
import { fero, FeroError } from '../../server/index.ts'

const link = await fero.connect('market')
const shop: any = await fero('shop', { hosts: ['127.0.0.1:26071'] })
const tea = shop.data.tea

await tea.set({ stock: 5, sold: 0 })

for (const n of [2, 4, 0.5]) {
  try {
    console.log(`sell ${n}:`, await tea.sell(n))
  } catch (e) {
    if (!(e instanceof FeroError)) throw e
    console.log(`sell ${n}: ${e.code}`, e.reason ?? '')
  }
}

console.log('the row:', await tea.get())
link.close()

// A client of the shop: it reads a row, writes it, and reads it back.
import { fero } from '../../server/index.ts'

const link = await fero.connect()
const shop: any = await fero('shop')

console.log('before:', await shop.data.tea.get())
await shop.data.tea.set({ price: 3, stock: 10 })
console.log('after:', await shop.data.tea.get())

link.close()

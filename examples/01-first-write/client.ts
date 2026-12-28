// A client of the shop: it reads a row, writes it, and reads it back.
import { fero } from '../../server/index.ts'

const link = await fero.connect('market')
const shop: any = await fero('shop', { hosts: ['127.0.0.1:26011'] })

console.log('before:', await shop.data.tea.get())
await shop.data.tea.set({ price: 3, stock: 10 })
console.log('after:', await shop.data.tea.get())

link.close()

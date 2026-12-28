// A client that knows the name `shop`, and no address.
import { fero } from '../../server/index.ts'

const link = await fero.connect('market')
const shop: any = await fero('shop')

await shop.data.tea.set({ price: 3 })
console.log('tea:', await shop.data.tea.get())

link.close()

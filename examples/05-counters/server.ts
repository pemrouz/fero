// The shop's server. Each start puts 60 teas on the shelf.
import { fero } from '../../server/index.ts'

const shop = await fero('shop', { server: true })
await shop.set(['tea'], { stock: 60 })
console.log('60 teas on the shelf')

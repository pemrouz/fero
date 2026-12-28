// Counts one visit, on any of the three servers.
import { fero, op } from '../../server/index.ts'

const hosts = ['127.0.0.1:26221', '127.0.0.1:26222', '127.0.0.1:26223']
const link = await fero.connect('market')
const shop: any = await fero('shop', { hosts })

const { value } = await shop.data.visits.set(op.incr(1))
console.log(`visits: ${value}`)

link.close()

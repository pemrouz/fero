// The shop's server. Each start puts 60 teas on the shelf.
import fs from 'node:fs'
import { fero } from '../../server/index.ts'

const dir = `${import.meta.dirname}/data`
fs.mkdirSync(dir, { recursive: true })

const server = await fero.server({ project: 'market', hosts: ['127.0.0.1:26051'], me: 0, dir })
process.on('SIGINT', () => { server.stop(); process.exit(0) })

const shop = await fero('shop', { server: true })
await shop.set(['tea'], { stock: 60 })
console.log('shop is open')

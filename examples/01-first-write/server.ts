// The shop's server: it keeps `shop`, and its rows, in the folder `data` beside this file.
import fs from 'node:fs'
import { fero } from '../../server/index.ts'

const dir = `${import.meta.dirname}/data`
fs.mkdirSync(dir, { recursive: true })

const server = await fero.server({ project: 'market', hosts: ['127.0.0.1:26011'], me: 0, dir })
process.on('SIGINT', () => { server.stop(); process.exit(0) })

await fero('shop', { server: true })
console.log('shop is open')

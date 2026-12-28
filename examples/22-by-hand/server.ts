// One of three servers, started by hand: node server.ts <1|2|3>.
import fs from 'node:fs'
import { fero } from '../../server/index.ts'

const n = Number(process.argv[2])
const hosts = ['127.0.0.1:26221', '127.0.0.1:26222', '127.0.0.1:26223']
const dir = `${import.meta.dirname}/data/${n}`
fs.mkdirSync(dir, { recursive: true })

const server = await fero.server({ project: 'market', hosts, me: n - 1, dir })
process.on('SIGINT', () => { server.stop(); process.exit(0) })

await fero('shop', { server: true })
console.log(`server ${n} is up, pid ${process.pid}`)

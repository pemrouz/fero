// One of the board's three servers: node server.ts <1|2|3>.
import fs from 'node:fs'
import { fero } from '../../server/index.ts'

const n = Number(process.argv[2])
const hosts = ['127.0.0.1:26411', '127.0.0.1:26412', '127.0.0.1:26413']
const dir = `${import.meta.dirname}/data/${n}`
fs.mkdirSync(dir, { recursive: true })

const server = await fero.server({ project: 'market', hosts, me: n - 1, dir })
process.on('SIGINT', () => { server.stop(); process.exit(0) })

await fero('lists', { server: true })
await fero('cards', { server: true })
console.log(`server ${n} is up, pid ${process.pid}`)

// Say which groups this server leads, whenever that changes: kill one that leads cards.
let said = ''
setInterval(() => {
  const mine = server.health().groups.filter((g) => g.role === 'leads' && !g.name?.startsWith('#'))
  const line = `server ${n} leads ${mine.map((g) => `${g.name}/${g.group}`).join(', ') || 'nothing'}`
  if (line !== said) console.log(said = line)
}, 100)

// One of the shop's three servers: node server.ts <1|2|3>.
import fs from 'node:fs'
import { fero, op } from '../../server/index.ts'

const n = Number(process.argv[2])
const hosts = ['127.0.0.1:26201', '127.0.0.1:26202', '127.0.0.1:26203']
const dir = `${import.meta.dirname}/data/${n}`
fs.mkdirSync(dir, { recursive: true })

const server = await fero.server({ project: 'market', hosts, me: n - 1, dir })
process.on('SIGINT', () => { server.stop(); process.exit(0) })

const sales = await fero('sales', { server: true })
const totals = await fero('totals', { server: true })
fero.derive(sales, totals, (sale: any) => {
  totals.set(['tea'], op.incr(sale.value), { from: sale })
}, { name: 'totals' })
console.log(`server ${n} is up, pid ${process.pid}`)

// Rows are kept in groups, two to a resource, and one server leads each. Say what this one leads.
let said = ''
setInterval(() => {
  const mine = server.health().groups.filter((g) => g.role === 'leads' && !g.name?.startsWith('#'))
  const line = `server ${n} leads ${mine.map((g) => `${g.name}/${g.group}`).join(', ') || 'nothing'}`
  if (line !== said) console.log(said = line)
}, 100)

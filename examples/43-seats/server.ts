// One of the theatre's three servers: node server.ts <1|2|3>.
import fs from 'node:fs'
import { fero } from '../../server/index.ts'

const n = Number(process.argv[2])
const hosts = ['127.0.0.1:26431', '127.0.0.1:26432', '127.0.0.1:26433']
const dir = `${import.meta.dirname}/data/${n}`
fs.mkdirSync(dir, { recursive: true })

const server = await fero.server({ project: 'market', hosts, me: n - 1, dir })
process.on('SIGINT', () => { server.stop(); process.exit(0) })

// A show is one row, with a field for each seat, so a batch can change several seats at once.
// A seat is {} when it is free, { hold } when it is held and { sold } when it is sold.
const shows = await fero('shows', { server: true })
const holds = await fero('holds', { server: true })

// When a hold goes, its seats are free again. The guard leaves a seat alone that was sold since.
// A row that is gone has no value left, so the hold's key says which seats it had.
fero.derive(holds, shows, (e: any) => {
  if (e.rec.type !== 'remove') return
  const [_who, _id, ...seats] = e.partition.split(' ')
  for (const seat of seats) {
    shows.set(['hamlet', seat], {}, { from: e, if: { equals: { hold: e.partition } } }).catch(() => {})
  }
}, { name: 'free-seats' })

// Each server tries to put the show up, and the first one does.
const seats = ['A1', 'A2', 'A3', 'A4', 'B1', 'B2', 'B3', 'B4', 'C1', 'C2', 'C3', 'C4']
await shows.set(['hamlet'], Object.fromEntries(seats.map((seat) => [seat, {}])), { if: { absent: true } })
  .catch((e: any) => { if (e.code !== 'conflict') throw e })
console.log(`server ${n} is up, pid ${process.pid}`)

// Rows are kept in groups, two to a resource, and one server leads each. Say what this one leads.
let said = ''
setInterval(() => {
  const mine = server.health().groups.filter((g) => g.role === 'leads' && !g.name?.startsWith('#'))
  const line = `server ${n} leads ${mine.map((g) => `${g.name}/${g.group}`).join(', ') || 'nothing'}`
  if (line !== said) console.log(said = line)
}, 100)

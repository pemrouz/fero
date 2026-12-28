// One of the three servers: node server.ts <1|2|3>. It adds the readings up and raises the alerts.
import fs from 'node:fs'
import { fero, op } from '../../server/index.ts'

// The most units a device may use in one minute. The same on every server.
const limits: Record<string, number> = { oven: 2000, heater: 6000 }

const n = Number(process.argv[2])
const hosts = ['127.0.0.1:26451', '127.0.0.1:26452', '127.0.0.1:26453']
const dir = `${import.meta.dirname}/data/${n}`
fs.mkdirSync(dir, { recursive: true })

const server = await fero.server({ project: 'market', hosts, me: n - 1, dir })
process.on('SIGINT', () => { server.stop(); process.exit(0) })

const readings = await fero('readings', { server: true, rows: false })
const usage = await fero('usage', { server: true })
const alerts = await fero('alerts', { server: true })

// One row for each device and minute, such as `oven 2027-03-01T12:04`. It goes an hour after its last reading.
fero.derive(readings, usage, (reading: any) => {
  const minute = new Date(reading.value.at).toISOString().slice(0, 16)
  usage.set([`${reading.partition} ${minute}`], op.incr(reading.value.units), { from: reading, ttl: '1h' })
}, { name: 'usage' })

// Each new sum past the limit asks for the alert. The first one makes it, and the guard refuses the rest.
fero.derive(usage, alerts, (sum: any) => {
  const limit = limits[sum.partition.split(' ')[0]]
  if (limit === undefined || !(sum.value > limit)) return
  alerts.set([sum.partition], { units: sum.value, limit }, { from: sum, ttl: '1h', if: { absent: true } }).catch(() => {})
}, { name: 'alerts' })
console.log(`server ${n} is up, pid ${process.pid}`)

// Say which groups of rows this server leads, whenever that changes.
let said = ''
setInterval(() => {
  const mine = server.health().groups.filter((g) => g.role === 'leads' && !g.name?.startsWith('#'))
  const line = `server ${n} leads ${mine.map((g) => `${g.name}/${g.group}`).join(', ') || 'nothing'}`
  if (line !== said) console.log(said = line)
}, 100)

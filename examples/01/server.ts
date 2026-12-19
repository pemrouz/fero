// One of the first example's three servers (spec/SHELL.md 2.12):
//
//   node examples/01/server.ts <n> [<root>]
//
// n is 1, 2 or 3. Each server keeps its data in <root>/<n> (examples/01/data unless a root is
// given) and listens on its own port of HOSTS, on this machine alone. It serves `orders`, and
// derives `totals` from it: for each order, the row `o:<order>` holds its amount and the row
// `s:<order>` the version of the order's record. It prints what changes:
//   server <n> up in <ms> ms, pid <pid>
//   leads orders/0 (term 3)                       its groups, as it sees them
//   follows orders/1 (leader 2, term 3)           (the leader is the n of its server)
//   no leader for totals/0 (term 0)               (none known yet)
//   total <sum> from <count> orders               totals, as this server reads it
// Ctrl-C stops it cleanly.
import fs from 'node:fs'
import path from 'node:path'
import { fero, type ServerOpened } from '../../server/index.ts'

const PROJECT = 'example-01'
const HOSTS = ['127.0.0.1:47101', '127.0.0.1:47102', '127.0.0.1:47103']

const n = Number(process.argv[2])
if (n !== 1 && n !== 2 && n !== 3) {
  console.error('usage: node server.ts <1|2|3> [<root>]')
  process.exit(2)
}
const root = process.argv[3] ?? path.join(import.meta.dirname, 'data')
const dir = path.join(root, String(n))
fs.mkdirSync(dir, { recursive: true })

let stopping = false
let stopServer: (() => void) | undefined
const stop = (): void => {
  if (stopping) return
  stopping = true
  try { stopServer?.() } catch { /* not started */ }
  console.log(`server ${n} stopped`)
  process.exit(0)
}
process.on('SIGINT', stop)
process.on('SIGTERM', stop)

// A start on a dir whose last server was killed waits out that server's lease first.
const started = performance.now()
const server = await fero.server({ project: PROJECT, hosts: HOSTS, me: n - 1, dir })
stopServer = () => { server.stop() }
console.log(`server ${n} up in ${Math.round(performance.now() - started)} ms, pid ${process.pid}`)

const orders = await fero('orders', { server: true }) as ServerOpened
const totals = await fero('totals', { server: true }) as ServerOpened

interface Entry { rec: { type: string }, value: unknown, partition: string, version: string }
fero.derive(orders, totals, (e: Entry) => {
  const order = e.partition
  if (e.rec.type === 'remove') {
    totals.remove([`o:${order}`], { from: e })
    return
  }
  if (e.value === undefined) return
  totals.set([`o:${order}`], e.value, { from: e })
  totals.set([`s:${order}`], e.version, { from: e })
}, { name: 'totals' })

// Its groups, as it sees them: a line when one changes.
const seen = new Map<string, string>()
setInterval(() => {
  for (const g of server.health().groups) {
    if (g.name !== 'orders' && g.name !== 'totals') continue
    const key = `${g.name}/${g.group}`
    const line = g.role === 'leads' ? `leads ${key} (term ${g.term})`
      : g.leader > 0 ? `follows ${key} (leader ${g.leader}, term ${g.term})`
        : `no leader for ${key} (term ${g.term})`
    if (seen.get(key) !== line) {
      seen.set(key, line)
      console.log(line)
    }
  }
}, 100)

// The total, as this server reads `totals`: a line when it changes, at most every 250 ms.
let rows: Record<string, unknown> = {}
const into = {}
Object.defineProperty(into, 'rows', { set: (v: Record<string, unknown>) => { rows = v }, enumerable: true })
totals.data.connect(into, 'rows')
let said = ''
setInterval(() => {
  let sum = 0, count = 0
  for (const [k, v] of Object.entries(rows)) {
    if (!k.startsWith('o:')) continue
    sum += Number(v)
    count++
  }
  const line = `total ${sum} from ${count} orders`
  if (line !== said) {
    said = line
    console.log(line)
  }
}, 250)

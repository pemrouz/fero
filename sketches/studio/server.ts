// SKETCH, throwaway: the dashboard sketch's server (sketches/dashboard/server.ts) with one
// change for the studio's recording: `stamp` refuses a value below 0, as app code that checks
// its argument would, so the recording holds calls that end in `threw` with a reason.
// Nothing here is a promise, an API or a shape.
//
//   node sketches/studio/server.ts <n> <root> [<port base>]
//
// What follows is the dashboard sketch's own note:

// The first example's server (examples/01/server.ts), with the hosting sketch's method
// `stamp(v)` on `orders` (it writes v to the row it is called on and answers `b1`), and one
// more line: `health {...}` every 250 ms, its call 4 read whole plus what the process knows of
// itself (memory, CPU), because call 4 can be read only inside the server's own process
// (spec/SHELL.md 2.12, "As built at H9", pick 5). The dashboard reads these lines.
import fs from 'node:fs'
import path from 'node:path'
import { fero, type ServerOpened } from '../../server/index.ts'

const PROJECT = 'sketch-dashboard'
const n = Number(process.argv[2])
const root = process.argv[3]
const base = Number(process.argv[4] ?? 47401)
if ((n !== 1 && n !== 2 && n !== 3) || root === undefined) {
  console.error('usage: node server.ts <1|2|3> <root> [<port base>]')
  process.exit(2)
}
const HOSTS = [0, 1, 2].map((i) => `127.0.0.1:${base + i}`)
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

const started = performance.now()
const server = await fero.server({ project: PROJECT, hosts: HOSTS, me: n - 1, dir })
stopServer = () => { server.stop() }
console.log(`server ${n} up in ${Math.round(performance.now() - started)} ms, pid ${process.pid}`)

interface Lens { set(v: unknown): PromiseLike<unknown> }
const orders = await fero('orders', {
  server: true,
  methods: {
    stamp: async (v: unknown, ctx: { at: unknown }) => {
      if (typeof v !== 'number' || v < 0) throw new Error(`stamp needs a value of 0 or more, got ${String(v)}`)
      await (ctx.at as Lens).set(v)
      return 'b1'
    },
  },
}) as ServerOpened
const totals = await fero('totals', { server: true }) as ServerOpened
console.log(`server ${n} open in ${Math.round(performance.now() - started)} ms`)

interface Entry { rec: { type: string }, value: unknown, partition: string, version: string }
fero.derive(orders, totals, (e: Entry) => {
  const order = e.partition
  if (!order.startsWith('order-')) return
  if (e.rec.type === 'remove') {
    totals.remove([`o:${order}`], { from: e })
    return
  }
  if (e.value === undefined) return
  totals.set([`o:${order}`], e.value, { from: e })
  totals.set([`s:${order}`], e.version, { from: e })
}, { name: 'totals' })

// Health, read in-process and printed: the only way out today.
let cpu = process.cpuUsage()
let at = performance.now()
setInterval(() => {
  const h = server.health()
  const now = performance.now()
  const used = process.cpuUsage(cpu)
  const pct = ((used.user + used.system) / 1000) / (now - at) * 100
  cpu = process.cpuUsage()
  at = now
  console.log(`health ${JSON.stringify({ ...h, rss: process.memoryUsage().rss, cpu: Math.round(pct * 10) / 10 })}`)
}, 250)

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

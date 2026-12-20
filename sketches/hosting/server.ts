// SKETCH, throwaway (card 0021, question 4, sketch 3). Nothing here is a promise, an API or a
// shape: it shows how hosting would use today's v5, to find what the stages must change.
//
// One of the first example's three servers, with a build number standing in for "new code":
//
//   node sketches/hosting/server.ts <n> <root> <build> [<port base>]
//
// It is examples/01/server.ts with three changes. The deriver also writes `b:<order>`, the
// build that derived the order, so a roll shows which code ran each order. `orders` has one
// method, `stamp(v)`: it writes v to the row it is called on and answers `b<build>`, so a roll
// shows which code ran each call. And it prints, besides the example's lines, the sum of its
// groups' applied indexes when it changes (`applied <sum>`), which the host's quiet watch reads.
import fs from 'node:fs'
import path from 'node:path'
import { fero, type ServerOpened } from '../../server/index.ts'

const PROJECT = 'sketch-hosting'
const n = Number(process.argv[2])
const root = process.argv[3]
const build = Number(process.argv[4] ?? 1)
const base = Number(process.argv[5] ?? 47201)
if ((n !== 1 && n !== 2 && n !== 3) || root === undefined) {
  console.error('usage: node server.ts <1|2|3> <root> <build> [<port base>]')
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
  const t = performance.now()
  try { stopServer?.() } catch { /* not started */ }
  console.log(`server ${n} stopped in ${Math.round(performance.now() - t)} ms`)
  process.exit(0)
}
process.on('SIGINT', stop)
process.on('SIGTERM', stop)

const started = performance.now()
const server = await fero.server({ project: PROJECT, hosts: HOSTS, me: n - 1, dir })
stopServer = () => { server.stop() }
console.log(`server ${n} build ${build} up in ${Math.round(performance.now() - started)} ms, pid ${process.pid}`)

interface Lens { set(v: unknown): PromiseLike<unknown> }
const orders = await fero('orders', {
  server: true,
  methods: {
    stamp: async (v: unknown, ctx: { at: unknown }) => {
      await (ctx.at as Lens).set(v)
      return `b${build}`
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
  totals.set([`b:${order}`], build, { from: e })
}, { name: 'totals' })

const seen = new Map<string, string>()
let applied = -1
setInterval(() => {
  let sum = 0
  for (const g of server.health().groups) {
    if (g.name !== 'orders' && g.name !== 'totals') continue
    sum += g.applied
    const key = `${g.name}/${g.group}`
    const line = g.role === 'leads' ? `leads ${key} (term ${g.term})`
      : g.leader > 0 ? `follows ${key} (leader ${g.leader}, term ${g.term})`
        : `no leader for ${key} (term ${g.term})`
    if (seen.get(key) !== line) {
      seen.set(key, line)
      console.log(line)
    }
  }
  if (sum !== applied) {
    applied = sum
    console.log(`applied ${sum}`)
  }
}, 100)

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

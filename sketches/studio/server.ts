// SKETCH, throwaway: one of three servers of the studio's demo app, Bramble (app/orders.ts):
// `orders` with the methods `place`, `pay` and `cancel`, and a deriver from `orders` into
// `kitchen`. Nothing here is a promise, an API or a shape.
//
//   node sketches/studio/server.ts <n> <root> [<port base>]
//
// Besides the app, it prints lines for the studio's capture (capture.ts):
//   health {...}   call 4 read whole, with CPU and memory, every 250 ms
//   err {...}      a method that threw: its name, message and stack
//   derive {...}   each write the deriver made, with the order's version it came from
//   rows {...}     at a stop, every row of `orders` and `kitchen` as this server holds them
import fs from 'node:fs'
import path from 'node:path'
import { fero, type ServerOpened } from '../../server/index.ts'
import { kitchen, methods } from './app/orders.ts'

const PROJECT = 'bramble'
const n = Number(process.argv[2])
const root = process.argv[3]
const base = Number(process.argv[4] ?? 47421)
if ((n !== 1 && n !== 2 && n !== 3) || root === undefined) {
  console.error('usage: node server.ts <1|2|3> <root> [<port base>]')
  process.exit(2)
}
const HOSTS = [0, 1, 2].map((i) => `127.0.0.1:${base + i}`)
const dir = path.join(root, String(n))
fs.mkdirSync(dir, { recursive: true })

let ordersRows: Record<string, unknown> = {}
let kitchenRows: Record<string, unknown> = {}
let stopping = false
let stopServer: (() => void) | undefined
const stop = (): void => {
  if (stopping) return
  stopping = true
  console.log(`rows ${JSON.stringify({ orders: ordersRows, kitchen: kitchenRows })}`)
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

// The app's methods, each told to print its stack when it throws.
type Method = (arg: unknown, ctx: unknown) => Promise<unknown>
const told: Record<string, Method> = {}
for (const [name, fn] of Object.entries(methods as Record<string, Method>)) {
  told[name] = async (arg, ctx) => {
    try {
      return await fn(arg, ctx)
    } catch (e) {
      const err = e as Error
      console.log(`err ${JSON.stringify({ method: name, message: err.message, name: err.name, stack: err.stack, arg, t: Date.now() })}`)
      throw e
    }
  }
}
const orders = await fero('orders', { server: true, methods: told }) as ServerOpened
const tickets = await fero('kitchen', { server: true }) as ServerOpened
console.log(`server ${n} open in ${Math.round(performance.now() - started)} ms`)

// The deriver, with each of its writes printed.
interface Issuer { set(k: unknown[], v: unknown, o: unknown): unknown, remove(k: unknown[], o: unknown): unknown }
const said = (e: { version: string, partition: string }): Issuer => ({
  set: (k, v, o) => { console.log(`derive ${JSON.stringify({ op: 'set', key: k, value: v, from: e.partition, version: e.version, t: Date.now() })}`); return (tickets as unknown as Issuer).set(k, v, o) },
  remove: (k, o) => { console.log(`derive ${JSON.stringify({ op: 'remove', key: k, from: e.partition, version: e.version, t: Date.now() })}`); return (tickets as unknown as Issuer).remove(k, o) },
})
fero.derive(orders, tickets, (e: { version: string, partition: string }) => kitchen(e, said(e)), { name: 'kitchen' })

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

interface Live { connect(into: object, key: string): unknown }
const into = (set: (v: Record<string, unknown>) => void): object => {
  const o = {}
  Object.defineProperty(o, 'rows', { set, enumerable: true })
  return o
}
// Each server also prints each row as it changes, so the studio reads every committed value even
// where a crash cut a server's own record of the call that wrote it.
const seen: Record<string, Map<string, string>> = { orders: new Map(), kitchen: new Map() }
const changed = (res: string, v: Record<string, unknown>): void => {
  for (const [k, x] of Object.entries(v)) {
    const j = JSON.stringify(x)
    if (seen[res].get(k) === j) continue
    seen[res].set(k, j)
    console.log(`row ${JSON.stringify({ res, key: k, value: x, t: Date.now() })}`)
  }
}
;(orders.data as unknown as Live).connect(into((v) => { ordersRows = v; changed('orders', v) }), 'rows')
;(tickets.data as unknown as Live).connect(into((v) => { kitchenRows = v; changed('kitchen', v) }), 'rows')

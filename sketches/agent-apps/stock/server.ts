// One of the shop's three servers:
//
//   node server.ts <n> <root>
//
// n is 1, 2 or 3; its dir is <root>/<n>. It serves four resources:
//   items   a row per item: { stock, taken: { <order>: qty }, last }; the method `order` takes stock
//   itemsv  derived from items: the same row plus `v`, the version of the items record it copies
//   low     derived from items: a row per item whose stock is under LOW, holding that stock
//   jobs    a row per accepted order: `what` (derived from items), `claim` and `done` (from workers)
//   jobsv   derived from jobs: the same row plus `v`, so a worker can guard its claim
// It prints `ready` once every resource is open, and its groups as they change.
import fs from 'node:fs'
import path from 'node:path'
import { fero, FeroError, type ServerOpened } from '../../../server/index.ts'
import { HOSTS, PROJECT, LOW } from './shared.ts'

const n = Number(process.argv[2])
const root = process.argv[3]
if (!(n === 1 || n === 2 || n === 3) || root === undefined) {
  console.error('usage: node server.ts <1|2|3> <root>')
  process.exit(2)
}
const dir = path.join(root, String(n))
fs.mkdirSync(dir, { recursive: true })

let stopServer: (() => void) | undefined
const stop = (): void => {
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

const sleep = (ms: number): Promise<void> => new Promise((ok) => { setTimeout(ok, ms) })

interface Item { stock: number, taken: Record<string, number>, last: string }
interface Mirror extends Item { v: string }
interface Entry { rec: { type: string, path?: string[], value?: any }, value: any, partition: string, version: string }

// The rows of itemsv as this server has applied them: a method reads them, since a method
// cannot read its own row (`ctx.at.get()` is refused in slice 1).
let mirror: Record<string, Mirror> = {}

const items = await fero('items', {
  server: true,
  methods: {
    // Takes `qty` of this item for `order`, at most once per order, never below zero.
    async order(arg: { order: string, qty: number }, ctx: any) {
      // A lens's text is the resource's name and the path, joined by dots: `items.apple`.
      const key = String(ctx.at).slice('items.'.length)
      if (typeof arg?.order !== 'string' || !(Number.isInteger(arg.qty) && arg.qty > 0)) throw new Error('bad order')
      for (let tries = 0; tries < 200; tries++) {
        let row = mirror[key]
        // A row seeded a moment ago may not be in this server's mirror yet.
        for (let w = 0; row === undefined && w < 100; w++) { await sleep(20); row = mirror[key] }
        if (row === undefined) return { ok: false, why: 'no such item' }
        if (row.taken[arg.order] !== undefined) return { ok: true, stock: row.stock, again: true }
        // The mirror may be behind, but stock only goes down: if it is short here, it is short.
        if (row.stock < arg.qty) return { ok: false, why: 'out of stock', stock: row.stock }
        const next: Item = { stock: row.stock - arg.qty, taken: { ...row.taken, [arg.order]: arg.qty }, last: arg.order }
        try {
          await ctx.at.set(next, { if: { version: row.v } })
          return { ok: true, stock: next.stock }
        } catch (e) {
          if (!(e instanceof FeroError) || e.code !== 'conflict') throw e
          // Someone wrote the row after the version we read: wait for the mirror to move.
          const seen = row.v
          for (let w = 0; mirror[key]?.v === seen && w < 100; w++) await sleep(10)
        }
      }
      throw new Error('busy: too many conflicts')
    },
  },
}) as ServerOpened
const itemsv = await fero('itemsv', { server: true }) as ServerOpened
const low = await fero('low', { server: true }) as ServerOpened
const jobs = await fero('jobs', { server: true }) as ServerOpened
const jobsv = await fero('jobsv', { server: true }) as ServerOpened

// items -> itemsv: the row with its version beside it.
fero.derive(items, itemsv, (e: Entry) => {
  if (e.rec.type === 'remove') { itemsv.remove([e.partition], { from: e }); return }
  if (e.value === undefined) return
  itemsv.set([e.partition], { ...e.value, v: e.version }, { from: e })
}, { name: 'itemsv' })

// items -> low: the low-stock list.
fero.derive(items, low, (e: Entry) => {
  if (e.rec.type === 'remove' || e.value === undefined || e.value.stock >= LOW) {
    low.remove([e.partition], { from: e })
    return
  }
  low.set([e.partition], e.value.stock, { from: e })
}, { name: 'low' })

// items -> jobs: each accepted order makes its job, once (the record that took the stock names it).
// A whole-row set: a field write to a row not there yet is refused `absent-row`. It runs once per
// order (a deriver changes its target once per source record), before any worker can see the job,
// so it overwrites no claim.
fero.derive(items, jobs, (e: Entry) => {
  if (e.rec.type === 'remove' || e.value === undefined) return
  const order = e.value.last
  if (typeof order !== 'string' || order === '') return
  jobs.set([order], { what: { item: e.partition, qty: e.value.taken[order] } }, { from: e })
}, { name: 'jobs' })

// jobs -> jobsv: the job with its version beside it. A worker's write sets one field, and its
// record has no `e.value` (undefined): only `e.rec.path` and `e.rec.value`. So the mirror makes
// the same edit, then sets `v`. The two go in that order, so a reader may see a field newer than
// `v` (its guard then fails, and it tries again), never a `v` newer than the fields.
fero.derive(jobs, jobsv, (e: Entry) => {
  const at: string[] = e.rec.path ?? []
  if (e.rec.type === 'remove') {
    if (at.length === 0) { jobsv.remove([e.partition], { from: e }); return }
    jobsv.remove([e.partition, ...at], { from: e })
  } else if (at.length === 0) {
    jobsv.set([e.partition], { ...e.rec.value, v: e.version }, { from: e })
    return
  } else {
    jobsv.set([e.partition, ...at], e.rec.value, { from: e })
  }
  jobsv.set([e.partition, 'v'], e.version, { from: e })
}, { name: 'jobsv' })

// The mirror the method reads.
const into = {}
Object.defineProperty(into, 'rows', { set: (v: Record<string, Mirror>) => { mirror = v }, enumerable: true })
;(itemsv.data as any).connect(into, 'rows')

console.log('ready')

// Its groups, as it sees them: a line when one changes.
const seen = new Map<string, string>()
setInterval(() => {
  for (const g of server.health().groups) {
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

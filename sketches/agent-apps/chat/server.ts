// One of the chat app's three servers:
//
//   node server.ts <n> <root>
//
// n is 1, 2 or 3; its data lives in <root>/<n>. Resources:
//   rooms    one row per room: { name, msgs: { <id>: { from, text } } }; method `post` on a room
//   members  one row per (room, client): '<room>~<client>' -> { room, client }
//   reads    one row per (client, room): '<client>~<room>' -> { v, id } (the client's read mark)
//   feed     derived from rooms: one row per room, { name, m: { <id>: { from, text, v } } }, where
//            v is the version of the record that wrote the message: the room's one agreed order.
// It prints:
//   server <n> up in <ms> ms, pid <pid>
//   opened rooms members reads feed
//   leads <res>/<g> (term T) | follows <res>/<g> (leader L, term T) | no leader for <res>/<g> (term T)
// and every 250 ms writes its health to <root>/health-<n>.json, for the project view.
import fs from 'node:fs'
import path from 'node:path'
import { fero, type ServerOpened } from '../../../server/index.ts'

import { HOSTS, PROJECT, RESOURCES } from './shared.ts'

const n = Number(process.argv[2])
const root = process.argv[3]
if ((n !== 1 && n !== 2 && n !== 3) || root === undefined) {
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

const rooms = await fero('rooms', { server: true, methods: {
  // A post: one message, written as a field of the room's row, so every message of a room goes
  // through the one group that holds the row, in one order. Answers the record's version.
  async post(arg: any, ctx: any) {
    if (typeof arg?.id !== 'string' || typeof arg?.from !== 'string') throw new Error('post needs { id, from, text }')
    const ack = await ctx.at.msgs[arg.id].set({ from: arg.from, text: String(arg.text ?? '') })
    return { v: ack.version }
  },
} }) as ServerOpened
const members = await fero('members', { server: true }) as ServerOpened
const reads = await fero('reads', { server: true }) as ServerOpened
const feed = await fero('feed', { server: true }) as ServerOpened
void members; void reads
console.log('opened ' + RESOURCES.join(' '))

interface Entry { rec: { type: string, path: string[], value: any }, value: any, partition: string, version: string }
const deriver = fero.derive(rooms, feed, (e: Entry) => {
  const room = e.partition
  if (e.rec.type === 'remove') { feed.remove([room], { from: e }); return }
  if (e.value !== undefined) {
    // A whole-row set: the room made (or made again). Its messages, each with this version.
    const m: Record<string, unknown> = {}
    for (const [id, msg] of Object.entries((e.value.msgs ?? {}) as Record<string, any>)) m[id] = { ...msg, v: e.version }
    feed.set([room], { name: e.value.name, m }, { from: e })
    return
  }
  const p = e.rec.path
  if (p.length === 2 && p[0] === 'msgs') {
    feed.set([room, 'm', p[1] as string], { ...e.rec.value, v: e.version }, { from: e })
  }
}, { name: 'feed' })

// The deriver's lag, as fero gives it (its form is not in the guide: shown as it comes).
const lagOf = (): unknown => { const l = (deriver as any).lag; try { return typeof l === 'function' ? l() : l } catch (e) { return String(e) } }
const seen = new Map<string, string>()
const healthFile = path.join(root, `health-${n}.json`)
setInterval(() => {
  const groups = server.health().groups
  for (const g of groups) {
    const key = `${g.name}/${g.group}`
    const line = g.role === 'leads' ? `leads ${key} (term ${g.term})`
      : g.leader > 0 ? `follows ${key} (leader ${g.leader}, term ${g.term})`
        : `no leader for ${key} (term ${g.term})`
    if (seen.get(key) !== line) { seen.set(key, line); console.log(line) }
  }
  const tmp = healthFile + '.tmp'
  fs.writeFileSync(tmp, JSON.stringify({ server: n, pid: process.pid, host: HOSTS[n - 1], at: Date.now(), resources: RESOURCES, groups, derivers: [{ name: 'feed', from: 'rooms', to: 'feed', lag: lagOf() }] }))
  fs.renameSync(tmp, healthFile)
}, 250)

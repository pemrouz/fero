// One of the bookings app's three servers.
//
//   node server.ts <n> <root>
//
// n is 1, 2 or 3. Its data lives in <root>/<n>. It serves:
//   slots   one row per slot, key `<room>-<hour>` (r1-09), value { room, hour, by, was }:
//           by is who holds it (null when free), was who held it before a cancel.
//           Every write to a slot is a whole-row write, so the deriver sees the value.
//   views   derived from slots by the deriver `views`:
//             s:<slot>    { by, v }        the slot's holder and the version clients guard on
//             free:<r>:<hour>   1 when free, 0 when held   (a room's free count: count the 1s)
//             my:<who>:<slot>   1 while <who> holds <slot>  (a person's list: the rows by prefix)
//             h:<slot>:<v>      { by, was }               the slot's history, a row a record
// and one method on slots, `book`, which does the guarded write on the leader (see NOTES.md).
//
// It prints:
//   server <n> up in <ms> ms, pid <pid>
//   ready                                      every resource opened, the deriver started
//   leads slots/0 (term 3) | follows ... | no leader for ...
//   free r1=5 r2=8 r3=6 held 7                 counted from this server's own slot rows
import fs from 'node:fs'
import path from 'node:path'
import { fero, FeroError, type ServerOpened } from '../../../server/index.ts'

const PROJECT = 'bookings'
const HOSTS = ['127.0.0.1:47411', '127.0.0.1:47412', '127.0.0.1:47413']

const n = Number(process.argv[2])
const root = process.argv[3]
if ((n !== 1 && n !== 2 && n !== 3) || root === undefined) {
  console.error('usage: node server.ts <1|2|3> <root>')
  process.exit(2)
}
const dir = path.join(root, String(n))
fs.mkdirSync(dir, { recursive: true })

let stopServer: (() => void) | undefined
let stopping = false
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

interface Slot { room: string, hour: string, by: string | null, was: string | null }

const slots = await fero('slots', {
  server: true,
  methods: {
    // book({ room, hour, who, v }): takes the slot for `who` if the slot is still at version v.
    // The method cannot read the row (not built), so the client brings the version it read.
    async book (arg: { room: string, hour: string, who: string, v: string }, ctx: any) {
      try {
        const ack = await ctx.at.set({ room: arg.room, hour: arg.hour, by: arg.who, was: null }, { if: { version: arg.v } })
        return { ok: true, version: ack.version }
      } catch (e) {
        if (e instanceof FeroError && e.code === 'conflict') return { ok: false, current: (e as any).current ?? null }
        throw e
      }
    },
  },
}) as ServerOpened
const views = await fero('views', { server: true }) as ServerOpened

interface Entry { rec: { type: string }, value: unknown, partition: string, version: string }
fero.derive(slots, views, (e: Entry) => {
  const slot = e.partition
  if (e.rec.type === 'remove') {
    views.remove([`s:${slot}`], { from: e })
    return
  }
  const v = e.value as Slot | undefined
  if (v === undefined) return // a field write: the app never makes one
  views.set([`s:${slot}`], { by: v.by, v: e.version }, { from: e })
  // A field write to a row that does not exist yet is refused (absent-row), and a deriver cannot
  // read whether it exists, so every derived fact is a whole row of its own.
  views.set([`free:${v.room}:${v.hour}`], v.by === null ? 1 : 0, { from: e })
  if (v.by !== null) views.set([`my:${v.by}:${slot}`], 1, { from: e })
  if (v.was !== null && v.was !== v.by) views.remove([`my:${v.was}:${slot}`], { from: e })
  // The slot's history, one row a record, so a check can read the order the leader took.
  views.set([`h:${slot}:${e.version}`], { by: v.by, was: v.was }, { from: e })
}, { name: 'views' })
console.log('ready')

// Its groups, as it sees them: a line when one changes.
const seen = new Map<string, string>()
setInterval(() => {
  for (const g of server.health().groups) {
    if (g.name !== 'slots' && g.name !== 'views') continue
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

// Free slots per room, from this server's own copy of `slots`.
let rows: Record<string, Slot> = {}
const into = {}
Object.defineProperty(into, 'rows', { set: (v: Record<string, Slot>) => { rows = v }, enumerable: true })
;(slots.data as any).connect(into, 'rows')
let said = ''
setInterval(() => {
  const free: Record<string, number> = {}
  let held = 0
  for (const s of Object.values(rows)) {
    free[s.room] = (free[s.room] ?? 0) + (s.by === null ? 1 : 0)
    if (s.by !== null) held++
  }
  const line = `free ${Object.keys(free).sort().map((r) => `${r}=${free[r]}`).join(' ')} held ${held}`
  if (line !== said) {
    said = line
    console.log(line)
  }
}, 250)

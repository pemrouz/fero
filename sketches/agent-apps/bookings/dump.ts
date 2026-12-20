// Reads the end state: every slot row and every derived row, once the derived rows have caught up.
//
//   node dump.ts <out.json>
//
// "Caught up" means: every slot in `slots` has its `s:<slot>` row in `views` with the same holder.
// It writes { slots, views } to <out.json> and prints `dumped <slots> slots` (or `lagging` and the
// last picture, after 15 s).
import fs from 'node:fs'
import { fero } from '../../../server/index.ts'

const PROJECT = 'bookings'
const HOSTS = ['127.0.0.1:47411', '127.0.0.1:47412', '127.0.0.1:47413']
const outFile = process.argv[2]
if (outFile === undefined) { console.error('usage: node dump.ts <out.json>'); process.exit(2) }

const link = await fero.connect(PROJECT)
const slots = await fero('slots', { hosts: HOSTS })
const views = await fero('views', { hosts: HOSTS })
let s: Record<string, any> = {}
let v: Record<string, any> = {}
;(slots.data as any).connect((x: Record<string, any>) => { s = x })
;(views.data as any).connect((x: Record<string, any>) => { v = x })

const caughtUp = (): boolean => Object.keys(s).length > 0 && Object.entries(s).every(([k, row]) => v[`s:${k}`]?.by === row.by)
const end = Date.now() + 15000
let stable = 0
while (Date.now() < end) {
  await new Promise((ok) => { setTimeout(ok, 100) })
  stable = caughtUp() ? stable + 1 : 0
  if (stable >= 5) break // half a second caught up
}
fs.writeFileSync(outFile, JSON.stringify({ slots: s, views: v }, null, 1))
console.log(stable >= 5 ? `dumped ${Object.keys(s).length} slots` : 'lagging')
link.close()
process.exit(0)

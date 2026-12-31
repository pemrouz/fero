// What a slow loop holds, read by loop.test.ts in a process of its own: a row's loop not read
// while 200 commits come, each commit's row kept weakly as a callback on the row is handed it.
// Prints how many of the rows between the loop's first prev and its last entry are still held,
// and how many there are. Run with --expose-gc.
import assert from 'node:assert/strict'
import { settle, type Any } from './script.ts'
import { K, start } from './reading.ts'

const gc = globalThis.gc!
const { s, f } = await start()
s.put({ [K]: { n: 0 } })
const it = f.data[K].connect()[Symbol.asyncIterator]() as AsyncIterator<[unknown, Any]>
await it.next()
const rows: WeakRef<object>[] = []
const h = f.data[K].connect((v: object) => { rows.push(new WeakRef(v)) })
await h.ready
for (let i = 1; i <= 200; i++) s.put({ [K]: { n: i } })
await settle()
h.disconnect()
// A WeakRef holds its row until the turn it was made in ends.
await new Promise((ok) => setTimeout(ok, 0))
gc()
gc()
// The first is the picture's row, the turn's first prev; the last two the last entry's prev and row.
const between = rows.slice(1, -2)
const held = between.filter((r) => r.deref() !== undefined).length
const t = await it.next()
assert.deepEqual(t.value?.[1].diff.map((e: Any) => [e.prev, e.row]), [[{ n: 0 }, { n: 200 }]])
console.log(`${held} ${between.length}`)

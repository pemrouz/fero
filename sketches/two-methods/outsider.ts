// Asked after the results (FRAME.md, the last part): a writer that knows nothing of the shared row.
//   node outsider.ts <step|careful> [rooms] [author's file]
// In each room, other code stores a booking by a plain write while eight callers book times that
// meet it. A booking a method made after the other one
// was stored, and that meets it, is counted: the method looked before and wrote after.
import path from 'node:path'
import { type Parts, readVersionText } from '../../client/src/codec/version.ts'
import { cluster, sleep } from './cluster.ts'

const [variant = 'step', times = '300', file = ''] = process.argv.slice(2)
const c = await cluster({ port: 47300 + Math.floor(Math.random() * 300) * 3, app: 'rooms', resource: 'rooms', deep: true, variant, ...(file === '' ? {} : { from: path.join(import.meta.dirname, 'authors/adapt.ts'), env: { AUTHOR: path.resolve(file) } }) })
let said = 0, ok = 0, broken = 0
for (let i = 0; i < Number(times); i++) {
  const room = `x${i}`
  await c.data[room].note.set({ text: 'open' })
  const book = async (k: number): Promise<void> => {
    try { await c.data[room].book({ room, id: `b${k}-${i}`, from: 5, to: 15 }); ok++ } catch { said++ }
  }
  const all: any[] = [book(0), book(1)]
  const other = c.data[room][`bother-${i}`].set({ from: 0, to: 10 })
  for (let k = 2; k < 8; k++) all.push(book(k))
  await other
  await Promise.all(all)
  const id = Object.keys(await c.data[room].audit()).find((k) => k.startsWith('b') && !k.startsWith('bother'))
  const rows = id === undefined ? {} : await c.data[room].seen([id, `bother-${i}`])
  const mine: any = id === undefined ? undefined : ['', rows[id]]
  if (mine !== undefined) {
    const a = readVersionText(mine[1].version) as Parts, b = readVersionText(rows[`bother-${i}`].version) as Parts
    if (a.epoch > b.epoch || (a.epoch === b.epoch && a.seq > b.seq)) broken++
  }
}
console.log(JSON.stringify({ variant, file, rooms: Number(times), ok, refused: said, broken }))
await Promise.race([c.stop(), sleep(3000)])
process.exit(0)

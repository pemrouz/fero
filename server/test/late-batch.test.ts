// A deriver stopped under load on a real server (server/DESIGN.md 2.7): each group's kernel thread
// gathers by itself, so a batch gathered before the `stop()` may come many turns after it. It is
// dropped, and the server goes on. One server a process, so this file is its own.
import { after, test } from 'node:test'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { fero, op, type ServerOpened } from '../index.ts'
import { port } from './real.ts'

const scratch = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-late-batch-'))
// Inside the scratch folder, so its store (beside the dir, HEAL 2.3) goes with the folder.
const dir = path.join(scratch, 'dir')
fs.mkdirSync(dir)
let server: Awaited<ReturnType<typeof fero.server>> | undefined
let link: Awaited<ReturnType<typeof fero.connect>> | undefined
after(() => {
  try { link?.close() } catch { /* none */ }
  try { server?.stop() } catch { /* none */ }
  fs.rmSync(scratch, { recursive: true, force: true })
})

test('derivers stopped and started again while writes come leave the server running', { timeout: 60_000 }, async () => {
  const host = `127.0.0.1:${await port()}`
  server = await fero.server({ project: 'late-batch', hosts: [host], me: 0, dir })
  const events = await fero('events', { server: true, rows: false }) as ServerOpened
  const sums = await fero('sums', { server: true }) as ServerOpened
  const seen = await fero('seen', { server: true }) as ServerOpened
  fero.derive(events, sums, (e: { partition: string }) => { void sums.set([e.partition], op.incr(1), { from: e }) }, { name: 'sums' })
  link = await fero.connect('late-batch')
  const sent = await fero('events', { hosts: host })

  // What the server's own turn throws is no promise's: the runner fails this test with it.
  const end = Date.now() + 3_000
  const restarts = Array.from({ length: 8 }, async (_, i) => {
    while (Date.now() < end) {
      const d = fero.derive(sums, seen, () => {}, { name: `seen-${i}` })
      await new Promise((ok) => { setTimeout(ok, 20 + 5 * i) })
      await d.stop()
    }
  })
  // Few writes at a time, so the groups' threads wake the main thread in many small turns.
  while (Date.now() < end) {
    await Promise.all(Array.from({ length: 5 }, (_, i) => sent.set([`k${i}`], 1)))
    await new Promise((ok) => { setTimeout(ok, 1) })
  }
  await Promise.all(restarts)
})

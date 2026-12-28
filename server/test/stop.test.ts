// A stop with app work in flight (spec/SHELL.md 2.12), at a real server over the addon, one a
// process, so this file of its own. `close()` of a client's link ends what is in flight on it
// (client/DESIGN.md 2.2, "The handle"); a server's own handles write through a client step object
// too, on the line, and no step runs after `stop()`.
import { after, test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { fero, type ServerOpened } from '../index.ts'
import type { Ctx } from '../run.ts'
import { port, until } from './real.ts'

const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-stop-'))
let server: Awaited<ReturnType<typeof fero.server>> | undefined
let link: Awaited<ReturnType<typeof fero.connect>> | undefined
after(() => {
  try { link?.close() } catch { /* none */ }
  try { server?.stop() } catch { /* stopped */ }
  fs.rmSync(dir, { recursive: true, force: true })
})

test('stop() leaves nothing waiting for ever: a write in flight on the server\'s own handle, one made after, and an open, each end `destroyed`', { timeout: 60_000 }, async () => {
  server = await fero.server({ project: 'stop-test', hosts: [`127.0.0.1:${await port()}`], me: 0, dir })
  const orders = await fero('orders', { server: true }) as ServerOpened
  await orders.set(['k'], 1)
  const ends: string[] = []
  const told = (what: string, p: PromiseLike<unknown>): void => { p.then(() => ends.push(`${what}: done`), (e: { code?: string }) => ends.push(`${what}: ${e.code}`)) }
  told('in flight', orders.set(['k'], 2))
  told('opening', fero('bills', { server: true }))
  server.stop()
  told('after', orders.set(['k'], 3))
  await new Promise((ok) => { setTimeout(ok, 1_000) })
  assert.deepEqual(ends.sort(), ['after: destroyed', 'in flight: destroyed', 'opening: destroyed'])
})

test('stop() ends a handler\'s writes in flight too, on its own group\'s row and on the other\'s, so what the handler does after them runs', { timeout: 60_000 }, async () => {
  const host = `127.0.0.1:${await port()}`
  const s = server = await fero.server({ project: 'stop-test', hosts: [host], me: 0, dir: fs.mkdtempSync(path.join(dir, 'd-')) })
  const ends: string[] = []
  const told = (what: string, p: PromiseLike<unknown>): Promise<unknown> => Promise.resolve(p).then(() => ends.push(`${what}: done`), (e: { code?: string }) => ends.push(`${what}: ${e.code}`))
  await fero('orders', { server: true, methods: {
    async save(_: unknown, ctx: Ctx) {
      const rows = ctx.data as unknown as Record<string, { set(v: unknown): PromiseLike<unknown> }>
      // Of eight rows some are of each group.
      const all = Array.from({ length: 8 }, (_x, k) => told('in flight', rows[`p${k}`]!.set(1)))
      s.stop()
      await Promise.all(all)
      ends.push('cleaned up')
    },
  } })
  link = await fero.connect('stop-test')
  const orders = await fero('orders', { hosts: host })
  told('call', (orders.data as unknown as { k: { save(): PromiseLike<unknown> } }).k.save())
  await new Promise((ok) => { setTimeout(ok, 1_000) })
  link.close()
  assert.deepEqual(ends.filter((e) => !e.startsWith('call')), [...Array<string>(8).fill('in flight: destroyed'), 'cleaned up'])
})

test('a deriver\'s stop() after its server\'s resolves, and no fault is told as its own (server/derive/DESIGN.md 2.1)', { timeout: 60_000 }, async (t) => {
  const s = server = await fero.server({ project: 'stop-test', hosts: [`127.0.0.1:${await port()}`], me: 0, dir: fs.mkdtempSync(path.join(dir, 'd-')) })
  const orders = await fero('orders', { server: true }) as ServerOpened
  const totals = await fero('totals', { server: true }) as ServerOpened
  let ran = 0
  const run = fero.derive(orders, totals, () => { ran++ }, { name: 'by-k' })
  await orders.set(['k'], 1)
  await until('the record ran', () => ran > 0)
  const said = t.mock.method(console, 'error', () => {})
  s.stop()
  await run.stop()
  assert.deepEqual(said.mock.calls.map((c) => c.arguments), [])
})

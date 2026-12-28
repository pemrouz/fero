// A stop with app work in flight (spec/SHELL.md 2.12), at a real server over the addon, one a
// process, so this file of its own. A server's own handles write through a client step object, on
// the line, and no step runs after the stop.
import { after, test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { fero, type ServerOpened } from '../index.ts'
import type { Ctx } from '../run.ts'
import { stopShell } from '../shell.ts'
import { endAll, port, until } from './real.ts'

const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-stop-'))
/** A server's own keys: one host, and a dir of its own. */
const own = (host: string): Record<string, unknown> => ({ server: true, project: 'stop-test', hosts: [host], me: 0, dir: fs.mkdtempSync(path.join(dir, 'd-')) })
after(() => {
  endAll()
  fs.rmSync(dir, { recursive: true, force: true })
})

test('a stop leaves nothing waiting for ever: a write in flight on the server\'s own handle, one made after, and an open, each end `destroyed`', { timeout: 60_000 }, async () => {
  const orders = await fero('orders', own(`127.0.0.1:${await port()}`)) as ServerOpened
  await orders.set(['k'], 1)
  const ends: string[] = []
  const told = (what: string, p: PromiseLike<unknown>): void => { p.then(() => ends.push(`${what}: done`), (e: { code?: string }) => ends.push(`${what}: ${e.code}`)) }
  told('in flight', orders.set(['k'], 2))
  told('opening', fero('bills', { server: true }))
  stopShell()
  told('after', orders.set(['k'], 3))
  await new Promise((ok) => { setTimeout(ok, 1_000) })
  assert.deepEqual(ends.sort(), ['after: destroyed', 'in flight: destroyed', 'opening: destroyed'])
})

test('a stop ends a handler\'s writes in flight too, on its own group\'s row and on the other\'s, so what the handler does after them runs', { timeout: 60_000 }, async () => {
  const host = `127.0.0.1:${await port()}`
  const ends: string[] = []
  const told = (what: string, p: PromiseLike<unknown>): Promise<unknown> => Promise.resolve(p).then(() => ends.push(`${what}: done`), (e: { code?: string }) => ends.push(`${what}: ${e.code}`))
  await fero('orders', { ...own(host), methods: {
    async save(_: unknown, ctx: Ctx) {
      const rows = ctx.data as unknown as Record<string, { set(v: unknown): PromiseLike<unknown> }>
      // Of eight rows some are of each group.
      const all = Array.from({ length: 8 }, (_x, k) => told('in flight', rows[`p${k}`]!.set(1)))
      stopShell()
      await Promise.all(all)
      ends.push('cleaned up')
    },
  } })
  const orders = await fero('orders', { hosts: host, project: 'stop-test' })
  told('call', (orders.data as unknown as { k: { save(): PromiseLike<unknown> } }).k.save())
  await new Promise((ok) => { setTimeout(ok, 1_000) })
  endAll()
  assert.deepEqual(ends.filter((e) => !e.startsWith('call')), [...Array<string>(8).fill('in flight: destroyed'), 'cleaned up'])
})

test('a deriver\'s stop() after its server\'s resolves, and no fault is told as its own (server/derive/DESIGN.md 2.1)', { timeout: 60_000 }, async (t) => {
  const orders = await fero('orders', own(`127.0.0.1:${await port()}`)) as ServerOpened
  const totals = await fero('totals', { server: true }) as ServerOpened
  let ran = 0
  const run = fero.derive(orders, totals, () => { ran++ }, { name: 'by-k' })
  await orders.set(['k'], 1)
  await until('the record ran', () => ran > 0)
  const said = t.mock.method(console, 'error', () => {})
  stopShell()
  await run.stop()
  assert.deepEqual(said.mock.calls.map((c) => c.arguments), [])
})

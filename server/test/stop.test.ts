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
import { port } from './real.ts'

const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-stop-'))
let server: Awaited<ReturnType<typeof fero.server>> | undefined
after(() => {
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

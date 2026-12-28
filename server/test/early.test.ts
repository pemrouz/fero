// An open that comes too early (spec/HEAL.md 2.13), at a real server over loopback: a client with
// `hosts` whose check comes before the app's open is answered `retry`, and its open resolves once
// the app opens the name; a name the app opened and closed in this life is `wrong-cluster`; and
// with two `hosts` addresses, one that holds the name and never opens it, the open resolves at the
// other. One server in this process, over the addon (one a process, so this file of its own), in
// two lives on one dir so the second's journal holds the names; the other address is a child's.
import { after, test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { fero, type ServerOpened, type Spawned } from '../index.ts'
import { port, until } from './real.ts'

const PROJECT = 'early-test'
const scratch = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-early-'))
const dir = path.join(scratch, 'a')
fs.mkdirSync(dir)
type Server = Awaited<ReturnType<typeof fero.server>>
let server: Server | undefined
let link: Awaited<ReturnType<typeof fero.connect>> | undefined
let child: Spawned | undefined
after(async () => {
  try { link?.close() } catch { /* none */ }
  try { server?.stop() } catch { /* none */ }
  if (child !== undefined) await child.stop()
  fs.rmSync(scratch, { recursive: true, force: true })
})

/** Whether `p` is still waiting after `ms`. */
const waits = async (p: Promise<unknown>, ms: number): Promise<boolean> => {
  let done = false
  p.then(() => { done = true }, () => { done = true })
  await new Promise((ok) => { setTimeout(ok, ms) })
  return !done
}

let host = ''

test('a second life\'s journal holds the names the first wrote', { timeout: 60_000 }, async () => {
  host = `127.0.0.1:${await port()}`
  const first = await fero.server({ project: PROJECT, hosts: [host], me: 0, dir })
  server = first
  for (const name of ['orders', 'items', 'later']) {
    const r = await fero(name, { server: true }) as ServerOpened
    await r.set(['k'], 1)
  }
  first.stop()
  server = await fero.server({ project: PROJECT, hosts: [host], me: 0, dir })
  link = await fero.connect(PROJECT)
})

test('a check before the app\'s open is answered retry, and the open resolves once the app opens the name', { timeout: 60_000 }, async () => {
  const opening = fero('orders', { hosts: host })
  assert.ok(await waits(opening, 600), 'the open waits on the app\'s')
  await fero('orders', { server: true })
  const orders = await opening
  assert.equal(typeof (await orders.set(['k2'], 2)).version, 'string', 'a write through it')
})

test('a name the app opened and closed in this life is wrong-cluster', { timeout: 60_000 }, async () => {
  const items = await fero('items', { server: true }) as ServerOpened
  assert.equal(await items.destroy(), true, 'the last handle closes the name')
  await assert.rejects(fero('items', { hosts: host }), (e: unknown) => (e as { code?: string }).code === 'wrong-cluster')
})

test('with two hosts, one holding the name and never opening it, the open resolves at the other', { timeout: 60_000 }, async () => {
  const other = `127.0.0.1:${await port()}`
  const otherDir = path.join(scratch, 'b')
  fs.mkdirSync(otherDir)
  const file = path.join(scratch, 'other.ts')
  fs.writeFileSync(file, `import { fero } from ${JSON.stringify(path.join(import.meta.dirname, '..', 'index.ts'))}
await fero.server({ project: ${JSON.stringify(PROJECT)}, hosts: [${JSON.stringify(other)}], me: 0, dir: ${JSON.stringify(otherDir)} })
await fero('later', { server: true })
console.log('open')
setInterval(() => {}, 1000)
`)
  const c = fero.spawn(file)
  child = c
  await until('the other server opens the name', () => c.out.includes('open'), 30_000)
  const later = await fero('later', { hosts: [host, other] })
  assert.equal(typeof (await later.set(['k3'], 3)).version, 'string', 'a write through the other server')
})

test('writes made in one turn to a server started again, before its app opens the name, all wait and land', { timeout: 60_000 }, async () => {
  const orders = await fero('orders', { hosts: host })
  server?.stop()
  server = await fero.server({ project: PROJECT, hosts: [host], me: 0, dir })
  // Only the first of them carries the resource's check on the new link (client DESIGN 2.2).
  const writes = Promise.allSettled([1, 2, 3].map((n) => orders.set([`turn-${n}`], n)))
  await waits(writes, 600)
  await fero('orders', { server: true })
  const ends = (await writes).map((w) => (w.status === 'fulfilled' ? 'done' : (w.reason as { code?: string }).code))
  assert.deepEqual(ends, ['done', 'done', 'done'])
})

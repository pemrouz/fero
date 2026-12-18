// A live client in a process of its own talking to a real server over loopback (spec/SHELL.md
// 2.12, "As built at H9", picks 3 and 5): `startClient`, the client's open through the package's
// entry, a write answered `done`, its row seen through `connect`, and call 4 read by `health()`
// with the resource named. One server of one host in this process, over the addon (one a
// process, so this file of its own); the client is the same process's, on a socket.
import { after, test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import net from 'node:net'
import { spawnSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'
import { fero, health, startClient, startShell, stopClient, stopShell, type ServerOpened } from '../index.ts'

const repo = fileURLToPath(new URL('../../', import.meta.url))
if (process.env['FERO_ADDON'] === undefined) {
  const built = spawnSync('cargo', ['build', '-q', '--release', '-p', 'node'], { cwd: repo, stdio: 'inherit' })
  if (built.status !== 0) throw new Error('live test: cargo build -p node failed')
}

const port = (): Promise<number> => new Promise((ok, no) => {
  const s = net.createServer()
  s.once('error', no)
  s.listen(0, '127.0.0.1', () => {
    const a = s.address()
    s.close(() => { ok(typeof a === 'object' && a !== null ? a.port : 0) })
  })
})
const until = async (what: string, f: () => boolean, ms = 20_000): Promise<void> => {
  const end = Date.now() + ms
  while (!f()) {
    if (Date.now() > end) throw new Error(`live test: ${what}: not within ${ms} ms`)
    await new Promise((ok) => { setTimeout(ok, 5) })
  }
}

const scratch = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-live-'))
after(() => {
  try { stopClient() } catch { /* none */ }
  try { stopShell() } catch { /* none */ }
  fs.rmSync(scratch, { recursive: true, force: true })
})

interface Lens { connect(fn: (value: unknown) => void): unknown }

test('a live client on a socket opens, writes and reads a real server\'s resource; health() names its groups', { timeout: 60_000 }, async () => {
  const host = `127.0.0.1:${await port()}`
  startShell({ project: 'live-test', hosts: [host], me: 0, dir: scratch })
  const served = await fero('orders', { server: true }) as ServerOpened
  await until('both groups led here', () => health().groups.filter((g) => g.name === 'orders' && g.role === 'leads' && g.leader === 1).length === 2)
  const h = health()
  assert.ok(h.durable !== null, 'the journal\'s durable mark')
  assert.deepEqual(h.groups.filter((g) => g.name === 'orders').map((g) => g.group).sort(), [0, 1], 'both groups of orders, named')
  assert.ok(h.groups.every((g) => /^[0-9a-f]{32}$/.test(g.id)), 'each id in hex')

  startClient('live-test')
  const orders = await fero('orders', { hosts: host })
  let rows: unknown = null
  ;(orders.data as Lens).connect((v) => { rows = v })
  await orders.set(['k1'], 41)
  await orders.set(['k2'], { qty: 2 })
  await until('the rows seen through connect', () => JSON.stringify(rows) === JSON.stringify({ k1: 41, k2: { qty: 2 } }))
  // The server's own view agrees.
  const seen: unknown[] = []
  const obj = {}
  Object.defineProperty(obj, 'v', { set: (x: unknown) => { seen.push(JSON.parse(JSON.stringify(x))) }, enumerable: true })
  ;(served.data as unknown as { connect(o: object, k: string): void }).connect(obj, 'v')
  await until('the server\'s view', () => JSON.stringify(seen.at(-1)) === JSON.stringify({ k1: 41, k2: { qty: 2 } }))
  stopClient()
  stopShell()
})

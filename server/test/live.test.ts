// A live client in a process of its own talking to a real server over loopback (spec/SHELL.md
// 2.12, "As built at H9", picks 3 and 5): `fero.connect`, the client's open through the package's
// entry, a write answered `done`, its row seen through `connect`, and call 4 read by `server.health()`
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
import { fero, type ServerOpened } from '../index.ts'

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
  try { link?.close() } catch { /* none */ }
  try { server?.stop() } catch { /* none */ }
  fs.rmSync(scratch, { recursive: true, force: true })
})

type Server = Awaited<ReturnType<typeof fero.server>>
let server: Server | undefined
let link: Awaited<ReturnType<typeof fero.connect>> | undefined

interface Lens { connect(fn: (value: unknown) => void): unknown }

test('fero.server on a dir that does not exist rejects config, the system\'s words in its message (V5-61)', { timeout: 30_000 }, async () => {
  const host = `127.0.0.1:${await port()}`
  await assert.rejects(
    fero.server({ project: 'live-test', hosts: [host], me: 0, dir: path.join(scratch, 'no', 'such', 'dir') }),
    (e: unknown) => e instanceof Error && (e as { code?: string }).code === 'config' && /the server did not start: .*No such file or directory/.test(e.message),
  )
})

test('a live client on a socket opens, writes and reads a real server\'s resource; server.health() names its groups', { timeout: 60_000 }, async () => {
  const host = `127.0.0.1:${await port()}`
  const s = await fero.server({ project: 'live-test', hosts: [host], me: 0, dir: scratch })
  server = s
  const served = await fero('orders', { server: true }) as ServerOpened
  await until('both groups led here', () => s.health().groups.filter((g) => g.name === 'orders' && g.role === 'leads' && g.leader === 1).length === 2)
  const h = s.health()
  assert.ok(h.durable !== null, 'the journal\'s durable mark')
  assert.deepEqual(h.groups.filter((g) => g.name === 'orders').map((g) => g.group).sort(), [0, 1], 'both groups of orders, named')
  assert.ok(h.groups.every((g) => /^[0-9a-f]{32}$/.test(g.id)), 'each id in hex')

  const l = await fero.connect('live-test')
  link = l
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
  // A second start or link is refused while these run, as built (rejected, not thrown).
  await assert.rejects(fero.server({ project: 'live-test', hosts: [host], me: 0, dir: scratch }), /already started/)
  await assert.rejects(fero.connect('live-test'), /already runs/)
  // The process's keys, kept by the real entries (config-cascade.3; spec/SURFACE.md 5.7, A1's
  // review, fix 3): another dir or project is config naming both, before any start, and the
  // refusals above left the running server's and client's keys in place.
  const config = (re: RegExp) => (e: unknown): boolean => e instanceof Error && (e as { code?: string }).code === 'config' && re.test(e.message)
  await assert.rejects(fero.server({ project: 'live-test', hosts: [host], me: 0, dir: path.join(scratch, 'other') }), config(/dir ".*other", while this process runs with dir/))
  await assert.rejects(fero.connect('other'), config(/project "other", while this process runs with project "live-test"/))
  l.close()
  l.close()
  s.stop()
  assert.throws(() => s.stop(), /no server runs/, 'stop twice throws, as stopShell did')
  assert.throws(() => s.health(), /no server runs/, 'health after stop throws')
  // Stopped and closed, nothing is kept: another project links (and the next test starts a
  // server on another dir).
  const other = await fero.connect('other')
  other.close()
})

test('a stale handle never touches the server or link that came after it', { timeout: 60_000 }, async () => {
  // Another dir than the first test's server ran with: its stop dropped its keys (config-cascade.3).
  const dir = fs.mkdtempSync(path.join(scratch, 'again-'))
  const host = `127.0.0.1:${await port()}`
  const a = await fero.server({ project: 'live-test', hosts: [host], me: 0, dir })
  a.stop()
  const b = await fero.server({ project: 'live-test', hosts: [host], me: 0, dir })
  server = b
  assert.throws(() => a.stop(), /no server runs/)
  assert.throws(() => a.health(), /no server runs/)
  assert.ok(Array.isArray(b.health().groups), 'the new server still answers')
  const x = await fero.connect('live-test')
  x.close()
  const y = await fero.connect('live-test')
  link = y
  x.close()
  await assert.rejects(fero.connect('live-test'), /already runs/, 'the old handle\'s close left the new link running')
  y.close()
  b.stop()
})

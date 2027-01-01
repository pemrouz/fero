// A store that outlives its servers' folders (spec/HEAL.md 2.3, "Wired"), where each server has a
// folder of its own: the table waits for its data, and the line and health name the store's file.
// With that file deleted the table is made new.
import { after, test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { fero, type Spawned } from '../index.ts'
import { port, until } from './real.ts'

for (const k of ['FERO_HOSTS', 'FERO_PROJECT', 'FERO_RENDEZVOUS', 'FERO_RUN']) Reflect.deleteProperty(process.env, k)
const scratch = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-waiting-'))
after(() => { fs.rmSync(scratch, { recursive: true, force: true }) })

/** A server that opens `orders`, and says what it waits for and when it leads it. */
const SERVER = path.join(scratch, 'server.ts')
fs.writeFileSync(SERVER, `import { fero } from ${JSON.stringify(path.join(import.meta.dirname, '..', 'index.ts'))}
import { health } from ${JSON.stringify(path.join(import.meta.dirname, '..', 'shell.ts'))}
const [dir, ...hosts] = process.argv.slice(2)
let said = ''
setInterval(() => {
  const { waits = [], groups = [] } = health() ?? {}
  const now = groups.some((g) => g.name === 'orders' && g.role === 'leads') ? 'leads' : 'waits ' + JSON.stringify(waits.filter((w) => w.name === 'orders'))
  if (now !== said) console.log(said = now)
}, 50)
await fero('orders', { server: true, project: 'waiting-test', hosts, me: 0, dir })
`)

test('a server\'s folder gone and the store kept, orders waits for its data and names the store\'s file; that gone too, orders is new', { timeout: 120_000 }, async () => {
  // The second server never starts.
  const hosts = await Promise.all([0, 1].map(async () => `127.0.0.1:${await port()}`))
  const dir = path.join(scratch, 'm0')
  const start = (): Spawned => {
    fs.mkdirSync(dir)
    return fero.spawn(SERVER, [dir, ...hosts])
  }
  const first = start()
  await until('orders', () => first.out.includes('leads'))
  assert.equal(await first.stop(), 0)

  fs.rmSync(dir, { recursive: true })
  const again = start()
  const waits = (): { state: string, file: string, line: string }[] => JSON.parse((again.out.split('\n').filter((l) => l.startsWith('waits ')).at(-1) ?? 'waits []').slice(6)) as never
  await until('orders to wait', () => waits().length === 1, 30_000)
  const [{ state, file, line } = { state: '', file: '', line: '' }] = waits()
  assert.deepEqual([state, path.dirname(file), fs.existsSync(file)], ['waits for a holder', path.join(scratch, 'objects'), true])
  assert.match(line, /orders is waiting for its data\./)
  assert.ok(line.includes(`delete ${file}, and start again`), line)
  assert.ok(!again.out.includes('leads'))
  await again.stop()

  for (const gone of [dir, file]) fs.rmSync(gone, { recursive: true })
  const fresh = start()
  await until('orders is new', () => fresh.out.includes('leads'))
  assert.equal(await fresh.stop(), 0)
})

// A deriver with `rows: true` on a real server (server/derive/DESIGN.md 2.10): a child process that
// is killed and started again over its folder, with more of the source's log on its disk than
// memory keeps (`RING_CAP`), so its rows come from the log read below the ring too.
import { after, test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { fero, type Spawned } from '../index.ts'
import { draws } from '../../client/test/script.ts'
import { endAll, ownDir, port, until } from './real.ts'

const scratch = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-derive-rows-'))
after(() => { endAll(); fs.rmSync(scratch, { recursive: true, force: true }) })

// `seen` has a row for each record of `stock`: its row after and before it. `counts` is a deriver
// that reads `e.value` alone, and `clicks` a stream.
const SERVER = path.join(scratch, 'server.ts')
fs.writeFileSync(SERVER, `import { fero } from ${JSON.stringify(path.join(import.meta.dirname, '..', 'index.ts'))}
const [dir, host] = process.argv.slice(2)
console.error = (line) => { console.log(line) }
const at = { server: true, project: 'rows-test', hosts: [host], me: 0, dir }
const stock = await fero('stock', at), seen = await fero('seen', at), plain = await fero('plain', at)
const clicks = await fero('clicks', { ...at, rows: false })
fero.derive(stock, seen, (e, { row, prev }) => {
  void seen.set([e.partition + ' ' + e.version], { row: row?.n ?? null, prev: prev?.n ?? null, runs: 1 }, { from: e })
}, { rows: true })
fero.derive(stock, plain, (e) => { if (e.value) void plain.set([e.partition], 1, { from: e }) })
try { fero.derive(clicks, seen, () => undefined, { name: 'clicks', rows: true }) } catch (e) { console.log(e.code + ': ' + e.message) }
console.log('up')
`)

type Any = any

test('a deriver gives each record with its row after and before it, across a kill and a log longer than memory keeps', { timeout: 120_000 }, async () => {
  const host = `127.0.0.1:${await port()}`, dir = ownDir(scratch)
  const start = (): Spawned => fero.spawn(SERVER, [dir, host])
  let server = start()
  await until('the server', () => server.out.includes('up'))
  try {
    const at = { project: 'rows-test', hosts: [host] }
    const stock = await fero('stock', at) as Any, seen = await fero('seen', { ...at, hold: 'all' }) as Any
    const draw = draws(5)
    const now = new Map<string, number | null>()
    const want = new Map<string, unknown>()
    const pad = 'x'.repeat(400_000)
    const write = async (n: number): Promise<void> => {
      const k = `k${draw(3)}`
      const prev = now.get(k) ?? null
      const kind = prev === null ? 0 : draw(4)
      const ack = kind === 0 ? await stock.at(k).set({ n, pad }) : kind < 3 ? await stock.at(k).n.set(n) : await stock.at(k).remove()
      const row = kind === 3 ? null : n
      now.set(k, row)
      want.set(`${k} ${ack.version}`, { row, prev, runs: 1 })
    }
    const all = async (): Promise<void> => {
      await until('every record', async () => Object.keys(await seen.data.get() ?? {}).length === want.size)
      assert.deepEqual(await seen.data.get(), Object.fromEntries(want))
    }
    for (let n = 1; n <= 120; n++) await write(n)
    await all()
    server.child.kill('SIGKILL')
    await server.exited
    const before = server.out
    server = start()
    await until('the server again', () => server.out.includes('up'))
    for (let n = 121; n <= 150; n++) await write(n)
    await all()
    // What a deriver without rows misses is said once, with its place in the app's code.
    const said = before.split('\n').filter((l) => l.includes('read e.value of a write to a part of a row of stock'))
    assert.equal(said.length, 1, before)
    assert.match(said[0] as string, /the deriver plain .*server\.ts:\d+:\d+\. Give derive\(\) \{ rows: true \}/)
    assert.match(server.out, /^no-rows: /m)
  } finally {
    server.child.kill('SIGKILL')
  }
})

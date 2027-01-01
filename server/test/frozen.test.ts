// A server that is frozen, not dead (client DESIGN 2.4, "A server that says nothing"): its system
// still takes and keeps every link, and an app that was on it goes on with the others. Three servers
// of one project, each with a folder of its own: servers of one folder wait for the one that has the
// table while its process lives (spec/DISK.md 2.2).
import { after, test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { fero, type Spawned } from '../index.ts'
import { endAll, port, until } from './real.ts'

// What this machine's variables say is no part of this test.
for (const k of ['FERO_HOSTS', 'FERO_PROJECT', 'FERO_RENDEZVOUS', 'FERO_RUN']) Reflect.deleteProperty(process.env, k)
const scratch = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-frozen-'))
after(() => { fs.rmSync(scratch, { recursive: true, force: true }) })

/** A server: `orders` opened with `server: true`, then each 50 ms how many of its groups it leads, and the fewest voters of one. */
const SERVER = path.join(scratch, 'server.ts')
fs.writeFileSync(SERVER, `import { fero } from ${JSON.stringify(path.join(import.meta.dirname, '..', 'index.ts'))}
import { health } from ${JSON.stringify(path.join(import.meta.dirname, '..', 'shell.ts'))}
const [dir, me, ...hosts] = process.argv.slice(2)
await fero('orders', { server: true, project: 'frozen-test', hosts, me: Number(me), dir })
setInterval(() => {
  const groups = health().groups.filter((g) => g.name === 'orders')
  console.log('leads ' + groups.filter((g) => g.role === 'leads').length + ' ' + Math.min(...groups.map((g) => g.voters)))
}, 50)
`)

test('three servers, the leader frozen: an app that wrote to it goes on with the others, and nothing it was told is lost (link-pings.5)', { timeout: 120_000 }, async () => {
  const hosts = await Promise.all([0, 1, 2].map(async () => `127.0.0.1:${await port()}`))
  const servers: Spawned[] = [0, 1, 2].map((me) => {
    const dir = path.join(scratch, `m${me}`)
    fs.mkdirSync(dir)
    return fero.spawn(SERVER, [dir, String(me), ...hosts])
  })
  const leads = (s: Spawned): number[] => (s.out.split('\n').filter((l) => l.startsWith('leads ')).at(-1) ?? '').split(' ').slice(1).map(Number)
  const read: number[] = []
  let frozen: Spawned | undefined
  let over = false
  try {
    await until('three voters in each group', () => servers.every((s) => leads(s)[1] === 3), 60_000)
    const orders = await fero('orders', { hosts, project: 'frozen-test' }) as unknown as { data: { beat: { set(n: number): Promise<unknown>, get(o: object): Promise<number> } }, close(): Promise<boolean> }
    // One row written again and again, and read fresh after each.
    const app = (async () => {
      for (let n = 1; !over; n++) {
        await orders.data.beat.set(n)
        read.push(await orders.data.beat.get({ fresh: true }))
        await new Promise((r) => setTimeout(r, 50))
      }
    })()
    await until('it writes', () => read.length > 3)
    frozen = servers.reduce((a, b) => ((leads(b)[0] ?? 0) > (leads(a)[0] ?? 0) ? b : a))
    process.kill(frozen.pid, 'SIGSTOP')
    // What was on its way is told by then.
    await new Promise((r) => setTimeout(r, 500))
    const at = read.length
    await until('it goes on', () => read.length > at + 20)
    process.kill(frozen.pid, 'SIGCONT')
    const back = read.length
    await until('and with it thawed', () => read.length > back + 20)
    over = true
    await app
    assert.deepEqual(read, read.map((_, i) => i + 1), 'each write is read back, once each')
    await orders.close()
  } finally {
    over = true
    if (frozen?.pid !== undefined) process.kill(frozen.pid, 'SIGCONT')
    endAll()
    await Promise.all(servers.map((s) => s.stop()))
  }
})

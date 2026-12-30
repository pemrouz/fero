// Growth from one voter in a running project (spec/HEAL.md 2.4): three servers of one project, each
// a child process of its own (one server a process), started one at a time, each opening `orders`
// with `server: true`. The first founds it alone and leads both groups at one voter; a write is
// answered then. As the second and the third come, each group's leader adds them as learners and
// promotes them, so every group ends with three voters on each server, as call 4 shows them; and
// the write answered before the second came is still read after the third.
import { after, test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { fero, type Spawned } from '../index.ts'
import { endAll, port, until } from './real.ts'

// What this machine's variables say is no part of this test.
for (const k of ['FERO_HOSTS', 'FERO_PROJECT', 'FERO_RENDEZVOUS', 'FERO_RUN']) Reflect.deleteProperty(process.env, k)
const scratch = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-grow-'))
after(() => { fs.rmSync(scratch, { recursive: true, force: true }) })

/** A server: `orders` opened with `server: true`, then each 50 ms a line of call 4's group rows. */
const SERVER = path.join(scratch, 'server.ts')
fs.writeFileSync(SERVER, `import { fero } from ${JSON.stringify(path.join(import.meta.dirname, '..', 'index.ts'))}
import { health } from ${JSON.stringify(path.join(import.meta.dirname, '..', 'shell.ts'))}
const [dir, me, ...hosts] = process.argv.slice(2)
await fero('orders', { server: true, project: 'grow-test', hosts, me: Number(me), dir })
setInterval(() => {
  const rows = health().groups.filter((g) => g.name === 'orders').map((g) => [g.group, g.role, g.voters, g.learners])
  console.log('health ' + JSON.stringify(rows))
}, 50)
`)

/** The last group rows a server printed: group, role, voters and learners, by group. */
const rows = (s: Spawned): [number, string, number, number][] => {
  const line = s.out.split('\n').filter((l) => l.startsWith('health ')).at(-1)
  const all = line === undefined ? [] : JSON.parse(line.slice(7)) as [number, string, number, number][]
  return all.sort((a, b) => a[0] - b[0])
}

test('three servers started one at a time grow each group of orders to three voters, and a write answered at one voter is read after', { timeout: 180_000 }, async () => {
  // Three dirs side by side share the store beside them (spec/HEAL.md 2.3).
  const base = fs.mkdtempSync(path.join(scratch, 'd-'))
  const hosts = await Promise.all([0, 1, 2].map(async () => `127.0.0.1:${await port()}`))
  const servers: Spawned[] = []
  const start = (me: number): void => {
    const dir = path.join(base, `m${me}`)
    fs.mkdirSync(dir)
    servers.push(fero.spawn(SERVER, [dir, String(me), ...hosts]))
  }
  try {
    start(0)
    await until('server 0 leads both groups at one voter', () => {
      const r = rows(servers[0] as Spawned)
      return r.length === 2 && r.every((g) => g[1] === 'leads' && g[2] === 1 && g[3] === 0)
    }, 60_000)
    const orders = await fero('orders', { hosts, project: 'grow-test' })
    await orders.set(['early'], { n: 1 })

    for (const me of [1, 2]) {
      start(me)
      await until(`server ${me} holds both groups as a voter`, () => rows(servers[me] as Spawned).filter((g) => g[2] === me + 1 && g[3] === 0).length === 2, 60_000)
    }
    await until('every group of orders has three voters on each server', () =>
      servers.every((s) => {
        const r = rows(s)
        return r.length === 2 && r.every((g) => g[2] === 3 && g[3] === 0)
      }), 60_000)
    for (const s of servers) assert.equal(rows(s).filter((g) => g[1] === 'leads').length <= 2, true)
    assert.equal(servers.flatMap(rows).filter((g) => g[1] === 'leads').length, 2, 'one leader for each group')

    await orders.close()
    const again = await fero('orders', { hosts, project: 'grow-test' }) as unknown as { data: { early: { get(): Promise<unknown> } }, close(): Promise<boolean> }
    assert.deepEqual(await again.data.early.get(), { n: 1 }, 'the early write, read after the third came')
    await again.close()
  } finally {
    endAll()
    await Promise.all(servers.map((s) => s.stop()))
  }
})

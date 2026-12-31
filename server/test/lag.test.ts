// Never behind what a handler was told (`positions.2`; spec/METHODS.md pick 7, "A real server"):
// three servers of one project, each a child process. A root method runs on one that leads
// neither group, so each write it makes is an own ask to another server, and its own copy may lag
// the answer. Each write is read back at once, and each remove, a thousand of each, 32 at a time.
import { after, test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { fero, type Spawned } from '../index.ts'
import { endAll, port, until } from './real.ts'

// What this machine's variables say is no part of this test.
for (const k of ['FERO_HOSTS', 'FERO_PROJECT', 'FERO_RENDEZVOUS', 'FERO_RUN']) Reflect.deleteProperty(process.env, k)
const scratch = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-lag-'))
after(() => { fs.rmSync(scratch, { recursive: true, force: true }) })

/** A server: `orders` with a root method that writes and reads back, then each 50 ms a line of call 4's group rows. */
const SERVER = path.join(scratch, 'server.ts')
const from = (...p: string[]): string => JSON.stringify(path.join(import.meta.dirname, '..', ...p))
fs.writeFileSync(SERVER, `import ${from('..', 'client', 'src', 'rule-env.ts')}
import { fero } from ${from('index.ts')}
import { health } from ${from('shell.ts')}
const [dir, me, ...hosts] = process.argv.slice(2)
const leads = () => health().groups.filter((g) => g.name === 'orders' && g.role === 'leads').length
await fero('orders', { server: true, project: 'lag-test', hosts, me: Number(me), dir, methods: {
  async back(each, { data }) {
    const wrong = []
    await Promise.all(Array.from({ length: 32 }, async (_, w) => {
      for (let i = 0; i < each; i++) {
        const row = data['r' + w + '-' + (i % 7)]
        await row.set({ i })
        const v = await row.get()
        if (v?.i !== i) wrong.push(['set', w, i, v])
        await row.remove()
        const gone = await row.get()
        if (gone !== undefined) wrong.push(['remove', w, i, gone])
      }
    }))
    return { wrong: wrong.slice(0, 5), count: wrong.length, leads: leads() }
  },
} })
setInterval(() => {
  console.log('health ' + JSON.stringify(health().groups.filter((g) => g.name === 'orders').map((g) => [g.role, g.voters])))
}, 50)
`)

/** The last group rows a server printed: each its role and its voters. */
const rows = (s: Spawned): [string, number][] =>
  JSON.parse(s.out.split('\n').filter((l) => l.startsWith('health ')).at(-1)?.slice(7) ?? '[]') as [string, number][]

test('a handler on a server that leads neither group reads back each write and each remove it was told of', { timeout: 120_000 }, async () => {
  const base = fs.mkdtempSync(path.join(scratch, 'd-'))
  const hosts = await Promise.all([0, 1, 2].map(async () => `127.0.0.1:${await port()}`))
  const servers = [0, 1, 2].map((me) => {
    const dir = path.join(base, `m${me}`)
    fs.mkdirSync(dir)
    return fero.spawn(SERVER, [dir, String(me), ...hosts])
  })
  const follows = (): number => servers.findIndex((s) => { const r = rows(s); return r.length === 2 && r.every((g) => g[0] === 'follows' && g[1] === 3) })
  try {
    await until('both groups led at three voters, with a server that leads neither', () => servers.every((s) => rows(s).length === 2 && rows(s).every((g) => g[1] === 3)) && follows() >= 0, 60_000)
    const orders = await fero('orders', { hosts: [hosts[follows()] as string], project: 'lag-test' })
    const got = await (orders.data as unknown as { back(each: number): PromiseLike<unknown> }).back(32)
    assert.deepEqual(got, { wrong: [], count: 0, leads: 0 })
    await orders.close()
  } finally {
    endAll()
    await Promise.all(servers.map((s) => s.stop()))
  }
})

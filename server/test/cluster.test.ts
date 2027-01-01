// `f.cluster` on real servers, and on a server's own handle (spec/CLUSTER.md, check C5 and pick 9).
import { after, test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { keyIn } from '../../client/test/script.ts'
import { fero, type ServerClusterValue, type Spawned } from '../index.ts'
import { endAll, port, until } from './real.ts'
import './solo.ts'

// What this machine's variables say is no part of this test.
for (const k of ['FERO_HOSTS', 'FERO_PROJECT', 'FERO_RENDEZVOUS', 'FERO_RUN']) Reflect.deleteProperty(process.env, k)
const scratch = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-cluster-'))
after(() => { fs.rmSync(scratch, { recursive: true, force: true }) })

/** A server: `orders`, a line of its `cluster.value` at each change, and one once every copy votes. */
const SERVER = path.join(scratch, 'server.ts')
const from = (file: string): string => JSON.stringify(path.join(import.meta.dirname, '..', file))
fs.writeFileSync(SERVER, `import { fero } from ${from('index.ts')}
import { health } from ${from('shell.ts')}
const [dir, me, ...hosts] = process.argv.slice(2)
const orders = await fero('orders', { server: true, project: 'cluster-test', hosts, me: Number(me), dir })
orders.cluster.connect((now) => { console.log('now ' + JSON.stringify(now)) })
const voting = setInterval(() => {
  const copies = health().groups.filter((g) => g.name === 'orders')
  if (copies.length < 2 || copies.some((g) => g.voters < 3)) return
  clearInterval(voting)
  console.log('whole')
}, 50)
`)

/** What a server's listener was given last. */
const said = (s: Spawned): ServerClusterValue | null => JSON.parse(s.out.split('\n').findLast((l) => l.startsWith('now '))?.slice(4) ?? 'null') as ServerClusterValue | null
const leaders = (groups: Readonly<Record<number, { readonly leader: string | null }>> | undefined): (string | null)[] => Object.values(groups ?? {}).map((g) => g.leader)

test('three servers and an app say who leads; one is killed, and each names the next leader', { timeout: 120_000 }, async () => {
  const base = fs.mkdtempSync(path.join(scratch, 'd-'))
  const hosts = await Promise.all([0, 1, 2].map(async () => `127.0.0.1:${await port()}`))
  const servers = [0, 1, 2].map((me) => {
    const dir = path.join(base, `m${me}`)
    fs.mkdirSync(dir)
    return fero.spawn(SERVER, [dir, String(me), ...hosts])
  })
  /** Whether the servers at `places` name the same two leaders, both among them. */
  const agree = (places: readonly number[]): boolean => {
    const all = places.map((k) => leaders(said(servers[k] as Spawned)?.groups))
    return all.every((l) => l.length === 2 && JSON.stringify(l) === JSON.stringify(all[0]) && l.every((a) => places.some((k) => hosts[k] === a)))
  }
  const app = await fero('orders', { hosts, project: 'cluster-test' })
  try {
    const even = (s: Spawned): boolean => Object.values(said(s)?.groups ?? {}).every((g) => g.lag === 0)
    await until('three copies of each group, none behind, and one word on who leads', () => servers.every((s) => s.out.includes('whole\n') && even(s)) && agree([0, 1, 2]), 60_000)
    for (const [k, s] of servers.entries()) {
      const v = said(s) as ServerClusterValue
      assert.deepEqual([v.id, v.me, v.members], [app.cluster.value.id, { id: hosts[k], role: 'server' }, hosts])
    }
    const same = (k: number): boolean => JSON.stringify(leaders(app.cluster.value.groups)) === JSON.stringify(leaders(said(servers[k] as Spawned)?.groups))
    const write = (): Promise<unknown> => Promise.all([app.data[keyIn(0)].set(1), app.data[keyIn(1)].set(1)])
    // It opened while the servers were starting. A server that passes its write on is asked who leads.
    await write()
    await until('the app names whom the servers name', () => same(0), 5_000)
    // And one that listens hears of a server that came since, and of a leader that died, with no write.
    app.cluster.connect(() => {})
    await until('the app knows each server', () => app.cluster.value.members?.length === 3, 5_000)
    assert.deepEqual([...app.cluster.value.members ?? []].sort(), [...hosts].sort())

    const dead = hosts.indexOf(leaders(app.cluster.value.groups)[0] as string), left = [0, 1, 2].filter((k) => k !== dead)
    process.kill((servers[dead] as Spawned).pid as number, 'SIGKILL')
    await until('the two that are left name leaders among them', () => agree(left), 60_000)
    await until('so does the app', () => same(left[0] as number), 10_000)
    assert.ok(!app.cluster.value.me.peers.includes(hosts[dead] as string), 'the dead one is no peer')
    await write()
  } finally {
    endAll()
    await Promise.all(servers.map((s) => s.stop()))
  }
})

test('a server\'s own handle: what it knows and its own writes, one frozen object until something changes, looked at once a second', async () => {
  const world = fero.world()
  try {
    const shop = await fero('shop', { server: true, check: (next) => next !== 0 || 'none left' })
    const v = shop.cluster.value
    const [address] = v.members
    assert.deepEqual({ ...v, id: '' }, { id: '', me: { id: address, role: 'server' }, members: [address], groups: { 0: { leader: address, lag: 0 }, 1: { leader: address, lag: 0 } }, health: [] })
    assert.match(v.id, /^[0-9a-f]{32}$/)
    assert.ok(Object.isFrozen(v) && Object.isFrozen(v.groups[0]))
    const given: unknown[] = []
    const watching = shop.cluster.connect((now) => { given.push(now) })
    await shop.set(['tea'], 3)
    await world.advance('3s')
    assert.equal(shop.cluster.value, v, 'nothing of it changed')
    assert.deepEqual(given, [v], 'looked at, and told once')
    watching.disconnect()

    await assert.rejects(shop.set(['tea'], 0), { code: 'rule' })
    const [row, ...more] = shop.cluster.writes.value
    assert.deepEqual([row?.key, row?.state, more], [['tea'], 'refused', []])
    assert.equal(await shop.cluster.writes.lookup(row?.attempt as string), row)

    const { cluster } = shop
    await shop.close()
    assert.throws(() => cluster.value, { code: 'ended' })
    assert.throws(() => cluster.writes.value, { code: 'ended' })
  } finally { await world.close() }
})

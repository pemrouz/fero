// `fero ls` (cli/DESIGN.md 2.4): what it makes of what the servers say, and how a resource is as
// the server that holds it hangs, ends and comes back, on real servers.
import test from 'node:test'
import assert from 'node:assert/strict'
import type { RunState } from '../../server/folder.ts'
import type { GroupHealth } from '../../server/shell.ts'
import { until } from '../../server/test/real.ts'
import { groupsOf } from '../ls.ts'
import { project } from './project.ts'

/** What a server says of group 0: `[role, term, voters]`; `silent` when it is up and does not answer, `down` when it is not. */
type Said = readonly [role: GroupHealth['role'], term: number, voters: number] | 'silent' | 'down'
const run = (...said: Said[]): RunState => ({
  servers: said.map((g, i) => ({
    server: i + 1, state: g === 'down' ? 'down' : 'up',
    health: typeof g === 'string' ? null : { groups: [{ name: 'orders', group: 0, role: g[0], term: g[1], leader: 0, commit: 9, applied: 9, voters: g[2], learners: 0 }] },
  })),
}) as unknown as RunState
const is = (...said: Said[]) => groupsOf(run(...said), 'orders').map(({ state, copies, leader }) => [state, copies, leader?.server ?? null])

test('a group is put together from what each server says of it', () => {
  // One server, before it leads and after.
  assert.deepEqual(is(['follows', 0, 1]), [['choosing', 1, null]])
  assert.deepEqual(is(['leads', 2, 1]), [['fine', 1, 1]])
  // The others read along.
  assert.deepEqual(is(['reads', 0, 0], ['leads', 2, 1], ['reads', 0, 0]), [['fine', 1, 2]])
  assert.deepEqual(is(['reads', 0, 0], 'down', ['reads', 0, 0]), [['choosing', 1, null]], 'one of them takes it')
  assert.deepEqual(is(['reads', 0, 0], 'silent', ['reads', 0, 0]), [['stopped', 1, null]], 'one that hangs keeps it')
  // One that hung, and the one that took the table from it.
  assert.deepEqual(is(['leads', 2, 1], ['leads', 3, 1]), [['fine', 1, 2]])
})

test('the server that holds a resource hangs, goes on, is killed, and is back: ls says how the resource is each time', { timeout: 90_000 }, async (t) => {
  const p = await project(t)
  const r = p.run('--servers', '3')
  await until('ready', () => r.saw('ready') === 1)
  interface Row { readonly server: number, readonly pid: number, readonly state: string, readonly leads: number[], readonly behind: number | null }
  const ls = async (): Promise<{ code: number | null, copies: string | undefined, last: string | undefined, servers: Row[], lead: Row | undefined }> => {
    const [all, one, json] = await Promise.all([p.fero('ls'), p.fero('ls', 'orders'), p.fero('ls', 'orders', '--json')])
    const { servers } = JSON.parse(json.out) as { servers: Row[] }
    return { code: one.code, copies: all.out.split('\n')[1]?.split(/ {2,}/)[3], last: one.out.split('\n').at(-1), servers, lead: servers.find((s) => s.leads.length > 0) }
  }
  // One server leads both of the table's groups, or two lead one each (spec/DISK.md 2.14).
  const fine = (s: Row[]): string => {
    const on = s.filter((one) => one.leads.length > 0).map((one) => one.server)
    return on.length === 1 ? `fine, 1 copy: on server ${on[0]}, and another takes over if it stops` : `fine, 1 copy: on servers ${on.join(' and ')}, and another takes over if one stops`
  }
  const first = await ls()
  assert.deepEqual([first.code, first.copies, first.last], [0, '1', fine(first.servers)])
  assert.deepEqual(first.servers.map((s) => [s.state, s.behind]), [['up', 0], ['up', 0], ['up', 0]])

  const pid = first.lead?.pid ?? 0
  process.kill(pid, 'SIGSTOP')
  try {
    const held = await ls()
    assert.deepEqual([held.code, held.copies, held.last], [1, '1', 'stopped, 1 copy: the server that has it does not answer'])
  } finally { process.kill(pid, 'SIGCONT') }

  process.kill(pid, 'SIGKILL')
  await until('another leads', async () => { const s = await ls(); return s.lead !== undefined && s.lead.pid !== pid && s.code === 0 })
  await until('it is back', () => r.saw('up') === 4)
  await until('it has every write', async () => (await ls()).servers.every((s) => s.behind === 0))
  const back = await ls()
  assert.deepEqual([back.last, back.servers.map((s) => s.state)], [fine(back.servers), ['up', 'up', 'up']])
  r.child.kill('SIGTERM')
  assert.equal(await r.code, 0)

  const alone = p.run('--servers', '1')
  await until('ready alone', () => alone.saw('ready') === 1)
  assert.equal((await ls()).last, 'fine, 1 copy: on server 1, and writes wait if it stops')
  alone.child.kill('SIGTERM')
  assert.equal(await alone.code, 0)
})

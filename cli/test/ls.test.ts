// `fero ls` (cli/DESIGN.md 2.4): what it makes of what the servers say, and a resource's copies as
// they are made, on real servers.
import test from 'node:test'
import assert from 'node:assert/strict'
import type { RunState } from '../../server/folder.ts'
import type { GroupHealth } from '../../server/shell.ts'
import { until } from '../../server/test/real.ts'
import { groupsOf } from '../ls.ts'
import { ENTRY, project, server } from './project.ts'

/** What a server says of group 0: `[role, term, applied, voters]`, or null when it does not answer. */
type Said = readonly [role: GroupHealth['role'], term: number, applied: number, voters: number] | null
const run = (...said: Said[]): RunState => ({
  servers: said.map((g, i) => ({
    server: i + 1, health: g === null ? null : { groups: [{ name: 'orders', group: 0, role: g[0], term: g[1], leader: 0, commit: g[2], applied: g[2], voters: g[3], learners: 0 }] },
  })),
}) as unknown as RunState
const is = (...said: Said[]) => groupsOf(run(...said), 'orders').map(({ state, copies, need, up, leader }) => [state, copies, need, up, leader?.server ?? null])

test('a group is put together from what each server says of it', () => {
  // One server, before it leads and after.
  assert.deepEqual(is(['none', 0, 0, 0]), [['choosing', 1, 1, 0, null]])
  assert.deepEqual(is(['leads', 2, 3, 1]), [['fine', 1, 1, 1, 1]])
  // The copies being made: a server that has yet to hear, then one that only learns.
  assert.deepEqual(is(['leads', 2, 9, 1], ['follows', 2, 0, 0], ['follows', 0, 0, 0]), [['fine', 1, 1, 1, 1]])
  assert.deepEqual(is(null, ['follows', 2, 9, 1], ['follows', 2, 0, 0]), [['stopped', 1, 1, 0, null]], 'what learns takes no write')
  assert.deepEqual(is(null, ['follows', 0, 0, 0], ['follows', 0, 0, 0]), [['stopped', 1, 1, 0, null]])
  // All made: the copy furthest on says so, wherever it is.
  assert.deepEqual(is(['leads', 2, 9, 1], ['follows', 2, 13, 3], ['follows', 2, 9, 1]), [['fine', 3, 2, 3, 1]])
  assert.deepEqual(is(null, ['leads', 3, 13, 3], ['follows', 3, 13, 3]), [['fine', 3, 2, 2, 2]])
  assert.deepEqual(is(null, ['follows', 3, 13, 3], ['follows', 3, 13, 3]), [['choosing', 3, 2, 2, null]])
  assert.deepEqual(is(null, null, ['leads', 3, 13, 3]), [['stopped', 3, 2, 1, 3]], 'a leader that is alone')
  // A leader that was cut off, and the one that came after it.
  assert.deepEqual(is(['leads', 2, 13, 3], ['leads', 3, 14, 3], ['follows', 3, 14, 3]), [['fine', 3, 2, 3, 2]])
  // Five servers: two of them have no copy.
  assert.deepEqual(is(['leads', 2, 9, 3], ['follows', 2, 9, 3], ['follows', 2, 9, 3], ['follows', 0, 0, 0], ['follows', 0, 0, 0]), [['fine', 3, 2, 3, 1]])
  assert.deepEqual(is(null, null, ['follows', 2, 9, 3], ['follows', 0, 0, 0], ['follows', 0, 0, 0]), [['stopped', 3, 2, 1, null]])
})

test('a first start: one copy until the third server is there, then three', { timeout: 90_000 }, async (t) => {
  const p = await project(t)
  // The third server's code is broken at first, so the copies wait for it.
  p.write('server.ts', `if (process.argv.includes('--fero.me=2')) throw new Error('broken')\nconst { fero } = await import(${ENTRY})\nawait fero('orders', { server: true })\n`)
  const r = p.run('--copies', '3')
  await until('two are up', () => r.saw('up') === 2 && r.saw('failed') === 1)
  const ls = async (): Promise<{ code: number | null, copies: string | undefined, last: string | undefined, json: Record<string, unknown> }> => {
    const [all, one, json] = await Promise.all([p.fero('ls'), p.fero('ls', 'orders'), p.fero('ls', 'orders', '--json')])
    return { code: one.code, copies: all.out.split('\n')[1]?.split(/ {2,}/)[3], last: one.out.split('\n').at(-1), json: JSON.parse(json.out) as Record<string, unknown> }
  }
  const first = await ls()
  const lead = (first.json['servers'] as { server: number, pid: number, leads: number[] }[]).find((s) => s.leads.length === 2)
  assert.deepEqual([first.code, first.copies, first.last], [0, '1 of 3', `fine, 1 of 3 copies: a write needs server ${lead?.server} until the others are made`])
  assert.deepEqual([first.json['state'], first.json['copies'], first.json['wanted']], ['fine', 1, 3])

  // The server that has the only copy stands still: the other can not go on without it.
  assert.ok(lead)
  process.kill(lead.pid, 'SIGSTOP')
  try {
    const held = await ls()
    assert.deepEqual([held.code, held.copies, held.last], [1, '1 of 3', 'stopped, 1 of 3 copies: the server that has it does not answer'])
  } finally { process.kill(lead.pid, 'SIGCONT') }

  p.write('server.ts', server('v1'))
  await until('all are up', () => r.saw('ready') === 1)
  let last = await ls()
  for (let i = 0; i < 40 && !/3 are up$/.test(last.last ?? ''); i++) last = await ls()
  assert.deepEqual([last.code, last.copies, last.last], [0, '3', 'fine, 3 copies: a write needs 2 of them, and 3 are up'])
  r.child.kill('SIGTERM')
  assert.equal(await r.code, 0)
})

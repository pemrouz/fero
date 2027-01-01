// `fero run` and the rows, as a person uses them (cli/DESIGN.md 5), start to stop.
import test from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import path from 'node:path'
import { until } from '../../server/test/real.ts'
import { FERO, lives, project, server } from './project.ts'

test('three servers: rows from other terminals, a server killed, new code, and a clean stop', { timeout: 120_000 }, async (t) => {
  const p = await project(t)
  const r = p.run('--servers', '3')
  await until('ready', () => r.saw('ready') === 1 || r.child.exitCode !== null)
  assert.equal(r.err.join('\n'), '')

  // Rows, each command a process of its own.
  assert.deepEqual(await p.fero('set', 'orders', 'o-1', '{"item":"tea","qty":2}'), { code: 0, out: 'done  orders o-1', err: '' })
  assert.deepEqual(await p.fero('set', 'orders', 'o-1', 'qty', '3'), { code: 0, out: 'done  orders o-1 qty', err: '' })
  const w = p.start([FERO, 'watch', 'orders', '--json'])
  await until('watching', () => w.err.length > 0)
  assert.deepEqual(await Promise.all([
    p.fero('get', 'orders'), p.fero('get', 'shop/orders', 'o-1'), p.fero('get', 'orders', 'o-1', 'item'), p.fero('get', 'orders', '--json'),
    p.fero('get', 'orders', 'o-9'), p.fero('get', 'ordres'), p.fero('set', 'orders', 'o-9', 'qty', '1'), p.fero('ls', 'orders', '--json'),
  ].map(async (x) => { const { code, out, err } = await x; return [code, out.startsWith('{"project"') ? (JSON.parse(out) as { state: string }).state : out, err] })), [
    [0, 'row  item  qty\no-1  tea   3', ''],
    [0, '{ "item": "tea", "qty": 3 }', ''],
    [0, 'tea', ''],
    [0, '{"o-1":{"item":"tea","qty":3}}', ''],
    [1, '', 'orders has no row o-9'],
    [2, '', 'fero: shop has no resource ordres\n      It has orders.'],
    [1, '', 'fero: absent-row (refused)\n      Write the whole row first.'],
    [0, 'fine', ''],
  ])
  // The user's own client, by plain node: its project is the folder.
  const own = p.start([path.join(p.dir, 'client.ts')])
  assert.equal(await own.code, 0, own.err.join('\n'))
  assert.deepEqual(own.out, ['{"item":"tea","qty":3}'])

  // The leader killed, by the process id a person reads: the others take writes, and it comes back.
  const servers = (await p.state())?.servers ?? []
  const lines = (await p.fero('ls', 'orders')).out.split('\n').map((l) => l.split(/ {2,}/))
  assert.deepEqual(lines[0], ['server', 'pid', 'state', 'leads', 'behind'])
  assert.deepEqual(lines.slice(1, 4).map((l) => l.slice(0, 3)), servers.map((v) => [String(v.server), String(v.pid), 'up']))
  const leader = servers.find((v) => v.health?.groups.some((g) => g.name === 'orders' && g.role === 'leads'))
  assert.ok(leader?.pid)
  process.kill(leader.pid, 'SIGKILL')
  await until('the end is seen', () => r.saw('ended') === 1)
  assert.equal((await p.fero('set', 'orders', 'o-2', '{"item":"milk"}')).code, 0)
  // A server is up a moment before its own code goes on, and prints.
  await until('up again', () => r.saw('up') === 4 && r.saw('printed') === 4)

  // New code: each server again, one at a time, with the rows kept.
  const at = r.out.length
  p.write('word.ts', 'export const word = \'bye\'\n')
  await until('the roll', () => r.saw('up', at) === 3 && r.saw('printed', at) === 3)
  const said = r.events().slice(at)
  assert.deepEqual(said.filter((e) => e['event'] !== 'printed').map((e) => [e['event'], e['server'] ?? e['files']]), [['change', 'word.ts'], ['up', 1], ['up', 2], ['up', 3]])
  assert.deepEqual(said.filter((e) => e['event'] === 'printed').map((e) => e['line']), ['bye v1', 'bye v1', 'bye v1'])

  // Broken code: the first server falls, the others keep the old code; the next change mends it.
  const broke = r.out.length
  p.write('server.ts', 'throw new Error(\'broken\')\n')
  await until('kept', () => r.saw('kept', broke) === 1)
  assert.deepEqual((await p.state())?.servers.map((s) => s.state), ['down', 'up', 'up'])
  assert.equal((await p.fero('get', 'orders', 'o-2')).out, '{ "item": "milk" }')
  const mended = r.out.length
  p.write('server.ts', server('v2'))
  await until('mended', () => r.saw('up', mended) === 3)
  assert.equal((await p.fero('remove', 'orders', 'o-2')).out, 'done  orders o-2 removed')

  // What the watcher saw through all of it: no change lost, none twice.
  await until('the watcher is caught up', () => w.out.length >= 2)
  w.child.kill('SIGINT')
  assert.equal(await w.code, 0)
  assert.deepEqual(w.out.map((l) => { const { version: _, time: __, ...e } = JSON.parse(l) as Record<string, unknown>; return e }),
    [{ type: 'add', row: 'o-2', value: { item: 'milk' } }, { type: 'remove', row: 'o-2' }])

  // Ctrl-C: a clean stop, and nothing left.
  const pids = (await p.state())?.servers.map((s) => s.pid) ?? []
  r.child.kill('SIGINT')
  assert.equal(await r.code, 0)
  assert.equal(r.events().at(-1)?.['event'], 'stopped')
  assert.deepEqual(pids.filter((x) => x === null || lives(x)), [])
  assert.deepEqual(fs.readdirSync(path.join(p.top, '.fero', 'run')), [])
  assert.deepEqual(await p.fero('ls'), { code: 0, out: '', err: 'no folder\'s server runs on this computer. Start your server file with node, or with fero run. One started with hosts, me and dir of its own is not listed.' })

  // The same rows with more servers, then with fewer.
  for (const n of [5, 1]) {
    const some = p.run('--servers', String(n))
    await until(`${n} are ready`, () => some.saw('ready') === 1)
    assert.equal((await p.state())?.servers.length, n)
    assert.equal((await p.fero('get', 'orders', '--json')).out, '{"o-1":{"item":"tea","qty":3}}')
    some.child.kill('SIGINT')
    assert.equal(await some.code, 0)
  }
  for (const n of ['0', '10', 'two']) assert.deepEqual(await p.fero('run', '--servers', n), { code: 2, out: '', err: `fero: --servers ${n} is no number of servers\n      Give 1 to 9. One of them holds each resource, and another takes it over when that one stops.` })
})

// Every server killed at once, as a power cut does it, and started again (cli/DESIGN.md 5).
import test from 'node:test'
import assert from 'node:assert/strict'
import { until } from '../../server/test/real.ts'
import { project } from './project.ts'

test('every server is killed at once, and `fero run` goes on from the log with every answered write', { timeout: 90_000 }, async (t) => {
  const p = await project(t)
  const a = p.run('--servers', '3')
  await until('ready', () => a.saw('ready') === 1)
  // Three writers, so that the kill meets writes on their way.
  const answered: string[] = []
  let on = true
  const writers = [0, 1, 2].map(async (w) => {
    for (let i = 0; on; i++) if ((await p.fero('set', 'orders', `o-${w}-${i}`, String(i))).code === 0) answered.push(`o-${w}-${i}`)
  })
  await until('some are answered', () => answered.length >= 9)
  const pids = (await p.state())?.servers.map((s) => s.pid ?? 0) ?? []
  assert.equal(pids.length, 3)
  for (const pid of [a.child.pid ?? 0, ...pids]) process.kill(pid, 'SIGKILL')
  on = false
  await Promise.all(writers)

  const b = p.run()
  await until('ready again, with nothing else typed', () => b.saw('ready') === 1)
  const rows = JSON.parse((await p.fero('get', 'orders', '--json')).out) as Record<string, number>
  assert.deepEqual(answered.filter((k) => rows[k] !== Number(k.split('-')[2])), [])
  assert.equal((await p.fero('set', 'orders', 'o-9', '1')).code, 0, 'it takes writes')
  b.child.kill('SIGINT')
  assert.equal(await b.code, 0)
})

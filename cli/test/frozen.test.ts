// A server that is frozen, not dead (client DESIGN 2.4, "A server that says nothing"): its system
// still takes and keeps every link, and an app that was on it goes on with the others.
import test from 'node:test'
import assert from 'node:assert/strict'
import { until } from '../../server/test/real.ts'
import { ENTRY, project } from './project.ts'

/** Writes one row again and again, reads it fresh, and prints each number it read back. */
const APP = `import { fero } from ${ENTRY}
const orders: any = await fero('orders')
orders.data.connect(() => {}, { signal: new AbortController().signal })
for (let n = 1; ; n++) {
  await orders.data.beat.set(n)
  console.log(await orders.data.beat.get({ fresh: true }))
  await new Promise((r) => setTimeout(r, 50))
}
`

test('three servers, the leader frozen: an app that wrote to it goes on with the others, and nothing it was told is lost (link-pings.5)', { timeout: 120_000 }, async (t) => {
  const p = await project(t)
  p.write('app.ts', APP)
  const r = p.run('--copies', '3')
  await until('ready', () => r.saw('ready') === 1 || r.child.exitCode !== null)
  const app = p.start(['app.ts'])
  await until('it writes', () => app.out.length > 3 || app.child.exitCode !== null)
  const leader = (await p.state())?.servers.find((v) => v.health?.groups.some((g) => g.name === 'orders' && g.role === 'leads'))
  assert.ok(leader?.pid)
  process.kill(leader.pid, 'SIGSTOP')
  t.after(() => { try { process.kill(leader.pid as number, 'SIGCONT') } catch { /* ended */ } })
  // What was on its way is told by then.
  await new Promise((resolve) => setTimeout(resolve, 500))
  const at = app.out.length
  await until('it goes on', () => app.out.length > at + 20 || app.child.exitCode !== null)
  process.kill(leader.pid, 'SIGCONT')
  const back = app.out.length
  await until('and with it thawed', () => app.out.length > back + 20 || app.child.exitCode !== null)
  assert.equal(app.child.exitCode, null, app.err.join('\n'))
  assert.deepEqual(app.out.map(Number), app.out.map((_, i) => i + 1), 'each write is read back, once each')
})

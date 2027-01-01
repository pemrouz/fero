// A run's rows deleted by hand (spec/DISK.md 2.9): one resource's folder alone breaks that one,
// said by `fero run` and health; the whole data folder begins each resource anew.
import test from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import path from 'node:path'
import { until } from '../../server/test/real.ts'
import { project } from './project.ts'

test('the folder of orders gone, fero run says that orders is broken and why; with data/ gone, orders is new', { timeout: 120_000 }, async (t) => {
  const p = await project(t)
  const first = p.run()
  await until('ready', () => first.saw('ready') === 1 || first.child.exitCode !== null)
  assert.equal((await p.fero('set', 'orders', 'o-1', '{"item":"tea"}')).code, 0)
  first.child.kill('SIGINT')
  assert.equal(await first.code, 0)

  const data = path.join(p.dir, '.fero', '1', 'data')
  fs.rmSync(path.join(data, 'orders'), { recursive: true })
  const lines = (r: typeof first): string[] => r.events().map((e) => String(e['line'] ?? '')).filter((l) => l.startsWith('orders is broken'))
  const again = p.run()
  await until('the line', () => lines(again).length > 0, 30_000)
  assert.equal(lines(again).length, 1, 'said once')
  again.child.kill('SIGINT')
  assert.equal(await again.code, 0)

  fs.rmSync(data, { recursive: true })
  const fresh = p.run()
  await until('ready again', () => fresh.saw('ready') === 1 || fresh.child.exitCode !== null)
  assert.equal((await p.fero('set', 'orders', 'o-2', '{"item":"milk"}')).code, 0)
  assert.equal((await p.fero('get', 'orders', '--json')).out, '{"o-2":{"item":"milk"}}')
  assert.deepEqual(lines(fresh), [])
  fresh.child.kill('SIGINT')
  assert.equal(await fresh.code, 0)
})

// A store that outlives its servers' folders (spec/HEAL.md 2.3, "Wired"): `fero run` shows the
// server's line that orders waits for its data, and health lists the wait with the store's file;
// deleting the whole `.fero` folder deletes the store with it, and orders is then made new.
import test from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import path from 'node:path'
import { until } from '../../server/test/real.ts'
import { project } from './project.ts'

const LINE = 'orders is waiting for its data.'

test('the servers\' folders gone and the store kept, fero run says orders waits for its data; with .fero gone, orders is new', { timeout: 120_000 }, async (t) => {
  const p = await project(t)
  const first = p.run()
  await until('ready', () => first.saw('ready') === 1 || first.child.exitCode !== null)
  assert.equal((await p.fero('set', 'orders', 'o-1', '{"item":"tea"}')).code, 0)
  first.child.kill('SIGINT')
  assert.equal(await first.code, 0)

  // Every server's folder goes; the run's file and its store, `objects`, stay.
  const fero = path.join(p.dir, '.fero')
  const folder = path.join(fero, fs.readdirSync(fero).find((f) => fs.existsSync(path.join(fero, f, 'objects'))) ?? '')
  for (const f of fs.readdirSync(folder)) if (f !== 'objects' && f !== 'run.json') fs.rmSync(path.join(folder, f), { recursive: true })
  const lines = (r: typeof first): string[] => r.events().map((e) => String(e['line'] ?? '')).filter((l) => l.includes(LINE))
  const again = p.run()
  await until('the line', () => lines(again).length > 0, 30_000)
  assert.equal(lines(again).length, 1, 'said once')
  // `#sessions`, made at the first run too, waits as orders does, and its file must go as well.
  const waits = async (): Promise<[string, readonly string[]][]> => (await p.state())?.servers[0]?.health?.waits.map((w) => [w.name, [w.state, w.file]]) ?? []
  await until('both to wait', async () => (await waits()).length === 2)
  const files = Object.fromEntries(await waits())
  assert.deepEqual(Object.keys(files).sort(), ['#sessions', 'orders'])
  const file = String(files['orders']?.[1])
  assert.deepEqual([files['orders']?.[0], path.dirname(file), fs.existsSync(file)], ['waits for a holder', path.join(folder, 'objects'), true])
  assert.ok(lines(again)[0]?.includes(`delete ${file}, and start again`), lines(again)[0] ?? '')
  again.child.kill('SIGINT')
  assert.equal(await again.code, 0)

  // The whole .fero folder deleted: the store goes with it, and orders is made new and empty.
  fs.rmSync(fero, { recursive: true })
  const fresh = p.run()
  await until('ready again', () => fresh.saw('ready') === 1 || fresh.child.exitCode !== null)
  assert.equal((await p.fero('set', 'orders', 'o-2', '{"item":"milk"}')).code, 0)
  assert.equal((await p.fero('get', 'orders', '--json')).out, '{"o-2":{"item":"milk"}}')
  assert.deepEqual(lines(fresh), [])
  fresh.child.kill('SIGINT')
  assert.equal(await fresh.code, 0)
})

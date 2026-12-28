// A run's folder and ports (cli/DESIGN.md 2.2), in a folder of its own.
import test from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import net from 'node:net'
import os from 'node:os'
import path from 'node:path'
import { projectOf, runOf } from '../place.ts'

const scratch = (t: test.TestContext): string => {
  const d = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-cli-'))
  t.after(() => { fs.rmSync(d, { recursive: true, force: true }) })
  return d
}

test('a run keeps its ports, and its folder is never committed', async (t) => {
  const d = scratch(t)
  const a = await runOf(d, 'shop', 3)
  assert.equal(a.folder, path.join(d, '.fero', 'shop'))
  assert.equal(new Set(a.hosts).size, 3)
  for (const h of a.hosts) assert.match(h, /^127\.0\.0\.1:(2[1-9]|3[01])\d{3}$/)
  assert.deepEqual(await runOf(d, 'shop', undefined), a, 'the same run again')
  assert.deepEqual(await runOf(d, 'shop', 3), a)
  assert.equal(fs.readFileSync(path.join(d, '.fero', '.gitignore'), 'utf8'), '*\n')
  assert.equal(fs.statSync(path.join(d, '.fero')).mode & 0o777, 0o700, 'its owner\'s alone')
  await assert.rejects(runOf(d, 'shop', 5), /shop was started with 3 servers, and their number can't change yet/)
  assert.equal((await runOf(d, 'shop@b', undefined)).hosts.length, 1, 'one server when nothing is said')
})

test('a port another program took is named', async (t) => {
  const d = scratch(t)
  const { hosts: [h = ''] } = await runOf(d, 'shop', 1)
  const s = net.createServer()
  await new Promise<void>((resolve) => { s.listen(Number(h.split(':')[1]), '127.0.0.1', resolve) })
  await assert.rejects(runOf(d, 'shop', undefined), new RegExp(`another program listens on ${h}`))
  s.close()
})

test('--as adds its name to the project', () => {
  const c = { project: 'shop', package: null }
  assert.equal(projectOf(c, undefined), 'shop')
  assert.equal(projectOf(c, 'try-2'), 'shop@try-2')
  assert.throws(() => projectOf(c, '../x'), /is no name for a run/)
  assert.equal(projectOf({ package: null }, 'b'), null)
})

// A project's folder, its runs and their ports (cli/DESIGN.md 2.2), in a folder of its own.
import test from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import net from 'node:net'
import os from 'node:os'
import path from 'node:path'
import { type Home, keepRows, runNamed, runOf, short } from '../place.ts'

const scratch = (t: test.TestContext): string => {
  const d = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-cli-'))
  t.after(() => { fs.rmSync(d, { recursive: true, force: true }) })
  return d
}
const at = (folder: string, project = 'shop-0a1b2c3d'): Home => ({ folder, project, main: null })

test('a run keeps its ports', async (t) => {
  const d = scratch(t)
  const a = await runOf(at(d), '1', 3)
  assert.equal(a.folder, path.join(d, '.fero', '1'))
  assert.equal(new Set(a.hosts).size, 3)
  for (const h of a.hosts) assert.match(h, /^127\.0\.0\.1:(2[1-9]|3[01])\d{3}$/)
  assert.deepEqual(await runOf(at(d), '1', undefined), a, 'the same run again')
  assert.deepEqual(await runOf(at(d), '1', 3), a)
  await assert.rejects(runOf(at(d), '1', 5), /this run was started with 3 servers, and their number can't change yet/)
  assert.equal((await runOf(at(d), 'b', undefined)).hosts.length, 1, 'one server when nothing is said')
})

test('a port another program took is named', async (t) => {
  const d = scratch(t)
  const { hosts: [h = ''] } = await runOf(at(d), '1', 1)
  const s = net.createServer()
  await new Promise<void>((resolve) => { s.listen(Number(h.split(':')[1]), '127.0.0.1', resolve) })
  await assert.rejects(runOf(at(d), '1', undefined), new RegExp(`another program listens on ${h}`))
  s.close()
})

test('a folder keeps its rows\' project, is never committed, and refuses rows that were copied', (t) => {
  const d = scratch(t)
  const kept = (): unknown => JSON.parse(fs.readFileSync(path.join(d, '.fero', 'project.json'), 'utf8'))
  keepRows(at(d))
  assert.deepEqual(kept(), { project: 'shop-0a1b2c3d', folder: d })
  assert.equal(fs.readFileSync(path.join(d, '.fero', '.gitignore'), 'utf8'), '*\n')
  assert.equal(fs.statSync(path.join(d, '.fero')).mode & 0o777, 0o700, 'its owner\'s alone')
  fs.writeFileSync(path.join(d, '.fero', 'project.json'), JSON.stringify({ project: 'shop-0a1b2c3d', folder: '/old' }))
  keepRows(at(d))
  assert.deepEqual(kept(), { project: 'shop-0a1b2c3d', folder: d }, 'it moved')
  assert.throws(() => { keepRows(at(d, 'shop-99999999')) }, /the rows in .* were copied from/)
})

test('a run\'s name, and a project\'s for a person', () => {
  const c = { home: null }
  assert.equal(runNamed(c, undefined), undefined)
  assert.equal(runNamed({ ...c, run: 'b' }, undefined), 'b')
  assert.equal(runNamed({ ...c, run: 'b' }, 'try-2'), 'try-2')
  for (const bad of ['../x', '-x', '.x', '']) assert.throws(() => runNamed(c, bad), /is no name for a run/, bad)
  assert.equal(short('shop-0a1b2c3d'), 'shop')
  assert.equal(short('shop-0a1b2c3d@2'), 'shop@2')
  assert.equal(short('acme-shop@try-2'), 'acme-shop@try-2')
})

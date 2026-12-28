// `fero run` where something is wrong, and two runs side by side (cli/DESIGN.md 5).
import test from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import path from 'node:path'
import type { RunState } from '../door.ts'
import { until } from '../../server/test/real.ts'
import { lives, project, server } from './project.ts'

test('code broken from the start is mended by a change, and a file that starts no server is told', { timeout: 60_000 }, async (t) => {
  const p = await project(t)
  p.write('server.ts', 'throw new Error(\'broken\')\n')
  const r = p.run('--copies', '3')
  await until('each failed', () => r.saw('failed') === 3)
  p.write('server.ts', 'setInterval(() => {}, 1000)\n')
  await until('each is told', () => r.saw('silent') === 3)
  p.write('server.ts', server('v1'))
  await until('each is up', () => r.saw('up') === 3)
  assert.equal(r.saw('kept'), 0, 'no server had old code to keep')
  r.child.kill('SIGTERM')
  assert.equal(await r.code, 0)
})

test('a second run has rows of its own, and a run killed hard leaves no server', { timeout: 60_000 }, async (t) => {
  const p = await project(t)
  const a = p.run(), b = p.run('--as', 'b')
  await until('both ready', () => a.saw('ready') === 1 && b.saw('ready') === 1)
  assert.equal((await p.fero('set', 'orders', 'o-1', '1', '--as', 'b')).code, 0)
  assert.equal((await p.fero('get', 'orders', 'o-1')).code, 1, 'the first run has no such row')
  assert.equal((await p.fero('get', 'orders', 'o-1', '--as', 'b')).out, '1')
  assert.equal((await p.fero('get', 'shop@b/orders', 'o-1')).out, '1')
  const text = await p.fero('ls')
  assert.deepEqual(text.out.split('\n').map((l) => l.split(/ {2,}/).slice(0, 3)), [['project', 'servers', 'resources'], ['shop', '1 of 1', 'orders'], ['shop@b', '1 of 1', 'orders']])

  const pid = (await p.state())?.servers[0]?.pid
  assert.ok(pid)
  a.child.kill('SIGKILL')
  await a.code
  await until('its server ended too', () => !lives(pid))
  assert.equal((JSON.parse((await p.fero('ls', '--json')).out) as RunState[]).length, 1)
  assert.equal(fs.readdirSync(path.join(p.top, '.fero', 'run')).length, 1, 'a dead run\'s socket is deleted')
  b.child.kill('SIGINT')
  assert.equal(await b.code, 0)
})

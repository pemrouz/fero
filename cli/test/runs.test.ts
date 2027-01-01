// `fero run` where something is wrong, and two runs side by side (cli/DESIGN.md 5).
import test from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import path from 'node:path'
import { until } from '../../server/test/real.ts'
import { short } from '../place.ts'
import { FERO, lives, project, server } from './project.ts'

test('code broken from the start is mended by a change, and a file that starts no server is told', { timeout: 60_000 }, async (t) => {
  const p = await project(t)
  p.write('server.ts', 'throw new Error(\'broken\')\n')
  const r = p.run('--servers', '3')
  await until('each failed', () => r.saw('failed') === 3)
  const none = await p.fero('ls', 'orders')
  assert.deepEqual([none.code, none.err], [1, 'fero: no server of shop is up\n      See what they said with fero logs.'])
  p.write('server.ts', 'setInterval(() => {}, 1000)\n')
  await until('each is told', () => r.saw('waiting') === 3)
  // An import that is written before its file.
  p.write('server.ts', `import './lib/late.ts'\n${server('v1')}`)
  await until('each failed again', () => r.saw('failed') === 6)
  p.write('lib/late.ts', '')
  await until('each is up', () => r.saw('ready') === 1)
  assert.equal(r.saw('up'), 3)
  assert.deepEqual(r.events().filter((e) => e['event'] === 'change').map((e) => e['files']), ['server.ts', 'server.ts', 'lib/late.ts'], 'no start again for a file that is not there yet')
  assert.equal(r.saw('kept'), 0, 'no server had old code to keep')
  // A folder replaced whole, as a checkout does it.
  fs.renameSync(path.join(p.dir, 'lib'), path.join(p.dir, 'old'))
  p.write('lib/late.ts', 'export {}')
  await until('each is up on it', () => r.saw('up') === 6)
  p.write('lib/late.ts', 'export const x = 1')
  await until('each is up again', () => r.saw('up') === 9)
  r.child.kill('SIGTERM')
  assert.equal(await r.code, 0)
})

test('a second run in the same folder has rows of its own, and a client joins the one it is told', { timeout: 90_000 }, async (t) => {
  const p = await project(t)
  const a = p.run()
  await until('the first starts', () => a.saw('start') === 1)
  const b = p.run()
  await until('both ready', () => a.saw('ready') === 1 && b.saw('ready') === 1)
  assert.deepEqual([a, b].map((r) => r.events()[0]).map((e) => [e?.['run'], short(String(e?.['project']))]), [['1', 'shop'], ['2', 'shop@2']])
  assert.equal((await p.fero('set', 'orders', 'o-1', '2', '--as', '2')).code, 0)
  assert.equal((await p.fero('get', 'orders', 'o-1')).code, 1, 'the first run has no such row')
  assert.equal((await p.fero('get', 'shop@2/orders', 'o-1')).out, '2')
  assert.equal((await p.fero('set', 'shop/orders', 'o-2', '2', '--as', '2')).code, 0, 'the run that is named')
  assert.equal((await p.fero('get', 'orders')).out, '')
  assert.equal((await p.fero('exec', '--as', '2', 'node', 'client.ts')).out, '2')
  assert.equal((await p.fero('exec', 'node', 'client.ts')).out, 'undefined')
  assert.equal((await p.fero('exec', 'node', '-e', 'process.exit(7)')).code, 7)
  assert.equal((await p.fero('exec', 'no-such-program')).code, 1)
  assert.match((await p.fero('exec', '--as', 'b', 'node')).err, /this folder has no run b\n +Start it with fero run --as b/)
  assert.match((await p.fero('run', '--as', '2')).err, /the run 2 of this folder is up already/)
  const text = await p.fero('ls')
  assert.deepEqual(text.out.split('\n').map((l) => l.split(/ {2,}/).slice(0, 3)), [['project', 'servers', 'resources'], ['shop', '1 of 1', 'orders'], ['shop@2', '1 of 1', 'orders']])

  // Its log, from another terminal: the last lines, then each new one until the run ends.
  const said = (out: string[]): string[] => out.map((l) => l.replace(/^[\d:]+ +/, ''))
  const f = p.start([FERO, 'logs', 'shop', '--as', '2'])
  await until('the log so far', () => f.out.length === 4)
  assert.deepEqual(said(f.out).map((l) => l.split(/ {2,}/)[0]), ['shop@2', '1', '1', 'ready'])
  b.child.kill('SIGINT')
  assert.equal(await b.code, 0)
  assert.equal(await f.code, 0)
  assert.match(f.out.at(-1) ?? '', /stopped/)
  assert.equal((await p.fero('logs', '--as', '2', '--last', '1')).out, f.out.at(-1), 'after the run has ended too')

  // A run killed hard leaves no server.
  const pid = (await p.state())?.servers[0]?.pid
  assert.ok(pid)
  a.child.kill('SIGKILL')
  await a.code
  await until('its server ended too', () => !lives(pid))
  assert.deepEqual(JSON.parse((await p.fero('ls', '--json')).out), [])
  assert.deepEqual(fs.readdirSync(path.join(p.top, '.fero', 'run')), [], 'a dead run\'s socket is deleted')
})

test('what the file starts is its own, and ends with it', { timeout: 60_000 }, async (t) => {
  const p = await project(t)
  p.write('worker.ts', 'process.on(\'message\', (m) => process.send?.({ did: m }))\n')
  p.write('server.ts', `${server('v1')}
import { fork, spawn } from 'node:child_process'
const w = fork('./worker.ts')
w.on('message', (m) => { console.log('worker', JSON.stringify(m)) })
for (const job of [1, 2]) w.send({ job })
console.log('helper', spawn('sleep', ['300'], { stdio: 'inherit' }).pid)
`)
  const r = p.run()
  const printed = (): string[] => r.events().filter((e) => e['event'] === 'printed').map((e) => String(e['line']))
  const helpers = (): number[] => printed().filter((l) => l.startsWith('helper')).map((l) => Number(l.split(' ')[1]))
  await until('its worker answers', () => printed().filter((l) => l.startsWith('worker')).length === 2 && r.saw('ready') === 1 && helpers().length === 1)
  assert.deepEqual(printed().filter((l) => l.startsWith('worker')), ['worker {"did":{"job":1}}', 'worker {"did":{"job":2}}'])
  process.kill((await p.state())?.servers[0]?.pid ?? 0, 'SIGKILL')
  await until('it is seen to end, though its helper holds its output', () => r.saw('ended') === 1)
  await until('up again', () => r.saw('up') === 2 && helpers().length === 2)
  r.child.kill('SIGINT')
  assert.equal(await r.code, 0)
  await until('no helper is left', () => helpers().every((h) => !lives(h)))
})

test('a run takes the config\'s settings but not its own, and ends when nobody reads it', { timeout: 60_000 }, async (t) => {
  const p = await project(t)
  assert.deepEqual(await p.fero('run', '--fero.hosts=a:1'), { code: 2, out: '', err: 'fero: fero run takes no --fero.hosts\n      It gives its servers their addresses; say how many with --servers.' })
  const r = p.run(`--fero.project=acme`, `--fero.rendezvous=${p.rendezvous}`)
  await until('ready', () => r.saw('ready') === 1)
  assert.equal((await p.state())?.project, 'acme')
  assert.equal((await p.fero('get', 'acme/orders')).code, 0)
  r.child.stdout?.destroy()
  await p.fero('set', 'orders', 'o-1', '1')
  p.write('word.ts', 'export const word = \'bye\'\n')
  assert.equal(await r.code, 0)
  assert.equal(r.err.join('\n'), '')
})

test('a folder that moves takes its rows along, and a copy of it is refused while it has the same project', { timeout: 90_000 }, async (t) => {
  const p = await project(t)
  const a = p.run()
  await until('ready', () => a.saw('ready') === 1)
  assert.equal((await p.fero('set', 'orders', 'o-1', '1')).code, 0)
  a.child.kill('SIGINT')
  assert.equal(await a.code, 0)
  const at = (folder: string, ...words: string[]) => p.start([FERO, ...words], path.join(p.top, folder))
  fs.cpSync(p.dir, path.join(p.top, 'copy'), { recursive: true })
  const early = at('copy', 'run')
  assert.equal(await early.code, 2)
  assert.match(early.err.join('\n'), /the rows in .* were copied from .*shop, which has them still/)

  fs.renameSync(p.dir, path.join(p.top, 'moved'))
  const m = at('moved', 'run', '--json')
  await until('up where it moved', () => m.out.some((l) => l.includes('"ready"')))
  const got = at('moved', 'get', 'orders', 'o-1')
  assert.equal(await got.code, 0)
  assert.deepEqual(got.out, ['1'])
  // The copy's rows are no other folder's now, but their project is up.
  const late = at('copy', 'run')
  assert.equal(await late.code, 2)
  assert.match(late.err.join('\n'), /this folder's project, shop-[0-9a-f]{8}, runs from .*moved/)
  m.child.kill('SIGINT')
  assert.equal(await m.code, 0)
})

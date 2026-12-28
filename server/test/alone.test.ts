// A server of its folder's own (cli/DESIGN.md 2.2; spec/CONFIG.md pick 18), started in this process
// with nothing set: the process is in the run it took from then on, its client too, and a start that
// fails gives its place back. That lasts, so this file is a process of its own; the working folder,
// the home folder and the directory's port are the test's. By `node` alone: cli/test/node.test.ts.
import { after, test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { FeroError, fero, type ServerOpened } from '../index.ts'
import { doors, folderOf, inFolder, openDoor } from '../folder.ts'
import { hostSeam } from '../line.ts'
import { settingsNow } from '../shell.ts'
import { liveClient } from '../../client/src/live.ts'
import { endAll, port, until } from './real.ts'

const LIMIT = { timeout: 60_000 }
const top = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'fero-alone-')))
const was = process.cwd()
process.env['HOME'] = top
process.env['FERO_RENDEZVOUS'] = `127.0.0.1:${await port()}`
for (const k of ['FERO_HOSTS', 'FERO_PROJECT', 'FERO_RUN']) Reflect.deleteProperty(process.env, k)
after(() => {
  endAll()
  process.chdir(was)
  fs.rmSync(top, { recursive: true, force: true })
})
/** Goes to a project's folder of its own, and gives it. */
const goTo = (name: string): string => {
  const d = path.join(top, name)
  fs.mkdirSync(d)
  fs.writeFileSync(path.join(d, 'package.json'), '{}')
  process.chdir(d)
  return d
}
const client = (name: string, more = {}): Promise<{ data: Record<string, { get(): Promise<unknown> }>, set(at: string[], value: unknown): PromiseLike<unknown>, close(): Promise<boolean> }> =>
  fero(name, more) as never

test('beside a run that is up, a process is in the next one from then on: its client, and each server it starts again', LIMIT, async () => {
  const d = goTo('shop')
  // Another process has the first run.
  const one = await inFolder({ home: { folder: d, project: 'shop' }, project: 'shop', run: undefined }, 'orders')
  one.up(() => null)
  const project = { project: 'shop' }
  const [served, orders] = await Promise.all([fero('orders', { server: true, ...project }) as Promise<ServerOpened>, client('orders')])
  assert.deepEqual([settingsNow()?.project, settingsNow()?.dir, liveClient()?.project], ['shop@2', path.join(folderOf(d, '2'), 'm1'), 'shop@2'], 'a client opened with the server waits for its run')
  await orders.set(['k'], 1)
  await until('the server has its write', () => JSON.stringify(served.data.get()) === '{"k":1}')
  await (await fero('bills', { server: true, ...project })).close()
  await orders.close()
  await served.close()
  assert.deepEqual([settingsNow(), liveClient()], [null, null])
  assert.deepEqual(fs.readdirSync(doors()), ['shop.d'], 'its door is closed')

  // A client alone is of that run still, and waits for its server.
  const reads = client('orders', project)
  assert.equal(liveClient()?.project, 'shop@2')
  const again = await fero('orders', { server: true, ...project }) as ServerOpened
  assert.equal(settingsNow()?.project, 'shop@2')
  assert.equal(await (await reads).data['k']?.get(), 1)
  await (await reads).close()
  await again.close()

  // One set by hand is not: its rows are of one project, whichever run the process took before.
  fs.mkdirSync(path.join(d, 'hand'))
  const hand = await fero('orders', { server: true, ...project, hosts: [`127.0.0.1:${await port()}`], me: 0, dir: path.join(d, 'hand') }) as ServerOpened
  assert.equal(settingsNow()?.project, 'shop')
  await (await client('orders', project)).close()
  await hand.close()
  const last = await fero('orders', { server: true, ...project })
  assert.equal(settingsNow()?.project, 'shop@2')
  await last.close()
  one.end()
})

test('a client of another project is in none of its process\'s runs, and a server beside it is of its project, its rows the folder\'s', LIMIT, async () => {
  const d = goTo('beside')
  const reads = client('orders', { project: 'market' })
  const served = await fero('orders', { server: true }) as ServerOpened
  assert.deepEqual([settingsNow()?.project, settingsNow()?.dir], ['market', path.join(folderOf(d, '1'), 'm1')])
  await (await reads).close()
  await served.close()
})

test('a start that fails has said where the rows are, gives its place back, and is told as it was: the next has the same run', LIMIT, async (t) => {
  const d = goTo('fails')
  const said = t.mock.method(console, 'error', () => {})
  hostSeam({ open: () => { throw Object.assign(new Error('no such file'), { code: 'ERR_DLOPEN_FAILED' }) } })
  try {
    await assert.rejects(fero('orders', { server: true, project: 'fails' }), (e: unknown) => !(e instanceof FeroError) && (e as Error).message === 'no such file', 'the system\'s own words, by no code of fero\'s')
  } finally {
    hostSeam(null)
  }
  assert.deepEqual(said.mock.calls.map((c) => c.arguments), [[`fero: this folder's server; its rows are kept in ${folderOf(d, '1')}`]])
  assert.deepEqual(fs.readdirSync(doors()), [])
  const door = await openDoor('fails')
  door?.close()
  await (await fero('orders', { server: true, project: 'fails' })).close()
})

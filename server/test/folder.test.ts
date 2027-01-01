// A run's place in its project's folder (server/folder.ts), each folder, and the home folder its
// door is in, one of this file's own.
import { after, test } from 'node:test'
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import fs from 'node:fs'
import net from 'node:net'
import os from 'node:os'
import path from 'node:path'
import { FeroError } from '../../client/src/error.ts'
import { type Home, type Place, type Wanted, askRun, doors, inFolder, openDoor, takePlace } from '../folder.ts'

const top = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-folder-'))
process.env['HOME'] = top
after(() => { fs.rmSync(top, { recursive: true, force: true }) })

const SHOP = 'shop-0a1b2c3d'
const scratch = (): string => fs.mkdtempSync(path.join(top, 'd-'))
const home = (folder: string, project = SHOP): Home => ({ folder, project })
/** Takes the place of a run of `folder`, and lets it go. */
const took = async (folder: string, more: Partial<Wanted> = {}): Promise<Place> => {
  const p = await takePlace({ home: home(folder), project: SHOP, run: undefined, ...more }, 'orders')
  p.door?.close()
  return p
}
const isConfig = (re: RegExp) => (e: unknown): boolean => e instanceof FeroError && e.code === 'config' && re.test(e.message)

test('a run keeps its ports, and has as many servers as last time, or as it is told', async () => {
  const d = scratch()
  const a = await took(d, { servers: 3 })
  assert.deepEqual([a.run, a.project, path.relative(d, a.folder).split(path.sep)[0]], ['1', SHOP, '.fero'])
  assert.equal(new Set(a.hosts).size, 3)
  for (const h of a.hosts) assert.match(h, /^127\.0\.0\.1:(2[1-9]|3[01])\d{3}$/)
  assert.deepEqual((await took(d)).hosts, a.hosts, 'the same run again')
  const five = await took(d, { servers: 5 })
  assert.deepEqual([five.hosts.slice(0, 3), new Set(five.hosts).size], [a.hosts, 5], 'two more beside them')
  assert.deepEqual((await took(d, { servers: 2 })).hosts, a.hosts.slice(0, 2))
  assert.deepEqual((await took(d)).hosts, a.hosts.slice(0, 2), 'as many as last time')
  const b = await took(d, { run: 'b' })
  assert.deepEqual([b.project, b.hosts.length], [`${SHOP}@b`, 1], 'one server when nothing is said')
  assert.deepEqual(fs.readdirSync(doors()), [], 'a place let go, or refused, leaves no door')
})

test('every name above the rows is flushed before a server starts, at each start', async (t) => {
  const d = scratch()
  const real = fs.fsyncSync
  let flushed: number[] = []
  fs.fsyncSync = (fd) => { flushed.push(fs.fstatSync(fd).ino); real(fd) }
  t.after(() => { fs.fsyncSync = real })
  for (const when of ['the first start', 'one that found its folders there']) {
    flushed = []
    await took(d, { servers: 3 })
    const ino = (f: string): number => fs.statSync(path.join(d, f)).ino
    assert.deepEqual(flushed.slice(-2), ['.fero', '.'].map(ino), when)
    if (when === 'the first start') assert.deepEqual(flushed.slice(0, -2), ['.fero/project.json', '.fero/1/run.json'].map(ino), when)
  }
})

test('a port another program took is named, and stops only the servers that need it', async () => {
  const d = scratch()
  const { hosts } = await took(d, { servers: 3 })
  const takes = async (h = ''): Promise<net.Server> => {
    const s = net.createServer()
    await new Promise<void>((resolve) => { s.listen(Number(h.split(':')[1]), '127.0.0.1', resolve) })
    return s
  }
  const second = await takes(hosts[1])
  await assert.rejects(took(d), isConfig(new RegExp(`${hosts[1]}, the address of the run in .*, is taken`)))
  const lone = await inFolder({ home: home(d), project: SHOP, run: undefined }, 'orders')
  lone.end()
  const first = await takes(hosts[0])
  await assert.rejects(inFolder({ home: home(d), project: SHOP, run: undefined }, 'orders'), isConfig(new RegExp(`${hosts[0]}, the address of the run in .*, is taken`)))
  second.close()
  first.close()
})

test('what stops a place being taken is a config error, and leaves no door', async () => {
  const d = scratch()
  const { folder } = await took(d)
  fs.rmSync(folder, { recursive: true })
  fs.writeFileSync(folder, '')
  await assert.rejects(took(d), isConfig(/no run could start in .*EEXIST/))
  const file = scratch()
  fs.writeFileSync(path.join(file, '.fero'), '')
  await assert.rejects(took(file), isConfig(/no run could start in /))
  assert.deepEqual(fs.readdirSync(doors()), [])
})

test('a run whose servers had a folder each, as an older fero kept them, is refused and stays as it is', async () => {
  const d = scratch()
  const { folder } = await took(d)
  // The first may have been deleted by hand.
  for (const m of ['m2', 'm1']) {
    fs.mkdirSync(path.join(folder, m, 'data'), { recursive: true })
    await assert.rejects(took(d), (e) => e instanceof FeroError && e.code === 'dir-version' && /a folder for each server, m1 and on/.test(e.message))
    assert.ok(fs.existsSync(path.join(folder, m, 'data')))
  }
  assert.equal((await took(d, { run: 'b' })).run, 'b')
})

/** A process that opens the door of the project it is told, `''` for none, and says whether it has it. */
const OPENS = `
const { openDoor } = await import(${JSON.stringify(new URL('../folder.ts', import.meta.url).href)})
let door = null
process.on('message', async (project) => {
  door?.close()
  door = project === '' ? null : await openDoor(project)
  process.send(door !== null)
})
`

test('of three processes that start at once after a hard kill, one has the door', { timeout: 60_000 }, async (t) => {
  const three = [1, 2, 3].map(() => spawn(process.execPath, ['--input-type=module', '-e', OPENS], { stdio: ['ignore', 'inherit', 'inherit', 'ipc'] }))
  t.after(() => { for (const c of three) c.kill() })
  const all = (project: string): Promise<unknown[]> => Promise.all(three.map((c) => new Promise((resolve) => { c.once('message', resolve).send(project) })))
  const file = path.join(doors(), `${SHOP}.d`)
  for (let n = 0; n < 200; n++) {
    // What a run that was killed leaves: its door, and a socket in it where nobody listens.
    const s = net.createServer()
    fs.mkdirSync(file, { recursive: true })
    await new Promise<void>((resolve) => { s.listen(path.join(top, 's'), resolve) })
    fs.renameSync(path.join(top, 's'), path.join(file, 'dead'))
    s.close()
    assert.deepEqual((await all(SHOP)).sort(), [false, false, true], `round ${n}`)
    assert.equal(await openDoor(SHOP), null, 'it is found there')
    await all('')
    assert.deepEqual(fs.readdirSync(doors()), [])
  }
})

test('a folder keeps its rows\' project, is never committed, and refuses rows that were copied', async () => {
  const d = scratch()
  const file = path.join(d, '.fero', 'project.json')
  const kept = (): unknown => JSON.parse(fs.readFileSync(file, 'utf8'))
  await took(d)
  assert.deepEqual(kept(), { project: SHOP, folder: d })
  assert.equal(fs.readFileSync(path.join(d, '.fero', '.gitignore'), 'utf8'), '*\n')
  assert.equal(fs.statSync(path.join(d, '.fero')).mode & 0o777, 0o700, 'its owner\'s alone')
  fs.writeFileSync(file, JSON.stringify({ project: SHOP, folder: '/old' }))
  await took(d)
  assert.deepEqual(kept(), { project: SHOP, folder: d }, 'it moved')
  await assert.rejects(took(d, { home: home(d, 'shop-99999999') }), isConfig(/the rows in .* were copied from/))
})

test('the first run that is not up is taken; one that is up, or another folder\'s, is refused by its name', async () => {
  const d = scratch()
  const one = await takePlace({ home: home(d), project: SHOP, run: undefined }, 'orders')
  one.door?.answer(() => ({ project: SHOP, run: '1', home: d, dir: one.folder, file: 'server.ts', pid: 1, since: 0, servers: [] }))
  assert.equal((await took(d)).run, '2')
  await assert.rejects(took(d, { run: '1' }), isConfig(/the run 1 of this folder is up already/))
  await assert.rejects(took(scratch()), isConfig(/this folder's project, shop-0a1b2c3d, runs from /))
  one.door?.close()
  assert.equal((await took(d)).run, '1')
})

test('a server of its folder\'s own answers at its door, and goes on with the rows of three', async () => {
  const d = scratch()
  const at = await inFolder({ home: home(d), project: SHOP, run: undefined }, 'orders')
  assert.deepEqual([at.run, at.settings.project, at.settings.me], ['1', SHOP, 0])
  assert.ok(fs.statSync(at.settings.dir).isDirectory())
  at.up(() => null)
  const s = await askRun(SHOP)
  assert.ok(s !== 'silent')
  assert.deepEqual([s?.home, s?.pid, s?.servers.map((x) => [x.server, x.address, x.state])], [d, process.pid, [[1, at.settings.hosts[0], 'starting']]])
  at.end()
  const three = scratch()
  const { folder, hosts } = await took(three, { servers: 3 })
  const lone = await inFolder({ home: home(three), project: SHOP, run: undefined }, 'orders')
  assert.deepEqual([lone.settings.dir, lone.settings.hosts], [folder, hosts.slice(0, 1)])
  lone.end()
  assert.deepEqual((await took(three)).hosts, hosts, 'the next fero run has three again')
  assert.deepEqual(fs.readdirSync(doors()), [])
})

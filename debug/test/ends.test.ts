// What `fero debug` says of things that did not end well (debug/DESIGN.md 2.2): a write the leader
// turned down, a call that still runs, one its server died under, and a folder with no recording.
import { after, test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fero, op } from '../../server/index.ts'
import { endAll, ownDir, port, until } from '../../server/test/real.ts'
import type { Entry } from '../types.ts'
import { Folders, NotHere } from '../words.ts'

const scratch = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-debug-ends-'))
after(() => { endAll(); fs.rmSync(scratch, { recursive: true, force: true }) })

const SERVER = path.join(scratch, 'server.ts')
fs.writeFileSync(SERVER, `import { fero } from ${JSON.stringify(path.join(import.meta.dirname, '..', '..', 'server', 'index.ts'))}
const [dir, host, ...tables] = process.argv.slice(2)
const at = { server: true, project: 'debug-ends', hosts: [host], me: 0, dir }
const wait = (ms) => new Promise((ok) => setTimeout(ok, ms))
await fero('jobs', { ...at, methods: {
  put: { at: 'row', async run(n, ctx) { await ctx.at.set({ n }) } },
  slow: { at: 'row', async run(ms, ctx) { for (const end = Date.now() + ms; Date.now() < end;); await ctx.at.set(ms) } },
  look: { at: 'row', async run(_, ctx) { return (await ctx.at.get()) === undefined } },
  pause: async (ms) => { await wait(ms); return 'paused' },
} })
await fero('notes', at)
const mine = []
for (const t of tables) mine.push(await fero(t, { ...at, check: (next) => next === undefined || next.n >= 0 || 'n is ' + next.n }))
// What its own code writes, each time it is told to: a third of it is refused.
let round = 0
process.on('SIGUSR2', async () => {
  round++
  await Promise.allSettled(mine.map((t, i) => t.set(['a'], { n: (round + i) % 3 === 0 ? -100 * round - i : 100 * round + i })))
  console.log('round ' + round)
})
console.log('up')
`)
const serve = async (dir: string, host: string, ...tables: string[]) => {
  const s = fero.spawn(SERVER, [dir, host, ...tables])
  await until('a server', () => s.out.includes('up'))
  return s
}

type Any = any
const last = (look: Folders, table: string): Entry => { look.more(); return look.list({ table, last: 1 }).entries[0]! }

test('a folder with no recording has the changes, and says nothing of who asked', { timeout: 60_000 }, async (t) => {
  const dir = ownDir(scratch), host = `127.0.0.1:${await port()}`
  const server = await serve(dir, host), jobs = await fero('jobs', { project: 'debug-ends', hosts: [host] }) as Any
  t.after(() => { server.child.kill('SIGKILL') })
  await jobs.data.a.put(1)
  await jobs.data.a.look(0)
  await jobs.data.pause(1)
  await sleep(20)
  await assert.rejects(jobs.data.a.n.set(2), { code: 'methods-only' })
  await sleep(1100)
  const whole = new Folders([dir]), all = whole.list({ table: 'jobs' }).entries
  assert.deepEqual(all.map((e) => [e.call?.method, e.end, e.code, e.reason]), [['put', 'done', null, null], ['look', 'done', null, null], ['pause', 'done', null, null], [undefined, 'refused', 'methods-only', 'put, slow, look, pause']])
  const copy = path.join(scratch, 'copy')
  fs.cpSync(dir, copy, { recursive: true, filter: (from) => path.basename(from) !== 'runs' })
  const bare = new Folders([copy]), { entries: [put, ...more], recorded } = bare.list({ table: 'jobs' })
  assert.deepEqual([put?.by, put?.call, put?.end, put?.changes, more, recorded], [null, { method: null, arg: undefined }, 'done', all[0]?.changes, [], null])
  assert.deepEqual(bare.row(put!.at).value, { n: 1 })
  // The name the call had is that of the line it was taken by, which is still there.
  assert.deepEqual([bare.show(all[0]!.at).entry.end, bare.show(all[0]!.at).steps.map((s) => s.what)], ['gone', ['logged', 'copied']])
  for (const at of ['jobs/0/999.0', 'jobs/-/1.x.1']) assert.throws(() => bare.show(at), NotHere)
  assert.throws(() => bare.row(all[3]!.at), NotHere)
  for (const f of [whole, bare]) f.close()
  await jobs.close()
})

test('what the leader turned down, a call that still runs, and one its server died under', { timeout: 60_000 }, async (t) => {
  const dir = ownDir(scratch), host = `127.0.0.1:${await port()}`, at = { project: 'debug-ends', hosts: [host] }
  const server = await serve(dir, host), notes = await fero('notes', at) as Any, jobs = await fero('jobs', at) as Any, look = new Folders([dir])
  t.after(() => { look.close(); server.child.kill('SIGKILL') })
  const { a, b } = notes.data
  await a.set({ n: 5, text: 'tea', list: [1], in: { x: 1 } })
  const { version } = await a.get({ version: true })
  const asked: readonly (readonly [row: string, what: string, ask: () => Promise<unknown>])[] = [
    ['a', 'version', () => a.n.set(6, { if: { version } })],
    ['a', 'the same version, now old', () => a.n.set(7, { if: { version } })],
    ['a', 'equals', () => a.set({ n: 8 }, { if: { equals: 8 } })],
    ['a', 'absent, and there', () => a.set({ n: 8 }, { if: { absent: true } })],
    ['b', 'present, and not there', () => b.set({ n: 8 }, { if: { present: true } })],
    ['b', 'a field of no row', () => b.n.set(8)],
    ['a', 'a field in no field', () => a.out.x.set(8)],
    ['a', 'a number on a text', () => a.text.set(op.max(8))],
    ['a', 'under', () => a.n.set(op.incr(-7, { min: 0 }))],
    ['a', 'over', () => a.n.set(op.incr(1, { min: 0, max: 6 }))],
    ['a', 'neither', () => a.n.set(op.incr(1, { min: 0, max: 7 }))],
    ['a', 'a push on an object', () => a.in.set(op.push(1))],
    ['a', 'a push', () => a.list.set(op.push(1, 2))],
    ['a', 'a merge', () => a.set(op.merge({ more: 1 }))],
    ['b', 'remove what is not there', () => b.remove({ if: { present: true } })],
  ]
  const heard: (string | null)[] = []
  for (const [,, ask] of asked) heard.push(await ask().then(() => null, (e) => e.code))
  await sleep(1100)
  look.more()
  // Two rows may be of two threads, whose clocks tick each for itself.
  for (const row of ['a', 'b']) {
    const codes = look.list({ table: 'notes', row: [row] }).entries.slice(row === 'a' ? 1 : 0).map((e) => e.code)
    assert.deepEqual(codes.map((code, i) => [asked.filter(([of]) => of === row)[i]?.[1], code]), asked.flatMap(([of, what], i) => (of === row ? [[what, heard[i]]] : [])))
  }
  assert.ok(new Set(heard).size >= 4, heard.join())

  const pause = jobs.data.pause(2500)
  await sleep(1500)
  const runs = last(look, 'jobs')
  assert.deepEqual([runs.call?.method, runs.end], ['pause', null])
  await pause
  await until('its end', () => last(look, 'jobs').end !== null)
  assert.equal(look.show(runs.at).entry.returned, 'paused', 'known by the name it had')

  jobs.data.j.slow(60_000).catch(() => {})
  await sleep(1500)
  const slow = last(look, 'jobs')
  assert.deepEqual([slow.call?.method, slow.end], ['slow', null])
  server.child.kill('SIGKILL')
  await server.exited
  // A server touches its record each second: this one has not for a while.
  const log = path.join(dir, 'data', '#log'), record = fs.readdirSync(log).find((n) => !n.includes('-'))!
  assert.equal(last(look, 'jobs').end, null)
  fs.utimesSync(path.join(log, record), 0, Date.now() / 1000 - 11)
  const cut = last(look, 'jobs')
  assert.deepEqual([cut.at, cut.call?.method, cut.end, cut.changes], [slow.at, 'slow', 'gone', []])
})

test('a server\'s own writes, passed on to the one that leads and then to the next that does', { timeout: 60_000 }, async (t) => {
  const dir = ownDir(scratch), tables = ['t0', 't1', 't2', 't3', 't4', 't5'], servers: Any[] = [], hosts: string[] = []
  for (let i = 0; i < 3; i++) {
    hosts.push(`127.0.0.1:${await port()}`)
    servers.push(await serve(dir, hosts[i]!, ...tables))
  }
  t.after(() => { for (const s of servers) s.child.kill('SIGKILL') })
  const [a, ...others] = servers
  const round = async (n: number): Promise<void> => {
    for (const s of others) s.child.kill('SIGUSR2')
    await until(`round ${n}`, () => others.every((s) => s.out.includes(`round ${n}`)))
  }
  await round(1)
  // Its recording is on the disk a little later, and is then not lost with it.
  await sleep(500)
  a.child.kill('SIGKILL')
  await a.exited
  await round(2)
  await round(3)
  await sleep(1100)
  const look = new Folders([dir]), met = new Set<string>()
  for (const e of tables.flatMap((table) => look.list({ table }).entries)) {
    const { n } = e.changes[0]!.value as { n: number }, { steps } = look.show(e.at)
    assert.deepEqual([e.by, e.end, e.code, e.reason], ['server', ...n < 0 ? ['refused', 'rule', `n is ${n}`] : ['done', null, null]], `${n}`)
    const asked = steps.find((s) => s.what === 'asked')!, told = steps.findLast((s) => s.what === 'told'), on = steps.findLast((s) => s.what === 'passed on')
    if (told === undefined) continue
    assert.ok(steps.every((s) => s.what !== 'told' || s.time! >= asked.time!), `${n} was told after it was asked`)
    // Each copy but the last was told to come again.
    assert.deepEqual([told.code, told.reason], [e.code, e.reason])
    met.add(on!.server!)
  }
  assert.ok(met.has(hosts[0]!) && met.size > 1, `${[...met]}: the first led, and then one of the others`)
  look.close()
})

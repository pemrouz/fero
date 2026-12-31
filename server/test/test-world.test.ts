// `fero.world()` (spec/WORLD.md 7), used as an app's own test uses it. T10, one jump of time
// against single milliseconds, is crates/solo/tests/run.rs's, and T11 is examples/16-test-world.
import './solo.ts'
import { afterEach, test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import net from 'node:net'
import { fero, FeroError, op } from '../index.ts'
import type { World, WorldOpts } from '../test-world/world.ts'
import { Core } from '../test-world/core.ts'
import { liveClient, stopClient } from '../../client/src/live.ts'

/** The start of 2030 in UTC: when a world begins. */
const START = Date.UTC(2030, 0, 1)

let last: World | null = null
const begin = (o?: WorldOpts): World => (last = fero.world(o))
afterEach(async () => { await last?.close(); last = null })
/** The world's time since it began. */
const at = (): number => fero.now() - START

/** What `p` was refused with. */
const refusal = async (p: PromiseLike<unknown>): Promise<FeroError> => {
  const e = await Promise.resolve(p).then(() => 'nothing', (x: unknown) => x)
  assert.ok(e instanceof FeroError, `refused, not ${String(e)}`)
  return e
}
/** A resource opened by a server, and by a client; any rows. */
const both = async (name: string, opts: object = { server: true }): Promise<[any, any]> => [await fero(name, opts as any), await fero(name)]

/** `add` adds to its row and gives the time it ran at; `hang` never ends. */
const methods = {
  add: { at: 'row', async run(by: number, ctx: any) { await ctx.at.set({ n: ((await ctx.at.get())?.n ?? 0) + by }); return ctx.now() } },
  hang: () => new Promise(() => {}),
}

test('T1: an open, a write, a read, a call, a check, a reader, a deriver and a link finish with no time passing', async () => {
  begin()
  const [stock, client] = await both('stock', { server: true, check: (next: any) => next === undefined || next.n >= 0 || 'below none' })
  const [, shop] = await both('shop', { methods })
  const [sums, total] = await both('sums')
  fero.derive(stock, sums, (e: any) => { if (e.value !== undefined) sums.set(['all'], op.incr(e.value.n), { from: e }) }, { name: 'sums' })
  const seen: unknown[] = []
  client.data.a.connect((v: unknown) => { seen.push(v) })
  const summed = new Promise<void>((ok) => { total.data.all.connect((v: unknown) => { if (v === 3) ok() }) })

  const ack = await client.set(['a'], { n: 1 })
  assert.equal((await stock.set(['a'], { n: 2 })).version > ack.version, true)
  assert.deepEqual(await client.data.a.get(), { n: 2 })
  assert.equal((await refusal(client.set(['a'], { n: -1 }))).reason, 'below none')
  assert.equal(await shop.data.x.add(3), START, 'a method is told the world\'s time')
  assert.deepEqual(await shop.data.x.get(), { n: 3 })
  const told: number[] = []
  for await (const { rec } of client.data.changes({ from: 'earliest', to: 'latest' })) told.push(rec.value.n)
  assert.deepEqual(told, [1, 2])
  await summed
  assert.deepEqual(seen.at(-1), { n: 2 })
  assert.equal(at(), 0)
})

test('T2: a row with a ttl is there 1 ms before its end and gone at it, on the server, by a get and on a link', async () => {
  const world = begin()
  const [seats, client] = await both('seats')
  const seen: [number, unknown][] = []
  client.data.a1.connect((v: unknown) => { seen.push([at(), v]) })
  for (const round of [1, 2]) {
    await client.set(['a1'], 'ada', { ttl: '10m' })
    await world.advance('5m')
    await world.advance(5 * 60_000 - 1)
    assert.deepEqual([seats.data.a1.get(), await client.data.a1.get()], ['ada', 'ada'], `round ${round}: there`)
    await world.advance(1)
    assert.deepEqual([seats.data.a1.get(), await client.data.a1.get()], [undefined, undefined], `round ${round}: gone`)
  }
  assert.deepEqual(seen.filter(([, v]) => v !== undefined), [[0, 'ada'], [600_000, 'ada']])
  assert.deepEqual(seen.filter(([t, v]) => t > 0 && v === undefined).map(([t]) => t), [600_000, 1_200_000])
})

test('T3: timers, a ttl and a call\'s timeout happen in time order, each at its time, and a write in a timer is answered before the next (world.6)', async () => {
  const world = begin()
  const [, client] = await both('stock')
  const [, shop] = await both('shop', { methods })
  const log: [string, number][] = []
  const saw = (what: string): void => { log.push([what, at()]) }
  await client.set(['held'], 1, { ttl: 2_000 })
  client.data.held.connect((v: unknown) => { if (v === undefined) saw('the ttl') })
  const hung = refusal(shop.data.hang(null, { timeout: 3_100 })).then((e) => { saw(e.code) })
  setTimeout(() => { saw('third') }, 4_000)
  setTimeout(() => { saw('first'); void client.set(['k'], 1).then(() => { saw('its write') }) }, 1_000)
  setTimeout(() => { saw('first again') }, 1_000)
  setTimeout(() => { saw('second'); assert.equal(Date.now(), START + 2_500) }, 2_500)
  const beats: number[] = []
  const beat = setInterval(() => { if (beats.push(at()) === 3) clearInterval(beat) }, 1_500)
  setTimeout(() => { saw('never') }, 5_001)
  await world.advance('5s')
  await hung
  assert.deepEqual(log, [
    ['first', 1_000], ['its write', 1_000], ['first again', 1_000], ['the ttl', 2_000], ['second', 2_500], ['timeout', 3_100], ['third', 4_000],
  ])
  assert.deepEqual(beats, [1_500, 3_000, 4_500])
  assert.equal(at(), 5_000)
})

/** A scenario of 200 writes and calls whose order and values come from the world alone; gives all that it told, and the journal. */
const scenario = async (seed: number): Promise<{ told: unknown[], ids: string[], journal: Uint8Array }> => {
  const world = begin({ seed })
  const [, client] = await both('stock')
  const [, shop] = await both('shop', { methods })
  const told: unknown[] = [], ids: string[] = []
  for (let i = 0; i < 200; i++) {
    const id = fero.id()
    ids.push(id, crypto.randomUUID())
    const key = `k${Math.floor(Math.random() * 20)}`
    const did = i % 4 === 3 ? shop.data[key].add(i) : i % 7 === 6 ? client.remove([key]) : client.set([key], { id, i }, i % 5 === 0 ? { ttl: '1m' } : undefined)
    told.push(await Promise.resolve(did).then((a) => a, (e: FeroError) => [e.code, e.outcome]))
    if (i % 10 === 0) await world.advance(Math.floor(Math.random() * 20_000))
  }
  for await (const c of client.data.changes({ from: 'earliest', to: 'latest' })) told.push(c.rec)
  // The core is the world's own, so its journal is read as the world lets it go.
  let journal = new Uint8Array()
  const end = Core.prototype.end
  Core.prototype.end = function (this: Core) { journal = this.journal().slice(); end.call(this) }
  try { await world.close() } finally { Core.prototype.end = end }
  return { told, ids, journal }
}

test('T4: one seed gives the same ids, versions, answers and journal, and another seed others (world.2)', async () => {
  const [one, again, other] = [await scenario(7), await scenario(7), await scenario(8)]
  assert.equal(new Set(one.ids).size, 400)
  assert.deepEqual(again.told, one.told)
  assert.deepEqual(again.ids, one.ids)
  assert.ok(one.journal.length > 10_000 && Buffer.compare(one.journal, again.journal) === 0, 'the journal, byte for byte')
  assert.equal(one.ids.filter((id) => other.ids.includes(id)).length, 0)
})

test('T5: a client\'s open of a name no server opened is unbound and sends nothing; one after the server\'s ask is taken (world.1)', async () => {
  begin()
  const e = await refusal(fero('stock'))
  assert.deepEqual([e.code, e.outcome], ['unbound', 'refused'])
  assert.match(String(e.hint), /Open its server in this world first/)
  assert.equal(liveClient(), null, 'no client was made, so no link')
  const server = fero('stock', { server: true })
  const client = await fero('stock') as any
  await client.data.a.set(1)
  assert.equal(((await server) as any).data.a.get(), 1)
})

test('T6: close() tells what waits, puts the clocks back, and the next world has no row of this one', async () => {
  const now = (): unknown[] => [Date, setTimeout, setInterval, clearTimeout, clearInterval, performance.now, Math.random, crypto.getRandomValues, crypto.randomUUID]
  const own = [performance, crypto].map((on) => Object.keys(on).length)
  const was = now()
  const world = begin()
  now().forEach((v, i) => { assert.notEqual(v, was[i], `the ${i}th is the world's`) })

  const [, client] = await both('stock')
  const [, shop] = await both('shop', { methods })
  await client.data.a.set(1)
  const waits = [shop.data.hang(), fero('other', { server: true }), world.advance('1h')].map(refusal)
  // As at any close, a reader's loop ends.
  const loop = (async () => { for await (const c of client.data.changes()) void c })()
  let late = false
  setTimeout(() => { late = true }, 1)
  await world.close()
  assert.deepEqual((await Promise.all(waits)).map((e) => e.code), ['closed', 'closed', 'closed'])
  await loop
  assert.equal((await refusal(world.advance(1))).code, 'closed')
  assert.equal((await refusal(client.data.a.get())).code, 'closed')
  assert.deepEqual(now(), was)
  assert.deepEqual([performance, crypto].map((on) => Object.keys(on).length), own, 'and no name was left on them')
  await new Promise((ok) => { setTimeout(ok, 5) })
  assert.equal(late, false, 'a timer of the world went with it')

  begin()
  const [next] = await both('stock')
  assert.equal(next.data.a.get(), undefined)
})

test('T7: a second world, one in a process with a live client, and an option it does not know are refused', async () => {
  const refused = (f: () => unknown, detail: RegExp): void => { assert.throws(f, (e: FeroError) => e.code === 'config' && detail.test(e.message)) }
  begin()
  refused(() => fero.world(), /second world/)
  await last?.close()
  assert.equal(await last?.close(), undefined, 'closed once more')
  for (const [o, detail] of [[{ sed: 1 }, /sed/], [{ seed: -1 }, /seed/], [{ seed: 0.5 }, /seed/], [{ start: 'noon' }, /start/], [{ start: -1 }, /start/]] as const) refused(() => fero.world(o as WorldOpts), detail)
  const live = refusal(fero('stock', { hosts: ['127.0.0.1:9'], project: 'x' }))
  refused(() => fero.world(), /live server or client/)
  stopClient()
  assert.equal((await live).code, 'closed')
  assert.equal(begin({ start: new Date(5_000), seed: 0 }).now(), 5_000)
})

test('T8: a server\'s open with its hosts, copies and a dir runs unchanged, and makes no file and no port', async () => {
  begin()
  const dir = `${process.cwd()}/no-such-dir-of-a-test-world`
  const [server, client] = await both('stock', { server: true, hosts: ['127.0.0.1:47811', '127.0.0.1:47812', '127.0.0.1:47813'], me: 0, dir, project: 'shop', copies: 3 })
  await client.data.a.set(1)
  assert.equal(server.data.a.get(), 1)
  assert.equal(fs.existsSync(dir), false)
  const refusedDial = await new Promise((ok) => { net.connect(47811, '127.0.0.1').once('connect', () => { ok(false) }).once('error', () => { ok(true) }) })
  assert.equal(refusedDial, true)
})

test('T9: a resource closed and opened again in one world has its rows, and a reader from the earliest gets every change', async () => {
  begin()
  const pad = 'x'.repeat(2_000)
  let [server, client] = await both('stock')
  for (let i = 0; i < 2_000; i++) await client.set([`k${i % 50}`], { n: i, pad })
  await client.close()
  await server.close();
  [server, client] = await both('stock')
  assert.deepEqual(server.data.k7.get(), { n: 39 * 50 + 7, pad })
  await client.data.k7.n.set(-1)
  const told: Record<string, number[]> = {}
  for await (const { rec } of client.data.changes({ from: 'earliest', to: 'latest' })) (told[rec.key[0]] ??= []).push(rec.value?.n ?? rec.value)
  // Each row's own in their order, which is all that rows of different partitions promise.
  const want = Object.fromEntries(Array.from({ length: 50 }, (_, k) => [`k${k}`, Array.from({ length: 40 }, (_, i) => i * 50 + k)]))
  want['k7']?.push(-1)
  assert.deepEqual(told, want)
})

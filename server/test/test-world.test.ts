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
import { slotOfText } from '../../client/src/codec/slot.ts'

/** The start of 2030 in UTC: when a world begins. */
const START = Date.UTC(2030, 0, 1)

let last: World | null = null
let seed = 1
const begin = (o?: WorldOpts): World => (last = fero.world({ seed, ...o }))
const end = async (): Promise<void> => { await last?.close(); last = null }
afterEach(end)
/** A test in 20 worlds, each of a seed of its own, so each with its own order of what a client is told. */
const seeds = (name: string, fn: () => Promise<void>): void => {
  test(name, async () => {
    for (seed = 1; seed <= 20; seed++) {
      await fn().catch((e: unknown) => { throw new Error(`seed ${seed}: ${e instanceof Error ? e.message : String(e)}`, { cause: e }) })
      await end()
    }
    seed = 1
  })
}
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

seeds('T1: an open, a write, a read, a call, a check, a reader, a deriver and a link finish with no time passing', async () => {
  const world = begin()
  const [stock, client] = await both('stock', { server: true, check: (next: any) => next === undefined || next.n >= 0 || 'below none' })
  const [, shop] = await both('shop', { methods })
  const [sums, total] = await both('sums')
  fero.derive(stock, sums, (e: any) => { if (e.value !== undefined) sums.set(['all'], op.incr(e.value.n), { from: e }) }, { name: 'sums' })
  const seen: unknown[] = []
  client.data.a.connect((v: unknown) => { seen.push(v) })
  const summed = new Promise<void>((ok) => { total.data.all.connect((v: unknown) => { if (v === 3) ok() }) })

  const ack = await client.set(['a'], { n: 1 })
  assert.equal((await stock.set(['a'], { n: 2 })).version > ack.version, true)
  // The write was the server's, so the client's own link may still be behind it.
  assert.deepEqual(await client.data.a.get({ fresh: true }), { n: 2 })
  assert.equal((await refusal(client.set(['a'], { n: -1 }))).reason, 'below none')
  assert.equal(await shop.data.x.add(3), START, 'a method is told the world\'s time')
  assert.deepEqual(await shop.data.x.get(), { n: 3 })
  const told: number[] = []
  for await (const { rec } of client.data.changes({ from: 'earliest', to: 'latest' })) told.push(rec.value.n)
  assert.deepEqual(told, [1, 2])
  await summed
  // Its link may still be behind: nothing left to happen, it is not.
  await world.advance(0)
  assert.deepEqual(seen.at(-1), { n: 2 })
  assert.equal(at(), 0)
})

seeds('T2: a row with a ttl is there 1 ms before its end and gone at it, on the server, by a get and on a link', async () => {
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

seeds('T3: timers, a ttl and a call\'s timeout happen in time order, each at its time, and a write in a timer is answered before the next (world.6)', async () => {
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

seeds('T5: a client\'s open of a name no server opened is unbound and sends nothing; one after the server\'s ask is taken (world.1)', async () => {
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

seeds('T6: close() tells what waits, puts the clocks back, and the next world has no row of this one', async () => {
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

seeds('T7: a second world, one in a process with a live client, and an option it does not know are refused', async () => {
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

seeds('T8: a server\'s open with its hosts, copies and a dir runs unchanged, and makes no file and no port', async () => {
  begin()
  const dir = `${process.cwd()}/no-such-dir-of-a-test-world`
  const [server, client] = await both('stock', { server: true, hosts: ['127.0.0.1:47811', '127.0.0.1:47812', '127.0.0.1:47813'], me: 0, dir, project: 'shop', copies: 3 })
  await client.data.a.set(1)
  assert.equal(server.data.a.get(), 1)
  assert.equal(fs.existsSync(dir), false)
  const refusedDial = await new Promise((ok) => { net.connect(47811, '127.0.0.1').once('connect', () => { ok(false) }).once('error', () => { ok(true) }) })
  assert.equal(refusedDial, true)
})

seeds('T9: a resource closed and opened again in one world has its rows, and a reader from the earliest gets every change', async () => {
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

// ── Rows a world begins with (spec/WORLD.md 4) ──────────────────────────────────────────────

const PRICES = { tea: { cents: 310 }, cake: { cents: 450, of: ['oat', 'plum'] }, 7: 'seven' }

seeds('T17: a name with rows and no server gives each to a client, takes its writes, and has no methods (world.4)', async () => {
  const given = structuredClone(PRICES)
  begin({ rows: { prices: given, none: {} } })
  const [a, b]: any[] = [await fero('prices'), await fero('prices')]
  assert.deepEqual(await a.data.cake.get(), PRICES.cake)
  const seen: any[] = []
  b.data.connect((rows: any) => { seen.push({ ...rows }) })
  await last?.advance(0)
  assert.deepEqual(seen.at(-1), PRICES)
  const told: Record<string, unknown[]> = {}
  for await (const { rec } of a.data.changes({ from: 'earliest', to: 'latest' })) (told[rec.key[0]] ??= []).push(rec.value)
  assert.deepEqual(told, { tea: [PRICES.tea], cake: [PRICES.cake], 7: ['seven'] })
  await a.data.tea.cents.set(320)
  await last?.advance(0)
  assert.deepEqual(seen.at(-1).tea, { cents: 320 })
  assert.equal((await refusal(a.data.tea.brew())).code, 'no-such-method')
  const none = new Promise((ok) => { fero('none').then((c: any) => { c.data.connect(ok) }, ok) })
  assert.deepEqual({ ...await none as object }, {})
  assert.equal(at(), 0)
  await end()
  begin({ rows: { prices: given } })
  assert.deepEqual(await (await fero('prices') as any).data.tea.get(), PRICES.tea, 'the write stayed in its world')
  assert.deepEqual(given, PRICES)
})

seeds('T18: a server that opens a name with rows has them from before, its methods and its check on top', async () => {
  begin({ rows: { prices: PRICES } })
  const opts = {
    server: true, check: (next: any) => next === undefined || next.cents >= 400 || 'too cheap',
    methods: { price: { at: 'row', run: async (cents: number | undefined, ctx: any) => { if (cents !== undefined) await ctx.at.cents.set(cents); return (await ctx.at.get()).cents } } },
  }
  const first = both('prices', opts)
  // An open beside it is answered with the rows there too.
  assert.deepEqual(await fero('prices', { server: true }).then(async (o: any) => { const rows = o.data.get(); await o.close(); return rows }), PRICES)
  let [server, client] = await first
  assert.deepEqual(server.data.get(), PRICES)
  assert.equal(await client.data.tea.price(), 310)
  assert.equal((await refusal(client.data.tea.price(320))).reason, 'too cheap')
  assert.equal(await client.data.tea.price(420), 420)
  await server.close()
  const waits = client.data.tea.get({ fresh: true })
  assert.equal(await Promise.race([waits, last?.advance('1s').then(() => 'nobody')]), 'nobody')
  ;[server, client] = await both('prices', opts)
  await last?.advance('2s')
  assert.deepEqual(await waits, { cents: 420 })
  assert.deepEqual(server.data.get(), { ...PRICES, tea: { cents: 420 } })
  // After a client's open the world serves the name itself: a server joins it, and brings nothing.
  await end()
  begin({ rows: { prices: PRICES } })
  await fero('prices')
  assert.equal((await refusal(fero('prices', opts as any))).code, 'config')
  assert.deepEqual((await fero('prices', { server: true }) as any).data.tea.get(), PRICES.tea)
})

test('T19: rows that are no object of objects are refused, and a row no write could write refuses its name alone', async () => {
  for (const [rows, detail] of [[3, /rows that are no object/], [[{}], /rows that are no object/], [{ prices: [1] }, /rows of prices/], [{ prices: 'prices.json' }, /rows of prices/]] as const) {
    assert.throws(() => fero.world({ rows } as unknown as WorldOpts), (e: FeroError) => e.code === 'config' && detail.test(e.message))
  }
  begin({ rows: { prices: { tea: { cents: () => 3 } }, stock: { a: 1 } } })
  assert.equal((await refusal(fero('prices'))).code, 'unencodable')
  assert.equal((await refusal(fero('prices', { server: true }))).code, 'unencodable')
  assert.equal(await (await fero('stock') as any).data.a.get(), 1)
})

const ROOMS = { general: { m1: { by: 'ana', text: 'hi' }, m2: { by: 'bob', text: 'ho' } }, help: { m1: { by: 'cy', text: 'help!' } } }
/** A link's rooms, as plain objects. */
const rooms = (rows: any): unknown => Object.fromEntries(Object.entries(rows).map(([k, v]) => [k, { ...v as object }]))

seeds('T20: rows in groups are linked, end, are written and called in a world as live', async () => {
  const world = begin()
  const [, chat] = await both('chat', { rows: 'grouped', methods: {
    say: { at: 'partition', run: async (text: string, ctx: any) => { const id = ctx.id(); await ctx.at[id].set({ by: 'ana', text }, text === 'psst' ? { ttl: '1m' } : {}); return id } },
    edit: { at: 'row', run: (text: string, ctx: any) => ctx.at.text.set(text).then(() => text) },
    clear: { at: 'partition', run: (_: unknown, ctx: any) => ctx.at.remove().then(() => 'gone') },
  } })
  const got: Record<string, any> = {}
  chat.data.general.connect((v: any) => { got['room'] = { ...v } })
  chat.data.connect((v: any) => { got['all'] = rooms(v) })
  const m1 = await chat.data.general.say('hi'), m2 = await chat.data.general.say('psst'), h1 = await chat.data.help.say('help!')
  chat.data.general[m1].connect((v: any) => { got['row'] = v })
  const [hi, psst, help] = ['hi', 'psst', 'help!'].map((text) => ({ by: 'ana', text }))
  await world.advance(59_999)
  assert.deepEqual(got, { room: { [m1]: hi, [m2]: psst }, all: { general: { [m1]: hi, [m2]: psst }, help: { [h1]: help } }, row: hi })
  await world.advance(1)
  assert.deepEqual([got['room'], await chat.data.general.get()], [{ [m1]: hi }, { [m1]: hi }])
  assert.equal(await chat.data.general[m1].edit('ho'), 'ho')
  assert.equal(await chat.data.help.clear(), 'gone')
  await world.advance(0)
  assert.deepEqual(got, { room: { [m1]: { by: 'ana', text: 'ho' } }, all: { general: { [m1]: { by: 'ana', text: 'ho' } } }, row: { by: 'ana', text: 'ho' } })
  assert.equal(await chat.data.help.get(), undefined)
})

seeds('T21: rooms a world begins with are found by a client with no server, and by a server with its methods on top (world.4)', async () => {
  begin({ rows: { chat: ROOMS } })
  const alone: any = await fero('chat', { rows: 'grouped' })
  assert.deepEqual([{ general: await alone.data.general.get(), help: await alone.data.help.get() }, await alone.data.general.m2.text.get()], [ROOMS, 'ho'])
  await alone.data.general.m2.remove()
  assert.deepEqual(await alone.data.general.get({ fresh: true }), { m1: ROOMS.general.m1 })
  // The first open's word holds for the name.
  assert.equal((await refusal(fero('chat', { server: true }))).code, 'config')
  await end()
  begin({ rows: { chat: ROOMS } })
  const [server, chat] = await both('chat', { rows: 'grouped', methods: { count: { at: 'partition', run: async (_: unknown, ctx: any) => Object.keys(await ctx.at.get()).length } } })
  assert.deepEqual(server.data.get(), ROOMS)
  assert.equal(await chat.data.general.count(), 2)
  await end()
  begin({ rows: { chat: { general: 'hi' }, stock: { a: 1 } } })
  const no = await refusal(fero('chat', { rows: 'grouped' }))
  assert.deepEqual([no.code, /the room general of chat, which is no object/.test(no.message)], ['config', true])
  assert.equal(await (await fero('stock') as any).data.a.get(), 1)
})

// ── The shuffle (spec/WORLD.md 9) ───────────────────────────────────────────────────────────

/** The first of `name`0, `name`1, ... in a resource's group `group`. */
const keyIn = (group: 0 | 1, name = 'k'): string => {
  for (let i = 0; ; i++) if (slotOfText(name + i) >= 2048 === (group === 1)) return name + i
}

/** Of 100 seeds, those in which a reader of `latest` did not find the document it names, each write awaited. */
const missed = async (shuffle: boolean, add: (server: any) => Promise<void>, read: (client: any, miss: () => void) => void): Promise<number> => {
  let n = 0
  for (let seed = 1; seed <= 100; seed++) {
    const world = begin({ seed, shuffle })
    const [server, client] = await both('docs')
    let miss = false
    read(client, () => { miss = true })
    await world.advance(0)
    await add(server)
    await world.advance(0)
    await world.close()
    if (miss) n++
  }
  return n
}

seeds('T16: a client holds on while its resource is closed: its write and its link go on once a server opens it again', async () => {
  const world = begin()
  const [stock, client] = await both('stock')
  const seen: unknown[] = []
  client.data.a.connect((v: unknown) => { seen.push(v) })
  await client.set(['a'], 1)
  await stock.close()
  let told = -1
  void client.set(['a'], 2).then(() => { told = at() })
  await world.advance('1s')
  const again = await fero('stock', { server: true }) as any
  await world.advance('2s')
  assert.ok(told >= 1_000 && told < 3_000, `told at ${told} ms`)
  assert.equal(again.data.a.get(), 2)
  assert.equal(seen.at(-1), 2)
})

seeds('T22: a table removed ends for who has it open, and its name is made again with no rows of it, in this server and the next', async () => {
  const world = begin({ rows: { prices: PRICES } })
  const [server, client] = await both('prices')
  await fero('stock', { server: true }).then((s: any) => s.set(['a'], 1))
  const told: string[] = []
  client.data.tea.connect(() => {}).closed.catch((e: FeroError) => told.push(`${e.code}: ${e.message}`))
  await client.data.tea.cents.set(320)
  await world.advance(0)
  await fero.drop('prices')
  await world.advance(0)
  assert.deepEqual(told, ['closed: fero: closed (refused): its table was removed'])
  for (const f of [server, client]) assert.equal((await refusal((async () => f.set(['tea', 'cents'], 1))())).code, 'closed')
  // A name that is not there is removed as a row that is not there is.
  await fero.drop('prices')
  const [again, reader] = await both('prices')
  assert.deepEqual([again.data.get(), await reader.data.tea.get()], [{}, undefined])
  await reader.data.milk.set({ cents: 90 })
  // Every server of the app's closes, and the next one begins from what the world kept.
  await again.close()
  await (await fero('stock', { server: true }) as any).close()
  const [next] = await both('prices')
  assert.deepEqual(next.data.get(), { milk: { cents: 90 } })
  assert.equal(at(), 0)
})

test('T12: an app that leans on order across partitions fails under the shuffle, and never without (world.3)', async () => {
  const doc = keyIn(0, 'doc'), latest = keyIn(1, 'latest')
  const add = async (server: any): Promise<void> => { await server.set([doc], 'its text'); await server.set([latest], doc) }
  const read = (client: any, miss: () => void): void => {
    const docs = new Map<string, unknown>()
    client.data[doc].connect((v: unknown) => { docs.set(doc, v) })
    client.data[latest].connect((v: string | undefined) => { if (v !== undefined && docs.get(v) === undefined) miss() })
  }
  const n = await missed(true, add, read)
  assert.ok(n >= 20 && n <= 80, `${n} of 100 with the shuffle`)
  assert.equal(await missed(false, add, read), 0)
  // One row keeps its order.
  const one = await missed(true, async (server) => {
    await server.set([doc], { text: 'its text' })
    await server.set([doc, 'latest'], true)
  }, (client, miss) => { client.data[doc].connect((v: any) => { if (v?.latest === true && v.text === undefined) miss() }) })
  assert.equal(one, 0)
})

test('T13, T14: under the shuffle each row\'s versions rise for every reader, all end with the rows a get() gives, and a get() is never behind its writer', async () => {
  for (let seed = 1; seed <= 100; seed++) {
    const world = begin({ seed })
    const [, client] = await both('stock')
    const keys = Array.from({ length: 12 }, (_, i) => `r${i}`)
    const seen = keys.map((k) => { const told: unknown[] = []; client.data[k].connect((v: unknown) => { told.push(v) }); return told })
    let all: any
    client.data.connect((v: unknown) => { all = v })
    const read: { key: string, value: any, version: string }[] = []
    const loop = (async () => { for await (const { rec, version } of client.data.changes({ from: 'earliest' })) read.push({ key: rec.key[0], value: rec.value, version }) })()
    const going: Promise<unknown>[] = []
    for (let i = 1; i <= 100; i++) {
      const key = keys[Math.floor(Math.random() * 12)] as string
      const write = i % 9 === 0 ? client.remove([key]) : client.set([key], i)
      if (i % 3 !== 0) going.push(write)
      else {
        await write
        const got = await client.data[key].get()
        assert.ok(i % 9 === 0 ? got === undefined : got === i, `seed ${seed}: the row its write ${i} left, not ${String(got)}`)
      }
    }
    await Promise.all(going)
    await world.advance(0)
    const rows = await Promise.all(keys.map((k) => client.data[k].get()))
    const rises = (told: readonly unknown[]): boolean => told.filter((v) => v !== undefined).every((v, i, a) => i === 0 || (v as number) > (a[i - 1] as number))
    keys.forEach((k, i) => {
      const told = seen[i] as unknown[], mine = read.filter((c) => c.key === k)
      assert.ok(rises(told), `seed ${seed}: ${k} on its link: ${String(told)}`)
      assert.ok(mine.every((c, j) => j === 0 || (mine[j - 1] as typeof c).version < c.version), `seed ${seed}: ${k} in changes()`)
      assert.deepEqual([told.at(-1), all[k], mine.at(-1)?.value], [rows[i], rows[i], rows[i]], `seed ${seed}: ${k} at the end`)
    })
    await world.close()
    await loop
  }
})

test('T15: one seed tells its readers the same things in the same order, and without the shuffle they come in the journal\'s', async () => {
  const keys = [keyIn(0), keyIn(1)]
  const told = async (o: WorldOpts): Promise<string[]> => {
    const world = begin(o)
    const [server, client] = await both('stock')
    const log: string[] = []
    for (const k of keys) client.data[k].connect((v: unknown) => { if (v !== undefined) log.push(`${k} ${String(v)}`) })
    await world.advance(0)
    for (let i = 0; i < 40; i++) await server.set([keys[i % 2]], i)
    await world.advance(0)
    await world.close()
    return log
  }
  const straight = Array.from({ length: 40 }, (_, i) => `${keys[i % 2]} ${i}`)
  assert.deepEqual(await told({ shuffle: false }), straight)
  const one = await told({ seed: 3 })
  assert.deepEqual(await told({ seed: 3 }), one)
  assert.notDeepEqual(one, straight)
  assert.notDeepEqual(await told({ seed: 4 }), one)
})

// The API tour, run line by line: every verb of fero's API on a client, each with what it gives.
// The code is the tour's own (docs/v5-space/API-TOUR.md on the branch `design`, by its section
// numbers) as it stands today: where a later decision changed a line, a comment names the decision.
//
// Left out is what a later slice brings: a method's `view`, `pages` and `fold`, the operators and
// `lookup` (2.7), `scan()` (2.13), and `derive`'s form over a view (2.9).
import assert from 'node:assert/strict'
import { EventEmitter } from 'node:events'
import { setTimeout as pause } from 'node:timers/promises'
import { fero, op } from '../../server/index.ts'
import type { Chat, Item, Msg, Orders, Parts, Shop, Sums } from './server.ts'

/** Runs one part of the tour, and says so once every line of it held. */
const part = async (name: string, run: () => Promise<void>): Promise<void> => { await run(); console.log(name) }

/** Waits for what a link is about to bring, 10 s at most. */
const until = async (what: string, holds: () => boolean): Promise<void> => {
  for (let i = 0; !holds(); i++) { assert.ok(i < 1000, `${what}: not within 10 s`); await pause(10) }
}

await part('1 the shape: one address, and a verb for each job', async () => {
  const shop = await fero<Shop>('shop')
  const n = await shop.data.widgets.stock.get()
  const row = shop.data.widgets.connect()
  const seen: unknown[] = []
  const shown = shop.data.widgets.stock.connect((s, c) => { seen.push([s, typeof c.version]) })
  const log: string[] = []
  for await (const e of shop.data.widgets.changes({ from: -5, to: 'latest' })) log.push(e.version)
  const was = await shop.data.widgets.past(-1)
  const sold = await shop.data.widgets.sell(1)
  await row.ready
  await until('the sale, in both links', () => row.value?.stock === 9 && seen.length === 2)
  assert.deepEqual([n, log.length, was.value, await shop.data.ping()], [10, 1, undefined, 'pong'])
  assert.deepEqual(seen, [[10, 'string'], [9, 'string']])
  assert.equal(sold.value, 9, 'a method gives what its run gave: the write\'s answer, with the sum')
  row.disconnect(); shown.disconnect()
  await shop.close()
})

await part('2.1 four read verbs', async () => {
  const chat = await fero<Chat>('chat', { rows: 'grouped' })
  const { room1, room2 } = chat.data
  await room1.m7.set({ text: 'hi', stars: 1 })
  await room2.m1.set({ text: 'yo', stars: 2 })
  const m7 = await room1.m7.get()
  const room = room1.connect()
  await room.ready
  assert.deepEqual([m7?.text, room.value.m7?.text], ['hi', 'hi'])
  const turns: [string[], number][] = []
  const link = room1.connect((rows, c) => { turns.push([Object.keys(rows), c.diff.length]) })
  for await (const [rows, c] of room2.connect()) { assert.deepEqual([rows.m1?.text, typeof c.version], ['yo', 'string']); break }
  await room1.m8.set({ text: 'ho', stars: 3 })
  await until('the picture, then the commit', () => turns.length === 2)
  assert.deepEqual(turns, [[['m7'], 1], [['m7', 'm8'], 1]])
  const stop = new AbortController()
  const recs: unknown[] = []
  for await (const e of room1.changes({ from: -5, signal: stop.signal })) {
    recs.push(e.rec.key.at(-1))
    if (recs.length === 2) stop.abort()
  }
  assert.deepEqual(recs, ['m7', 'm8'])
  const was = await room1.past(-1)
  room.disconnect(); link.disconnect()
  assert.deepEqual(Object.keys(was.value ?? {}), ['m7'])
  // @ts-expect-error a read once is get()
  assert.throws(() => room1.m7.connect({ once: true }), { code: 'bad-arg' })
  // @ts-expect-error a place to start from is changes({ from })
  assert.throws(() => room1.connect(() => {}, { from: -5 }), { code: 'bad-arg' })
  const handle = await room1.m7.connect()
  // @ts-expect-error a handle has no then(): `await` gives the handle back, never the row
  const notRow: Msg | undefined = handle
  assert.ok(notRow && 'disconnect' in handle)
  handle.disconnect()
  await chat.close()
})

await part('2.2 every link ends by your code, at the first of its ends', async () => {
  const chat = await fero<Chat>('chat', { rows: 'grouped' })
  const draw = (): void => {}
  const { links } = { get links() { return chat.cluster.value.links.length } }
  assert.equal(links, 0)
  const h = chat.data.room1.connect()
  h.disconnect(); h.disconnect()
  const stop = new AbortController()
  chat.data.room2.connect(draw, { signal: stop.signal })
  const ws = Object.assign(new EventEmitter(), { readyState: 1 })
  const sent: string[] = []
  chat.data.room3.connect((_, c) => { sent.push(c.text()) }, { until: ws })
  const res = Object.assign(new EventEmitter(), { destroyed: false })
  chat.data.room4.connect(draw, { until: res, signal: stop.signal })
  for await (const [rows] of chat.data.room5.connect()) { assert.deepEqual({ ...rows }, {}); break }
  await until('the three left', () => chat.cluster.value.links.length === 3)
  await until('room3\'s picture, as text', () => sent.length === 1)
  ws.readyState = 3
  ws.emit('close')
  await until('the socket\'s end', () => chat.cluster.value.links.length === 2)
  stop.abort()
  await until('the signal\'s', () => chat.cluster.value.links.length === 0)
  assert.equal(res.listenerCount('close'), 0, 'the end that did not come leaves no listener')
  const room = chat.data.room1.connect()
  await room.ready
  const kept = { ...room.value }
  room.disconnect()
  assert.throws(() => room.value, { code: 'ended' })
  assert.ok('m7' in kept)
  // @ts-expect-error a DOM node never says it was removed
  assert.throws(() => chat.data.room1.m7.connect(draw, { until: { nodeType: 1 } }), { code: 'bad-target' })
  // @ts-expect-error an HTTP request may say it closed while its client stays
  assert.throws(() => chat.data.room1.connect(draw, { until: Object.assign(new EventEmitter(), { destroyed: false, method: 'GET' }) }), { code: 'bad-target' })
  await chat.close()
})

await part('2.3 positions: a version inside one partition, a cursor across', async () => {
  const parts = await fero<Parts>('parts')
  const before = await parts.data.widgets.set({ stock: 1, price: 1 })
  const ack = await parts.data.widgets.set({ stock: 3, price: 1 })
  const same: boolean[] = []
  const h = parts.data.widgets.connect((_, c) => { same.push(c.version === ack.version) })
  const from: string[] = []
  for await (const e of parts.data.widgets.changes({ from: ack.version, to: 'latest' })) from.push(e.version)
  assert.deepEqual(from, [ack.version], 'a version starts at its commit: it comes again')
  const r = parts.data.changes({ from: 'earliest', to: 'latest' })
  let saved: typeof r.cursor | undefined
  const all: string[] = []
  for await (const e of r) { all.push(`${e.partition} ${e.version}`); saved = r.cursor }
  assert.deepEqual(all, [`widgets ${before.version}`, `widgets ${ack.version}`])
  const next = await parts.data.widgets.set({ stock: 4, price: 1 })
  const rest: string[] = []
  for await (const e of parts.data.changes({ from: saved ?? 'earliest', to: 'latest' })) rest.push(e.version)
  assert.deepEqual(rest, [next.version], 'a cursor starts after what was read: nothing comes twice')
  const hour = await parts.data.widgets.past(new Date(Date.now() - 3_600_000))
  const back = await parts.data.widgets.past(-1)
  assert.deepEqual([hour.value, hour.version, back.value?.stock, back.version], [undefined, undefined, 3, ack.version])
  assert.deepEqual((await parts.data.widgets.past(back.cursor)).value, back.value)
  assert.ok(before.version < ack.version && ack.version < next.version, 'versions compare as text')
  await until('the link\'s first', () => same[0] === true)
  h.disconnect()
  // @ts-expect-error a version names one partition's commit: on the root, save a cursor
  assert.throws(() => parts.data.changes({ from: ack.version }), { code: 'bad-position' })
  // @ts-expect-error a count back names one partition too
  assert.throws(() => parts.data.changes({ from: -5 }), { code: 'bad-position' })
  // @ts-expect-error a time is a Date, never a bare number
  assert.throws(() => parts.data.widgets.changes({ from: Date.now() - 60_000 }), { code: 'bad-position' })
  await parts.close()
})

await part('2.4 any path: a field reads, links, and has a log and a past of its own', async () => {
  const parts = await fero<Parts>('parts')
  const { w } = parts.data
  for (const stock of [1, 2, 3]) await w.set({ stock, price: 9 })
  const { stock } = w
  const ran: unknown[] = []
  const h = stock.connect((n) => { ran.push(n) })
  await until('its picture', () => ran.length === 1)
  const values: unknown[] = []
  for await (const e of stock.changes({ from: -3, to: 'latest' })) values.push(e.value)
  const was = await stock.past(-1)
  await w.set({ stock: 3, price: 10 })
  await w.price.set(11)
  await w.stock.set(4)
  await until('the field\'s change', () => ran.length === 2)
  assert.deepEqual([await stock.get(), values, was.value, ran], [4, [1, 2, 3], 2, [3, 4]])
  h.disconnect()
  await parts.close()
})

await part('2.5 writes at any path, and rooms', async () => {
  const parts = await fero<Parts>('parts')
  const chat = await fero<Chat>('chat', { rows: 'grouped' })
  const { v } = parts.data
  await v.set({ stock: 4, price: 9 }, { ttl: '1h' })
  await v.stock.set(2, { if: { equals: 4 } })
  await v.stock.set((n) => (n ?? 0) - 1)
  await v.set(op.merge({ price: 10 }))
  assert.deepEqual(await v.get(), { stock: 1, price: 10 })
  await assert.rejects(v.stock.set(5, { if: { equals: 4 } }), { code: 'conflict' })
  const { hall, attic } = chat.data
  await hall.old.set({ text: 'gone', stars: 0 })
  await hall.set({ m1: { text: 'hi', stars: 1 }, m2: { text: 'yo', stars: 2 } })
  await attic.m1.set({ text: 'dust', stars: 0 })
  await attic.remove()
  assert.deepEqual([Object.keys(await hall.get() ?? {}), await attic.get()], [['m1', 'm2'], undefined])
  // @ts-expect-error the root spans partitions, which share no order
  await assert.rejects(async () => parts.data.set({ w: { stock: 1, price: 1 } }), { code: 'bad-path' })
  // @ts-expect-error a ttl belongs to a row
  await assert.rejects(async () => parts.data.v.stock.set(1, { ttl: '1m' }), { code: 'field-ttl' })
  // @ts-expect-error a room is replaced by rows, not by one row: here two rows that are no objects
  await chat.data.cellar.set({ text: 'hi', stars: 1 })
  await chat.data.cellar.remove()
  await assert.rejects(v.set({ stock: 1, price: 1 }).then(() => parts.data.at('v', 'stock', 'deep').set(1)), { code: 'bad-shape' })
  await parts.close()
  await chat.close()
})

await part('2.6 methods, on the lens where they run', async () => {
  const shop = await fero<Shop>('shop')
  // A call is sent again only where its caller says it may run twice: `{ retry: true }`, once `{ once }` (V5-106).
  const sold = await shop.data.widgets.sell(1, { retry: true })
  assert.equal(sold.value, 8)
  // An unknown name goes to the server, whose answer names those there are (V5-109).
  // @ts-expect-error there is no such method
  await assert.rejects(async () => shop.data.pong(), { code: 'no-such-method', hint: /ping/ })
  // @ts-expect-error a client of a resource with methods changes it through them
  await assert.rejects(async () => shop.data.widgets.set({ stock: 1, price: 1 }), { code: 'methods-only' })
  // @ts-expect-error a method may not take a fero word where it is called
  await assert.rejects(async () => fero.of<Item>()('names', { server: true, methods: { connect: { at: 'row', run: () => 1 } } }), { code: 'bad-name' })
  await shop.close()
})

await part('2.9 derive: once a record, and with the row before and after it', async () => {
  const orders = await fero<Orders>('orders')
  const [counts, paid] = [await fero<Sums>('counts'), await fero<Sums>('paid')]
  await orders.data.o1.set({ user: 'ada', cents: 500, paid: false })
  await orders.data.o2.set({ user: 'ada', cents: 70, paid: true })
  await orders.data.o1.paid.set(true)
  await orders.data.o1.cents.set(900)
  assert.equal(await counts.data.ada.get({ when: (n) => n === 2 }), 2, 'a field write has no whole row, so it is not counted')
  assert.equal(await paid.data.ada.get({ when: (n) => n === 570 }), 570, 'with rows a field write counts too')
  for (const f of [orders, counts, paid]) await f.close()
})

await part('2.10 one sync read, only where it is sure', async () => {
  const parts = await fero<Parts>('parts')
  await parts.data.sync.set({ stock: 7, price: 1 })
  const all = parts.data.connect()
  await all.ready
  assert.equal(all.value.sync?.stock, 7)
  assert.ok(all.value.sync === all.value.sync, 'two reads of a row nobody changed give one object')
  const shapes: unknown[] = []
  const watch = parts.cluster.connect((shape) => { shapes.push(shape.health) })
  await until('the first shape', () => shapes.length > 0)
  assert.deepEqual([parts.cluster.value.members?.length, parts.cluster.writes.value], [1, []])
  // @ts-expect-error rows are read through a connect() handle
  assert.equal(parts.rows, undefined)
  // @ts-expect-error the cluster is read with f.cluster.value
  assert.equal(parts.cluster.snapshot, undefined)
  watch.disconnect(); all.disconnect()
  await parts.close()
})

await part('2.13 a table is removed, for everyone who has it open', async () => {
  const chat = await fero<Chat>('chat')
  const link = chat.data.connect()
  await link.ready
  // A link tells its `closed` how it ended; one nobody asks is said in the log.
  const ends = assert.rejects(link.closed, { code: 'closed', hint: /fero\.drop/ })
  await fero.drop('chat')
  await ends
  await assert.rejects(async () => chat.data.r1.m1.get(), { code: 'closed', hint: /Open chat again/ })
  assert.equal(await fero.drop('parts-that-never-were', { timeout: '200ms' }).then(() => 'removed', (e) => e.code), 'timeout', 'no server has it open')
  await chat.close()
})

await part('what comes later says so', async () => {
  const parts = await fero<Parts>('parts')
  // @ts-expect-error not built yet
  assert.throws(() => parts.data.scan(), /.*/)
  // @ts-expect-error not built yet
  assert.throws(() => parts.data.za('price', 10), /.*/)
  await parts.close()
})

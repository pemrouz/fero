// What must compile (spec/TYPES.md): each way to give a resource its types, and what each call then
// gives. Never run. `Eq` fails to compile where a type is wider than it says, `any` among them.
import { fero, op, type ClusterValue, type Commit, type Cursor, type Entry, type HealthRow, type Link, type Live, type Past, type Rows, type ServerClusterValue, type Turn, type Version, type WriteRow } from '../server/index.ts'

type Eq<A, B> = (<T>() => T extends A ? 1 : 2) extends (<T>() => T extends B ? 1 : 2) ? true : false
const is = <A, B>(_: Eq<A, B>): void => {}
type Turned<L> = L extends AsyncIterable<infer T> ? T : never

type Part = { stock: number, title: string, tags?: string[], box: { kg: number, note: string | null } }

// ---- A client typed by its rows ----
const parts = await fero<Part>('parts')
const bolt = parts.data.bolt
const row = await bolt.get(), stock = await bolt.stock.get(), kg = await bolt.box.kg.get(), all = await parts.data.get()
is<typeof row, Part | undefined>(true)
is<typeof stock, number | undefined>(true)
is<typeof kg, number | undefined>(true)
is<typeof all, Rows<Part>>(true)
is<typeof all['bolt'], Part | undefined>(true)

const withVersion = await bolt.get({ version: true }), place = await parts.data.get({ version: true })
is<typeof withVersion, { readonly value: Part | undefined, readonly version: Version } | undefined>(true)
is<typeof place, Cursor>(true)
await bolt.stock.get({ when: (n) => n !== undefined && n > 0, timeout: '5s', signal: AbortSignal.timeout(9) })

// Writes: a row, a field, an op, a function, a guard.
await bolt.set({ stock: 4, title: 'bolt', box: { kg: 1, note: null } }, { ttl: '1h', while: 'session' })
await bolt.stock.set(5, { if: { equals: 4 } })
await bolt.tags.set(['new'])
await bolt.box.note.set(null)
await bolt.stock.set((n) => (n ?? 0) + 1)
const ack = await bolt.set((now) => now && { ...now, stock: 0 }, { timeout: 500 })
is<typeof ack extends undefined ? true : false, false>(true)
const sent: Promise<unknown>[] = [bolt.stock.set(5), bolt.remove(), parts.batch([])]
void sent
const left = (await bolt.stock.set(op.incr(-1, { min: 0 }))).value
is<typeof left, number>(true)
await bolt.stock.set(op.now('15m'))
await bolt.tags.set(op.push('a', 'b'))
await bolt.set(op.merge({ stock: 3 }))
if (withVersion) await bolt.remove({ if: { version: withVersion.version } })
await bolt.touch({ ttl: '1h' })

// Keys held in variables, and the array forms.
const k: string = 'nut'
const held = await parts.at(k, 'stock').get(), whole = await parts.at(k).get(), one = await parts.data[k].title.get()
is<typeof held, number | undefined>(true)
is<typeof whole, Part | undefined>(true)
is<typeof one, string | undefined>(true)
await parts.set([k, 'stock'], 4)
await parts.set([k, k], 4)
await parts.set([k, 'box', 'kg'], 4, { if: { present: true } })
await parts.set([k, 'box', 'note'], null)
await parts.set([k, 'tags', 0], 'new')
await parts.at(k, k).set(1)
await parts.at(k, 'box', 'kg').set(1)
await parts.data.at(k).at('stock').set(1)
await parts.set([k], { stock: 1, title: 'nut', box: { kg: 0, note: null } })
await parts.batch([{ key: [k, 'stock'], value: op.incr(1) }, { key: [k, 'title'], value: 'Nut', if: { present: true } }, { key: ['k'], remove: true }])

// Links: a function, or a loop; the whole resource, or one row.
const link = parts.data.connect((rows, c) => {
  is<typeof rows, Rows<Part>>(true)
  is<typeof c, Commit<Part>>(true)
  for (const d of c.diff) console.log(d.key, d.row?.stock, d.type === 'add' ? d.row.stock : d.prev.stock)
})
is<typeof link, Link<Rows<Part>>>(true)
const live = bolt.connect({ signal: AbortSignal.timeout(9) })
is<typeof live, Live<Part | undefined, Part, true>>(true)
is<Turned<typeof live>, readonly [value: Part | undefined, c: Turn<Part, true>]>(true)
for await (const [part, c] of live) console.log(part?.title, c.version, c.cursor)

// The log: a row's entries carry the row; a field's, the field.
for await (const e of bolt.changes({ from: -5 })) is<typeof e, Entry<Part>>(true)
for await (const e of bolt.stock.changes({ from: 'earliest' })) is<typeof e.value, number | undefined>(true)
for await (const e of parts.data.changes({ from: place, to: 'latest' })) console.log(e.value?.title)
parts.data.changes({ from: Promise.resolve(place), to: new Date(1), credit: '64KB' })
if (withVersion) bolt.changes({ from: withVersion.version, to: withVersion.version })

// The past: a value, its steps, and each commit with the value after it.
const was = await bolt.past(-1, { to: 'latest', timeout: '5s' })
is<typeof was.value, Part | undefined>(true)
is<Past<Part | undefined, Part> | undefined, ReturnType<typeof was.step>>(true)
for (const [part, c] of was) console.log(part?.stock, c.time, c.diff[0]?.prev?.stock, c.recs().length)
is<typeof was.version, Version | undefined>(true)
const before = await bolt.stock.past(-3)
is<typeof before.value, number | undefined>(true)
await bolt.past(before.cursor)
if (ack) await bolt.past(ack.version)
await bolt.past(Promise.resolve(place), { to: new Date(1) })

// The servers, and this process's own links and writes.
const { cluster } = parts
is<typeof cluster.value, ClusterValue>(true)
console.log(cluster.value.groups?.[0]?.leader, cluster.value.members?.length, cluster.value.links[0]?.count)
is<typeof cluster.value.health, readonly HealthRow[]>(true)
for (const row of cluster.value.health) if (row.kind === 'memory' && row.severity !== 'info') console.warn(row.message, row.fix, new Date(row.since))
const watching = cluster.connect((now) => { is<typeof now, ClusterValue>(true) }, { signal: AbortSignal.timeout(1) })
watching.disconnect()
cluster.writes.connect((rows) => { is<typeof rows, readonly WriteRow[]>(true) })
is<WriteRow | undefined, Awaited<ReturnType<typeof cluster.writes.lookup>>>(true)
if (ack?.attempt !== undefined) console.log((await cluster.writes.lookup(ack.attempt))?.state)

// ---- A server typed by its rows, its check among them ----
const served = await fero<Part>('parts', { server: true, check: (next, now) => next === undefined || next.stock >= 0 || `only ${now?.stock} left` })
await served.set(['bolt', 'stock'], op.incr(1))
served.data.connect((rows) => { is<typeof rows, Rows<Part>>(true) })
is<typeof served.cluster.value, ServerClusterValue>(true)
console.log(served.cluster.value.groups[0]?.lag, served.cluster.writes.value.length)
is<typeof served.cluster.value.health, readonly HealthRow[]>(true)
const same = await fero<typeof served>('parts', { memory: '2GB' })
is<Awaited<ReturnType<typeof same.data.bolt.stock.get>>, number | undefined>(true)
await same.data.bolt.stock.set(1)

// ---- A server with methods, and the client its handle types ----
const bank = await fero.of<{ cents: number }>()('bank', {
  server: true,
  methods: {
    pay: { at: 'row', async run(n: number, ctx) {
      const has = await ctx.at.cents.get()
      is<typeof has, number | undefined>(true)
      if ((has ?? 0) < n) return false
      await ctx.at.cents.set(op.incr(-n))
      await ctx.data[ctx.id()].set({ cents: ctx.now() })
      await ctx.data.ada.call('total')
      return true
    } },
    total: async (_: undefined, ctx) => Object.values(await ctx.data.get()).reduce((sum, r) => sum + (r?.cents ?? 0), 0),
  },
})
export type Bank = typeof bank
const client = await fero<Bank>('bank')
const paid = await client.data.ada.pay(5, { retry: true }), total = await client.data.total()
is<typeof paid, boolean>(true)
is<typeof total, number>(true)
is<typeof paid, Awaited<ReturnType<typeof client.data.ada.pay>>>(true)
await client.data.ada.call('pay', 5)
await client.data.call('total')
await client.data.ada.cents.get()

// Rows typed alone say nothing of methods: a call goes by name.
await parts.data.bolt.call('order', 3)

// ---- A row's type may be a union ----
const lights = await fero<boolean>('lights'), modes = await fero<'day' | 'night'>('modes')
await lights.data.porch.set(true)
await modes.data.porch.set((now) => (now === 'day' ? 'night' : 'day'))
const porch = await lights.data.porch.get()
is<typeof porch, boolean | undefined>(true)

// ---- Nothing typed: anything goes ----
const loose = await fero('loose')
await loose.data.a.b.c.set(1)
loose.data.a = { b: 1 }
delete loose.data.a
await loose.data.a.anything(1, { timeout: '1s' })
const u = await loose.data.a.get()
u.b.c
const app = await fero('app', { server: true, methods: { hello: (name: string) => `hello ${name}` } })
const hello = await (await fero<typeof app>('app')).data.hello('ada')
is<typeof hello, string>(true)

// ---- A stream, and a deriver ----
const visits = await fero<{ page: string }>('visits', { server: true, rows: false })
const pages = await fero<{ count: number }>('pages', { server: true })
fero.derive(visits, pages, (visit) => {
  is<typeof visit.value, { page: string }>(true)
  return pages.set([visit.value.page, 'count'], op.incr(1), { from: visit })
})
const sold = await fero<{ paid: boolean, cents: number }>('sold', { server: true })
fero.derive(sold, pages, (e, { row, prev }) => {
  is<typeof row, { paid: boolean, cents: number } | undefined>(true)
  if (row?.paid && !prev?.paid) return pages.set([e.partition, 'count'], op.incr(row.cents), { from: e })
}, { rows: true })
const log = await fero<typeof visits>('visits')
await log.data.ada.set({ page: '/' })
for await (const e of log.data.changes({ from: 'earliest' })) is<typeof e.value, { page: string }>(true)
const typedHere = await fero<{ page: string }>('visits', { rows: false })
for await (const e of typedHere.data.ada.changes()) is<typeof e.value, { page: string }>(true)

// ---- Rows in groups: a room, and a row of one ----
type Msg = { by: string, text: string, at: number }
const hi: Msg = { by: 'ana', text: 'hi', at: 1 }
const talk = await fero<Msg>('talk', { rows: 'grouped', hold: 'all' })
const general = talk.data.general
const m1 = await general.m1.get(), said = await general.m1.text.get(), room = await general.get(), rooms = await talk.data.get()
is<typeof m1, Msg | undefined>(true)
is<typeof said, string | undefined>(true)
is<typeof room, Rows<Msg> | undefined>(true)
is<typeof rooms, Rows<Rows<Msg>>>(true)
is<typeof rooms['general'], Rows<Msg> | undefined>(true)
const m1At = await general.m1.get({ version: true })
is<typeof m1At, { readonly value: Msg | undefined, readonly version: Version } | undefined>(true)
await general.m1.set(hi, { ttl: '1h', while: 'session' })
await general.m1.text.set('ho', { if: { equals: 'hi' } })
await general.m1.set((now) => now && { ...now, text: 'ho' })
await general.m1.touch({ ttl: '1h' })
const emptied = await general.set({ m1: hi, m2: hi }, { timeout: '1s' })
is<typeof emptied.key, readonly string[]>(true)
await general.remove()
general.connect((rows, c) => {
  is<typeof rows, Rows<Msg>>(true)
  is<typeof c, Commit<Msg, true>>(true)
  for (const d of c.diff) console.log(d.type, d.partition, d.key, d.row?.text, c.version)
})
general.m1.connect((msg) => { is<typeof msg, Msg | undefined>(true) })
talk.data.connect((all) => { is<typeof all, Rows<Rows<Msg>>>(true); console.log(all.general?.m1?.text) })
for await (const e of general.changes({ from: -5 })) is<typeof e, Entry<Msg>>(true)
const roomWas = await general.past(new Date(0))
is<typeof roomWas.value, Rows<Msg> | undefined>(true)
is<Awaited<ReturnType<typeof general.m1.past>>['value'], Msg | undefined>(true)
for await (const e of talk.data.changes({ from: 'earliest' })) is<typeof e.value, Msg | undefined>(true)
const byKey = await talk.at(k).get(), one1 = await talk.at(k, 'm1').get(), text1 = await talk.at(k, 'm1', 'text').get(), inRoom = await general.at(k, 'text').get(), mine = await general.at(k).get()
is<typeof byKey, Rows<Msg> | undefined>(true)
is<typeof one1, Msg | undefined>(true)
is<typeof text1, string | undefined>(true)
is<typeof inRoom, string | undefined>(true)
is<typeof mine, Msg | undefined>(true)
await talk.set([k, 'm1'], hi, { ttl: '1h' })
await talk.set([k, 'm1', 'text'], 'ho')
await talk.set([k, 'm1', 'at'], op.incr(1))
await talk.set([k, 'm1'], (now) => now)
await talk.remove([k, 'm1'])
await talk.touch([k, 'm1'])
await talk.batch([{ key: ['general', 'm1'], value: hi, ttl: '1h' }, { key: ['general', 'm1', 'text'], value: 'ho' }, { key: ['general', 'm2'], remove: true }])

const talks = await fero.of<Msg>()('talks', {
  server: true, rows: 'grouped', check: (next) => next === undefined || next.text !== '',
  methods: {
    say: { at: 'partition', async run(text: string, ctx) {
      const there = await ctx.at.get()
      is<typeof there, Rows<Msg> | undefined>(true)
      await ctx.at[ctx.id()].set({ by: 'ana', text, at: ctx.now() })
      await ctx.data.general.m1.text.set(text)
      return Object.keys(there ?? {}).length
    } },
    edit: { at: 'row', async run(text: string, ctx) {
      const was = await ctx.at.text.get()
      is<typeof was, string | undefined>(true)
      await ctx.at.text.set(text)
    } },
    rooms: async (_: undefined, ctx) => Object.keys(await ctx.data.get()),
    whole: { at: 'any', run: (_: undefined, ctx) => ctx.at.get() },
  },
})
talks.data.connect((rows, c) => {
  is<typeof rows, Rows<Rows<Msg>>>(true)
  for (const d of c.diff) console.log(d.partition, d.key, d.op === 'remove' ? d.prev?.text : d.row.text)
})
await talks.set(['general', 'm1'], hi)
const talker = await fero<typeof talks>('talks')
const count = await talker.data.general.say('hi'), names = await talker.data.rooms()
is<typeof count, number>(true)
is<typeof names, string[]>(true)
await talker.data.general.m1.edit('ho')
await talker.data.general.call('say', 'hi')
is<Awaited<ReturnType<typeof talker.data.general.m1.get>>, Msg | undefined>(true)
const plainTalks = await fero<Msg>('plain-talks', { server: true, rows: 'grouped' })
await (await fero<typeof plainTalks>('plain-talks')).data.general.m1.set(hi)
const looseTalk = await fero('loose-talk', { rows: 'grouped' })
await looseTalk.data.general.m1.text.set('hi')
looseTalk.data.connect((rows) => rows.general?.m1)

// A `when` that says a row is there gives a row.
const there = await bolt.get({ when: (r) => r !== undefined }), full = await general.get({ when: (rows) => rows !== undefined })
is<typeof there, Part>(true)
is<typeof full, Rows<Msg>>(true)

// ---- A test world ----
const w = fero.world({ seed: 2, start: new Date(0), rows: { prices: { tea: { cents: 310 }, 7: 'seven' } } })
await w.advance('10m')

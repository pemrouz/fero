// What must not compile (spec/TYPES.md; `types.1`). Never run. The line below each `// wrong:` is a
// mistake, and TypeScript's message there must hold the words given: they name what to write
// instead, or what does not fit. `tools/typecheck.mjs types` checks every one, and that no other
// line is refused.
import { fero, op, type Ctx, type Rows } from '../server/index.ts'

type Part = { stock: number, title: string, tags: string[] }
const parts = await fero<Part>('parts')
const bolt = parts.data.bolt
const part: Part = { stock: 1, title: 'bolt', tags: [] }
const got = await bolt.get({ version: true })

const lights = await fero<'on' | 'off'>('lights')
// wrong: Argument of type '"dim"' is not assignable
await lights.data.porch.set('dim')

// ---- Reads ----
// wrong: is not assignable to type 'number'
const n: number = await bolt.stock
// wrong: is not assignable to type 'Part'
const p: Part = await parts.at('bolt')
// wrong: Did you mean 'stock'?
await bolt.stok.get()
// wrong: Expected 0-1 arguments
await parts.data.get('bolt', 1)
// wrong: what was there is (await lens.past(pos)).value
await bolt.get({ at: got!.version })
// wrong: every change from a place is changes({ from })
bolt.connect(() => {}, { from: got!.version })
// wrong: to read once: await lens.get()
bolt.connect({ once: true })
// wrong: Symbol.asyncIterator
for await (const x of bolt.connect(() => {})) console.log(x)
// wrong: Property 'then' does not exist
bolt.connect().then(() => {})
// wrong: a lens is not a store: connect(fn)
bolt.subscribe(() => {})
// wrong: Cannot assign to 'title' because it is a read-only property
parts.data.connect((rows: Rows<Readonly<Part>>) => { rows.bolt!.title = 'x' })
// wrong: Property 'recs' does not exist
for await (const [, c] of bolt.connect()) console.log(c.recs())
// wrong: a version is one row's: keep c.cursor for the whole resource
parts.data.connect((_rows, c) => { const v: string = c.version })
// wrong: Argument of type 'string'
bolt.connect(() => {}, 'now')
// wrong: is not assignable to type 'Closes
bolt.connect({ until: document.createElement('p') })

// ---- The log ----
// wrong: a version or a count back names one partition: on the root give a cursor or a time
parts.data.changes({ from: -5 })
// wrong: a version or a count back names one partition: on the root give a cursor or a time
parts.data.changes({ from: got!.version })
// wrong: '"38S9"' is not assignable
bolt.changes({ from: '38S9' })
// wrong: Type 'number' is not assignable to type
bolt.changes({ credit: 65_536 })
// wrong: a time is a Date; a count back is a literal such as -5
bolt.changes({ from: Date.now() - 60_000 })
// wrong: a count back is negative: -5 is 5 commits back
bolt.changes({ from: 5 })
// wrong: Property 'prev' does not exist
for await (const e of bolt.changes()) console.log(e.prev)
// wrong: a count back is negative: -5 is 5 commits back
await bolt.past(5)
// wrong: Argument of type 'number' is not assignable to parameter of type
await bolt.past(Date.now())
// wrong: Expected 1-2 arguments
await bolt.past()
// wrong: Cannot assign to 'leader' because it is a read-only property
if (parts.cluster.value.groups?.[0]) parts.cluster.value.groups[0].leader = null
// wrong: Type '"2 gigabytes"' is not assignable to type
await fero('parts', { memory: '2 gigabytes' })
// wrong: 'parts.cluster.value.members' is possibly 'undefined'
parts.cluster.value.members.length
// wrong: past() is of one row or room: read what every row did from a time, changes({ from: new Date(...) })
await parts.data.past('earliest')
// wrong: not built yet: read the rows with get() or connect()
for await (const x of parts.data.scan()) console.log(x)

// ---- Writes ----
// wrong: Did you mean to write 'stock'?
await bolt.set({ stok: 1 })
// wrong: is missing the following properties from type 'Part'
await bolt.set({ stock: 1 })
// wrong: Argument of type 'string' is not assignable to parameter of type 'number'
await bolt.stock.set('five')
// wrong: Argument of type 'undefined'
await bolt.stock.set(undefined)
// wrong: Op<number, number>
await bolt.title.set(op.incr(1))
// wrong: Op<readonly number[], number>
await bolt.tags.set(op.push(5))
// wrong: Type 'string' is not assignable to type 'number'
await bolt.set(op.merge({ stock: 'five' }))
// wrong: Argument of type 'string' is not assignable to parameter of type 'number'
op.incr('1')
// wrong: Type 'string' is not assignable to type 'number'
await bolt.stock.set((x) => `${x}`)
// wrong: a ttl and a while are the row's: give them where the row is set
await bolt.stock.set(4, { ttl: '1m' })
// wrong: a ttl is the row's: touch the row
await bolt.stock.touch()
// wrong: is not assignable to type 'Version'
await bolt.set(part, { if: { version: '38S9' } })
// wrong: 'confirm' does not exist
await bolt.set(part, { confirm: 'received' })
// wrong: '"5 minutes"' is not assignable
await bolt.set(part, { ttl: '5 minutes' })
// wrong: a write names a row: set each row, or several at once with batch()
await parts.data.set({ bolt: part })
// wrong: a write names a row: set each row, or several at once with batch()
await parts.data.remove()
// wrong: batch() is the handle's: f.batch([{ key, value }])
await bolt.batch([])
// wrong: only permits reading
parts.data.bolt = part as never
// wrong: Argument of type 'number' is not assignable to parameter of type 'Part'
await parts.set(['bolt'], 5)
// wrong: Argument of type 'string' is not assignable to parameter of type 'number'
await parts.set(['bolt', 'stock'], 'five')
// wrong: Argument of type 'number' is not assignable to parameter of type 'string'
await parts.set(['bolt', 'tags', 0], 5)
// wrong: the row has no such field
await parts.set(['bolt', 'stok'], 5)
// wrong: a ttl and a while are the row's: give them where the row is set
await parts.set(['bolt', 'stock'], 5, { ttl: '1m' })
// wrong: the row has no such field
await parts.at('bolt', 'stok').get()
// wrong: the row has no such field
await bolt.at('stok').get()
// wrong: Type 'string' is not assignable
await parts.batch([{ key: ['bolt'], value: 'five' }])

// ---- Methods ----
const bank = await fero.of<{ cents: number }>()('bank', { methods: {
  pay: { at: 'row', run: (n: number, ctx) => ctx.at.cents.set(op.incr(-n)) },
  total: () => 0,
} })
const client = await fero<typeof bank>('bank')
// wrong: Argument of type 'string' is not assignable to parameter of type 'number'
await client.data.ada.pay('5')
// wrong: Expected 1-2 arguments, but got 0
await client.data.ada.pay()
// wrong: Property 'refund' does not exist
await client.data.ada.refund(5)
// wrong: is not callable
await client.data.pay(5)
// wrong: Property 'total' does not exist
await client.data.ada.total()
// wrong: Argument of type '"refund"' is not assignable to parameter of type '"pay"'
await client.data.ada.call('refund', 5)
// wrong: 'again' does not exist in type 'CallOpts'
await client.data.ada.pay(5, { again: true })
// wrong: this resource has methods, so a client changes it through them alone: call one
await client.data.ada.set({ cents: 1 })
// wrong: this resource has methods, so a client changes it through them alone: call one
await client.data.ada.cents.set(1)
// wrong: this resource has methods, so a client changes it through them alone: call one
await client.set(['ada'], { cents: 1 })
// wrong: this resource has methods, so a client changes it through them alone: call one
await client.batch([])
// wrong: fero.of<Row>()(name, { methods }) types both the rows and the methods
await fero<Part>('parts', { methods: { sell: { at: 'row', run: () => 1 } } })
// wrong: this is a word of fero's where it would be called: give the method another name
await fero('words', { methods: { get: () => 1 } })
// wrong: this is a word of fero's where it would be called: give the method another name
await fero('words', { methods: { sum: () => 1 } })
const handler = async (_: undefined, ctx: Ctx<Part, 'row'>): Promise<void> => {
  // wrong: a link would outlive its call: read with get() in a handler
  ctx.at.connect(() => {})
  // wrong: read the changes on the handle its open gave, outside the handler
  ctx.at.changes()
  // wrong: read the past on the handle its open gave, outside the handler
  await ctx.at.past(-1)
  // wrong: Argument of type 'string' is not assignable to parameter of type 'number'
  await ctx.at.stock.set('five')
}

// ---- Opens ----
// wrong: 'copys' does not exist
await fero('parts', { server: true, copys: 3 })
// wrong: Type '2' is not assignable
await fero('parts', { server: true, copies: 2 })
// wrong: is not assignable to type 'string | boolean'
await fero<Part>('parts', { server: true, check: (next) => { next?.stock } })
// wrong: Property 'stok' does not exist
await fero<Part>('parts', { server: true, check: (next) => (next?.stok ?? 0) >= 0 })
// wrong: not built yet: work it out from the rows, in connect(rows => ...)
parts.data.sum('stock')
const visits = await fero<typeof stream>('visits')
const stream = await fero<{ page: string }>('visits', { server: true, rows: false })
// wrong: Property 'links' does not exist on type 'ServerClusterValue'
stream.cluster.value.links
// wrong: a stream keeps no rows (rows: false): read its log with changes()
await visits.data.get()
// wrong: a stream keeps no rows (rows: false): read its log with changes()
visits.data.ada.connect(() => {})
// wrong: a stream keeps no rows (rows: false): read its log with changes()
await visits.data.ada.past(-1)
// wrong: Did you mean to write 'page'?
await visits.data.ada.set({ pag: '/' })
const untyped: { page: string } = (await fero<{ page: string }>('visits', { rows: false })).data.ada.set({ page: '/' }) as never

// ---- Rows in groups ----
type Msg = { by: string, text: string }
const talk = await fero<Msg>('talk', { rows: 'grouped' })
const general = talk.data.general
// wrong: Type 'string' is not assignable to type 'Msg'
await general.set({ m1: 'hi' })
// wrong: Type 'string' is not assignable to type 'Msg'
await general.set({ by: 'ana', text: 'hi' })
// wrong: a ttl and a while are the row's: give them where the row is set
await general.set({}, { ttl: '1h' })
// wrong: a ttl is the row's: touch the row
await general.touch()
// wrong: a room has no version of its own: read one of its rows with it, room[key].get({ version: true })
await general.get({ version: true })
// wrong: Did you mean 'text'?
await general.m1.txt.get()
// wrong: Argument of type 'number' is not assignable to parameter of type 'Msg'
await talk.set(['general', 'm1'], 5)
// wrong: Source has 1 element(s) but target requires 2
await talk.set(['general'], { by: 'ana', text: 'hi' })
// wrong: Source has 1 element(s) but target requires
await talk.batch([{ key: ['general'], remove: true }])
// wrong: the row has no such field
await talk.at('general', 'm1', 'txt').get()
// wrong: not built yet: work it out from the rows, in connect(rows => ...)
general.length()
// wrong: Type 'string' is not assignable to type 'true'
await fero<Msg>('talk', { rows: 'rooms' })
const talks = await fero.of<Msg>()('talks', { rows: 'grouped', methods: {
  say: { at: 'partition', run: (text: string, ctx) => ctx.at[ctx.id()].set({ by: 'ana', text }) },
  edit: { at: 'row', run: (text: string, ctx) => ctx.at.text.set(text) },
} })
const talker = await fero<typeof talks>('talks')
// wrong: Property 'say' does not exist
await talker.data.general.m1.say('hi')
// wrong: is not callable
await talker.data.general.edit('hi')
// wrong: this resource has methods, so a client changes it through them alone: call one
await talker.data.general.remove()
// wrong: fero.of<Row>()(name, { methods }) types both the rows and the methods
await fero<Msg>('talks', { rows: 'grouped', methods: { say: { at: 'partition', run: () => 1 } } })
const sold = await fero<Part>('sold', { server: true })
// wrong: come with derive(source, target, fn, { rows: true })
fero.derive(sold, stream, (e, { row }) => {})
// wrong: each of its records has its whole value, e.value
fero.derive(stream, sold, (e) => {}, { rows: true })
void [n, p, handler, untyped]

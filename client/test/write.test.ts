// The lens, a write's one encode and its handle (client DESIGN 2.2, 2.3; C-write in 5.3). Each marker
// of lens.ts and write.ts has a test in this file, `issue`, `size`, `guard`, `op`, `ttl`, `queue` or
// one of C-answer's that goes red with it switched off.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { FROM, type Issued } from '../src/write.ts'
import { NOT_NOW_MS } from '../src/route.ts'
import { versionText } from '../src/codec/version.ts'
import { fails, keyIn, lastWrite, opened, Script, settle, settled, throwsCode, type Any } from './script.ts'

// ---- The lens ----

test('a step keeps nothing and sends nothing, over a million steps (lens.1)', async () => {
  const s = new Script()
  const f = await opened(s)
  const frames = s.frames.length
  const encodes = s.client.tally.encodes
  const data = f.data as Any
  for (let i = 0; i < 500_000; i++) void data.a.b
  await settle()
  assert.equal(s.frames.length, frames)
  assert.equal(s.client.tally.encodes, encodes)
  assert.equal(s.client.open.length, 0)
  assert.equal(s.woken, false)
})

test('a call reads its last step as the verb: a.set.set(5) writes the field set (lens.2)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  await (f.data as Any)[k].set.set(5)
  assert.deepEqual(lastWrite(s).write.change, { type: 'update', rows: [k], path: ['set'], at: null, value: 5 })
  await (f.data as Any)[k].remove.remove()
  assert.deepEqual(lastWrite(s).write.change, { type: 'remove', rows: [k], path: ['remove'], at: null, value: undefined })
})

test('the seven probe names read undefined, so awaiting a lens gives it back (lens.3)', async () => {
  const s = new Script()
  const f = await opened(s)
  const lens = (f.data as Any).k
  for (const p of ['then', 'toJSON', 'constructor', '$$typeof', 'asymmetricMatch', 'nodeType', 'subscribe']) assert.equal(lens[p], undefined, p)
  assert.equal(await lens, lens)
})

test('String(lens) and a template give its path, the name first, dot-joined, and send nothing (API 3.4)', async () => {
  const s = new Script()
  const f = await opened(s, 'shop')
  s.drive = false
  const lens = (f.data as Any).widgets.stock
  const asks = s.got.length
  assert.equal(String(lens), 'shop.widgets.stock')
  assert.equal(`${lens}`, 'shop.widgets.stock')
  assert.equal(lens + '', 'shop.widgets.stock')
  assert.equal(String(f.data), 'shop')
  s.pump()
  assert.equal(s.got.length, asks, 'no ask was sent')
})

test('a step named as Object.prototype names a key is a method call, never a later verb with a garbled hint', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  for (const m of ['toString', 'hasOwnProperty', 'valueOf', '__proto__', 'isPrototypeOf']) {
    const h = (f.data as Any)[k][m](1)
    assert.equal(typeof h.then, 'function', m)
    await settle()
    const g = s.last()
    assert.deepEqual([g.ask.kind, g.ask.call?.method], ['call', m], m)
  }
})

test('an operator called on the root is refused no-such-method with no trip; on a row it is a method call (2.11)', async () => {
  const s = new Script()
  const f = await opened(s)
  s.drive = false
  const ops = ['eq', 'in', 'gt', 'gte', 'lt', 'lte', 'between', 'az', 'za', 'by', 'group', 'distinct', 'length',
    'sum', 'avg', 'min', 'max', 'median', 'filter', 'map', 'limit', 'reverse', 'byFn', 'lookup']
  assert.equal(ops.length, 24)
  const asks = s.got.length
  for (const op of ops) throwsCode(() => (f.data as Any)[op]('x'), 'no-such-method', /not built yet/)
  s.pump()
  assert.equal(s.got.length, asks, 'no ask was sent')
  s.drive = true
  const k = keyIn(0)
  void (f.data as Any)[k].filter(1)
  await settle()
  assert.deepEqual([s.last().ask.kind, s.last().ask.call?.method], ['call', 'filter'])
})

// ---- One record, encoded once ----

test('a number step becomes its text, so every form makes one record (write-surface.1)', async () => {
  const s = new Script()
  const f = await opened(s)
  await f.set([5, 'n', 7], 1)
  const a = lastWrite(s).write.change
  await (f.data as Any)['5'].n['7'].set(1)
  const b = lastWrite(s).write.change
  ;(f.data as Any)['5'].n['7'] = 1
  await settle()
  const c = lastWrite(s).write.change
  assert.deepEqual(a.rows, ['5'])
  assert.deepEqual(a, b)
  assert.deepEqual(a, c)
})

test('a write is encoded once, and each copy puts a fresh head before its bytes (write-surface.2; CL2)', async () => {
  const s = new Script()
  const f = await opened(s)
  s.auto.writes = false
  const before = s.client.tally.encodes
  const h = f.set([keyIn(0)], { n: 1 })
  await settle()
  s.reply(s.last(), { code: 142 })
  s.flush()
  await settle()
  // retry with a retry after of 0: the next copy goes once the client's wait has passed (2.4).
  s.tick(NOT_NOW_MS)
  s.reply(s.last(), { code: 144 })
  s.flush()
  s.tick(1)
  await settle()
  const copies = s.kind('write')
  assert.deepEqual(copies.map((g) => g.ask.copy), [0, 1, 2])
  for (const g of copies) assert.deepEqual(g.ask.item, copies[0]!.ask.item)
  s.reply(s.last(), { code: 0, version: { epoch: 0, seq: 1 } })
  s.flush()
  await h
  assert.equal(s.client.tally.encodes - before, 1, 'one encode over all three copies')
})

test('what the codec refuses is unencodable; a float goes out', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  for (const v of [1n, new Date(0), new Map(), Symbol('s'), f.data, { a: 'a\ud800' }]) assert.equal((await fails(f.set([k], v))).code, 'unencodable', String(typeof v))
  assert.equal(s.kind('write').length, 0)
  const hint = (await fails(f.set([k], 1n))).hint
  assert.doesNotMatch(hint, /whole numbers|32 bits/, 'the hint names every number, as the codec writes them')
  assert.match(hint, /bigint/)
  for (const v of [1.5, -0, NaN, -Infinity, 2 ** 40, { a: [1, { b: 2.5 }] }]) {
    await f.set([k], v)
    assert.deepEqual(lastWrite(s).write.change.value, v, `${String(v)} goes out as it was written`)
  }
  await f.set([k], [1, 'two', new Uint8Array([3])])
  assert.deepEqual(lastWrite(s).write.change.value, [1, 'two', new Uint8Array([3])], 'arrays and bytes go out')
})

// ---- The handle ----

test('a write resolves at its answer, once committed, with its version (subscribe.24, .26)', async () => {
  const s = new Script()
  const f = await opened(s)
  s.auto.writes = false
  const k = keyIn(1)
  const h = f.set([k, 'n'], 1)
  await settle()
  assert.equal(s.kind('write').length, 1)
  assert.equal(await settled(h), false, 'sent, not answered')
  s.reply(s.last(), { code: 0, version: { epoch: 1, seq: 3 } })
  s.flush()
  const ack = await h
  assert.deepEqual(ack.key, [k, 'n'])
  assert.equal(ack.version, versionText(1, 3), 'the version\'s text, not a number')
  assert.equal(typeof ack.version, 'string')
  assert.equal(ack.skipped, undefined)
})

test('a refusal nobody awaits makes no rejection: the promise is made at the first then', async () => {
  const s = new Script()
  const f = await opened(s)
  let unhandled = 0
  const count = (): void => { unhandled++ }
  process.on('unhandledRejection', count)
  try {
    f.set([''], 1)
    void f.set(['k'], 1, { ttl: 1 })
    // A stage not built is a handle too: read and never awaited, it makes no rejection.
    const h = f.set(['k'], 1)
    void h.received
    void h.replicated
    await new Promise((r) => setImmediate(r))
    await new Promise((r) => setImmediate(r))
  } finally {
    process.off('unhandledRejection', count)
  }
  assert.equal(unhandled, 0)
})

test('a deriver\'s from hands the write, checked and encoded, to its hook; nothing is sent', async () => {
  const s = new Script()
  const f = await opened(s)
  let got: Issued | null = null
  const e = { [FROM]: (w: Issued) => { got = w; return 'taken' } }
  const r = f.set(['k', 'n'], 2, { from: e }) as unknown
  assert.equal(r, 'taken')
  const w = got as unknown as Issued
  assert.deepEqual(w.change, { type: 'update', rows: ['k'], path: ['n'], at: null, value: 2 })
  assert.equal(w.body.kind, 'item')
  await settle()
  assert.equal(s.kind('write').length, 0)
  assert.equal((await fails(f.set([''], 2, { from: e }))).code, 'invalid-key', 'the checks come first')
})

test('a write takes the next number in its slot, from 1 (stream-numbers.1)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  f.set([k, 'a'], 1)
  f.set([k, 'b'], 2)
  f.set([keyIn(0, 1)], 3)
  await settle()
  assert.deepEqual(s.kind('write').map((g) => g.ask.numbers.number), [1, 2, 1])
})

// C-write (client DESIGN 5.3): the lens, each check at issue, one encode, the handle, and what
// slice 1 leaves out at issue (2.11). Each marker of lens.ts and write.ts has a test here, or in
// answer.test.ts, that goes red with it switched off (gate 20).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { CONFLICT, TIMEOUT, codeName } from '../src/codec/code.ts'
import { FeroError, refused } from '../src/error.ts'
import { FIELD_MORE, HEAD_MOST, OP_MORE, RECORD_MOST, ROOM_MOST, TTL_MORE, changeBytes } from '../src/size.ts'
import { FROM, type Issued } from '../src/write.ts'
import { op, open } from '../src/index.ts'
import { Client, NOT_NOW_MS, QUEUE_BYTES, QUEUE_MOST, SESSIONS, WRITE_MS } from '../src/client.ts'
import { MARK_STREAM } from '../src/codec/record.ts'
import { CAP } from '../src/codec/frame.ts'
import { readVersionText, versionText } from '../src/codec/version.ts'
import { type AskItem, encodeAskItem } from '../src/codec/ask.ts'
import { type Change, putSteps } from '../src/codec/change.ts'
import { Writer, varintLen } from '../src/codec/num.ts'
import { putValue } from '../src/codec/value.ts'
import { Script, keyIn, opened, settle, settled } from './script.ts'

/** The lens as app code holds it, untyped. */
type Any = any // eslint-disable-line @typescript-eslint/no-explicit-any

/** What a handle rejects with, or 'resolved'. */
const fails = async (p: PromiseLike<unknown>): Promise<FeroError> => {
  assert.ok(await settled(p), 'the handle has not ended')
  try {
    await p
  } catch (e) {
    if (e instanceof FeroError) return e
    throw e
  }
  throw new Error('it resolved')
}

/** The write of the last ASK sent. */
const lastWrite = (s: Script): AskItem & { kind: 'write' } => {
  const item = s.last().ask.item
  assert.ok(item !== null && item.kind === 'write')
  return item
}

/** A value nested `n` deep. */
const deep = (n: number): unknown => {
  let v: unknown = 1
  for (let i = 0; i < n; i++) v = { v }
  return v
}

/** `fn` throws a FeroError of `code`, its hint matching `hint`. */
const throwsCode = (fn: () => unknown, code: string, hint?: RegExp): void => {
  assert.throws(fn, (e: unknown) => e instanceof FeroError && e.code === code && (hint === undefined || hint.test(e.hint)))
}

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

test('the checks at issue refuse, send nothing and take no number (write-surface.3)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  assert.equal((await fails(f.set(['', 'x'], 1))).code, 'invalid-key')
  assert.equal((await fails(f.set([k, ''], 1))).code, 'invalid-key')
  assert.equal((await fails(f.set(['constructor'], 1))).code, 'invalid-key')
  assert.equal((await fails(f.set([k, 'toString'], 1))).code, 'invalid-key')
  assert.equal((await fails(f.set([k, '__proto__'], 1))).code, 'invalid-key')
  assert.equal((await fails(f.set([k, true], 1))).code, 'invalid-key')
  // A number step at or past 2^53 (V5-61), in the row key, the path and a remove; one below it, and its text, are taken.
  for (const n of [2 ** 53, 2 ** 53 + 2, -(2 ** 53), Infinity]) {
    assert.equal((await fails(f.set([n], 1))).code, 'invalid-key', String(n))
    assert.equal((await fails(f.set([k, 'x', n], 1))).code, 'invalid-key', String(n))
    assert.equal((await fails(f.remove([k, n]))).code, 'invalid-key', String(n))
  }
  assert.equal((await fails(f.set([k, ...Array(10).fill('p')], deep(55)))).code, 'unencodable')
  const e = await fails(f.remove([k, '']))
  assert.deepEqual([e.code, e.outcome, e.resource], ['invalid-key', 'refused', 'orders'])
  assert.equal(s.kind('write').length, 0, 'nothing sent')
  await f.set([k], 1)
  assert.equal(s.last().ask.numbers.number, 1, 'no number taken by a refusal')
  // Below the bound a number step is taken as its text, and so is a text of 2^53's own digits.
  await f.set([k, 2 ** 53 - 1], 2)
  assert.equal(s.last().ask.numbers.number, 2)
  await f.set([k, String(2 ** 53)], 3)
  assert.equal(s.last().ask.numbers.number, 3, 'a text step is no number step')
})

test('the root takes no write: bad-path', async () => {
  const s = new Script()
  const f = await opened(s)
  assert.equal((await fails(f.set([], 1))).code, 'bad-path')
  assert.throws(() => (f.data as Any)(), (e: unknown) => e instanceof FeroError && e.code === 'bad-path')
  assert.equal((await fails(f.set('a' as never, 1))).code, 'bad-path', 'a path that is not an array')
})

test('W2: a write at the root, in every form, is bad-path with nothing sent, its hint naming the ways and fero.drop (write-surface.5; spec/SURFACE.md 5.10 pick 2)', async () => {
  const s = new Script()
  const f = await opened(s)
  const data = f.data as Any
  const root = (e: FeroError, form: string): void => {
    assert.equal(e.code, 'bad-path', form)
    assert.match(e.hint, /each row, or each room, on its own/, form)
    assert.match(e.hint, /fero\.drop\(name\), which is not built yet/, form)
  }
  root(await fails(f.set([], 1)), 'f.set([], v)')
  root(await fails(f.remove([])), 'f.remove([])')
  root(await fails(data.set(1)), 'f.data.set(v)')
  root(await fails(data.remove()), 'f.data.remove()')
  root(await fails(f.batch([{ key: [], value: 1 }])), 'a batch item of key []')
  root(await fails(f.batch([{ key: [keyIn(0)], value: 1 }, { key: [], remove: true }])), 'a second item of key []')
  root(await fails(f.set([], () => 1)), 'set(fn) at the root')
  root(await fails(data.set(() => 1)), 'f.data.set(fn)')
  assert.equal(s.kind('write').length, 0, 'nothing sent')
})

test('an assignment throws a refusal at issue, and so does delete', async () => {
  const s = new Script()
  const f = await opened(s)
  assert.throws(() => { (f.data as Any)[''] = 1 }, (e: unknown) => e instanceof FeroError && e.code === 'invalid-key')
  assert.throws(() => { (f.data as Any).k.n = 1n }, (e: unknown) => e instanceof FeroError && e.code === 'unencodable')
  assert.throws(() => { delete (f.data as Any).k[''] }, (e: unknown) => e instanceof FeroError && e.code === 'invalid-key')
  ;(f.data as Any).k.n = 5
  delete (f.data as Any).k.m
  await settle()
  const [set, remove] = s.kind('write').map((g) => (g.ask.item as { write: { change: unknown } }).write.change)
  assert.deepEqual(set, { type: 'update', rows: ['k'], path: ['n'], at: null, value: 5 })
  assert.deepEqual(remove, { type: 'remove', rows: ['k'], path: ['m'], at: null, value: undefined })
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

test('a key with no text form and a call path with no UTF-8 form are refusals at issue, never a throw (error-shape.1)', async () => {
  const s = new Script()
  const f = await opened(s)
  const bare = Object.create(null) as object
  const loud = { toString: (): string => { throw new Error('no text') } }
  for (const step of [bare, loud]) {
    assert.equal((await fails(f.set([step as never], 1))).code, 'invalid-key')
    assert.equal((await fails(f.remove([step as never]))).code, 'invalid-key')
  }
  const e = await fails((f.data as Any).k['a\ud800'].m() as PromiseLike<unknown>)
  assert.equal([e.code, e.outcome].join(' '), 'unencodable refused')
  assert.equal((await fails(f.set(['k', 'a\ud800'], 1))).code, 'unencodable', 'as a write with the same step')
  assert.equal(s.kind('call').length + s.kind('write').length, 0, 'nothing went out')
})

test('an item that would not fit one frame is too-large', async () => {
  const s = new Script()
  const f = await opened(s)
  assert.equal((await fails(f.set([keyIn(0)], 'x'.repeat(CAP)))).code, 'too-large')
})

/** The length `n` at which `make(n)`'s change takes exactly `most` bytes: a text of about 1 MiB takes its length's varint of 3 bytes. */
const sized = (make: (n: number) => Change, most: number): number => {
  const n = most - 64 + (most - changeBytes(make(most - 64)))
  assert.equal(changeBytes(make(n)), most)
  return n
}

test('W1: a write whose record could never fit an empty batch is too-large at issue, nothing sent; one at the bound goes (write-surface.4; spec/SURFACE.md 5.10 pick 1)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  const most = ROOM_MOST - RECORD_MOST
  assert.equal([RECORD_MOST, OP_MORE, ROOM_MOST].join(), [52, 8, 2 ** 20 - 55].join(), 'the kernel\'s bounds')
  const big = (e: FeroError, what: string): void => {
    assert.equal(e.code, 'too-large', what)
    assert.match(e.hint, /at most 1 MiB/, what)
  }
  // A row's write: the largest the kernel takes goes, one byte more does not.
  const row = sized((n) => ({ type: 'update', rows: [k], path: [], at: null, value: 'x'.repeat(n) }), most)
  big(await fails(f.set([k], 'x'.repeat(row + 1))), 'a row one byte past')
  assert.throws(() => { (f.data as Any)[k] = 'x'.repeat(row + 1) }, (e: unknown) => e instanceof FeroError && e.code === 'too-large')
  // A field's write, and a remove whose path is long.
  const field = sized((n) => ({ type: 'update', rows: [k], path: ['f'], at: null, value: 'x'.repeat(n) }), most)
  big(await fails(f.set([k, 'f'], 'x'.repeat(field + 1))), 'a field one byte past')
  const gone = sized((n) => ({ type: 'remove', rows: [k], path: ['p'.repeat(n)], at: null, value: undefined }), most)
  big(await fails(f.remove([k, 'p'.repeat(gone + 1)])), 'a remove one byte past')
  // An op: 8 bytes less, since its record holds its result.
  const opAt = sized((n) => ({ type: 'update', rows: [k], path: ['p'.repeat(n)], at: null, value: 1 }), most - OP_MORE)
  big(await fails(f.set([k, 'p'.repeat(opAt + 1)], op.incr(1))), 'an op one byte past')
  assert.equal(s.kind('write').length, 0, 'nothing sent')
  await f.set([k], 'x'.repeat(row))
  await f.set([k, 'f'], 'x'.repeat(field))
  await f.remove([k, 'p'.repeat(gone)])
  await f.set([k, 'p'.repeat(opAt)], op.incr(1))
  await f.set([k, 'p'.repeat(opAt + 1)], 1)
  assert.equal(s.kind('write').length, 5, 'at the bound each goes; a plain write of the op\'s key one byte past goes too')
  assert.equal(s.last().ask.numbers.number, 5, 'no number taken by a refusal')
})

/** The fields of a merge of `keys` keys: `keys - 1` small ones and a text of `n` units last. */
const mergeFields = (keys: number, n: number): Record<string, unknown> => {
  const o: Record<string, unknown> = {}
  for (let i = 1; i < keys; i++) o[`k${i}`] = i
  o.pad = 'x'.repeat(n)
  return o
}

test('W1: a merge is reckoned as the kernel reckons it, a record a key: at the bound it goes, one byte past it is too-large, nothing sent (write-surface.4; spec/SURFACE.md 5.12, item 2)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  assert.equal(FIELD_MORE, 2, 'the kernel\'s FIELD_MORE')
  // For each key, a record's most, the row key's bytes and 2: `merge_most`, with no op's 8.
  const w = new Writer(32)
  putSteps(w, [k])
  const each = RECORD_MOST + w.n + FIELD_MORE
  const at = [1, 2000].map((keys) => {
    const n = sized((n) => ({ type: 'update', rows: [k], path: [], at: null, value: mergeFields(keys, n) }), ROOM_MOST - RECORD_MOST - keys * each)
    return [keys, n] as const
  })
  for (const [keys, n] of at) {
    const e = await fails(f.set([k], op.merge(mergeFields(keys, n + 1))))
    assert.equal(e.code, 'too-large', `a merge of ${keys} keys one byte past`)
    assert.match(e.hint, /at most 1 MiB/)
  }
  assert.equal(s.kind('write').length, 0, 'nothing sent')
  for (const [keys, n] of at) await f.set([k], op.merge(mergeFields(keys, n)))
  assert.equal(s.kind('write').length, 2, 'at the bound each goes')
})

test('W1: a batch is reckoned with its items summed: past the bound it is too-large, nothing sent (write-surface.4)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  const a = 'x'.repeat(500_000)
  const first = changeBytes({ type: 'update', rows: [k], path: ['a'], at: null, value: a })
  const b = sized((n) => ({ type: 'update', rows: [k], path: ['b'], at: null, value: 'x'.repeat(n) }), ROOM_MOST - 2 * RECORD_MOST - first)
  const e = await fails(f.batch([{ key: [k, 'a'], value: a }, { key: [k, 'b'], value: 'x'.repeat(b + 1) }]))
  assert.equal(e.code, 'too-large')
  assert.match(e.hint, /a batch holds at most 1 MiB/)
  // An op's item counts 8 more.
  const ops = sized((n) => ({ type: 'update', rows: [k], path: ['b'.repeat(n)], at: null, value: 1 }), ROOM_MOST - 2 * RECORD_MOST - first - OP_MORE)
  assert.equal((await fails(f.batch([{ key: [k, 'a'], value: a }, { key: [k, 'b'.repeat(ops + 1)], value: op.incr(1) }]))).code, 'too-large')
  assert.equal(s.kind('write').length, 0, 'nothing sent')
  await f.batch([{ key: [k, 'a'], value: a }, { key: [k, 'b'], value: 'x'.repeat(b) }])
  await f.batch([{ key: [k, 'a'], value: a }, { key: [k, 'b'.repeat(ops)], value: op.incr(1) }])
  assert.equal(s.kind('write').length, 2, 'at the bound each goes')
})

/** The bytes of a write of `value` at row `k`, as encoded once at issue. */
const itemBytes = (k: string, value: unknown): number =>
  encodeAskItem({ kind: 'write', write: { change: { type: 'update', rows: [k], path: [], at: null, value }, guard: { kind: 'none' }, marked: false } }).bytes.length

test('too-large counts the whole ASK: its head at its most, the resource\'s name in the check, and the item, against the frame cap', async () => {
  const s = new Script()
  // A name this long leaves the item under a record's bound (write-surface.4), so the frame's cap is what refuses.
  const long = CAP - 900_000
  const name = 'n'.repeat(long)
  const f = await opened(s, name)
  const k = keyIn(0)
  const head = HEAD_MOST + varintLen(long) + long + 2
  // A string of n bytes takes n and its length's varint, 3 bytes at this size (about 900 KB).
  let n = CAP - head - 64
  n += CAP - (head + itemBytes(k, 'x'.repeat(n)))
  assert.equal(head + itemBytes(k, 'x'.repeat(n)), CAP, 'a write whose ASK is at most the cap')
  assert.equal((await fails(f.set([k], 'x'.repeat(n + 1)))).code, 'too-large', 'one byte past the cap, the name counted')
  s.auto.writes = false
  const w = f.set([k], 'x'.repeat(n))
  await settle()
  assert.equal(s.kind('write').length, 1, 'at the cap, it is sent')
  assert.ok(s.frames[s.frames.length - 1]!.bytes.length - 12 <= CAP)
  assert.equal(await settled(w), false)
})

test('too-large counts a call\'s path, which rides its head; the client goes on after it', async () => {
  const s = new Script()
  const f = await opened(s)
  s.drive = false
  const c = (f.data as Any)['x'.repeat(5000)].m('y'.repeat(CAP - 2000))
  assert.equal((await fails(c)).code, 'too-large')
  const w = f.set([keyIn(0)], 1)
  assert.doesNotThrow(() => s.pump())
  assert.equal(await settled(w), true, 'a later write goes and is answered')
})

test('a name whose hint would not fit one frame is refused bad-name at open', async () => {
  const s = new Script()
  const p = open('n'.repeat(CAP), { hosts: 'a' }, s.client)
  assert.equal(await settled(p), true, 'refused at once')
  const e = await p.then(() => null, (x: unknown) => x)
  assert.ok(e instanceof FeroError)
  assert.equal(e.code, 'bad-name')
  assert.equal(s.drains.length, 0, 'nothing was sent')
})

test('what slice 1 leaves out is refused where it is called, and its hint says it is not built yet', async () => {
  const s = new Script()
  const f = await opened(s)
  const lens = (f.data as Any).k
  throwsCode(() => lens.at('x'), 'bad-path', /not built yet/)
  throwsCode(() => lens.changes(), 'no-such-method', /not built yet/)
  throwsCode(() => lens.past(), 'no-such-method', /not built yet/)
  // batch() is the handle's (spec/SURFACE.md 5.8 pick 9): on a lens, its hint names it there.
  throwsCode(() => lens.batch([]), 'no-such-method', /f\.batch/)
  throwsCode(() => lens.scan(), 'no-such-method', /not built yet/)
  // get's and connect's options: get() and connect() themselves are built (select.test.ts).
  const g = await fails(lens.get({ consistency: 'any' }))
  assert.equal(g.code, 'bad-arg')
  assert.match(g.hint, /not built yet/)
  throwsCode(() => lens.connect({ signal: null }), 'bad-target', /not built yet/)
  throwsCode(() => lens.connect(5), 'bad-arg', /not built yet/)
  for (const opts of [{ while: 'session' }, { once: 'x' }, { timeout: 5 }, { if: { lock: 'x' } }, { if: { version: '11', equals: 1 } }, { from: {} }, 5]) {
    const e = await fails(f.set(['k'], 1, opts))
    assert.equal(e.code, 'bad-arg', JSON.stringify(opts))
  }
  const h = f.set(['k'], 1)
  assert.equal((await fails(h.received)).code, 'bad-arg')
  assert.equal((await fails(h.replicated)).code, 'bad-arg')
  await h
})

test('no hint or message a user reads names a build step or a slice', async () => {
  const s = new Script()
  const f = await opened(s)
  const lens = (f.data as Any).k
  const texts: string[] = []
  const take = (e: unknown): void => {
    if (e instanceof FeroError) texts.push(e.hint, e.message)
    else if (e instanceof Error) texts.push(e.message)
  }
  const tryIt = (fn: () => unknown): void => { try { fn() } catch (e) { take(e) } }
  for (const fn of [() => lens.at('x'), () => lens.changes(), () => lens.past(), () => lens.batch([]), () => lens.scan(),
    () => lens.connect({ until: 1 }), () => lens.connect(5), () => (f.data as Any).filter(1)]) tryIt(fn)
  take(await fails(lens.get({ consistency: 'any' })))
  for (const w of [f.set(['k'], 1n), f.set(['k'], 1, { while: 'session' }), f.set(['k'], 1, { if: { lock: 'x' } })]) take(await fails(w))
  // A ttl's and a touch's refusals (spec/SURFACE.md 5.13 pick 12).
  for (const w of [f.set(['k'], 1, { ttl: 0 }), f.set(['k', 'n'], 1, { ttl: 5 }), f.remove(['k'], { ttl: 5 }), f.touch(['k']), f.touch(['k'], { ttl: 5, lease: 5 }),
    f.touch(['k', 'n'], { ttl: 5 }), f.set(['k'], () => 1, { ttl: 5 })]) take(await fails(w))
  // set(fn)'s refusals (spec/SURFACE.md 5.10 picks 2, 4, 6 and 7).
  for (const w of [f.set([], () => 1), f.set(['k'], () => 1, { from: {} }), f.set(['k'], () => 1, { if: { absent: true } }), f.set(['k'], () => () => 1)]) take(await fails(w))
  take(await fails(f.batch([{ key: ['k'], value: () => 1 }])))
  const h = f.set(['k'], 1)
  take(await fails(h.received))
  take(await fails(h.replicated))
  await h
  for (const opts of [{ hosts: 'a', rendezvous: 'x' }, { hosts: 'a', hold: 'all' }, {}]) {
    take(await open('x', opts as Any, s.client).then(() => null, (e: unknown) => e))
  }
  take(await open('x', { hosts: 'a' }).then(() => null, (e: unknown) => e))
  for (let n = 0; n < 256; n++) {
    const name = codeName(n)
    if (name !== null) take(refused(name, 'r'))
  }
  // A link fault's text, which the fault printer shows: a SUB, which a client is never sent.
  s.bytes(s.last().link, Uint8Array.of(0x30, 0, 0, 0, 0, 0))
  s.flush()
  assert.ok(s.faults.length > 0)
  for (const e of s.faults) take(e)
  assert.ok(texts.length > 80)
  for (const t of texts) assert.doesNotMatch(t, /\b(slice|step) ?[0-9A-Z]|\b[A-Z][0-9]+[a-z]?\b/, t)
})

test('a version guard takes the version\'s text and goes out as field 15 kind 1, its epoch and sequence (SHAPES 3.2)', async () => {
  const s = new Script()
  const f = await opened(s)
  await f.set([keyIn(0)], 1, { if: { version: versionText(1, 5) } })
  assert.deepEqual(lastWrite(s).write.guard, { kind: 'version', version: { epoch: 1, seq: 5 } })
  await f.set([keyIn(0)], 1, { if: { version: versionText(65_535, 2 ** 47 - 1) } })
  assert.deepEqual(lastWrite(s).write.guard, { kind: 'version', version: { epoch: 65_535, seq: 2 ** 47 - 1 } }, 'past 2^53 too: no number is made')
})

test('a version guard that is not one version\'s one text is refused bad-position at issue, and nothing is sent', async () => {
  const s = new Script()
  const f = await opened(s)
  const n = s.kind('write').length
  for (const v of [2 ** 47 + 5, 5, '', '5', '15X', '205', '1I', '1i', '1 ', 'ZZZZZZZZZZZZZZ', null, undefined, {}, 5n]) {
    const e = await fails(f.set([keyIn(0)], 1, { if: { version: v } }))
    assert.deepEqual([e.code, e.outcome], ['bad-position', 'refused'], String(v))
    assert.ok(e.hint.length > 0)
  }
  assert.equal(s.kind('write').length, n)
})

test('C5 and A2\'s C2: if: { absent: true } goes out as guard kind 3, and present as kind 4, on a row\'s lens and, since A2, a field\'s; any if but the five built is bad-arg (spec/SURFACE.md 5.5 pick 5, 5.6 pick 12, 5.11, 5.13 pick 10)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  await f.set([k], 1, { if: { absent: true } })
  assert.deepEqual(lastWrite(s).write.guard, { kind: 'absent' })
  await f.set([k], 2, { if: { present: true } })
  assert.deepEqual(lastWrite(s).write.guard, { kind: 'present' })
  await f.remove([k], { if: { present: true } })
  assert.deepEqual([lastWrite(s).write.change.type, lastWrite(s).write.guard], ['remove', { kind: 'present' }])
  await f.remove([k], { if: { absent: true } })
  assert.deepEqual([lastWrite(s).write.change.type, lastWrite(s).write.guard], ['remove', { kind: 'absent' }])
  // On a field's lens each tests the field at the leader (`field-guards.1`): the same kinds go.
  for (const one of ['absent', 'present'] as const) {
    await f.set([k, 'n'], 1, { if: { [one]: true } })
    assert.deepEqual([lastWrite(s).write.change.path, lastWrite(s).write.guard], [['n'], { kind: one }], `a field write, ${one}`)
    await (f.data as Any)[k].a.b.remove({ if: { [one]: true } })
    assert.deepEqual([lastWrite(s).write.change.type, lastWrite(s).write.change.path, lastWrite(s).write.guard], ['remove', ['a', 'b'], { kind: one }], `a field remove, ${one}`)
  }
  const n = s.kind('write').length
  for (const cond of [{ absent: false }, { present: false }, { absent: 1 }, { absent: 'true' }, { absent: true, version: versionText(0, 1) },
    { absent: true, present: true }, { equals: 1, version: versionText(0, 1) }, { equals: 1, absent: true }, { lock: 'x' }, { expired: false }, { expired: 1 },
    { expired: true, absent: true }, {}, null, 5]) {
    const e = await fails(f.set([k], 1, { if: cond }))
    assert.equal(e.code, 'bad-arg', JSON.stringify(cond))
    for (const named of [/if: \{ version \}/, /if: \{ absent: true \}/, /if: \{ present: true \}/, /if: \{ expired: true \}/, /if: \{ equals: value \}/]) {
      assert.match(e.hint, named, 'the hint names the five conditions built')
    }
  }
  assert.equal(s.kind('write').length, n, 'nothing sent')
})

test('C2 (spec/SURFACE.md 5.11): if: { equals: v } goes out as guard kind 2 with v\'s bytes, on a row\'s lens, a field\'s lens and a batch\'s item, undefined among them; a v the codec refuses is unencodable, nothing sent', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  const v = { b: [1, 'x', { c: null }], a: new Uint8Array([7, 8]) }
  await f.set([k], 1, { if: { equals: v } })
  assert.deepEqual(lastWrite(s).write.guard, { kind: 'equals', value: v }, 'a row\'s lens')
  await (f.data as Any)[k].set(2, { if: { equals: undefined } })
  assert.deepEqual(lastWrite(s).write.guard, { kind: 'equals', value: undefined }, 'undefined, through the lens')
  assert.ok(Object.hasOwn(lastWrite(s).write.guard, 'value'), 'undefined is sent as a value')
  await (f.data as Any)[k].n.set(5, { if: { equals: 4 } })
  assert.deepEqual([lastWrite(s).write.change.path, lastWrite(s).write.guard], [['n'], { kind: 'equals', value: 4 }], 'a field\'s lens')
  await (f.data as Any)[k].a.b.remove({ if: { equals: 'x' } })
  assert.deepEqual([lastWrite(s).write.change.type, lastWrite(s).write.guard], ['remove', { kind: 'equals', value: 'x' }], 'a field remove')
  await f.batch([{ key: [k, 'a'], value: 1, if: { equals: v } }, { key: [k, 'b'], remove: true, if: { equals: undefined } }])
  const items = [s.last().ask.item, ...(s.last().ask.more ?? [])].map((i) => (i !== null && i.kind === 'write' ? i.write.guard : null))
  assert.deepEqual(items, [{ kind: 'equals', value: v }, { kind: 'equals', value: undefined }], 'a batch\'s items')
  // The bytes: kind 2, then v as SHAPES 4 puts it, where the guard sits (SHAPES 7.5 field 15).
  const item = (guard: Any): number[] => [...encodeAskItem({ kind: 'write', write: { change: { type: 'update', rows: [k], path: [], at: null, value: 1 }, guard, marked: false } }).bytes]
  for (const operand of [v, undefined, null, 4, 'x']) {
    const none = item({ kind: 'none' })
    const eq = item({ kind: 'equals', value: operand })
    let i = 0
    while (i < none.length && eq[i] === none[i]) i++
    const w = new Writer(64)
    putValue(w, operand)
    assert.deepEqual(eq.slice(i, i + 1 + w.n), [2, ...w.copy()], `kind 2 and the bytes of ${String(operand)}`)
    assert.equal(eq.length, none.length + w.n, 'the operand alone added')
  }
  // A v the codec refuses: unencodable, on a write and on a batch's item; nothing sent.
  const n = s.kind('write').length
  for (const bad of [() => 1, 1n, new Date(0), deep(61), { a: op.incr(1) }]) {
    const e = await fails(f.set([k], 1, { if: { equals: bad } }))
    assert.deepEqual([e.code, e.outcome], ['unencodable', 'refused'], String(bad))
    const b = await fails(f.batch([{ key: [k, 'a'], value: 1 }, { key: [k, 'b'], value: 1, if: { equals: bad } }]))
    assert.equal(b.code, 'unencodable', `a batch's item, ${String(bad)}`)
  }
  assert.equal(s.kind('write').length, n, 'nothing sent')
})

test('C5: the wire\'s guard kinds are 3 for absent and 4 for present (SHAPES 7.5 field 15)', () => {
  const k = keyIn(0)
  const tail = (kind: 'none' | 'absent' | 'present'): number[] => {
    const b = encodeAskItem({ kind: 'write', write: { change: { type: 'update', rows: [k], path: [], at: null, value: 1 }, guard: { kind }, marked: false } }).bytes
    return [...b]
  }
  const none = tail('none')
  const at = (kind: 'absent' | 'present'): number => {
    const b = tail(kind)
    let i = 0
    while (i < none.length && b[i] === none[i]) i++
    return b[i] as number
  }
  assert.equal(at('absent'), 3)
  assert.equal(at('present'), 4)
})

test('C5: a refused absent or present rejects conflict, its current the row\'s version as text', async () => {
  const s = new Script()
  const f = await opened(s)
  s.auto.writes = false
  const k = keyIn(0)
  const h = f.set([k], 1, { if: { absent: true } })
  await settle()
  s.reply(s.last(), { code: 50, current: { epoch: 2, seq: 9 } })
  s.flush()
  const e = await fails(h)
  assert.deepEqual([e.code, e.current], ['conflict', versionText(2, 9)])
  const g = f.set([k], 1, { if: { present: true } })
  await settle()
  s.reply(s.last(), { code: 50, current: { epoch: 0, seq: 0 } })
  s.flush()
  const e2 = await fails(g)
  assert.deepEqual([e2.code, e2.current], ['conflict', versionText(0, 0)], 'a row never written: (0, 0)')
})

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

test('A2\'s C1: op.incr, op.max and op.min put their kind and bounds on the wire, the operand as the change\'s value, on a row\'s lens and a field\'s (spec/SURFACE.md 5.6 pick 12)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  const data = f.data as Any
  const sent = (): unknown => {
    const w = lastWrite(s).write
    return [w.change.type, w.change.path, w.change.value, w.op]
  }
  await f.set([k], op.incr(5))
  assert.deepEqual(sent(), ['update', [], 5, { kind: 'add' }])
  await data[k].stock.set(op.incr(-1, { min: 0 }))
  assert.deepEqual(sent(), ['update', ['stock'], -1, { kind: 'bounded', min: { value: 0 }, max: null }])
  await data[k].stock.set(op.incr(2, { max: 10 }))
  assert.deepEqual(sent(), ['update', ['stock'], 2, { kind: 'bounded', min: null, max: { value: 10 } }])
  await data[k].stock.set(op.incr(0.5, { min: -1, max: 1.5 }))
  assert.deepEqual(sent(), ['update', ['stock'], 0.5, { kind: 'bounded', min: { value: -1 }, max: { value: 1.5 } }])
  // Bounds with neither bound given bound nothing: the plain add.
  await data[k].stock.set(op.incr(3, {}))
  assert.deepEqual(sent(), ['update', ['stock'], 3, { kind: 'add' }])
  await data[k].best.set(op.max(7))
  assert.deepEqual(sent(), ['update', ['best'], 7, { kind: 'max' }])
  await data[k].low.set(op.min(-2))
  assert.deepEqual(sent(), ['update', ['low'], -2, { kind: 'min' }])
  // With a guard, and in an assignment: ops are values.
  await data[k].stock.set(op.incr(1), { if: { present: true } })
  assert.deepEqual([lastWrite(s).write.guard, lastWrite(s).write.op], [{ kind: 'present' }, { kind: 'add' }])
  data[k].stock = op.incr(4)
  await settle()
  assert.deepEqual(sent(), ['update', ['stock'], 4, { kind: 'add' }])
  // A plain write carries no op.
  await data[k].stock.set(4)
  assert.equal(lastWrite(s).write.op, undefined)
})

test('A2\'s C1: an op\'s ack.value is its answer\'s result; a plain write\'s ack has none (spec/SURFACE.md 5.6 pick 12)', async () => {
  const s = new Script()
  const f = await opened(s)
  s.auto.writes = false
  const k = keyIn(1)
  const h = (f.data as Any)[k].stock.set(op.incr(-1, { min: 0 }))
  await settle()
  s.reply(s.last(), { code: 0, version: { epoch: 0, seq: 4 }, result: { value: 6 } })
  s.flush()
  const ack = await h
  assert.deepEqual([ack.version, ack.value], [versionText(0, 4), 6])
  // A repeat's answer, from a kept answer, has the version and no result: no value.
  const r = f.set([k, 'n'], op.max(3))
  await settle()
  s.reply(s.last(), { code: 0, version: { epoch: 0, seq: 5 } })
  s.flush()
  const again = await r
  assert.deepEqual([again.version, again.value], [versionText(0, 5), undefined])
  const p = f.set([k, 'n'], 3)
  await settle()
  s.reply(s.last(), { code: 0, version: { epoch: 0, seq: 6 }, result: { value: 9 } })
  s.flush()
  assert.equal((await p).value, undefined, 'value is an op\'s alone')
})

test('A2\'s C1: an op A2 does not build, or one given what it does not take, is bad-arg at issue and nothing goes (spec/SURFACE.md 5.6 held back 6 and 7, pick 12)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  const n = s.kind('write').length
  const encodes = s.client.tally.encodes
  const bad: [unknown, RegExp][] = [
    [op.push(1), /op.push is not built yet/],
    [op.now(), /op.now is not built yet/],
    [op.max('a'), /on a text it is not built yet/],
    [op.min('a'), /on a text it is not built yet/],
    [(op.incr as Any)('1'), /a number/],
    [(op.incr as Any)(1n), /a number/],
    [(op.incr as Any)(1, { min: '0' }), /min that is a number/],
    [(op.incr as Any)(1, { max: null }), /max that is a number/],
    [(op.incr as Any)(1, { min: 0, step: 1 }), /no other key/],
    [(op.incr as Any)(1, null), /\{ min, max \}/],
    [(op.incr as Any)(1, 5), /\{ min, max \}/],
    [(op.incr as Any)(1, {}, 2), /op.incr\(n, \{ min, max \}\)/],
    [(op.max as Any)(1, 2), /one number/],
    [(op.min as Any)(), /one number/],
    [{ a: op.incr(1) }, /whole value/],
    [[1, op.incr(1)], /whole value/],
    [{ deep: [{ x: op.max(1) }] }, /whole value/],
  ]
  for (const [v, hint] of bad) {
    const e = await fails((f.data as Any)[k].n.set(v))
    assert.deepEqual([e.code, e.outcome], ['bad-arg', 'refused'], String(hint))
    assert.match(e.hint, hint)
    const a = await fails(f.set([k], v))
    assert.equal(a.code, 'bad-arg', `the array form, ${String(hint)}`)
  }
  assert.throws(() => { (f.data as Any)[k].n = op.push(1) }, (e: unknown) => e instanceof FeroError && e.code === 'bad-arg', 'an assignment throws')
  assert.equal(s.kind('write').length, n, 'nothing sent')
  // An op inside a value reaches the codec, which refuses it; nothing else is encoded.
  assert.ok(s.client.tally.encodes - encodes <= 6, 'only the values an op sits inside are encoded')
})

test('the merges\' C3: op.merge puts kind 5 on the wire, its fields as the change\'s value, on a row\'s lens, with a guard or none; its ack has no value (spec/SURFACE.md 5.9; field-records.1)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  const data = f.data as Any
  const sent = (): unknown => {
    const w = lastWrite(s).write
    return [w.change.type, w.change.rows.length, w.change.path, w.change.value, w.guard, w.op]
  }
  await f.set([k], op.merge({ b: 1, a: 'x' }))
  assert.deepEqual(sent(), ['update', 1, [], { b: 1, a: 'x' }, { kind: 'none' }, { kind: 'merge' }])
  await data[k].set(op.merge({ n: [1, { m: 2 }] }), { if: { present: true } })
  assert.deepEqual(sent(), ['update', 1, [], { n: [1, { m: 2 }] }, { kind: 'present' }, { kind: 'merge' }])
  const bare = Object.assign(Object.create(null) as object, { z: 1 })
  await data[k].set(op.merge(bare))
  assert.deepEqual(sent(), ['update', 1, [], { z: 1 }, { kind: 'none' }, { kind: 'merge' }])
  data[k] = op.merge({ q: true })
  await settle()
  assert.deepEqual(sent(), ['update', 1, [], { q: true }, { kind: 'none' }, { kind: 'merge' }])
  // Its answer is done with a version and no result: the ack has no value (5.8 pick 15).
  s.auto.writes = false
  const h = f.set([k], op.merge({ a: 2 }))
  await settle()
  s.reply(s.last(), { code: 0, version: { epoch: 0, seq: 9 } })
  s.flush()
  const ack = await h
  assert.deepEqual([ack.version, ack.value], [versionText(0, 9), undefined])
})

test('the merges\' C3: a merge on a field\'s lens, or one given what it does not take, is bad-arg at issue; a key no field can take is invalid-key; nothing goes (spec/SURFACE.md 5.9)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  const n = s.kind('write').length
  const bad: [unknown, unknown[], string, RegExp?][] = [
    [op.merge({ a: 1 }), [k, 'n'], 'bad-arg', /Merge into a row/],
    [op.merge({ a: 1 }), [k, 'n', 'm'], 'bad-arg', /Merge into a row/],
    [(op.merge as Any)(), [k], 'bad-arg', /one object/],
    [(op.merge as Any)({ a: 1 }, { b: 2 }), [k], 'bad-arg', /one object/],
    [(op.merge as Any)(null), [k], 'bad-arg', /one object/],
    [(op.merge as Any)(5), [k], 'bad-arg', /one object/],
    [(op.merge as Any)([1, 2]), [k], 'bad-arg', /one object/],
    [(op.merge as Any)(new Map([['a', 1]])), [k], 'bad-arg', /one object/],
    [(op.merge as Any)(new Date(0)), [k], 'bad-arg', /one object/],
    [op.merge({}), [k], 'bad-arg', /at least one field/],
    [op.merge({ '': 1 }), [k], 'invalid-key'],
    [op.merge({ a: 1, constructor: 2 }), [k], 'invalid-key'],
    [op.merge({ toString: 2 }), [k], 'invalid-key'],
    [op.merge({ a: op.incr(1) }), [k], 'bad-arg', /whole value/],
    [op.merge({ a: { b: [op.max(1)] } }), [k], 'bad-arg', /whole value/],
    [op.merge({ a: 1n }), [k], 'unencodable'],
  ]
  for (const [v, key, code, hint] of bad) {
    const e = await fails(f.set(key as Any, v))
    assert.deepEqual([e.code, e.outcome], [code, 'refused'], `${JSON.stringify(key)} ${String(hint)}`)
    if (hint !== undefined) assert.match(e.hint, hint)
  }
  const data = f.data as Any
  assert.equal((await fails(data[k].n.set(op.merge({ a: 1 })))).code, 'bad-arg', 'a field\'s lens')
  assert.throws(() => { data[k].n = op.merge({ a: 1 }) }, (e: unknown) => e instanceof FeroError && e.code === 'bad-arg', 'an assignment to a field throws')
  await settle()
  assert.equal(s.kind('write').length, n, 'nothing sent')
})

test('A2\'s C1: an op is frozen and does nothing until a write takes it', () => {
  const o = op.incr(1, { min: 0 })
  assert.ok(Object.isFrozen(o))
  assert.equal(o.__op, 'incr')
  assert.equal(Object.prototype.toString.call(o), '[object fero.op]')
  assert.equal(Object.keys(o).join(), '__op')
})

// ---- A8's queue limit and methods-only (spec/SURFACE.md 5.10 picks 8 and 9; tests Q1 and M1) ----

test('Q1: with 512 app writes unanswered the next is backpressure, retryAfter 50, nothing sent and no number taken; a call and a marked write go; one answer lets the next go (write-surface.12)', async () => {
  const s = new Script()
  const f = await opened(s)
  s.auto.writes = false
  const data = f.data as Any
  const k = keyIn(0)
  assert.equal(QUEUE_MOST, 512)
  for (let i = 0; i < QUEUE_MOST; i++) void f.set([k], i)
  await settle()
  assert.equal(s.kind('write').length, 512)
  const e = await fails(f.set([k], 'next'))
  assert.deepEqual([e.code, e.outcome, e.retryAfter, e.key], ['backpressure', 'refused', NOT_NOW_MS, [k]])
  assert.equal(NOT_NOW_MS, 50)
  throwsCode(() => { data[k] = 1 }, 'backpressure')
  assert.equal((await fails(f.remove([k]))).code, 'backpressure')
  assert.equal((await fails(f.set([k, 'n'], op.incr(1)))).code, 'backpressure')
  assert.equal((await fails(f.batch([{ key: [k, 'a'], value: 1 }, { key: [k, 'b'], value: 2 }]))).code, 'backpressure')
  assert.equal((await fails(f.batch([{ key: [k, 'a'], value: 1 }]))).code, 'backpressure')
  await settle()
  assert.equal(s.kind('write').length, 512, 'nothing sent')
  // A call is the door, and a deriver's marked write waits on its own pacing: both go.
  const c = data[k].m(1)
  const st = s.client.stream(MARK_STREAM | 0x31n)
  const marked = s.client.write(s.client.resource('orders', []), [k], 'update', 1, undefined, { stream: st, number: 1n << 20n })
  assert.ok(!(marked instanceof FeroError))
  await settle()
  assert.equal(s.kind('write').length, 513, 'the marked write goes')
  assert.equal(await settled(c), true, 'the call goes, and is answered')
  assert.equal(s.kind('call').at(-1)!.ask.numbers.number, 513, 'its number the next in the slot: no refusal took one')
  // One answer, and the next write goes, with the next number.
  s.reply(s.kind('write')[0]!, { code: 0, version: { epoch: 0, seq: 1 } })
  s.flush()
  await settle()
  void f.set([k], 'next')
  await settle()
  assert.equal(s.kind('write').length, 514)
  assert.equal(s.last().ask.numbers.number, 514)
  assert.equal((await fails(f.set([k], 'again'))).code, 'backpressure', 'full again')
})

test('Q1: the waiting writes\' bytes count too: 64 writes near 1 MiB, and the next past 64 MiB is backpressure, while a small one goes; one that takes them to 2^26 exactly goes, one byte more is refused; the line has no limit (write-surface.12)', async () => {
  const s = new Script()
  const f = await opened(s)
  s.auto.writes = false
  const k = keyIn(0)
  const big = 'x'.repeat(1_040_000)
  for (let i = 0; i < 64; i++) void f.set([k], big)
  await settle()
  assert.equal(s.kind('write').length, 64)
  assert.ok(64 * itemBytes(k, big) <= QUEUE_BYTES && 65 * itemBytes(k, big) > QUEUE_BYTES)
  const e = await fails(f.set([k], big))
  assert.deepEqual([e.code, e.retryAfter], ['backpressure', NOT_NOW_MS])
  void f.set([k], 'small')
  await settle()
  assert.equal(s.kind('write').length, 65, 'a write that fits goes')
  // The edge: the bytes left to 2^26, as one write's item.
  const left = QUEUE_BYTES - 64 * itemBytes(k, big) - itemBytes(k, 'small')
  let n = left - 16
  while (itemBytes(k, 'x'.repeat(n)) < left) n++
  const edge = 'x'.repeat(n)
  assert.deepEqual([itemBytes(k, edge), itemBytes(k, `${edge}x`)], [left, left + 1])
  assert.equal((await fails(f.set([k], `${edge}x`))).code, 'backpressure', 'one byte past 2^26')
  void f.set([k], edge)
  await settle()
  assert.equal(s.kind('write').length, 66, 'at 2^26 exactly, it goes')
  assert.equal((await fails(f.set([k], 0))).code, 'backpressure', 'and then the smallest write is past it')
  // On the line, a server's own asks, nothing is counted.
  const line = new Client({ project: 'shop', wake: () => {}, line: true, now: 0 })
  const held = line.hold(line.resource('orders', ['line']))
  for (let i = 0; i <= QUEUE_MOST; i++) assert.ok(!(line.write(held, [k], 'update', i, undefined) instanceof FeroError), String(i))
})

test('Q1: with 512 app writes unanswered, set(fn) is backpressure where it is issued: the verb rejects and the assignment throws, fn is never called and nothing is sent (write-surface.12)', async () => {
  const s = new Script()
  const f = await opened(s)
  s.auto.writes = false
  const data = f.data as Any
  const k = keyIn(0)
  for (let i = 0; i < QUEUE_MOST; i++) void f.set([k], i)
  await settle()
  const frames = s.frames.length
  const subs = s.subs.length
  let calls = 0
  const fn = (): number => {
    calls++
    return 1
  }
  const e = await fails(f.set([k], fn))
  assert.deepEqual([e.code, e.outcome, e.retryAfter, e.key], ['backpressure', 'refused', NOT_NOW_MS, [k]])
  throwsCode(() => { data[k] = fn }, 'backpressure')
  throwsCode(() => { data[k].n = fn }, 'backpressure')
  await settle()
  assert.equal(calls, 0, 'fn is never called')
  assert.equal(s.subs.length, subs, 'no read is sent')
  assert.equal(s.frames.length, frames, 'nothing is sent')
})

test('Q1: any end of a waiting write frees its place, not done alone: a conflict, an unknown outcome, a destroy and a timeout each let one more write go (write-surface.12)', async () => {
  const s = new Script()
  const f = await opened(s)
  const g = await opened(s)
  s.auto.writes = false
  // Group 1's leader never comes up, so a write there is never sent and times out.
  s.hold.add('b')
  const k = keyIn(0)
  void g.set([k], 'on the second handle')
  void f.set([keyIn(1)], 'never sent')
  for (let i = 0; i < QUEUE_MOST - 2; i++) void f.set([k], i)
  await settle()
  assert.equal((await fails(f.set([k], 'next'))).code, 'backpressure', 'full')
  /** One more write goes, and then the queue is full again. */
  const oneGoes = async (after: string): Promise<void> => {
    const h = f.set([k], after)
    await settle()
    assert.equal(await settled(h), false, `after ${after}, the next write goes`)
    assert.equal((await fails(f.set([k], 'more'))).code, 'backpressure', `after ${after}, one place alone`)
  }
  const sent = s.kind('write')
  s.reply(sent[1]!, { code: CONFLICT })
  s.flush()
  await settle()
  await oneGoes('a conflict')
  // Code 90 from the leader: it may have committed, so its outcome is unknown.
  s.reply(sent[2]!, { code: TIMEOUT })
  s.flush()
  await settle()
  await oneGoes('an unknown outcome')
  await g.destroy()
  await oneGoes('a destroy')
  s.tick(WRITE_MS)
  await settle()
  await oneGoes('a timeout')
})

test('Q1: each write of a set(fn) holds a place: with 511 others it fills the queue, and its answer frees it (write-surface.12)', async () => {
  const s = new Script()
  const f = await opened(s)
  s.auto.writes = false
  const k = keyIn(0)
  for (let i = 0; i < QUEUE_MOST - 1; i++) void f.set([k], i)
  const j = keyIn(0, 1)
  const h = f.set([j], () => ({ n: 1 }))
  await settle()
  const w = s.kind('write').at(-1)!
  const item = w.ask.item
  assert.ok(item !== null && item.kind === 'write')
  assert.deepEqual([s.kind('write').length, item.write.change.rows], [QUEUE_MOST, [j]], 'the set(fn)\'s write went, the 512th')
  assert.equal((await fails(f.set([k], 'next'))).code, 'backpressure', 'it fills the queue')
  s.reply(w, { code: 0, version: { epoch: 0, seq: 9 } })
  s.flush()
  await settle()
  assert.equal(await settled(h), true)
  const next = f.set([k], 'next')
  await settle()
  assert.equal(await settled(next), false, 'its answer freed its place')
})

test('Q1: the lease\'s writes are fero\'s own and never count: a renew goes while 512 app writes wait (write-surface.12)', async () => {
  const s = new Script({ lease: true, sessionMs: 3_000 })
  const f = await opened(s)
  s.auto.writes = false
  const k = keyIn(0)
  for (let i = 0; i < QUEUE_MOST; i++) void f.set([k], i)
  await settle()
  assert.equal((await fails(f.set([k], 'next'))).code, 'backpressure', 'full')
  const id = s.idOf(SESSIONS)
  const lease = (): number => s.kind('write').filter((g) => g.ask.resource.every((b, i) => b === id[i])).length
  assert.equal(lease(), 1, 'the register, answered at the open')
  s.tick(1_000)
  await settle()
  assert.equal(lease(), 2, 'the renew goes')
})

test('M1: with a method table known, a client\'s plain write in each form is methods-only, its hint naming the methods, and no frame is sent; a call and a get go (write-surface.14)', async () => {
  const s = new Script()
  const f = await opened(s)
  const data = f.data as Any
  const k = keyIn(0)
  s.client.resource('orders', []).methods = ['add', 'close']
  const frames = s.frames.length
  const only = (e: FeroError, form: string): void => {
    assert.deepEqual([e.code, e.outcome], ['methods-only', 'refused'], form)
    assert.equal(e.hint, 'Call one of its methods: add, close.', form)
  }
  only(await fails(f.set([k], 1)), 'set')
  only(await fails(f.remove([k])), 'remove')
  only(await fails(data[k].n.set(op.incr(1))), 'an op')
  only(await fails(f.batch([{ key: [k], value: 1 }, { key: [k, 'a'], value: 2 }])), 'a batch')
  only(await fails(f.set([k], () => 1)), 'set(fn)')
  only(await fails(f.set([k], 1, { from: { [FROM]: () => 'taken' } }) as PromiseLike<unknown>), 'a deriver\'s marked write')
  assert.throws(() => { data[k] = 1 }, (e: unknown) => e instanceof FeroError && e.code === 'methods-only')
  only(await fails(f.set([''], 1)), 'before any other check')
  await settle()
  assert.equal(s.frames.length, frames, 'no frame sent')
  assert.equal(await data[k].add(1), 'add:ok', 'a call goes')
  assert.equal(await data[k].get(), undefined, 'a read goes')
  // On the line nothing is refused so: a server's own write is its handler's.
  const line = new Client({ project: 'shop', wake: () => {}, line: true, now: 0 })
  const res = line.resource('orders', ['line'])
  res.methods = ['add']
  assert.ok(!(line.write(line.hold(res), [k], 'update', 1, undefined) instanceof FeroError))
})

test('M1: with a method table known, a bare mark is methods-only, and no frame is sent (write-surface.15)', async () => {
  const s = new Script()
  await opened(s)
  const res = s.client.resource('orders', [])
  res.methods = ['add']
  const frames = s.frames.length
  const st = s.client.stream(MARK_STREAM | 0x31n)
  const m = s.client.mark(res, st, 3000, 1n << 20n)
  assert.ok(m instanceof FeroError)
  assert.deepEqual([m.code, m.hint], ['methods-only', 'Call one of its methods: add.'])
  await settle()
  assert.equal(s.frames.length, frames)
  res.methods = []
  assert.ok(!(s.client.mark(res, st, 3000, 1n << 20n) instanceof FeroError), 'with no table, it goes')
})

// C1 to C3 of spec/SURFACE.md 5.13: a row's ttl, a touch and the expired guard at issue. Planted:
// the ttl dropped where it is encoded (encodeWrite) turns C1 and C2 red; a touch sent with no ttl
// or on a field, C2; `expired` refused as before, C3.

test('C1: a set\'s ttl, a number of ms or a Duration\'s text, goes as field 20 in whole ms, rounded up, on every form (spec/SURFACE.md 5.13 picks 8 and 12)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  const data = f.data as Any
  for (const [given, ms] of [[5, 5], [1.2, 2], [0.001, 1], [2 ** 53 - 1, 2 ** 53 - 1], ['250ms', 250], ['30s', 30_000], ['10m', 600_000],
    ['2h', 7_200_000], ['7d', 604_800_000], ['1.1s', 1100], ['2.007s', 2007], ['0.27m', 16_200], ['1.5ms', 2], ['0.0001s', 1], ['007s', 7000],
    // Any number the type `${number}` takes, read as Number() reads it (spec/SURFACE.md 5.13, its review's item 4): exactly for a
    // decimal, an exponent's among them, and rounded up.
    ['1e3s', 1_000_000], ['.5s', 500], ['+1s', 1000], [' 1s', 1000], ['0x10s', 16_000], ['1 s', 1000], ['5.s', 5000], ['\n2h', 7_200_000],
    ['0b11m', 180_000], ['0o17ms', 15], ['+.25s', 250], ['2.007e0s', 2007], ['1E-3s', 1], ['1.0001e0s', 1001], ['1e-4s', 1], ['0.27e0m', 16_200],
    ['9007199254.740991e6ms', 2 ** 53 - 1], ['9007199254.7409901e3s', 2 ** 53 - 1]] as const) {
    await f.set([k], { a: 1 }, { ttl: given })
    const w = lastWrite(s).write
    assert.deepEqual([w.ttl, w.change.path, w.change.value], [ms, [], { a: 1 }], `the array form, ${String(given)}`)
  }
  await data[k].set(2, { ttl: '1s', if: { present: true } })
  assert.deepEqual([lastWrite(s).write.ttl, lastWrite(s).write.guard], [1000, { kind: 'present' }], 'through the lens, with its guard')
  // An op on a whole row is a whole-row set: it carries the ttl (pick 6).
  await data[k].set(op.incr(1), { ttl: 9 })
  assert.deepEqual([lastWrite(s).write.ttl, lastWrite(s).write.op?.kind], [9, 'add'], 'a whole row\'s op')
  await f.set([k], 3)
  assert.equal(lastWrite(s).write.ttl, undefined, 'a set with no ttl carries none')
})

test('C1: a ttl that is not a Duration of 1 ms to 2^53 - 1, or on a field, an op on a field, a merge or a remove, is refused at issue and nothing is sent (spec/SURFACE.md 5.13 picks 9 and 12; field-records.2)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  const data = f.data as Any
  const n = s.kind('write').length
  // A negative and a number that is not finite are what the type cannot keep out; '1e-400s' is a number
  // Number() reads as 0, so no ttl.
  for (const ttl of [0, -1, '1.5x', 2 ** 53, '9007199254741s', '104249991.4d', '9007199254740.992s', '0s', '0.0ms', NaN, Infinity, '', 's', ' ms',
    '1S', '-1s', '-0s', '-0x10s', 'Infinitys', '-Infinitys', 'NaNs', '1e999s', '1e-400s', '1_000s', '1s ', '1.5.5s', '0x1.8s', null, true, {}, 1n, [5]]) {
    const e = await fails(f.set([k], 1, { ttl }))
    assert.equal(e.code, 'bad-arg', String(ttl))
    assert.match(e.hint, /Give a ttl as milliseconds/)
    assert.equal((await fails(data[k].set(1, { ttl }))).code, 'bad-arg', `${String(ttl)} through the lens`)
  }
  for (const [w, what] of [[f.set([k, 'a'], 1, { ttl: 5 }), 'a field'], [data[k].n.set(op.incr(1), { ttl: 5 }), 'an op on a field'],
    [data[k].set(op.merge({ a: 1 }), { ttl: 5 }), 'a merge'], [f.set([k, 'a'], 1, { ttl: 0 }), 'a field, before the ttl is read']] as const) {
    const e = await fails(w)
    assert.equal(e.code, 'field-ttl', what)
  }
  assert.equal((await fails(f.remove([k], { ttl: 5 }))).code, 'bad-arg', 'a remove')
  assert.equal((await fails(f.set([k], () => 1, { ttl: 5 }))).code, 'bad-arg', 'set(fn)')
  await settle()
  assert.equal(s.kind('write').length, n, 'nothing sent')
})

test('C1: a ttl\'s 11 bytes count in a record\'s bound: a row that fits with no ttl may be too-large with one (write-surface.4; spec/SURFACE.md 5.13 pick 8)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  const row = sized((n) => ({ type: 'update', rows: [k], path: [], at: null, value: 'x'.repeat(n) }), ROOM_MOST - RECORD_MOST)
  const e = await fails(f.set([k], 'x'.repeat(row - 10), { ttl: 5 }))
  assert.equal(e.code, 'too-large')
  assert.equal(s.kind('write').length, 0, 'nothing sent')
  await f.set([k], 'x'.repeat(row - 11), { ttl: 5 })
  assert.equal(lastWrite(s).write.ttl, 5, 'at the bound it goes')
})

test('C1: a batch\'s row item with a ttl counts its 11 bytes in the batch\'s bound, as the kernel\'s hand_most does: one byte past it is too-large, nothing sent; at it the batch goes (write-surface.4; spec/SURFACE.md 5.13 pick 8)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  assert.equal(TTL_MORE, 11, 'the kernel\'s TTL_MORE')
  const a = 'x'.repeat(500_000)
  const first = changeBytes({ type: 'update', rows: [k], path: [], at: null, value: a })
  const b = sized((n) => ({ type: 'update', rows: [k], path: ['b'], at: null, value: 'x'.repeat(n) }), ROOM_MOST - 2 * RECORD_MOST - first - TTL_MORE)
  const e = await fails(f.batch([{ key: [k], value: a, ttl: 5 }, { key: [k, 'b'], value: 'x'.repeat(b + 1) }]))
  assert.equal(e.code, 'too-large')
  assert.match(e.hint, /a batch holds at most 1 MiB/)
  assert.equal(s.kind('write').length, 0, 'nothing sent')
  // With no ttl the same items fit: the 11 bytes are what take it past.
  await f.batch([{ key: [k], value: a }, { key: [k, 'b'], value: 'x'.repeat(b + 1) }])
  await f.batch([{ key: [k], value: a, ttl: 5 }, { key: [k, 'b'], value: 'x'.repeat(b) }])
  assert.equal(s.kind('write').length, 2, 'at the bound it goes')
})

test('C2: touch({ ttl, if }) on a row\'s lens and f.touch([k], opts) send a touch: the whole row, its value undefined, op kind 6 and the ttl (judged-writes.5; spec/SURFACE.md 5.13 picks 7 and 12)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  const data = f.data as Any
  await f.set([k], { a: 1 })
  const ack = await data[k].touch({ ttl: '30s' })
  let w = lastWrite(s).write
  assert.deepEqual([w.change.type, w.change.rows, w.change.path, w.change.at, w.change.value, w.op, w.ttl, w.guard],
    ['update', [k], [], null, undefined, { kind: 'touch' }, 30_000, { kind: 'none' }])
  assert.ok(Object.hasOwn(w.change, 'value'), 'its value is undefined, sent')
  assert.equal(typeof ack.version, 'string', 'answered as a set is')
  const version = ack.version as string
  await f.touch([k], { ttl: 5, if: { version } })
  w = lastWrite(s).write
  assert.deepEqual([w.op, w.ttl, w.guard], [{ kind: 'touch' }, 5, { kind: 'version', version: readVersionText(version) }], 'the array form, guarded')
  await f.touch([k], { ttl: 5, if: { expired: true } })
  assert.deepEqual(lastWrite(s).write.guard, { kind: 'expired' })
})

test('C2: touch() with no ttl, with a lease, on a field, at the root, or with an option it does not take is refused at issue and nothing is sent (spec/SURFACE.md 5.13 pick 7; 7.3 item 26)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  const data = f.data as Any
  const n = s.kind('write').length
  const cases: [PromiseLike<unknown>, string, RegExp][] = [
    [data[k].touch(), 'bad-arg', /new ttl/],
    [f.touch([k]), 'bad-arg', /new ttl/],
    [f.touch([k], {}), 'bad-arg', /new ttl/],
    [data[k].touch({ ttl: 5, lease: 5 }), 'bad-arg', /lease/],
    [data[k].touch({ lease: 5 }), 'bad-arg', /lease/],
    [data[k].n.touch({ ttl: 5 }), 'bad-path', /a field has no touch/],
    [f.touch([k, 'n'], { ttl: 5 }), 'bad-path', /a field has no touch/],
    [f.touch([], { ttl: 5 }), 'bad-path', /./],
    [f.touch(k as Any, { ttl: 5 }), 'bad-path', /array/],
    [data[k].touch({ ttl: 0 }), 'bad-arg', /Give a ttl/],
    [data[k].touch({ ttl: 5, once: 'x' }), 'bad-arg', /not built yet/],
    [data[k].touch({ ttl: 5, from: {} }), 'bad-arg', /mark/],
    [data[k].touch({ ttl: 5, if: { lock: 'x' } }), 'bad-arg', /if:/],
    [data[k].touch(5), 'bad-arg', /./],
  ]
  for (const [h, code, hint] of cases) {
    const e = await fails(h)
    assert.equal(e.code, code)
    assert.match(e.hint, hint)
  }
  // With a method table, a touch is a plain write: methods-only (write-surface.14).
  s.client.resource(f.name, []).methods = ['add']
  assert.equal((await fails(data[k].touch({ ttl: 5 }))).code, 'methods-only')
  await settle()
  assert.equal(s.kind('write').length, n, 'nothing sent')
})

test('C3: if: { expired: true } goes out as guard kind 6 on a row\'s lens, a field\'s lens and a remove (judged-writes.1; spec/SURFACE.md 5.13 pick 10)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  const data = f.data as Any
  await data[k].set({ n: 1 }, { if: { expired: true } })
  assert.deepEqual(lastWrite(s).write.guard, { kind: 'expired' }, 'a row\'s lens')
  await data[k].n.set(2, { if: { expired: true } })
  assert.deepEqual([lastWrite(s).write.change.path, lastWrite(s).write.guard], [['n'], { kind: 'expired' }], 'a field\'s lens')
  await f.remove([k], { if: { expired: true } })
  assert.deepEqual([lastWrite(s).write.change.type, lastWrite(s).write.guard], ['remove', { kind: 'expired' }], 'a remove')
  await f.set([k], 1, { if: { expired: true }, ttl: '1h' })
  assert.deepEqual([lastWrite(s).write.guard, lastWrite(s).write.ttl], [{ kind: 'expired' }, 3_600_000], 'with a ttl')
})

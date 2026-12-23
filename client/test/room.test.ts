// Room writes on a client (spec/SURFACE.md 5.9; `write-surface.5`, its room half, and
// `srchi-marks.15`'s): C3, `room.set(rows)` and `room.remove()` send one ask of a room write's
// bytes and answer an Ack of key `[room]`, and each refusal at issue sends nothing; R5, every other
// way to write a whole room is `bad-path`, its hint naming the way, while a row's write in the
// room goes as before. No user resource is held at depth 2 yet, so these tests put the scripted
// resource in write.ts's `DEEP`, the list only tests fill.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { FeroError } from '../src/error.ts'
import { DEEP } from '../src/key.ts'
import { QUEUE_MOST } from '../src/queue.ts'
import { NOT_NOW_MS } from '../src/route.ts'
import { op } from '../src/index.ts'
import { versionText } from '../src/codec/version.ts'
import { CAP } from '../src/codec/frame.ts'
import { type AskItem } from '../src/codec/ask.ts'
import { fails, keyIn, opened, Script, settle } from './script.ts'

/** The lens as app code holds it, untyped. */
type Any = any // eslint-disable-line @typescript-eslint/no-explicit-any

DEEP.add('orders')

/** The write of the last ASK sent. */
const lastWrite = (s: Script): AskItem & { kind: 'write' } => {
  const item = s.last().ask.item
  assert.ok(item !== null && item.kind === 'write')
  return item
}

/** `fn` throws a FeroError of `code`, its hint matching `hint`. */
const throwsCode = (fn: () => unknown, code: string, hint?: RegExp): void => {
  assert.throws(fn, (e: unknown) => e instanceof FeroError && e.code === code && (hint === undefined || hint.test(e.hint)))
}

const WAY = /Write a room with room\.set\(rows\) or room\.remove\(\)/

test('C3: room.set(rows) sends one ask, a room write of the rows, and answers an Ack of key [room] with the version', async () => {
  const s = new Script()
  const f = await opened(s)
  const room = keyIn(0)
  const data = f.data as Any
  s.auto.writes = false
  const n = s.kind('write').length
  const h = data[room].set({ u1: { name: 'a' }, u2: 2 })
  await settle()
  assert.equal(s.kind('write').length, n + 1, 'one ask')
  const w = lastWrite(s).write
  assert.deepEqual(w, { change: { type: 'update', rows: [room], path: [], at: null, value: { u1: { name: 'a' }, u2: 2 } }, guard: { kind: 'none' }, marked: false, room: true })
  assert.equal(s.last().ask.more, undefined, 'no batch')
  s.reply(s.last(), { code: 0, version: { epoch: 0, seq: 7 } })
  s.flush()
  const ack = await h
  assert.deepEqual([ack.key, ack.version, ack.value], [[room], versionText(0, 7), undefined])
})

test('C3: a room write carries no op, so a result on its answer is not its Ack\'s value', async () => {
  const s = new Script()
  const f = await opened(s)
  const room = keyIn(0)
  const data = f.data as Any
  s.auto.writes = false
  const h = data[room].set({ u1: 1 })
  await settle()
  // Its kind byte has bit 7 and a more-flags byte of bit 6, not bit 5: `carriesOp` reads the byte.
  assert.equal(lastWrite(s).write.room, true)
  s.reply(s.last(), { code: 0, version: { epoch: 0, seq: 4 }, result: { value: 9 } })
  s.flush()
  const ack = await h
  assert.deepEqual([ack.version, ack.value], [versionText(0, 4), undefined])
})

test('C3: room.remove() sends one ask, a room write that removes; room.set({}) and a null-prototype object go too', async () => {
  const s = new Script()
  const f = await opened(s)
  const room = keyIn(0)
  const data = f.data as Any
  s.auto.writes = false
  const h = data[room].remove()
  await settle()
  assert.deepEqual(lastWrite(s).write, { change: { type: 'remove', rows: [room], path: [], at: null, value: undefined }, guard: { kind: 'none' }, marked: false, room: true })
  s.reply(s.last(), { code: 0, version: { epoch: 0, seq: 3 } })
  s.flush()
  assert.deepEqual((await h).key, [room])
  data[room].set({})
  await settle()
  assert.deepEqual(lastWrite(s).write.change.value, {})
  data[room].set(Object.assign(Object.create(null) as object, { u1: 1 }))
  await settle()
  assert.deepEqual({ ...(lastWrite(s).write.change.value as object) }, { u1: 1 })
  // A number step is its text, as on any write (`write-surface.1`).
  data[5].set({ u1: 1 })
  await settle()
  assert.deepEqual(lastWrite(s).write.change.rows, ['5'])
})

test('C3: each refusal of room.set and room.remove at issue rejects with its code and sends nothing', async () => {
  const s = new Script()
  const f = await opened(s)
  const room = keyIn(0)
  const data = f.data as Any
  const n = s.kind('write').length
  const bad: [() => PromiseLike<unknown>, string, RegExp?][] = [
    [() => data[room].set([1, 2]), 'bad-arg', /one object of the rows/],
    [() => data[room].set(null), 'bad-arg', /one object of the rows/],
    [() => data[room].set(5), 'bad-arg', /one object of the rows/],
    [() => data[room].set(new Map()), 'bad-arg', /one object of the rows/],
    [() => data[room].set(data[room]), 'bad-arg', /one object of the rows/],
    [() => data[room].set(op.merge({ a: 1 })), 'bad-arg', /one object of the rows/],
    [() => data[room].set({ '': 1 }), 'invalid-key'],
    [() => data[room].set({ u1: 1, constructor: 2 }), 'invalid-key'],
    [() => data[room].set({ u1: 1, u2: undefined }), 'unencodable'],
    [() => data[room].set({ u1: 1n }), 'unencodable'],
    [() => data[room].set({ u1: new Date(0) }), 'unencodable'],
    [() => data[room].set({ u1: op.incr(1) }), 'bad-arg', /takes no op/],
    [() => data[room].set({ u1: { a: [op.max(1)] } }), 'bad-arg', /takes no op/],
    [() => data[room].set({ u1: data[room] }), 'unencodable'],
    [() => data[room].set({ u1: 1 }, { if: { absent: true } }), 'bad-arg', /takes none/],
    [() => data[room].set({ u1: 1 }, { ttl: 5 }), 'bad-arg', /takes none/],
    [() => data[room].remove({ while: 'session' }), 'bad-arg', /takes none/],
    [() => data[room].set({ u1: 1 }, { once: 'x' }), 'bad-arg', /not built yet/],
    [() => data[room].remove({ timeout: 5 }), 'bad-arg', /not built yet/],
    [() => data[room].set({ u1: 1 }, 5), 'bad-arg'],
    [() => data[room].set({ u1: 1 }, { from: {} }), 'bad-arg', /takes no mark/],
    [() => data[room].remove({ from: {} }), 'bad-arg', /takes no mark/],
    [() => data[''].remove(), 'invalid-key'],
    [() => data.hasOwnProperty.set({ u1: 1 }), 'invalid-key'],
    [() => data[room].set({ u1: 'x'.repeat(CAP) }), 'room-too-large', /a room write must fit one batch/],
  ]
  for (const [make, code, hint] of bad) {
    const e = await fails(make())
    assert.deepEqual([e.code, e.outcome], [code, 'refused'], `${code} ${String(hint)}`)
    if (hint !== undefined) assert.match(e.hint, hint)
  }
  await settle()
  assert.equal(s.kind('write').length, n, 'nothing sent')
})

test('C3: a room\'s row nests at most 59 deep, one less than the same row written alone', async () => {
  const s = new Script()
  const f = await opened(s)
  const room = keyIn(0)
  const data = f.data as Any
  const nested = (n: number): unknown => {
    let d: unknown = 1
    for (let i = 0; i < n; i++) d = [d]
    return d
  }
  const n = s.kind('write').length
  // The room's value is one value, the object of its rows, and that object counts one of the 60.
  const e = await fails(data[room].set({ u1: nested(60) }))
  assert.deepEqual([e.code, e.outcome], ['unencodable', 'refused'])
  await settle()
  assert.equal(s.kind('write').length, n, 'nothing sent')
  await data[room].set({ u1: nested(59) })
  assert.equal(s.kind('write').length, n + 1)
  assert.equal(lastWrite(s).write.room, true)
  await data[room].u1.set(nested(60))
  assert.equal(s.kind('write').length, n + 2, 'the same row alone nests 60')
  assert.deepEqual(lastWrite(s).write.change.rows, [room, 'u1'])
})

test('R5: every other way to write a whole room is bad-path at issue, its hint naming the way; nothing is sent', async () => {
  const s = new Script()
  const f = await opened(s)
  const room = keyIn(0)
  const data = f.data as Any
  const n = s.kind('write').length
  throwsCode(() => { data[room] = { u1: 1 } }, 'bad-path', WAY)
  throwsCode(() => { delete data[room] }, 'bad-path', WAY)
  for (const h of [f.set([room], { u1: 1 }), f.remove([room]), f.set([room], op.incr(1))]) {
    const e = await fails(h)
    assert.equal(e.code, 'bad-path')
    assert.match(e.hint, WAY)
  }
  const b = await fails(f.batch([{ key: [room], value: { u1: 1 } }, { key: [room, 'u1'], value: 2 }]))
  assert.equal(b.code, 'bad-path')
  assert.match(b.hint, WAY)
  const one = await fails(f.batch([{ key: [room], remove: true }]))
  assert.equal(one.code, 'bad-path')
  await settle()
  assert.equal(s.kind('write').length, n, 'nothing sent')
})

test('R5: a row\'s write in the room, and a field\'s, go as before', async () => {
  const s = new Script()
  const f = await opened(s)
  const room = keyIn(0)
  const data = f.data as Any
  await data[room].u1.set({ a: 1 })
  let w = lastWrite(s).write
  assert.deepEqual([w.change.rows, w.change.path, w.room], [[room, 'u1'], [], undefined])
  await f.set([room, 'u1', 'a'], 2)
  w = lastWrite(s).write
  assert.deepEqual([w.change.rows, w.change.path], [[room, 'u1'], ['a']])
  data[room].u2 = 3
  await settle()
  assert.deepEqual(lastWrite(s).write.change.rows, [room, 'u2'])
  await f.batch([{ key: [room, 'u1'], value: 1 }, { key: [room, 'u2'], remove: true }])
  assert.equal(s.last().ask.more?.length, 1)
})

test('R5: on a resource held at depth 1, a lens of one step is a row, and its set is a plain write', async () => {
  const s = new Script()
  const f = await opened(s, 'plain')
  const k = keyIn(0)
  await (f.data as Any)[k].set({ u1: 1 })
  const w = lastWrite(s).write
  assert.deepEqual([w.change.rows, w.room], [[k], undefined])
})

test('C3: a room write waits in the queue as any app write does: with 512 unanswered it is backpressure, and it takes the last place (write-surface.12)', async () => {
  const s = new Script()
  const f = await opened(s)
  const room = keyIn(0)
  const data = f.data as Any
  s.auto.writes = false
  for (let i = 0; i < QUEUE_MOST - 1; i++) void f.set([room, 'u'], i)
  void data[room].set({ u: 1 })
  const n = s.kind('write').length
  assert.equal((await fails(f.set([room, 'u'], 0))).code, 'backpressure', 'the room write is the 512th')
  const e = await fails(data[room].remove())
  assert.deepEqual([e.code, e.outcome, e.retryAfter, e.key], ['backpressure', 'refused', NOT_NOW_MS, [room]])
  assert.equal(s.kind('write').length - n, QUEUE_MOST, 'each of the 512 went, and no other')
})

test('M1: with a method table known, a room write is methods-only, before any other check, and no frame is sent (write-surface.14)', async () => {
  const s = new Script()
  const f = await opened(s)
  const data = f.data as Any
  s.client.resource('orders', []).methods = ['add']
  const frames = s.frames.length
  for (const h of [data[keyIn(0)].set({ u: 1 }), data[keyIn(0)].remove(), data[keyIn(0)].set(1)]) {
    const e = await fails(h)
    assert.deepEqual([e.code, e.hint], ['methods-only', 'Call one of its methods: add.'])
  }
  await settle()
  assert.equal(s.frames.length, frames)
})

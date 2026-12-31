// Ops at issue (spec/SURFACE.md 5.6, 5.9): each kind and its bounds on the wire, what its ack
// brings, and what is refused.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { FeroError } from '../src/error.ts'
import { op } from '../src/index.ts'
import { versionText } from '../src/codec/version.ts'
import { fails, keyIn, lastWrite, opened, Script, settle, type Any } from './script.ts'

// ---- incr, max, min ----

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
  // A repeat's answer, once the log no longer holds the write, has the version and no result: no value.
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

test('an op\'s ack.value is its answer\'s result with a ttl or a tie on the write too (spec/SURFACE.md 5.6 pick 8, 5.13 pick 6; SHAPES 7.5 field 14)', async () => {
  // A client that holds its lease, so a write may tie its row.
  const s = new Script({ lease: true, sessionMs: 3_000 })
  const f = await opened(s)
  s.pump()
  s.auto.writes = false
  const k = keyIn(1)
  // The more-flags bytes 0x20, 0x21, 0x22 and 0x23: each has bit 5, the op's.
  for (const [i, opts] of [{}, { ttl: '30s' }, { while: 'session' }, { ttl: '30s', while: 'session' }].entries()) {
    const h = f.set([k], op.incr(1), opts)
    await settle()
    assert.deepEqual(lastWrite(s).write.op, { kind: 'add' })
    s.reply(s.last(), { code: 0, version: { epoch: 0, seq: 4 + i }, result: { value: 6 + i } })
    s.flush()
    assert.equal((await h).value, 6 + i, JSON.stringify(opts))
  }
  // A set with a ttl has no op, so its ack has no value.
  const p = f.set([k], 3, { ttl: '30s' })
  await settle()
  s.reply(s.last(), { code: 0, version: { epoch: 0, seq: 9 }, result: { value: 9 } })
  s.flush()
  assert.equal((await p).value, undefined, 'value is an op\'s alone')
})

test('A2\'s C1: an op given what it does not take, and max or min of a text, is bad-arg at issue and nothing goes (spec/SURFACE.md 5.6 picks 12, 14 and 15, held back 6)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  const n = s.kind('write').length
  const encodes = s.client.tally.encodes
  const bad: [unknown, RegExp][] = [
    [op.push(), /the items to put/],
    [op.push('a', undefined), /null, where there is none/],
    [op.now(-1), /time for op.now as milliseconds, or as text such as '30s'/],
    [op.now(NaN), /time for op.now/],
    [op.now('soon'), /time for op.now/],
    [op.now(2 ** 53), /time for op.now/],
    [(op.now as Any)(null), /time for op.now/],
    [(op.now as Any)(1, 2), /how much later/],
    [(op.max as Any)('a'), /on a text it is not built yet/],
    [(op.min as Any)('a'), /on a text it is not built yet/],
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
    [op.push(1, op.now()), /whole value/],
  ]
  for (const [v, hint] of bad) {
    const e = await fails((f.data as Any)[k].n.set(v))
    assert.deepEqual([e.code, e.outcome], ['bad-arg', 'refused'], String(hint))
    assert.match(e.hint, hint)
    const a = await fails(f.set([k], v))
    assert.equal(a.code, 'bad-arg', `the array form, ${String(hint)}`)
  }
  assert.throws(() => { (f.data as Any)[k].n = op.push() }, (e: unknown) => e instanceof FeroError && e.code === 'bad-arg', 'an assignment throws')
  assert.equal(s.kind('write').length, n, 'nothing sent')
  // An op inside a value reaches the codec, which refuses it; nothing else is encoded.
  assert.ok(s.client.tally.encodes - encodes <= 8, 'only the values an op sits inside are encoded')
})

test('A2\'s C2: op.now and op.push put their kind on the wire, how much later and the items as the change\'s value, on a row\'s lens and a field\'s; the ack\'s value is the time, or the new length (spec/SURFACE.md 5.6 picks 14 and 15)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  const data = f.data as Any
  const sent = (): unknown => {
    const w = lastWrite(s).write
    return [w.change.path, w.change.value, w.op]
  }
  for (const [o, plus] of [[op.now(), 0], [op.now(0), 0], [op.now('30s'), 30_000], [op.now(1.5), 2], [op.now(2 ** 53 - 1), 2 ** 53 - 1]] as const) {
    await data[k].at.set(o)
    assert.deepEqual(sent(), [['at'], plus, { kind: 'now' }])
  }
  await data[k].set(op.now(), { ttl: '1h' })
  assert.deepEqual([sent(), lastWrite(s).write.ttl], [[[], 0, { kind: 'now' }], 3_600_000], 'a row of its own may have a ttl')
  await f.set([k, 'tags'], op.push('a'), { if: { present: true } })
  assert.deepEqual([sent(), lastWrite(s).write.guard], [[['tags'], ['a'], { kind: 'push' }], { kind: 'present' }])
  data[k] = op.push({ a: [1, undefined] }, null)
  await settle()
  assert.deepEqual(sent(), [[], [{ a: [1, undefined] }, null], { kind: 'push' }])
  s.auto.writes = false
  const h = f.set([k, 'tags'], op.push(1, 2))
  await settle()
  s.reply(s.last(), { code: 0, version: { epoch: 0, seq: 9 }, result: { value: 5 } })
  s.flush()
  const ack = await h
  assert.deepEqual([ack.version, ack.value], [versionText(0, 9), 5])
  // A push makes fields' records, as a merge does: no row's ttl or while.
  const n = s.kind('write').length
  const ttl = await fails(f.set([k], op.push(1), { ttl: '1h' }))
  assert.deepEqual([ttl.code, ttl.outcome], ['field-ttl', 'refused'])
  assert.match(ttl.hint, /op.push writes fields/)
  const tie = await fails(f.set([k], op.push(1), { while: 'session' }))
  assert.equal(tie.code, 'bad-arg')
  assert.match(tie.hint, /out of op.push/)
  assert.equal(s.kind('write').length, n, 'nothing sent')
})

test('A2\'s C1: an op is frozen and does nothing until a write takes it', () => {
  const o = op.incr(1, { min: 0 })
  assert.ok(Object.isFrozen(o))
  assert.equal(o.__op, 'incr')
  assert.equal(Object.prototype.toString.call(o), '[object fero.op]')
  assert.equal(Object.keys(o).join(), '__op')
})

// ---- merge ----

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

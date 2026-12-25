// A row's ttl and a touch at issue (spec/SURFACE.md 5.13). Planted: the ttl dropped where it is
// encoded turns C1 and C2 red; a touch with no ttl refused at issue or sent with one, a touch sent
// on a field, and the leader's `bad-arg` shown with nothing it names, C2.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { op } from '../src/index.ts'
import { codeNumber } from '../src/codec/code.ts'
import { readVersionText } from '../src/codec/version.ts'
import { answer, fails, keyIn, lastWrite, manual, opened, Script, settle, type Any } from './script.ts'

test('C1: a set\'s ttl, a number of ms or a Duration\'s text, goes as field 20 in whole ms, rounded up, on every form (spec/SURFACE.md 5.13 picks 8 and 12)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  const data = f.data as Any
  for (const [given, ms] of [[5, 5], [1.2, 2], [0.001, 1], [2 ** 53 - 1, 2 ** 53 - 1], ['250ms', 250], ['30s', 30_000], ['10m', 600_000],
    ['2h', 7_200_000], ['7d', 604_800_000], ['1.1s', 1100], ['2.007s', 2007], ['0.27m', 16_200], ['1.5ms', 2], ['0.0001s', 1], ['007s', 7000],
    // Any number the type `${number}` takes, read as Number() reads it (spec/SURFACE.md 5.13 pick
    // 12): exactly for a decimal, an exponent's among them, and rounded up.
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

test('C2: touch() with no ttl sends a touch with none, op kind 6 and no field 20, on every form; the leader\'s bad-arg, on a row with no end, reaches the app as bad-arg with what it names (spec/SURFACE.md 5.13 pick 7)', async () => {
  const { s, f } = await manual()
  const k = keyIn(0)
  const data = f.data as Any
  for (const touch of [() => data[k].touch(), () => f.touch([k]), () => f.touch([k], {}), () => data[k].touch({ if: { present: true } })]) {
    const h = touch()
    await settle()
    const g = s.last()
    const w = lastWrite(s).write
    assert.deepEqual([w.change.type, w.change.path, w.change.value, w.op, w.ttl], ['update', [], undefined, { kind: 'touch' }, undefined])
    assert.equal(Object.hasOwn(w, 'ttl'), false, 'no ttl read: no field 20')
    await answer(s, g, { code: codeNumber('bad-arg') })
    const e = await fails(h)
    assert.deepEqual([e.code, e.outcome, e.key], ['bad-arg', 'refused', [k]])
    assert.match(e.message, /: touch\(\) with no ttl on a row with no end$/)
    assert.match(e.hint, /Give the ttl/)
  }
  // Another write's bad-arg names nothing the wire carries.
  for (const write of [() => data[k].set(1), () => data[k].touch({ ttl: 5 })]) {
    const h = write()
    await settle()
    await answer(s, s.last(), { code: codeNumber('bad-arg') })
    const e = await fails(h)
    assert.equal(e.code, 'bad-arg')
    assert.doesNotMatch(e.message, /touch\(\) with no ttl/)
  }
  // Taken, it is answered as a touch with a ttl is.
  const h = data[k].touch()
  await settle()
  await answer(s, s.last(), { code: 0, version: { epoch: 0, seq: 3 } })
  assert.equal(typeof (await h).version, 'string')
})

test('C2: touch() with a lease, on a field, at the root, or with an option it does not take is refused at issue and nothing is sent (spec/SURFACE.md 5.13 pick 7)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  const data = f.data as Any
  const n = s.kind('write').length
  const cases: [PromiseLike<unknown>, string, RegExp][] = [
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

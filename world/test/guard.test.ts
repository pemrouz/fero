// The codec guard's compare (world/guard.ts; spec/SHELL.md 5.6, check 4): each difference the
// frame names is found, where JSON would hide it, and a split's class comes from its records.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { classOf, differ, show } from '../guard.ts'

test('the same value is the same, NaN among them', () => {
  assert.equal(differ({ a: 1, b: [1, 'x', null], c: new Uint8Array([1, 2]) }, { a: 1, b: [1, 'x', null], c: new Uint8Array([1, 2]) }), null)
  assert.equal(differ(NaN, NaN), null)
  assert.equal(differ({ a: undefined }, { a: undefined }), null)
})

test('each difference check 4 names is found', () => {
  const cases: [unknown, unknown, string][] = [
    [0, -0, 'row: 0 and -0'],
    [{ a: 1, b: 2 }, { b: 2, a: 1 }, 'row: keys ["a","b"] and ["b","a"]'],
    [{ a: undefined }, {}, 'row: keys ["a"] and []'],
    [{ a: {} }, { a: [] }, 'row.a: an object and an array'],
    [[1], { 0: 1 }, 'row: an array and an object'],
    [[1, 2], [1], 'row: arrays of length 2 and 1'],
    [[undefined], new Array(1), 'row: keys ["0"] and []'],
    [new Uint8Array([1, 2]), new Uint8Array([1, 3]), 'row[1]: 2 and 3'],
    [new Uint8Array([1]), [1], 'row: bytes on one side only'],
    [{ a: '\ufffd' }, { a: '\ud83d' }, 'row.a: "\ufffd" and "\\ud83d"'],
    [1, '1', 'row: 1 and "1"'],
  ]
  for (const [a, b, why] of cases) assert.equal(differ(a, b), why)
})

test('an array named fields, holes and a long length show', () => {
  const a: unknown[] & { c?: number } = [1, , 3] // eslint-disable-line no-sparse-arrays
  a.c = 7
  assert.equal(show(a), '[1, <hole>, 3 | "c": 7]')
  const long: unknown[] = []
  long.length = 2 ** 31
  long[5] = 'x'
  assert.equal(show(long), '[5: "x", length 2147483648]')
  assert.equal(show({ a: undefined, b: -0, c: new Uint8Array([9]) }), '{"a": undefined, "b": -0, "c": bytes[9]}')
})

test('a split is classed by its records: a write below an array first, then a prototype name', () => {
  assert.equal(classOf([{ kind: 'write', tags: ['array', 'proto'] }]), 'array')
  assert.equal(classOf([{ kind: 'set', tags: ['array'] }]), 'other')
  assert.equal(classOf([{ kind: 'write', tags: ['proto'] }, { kind: 'set', tags: [] }]), 'proto')
  assert.equal(classOf([{ kind: 'write', tags: ['text-root'] }]), 'other')
})

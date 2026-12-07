// The codec's values (SHAPES 4), beyond the golden files: what has no form, the checks whose
// order the files do not show, and what a read gives back.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { Reader, Writer, type Why } from '../src/codec/num.ts'
import { putValue, readValue, DEPTH_MAX } from '../src/codec/value.ts'
import { hex, bytes, refuses, readRefuses, write } from './bytes.ts'

test('values: what has no form is refused by name, and the writer is left as it was', () => {
  class Point { x = 1 }
  const deep = (n: number, inner: unknown, wrap: (v: unknown) => unknown): unknown => {
    let v = inner
    for (let i = 0; i < n; i++) v = wrap(v)
    return v
  }
  const cases: [unknown, Why][] = [
    [1.5, 'FloatNotYet'], [-0, 'FloatNotYet'], [NaN, 'FloatNotYet'], [Infinity, 'FloatNotYet'], [2 ** 31, 'FloatNotYet'], [-(2 ** 31) - 1, 'FloatNotYet'],
    [1n, 'Unencodable'], [Symbol('s'), 'Unencodable'], [() => 1, 'Unencodable'],
    [new Map(), 'Unencodable'], [new Set(), 'Unencodable'], [new Point(), 'Unencodable'], [new Uint16Array(2), 'Unencodable'], [Buffer.from([1]), 'Unencodable'],
    [Object.create({ a: 1 }), 'Unencodable'], [[1, , 3], 'Unencodable'], [new ArrayBuffer(2), 'Unencodable'],
    ['a' + String.fromCharCode(0xd800), 'NotUtf8'], [{ [String.fromCharCode(0xdfff)]: 1 }, 'NotUtf8'],
    [deep(DEPTH_MAX + 1, null, (v) => [v]), 'TooDeep'], [deep(DEPTH_MAX + 1, null, (v) => ({ a: v })), 'TooDeep'],
    [{ a: [1, { b: 2.5 }] }, 'FloatNotYet'],
  ]
  for (const [v, why] of cases) {
    const w = new Writer()
    w.u8(9)
    refuses(() => putValue(w, v), why, String(typeof v))
    assert.equal(w.n, 1, 'a refusal left bytes written')
  }
  for (const v of [deep(DEPTH_MAX, null, (x) => [x]), deep(DEPTH_MAX, 1, (x) => ({ k: x })), { a: undefined }, [undefined], 2 ** 31 - 1, -(2 ** 31), new Uint8Array([1, 2])]) {
    const back = readValue(new Reader(write((w) => putValue(w, v))))
    assert.deepEqual(back, v)
  }
  // An object with no prototype is a plain object's fields, and comes back as a plain object.
  const bare = Object.assign(Object.create(null), { a: 1 })
  assert.equal(hex(write((w) => putValue(w, bare))), hex(write((w) => putValue(w, { a: 1 }))))
})

test('values: a key named __proto__ comes back as an own field, and bytes as a copy', () => {
  const src = JSON.parse('{"__proto__": {"x": 1}, "a": 2}')
  const back = readValue(new Reader(write((w) => putValue(w, src)))) as Record<string, unknown>
  assert.deepEqual(Object.keys(back), ['__proto__', 'a'])
  assert.equal(Object.getPrototypeOf(back), Object.prototype)
  assert.deepEqual(Object.getOwnPropertyDescriptor(back, '__proto__')?.value, { x: 1 })
  const frame = write((w) => putValue(w, new Uint8Array([7, 8])))
  const got = readValue(new Reader(frame)) as Uint8Array
  frame[2] = 99
  assert.deepEqual(Array.from(got), [7, 8])
})

test('values: a key named twice is found where wire finds it', () => {
  // An object of up to 16 keys: at the repeat, before a bad value later in it.
  readRefuses(bytes('08' + '03' + '0161' + '01' + '0162' + '01' + '0161' + '00'), readValue, 'DuplicateKey')
  // Past 16 keys: at the object's end, so a bad value after the repeat is found first.
  const keys = (n: number): string => Array.from({ length: n }, (_, i) => '02' + hex(new TextEncoder().encode(String.fromCharCode(97 + (i % 26)) + String.fromCharCode(97 + Math.floor(i / 26)))) + '01').join('')
  const twice = '0261' + '61' + '01' // "aa" again
  readRefuses(bytes('08' + '13' + keys(17) + twice + '0162' + '0c'), readValue, 'BadTag')
  readRefuses(bytes('08' + '12' + keys(17) + twice), readValue, 'DuplicateKey')
  assert.equal(Object.keys(readValue(new Reader(bytes('08' + '11' + keys(17)))) as object).length, 17)
})

test('values: the read refuses float, a wide int, a bad tag and depth past 60', () => {
  readRefuses(bytes('06' + '0000000000000000'), readValue, 'FloatNotYet')
  readRefuses(write((w) => { w.u8(5); w.varint(2 ** 32) }), readValue, 'IntTooBig')
  readRefuses(write((w) => { w.u8(5); w.varintBig(2n ** 64n - 1n) }), readValue, 'IntTooBig')
  readRefuses(bytes('00'), readValue, 'BadTag')
  readRefuses(bytes('0b'), readValue, 'BadTag')
  readRefuses(bytes('0902' + '01'), readValue, 'PastEnd')
  readRefuses(bytes('0901'.repeat(DEPTH_MAX + 1) + '01'), readValue, 'TooDeep')
  assert.equal(readValue(new Reader(bytes('0901'.repeat(DEPTH_MAX) + '01'))) !== undefined, true)
})

test('values: objects 61 deep are refused as arrays are, both ways', () => {
  readRefuses(bytes('08010161'.repeat(DEPTH_MAX + 1) + '01'), readValue, 'TooDeep')
  assert.ok(readValue(new Reader(bytes('08010161'.repeat(DEPTH_MAX) + '01'))) !== undefined)
})

test('values: a repeat in the 16th key of an object of 16 is refused at once', () => {
  const keys = Array.from({ length: 15 }, (_, i) => '01' + hex(Uint8Array.of(97 + i)) + '01').join('')
  readRefuses(bytes('08' + '10' + keys + '0161' + '01'), readValue, 'DuplicateKey')
  readRefuses(bytes('08' + '11' + keys + '0161' + '01' + '0162' + '0c'), readValue, 'DuplicateKey')
})

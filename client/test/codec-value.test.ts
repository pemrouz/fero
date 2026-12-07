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
    [1n, 'Unencodable'], [Symbol('s'), 'Unencodable'], [() => 1, 'Unencodable'],
    [new Map(), 'Unencodable'], [new Set(), 'Unencodable'], [new Point(), 'Unencodable'], [new Uint16Array(2), 'Unencodable'], [Buffer.from([1]), 'Unencodable'],
    [Object.create({ a: 1 }), 'Unencodable'], [[1, , 3], 'Unencodable'], [new ArrayBuffer(2), 'Unencodable'],
    ['a' + String.fromCharCode(0xd800), 'NotUtf8'], [{ [String.fromCharCode(0xdfff)]: 1 }, 'NotUtf8'],
    [deep(DEPTH_MAX + 1, null, (v) => [v]), 'TooDeep'], [deep(DEPTH_MAX + 1, null, (v) => ({ a: v })), 'TooDeep'],
    [{ a: [1, { b: 'a' + String.fromCharCode(0xd800) }] }, 'NotUtf8'],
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
  readRefuses(bytes('08' + '13' + keys(17) + twice + '0162' + '00'), readValue, 'BadTag')
  readRefuses(bytes('08' + '13' + keys(17) + twice + '0162' + '0b00'), readValue, 'MustUnderstand')
  readRefuses(bytes('08' + '12' + keys(17) + twice), readValue, 'DuplicateKey')
  assert.equal(Object.keys(readValue(new Reader(bytes('08' + '11' + keys(17)))) as object).length, 17)
})

/** A float's 8 bytes, least significant first, from its bits as 16 hex digits. */
const le = (bits: string): string => bits.match(/../g)!.reverse().join('')

test('values: a float is tag 6 in its one form, and a NaN in its one form whatever bits it came in', () => {
  const cases: [number, string][] = [
    [1.5, '3ff8000000000000'], [-0, '8000000000000000'], [NaN, '7ff8000000000000'],
    [Infinity, '7ff0000000000000'], [-Infinity, 'fff0000000000000'],
    [2 ** 31, '41e0000000000000'], [-(2 ** 31) - 1, 'c1e0000000200000'],
    [Number.MAX_VALUE, '7fefffffffffffff'], [Number.MIN_VALUE, '0000000000000001'], [-0.5, 'bfe0000000000000'],
  ]
  for (const [n, bits] of cases) {
    const b = write((w) => putValue(w, n))
    assert.equal(hex(b), '06' + le(bits), String(n))
    assert.ok(Object.is(readValue(new Reader(b)), n), String(n))
  }
  // A whole number of i32 is tag 5's, 0 among them; -0 is a float.
  assert.equal(hex(write((w) => putValue(w, 2 ** 31 - 1)))[1], '5')
  assert.equal(hex(write((w) => putValue(w, 0))), '0500')
  // A NaN whose engine bits carry a payload or a sign still goes out in its one form.
  const v = new DataView(new ArrayBuffer(8))
  for (const bits of [0x7ff8000000000001n, 0xfff8000000000000n, 0x7ff4000000000000n]) {
    v.setBigUint64(0, bits)
    const nan = v.getFloat64(0)
    assert.ok(Number.isNaN(nan))
    assert.equal(hex(write((w) => putValue(w, nan))), '06' + le('7ff8000000000000'))
  }
})

test('values: the read refuses a float not in its one form, a wide int, a bad tag and depth past 60', () => {
  // A NaN in any other bits: a payload, the sign, a signalling NaN.
  for (const bits of ['7ff8000000000001', 'fff8000000000000', '7ff4000000000000', '7fffffffffffffff', 'fff0000000000001']) {
    readRefuses(bytes('06' + le(bits)), readValue, 'OtherNan')
  }
  // A whole number of i32 other than -0: 0, 1, -1, the ends of i32, and one inside an array.
  for (const bits of ['0000000000000000', '3ff0000000000000', 'bff0000000000000', '41dfffffffc00000', 'c1e0000000000000']) {
    readRefuses(bytes('06' + le(bits)), readValue, 'IntAsFloat')
  }
  readRefuses(bytes('0901' + '06' + le('4000000000000000')), readValue, 'IntAsFloat')
  readRefuses(bytes('06' + '00000000000000'), readValue, 'PastEnd')
  // Legal as they stand: -0, the infinities, a subnormal, and a whole number just past i32.
  for (const bits of ['8000000000000000', '7ff0000000000000', 'fff0000000000000', '0000000000000001', '41e0000000000000']) {
    assert.equal(typeof readValue(new Reader(bytes('06' + le(bits)))), 'number', bits)
  }
  readRefuses(write((w) => { w.u8(5); w.varint(2 ** 32) }), readValue, 'IntTooBig')
  readRefuses(write((w) => { w.u8(5); w.varintBig(2n ** 64n - 1n) }), readValue, 'IntTooBig')
  readRefuses(bytes('00'), readValue, 'BadTag')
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
  readRefuses(bytes('08' + '11' + keys + '0161' + '01' + '0162' + '00'), readValue, 'DuplicateKey')
  readRefuses(bytes('08' + '11' + keys + '0161' + '01' + '0162' + '0b00'), readValue, 'DuplicateKey')
})

test('values: a tag past the base set must be understood, once its body reads as bytes do', () => {
  // Tag 0 is never a value; 11 to 255 are followed by a length and a body, each refused MustUnderstand.
  readRefuses(bytes('00'), readValue, 'BadTag')
  for (const tag of ['0b', '0c', '0d', '7f', '80', 'ff']) {
    readRefuses(bytes(tag + '00'), readValue, 'MustUnderstand')
    readRefuses(bytes(tag + '03' + 'aabbcc'), readValue, 'MustUnderstand')
    // A body that does not fit, or a length not in its shortest form, as a bytes read names it.
    readRefuses(bytes(tag), readValue, 'PastEnd')
    readRefuses(bytes(tag + '03' + 'aabb'), readValue, 'PastEnd')
    readRefuses(bytes(tag + '8000'), readValue, 'LongVarint')
  }
  // Inside an array or an object, at any depth, and before a fault later in the walk.
  readRefuses(bytes('0902' + '01' + '0b00'), readValue, 'MustUnderstand')
  readRefuses(bytes('0802' + '0161' + '0d01ff' + '0161' + '01'), readValue, 'MustUnderstand')
  readRefuses(bytes('0901'.repeat(DEPTH_MAX) + '0b00'), readValue, 'MustUnderstand')
  readRefuses(bytes('0902' + '0b00' + '00'), readValue, 'MustUnderstand')
  readRefuses(bytes('0902' + '00' + '0b00'), readValue, 'BadTag')
  // The reader is left where it was.
  const r = new Reader(bytes('0b0100'))
  assert.throws(() => readValue(r))
  assert.equal(r.at, 0)
})

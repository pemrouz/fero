// world/bytes.ts reads as wire reads: every golden file of a value, a text or a varint, and
// every tape event of a line call's kind, good or bad, made by hand in crates/wire/golden/
// and read by wire's own tests, gets the same answer here, and a refusal the same name.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import { Reader, Refused, readCall, whole } from '../bytes.ts'

const golden = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../../crates/wire/golden')

/** Each golden file: its name, what its first line says, and its bytes. */
const files = fs.readdirSync(golden).filter(f => f.endsWith('.txt')).sort().map(f => {
  const [head = '', ...lines] = fs.readFileSync(path.join(golden, f), 'utf8').split('\n')
  const hex = lines.map(l => l.split('#')[0] ?? '').join(' ').trim().split(/\s+/).filter(Boolean)
  return { name: f, says: JSON.parse(head.replace(/^= /, '')) as Record<string, unknown>, bytes: Uint8Array.from(hex.map(h => parseInt(h, 16))) }
})

const CALLS = new Set([8, 11, 12, 13, 14, 15, 16, 19, 22, 28])
const bytes = (...b: number[]): Uint8Array => Uint8Array.from(b)

test('a value, a text and a varint read as wire reads them, on every golden file of each', () => {
  const reads: Record<string, (r: Reader) => unknown> = { value: r => r.value(), text: r => r.text(), varint: r => r.varint() }
  const counts: Record<string, number> = {}
  for (const f of files) {
    const read = reads[String(f.says.form)]
    if (!read) continue
    counts[String(f.says.form)] = (counts[String(f.says.form)] ?? 0) + 1
    assert.equal(whole(f.bytes, read), (f.says.refused as string | undefined) ?? null, f.name)
    if (f.says.form === 'value' && f.bytes[0] === 6) counts.float = (counts.float ?? 0) + 1
    if (f.says.form === 'value' && (f.bytes[0] ?? 0) >= 11) counts.past = (counts.past ?? 0) + 1
  }
  // So the test cannot pass on no file: 17 of the values are a float (tag 6) at their head,
  // and 4 a tag past the base set (11 and up).
  assert.deepEqual(counts, { value: 48, float: 17, past: 4, text: 5, varint: 8 })
})

test('each line call\'s tape event reads as wire reads it, on every golden file of its kind', () => {
  let good = 0, refused = 0
  for (const f of files) {
    if (f.says.form !== 'tape-event' || !CALLS.has(f.bytes[0] ?? 0)) continue
    const r = new Reader(f.bytes)
    const kind = r.u8()
    const body = r.take(r.varint())
    assert.ok(r.done(), `${f.name}: one event`)
    if (f.says.refused === undefined) {
      assert.deepEqual(readCall(kind, body), f.says.event, f.name)
      good++
    } else {
      assert.throws(() => readCall(kind, body), (e: unknown) => e instanceof Refused && e.why === f.says.refused, f.name)
      refused++
    }
  }
  assert.deepEqual([good, refused], [18, 16])
})

test('a key list reads as wire reads one: a count, then each step, refused by name', () => {
  const list = (b: Uint8Array): string | null => whole(b, r => r.rowKey())
  assert.equal(list(bytes(1, 1, 2, 0x75, 0x31)), null)
  assert.equal(list(bytes(2, 2, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0f, 1, 0)), null)
  assert.equal(list(bytes(1, 1, 3, 0xef, 0xbb, 0xbf)), null)
  assert.equal(list(bytes(0)), 'EmptyKey')
  assert.equal(list(bytes()), 'PastEnd')
  assert.equal(list(bytes(0x81, 0)), 'LongVarint')
  assert.equal(list(bytes(1, 0)), 'BadStep')
  assert.equal(list(bytes(1, 3, 0)), 'BadStep')
  assert.equal(list(bytes(1, 2, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x10)), 'StepTooBig')
  assert.equal(list(bytes(1, 2, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x02)), 'BigVarint')
  assert.equal(list(bytes(1, 1, 1, 0xff)), 'NotUtf8')
  assert.equal(list(bytes(1, 1, 3, 0x61)), 'PastEnd')
  assert.equal(list(bytes(1, 2, 7, 0)), 'Trailing')
  // A path may hold no step where wire's `steps` reads it, as a listen's count of 0 does.
  assert.equal(whole(bytes(0), r => r.steps()), null)
})

test('a part of a call that does not read is refused as wire names it in an event', () => {
  const why = (kind: number, body: Uint8Array): string => {
    try { readCall(kind, body); return 'read' } catch (e) { return e instanceof Refused ? e.why : 'thrown' }
  }
  assert.equal(why(13, bytes(1, 1, 1, 1, 1, 2, 7, 9)), 'Trailing')
  assert.equal(why(13, bytes(1, 1, 1, 1, 1, 3, 7)), 'Field(BadStep)')
  assert.equal(why(13, bytes(1, 1, 1, 2, 1, 2, 7)), 'Field(PastEnd)')
  assert.equal(why(13, bytes(1, 1, 0)), 'Form')
  assert.equal(why(13, bytes(1, 1, 3, 0, 2)), 'Flag')
  assert.equal(why(12, bytes(1, 0, 1, 1, 1, 1, 0x61)), 'Fields')
  assert.equal(why(12, bytes(1, 1, 1, 0)), 'Fields')
  // An open's options: a float in its one form reads; in another, refused by wire's names.
  assert.equal(why(14, bytes(1, 1, 0x6f, 6, 0, 0, 0, 0, 0, 0, 0xf8, 0x3f)), 'read')
  assert.equal(why(14, bytes(1, 1, 0x6f, 6, 0, 0, 0, 0, 0, 0, 0xf0, 0x3f)), 'Field(IntAsFloat)')
  assert.equal(why(14, bytes(1, 1, 0x6f, 6, 0, 0, 0, 0, 0, 0, 0xf8, 0xff)), 'Field(OtherNan)')
  assert.equal(why(14, bytes(1, 1, 0x6f, 6, 0, 0, 0, 0, 0, 0, 0xf8)), 'Field(PastEnd)')
  assert.equal(why(14, bytes(1, 1, 0x6f, 1, 1)), 'Trailing')
  assert.equal(why(14, bytes(3)), 'OpenCode')
  assert.equal(why(19, bytes(0, 0, 0, 0, 0x30, 0, 0, 0, 0)), 'NotOneMessage')
  assert.equal(why(19, bytes(0, 0, 0)), 'Field(PastEnd)')
  assert.equal(why(11, bytes(0x80)), 'Field(PastEnd)')
  assert.equal(why(11, bytes(1, 1)), 'Trailing')
  assert.equal(why(9, bytes()), 'Kind')
})

test('a value\'s edges read as wire reads them', () => {
  const value = (b: Uint8Array): string | null => whole(b, r => r.value())
  const text = (s: string): number[] => { const b = new TextEncoder().encode(s); return [b.length, ...b] }
  const object = (keys: string[], last: number[] = [1]): Uint8Array =>
    Uint8Array.from([8, keys.length, ...keys.flatMap((k, i) => [...text(k), ...(i === keys.length - 1 ? last : [1])])])
  // An int's zigzag form up to 2^32 - 1 is an i32 (its least, -2^31).
  assert.equal(value(bytes(5, 0xff, 0xff, 0xff, 0xff, 0x0f)), null)
  // Keys are their bytes: a leading U+FEFF, another normal form and `__proto__` are keys of their own.
  assert.equal(value(object(['﻿a', 'a'])), null)
  assert.equal(value(object(['é', 'é', '__proto__'])), null)
  // Among the first 16 keys a key named twice is refused at once; past them, when the object
  // ends, so an error in a later value is the one named.
  const keys = Array.from({ length: 16 }, (_, k) => `k${k}`)
  assert.equal(value(object(['a', 'a', 'b'], [0])), 'DuplicateKey')
  assert.equal(value(object([...keys, 'k0'])), 'DuplicateKey')
  assert.equal(value(object([...keys, 'k0', 'z'], [0])), 'BadTag')
  assert.equal(value(object([...keys, 'k0', 'z'], [7, 2, 0x61])), 'PastEnd')
  assert.equal(value(object([...keys, 'k16', 'z'])), null)
  // A float, by its bits (least significant byte first): legal as it stands unless a whole
  // number of i32 other than -0, or a NaN in other bits than 0x7ff8000000000000.
  const f64 = (bits: bigint): Uint8Array => {
    const b = new Uint8Array(9); b[0] = 6
    new DataView(b.buffer).setBigUint64(1, bits, true)
    return b
  }
  const floats: [bigint, string | null][] = [
    [0x0000000000000001n, null], // the least subnormal
    [0x8000000000000001n, null], // its negative
    [0x3fe0000000000000n, null], // 0.5
    [0xbff0000000000000n, 'IntAsFloat'], // -1
    [0x41dfffffffc00000n, 'IntAsFloat'], // 2^31 - 1
    [0x41dfffffffe00000n, null], // 2^31 - 0.5
    [0xc1e0000000000000n, 'IntAsFloat'], // -2^31
    [0xc1e0000000200000n, null], // -2^31 - 1
    [0x433fffffffffffffn, null], // 2^53 - 1, whole but past i32
    [0x7ff8000000000001n, 'OtherNan'], // a quiet NaN with a payload
    [0x7ff4000000000000n, 'OtherNan'], // a signalling NaN
    [0xfff0000000000000n, null], // -Infinity
    [0x7fefffffffffffffn, null], // the largest float
  ]
  for (const [bits, want] of floats) assert.equal(value(f64(bits)), want, bits.toString(16))
  // Inside an object, the first refusal is the float's.
  assert.equal(value(Uint8Array.from([8, 2, 1, 0x61, ...f64(0x3ff0000000000000n), 1, 0x62, 0])), 'IntAsFloat')
  // A row number in a read by number is any varint; the reader holds no bound on it.
  assert.deepEqual(readCall(13, bytes(1, 1, 2, 1, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x01)).operands, '018080808080808080' + '01')
})

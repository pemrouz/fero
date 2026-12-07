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

const CALLS = new Set([8, 11, 12, 13, 14, 15, 19])
const bytes = (...b: number[]): Uint8Array => Uint8Array.from(b)

test('a value, a text and a varint read as wire reads them, on every golden file of each', () => {
  const reads: Record<string, (r: Reader) => unknown> = { value: r => r.value(), text: r => r.text(), varint: r => r.varint() }
  const counts: Record<string, number> = {}
  for (const f of files) {
    const read = reads[String(f.says.form)]
    if (!read) continue
    counts[String(f.says.form)] = (counts[String(f.says.form)] ?? 0) + 1
    assert.equal(whole(f.bytes, read), (f.says.refused as string | undefined) ?? null, f.name)
  }
  // So the test cannot pass on no file.
  assert.deepEqual(counts, { value: 26, text: 5, varint: 8 })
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
  assert.deepEqual([good, refused], [15, 15])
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
  assert.equal(why(14, bytes(1, 1, 0x6f, 6, 0, 0, 0, 0, 0, 0, 0xf8, 0x3f)), 'Field(FloatNotYet)')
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
  // A row number in a read by number is any varint; the reader holds no bound on it.
  assert.deepEqual(readCall(13, bytes(1, 1, 2, 1, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x01)).operands, '018080808080808080' + '01')
})

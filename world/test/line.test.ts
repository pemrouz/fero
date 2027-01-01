// world/line.ts: each call's input is the body the tape's golden files hold for it (SHAPES
// 10.1's inputs in bytes, 10.4's events), made by hand in crates/wire/golden/ and read by
// wire's own tests; the line over a step passes each call there with its kind; a call that
// has no form in 10.1's bytes is refused before the step.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import type { ReadQuery } from '../../server/line.ts'
import {
  KIND, roomInput, subInput, readInput, listenInput, openInput, closeInput, handInInput, freshInput, stepInput, lineOver,
} from '../line.ts'
import { Refused } from '../bytes.ts'

const golden = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../../crates/wire/golden')

/** A tape event's golden file: its kind and its body, the length checked. */
const event = (name: string): { kind: number, body: Uint8Array } => {
  const lines = fs.readFileSync(path.join(golden, `${name}.txt`), 'utf8').split('\n').slice(1)
  const hex = lines.map(l => l.split('#')[0] ?? '').join(' ').trim().split(/\s+/).filter(Boolean)
  const bytes = Uint8Array.from(hex.map(h => parseInt(h, 16)))
  let at = 1, len = 0, shift = 1
  for (;;) { const b = bytes[at++] ?? 0; len += (b & 0x7f) * shift; shift *= 128; if (b < 0x80) break }
  assert.equal(bytes.length - at, len, `${name}: its length`)
  return { kind: bytes[0] ?? 0, body: bytes.subarray(at) }
}

const bytes = (...b: number[]): Uint8Array => Uint8Array.from(b)
const KEY_U1 = bytes(1, 1, 2, 0x75, 0x31) // 1 step, text "u1"
const KEY_300 = bytes(1, 2, 0xac, 0x02) // 1 step, number 300
const PATH_A = bytes(1, 1, 1, 0x61) // 1 step, text "a"
const OPTIONS = bytes(0x08, 0x01, 0x01, 0x61, 0x05, 0x02) // { a: 1 }

test('each call writes the bytes of its golden tape event', () => {
  const cases: [string, number, Uint8Array][] = [
    ['tape-take', KIND.take, roomInput(65536)],
    ['tape-drain', KIND.drainTape, roomInput(4096)],
    ['tape-health', KIND.health, roomInput(127)],
    ['tape-read-key', KIND.read, readInput(3, { form: 'key', keys: [KEY_U1, KEY_300] }, 64)],
    ['tape-read-number', KIND.read, readInput(3, { form: 'number', numbers: [0, 300, 127] }, 64)],
    ['tape-read-pass', KIND.read, readInput(3, { form: 'pass', cursor: 0, partition: null }, 64)],
    ['tape-read-pass-partition', KIND.read, readInput(3, { form: 'pass', cursor: 128, partition: bytes(1, 2, 7) }, 64)],
    ['tape-read-count', KIND.read, readInput(3, { form: 'count' }, 64)],
    ['tape-read-marks', KIND.read, readInput(3, { form: 'marks', name: 0x0007_0605_0403_0201 }, 64)],
    ['tape-listen', KIND.listen, listenInput(3, true, [PATH_A])],
    ['tape-listen-off', KIND.listen, listenInput(3, false, null)],
    ['tape-open', KIND.open, openInput('orders', OPTIONS)],
    ['tape-close', KIND.open, closeInput(300, false)],
    ['tape-sub', KIND.sub, subInput(bytes(0x30, 0, 3, 0, 0, 0, 2, 1, 0))],
    ['tape-sub-end', KIND.sub, subInput(bytes(0x33, 0, 0, 0, 0, 0))],
    ['tape-hand-in', KIND.handIn, handInInput(bytes(1, 2, 3, 4, 5, 9, 9), 5)],
    ['tape-fresh', KIND.fresh, freshInput(300)],
    ['tape-step', KIND.step, stepInput(300, 1, bytes(1, 7, 0, 0, 0, 3, 0, 2, 0), 4096)],
  ]
  for (const [name, kind, input] of cases) {
    const e = event(name)
    assert.equal(kind, e.kind, `${name}: its kind`)
    assert.deepEqual(input, e.body, `${name}: its body`)
  }
})

test('the line over a step passes each call with its kind, its input and the buffer it fills', () => {
  const calls: { kind: number, input: number[], buf: number | null }[] = []
  const l = lineOver((kind, input, buf) => { calls.push({ kind, input: [...input], buf: buf?.length ?? null }); return 7 })
  const buf = new Uint8Array(200)
  assert.equal(l.handIn(bytes(4, 5, 6), 2), 7)
  assert.equal(l.take(buf), 7)
  assert.equal(l.sub(bytes(0x33, 0, 0, 0, 0, 0)), 7)
  assert.equal(l.drainTape(buf), 7)
  assert.equal(l.health(buf), 7)
  assert.equal(l.read(1, { form: 'count' }, buf), 7)
  assert.equal(l.listen(1, false, null), undefined)
  assert.equal(l.open('o', bytes(0x08, 0)), 7)
  assert.equal(l.close(1, false), undefined)
  assert.deepEqual(calls, [
    { kind: 8, input: [4, 5], buf: null },
    { kind: 11, input: [0xc8, 0x01], buf: 200 },
    { kind: 19, input: [0, 0, 0, 0, 0x33, 0, 0, 0, 0, 0], buf: null },
    { kind: 15, input: [0xc8, 0x01], buf: 200 },
    { kind: 16, input: [0xc8, 0x01], buf: 200 },
    { kind: 13, input: [1, 0xc8, 0x01, 4], buf: 200 },
    { kind: 12, input: [1, 0, 0], buf: null },
    { kind: 14, input: [1, 1, 0x6f, 0x08, 0], buf: null },
    { kind: 14, input: [2, 1], buf: null },
  ])
})

test('a call with no form in the bytes is refused before the step', () => {
  let stepped = 0
  const l = lineOver(() => ++stepped)
  const buf = new Uint8Array(8)
  const refused = (f: () => unknown, why: RegExp): void => { assert.throws(f, why) }
  refused(() => l.handIn(buf, 9), /past the buffer/)
  refused(() => l.handIn(buf, -1), /past the buffer/)
  refused(() => l.sub(bytes(0x20, 0, 0, 0, 0, 0)), /a SUB or an END/)
  refused(() => l.sub(bytes(0x32, 0, 0, 0, 0, 0)), /a SUB or an END/)
  refused(() => l.sub(bytes(0x30, 0, 4, 0, 0, 0, 1, 2, 3)), /not as long/)
  refused(() => l.sub(bytes(0x30, 0, 0)), /shorter than its head/)
  refused(() => l.read(1, { form: 'key', keys: [bytes(0)] }, buf), /row key that does not read \(no step\)/)
  refused(() => l.read(1, { form: 'key', keys: [bytes()] }, buf), /row key that does not read \(PastEnd\)/)
  refused(() => l.read(1, { form: 'pass', cursor: 0, partition: bytes(0) }, buf), /partition key that does not read \(no step\)/)
  refused(() => l.read(1, { form: 'number', numbers: [1.5] }, buf), /no varint/)
  refused(() => l.read(1, { form: 'number', numbers: [-1] }, buf), /no varint/)
  refused(() => l.read(1, { form: 'pass', cursor: 2 ** 53, partition: null }, buf), /no varint/)
  refused(() => l.read(1, { form: 'marks', name: 2 ** 51 }, buf), /51 bits/)
  refused(() => l.read(1, { form: 'marks', name: -1 }, buf), /51 bits/)
  refused(() => l.read(-1, { form: 'count' }, buf), /no varint/)
  refused(() => l.listen(1, true, []), /whole row is null/)
  refused(() => l.listen(1, false, [PATH_A]), /while nothing listens/)
  refused(() => l.listen(1, true, [bytes(0)]), /field path that does not read \(no step\)/)
  refused(() => l.open('o', bytes()), /hold no value/)
  refused(() => l.open('\ud800', OPTIONS), /well-formed/)
  refused(() => l.close(NaN, false), /no varint/)
  assert.equal(stepped, 0)
  // The edges that are taken: a name part of 2^51 - 1, a varint of 2^53 - 1, an empty hand-in.
  assert.equal(l.read(1, { form: 'marks', name: 2 ** 51 - 1 }, buf), 1)
  assert.equal(l.read(1, { form: 'pass', cursor: 2 ** 53 - 1, partition: null }, buf), 2)
  assert.equal(l.handIn(buf, 0), 3)
})

test('a varint is written in its shortest form at each length', () => {
  for (const [n, want] of [[0, [0]], [127, [127]], [128, [0x80, 1]], [16383, [0xff, 0x7f]], [16384, [0x80, 0x80, 1]],
    [2 ** 53 - 1, [0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0f]]] as [number, number[]][]) {
    assert.deepEqual([...roomInput(n)], want, `${n}`)
  }
})

test('a number of 128 or more is a varint wherever 10.1 draws one, and a name is its UTF-8', () => {
  const key = (n: number): Uint8Array => Uint8Array.from([1, 2, ...roomInput(n)])
  const many = Array.from({ length: 130 }, (_, k) => k)
  assert.deepEqual([...readInput(300, { form: 'count' }, 128)], [0xac, 0x02, 0x80, 0x01, 4])
  assert.deepEqual([...readInput(1, { form: 'number', numbers: many }, 1)].slice(0, 5), [1, 1, 2, 0x82, 0x01])
  assert.deepEqual([...readInput(1, { form: 'key', keys: many.map(key) }, 1)].slice(0, 7), [1, 1, 1, 0x82, 0x01, 1, 2])
  const paths = many.map(() => PATH_A)
  assert.deepEqual([...listenInput(200, true, paths)].slice(0, 6), [0xc8, 0x01, 1, 0x82, 0x01, 1])
  assert.deepEqual([...closeInput(128, false)], [2, 0x80, 0x01])
  assert.deepEqual([...readInput(1, { form: 'marks', name: 2 ** 51 - 1 }, 1)], [1, 1, 5, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x07, 0])
  // A name past one byte a character, with a U+FEFF at the front, which is text (SHAPES 1).
  const name = '﻿é€😀'
  const utf8 = [0xef, 0xbb, 0xbf, 0xc3, 0xa9, 0xe2, 0x82, 0xac, 0xf0, 0x9f, 0x98, 0x80]
  assert.deepEqual([...openInput(name, OPTIONS)], [1, utf8.length, ...utf8, ...OPTIONS])
  const long = 'x'.repeat(200)
  assert.deepEqual([...openInput(long, OPTIONS)].slice(0, 4), [1, 0xc8, 0x01, 0x78])
})

test('a hand-in takes the whole buffer when asked, and keeps a copy of what it took', () => {
  const buf = bytes(1, 2, 3)
  const seen: Uint8Array[] = []
  const l = lineOver((_kind, input) => { seen.push(input); return 0 })
  l.handIn(buf, 3)
  buf[0] = 9
  assert.deepEqual([...(seen[0] ?? [])], [1, 2, 3])
})

test('a call whose parts do not read whole and strictly is refused before the step', () => {
  let stepped = 0
  const l = lineOver(() => ++stepped)
  const buf = new Uint8Array(8)
  const key = (k: Uint8Array): (() => unknown) => () => l.read(1, { form: 'key', keys: [k] }, buf)
  const refused = (f: () => unknown, why: RegExp): void => { assert.throws(f, why) }
  // Messages: a head cut short, and verbs that are not a local subscription's.
  refused(() => l.sub(bytes(0x30, 0, 0, 0, 0)), /shorter than its head/)
  refused(() => l.sub(bytes(0x33, 0, 0, 0, 0)), /shorter than its head/)
  refused(() => l.sub(bytes(0x21, 0, 0, 0, 0, 0)), /a SUB or an END/)
  refused(() => l.sub(bytes(0x31, 0, 0, 0, 0, 0)), /a SUB or an END/)
  refused(() => l.sub(bytes()), /a SUB or an END/)
  // Numbers that are not whole, and a form that is not one.
  refused(() => l.handIn(buf, 2.5), /past the buffer/)
  refused(() => l.read(1, { form: 'marks', name: 1.5 }, buf), /no u64/)
  refused(() => l.read(1.5, { form: 'count' }, buf), /no varint/)
  refused(() => l.read(1, { form: 'six' } as unknown as ReadQuery, buf), /no form, six/)
  refused(() => l.read(1, { form: 'toString' } as unknown as ReadQuery, buf), /no form, toString/)
  // Keys: a count in a long form, a step tag 3, a number step of 2^53, text not UTF-8, bytes
  // after the list, a list cut short, and two lists in one key that would read as two keys.
  refused(key(bytes(0x81, 0x00, 2, 1)), /row key that does not read \(LongVarint\)/)
  refused(key(bytes(1, 3, 1)), /\(BadStep\)/)
  refused(key(bytes(1, 2, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x10)), /\(StepTooBig\)/)
  refused(key(bytes(1, 1, 2, 0xc3, 0x28)), /\(NotUtf8\)/)
  refused(key(bytes(1, 2, 7, 1)), /\(Trailing\)/)
  refused(key(bytes(2, 2, 7)), /\(PastEnd\)/)
  refused(key(bytes(1, 2, 7, 1, 2)), /\(Trailing\)/)
  refused(() => l.read(1, { form: 'pass', cursor: 0, partition: bytes(1, 2, 7, 0) }, buf), /partition key that does not read \(Trailing\)/)
  refused(() => l.listen(1, true, [bytes(1, 1, 1, 0x61, 1, 1, 1), bytes(0x62)]), /field path that does not read \(Trailing\)/)
  // Options: a float not in its one form (a whole i32, a NaN with its sign set), two values,
  // tag 0, a tag past the base set (with its body, and with none), a key twice, a text cut
  // short, too deep.
  const opts = (o: Uint8Array): (() => unknown) => () => l.open('o', o)
  refused(opts(bytes(6, 0, 0, 0, 0, 0, 0, 0xf0, 0x3f)), /value of options that does not read \(IntAsFloat\)/)
  refused(opts(bytes(6, 0, 0, 0, 0, 0, 0, 0xf8, 0xff)), /value of options that does not read \(OtherNan\)/)
  refused(opts(bytes(1, 1)), /\(Trailing\)/)
  refused(opts(bytes(0)), /\(BadTag\)/)
  refused(opts(bytes(11, 1, 0)), /value of options that does not read \(MustUnderstand\)/)
  refused(opts(bytes(11)), /\(PastEnd\)/)
  refused(opts(bytes(8, 2, 1, 0x61, 1, 1, 0x61, 1)), /\(DuplicateKey\)/)
  refused(opts(bytes(7, 3, 0x61)), /\(PastEnd\)/)
  refused(opts(Uint8Array.from([...Array<number[]>(61).fill([9, 1]).flat(), 1])), /\(TooDeep\)/)
  assert.equal(stepped, 0)
  // The edges that are taken: 60 deep, a float in its one form (1.5, -0, NaN), and a U+FEFF name.
  assert.equal(l.open('o', bytes(6, 0, 0, 0, 0, 0, 0, 0xf8, 0x3f)), 1)
  assert.equal(l.open('o', bytes(6, 0, 0, 0, 0, 0, 0, 0, 0x80)), 2)
  assert.equal(l.open('o', bytes(6, 0, 0, 0, 0, 0, 0, 0xf8, 0x7f)), 3)
  assert.equal(l.open('o', Uint8Array.from([...Array<number[]>(60).fill([9, 1]).flat(), 1])), 4)
  assert.equal(l.open('﻿', OPTIONS), 5)
})

test('a step is never given an input the tape reader refuses, whatever the encoders let by', () => {
  // The line reads each input as the tape does, after the encoder: a listen of resource 2^53
  // cannot be written, and an input is never a step's unless the tape's reader reads it.
  const inputs: Uint8Array[] = []
  const l = lineOver((_k, input) => { inputs.push(input); return 0 })
  l.read(5, { form: 'key', keys: [KEY_U1, KEY_300] }, new Uint8Array(1))
  l.listen(5, true, [PATH_A, PATH_A])
  l.open('orders', OPTIONS)
  assert.equal(inputs.length, 3)
})

test('a refusal of the tape reader stops the call before the step', () => {
  let stepped = 0
  const l = lineOver(() => ++stepped, () => { throw new Refused('Form') })
  assert.throws(() => l.read(1, { form: 'count' }, new Uint8Array(1)), /the tape's reader refuses \(Form\)/)
  assert.throws(() => l.take(new Uint8Array(1)), /the tape's reader refuses/)
  assert.equal(stepped, 0)
})

test('edges the encoders must keep: a message inside a larger buffer, wide numbers, a Buffer', () => {
  const big = bytes(9, 9, 0x30, 0, 1, 0, 0, 0, 7, 9)
  assert.deepEqual([...subInput(big.subarray(2, 9))], [0, 0, 0, 0, 0x30, 0, 1, 0, 0, 0, 7])
  assert.deepEqual([...readInput(1, { form: 'number', numbers: [2 ** 32, 2 ** 53 - 1] }, 1)],
    [1, 1, 2, 2, 0x80, 0x80, 0x80, 0x80, 0x10, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x0f])
  assert.deepEqual([...readInput(1, { form: 'count' }, 2 ** 20)], [1, 0x80, 0x80, 0x40, 4])
  const buf = Buffer.from([1, 2, 3])
  const seen: Uint8Array[] = []
  lineOver((_k, input) => { seen.push(input); return 0 }).handIn(buf, 3)
  buf[0] = 9
  assert.deepEqual([...(seen[0] ?? [])], [1, 2, 3])
})

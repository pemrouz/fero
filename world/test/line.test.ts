// world/line.ts: each call's input is the body the tape's golden files hold for it (SHAPES
// 10.1's inputs in bytes, 10.4's events), made by hand in crates/wire/golden/ and read by
// wire's own tests; the line over a step passes each call there with its kind; a call that
// has no form in 10.1's bytes is refused before the step.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import {
  KIND, roomInput, subInput, readInput, listenInput, openInput, closeInput, handInInput, lineOver,
} from '../line.ts'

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
    ['tape-read-key', KIND.read, readInput(3, { form: 'key', keys: [KEY_U1, KEY_300] }, 64)],
    ['tape-read-number', KIND.read, readInput(3, { form: 'number', numbers: [0, 300, 127] }, 64)],
    ['tape-read-pass', KIND.read, readInput(3, { form: 'pass', cursor: 0, partition: null }, 64)],
    ['tape-read-pass-partition', KIND.read, readInput(3, { form: 'pass', cursor: 128, partition: bytes(1, 2, 7) }, 64)],
    ['tape-read-count', KIND.read, readInput(3, { form: 'count' }, 64)],
    ['tape-read-marks', KIND.read, readInput(3, { form: 'marks', name: 0x0007_0605_0403_0201 }, 64)],
    ['tape-listen', KIND.listen, listenInput(3, true, [PATH_A])],
    ['tape-listen-off', KIND.listen, listenInput(3, false, null)],
    ['tape-open', KIND.open, openInput('orders', OPTIONS)],
    ['tape-close', KIND.open, closeInput(300)],
    ['tape-sub', KIND.sub, subInput(bytes(0x30, 0, 3, 0, 0, 0, 2, 1, 0))],
    ['tape-sub-end', KIND.sub, subInput(bytes(0x33, 0, 0, 0, 0, 0))],
    ['tape-hand-in', KIND.handIn, handInInput(bytes(1, 2, 3, 4, 5, 9, 9), 5)],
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
  assert.equal(l.read(1, { form: 'count' }, buf), 7)
  assert.equal(l.listen(1, false, null), undefined)
  assert.equal(l.open('o', bytes(0x08, 0)), 7)
  assert.equal(l.close(1), undefined)
  assert.deepEqual(calls, [
    { kind: 8, input: [4, 5], buf: null },
    { kind: 11, input: [0xc8, 0x01], buf: 200 },
    { kind: 19, input: [0, 0, 0, 0, 0x33, 0, 0, 0, 0, 0], buf: null },
    { kind: 15, input: [0xc8, 0x01], buf: 200 },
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
  refused(() => l.sub(bytes(0x30, 0, 0)), /not as long/)
  refused(() => l.read(1, { form: 'key', keys: [bytes(0)] }, buf), /row key of no step/)
  refused(() => l.read(1, { form: 'key', keys: [bytes()] }, buf), /row key of no step/)
  refused(() => l.read(1, { form: 'pass', cursor: 0, partition: bytes(0) }, buf), /partition key of no step/)
  refused(() => l.read(1, { form: 'number', numbers: [1.5] }, buf), /no varint/)
  refused(() => l.read(1, { form: 'number', numbers: [-1] }, buf), /no varint/)
  refused(() => l.read(1, { form: 'pass', cursor: 2 ** 53, partition: null }, buf), /no varint/)
  refused(() => l.read(1, { form: 'marks', name: 2 ** 51 }, buf), /51 bits/)
  refused(() => l.read(1, { form: 'marks', name: -1 }, buf), /51 bits/)
  refused(() => l.read(-1, { form: 'count' }, buf), /no varint/)
  refused(() => l.listen(1, true, []), /whole row is null/)
  refused(() => l.listen(1, false, [PATH_A]), /while nothing listens/)
  refused(() => l.listen(1, true, [bytes(0)]), /field path of no step/)
  refused(() => l.open('o', bytes()), /hold no value/)
  refused(() => l.open('\ud800', OPTIONS), /well-formed/)
  refused(() => l.close(NaN), /no varint/)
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

import { test } from 'node:test'
import assert from 'node:assert/strict'
import { Places, base64url, cursorText, slotsOf } from '../src/positions.ts'
import { putCursor } from '../src/codec/cursor.ts'
import { Writer } from '../src/codec/num.ts'

// A seeded byte source, so a failure names bytes that come again.
const bytesOf = (n: number, seed: number): Uint8Array => {
  const out = new Uint8Array(n)
  let x = seed | 1
  for (let i = 0; i < n; i++) {
    x ^= x << 13; x ^= x >>> 17; x ^= x << 5
    out[i] = x & 255
  }
  return out
}

test('base64url: each length 0 to 64 and every byte value read as Node reads base64url, with no padding', () => {
  for (let n = 0; n <= 64; n++) {
    for (const seed of [1, 7, 99]) {
      const b = bytesOf(n, seed + n)
      assert.equal(base64url(b), Buffer.from(b).toString('base64url'), `${n} bytes, seed ${seed}`)
    }
  }
  const every = Uint8Array.from({ length: 256 * 3 }, (_, i) => (i * 7) & 255)
  assert.equal(base64url(every), Buffer.from(every).toString('base64url'))
})

test('a whole link\'s cursor text: its bytes in base64url, for a place with every slot and with a few', () => {
  const id = bytesOf(16, 3)
  for (const every of [1, 37, 4096]) {
    const p = new Places()
    for (let s = 0; s < 4096; s += every) p.set(s, { epoch: s % 3, seq: (s * 977) % 100_000 })
    const slots = slotsOf(p.copy())
    const w = new Writer(64)
    putCursor(w, { resource: id, incarnation: 5, slots: slots.slice() })
    assert.equal(cursorText(id, 5, slots), Buffer.from(w.bytes()).toString('base64url'), `every ${every}`)
  }
})

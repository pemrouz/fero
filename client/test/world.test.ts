// world.ts: live, the platform's clock and bytes; under a world, the world's (client DESIGN 1;
// world.1's and world.2's client halves).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { install, uninstall, worldOn, now, mono, randomBytes, binds, every, seeded, type World } from '../src/world.ts'

const fake = (t: number, seed: bigint, names: string[]): World => {
  const fill = seeded(seed)
  return { now: () => t, fill, binds: n => names.includes(n) }
}

test('live: the wall clock, a clock that never goes back, random bytes, every name bound', () => {
  assert.equal(worldOn(), false)
  const before = Date.now()
  const t = now()
  assert.ok(t >= before && t <= Date.now())
  const a = mono(), b = mono()
  assert.ok(b >= a)
  const x = randomBytes(16), y = randomBytes(16)
  assert.equal(x.length, 16)
  assert.notDeepEqual(x, y)
  assert.equal(binds('anything'), true)
})

test('under a world: its clock, its seeded bytes and its names, and no timer', () => {
  install(fake(1_700_000_000_123, 42n, ['shop']))
  try {
    assert.equal(worldOn(), true)
    assert.equal(now(), 1_700_000_000_123)
    assert.equal(mono(), 1_700_000_000_123)
    assert.deepEqual(randomBytes(8), (() => { const b = new Uint8Array(8); seeded(42n)(b); return b })())
    assert.equal(binds('shop'), true)
    assert.equal(binds('other'), false)
    assert.throws(() => every(10, () => {}, () => null), /no timer is set under a world/)
    assert.throws(() => install(fake(0, 1n, [])), /already installed/)
  } finally {
    uninstall()
  }
  assert.equal(worldOn(), false)
})

test('seeded bytes are the same for a seed, differ across seeds, and fill any length', () => {
  const get = (seed: bigint, n: number): Uint8Array => { const b = new Uint8Array(n); seeded(seed)(b); return b }
  assert.deepEqual(get(7n, 33), get(7n, 33))
  assert.notDeepEqual(get(7n, 16), get(8n, 16))
  assert.notDeepEqual(get(1n, 16), get(1n << 32n, 16), 'the seed\'s high half counts')
  assert.deepEqual(get(7n, 5), get(7n, 8).subarray(0, 5))
  // One stream, however the fills cut it.
  const fill = seeded(7n)
  const a = new Uint8Array(5), b = new Uint8Array(3), c = new Uint8Array(1), d = new Uint8Array(7)
  fill(a); fill(b); fill(c); fill(d)
  assert.deepEqual(Uint8Array.from([...a, ...b, ...c, ...d]), get(7n, 16))
  // A seed out of range is refused, never folded onto one in range.
  for (const bad of [-1n, 1n << 64n, (1n << 64n) + 1n]) assert.throws(() => seeded(bad), RangeError)
  assert.doesNotThrow(() => seeded((1n << 64n) - 1n))
  // Pinned bytes, so an engine or an edit that changes the stream shows here.
  assert.equal(Buffer.from(get(1n, 8)).toString('hex'), '104328223e1acdc2')
  assert.equal(Buffer.from(get(0xdeadbeefcafen, 8)).toString('hex'), '0a841cf0d812fe2c')
})

test('a live timer runs and stops', async () => {
  let n = 0
  const stop = every(1, () => { n++ }, () => null)
  await new Promise(r => setTimeout(r, 30))
  stop()
  const seen = n
  await new Promise(r => setTimeout(r, 20))
  assert.ok(seen > 0)
  assert.equal(n, seen)
})

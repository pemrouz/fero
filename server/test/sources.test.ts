// J11 (`world.2`; server/DESIGN.md 2.10, as built at S5): under a world the clocks and random
// bytes every fero file reads are the world's, so a seed runs the same twice; live they are
// the platform's. The marker sits in client/src/world.ts, the one file that reads them.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { install, mono, now, randomBytes, seeded, uninstall } from '../../client/src/world.ts'

test('under a world, now(), mono() and randomBytes() are the world\'s (world.2)', () => {
  const want = new Uint8Array(24)
  seeded(9n)(want)
  install({ now: () => 1_700_000_000_123, fill: seeded(9n), binds: () => true })
  try {
    assert.equal(now(), 1_700_000_000_123)
    assert.equal(mono(), 1_700_000_000_123)
    const got = new Uint8Array(24)
    got.set(randomBytes(8), 0)
    got.set(randomBytes(16), 8)
    assert.deepEqual(got, want)
  } finally {
    uninstall()
  }
  // Live, the platform's: the wall clock, and bytes that are not the seed's.
  const t = now()
  assert.ok(Math.abs(t - Date.now()) < 60_000)
  assert.notDeepEqual(randomBytes(24), want)
})

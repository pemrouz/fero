// A new id (spec/METHODS.md pick 12): its 16 bytes, its text against a twin that reads the 128 bits
// as one number, texts in the order of their bytes, and a seed's ids the same twice (`world.2`).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { idBytes, idText } from '../src/id.ts'
import { install, seeded, uninstall } from '../src/world.ts'

const LETTERS = '0123456789ABCDEFGHJKMNPQRSTVWXYZ'

/** The 128 bits as one number, in base 32, 26 digits. */
const twin = (b: Uint8Array): string => {
  let n = 0n, text = ''
  for (const x of b) n = (n << 8n) | BigInt(x)
  for (let i = 0; i < 26; i++, n >>= 5n) text = (LETTERS[Number(n & 31n)] as string) + text
  return text
}

/** `n` ids of a world of `seed`, `step` milliseconds apart. */
const ids = (seed: bigint, n: number, step: number): Uint8Array[] => {
  let now = 1_798_000_000_000
  install({ now: () => now, fill: seeded(seed), binds: () => true })
  try {
    return Array.from({ length: n }, () => { now += step; return idBytes() })
  } finally { uninstall() }
}

test('an id is 48 bits of the time and 80 random ones, and its text is those bits in base 32', () => {
  const all = [new Uint8Array(16), new Uint8Array(16).fill(255), ...ids(7n, 500, 3)]
  for (const b of all) assert.equal(idText(b), twin(b))
  assert.equal(idText(new Uint8Array(16).fill(255)), `7${'Z'.repeat(25)}`)
  for (const [k, b] of ids(7n, 3, 3).entries()) assert.equal(b.slice(0, 6).reduce((n, x) => n * 256 + x, 0), 1_798_000_000_000 + 3 * (k + 1))
})

test('texts sort as the milliseconds of their ids do, and a seed makes the same ids twice, another seed others', () => {
  const texts = ids(8n, 500, 1).map(idText)
  assert.deepEqual([...texts].sort(), texts)
  assert.deepEqual(ids(8n, 500, 1).map(idText), texts)
  assert.equal(new Set([...texts, ...ids(9n, 500, 1).map(idText)]).size, 1_000)
  assert.equal(new Set(ids(8n, 500, 0).map(idText)).size, 500, 'in one millisecond too')
})

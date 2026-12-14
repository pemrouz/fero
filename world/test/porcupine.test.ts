// Porcupine's check (world/porcupine.ts, world/porcupine/main.go; client DESIGN 2.18, C9a's pick
// 5) on hand-made histories of one row: green as made, and red on each mistake it exists for.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { versionText } from '../../client/src/codec/version.ts'
import { type WriteOp } from '../history.ts'
import { porcupine } from '../porcupine.ts'

const S = 0x0123_4567_89abn
let number = 0n

/** One write to `orders/p3`: invoked at `call`, answered at `ret` with `told`. */
const op = (call: number, ret: number, value: number | undefined, guard: number | null, told: number | string): WriteOp => ({
  process: 3, resource: 'orders', row: 'p3', slot: 1876, value, guard: guard === null ? null : versionText(0, guard), stream: S, number: ++number, invoked: call, answered: ret, reactions: 1,
  answer: typeof told === 'number' ? { done: true, version: { epoch: 0, seq: told }, text: versionText(0, told) } : { done: false, code: told, outcome: told === 'unknown' ? 'unknown' : 'refused' },
})

/** The row as made: a write at 1, a cas on 1 at 2, a stale cas refused, a remove at 4, a remove of nothing told 4, a write at 6. */
const history = (): WriteOp[] => [
  op(1, 2, 5, null, 1), op(3, 4, 6, 1, 2), op(5, 6, 7, 1, 'conflict'), op(7, 8, undefined, null, 4), op(9, 10, undefined, null, 4), op(11, 12, 8, null, 6),
]
const none = new Set<string>()
const other = new Set(['orders/p3'])

test('Porcupine: the row as made is a register with versions, with or without other writers', () => {
  assert.equal(porcupine(history(), none), null)
  assert.equal(porcupine(history(), other), null)
  // An unknown may have applied or not.
  assert.equal(porcupine([...history(), op(13, 14, 9, null, 'unknown'), op(15, 16, 1, null, 7)], none), null)
})

test('Porcupine: versions that go down, a cas told done off its version, a conflict on its version', () => {
  // Two writes told done in real-time order whose versions go down.
  assert.match(porcupine([op(1, 2, 5, null, 3), op(3, 4, 6, null, 2)], none) ?? '', /^illegal porcupine: row orders\/p3/)
  assert.match(porcupine([op(1, 2, 5, null, 3), op(3, 4, 6, null, 2)], other) ?? '', /^illegal porcupine: row orders\/p3/)
  // A cas told done whose guard is not the row's version.
  assert.match(porcupine([op(1, 2, 5, null, 1), op(3, 4, 6, 0, 2)], none) ?? '', /^illegal porcupine/)
  // A cas told conflict whose guard is the row's version: legal only if another writer moved it.
  assert.match(porcupine([op(1, 2, 5, null, 1), op(3, 4, 6, 1, 'conflict')], none) ?? '', /^illegal porcupine/)
  assert.equal(porcupine([op(1, 2, 5, null, 1), op(3, 4, 6, 1, 'conflict')], other), null)
  // A remove of a row there told the version it stood at.
  assert.match(porcupine([op(1, 2, 5, null, 1), op(3, 4, undefined, null, 1)], none) ?? '', /^illegal porcupine/)
  // After a remove told unknown the row's version is above 1 whether or not it is there (C9a's review).
  assert.match(porcupine([op(1, 2, 5, null, 1), op(3, 4, undefined, null, 'unknown'), op(5, 6, undefined, null, 1)], none) ?? '', /^illegal porcupine/)
})

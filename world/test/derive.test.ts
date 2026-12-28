// The deriver's monitors' reads (server/derive/DESIGN.md 5.1): a slot's cursor, D-done's, and the
// done marks' order.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { Derivation, NAME } from '../derive.ts'
import { hid, homeSlot, sid } from '../../server/derive/issue.ts'
import { type Fold } from '../log.ts'

const S = 1785
const HOME = homeSlot(NAME)

test('D-done: a slot\'s cursor is the highest record its done stream names, whatever its writes\' marks are', () => {
  const d = new Derivation(() => 0)
  const source = { bySlot: new Map([[S, [{ kind: 'change', seq: 1 }, { kind: 'change', seq: 2 }]]]) } as unknown as Fold
  const points = (records: readonly (readonly [bigint, bigint])[]): unknown =>
    d.points(source, { logs: [{ records: records.map(([stream, number]) => ({ slot: HOME, stream, number })) }] } as unknown as Fold)
  const write: readonly [bigint, bigint] = [sid(d.h, S), 2n * 256n]
  assert.deepEqual(points([write]), [{ s: S, last: 2, d: 0n }])
  assert.deepEqual(points([write, [hid(d.h, S), 2n * 256n + 255n], [hid(d.h, S), 256n + 255n]]), [{ s: S, last: 2, d: 2n }])
})

test('D-bare: a done mark must rise on its stream within a life', () => {
  const d = new Derivation(() => 0)
  d.sent(0, hid(d.h, S), 2n * 256n + 255n, '1/1')
  d.sent(0, hid(d.h, S), 3n * 256n + 255n, '1/1')
  assert.equal(d.fault, null)
  // Another life may start lower: its cursor came from what had landed.
  d.sent(0, hid(d.h, S), 256n + 255n, '1/2')
  assert.equal(d.fault, null)
  d.sent(0, hid(d.h, S), 256n + 255n, '1/2')
  assert.match(d.fault ?? '', /D-bare: server 0 sent a done mark of source slot 1785 at record 1 after one at record 1 in the same life: not chained/)
})

test('D-bare: a bare mark goes on a done stream alone', () => {
  const d = new Derivation(() => 0)
  d.sent(0, sid(d.h, S), 256n + 255n)
  assert.match(d.fault ?? '', /D-bare: server 0 sent a bare mark on source slot 1785's stream of writes/)
})

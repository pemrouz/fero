// The deriver's monitors' reads (server/derive/DESIGN.md 6.5, R5's amendment): a slot's restart
// point, D-done's, by pick 2's rule.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { Derivation, NAME } from '../derive.ts'
import { hid, sid } from '../../server/derive/issue.ts'
import { homeSlot } from '../../server/derive/marks.ts'
import { type Fold } from '../log.ts'

const S = 1785
const O = 3156
const HOME = homeSlot(NAME)

/** A source slot with change records 1 and 2, and a target holding the marks given, `[slot, stream, number]`. */
const folds = (marks: readonly (readonly [number, bigint, bigint])[]): { source: Fold, target: Fold } => {
  const source = { bySlot: new Map([[S, [{ kind: 'change', seq: 1 }, { kind: 'change', seq: 2 }]]]) } as unknown as Fold
  const records = marks.map(([slot, stream, number]) => ({ kind: 'change', slot, stream, number }))
  const target = { logs: [{ records }] } as unknown as Fold
  return { source, target }
}

test('D-done: a done mark raises a slot\'s restart point past an output whose bare mark was lost (R5\'s amendment)', () => {
  const d = new Derivation(() => 0)
  // Record 1 wrote O; record 2 wrote only home. Record 2's bare mark to O was lost with its life,
  // and its done mark landed.
  const { source, target } = folds([[O, sid(d.h, S), 256n], [HOME, sid(d.h, S), 2n * 256n + 255n], [HOME, hid(d.h, S), 2n * 256n + 255n]])
  const [p] = d.points(source, target, new Map([[S, new Set([O])]]))
  assert.deepEqual(p, { s: S, r: 3n, last: 2, o: O, m: 256n, d: 2n })
})

test('D-done: with no done mark the restart point is the lowest mark\'s record, as before R5', () => {
  const d = new Derivation(() => 0)
  const { source, target } = folds([[O, sid(d.h, S), 256n], [HOME, sid(d.h, S), 2n * 256n + 255n]])
  const [p] = d.points(source, target, new Map([[S, new Set([O])]]))
  assert.deepEqual(p, { s: S, r: 1n, last: 2, o: O, m: 256n, d: 0n })
})

test('D-done: a done mark below the lowest mark\'s record leaves the restart point there', () => {
  const d = new Derivation(() => 0)
  const { source, target } = folds([[O, sid(d.h, S), 2n * 256n], [HOME, sid(d.h, S), 2n * 256n + 255n], [HOME, hid(d.h, S), 256n + 255n]])
  const [p] = d.points(source, target, new Map([[S, new Set([O])]]))
  assert.deepEqual(p, { s: S, r: 2n, last: 2, o: O, m: 512n, d: 1n })
})

test('D-bare: a done mark must rise on its stream within a life (R5\'s pick 7, chained)', () => {
  const d = new Derivation(() => 0)
  d.sent(0, hid(d.h, S), HOME, 2n * 256n + 255n, '1/1')
  d.sent(0, hid(d.h, S), HOME, 3n * 256n + 255n, '1/1')
  assert.equal(d.fault, null)
  // Another life may start lower: its cursor came from what had landed.
  d.sent(0, hid(d.h, S), HOME, 256n + 255n, '1/2')
  assert.equal(d.fault, null)
  d.sent(0, hid(d.h, S), HOME, 256n + 255n, '1/2')
  assert.match(d.fault ?? '', /D-bare: server 0 sent a done mark of source slot 1785 at record 1 after one at record 1 in the same life: not chained/)
})

// R-marks (server/derive/DESIGN.md 5.4): where a life starts, from the marks its server's copy
// gives. tools/bite.mjs switches each rule off in turn and needs some test here red.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { slotOfText } from '../../../client/src/codec/slot.ts'
import { FeroError } from '../../../client/src/error.ts'
import { DONE_PART, hid, homeSlot, namePart, sid } from '../issue.ts'
import { type Local, type MarkAt, restart } from '../marks.ts'

const NAME = 'by-day'
const H = namePart(NAME)
const HOME = homeSlot(NAME)

/** A done mark of source slot `s` naming record `q`, at home unless `slot` says. */
const done = (s: number, q: number, slot = HOME): MarkAt => ({ slot, stream: hid(H, s), mark: BigInt(q) * 256n + 255n })

const from = (...marks: MarkAt[]): ReadonlyMap<number, bigint> => {
  const local: Local = {
    marks: (h) => {
      assert.equal(h, H | DONE_PART, 'the done streams alone are read')
      return marks
    },
    point: () => { throw new Error('no point is asked') },
  }
  return restart('totals', NAME, H, local)
}

test('a source slot\'s cursor is the record its done mark names; one with none has no entry (derive-loop.1)', () => {
  assert.deepEqual([...from()], [])
  assert.deepEqual([...from(done(3, 7), done(4095, 1))], [[3, 7n], [4095, 1n]])
  const big = 2 ** 52
  assert.deepEqual([...from(done(0, big))], [[0, BigInt(big)]], 'past 2^53 a mark stays exact')
})

test('two done marks of one source slot: the higher counts, whichever comes first', () => {
  assert.deepEqual([...from(done(1, 4), done(1, 9))], [[1, 9n]])
  assert.deepEqual([...from(done(1, 9), done(1, 4))], [[1, 9n]])
})

test('a mark no deriver makes is a fault: another stream\'s, or a number that is no bare mark\'s', () => {
  assert.throws(() => from({ slot: HOME, stream: sid(H, 1), mark: 4n * 256n + 255n }), /not a done stream/)
  assert.throws(() => from({ slot: HOME, stream: hid(namePart('by-week'), 1), mark: 4n * 256n + 255n }), /not a done stream/)
  assert.throws(() => from({ slot: HOME, stream: hid(H, 1), mark: 4n * 256n + 3n }), /not a bare mark/)
})

test('a done mark at another slot than the name\'s home is another name\'s: config, and the hint says to pick another', () => {
  assert.equal(HOME, slotOfText(NAME))
  assert.throws(() => from(done(1, 4, (HOME + 1) % 4096)), (e: unknown) => {
    assert.ok(e instanceof FeroError && e.code === 'config')
    assert.match(e.message, /"by-day" shares its name part/)
    assert.match(e.hint ?? '', /another name/)
    return true
  })
})

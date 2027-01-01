// `log-exact`'s judging of a reader that ends `expired` (spec/LOG.md, "The world"; V5-105): green
// in each of the four cases the page names, red beside each; and of one from `'earliest'` whose
// value below a row its first `SNAP` held. One group, one row `b`, a batch a
// record: the row whole at sequence 1, its field `n` alone from 2 to 9, stamped 1010 to 1090; the
// cut took the first five.
import test from 'node:test'
import assert from 'node:assert/strict'
import { slotOfText } from '../../client/src/codec/slot.ts'
import { type GroupAt, type SlotAt } from '../../client/src/codec/cursor.ts'
import { cursorText } from '../../client/src/positions.ts'
import { Fold, type Rec } from '../log.ts'
import { type Cutting, type Read, logExact } from '../readers.ts'
import { type WriteOp } from '../history.ts'

const SLOT = slotOfText('b')
const record = (k: number): Rec => ({
  group: 0, at: k, batch: k, index: k + 1, nth: 0, time: 1010 + k * 10, slot: SLOT, seq: k + 1, kind: 'change', stream: null, number: null, row: 'b', rows: ['b'],
  value: k === 0 ? { n: 1 } : k + 1, path: k === 0 ? [] : ['n'], refusal: null, record: {} as Rec['record'],
})
const records = Array.from({ length: 9 }, (_, k) => record(k))
const foldOf = (rs: readonly Rec[]): Fold => new Fold([{ resource: 'orders', group: 0, records: rs, times: rs.map((r) => r.time), indexes: rs.map((r) => r.index) }])
const fold = foldOf(records)
const CUT: Cutting = { group: 0, index: 5, at: new Map([[SLOT, 5]]), tick: 100, kept: 5 }

/** A reader on row `b` that ended `expired` at tick 200, having read to sequence `read`, with no entry given. */
const expired = (o: { start: Read['start'], deep?: boolean, read?: number, again?: number, ended?: number, opened?: number, root?: boolean, count?: number }): Read => {
  const first = { at: { seq: o.again ?? 9 } }
  const now: SlotAt | GroupAt = o.root === true ? { group: 0, epoch: 0, index: 9, count: 0 } : { slot: SLOT, at: { epoch: 0, seq: 9 } }
  const part = { group: 0, now, at: o.read === undefined ? null : o.root === true ? { group: 0, epoch: 0, index: o.read, count: o.count ?? 0 } : { slot: SLOT, at: { epoch: 0, seq: o.read } }, first }
  return {
    client: 0, row: o.root === true ? null : 'b', deep: o.deep ?? false, start: o.start, end: { kind: 'none' }, opened: o.opened ?? 10, now: new Map([[0, 'slot' in now ? now : [now]]]), got: [], cursor: null, resumed: null,
    state: 'expired', pausedTo: 0, window: 0, reader: { parts: [part] } as unknown as Read['reader'], loop: null, waiting: false,
    ended: o.ended ?? 200, firsts: new Map([[0, first]]), resent: o.again !== undefined, placed: o.read ?? null,
  }
}
const judge = (r: Read, cut: Cutting = CUT, log = fold): void => logExact([r], log, [cut], [], () => false)
const green = (what: string, r: Read, cut?: Cutting, log?: Fold): void => assert.doesNotThrow(() => judge(r, cut, log), what)
const red = (what: string, r: Read, cut?: Cutting, log?: Fold): void => assert.throws(() => judge(r, cut, log), /log-exact.*it ended expired at tick/, what)

test('a time is taken as expired where the first batch the cut kept is stamped after it, and past that it is red', () => {
  green('a time the cut took', expired({ start: { kind: 'time', ms: 1020 } }))
  green('a time whose first batch is the first kept', expired({ start: { kind: 'time', ms: 1055 } }))
  red('a time at the first kept batch\'s stamp, whose first is the next', expired({ start: { kind: 'time', ms: 1060 } }))
  red('a cut that names no slot of the row', expired({ start: { kind: 'time', ms: 1055 } }), { ...CUT, at: new Map([[SLOT + 1, 5]]) })
})

test('a reader the cut passed is taken as expired, and one at or past the cut\'s place is red', () => {
  green('its place below the cut\'s', expired({ start: { kind: 'latest' }, read: 4 }))
  red('its place at the cut\'s', expired({ start: { kind: 'latest' }, read: 5 }))
  red('no place read yet, from now', expired({ start: { kind: 'latest' } }))
  // The cut's places name changes alone: with an outcome at 5, the last batch it took, it names 4.
  const outcome = foldOf(records.map((r) => r.seq === 5 ? { ...r, kind: 'outcome', path: [], value: undefined } : r))
  const cut = { ...CUT, at: new Map([[SLOT, 4]]) }
  green('an outcome past its place went with the cut', expired({ start: { kind: 'latest' }, read: 4 }), cut, outcome)
  red('its place at the outcome\'s', expired({ start: { kind: 'latest' }, read: 5 }), cut, outcome)
})

test('a whole resource\'s place is taken as expired where the entry after it, or one read in part, went with the cut; on a row, where the cut names its slot (V5-110)', () => {
  const from = (index: number, count = 0): Read['start'] => ({ kind: 'cursor', text: cursorText(new Uint8Array(16).fill(1), 1, [{ group: 0, epoch: 0, index, count }]) })
  // The batch at entry 5 with no record: the root's next entry all the same.
  const bare = foldOf(records.filter((r) => r.seq !== 5))
  for (const root of [true, false]) {
    const on = root ? 'the root' : 'a row'
    green(`${on}, from the entry before the last the cut took`, expired({ start: from(4), root }))
    red(`${on}, from the cut's entry`, expired({ start: from(5), root }))
    green(`${on}, from the cut's entry read in part`, expired({ start: from(5, 1), root }))
    green(`${on}, an entry of no record of its own after its place`, expired({ start: from(4), root }), { ...CUT, at: new Map([[SLOT, 4]]) }, bare)
  }
  red('a cut that names no slot of the row', expired({ start: from(4) }), { ...CUT, at: new Map([[SLOT + 1, 5]]) }, bare)
  green('the place the root had read, below the cut\'s entry', expired({ start: { kind: 'latest' }, read: 4, root: true }), CUT, bare)
  green('the place it had read, inside the cut\'s entry', expired({ start: { kind: 'latest' }, read: 5, count: 1, root: true }))
  red('the place the root had read, at the cut\'s entry', expired({ start: { kind: 'latest' }, read: 5, root: true }))
})

test('below a row, one sent again is taken as expired where the cut took the whole value it walks for, else it is red', () => {
  // Its whole value at or below a place is the last write of `n`, so only a cut at that place takes it.
  green('sent again from the cut\'s place, below a later now', expired({ start: { kind: 'latest' }, deep: true, read: 5, again: 9 }))
  red('sent again at now, where nothing is walked for', expired({ start: { kind: 'latest' }, deep: true, read: 5, again: 5 }))
  red('not sent again', expired({ start: { kind: 'latest' }, deep: true, read: 5 }))
  red('sent again from past the cut', expired({ start: { kind: 'latest' }, deep: true, read: 6, again: 9 }))
  red('on the row itself, where no value is walked for', expired({ start: { kind: 'latest' }, read: 5, again: 9 }))
})

test('one that ended before the cut is red, whatever the cut took later', () => {
  red('a time', expired({ start: { kind: 'time', ms: 1020 }, ended: 99 }))
  red('a place', expired({ start: { kind: 'latest' }, read: 4, ended: 99 }))
  red('a count back', expired({ start: { kind: 'back', n: -8 }, ended: 99 }))
  green('a count back, after it', expired({ start: { kind: 'back', n: -8 } }))
})

test('one from \'earliest\' opened after the cut is taken as expired by the walk of a SUB sent again alone', () => {
  const start = { kind: 'earliest' } as const
  green('sent again from the cut\'s place, below a later now', expired({ start, deep: true, read: 5, again: 9, opened: 150 }))
  red('not sent again', expired({ start, deep: true, read: 5, opened: 150 }))
  red('a place read below the cut\'s', expired({ start, read: 4, opened: 150 }))
})

test('below a row, one from \'earliest\' past a cut folds from its first SNAP\'s row where now was the cut\'s place, else from none', () => {
  // The row removed at 6, the first record the cut kept: an entry only to a reader that knew a value before it.
  const removed = foldOf(records.map((r) => r.seq === 6 ? { ...r, path: [], value: undefined } : r))
  const done = (placed: number, seqs: readonly number[]): Read => ({
    ...expired({ start: { kind: 'earliest' }, deep: true, opened: 150 }), state: 'done', placed,
    got: seqs.map((seq) => ({ slot: SLOT, seq, row: 'b', value: seq === 6 ? undefined : seq })),
  })
  assert.doesNotThrow(() => judge(done(5, [6, 7, 8]), CUT, removed), 'now at the cut\'s place')
  assert.doesNotThrow(() => judge(done(9, [7, 8]), CUT, removed), 'a later now')
  assert.throws(() => judge(done(5, [7, 8]), CUT, removed), /entry 0 is slot/, 'the remove missed')
  assert.throws(() => judge(done(9, [6, 7, 8]), CUT, removed), /entry 0 is slot/, 'an entry for a value it never knew')
})

test('one whose part starts or ends at now is red where now is older than a write its client was told of before it opened', () => {
  const wrote = (answered: number): WriteOp => ({
    process: 0, resource: 'orders', row: 'b', slot: SLOT, value: 1, guard: null, stream: 1n, number: 1n, invoked: 0, answered, reactions: 1,
    answer: { done: true, version: { epoch: 0, seq: 9 }, text: '0-9' },
  })
  const read = (start: Read['start'], end: Read['end'], at: number, root = false): Read => {
    const now: SlotAt | GroupAt = root ? { group: 0, epoch: 0, index: at, count: 0 } : { slot: SLOT, at: { epoch: 0, seq: at } }
    return {
      ...expired({ start, root }), state: 'open', end, now: new Map([[0, 'slot' in now ? now : [now]]]),
      reader: { parts: [{ group: 0, now }] } as unknown as Read['reader'],
    }
  }
  const old = /log-exact.*now at slot/
  const told = (r: Read, w: WriteOp): void => logExact([r], fold, [], [w], () => true)
  for (const root of [false, true]) {
    const at = (start: Read['start'], end: Read['end'], now: number): Read => read(start, end, now, root)
    assert.throws(() => told(at({ kind: 'latest' }, { kind: 'none' }, 8), wrote(9)), old, 'its start')
    assert.throws(() => told(at({ kind: 'earliest' }, { kind: 'latest' }, 8), wrote(9)), old, 'its end')
    assert.doesNotThrow(() => told(at({ kind: 'latest' }, { kind: 'none' }, 9), wrote(9)), 'now at the write')
    assert.doesNotThrow(() => told(at({ kind: 'latest' }, { kind: 'none' }, 8), wrote(10)), 'told as it opened')
    assert.doesNotThrow(() => told(at({ kind: 'earliest' }, { kind: 'none' }, 8), wrote(9)), 'neither side at now')
  }
})

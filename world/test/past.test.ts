// The pasts of `past` by hand (past.ts; spec/PAST.md 3): `past-exact` green on what the pasts of a
// small log give, and red on each fault.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { slotOfText } from '../../client/src/codec/slot.ts'
import { cursorText } from '../../client/src/positions.ts'
import { versionText } from '../../client/src/codec/version.ts'
import { Fold, type Rec } from '../log.ts'
import { MonitorRed } from '../monitor.ts'
import { type Asked, pastExact } from '../past.ts'

const ROOM = 'j0', V = (seq: number): string => versionText(0, seq)
/** A batch's records: each its row, its path and its value, `undefined` for a remove, or a refusal. */
type Line = readonly [row: string, path: readonly string[], value: unknown] | 'refused'
const BATCHES: readonly (readonly Line[])[] = [
  [['a', [], { n: 1 }]],
  [['b', [], 2], ['a', ['n'], 3]],
  ['refused'],
  [['a', [], undefined]],
  [['a', [], { n: 3 }], ['a', ['n'], 3]],
]
const fold = new Fold([{
  resource: 'rooms', group: 0, times: [], indexes: [],
  records: BATCHES.flatMap((lines, batch) => lines.map((l, nth) => ({ l, batch, nth }))).map(({ l, batch, nth }, at): Rec => ({
    group: 0, at, batch, index: batch + 1, nth, time: 10 * (batch + 1), slot: slotOfText(ROOM), seq: at + 1, stream: 7n, number: at + 1, record: {} as Rec['record'],
    ...(l === 'refused' ? { kind: 'outcome', row: null, rows: [], path: [], value: undefined, refusal: 5 } : { kind: 'change', row: `${ROOM}/${l[0]}`, rows: [ROOM, l[0]], path: l[1], value: l[2], refusal: null }),
  })),
}])

const C = (seq: number): string => cursorText(new Uint8Array(16).fill(1), 1, { slot: slotOfText(ROOM), at: { epoch: 0, seq } })
const at = (value: unknown, seq: number | undefined, place: number): { value: unknown, version: string | undefined, cursor: string } => ({ value, version: seq === undefined ? undefined : V(seq), cursor: C(place) })
type Got = NonNullable<Asked['got']>
type Step = Got['walk'][number]
const step = (value: unknown, seq: number, batch: number, recs: number, ...diff: [key: string, prev: unknown, row: unknown][]): Step =>
  ({ value, version: V(seq), cursor: C(seq), time: 10 * (batch + 1), recs, diff: diff.map(([key, prev, row]) => ({ key, prev, row })) })
const M = (rows: object): unknown => new Map(Object.entries(rows))
const asked = (o: Partial<Asked> & { got: Got }): Asked => ({ process: 3, resource: 'rooms', part: ROOM, row: null, path: [], from: { is: 'latest' }, to: null, floor: 0, ...o })
const green = (a: Asked): void => { pastExact(new Map([['rooms', fold]]), [a], 1, {}) }
const red = (re: RegExp, a: Asked): void => {
  assert.throws(() => { green(a) }, (e: unknown) => e instanceof MonitorRed && e.message.startsWith('monitor: past-exact:') && re.test(e.message), String(re))
}

const AFTER = [undefined, M({ a: { n: 1 } }), M({ a: { n: 3 }, b: 2 }), M({ b: 2 }), M({ a: { n: 3 }, b: 2 })]
const WALK: readonly Step[] = [
  step(AFTER[1], 1, 0, 1, ['a', undefined, { n: 1 }]),
  step(AFTER[2], 3, 1, 2, ['b', undefined, 2], ['a', { n: 1 }, { n: 3 }]),
  step(AFTER[3], 5, 3, 1, ['a', { n: 3 }, undefined]),
  step(AFTER[4], 7, 4, 2, ['a', undefined, { n: 3 }]),
]
/** A room's past from version 2, in the commit of two writes, to now. */
const room = asked({ from: { is: 'version', text: V(2) }, to: { is: 'latest' }, got: { at: at(AFTER[2], 3, 3), walk: WALK.slice(1), back: [at(AFTER[1], 1, 1), at(undefined, undefined, 0)], past: false } })
const got = (a: Asked, o: Partial<Got>): Asked => ({ ...a, got: { ...a.got as Got, ...o } })

test('past-exact: a room from a version reads after its whole commit, walks from it, and steps back to the log\'s start', () => {
  green(room)
  red(/its value is/, got(room, { at: at(AFTER[1], 1, 1) }))
  red(/is of version 2/, got(room, { at: at(AFTER[2], 2, 3) }))
  red(/its cursor at/, got(room, { at: at(AFTER[2], 3, 2) }))
  red(/walks 2 commits, where the log has 3/, got(room, { walk: WALK.slice(2) }))
  red(/commit 2 of its walk did/, got(room, { walk: [WALK[1] as Step, { ...WALK[2] as Step, diff: [{ key: 'a', prev: { n: 1 }, row: undefined }] }, WALK[3] as Step] }))
  red(/commit 1 of its walk holds 1 records/, got(room, { walk: [{ ...WALK[1] as Step, recs: 1 }, ...WALK.slice(2)] }))
  red(/steps back 1 times, where the log has 2/, got(room, { back: [at(AFTER[1], 1, 1)] }))
  red(/steps on past its end/, got(room, { past: true }))
})

test('past-exact: some now must fit all of it, and none is older than what the client was told', () => {
  const now = (n: number, seq: number, back: Got['back']): Asked => asked({ got: { at: at(AFTER[n], seq, seq), walk: [], back, past: false } })
  const old = now(3, 5, [at(AFTER[2], 3, 3), at(AFTER[1], 1, 1), at(undefined, undefined, 0)])
  green(old)
  green({ ...old, floor: 5 })
  red(/told of sequence 6 before it/, { ...old, floor: 6 })
  // Two reads of one past that no one now gives.
  red(/its value is|steps back/, now(3, 5, [at(AFTER[3], 3, 3), at(AFTER[1], 1, 1), at(undefined, undefined, 0)]))
})

test('past-exact: a row of a room steps back to the commit that set or removed it whole, whose own change is not known; a time is between two commits', () => {
  // Between the remove and the set after it: the remove is the last whole one before.
  const row = asked({ row: 'a', from: { is: 'time', ms: 45 }, got: { at: at(undefined, 5, 5), walk: [], back: [], past: false } })
  green(row)
  red(/steps back 1 times, where the log has 0/, got(row, { back: [at({ n: 3 }, 3, 3)] }))
  // From the set's own version the remove is the nearest before it.
  green({ ...row, from: { is: 'version', text: V(6) }, got: { at: at({ n: 3 }, 7, 7), walk: [step({ n: 3 }, 7, 4, 2, ['a', undefined, { n: 3 }])], back: [at(undefined, 5, 5)], past: false } })
})

test('past-exact: a field counts the commits that gave it a change: two back from now is before the remove, and the same value set again is a change', () => {
  const field = asked({ row: 'a', path: ['n'], from: { is: 'back', n: 2 }, to: { is: 'latest' }, got: {
    at: at(3, 3, 4), past: false, back: [at(1, 1, 1)],
    walk: [step(undefined, 5, 3, 1, ['a', { n: 3 }, undefined]), step(3, 7, 4, 2, ['a', undefined, { n: 3 }])],
  } })
  green(field)
  red(/walks 2 commits, where the log has 3/, { ...field, from: { is: 'back', n: 3 } })
})

test('past-exact: the version of a row never written is the log\'s start, a cursor the place after its commit, and no answer is red', () => {
  const none = asked({ from: { is: 'version', text: V(0) }, got: { at: at(undefined, undefined, 0), walk: [], back: [], past: false } })
  green(none)
  green({ ...none, from: { is: 'earliest' } })
  green({ ...none, from: { is: 'cursor', text: C(1) }, to: { is: 'version', text: V(3) }, got: { at: at(AFTER[1], 1, 1), walk: [WALK[1] as Step], back: [at(undefined, undefined, 0)], past: false } })
  red(/no answer/, { ...none, got: null })
})

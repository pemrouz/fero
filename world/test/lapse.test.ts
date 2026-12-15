// The lapse's monitors (`lapse.ts`) on hand-made logs: green on a lapse as it should go, and each
// check red on its fault (server/DESIGN.md 2.12, as built at S5b2, item 10).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { type GroupLog, type Rec } from '../log.ts'
import { type History, type WriteOp } from '../history.ts'
import { LAPSED, LapseRed, checkLapse } from '../lapse.ts'

const S = 0x1234n
const ROW = S.toString(16).padStart(16, '0')

type Part = Partial<Rec> & Pick<Rec, 'kind'>
const log = (resource: string, group: number, parts: readonly Part[]): GroupLog => ({
  resource,
  group,
  times: [],
  records: parts.map((p, at) => ({ group, at, batch: at, time: 0, slot: 1, seq: at, stream: null, number: null, row: null, value: undefined, refusal: null, record: undefined as never, ...p })),
})

const lease = (time: number, value: unknown): Part => ({ kind: 'change', row: ROW, value, time })
const end = (time: number): Part => ({ kind: 'outcome', stream: S, number: 2, row: 'a', refusal: LAPSED, time })
const write = (number: number): Part => ({ kind: 'change', stream: S, number, row: 'a', value: 1, time: 5 })
const told = (number: bigint): WriteOp => ({ process: 0, resource: 'orders', row: 'a', slot: 1, value: 1, guard: null, stream: S, number, invoked: 0, answer: { done: false, code: 'lapsed', outcome: 'refused' }, answered: 1, reactions: 1 })
const history = (writes: WriteOp[]): History => ({ writes }) as unknown as History

const red = (f: () => unknown, re: RegExp): void => {
  assert.throws(f, (e: unknown) => e instanceof LapseRed && re.test(e.message))
}

test('a lapse as it should go is green, and counted', () => {
  const sessions = [log('#sessions', 0, [lease(1, { at: 1 }), lease(10, undefined)])]
  const logs = [log('orders', 0, [write(1), end(10)])]
  assert.deepEqual(checkLapse(sessions, logs, history([told(2n)]), S), { removed: 1, ended: 1, told: 1 })
})

test('lapse-writer: a lease removed twice, or written after its remove, is red', () => {
  red(() => checkLapse([log('#sessions', 0, [lease(10, undefined), lease(11, undefined)])], [], history([]), null), /removed twice/)
  red(() => checkLapse([log('#sessions', 0, [lease(10, undefined), lease(11, { at: 2 })])], [], history([]), null), /written after its remove/)
})

test('lapse-writer: the stopped session never removed is red', () => {
  red(() => checkLapse([log('#sessions', 0, [lease(1, { at: 1 })])], [], history([]), S), /never removed/)
})

test('after-lapse: a record or a second end after an end is red', () => {
  const sessions = [log('#sessions', 0, [lease(10, undefined)])]
  red(() => checkLapse(sessions, [log('orders', 0, [end(10), write(3)])], history([]), null), /has a record after its end/)
  red(() => checkLapse(sessions, [log('orders', 0, [end(10), end(11)])], history([]), null), /has a second end after its end/)
})

test('after-lapse: an end with no remove, or before it, is red', () => {
  red(() => checkLapse([], [log('orders', 0, [end(10)])], history([]), null), /never removed/)
  red(() => checkLapse([log('#sessions', 0, [lease(10, undefined)])], [log('orders', 0, [end(9)])], history([]), null), /before its lease's remove/)
})

test('after-lapse: a write told lapsed that landed, or with no end in its group, is red', () => {
  const sessions = [log('#sessions', 0, [lease(10, undefined)])]
  red(() => checkLapse(sessions, [log('orders', 0, [write(2), end(10)])], history([told(2n)]), null), /told lapsed and is record 0/)
  red(() => checkLapse(sessions, [log('orders', 0, [write(1)])], history([told(2n)]), null), /holds no end of session/)
})

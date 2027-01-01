// The lapse's monitors (`lapse.ts`) on hand-made logs: green on a lapse as it should go, and each
// check red on its fault (server/DESIGN.md 2.12).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { type GroupLog, type Rec } from '../log.ts'
import { type History, type WriteOp } from '../history.ts'
import { LAPSED, LapseRed, checkLapse, checkLease } from '../lapse.ts'
import { Watch, leaseTripKey } from '../watch.ts'
import { START_MS } from '../wasm.ts'
import { Writer } from '../../client/src/codec/num.ts'
import { beginFrame, sealFrame } from '../../client/src/codec/frame.ts'
import { putAsk } from '../../client/src/codec/ask.ts'
import { putAnswer } from '../../client/test/server-half.ts'

const S = 0x1234n
const ROW = S.toString(16).padStart(16, '0')

type Part = Partial<Rec> & Pick<Rec, 'kind'>
const log = (resource: string, group: number, parts: readonly Part[]): GroupLog => ({
  resource,
  group,
  times: [],
  indexes: [],
  records: parts.map((p, at) => ({ group, at, batch: at, index: at + 1, nth: 0, time: 0, slot: 1, seq: at, stream: null, number: null, row: null, rows: [], path: [], value: undefined, refusal: null, record: undefined as never, ...p })),
})

const lease = (time: number, value: unknown): Part => ({ kind: 'change', row: ROW, value, time })
const end = (time: number): Part => ({ kind: 'outcome', stream: S, number: 2, row: 'a', refusal: LAPSED, time })
const write = (number: number): Part => ({ kind: 'change', stream: S, number, row: 'a', value: 1, time: 5 })
const told = (number: bigint): WriteOp => ({ process: 0, resource: 'orders', row: 'a', slot: 1, value: 1, guard: null, stream: S, number, invoked: 0, answer: { done: false, code: 'lapsed', outcome: 'refused' }, answered: 1, reactions: 1 })
const history = (writes: WriteOp[]): History => ({ writes, calls: [] }) as unknown as History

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

// M-lease (client DESIGN 5.1): the lease row written at tick 100 (number 1) and removed at tick
// 1,700, with `session.ms` 1,500 and a span of 500.
const at = (tick: number): number => START_MS + tick
const leaseLog = (): GroupLog[] => [log('#sessions', 0, [{ ...lease(at(100), { at: 1 }), stream: S, number: 1 }, lease(at(1700), undefined)])]

/** A watch that saw lease write 1 made at 90, the client taking `code` at `answered`, and writes made at `made`. */
const watch = (code: number | null, answered: number, made: number[] = []): Watch => {
  const w = new Watch(4, () => 0)
  w.leases.set(leaseTripKey(S, 1), { stream: S, number: 1, at: 90, last: '0/1', taken: code === null ? null : { code, at: answered } })
  w.leasesMade.set(leaseTripKey(S, 1), { stream: S, at: 90 })
  made.forEach((m, k) => w.leasesMade.set(leaseTripKey(S, k + 2), { stream: S, at: m }))
  return w
}

test('M-lease: a lapse with a renew made in time, or an answer too late or not done, is green', () => {
  assert.deepEqual(checkLease(leaseLog(), [watch(0, 120, [700])], history([]), null, 1500), { lapsed: 1, stopped: 0, renewed: 1, answered: 0, conflicts: 0 })
  assert.deepEqual(checkLease(leaseLog(), [watch(0, 1100)], history([]), null, 1500), { lapsed: 1, stopped: 0, renewed: 0, answered: 1, conflicts: 0 })
  assert.deepEqual(checkLease(leaseLog(), [watch(91, 200)], history([]), null, 1500), { lapsed: 1, stopped: 0, renewed: 0, answered: 1, conflicts: 0 })
  assert.deepEqual(checkLease(leaseLog(), [watch(null, 0)], history([]), null, 1500), { lapsed: 1, stopped: 0, renewed: 0, answered: 1, conflicts: 0 })
  assert.deepEqual(checkLease(leaseLog(), [watch(0, 120)], history([]), S, 1500), { lapsed: 1, stopped: 1, renewed: 0, answered: 0, conflicts: 0 })
})

test('M-lease: a session told it is gone needs a new one registered at the tick of the first word', () => {
  const at = (tick: number): Watch => {
    const w = watch(50, 120)
    w.leasesMade.set(leaseTripKey(S + 1n, 1), { stream: S + 1n, at: tick })
    return w
  }
  // A renew's `conflict` at 120 is the first word, then a write's `lapsed` at 1 is.
  assert.equal(checkLease(leaseLog(), [at(120)], history([]), S, 1500).conflicts, 1)
  red(() => checkLease(leaseLog(), [watch(50, 120)], history([]), S, 1500), /told conflict at 120, and no new session's register was made then/)
  red(() => checkLease(leaseLog(), [at(121)], history([]), S, 1500), /no new session's register/)
  assert.equal(checkLease(leaseLog(), [at(1)], history([told(2n)]), S, 1500).conflicts, 1)
  red(() => checkLease(leaseLog(), [at(120)], history([told(2n)]), S, 1500), /write to orders\/a was told lapsed at 1, and no new session's register was made then/)
  // So is an ask's the history does not hold: a judged write's, a room's call's.
  const others = [{ stream: S, at: 1, what: 'call of fill' }]
  assert.equal(checkLease(leaseLog(), [at(1)], history([]), S, 1500, others).conflicts, 1)
  red(() => checkLease(leaseLog(), [at(120)], history([]), S, 1500, others), /call of fill was told lapsed at 1, and no new session's register was made then/)
})

/** A frame of one message. */
const frameOf = (put: (w: Writer) => void): Uint8Array => {
  const w = new Writer(256)
  beginFrame(w)
  put(w)
  sealFrame(w)
  return w.copy()
}
/** Lease write 1 of session S, a copy as ask `n`. */
const askFrame = (n: number): Uint8Array => frameOf((w) => putAsk(w, {
  ask: n, kind: 'write', resource: new Uint8Array(16), check: null, numbers: { stream: S, number: 1, floor: 0, before: 0 }, copy: n - 1, callId: n, timeLeft: 5000, stage: 0,
  rows: [], path: [], item: { kind: 'write', write: { change: { type: 'update', rows: [ROW], path: [], at: null, value: 0 }, guard: { kind: 'none' } } }, call: null,
}))
const answerFrame = (n: number, code: number): Uint8Array => frameOf((w) => putAnswer(w, {
  ask: n, stage: 0, code, version: null, skipped: false, retryAfter: code === 140 ? 10 : null, where: null, current: null, reason: null, result: null, check: null, home: null,
}))

test('M-lease: the watch takes the first answer to the latest copy that ends a write', () => {
  let now = 10
  const ww = new Watch(4, () => now)
  // Copy 1 on link 0 (ask 1) told no-leader, then copy 2 on link 0 (ask 2) told done at 40;
  // a late answer to copy 1 is not what the client took.
  const ask = (n: number): void => { ww.sent(0, askFrame(n)) }
  ask(1)
  now = 15
  ww.handed(0, answerFrame(1, 140))
  now = 20
  ask(2)
  now = 30
  ww.handed(0, answerFrame(1, 0))
  now = 40
  ww.handed(0, answerFrame(2, 0))
  assert.equal(ww.fault, null)
  assert.deepEqual(ww.leases.get(leaseTripKey(S, 1))?.taken, { code: 0, at: 40 })
})

test('M-lease: a lapse with no renew made after a prompt done is red', () => {
  red(() => checkLease(leaseLog(), [watch(0, 120)], history([]), null, 1500), /M-lease: session 0000000000001234 lapsed at 1700 with no lease write made after its last at 100/)
  // A renew made before the last write, or past the lease's end, is no renew in time.
  red(() => checkLease(leaseLog(), [watch(0, 120, [95, 1601])], history([]), null, 1500), /M-lease/)
  // The edge: a done at W + span x 2 less one leaves the client its renew.
  red(() => checkLease(leaseLog(), [watch(0, 1099)], history([]), null, 1500), /M-lease/)
})

test('M-lease: a last lease write the watch never saw is red', () => {
  const w = watch(0, 120)
  w.leases.clear()
  red(() => checkLease(leaseLog(), [w], history([]), null, 1500), /never seen sent/)
})

// `judge`'s plain model and its two monitors (judge.ts; spec/SURFACE.md 5.1) by hand: the model
// against the page's picks (5.6, 5.8, 5.9, 5.13), and each monitor green on a log as it should be
// and red on each fault.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { type Judged, type JudgeCounts, type Row, type Took, type Want, judgedHold, took } from '../judge.ts'
import { Fold, type Rec } from '../log.ts'
import { MonitorRed } from '../monitor.ts'
import { Ack } from '../../client/src/handle.ts'
import { Writer } from '../../client/src/codec/num.ts'
import { slotOfText } from '../../client/src/codec/slot.ts'
import { versionText } from '../../client/src/codec/version.ts'

const row = (value: unknown, more: Partial<Row> = {}): Row => ({ value, seq: 3, end: null, length: null, ...more })
const want = (verb: Want['verb'], path: readonly string[] = [], more: Partial<Want> = {}): Want => ({ row: '', verb, path, ...more })
/** What the model makes of a write to a plain row. */
const tookOf = (r: Row, w: Want): Took => took(new Map([['', r]]), w, 1_000)

test('the model: what is missing, what does not fit, and the ops\' own values', () => {
  const says = (r: Row, w: Want): unknown => {
    const got = tookOf(r, w)
    if ('no' in got) return got.no
    const left = got.left.has('') ? got.left.get('') : r.value
    return got.result === undefined ? left : [left, got.result]
  }
  const none = row(undefined)
  assert.equal(says(none, want('set', ['n'], { x: 1, cond: { version: versionText(0, 9) } })), 'absent-row', 'before any guard')
  assert.equal(says(row({}), want('set', ['gone', 'n'], { x: 1 })), 'absent-path')
  assert.equal(says(row({ t: 'a' }), want('set', ['t', 'n'], { x: 1 })), 'bad-shape')
  assert.deepEqual(says(row({}), want('remove', ['gone', 'n'])), {})
  assert.equal(says(none, want('remove')), undefined)
  assert.deepEqual(says(none, want('incr', [], { x: 2 })), [2, 2], 'an op starts from nothing')
  assert.deepEqual(says(row({ n: 3 }), want('incr', ['n'], { x: 2, max: 5 })), [{ n: 5 }, 5])
  assert.equal(says(row({ n: 3 }), want('incr', ['n'], { x: 2, max: 4 })), 'conflict')
  assert.equal(says(row({ t: 'a' }), want('max', ['t'], { x: 2 })), 'conflict')
  assert.deepEqual(says(row({ n: 3 }), want('min', ['n'], { x: 2 })), [{ n: 2 }, 2])
  assert.deepEqual(says(row({}), want('now', ['n'], { x: 5 })), [{ n: 1_005 }, 1_005])
  assert.deepEqual(says(row({ list: [1] }), want('push', ['list'], { x: [2, 3] })), [{ list: [1, 2, 3] }, 3])
  assert.deepEqual(says(row({ n: 1, t: 'a' }), want('merge', [], { x: { n: 2 } })), { n: 2, t: 'a' })
  assert.equal(says(row(4), want('merge', [], { x: { n: 2 } })), 'conflict')
  assert.equal(says(row(4), want('touch')), 'bad-arg', 'a touch with no ttl, of a row that has none')
})

test('the model: each guard passes and fails', () => {
  const passes = (r: Row, path: readonly string[], cond: Want['cond']): boolean => !('no' in tookOf(r, want('remove', path, { cond: cond as NonNullable<Want['cond']> })))
  const r = row({ n: 1 }, { end: 900 })
  assert.deepEqual([passes(r, [], { version: versionText(0, 3) }), passes(r, [], { version: versionText(0, 2) })], [true, false])
  assert.deepEqual([passes(r, ['t'], { absent: true }), passes(r, ['n'], { absent: true })], [true, false])
  assert.deepEqual([passes(r, ['n'], { present: true }), passes(r, ['t'], { present: true })], [true, false])
  assert.deepEqual([passes(r, [], { equals: { n: 1 } }), passes(r, ['n'], { equals: 2 })], [true, false])
  assert.deepEqual([passes(r, [], { expired: true }), passes(row(1, { end: 1_000 }), [], { expired: true }), passes(row(undefined), [], { expired: true })], [true, false, true])
})

const J = 'j0'
/** A write's record: its number, its batch, its path and value, and its end with the length it came from. */
interface Line { readonly n: number, readonly batch?: number, readonly path?: string[], readonly value?: unknown, readonly end?: [number, number], readonly reason?: 'ttl', readonly refusal?: number }
const TIMES = [10, 20, 30, 40, 50, 60]
const foldOf = (...lines: Line[]): Fold => {
  const records = lines.map((l, at): Rec => {
    const batch = l.batch ?? at
    const w = new Writer()
    if (l.end !== undefined) for (const x of l.end) w.varint(x)
    const record = { seq: at + 1, more: new Uint8Array(l.end === undefined ? [] : [1]), tail: w.copy(), ...(l.reason === undefined ? {} : { reason: l.reason }) } as unknown as Rec['record']
    return {
      group: 0, at, batch, index: batch + 1, nth: 0, time: TIMES[batch] as number, slot: slotOfText(J), seq: at + 1, kind: l.refusal === undefined ? 'change' : 'outcome',
      stream: l.reason === undefined ? 7n : 0n, number: l.n, row: J, rows: [J], value: l.value, path: l.path ?? [], refusal: l.refusal ?? null, record,
    }
  })
  return new Fold([{ resource: 'orders', group: 0, records, times: TIMES, indexes: TIMES.map((_, k) => k + 1) }])
}
const done = (seq: number, value?: unknown): Ack => new Ack([J], versionText(0, seq), false, null, value === undefined ? null : { value })
const ask = (n: number, wants: Want | Want[], answer: Judged['answer'], floor = 0): Judged => ({ process: 3, part: J, wants: [wants].flat(), stream: 7n, number: BigInt(n), invoked: 1, floor: floor === 0 ? null : { epoch: 0, seq: floor }, answered: 2, again: false, answer })
const no = (code: string, seq?: number): Judged['answer'] => ({ code, outcome: 'refused', current: seq === undefined ? undefined : versionText(0, seq) })
const holds = (fold: Fold, ...asks: Judged[]): JudgeCounts => {
  const counts: JudgeCounts = {}
  judgedHold(fold, asks, counts)
  return counts
}
const red = (monitor: string, re: RegExp, fold: Fold, ...asks: Judged[]): void => {
  assert.throws(() => holds(fold, ...asks), (e: unknown) => e instanceof MonitorRed && e.message.startsWith(`monitor: ${monitor}:`) && re.test(e.message), String(re))
}

const SET = want('set', [], { x: { n: 1 } }), INCR = want('incr', ['n'], { x: 2 })
const two = [{ n: 1, value: { n: 1 } }, { n: 2, path: ['n'], value: 3 }]

test('log-end: a log as the model has it is green, and what was told of it', () => {
  assert.deepEqual(holds(foldOf(...two), ask(1, SET, { acks: [done(1)] }), ask(2, INCR, { acks: [done(2, 3)] })), { 'set taken': 1, 'incr taken': 1 })
  const batch = foldOf({ n: 1, batch: 0, value: { n: 1 } }, { n: 1, batch: 0, path: ['n'], value: 3 })
  assert.equal(holds(batch, ask(1, [SET, INCR], { acks: [done(1), done(2, 3)] }))['batches taken'], 1)
  assert.equal(holds(foldOf(...two), ask(1, SET, { acks: [done(1)] }), ask(2, INCR, { code: 'timeout', outcome: 'unknown', current: undefined }))['incr taken'], 1, 'one told unknown may have landed')
})

test('log-end: each fault is red', () => {
  const [set, incr] = [ask(1, SET, { acks: [done(1)] }), ask(2, INCR, { acks: [done(2, 3)] })]
  red('log-end', /which no client made/, foldOf(...two), set)
  red('log-end', /made .*"value":3.* where the model makes .*"value":4/, foldOf(...two), set, ask(2, want('incr', ['n'], { x: 3 }), incr.answer))
  red('log-end', /taken, where the model refuses item 1 conflict/, foldOf(...two), set, ask(2, { ...INCR, cond: { absent: true } }, incr.answer))
  red('log-end', /told item 1 gave 4, where the model gives 3/, foldOf(...two), set, ask(2, INCR, { acks: [done(2, 4)] }))
  red('log-end', /told item 1 is at/, foldOf(...two), set, ask(2, INCR, { acks: [done(1, 3)] }))
  red('log-end', /was told refused, conflict/, foldOf(...two), set, ask(2, INCR, no('conflict')))
  red('log-end', /told done, and the log does not hold it/, foldOf(two[0] as Line), set, incr)
  red('log-end', /lands again/, foldOf(two[0] as Line, { n: 1, value: { n: 1 } }), set)
  red('log-end', /too few for item 2/, foldOf(two[0] as Line), ask(1, [SET, INCR], { acks: [done(1), done(2, 3)] }))
  red('log-end', /had no answer after the heal/, foldOf(two[0] as Line), ask(1, SET, null))
})

test('log-end: a refusal is the model\'s, on the row its answer names or on one since the last version told', () => {
  const [set, incr] = [ask(1, SET, { acks: [done(1)] }), ask(2, INCR, { acks: [done(2, 3)] })]
  const guarded = { ...INCR, cond: { equals: 1 } }
  assert.equal(holds(foldOf(...two), set, incr, ask(3, guarded, no('conflict', 2)))['equals failed'], 1)
  red('log-end', /was told conflict at sequence 1, which the model gives on no row there/, foldOf(...two), set, incr, ask(3, guarded, no('conflict', 1)))
  assert.equal(holds(foldOf(...two), set, incr, ask(3, INCR, no('absent-row')))['absent-row'], 1, 'before the first write there is none')
  red('log-end', /absent-row, which the model gives on no row since sequence 1/, foldOf(...two), set, incr, ask(3, INCR, no('absent-row'), 1))
})

test('ttl: an end is its length after the writer time, and a row goes past it, not before and not later', () => {
  const lived = (...more: Line[]): Fold => foldOf({ n: 1, batch: 1, value: { n: 1 }, end: [33, 15] }, ...more)
  const set = ask(1, { ...SET, ttl: 15 }, { acks: [done(1)] })
  assert.equal(holds(lived({ n: 2, batch: 3, reason: 'ttl' }), set)['expired'], 1, 'judged at 18, in the batch of 20 after the one of 10')
  red('ttl', /whose end is 33, is there after batch 3/, lived(), set)
  red('ttl', /fero removed it at 30, its end 33/, lived({ n: 2, batch: 2, reason: 'ttl' }), set)
  red('ttl', /judged at 23/, foldOf({ n: 1, batch: 1, value: { n: 1 }, end: [38, 15] }), set)
  red('ttl', /judged at 9/, foldOf({ n: 1, batch: 1, value: { n: 1 }, end: [24, 15] }), set)
  red('log-end', /"length":15/, foldOf({ n: 1, batch: 1, value: { n: 1 } }), set)
})

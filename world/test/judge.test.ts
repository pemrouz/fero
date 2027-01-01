// `judge`'s plain model and its three monitors (judge.ts; spec/SURFACE.md 5.1) by hand: the model
// against the page's picks (5.6, 5.8, 5.9, 5.13, 5.16, 5.17), and each monitor green on a log as it should be
// and red on each fault.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { type Judged, type JudgeCounts, type Row, type Took, type Want, judgedHold, took } from '../judge.ts'
import type { Lease } from '../lapse.ts'
import { Fold, type Rec } from '../log.ts'
import { MonitorRed } from '../monitor.ts'
import { Ack } from '../../client/src/handle.ts'
import { Writer } from '../../client/src/codec/num.ts'
import { MORE_LOCK, MORE_TIE, MORE_EXPIRY } from '../../client/src/codec/record.ts'
import { slotOfText } from '../../client/src/codec/slot.ts'
import { putText } from '../../client/src/codec/text.ts'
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

const under = (name: string, token: number): NonNullable<Want['cond']> => ({ lock: { name, token: versionText(0, token) } })

test('the model: a lock is under its fence or not, before all else, and a touch keeps a tie of its own session alone', () => {
  const at = (w: Want, fences: [string, number][]): Took => took(new Map([['', row(undefined)]]), w, 1_000, 7n, new Map(fences))
  assert.deepEqual(at(want('touch', [], { cond: under('a', 4) }), [['a', 5]]), { no: 'fenced' }, 'before the row that is not there')
  assert.deepEqual(at(want('touch', [], { cond: under('a', 5) }), [['a', 5], ['b', 9]]), { no: 'absent-row' }, 'an equal token passes, and each name has its own fence')
  const touched = (by: bigint): unknown => { const got = took(new Map([['', row(1, { length: 20, tie: 7n })]]), want('touch'), 1_000, by); return 'no' in got ? got.no : got.made }
  const made = { row: '', path: [], value: 1, length: 20 }
  assert.deepEqual([touched(7n), touched(8n)], [[{ ...made, tied: true }], [made]])
})

const J = 'j0'
/** A write's record: its number, its batch, its path and value, its end with the length it came from, whether it ties the row, and the lock it was under. */
interface Line { readonly n: number, readonly batch?: number, readonly path?: string[], readonly value?: unknown, readonly end?: [number, number], readonly tied?: true, readonly lock?: [string, number], readonly reason?: 'ttl' | 'session', readonly refusal?: number }
const TIMES = [10, 20, 30, 40, 50, 60]
const foldOf = (...lines: Line[]): Fold => {
  const records = lines.map((l, at): Rec => {
    const batch = l.batch ?? at
    const w = new Writer()
    if (l.end !== undefined) for (const x of l.end) w.varint(x)
    if (l.lock !== undefined) { putText(w, l.lock[0]); w.varint(0); w.varint(l.lock[1]) }
    const more = (l.end === undefined ? 0 : MORE_EXPIRY) | (l.tied === undefined ? 0 : MORE_TIE) | (l.lock === undefined ? 0 : MORE_LOCK)
    const record = { seq: at + 1, more: new Uint8Array(more === 0 ? [] : [more]), tail: w.copy(), ...(l.reason === undefined ? {} : { reason: l.reason }) } as unknown as Rec['record']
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
const holdsOf = (leases: ReadonlyMap<bigint, Lease>, fold: Fold, ...asks: Judged[]): JudgeCounts => {
  const counts: JudgeCounts = {}
  judgedHold(fold, asks, counts, leases)
  return counts
}
const holds = (fold: Fold, ...asks: Judged[]): JudgeCounts => holdsOf(new Map(), fold, ...asks)
const red = (monitor: string, re: RegExp, fold: Fold, ...asks: Judged[]): void => redOf(new Map(), monitor, re, fold, ...asks)
const redOf = (leases: ReadonlyMap<bigint, Lease>, monitor: string, re: RegExp, fold: Fold, ...asks: Judged[]): void => {
  assert.throws(() => holdsOf(leases, fold, ...asks), (e: unknown) => e instanceof MonitorRed && e.message.startsWith(`monitor: ${monitor}:`) && re.test(e.message), String(re))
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

test('ttl: a batch is judged at what its own `now` says, and not at a time another of its items kept', () => {
  const now = want('now', ['t'], { x: 4 })
  const [first, batch] = [ask(1, now, null), ask(2, [want('push', ['l'], { x: [1, 2] }), want('max', ['t'], { x: 1 }), now], null)]
  const fold = foldOf({ n: 0, value: { l: [] } }, { n: 1, batch: 1, path: ['t'], value: 21 }, { n: 2, batch: 3, path: ['l', '0'], value: 1 }, { n: 2, batch: 3, path: ['l', '1'], value: 2 }, { n: 2, batch: 3, path: ['t'], value: 21 }, { n: 2, batch: 3, path: ['t'], value: 42 })
  const unknown = { code: 'timeout', outcome: 'unknown', current: undefined } as const
  const made = ask(0, want('set', [], { x: { l: [] } }), unknown)
  // The first was judged at 17, its batch of 20; the batch at 38, after the one of 30.
  assert.equal(holds(fold, made, { ...first, answer: unknown }, { ...batch, answer: unknown })['batches taken'], 1)
  // The very first batch may have been judged at any time up to its own, 0 too, so nothing but the place tells which record it is.
  const begun = foldOf({ n: 1, batch: 0, value: [0] }, { n: 1, batch: 0, value: 7 })
  assert.equal(holds(begun, ask(1, [want('push', [], { x: [0] }), want('now', [], { x: 0 })], unknown))['batches taken'], 1)
})

test('log-end: a write under a lock carries it, and goes by the highest token taken before it', () => {
  const held = { ...SET, cond: under('a', 5) }, late = { ...INCR, cond: under('a', 4) }
  const first: Line = { n: 1, value: { n: 1 }, lock: ['a', 5] }
  const set = ask(1, held, { acks: [done(1)] })
  const counts = holds(foldOf(first), set, ask(2, late, no('fenced', 5)))
  assert.deepEqual([counts['lock passed'], counts['lock failed'], counts['fenced']], [1, 1, 1])
  red('log-end', /taken, where the model refuses item 1 fenced/, foldOf(first, { n: 2, path: ['n'], value: 3, lock: ['a', 4] }), set, ask(2, late, { acks: [done(2, 3)] }))
  red('log-end', /was told fenced at sequence 4, which the model gives on no row there/, foldOf(first), set, ask(2, late, no('fenced', 4)))
  red('log-end', /logged item 1 under the lock/, foldOf({ n: 1, value: { n: 1 } }), set)
  red('log-end', /logged item 1 under the lock/, foldOf({ ...first, lock: ['a', 6] }), set)
  red('log-end', /logged item 1 under the lock/, foldOf(first), ask(1, SET, { acks: [done(1)] }))
})

test('tied: a row tied to a session comes after its register, and goes for it once its lease is gone, and not before', () => {
  const leases = (from: number, gone: number | null): ReadonlyMap<bigint, Lease> => new Map([[7n, { from, gone }]])
  const set: Line = { n: 1, batch: 1, value: { n: 1 }, tied: true }, goes: Line = { n: 2, batch: 3, reason: 'session' }
  const tied = ask(1, { ...SET, while: 'session' }, { acks: [done(1)] })
  const counts = holdsOf(leases(20, 40), foldOf(set, goes), tied)
  assert.deepEqual([counts['tied'], counts['gone with their session']], [1, 1])
  assert.equal(holdsOf(leases(20, null), foldOf(set), tied)['tied'], 1, 'a session that lives keeps its row')
  redOf(leases(21, null), 'tied', /ties it to session 7, whose register came 21/, foldOf(set), tied)
  redOf(new Map(), 'tied', /whose register came never/, foldOf(set), tied)
  redOf(leases(20, 41), 'tied', /fero removed it for a session at 40, its own 7, whose lease went at 41/, foldOf(set, goes), tied)
  redOf(leases(20, null), 'tied', /whose lease went at no time/, foldOf(set, goes), tied)
  redOf(leases(20, 40), 'tied', /is there at the end, tied to session 7, whose lease went at 40/, foldOf(set), tied)
  redOf(leases(20, 40), 'tied', /its own none/, foldOf({ n: 1, batch: 1, value: { n: 1 } }, goes), ask(1, SET, { acks: [done(1)] }))
  redOf(leases(20, null), 'log-end', /where the model makes/, foldOf({ n: 1, batch: 1, value: { n: 1 } }), tied)
})

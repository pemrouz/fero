// The client's monitors (world/monitor.ts; client DESIGN 5.1), the log they read (world/log.ts),
// the history (world/history.ts) and the frame watch (world/watch.ts), on one small seed made by
// hand: two batches in each group of `orders`, one client's writes, reads, callbacks and frames.
// The seed as made is green. Each test then plants one mistake, the kind its monitor exists for,
// and the seed must turn red by that monitor's name.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { Writer } from '../../client/src/codec/num.ts'
import { EMPTY } from '../../client/src/codec/batch.ts'
import { crc32 } from '../../client/src/codec/crc.ts'
import { type LogRecord } from '../../client/src/codec/record.ts'
import { type EntryAt, type GroupAt, type Place, type SlotAt, putCursor } from '../../client/src/codec/cursor.ts'
import { slotOfStep } from '../../client/src/codec/slot.ts'
import { type Parts, versionText } from '../../client/src/codec/version.ts'
import { beginFrame, sealFrame } from '../../client/src/codec/frame.ts'
import { BACKPRESSURE, END_CODE, RETRY, THREW } from '../../client/src/codec/code.ts'
import { type Row, type Run, ONE_READ, PARTITION, STATE, WHOLE, putEnd, putSub } from '../../client/src/codec/flow.ts'
import { putAsk } from '../../client/src/codec/ask.ts'
import { Fold, LogFault, readLog, withField } from '../log.ts'
import { type DiffEntry, History, placeOfCursor } from '../history.ts'
import { Watch, awayOf, callKey, cl3Of, rowBytes } from '../watch.ts'
import { type Final, MonitorRed, type SeedView, aloneCalls, behindCalls, checkSeed, insideFault, rywFault } from '../monitor.ts'
import { type Pair, loopLast } from '../reads.ts'
import { putAnswer, putBatch, putDelta, putRecordLoose, putSnap } from '../../client/test/server-half.ts'

const ID = Uint8Array.from({ length: 16 }, (_, k) => k + 1)
const OTHER = Uint8Array.from({ length: 16 }, (_, k) => 99 - k)
const P3 = slotOfStep('p3') // group 0
const P0 = slotOfStep('p0') // group 1
const P4 = slotOfStep('p4') // group 0
const S1 = 0x0123_4567_89abn
const S2 = 0x0fed_cba9_8765n
const PROCESS = 3
const NONE = new Uint8Array(0)

const change = (seq: number, stream: bigint, number: number, row: string, value: unknown): LogRecord => ({
  seq, more: NONE, tail: NONE,
  body: { kind: 'change', numbers: { stream, number, floor: 0 }, change: { type: value === undefined ? 'remove' : 'update', rows: [row], path: [], at: null, value } },
})
const refusal = (seq: number, stream: bigint, number: number, row: string, code: number): LogRecord => ({
  seq, more: NONE, tail: NONE,
  body: { kind: 'outcome', numbers: { stream, number, floor: 0 }, rows: [row], outcome: { kind: 'refusal', code } },
})

const nothing = (seq: number, stream: bigint, number: number, row: string): LogRecord => ({
  seq, more: NONE, tail: NONE,
  body: { kind: 'outcome', numbers: { stream, number, floor: 0 }, rows: [row], outcome: { kind: 'nothing' } },
})

interface BatchIn { base?: number, time: number, records: LogRecord[], group?: number, resource?: Uint8Array }

/** One group's committed batches as `full_log` gives them, one after another. */
const logBytes = (group: number, batches: readonly BatchIn[]): Uint8Array => {
  const w = new Writer(256)
  let base = 1
  for (const b of batches) {
    putBatch(w, { resource: b.resource ?? ID, group: b.group ?? group, term: 1, base: b.base ?? base, time: b.time }, b.records)
    base = (b.base ?? base) + b.records.length
  }
  return w.copy()
}

/**
 * A batch whose first `n` records are system records (kind 4), as the home group's first entry's
 * are, each a kind byte and two body bytes the world steps over unread, then `data`.
 */
const systemBatch = (group: number, base: number, time: number, n: number, data: readonly LogRecord[] = []): Uint8Array => {
  const records = new Writer(64)
  for (let i = 0; i < n; i++) { records.varint(3); records.u8(4 << 2); records.u8(1); records.u8(i) }
  for (const rec of data) putRecordLoose(records, rec)
  const w = new Writer(256)
  w.u32(EMPTY + records.n)
  w.raw(ID)
  w.u16(group)
  w.u64n(1)
  w.u64n(base)
  w.u64n(time)
  w.u8(0)
  w.u32(n + data.length)
  w.raw(records.bytes())
  w.u32(crc32(w.b, 0, w.n))
  return w.copy()
}

const joined = (...parts: Uint8Array[]): Uint8Array => {
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0))
  let at = 0
  for (const p of parts) { out.set(p, at); at += p.length }
  return out
}

// The seed's log: group 0 holds row p3, group 1 row p0.
const G0: BatchIn[] = [
  { time: 1000, records: [change(1, S1, 1, 'p3', 5)] },
  { time: 1010, records: [change(2, S1, 2, 'p3', 7)] },
]
const G1: BatchIn[] = [
  { time: 1005, records: [change(1, S2, 1, 'p0', 2)] },
  { time: 1020, records: [refusal(2, S2, 2, 'p0', 61)] },
]

const foldOf = (g0: readonly BatchIn[] = G0, g1: readonly BatchIn[] = G1): Fold =>
  new Fold([readLog('orders', ID, 0, logBytes(0, g0)), readLog('orders', ID, 1, logBytes(1, g1))])

/** An entry of a group's log; in this log an entry holds one record, and a group one slot, so its index is the slot's sequence. */
const entry = (index: number, count = 0): EntryAt => ({ epoch: 0, index, count })
/** A whole link's place: an entry of each group. */
const placeAt = (g0: number, g1: number): GroupAt[] => [{ group: 0, ...entry(g0) }, { group: 1, ...entry(g1) }]

const v = (seq: number): string => versionText(0, seq)
const parts = (seq: number): Parts => ({ epoch: 0, seq })

/** A frame of whole messages, as a link carries them. */
const frame = (...put: ((w: Writer) => void)[]): Uint8Array => {
  const w = new Writer(256)
  beginFrame(w)
  for (const p of put) p(w)
  sealFrame(w)
  return w.copy()
}
const sub = (n: number, group: number, from: number | null = null) => (w: Writer) => putSub(w, { sub: n, resource: ID, selector: WHOLE, mode: STATE, group, cursor: [], ...(from === null ? {} : { at: entry(from) }), key: null })
const part = (n: number, key: string, cursor: SlotAt[] = []) => (w: Writer) => putSub(w, { sub: n, resource: ID, selector: PARTITION, mode: STATE, group: P0 === slotOfStep(key) ? 1 : 0, cursor, key: [key] })
/** A whole's picture at an entry, and its frames; a partition's (`one`) name slots alone. */
const snap = (n: number, rows: Row[], place: SlotAt[], one = false) => (w: Writer) => putSnap(w, { sub: n, first: true, last: true, place, ...(one ? {} : { at: entry(place[0]?.at.seq ?? 0) }), rows })
type RunIn = Omit<Run, 'index'> & { index?: number }
const delta = (n: number, touched: SlotAt[], runs: RunIn[], one = false) => (w: Writer) => putDelta(w, { sub: n, touched, whole: !one, runs: runs.map((r) => (one ? r : { index: r.records.at(-1)?.seq ?? 0, ...r })) })
const end = (n: number, code: number) => (w: Writer) => putEnd(w, { sub: n, code, where: null, earliest: null })
const row = (key: string, seq: number, value: unknown): Row => ({ key: [key], version: parts(seq), value })
const at = (slot: number, seq: number): SlotAt => ({ slot, at: parts(seq) })

interface Plant {
  g0?: BatchIn[]
  g1?: BatchIn[]
  /** Changes to the history before it is read: ops are made by `seed` and may be edited. */
  history?: (h: History) => void
  /** The frames, in place of the seed's. */
  frames?: (w: Watch, h: History) => void
  notReady?: SeedView['notReady']
  /** The links' last states, in place of the seed's. */
  finals?: Final[]
  /** Changes to the callbacks: the first and second, as `seed` makes them. */
  first?: Partial<{ time: number | undefined, place: Place, rows: Map<string, unknown>, diff: DiffEntry[] }>
  second?: Partial<{ time: number | undefined, place: Place, rows: Map<string, unknown>, diff: DiffEntry[] }>
}

/** The seed's frames: a SUB of each group, its picture, then a DELTA of its second batch. */
const seedFrames = (w: Watch, h: History): void => {
  h.at = 1
  w.sent(1, frame(sub(1, 0), sub(2, 1)))
  h.at = 2
  w.handed(1, frame(snap(1, [row('p3', 1, 5)], [at(P3, 1)]), snap(2, [row('p0', 1, 2)], [at(P0, 1)])))
  h.at = 12
  w.handed(1, frame(delta(1, [at(P3, 2)], [{ timeStep: 1010, records: [change(2, S1, 2, 'p3', 7)] }])))
  h.at = 22
  w.handed(1, frame(delta(2, [at(P0, 2)], [{ timeStep: 1020, records: [refusal(2, S2, 2, 'p0', 61)] }])))
}

/** The seed, with one plant or none, as the runner hands it to the monitors. */
const seed = (plant: Plant = {}): SeedView => {
  const h = new History()
  const w = new Watch(PROCESS, () => h.at)
  ;(plant.frames ?? seedFrames)(w, h)
  // The writes: p3 to 5 then 7, p0 to 2, then p0 to 9 refused at the row (a guard that failed).
  h.at = 0
  const a = h.invokeWrite({ process: PROCESS, resource: 'orders', row: 'p3', slot: P3, value: 5, guard: null, stream: S1, number: 1n })
  const b = h.invokeWrite({ process: PROCESS, resource: 'orders', row: 'p0', slot: P0, value: 2, guard: null, stream: S2, number: 1n })
  h.at = 3
  h.answerWrite(a, { done: true, version: parts(1), text: v(1) })
  h.answerWrite(b, { done: true, version: parts(1), text: v(1) })
  h.callback({
    process: PROCESS, resource: 'orders', part: null, first: true, time: undefined, place: placeAt(1, 1),
    rows: new Map<string, unknown>([['p3', 5], ['p0', 2]]),
    diff: [{ type: 'add', key: 'p3', row: 5, prev: undefined, version: v(1) }, { type: 'add', key: 'p0', row: 2, prev: undefined, version: v(1) }],
    ...plant.first,
  })
  h.at = 5
  const c = h.invokeWrite({ process: PROCESS, resource: 'orders', row: 'p3', slot: P3, value: 7, guard: v(1), stream: S1, number: 2n })
  const d = h.invokeWrite({ process: PROCESS, resource: 'orders', row: 'p0', slot: P0, value: 9, guard: v(0), stream: S2, number: 2n })
  const r = h.invokeRead({ process: PROCESS, resource: 'orders', row: 'p3', slot: P3, floor: parts(1) })
  h.at = 12
  h.answerWrite(c, { done: true, version: parts(2), text: v(2) })
  h.callback({
    process: PROCESS, resource: 'orders', part: null, first: false, time: 1010, place: placeAt(2, 1),
    rows: new Map<string, unknown>([['p3', 7], ['p0', 2]]),
    diff: [{ type: 'update', key: 'p3', row: 7, prev: 5, version: v(2) }],
    ...plant.second,
  })
  h.at = 14
  h.answerRead(r, { ok: true, value: 7 })
  h.at = 22
  h.answerWrite(d, { done: false, code: 'conflict', outcome: 'refused' })
  plant.history?.(h)
  return {
    folds: new Map([['orders', foldOf(plant.g0, plant.g1)]]),
    history: h,
    watches: [w],
    nameOf: (id) => (id.every((x, k) => x === ID[k]) ? 'orders' : null),
    notReady: plant.notReady ?? [],
    // The whole link after the heal: the log's end, p0's refusal record included.
    finals: plant.finals ?? [{ process: PROCESS, resource: 'orders', part: null, rows: new Map<string, unknown>([['p3', 7], ['p0', 2]]), place: placeAt(2, 2) }],
  }
}

/** The seed turns red by `monitor`, its text matching `text`. */
const red = (view: SeedView, monitor: string, text: RegExp): void => {
  assert.throws(() => checkSeed(view), (e: unknown) => {
    assert.ok(e instanceof MonitorRed, `not a monitor's red: ${String(e)}`)
    assert.equal(e.monitor, monitor, e.message)
    assert.match(e.message, text)
    assert.match(e.message, new RegExp(`^monitor: ${monitor}: `))
    return true
  })
}

test('the seed as made is green under every monitor', () => {
  checkSeed(seed())
})

test('M-finish: a write with two reactions, a read with none, a whole link not ready', () => {
  red(seed({ history: (h) => { const w = h.writes[0]; if (w !== undefined) w.reactions = 2 } }), 'M-finish', /write to orders row p3 had 2 reactions/)
  red(seed({ history: (h) => { h.invokeRead({ process: PROCESS, resource: 'orders', row: 'p0', slot: P0, floor: null }) } }), 'M-finish', /read of orders row p0 had 0 reactions/)
  red(seed({ notReady: [{ process: PROCESS, what: 'orders is not ready' }] }), 'M-finish', /client 3: orders is not ready/)
})

test('F-02: an attempt applied twice, a change after its own refusal, a done write with no record at its version, a refused write applied', () => {
  red(seed({ g0: [G0[0] as BatchIn, G0[1] as BatchIn, { time: 1030, records: [change(3, S1, 2, 'p3', 7)] }] }), 'F-02', /applies the attempt of record 1 again/)
  red(seed({ g1: [G1[0] as BatchIn, G1[1] as BatchIn, { time: 1030, records: [change(3, S2, 2, 'p0', 9)] }] }), 'F-02', /applies an attempt whose refusal record 1 came before it/)
  red(seed({ history: (h) => { const w = h.writes[2]; if (w?.answer?.done === true) w.answer = { done: true, version: parts(1), text: v(1) } } }), 'F-02', /row p3 of 7 told done at .*, where the log holds a change of row p3 to 5/)
  // p0's refusal record turned into its change: the write told refused now has one.
  red(seed({ g1: [G1[0] as BatchIn, { time: 1020, records: [change(2, S2, 2, 'p0', 9)] }] }), 'F-02', /told refused \(conflict\) has a change record at sequence 2/)
})

test('M-order: a stream\'s numbers in one slot fall in log order', () => {
  const g0 = [{ time: 1000, records: [change(1, S1, 2, 'p3', 5)] }, { time: 1010, records: [change(2, S1, 1, 'p3', 7)] }]
  red(seed({ g0, history: (h) => { h.writes.length = 0 }, first: { diff: [] }, second: { diff: [] } }), 'M-order', /commits number 1 after 2/)
})

test('M-order: a slot leader\'s own stream numbers a record by its sequence', () => {
  const g0 = [{ time: 1000, records: [change(1, 0n, 1, 'p3', 5)] }, { time: 1010, records: [change(2, 0n, 3, 'p3', 7)] }]
  red(seed({ g0, history: (h) => { h.writes.length = 0 }, first: { diff: [] }, second: { diff: [] } }), 'M-order', /own stream in slot 1876 has number 3 at sequence 2/)
})

test('M-order: a number a stream skips is a write told refused, or not now on a later copy, not one told unknown', () => {
  // p0's second write has no record, and one with a later number of its stream has.
  const g1 = [G1[0] as BatchIn, { time: 1020, records: [refusal(2, S2, 3, 'p0', 61)] }]
  notRed(seed({ g1 }), 'M-order', 'a write refused with no record is a hole')
  const told = (code: string) => (h: History): void => { const w = h.writes[3]; if (w !== undefined) w.answer = { done: false, code, outcome: 'unknown' } }
  // A later copy refused `disk-full` (not now) ends `unknown`, and the leader logged nothing (2.4's holes).
  notRed(seed({ g1, history: told('disk-full') }), 'M-order', 'a not-now code on a later copy is a hole')
  red(seed({ g1, history: told('unknown') }), 'M-order', /row p0 told unknown has no record under its number 2, which stream fedcba98765 skips/)
  red(seed({ g1, history: told('timeout') }), 'M-order', /row p0 told timeout has no record under its number 2/)
})

test('M-cover, F-04, M-rows, total and M-time at each callback', () => {
  red(seed({ first: { place: placeAt(1, 1).slice(0, 1) } }), 'M-cover', /not an entry read whole in each of 2 groups/)
  red(seed({ first: { place: [{ group: 0, ...entry(1, 1) }, { group: 1, ...entry(1) }] } }), 'M-cover', /not an entry read whole in each of 2 groups/)
  red(seed({ first: { place: at(P3, 1) } }), 'M-cover', /not an entry read whole in each of 2 groups/)
  red(seed({ second: { place: placeAt(2, 0) } }), 'F-04', /group 1's place went back from entry 1 to 0/)
  red(seed({ second: { rows: new Map<string, unknown>([['p3', 6], ['p0', 2]]) } }), 'M-rows', /row p3 is 6, the fold's 7/)
  red(seed({ second: { rows: new Map<string, unknown>([['p3', 7]]) } }), 'M-rows', /lacks row p0/)
  red(seed({ second: { diff: [{ type: 'update', key: 'p3', row: 7, prev: 5, version: v(2) }, { type: 'update', key: 'p0', row: 2, prev: 2, version: v(1) }] } }), 'F-04', /entry for orders row p0, whose version did not move/)
  red(seed({ second: { diff: [] } }), 'F-04', /row p3 went from 5 to 7 with no entry/)
  red(seed({ second: { diff: [{ type: 'update', key: 'p3', row: 7, prev: 5, version: v(1) }] } }), 'F-04', /row p3 at version .*, the fold's at sequence 2/)
  red(seed({ second: { diff: [{ type: 'update', key: 'p3', row: 7, prev: 4, version: v(2) }] } }), 'F-04', /row p3 whose prev is 4, the fold's 5 at the callback before/)
  red(seed({ second: { diff: [{ type: 'add', key: 'p3', row: 7, prev: 5, version: v(2) }] } }), 'F-04', /an entry of type add for orders row p3, which went from 5 to 7/)
  red(seed({ second: { diff: [{ type: 'remove', key: 'p3', row: undefined, prev: 5, version: undefined }] } }), 'F-04', /type remove for orders row p3, which went from 5 to 7/)
  red(seed({ second: { diff: [{ type: 'update', key: 'p3', row: 8, prev: 5, version: v(2) }] } }), 'F-04', /row p3 of 8, the fold's 7/)
  red(seed({ second: { rows: new Map<string, unknown>([['p3', 7], ['p0', 2], ['p9', 1]]) } }), 'M-rows', /holds row p9 at 1, which the fold at its place does not hold/)
  // `total` alone reads a row's type: the world's rows are numbers, and a NaN counts as 0.
  const text = [{ time: 1000, records: [change(1, S1, 1, 'p3', 'five')] }, G0[1] as BatchIn]
  red(seed({ g0: text, frames: () => {}, history: (h) => { h.writes.length = 0; h.reads.length = 0 }, first: { rows: new Map<string, unknown>([['p3', 'five'], ['p0', 2]]), diff: [{ type: 'add', key: 'p3', row: 'five', prev: undefined, version: v(1) }, { type: 'add', key: 'p0', row: 2, prev: undefined, version: v(1) }] }, second: { diff: [{ type: 'update', key: 'p3', row: 7, prev: 'five', version: v(2) }] } }), 'total', /row p3 is "five", not a number/)
  const nan = [{ time: 1000, records: [change(1, S1, 1, 'p3', Number.NaN)] }, G0[1] as BatchIn]
  checkSeed(seed({ g0: nan, frames: () => {}, history: (h) => { h.writes.length = 0; h.reads.length = 0 }, first: { rows: new Map<string, unknown>([['p3', Number.NaN], ['p0', 2]]), diff: [{ type: 'add', key: 'p3', row: Number.NaN, prev: undefined, version: v(1) }, { type: 'add', key: 'p0', row: 2, prev: undefined, version: v(1) }] }, second: { diff: [{ type: 'update', key: 'p3', row: 7, prev: Number.NaN, version: v(2) }] } }))
  red(seed({ second: { time: 1011 } }), 'M-time', /has time 1011, its batch's writer time is 1010/)
  // The first callback's two entries are of two batches, one in each group: a commit is one run.
  red(seed({ first: { time: 1000 } }), 'M-time', /has entries of 2 batches/)
})

test('TEST-13: a write invoked after another was told done gets a later version', () => {
  red(seed({
    history: (h) => {
      // p3's second write told done before its first was invoked.
      const [a, , c] = h.writes
      if (a === undefined || c === undefined) return
      ;(a as { invoked: number }).invoked = 13
      c.answered = 12
    },
  }), 'TEST-13', /invoked at tick 13 is done at .*, not past .*, told at tick 12/)
})

test('M-mono: a read gives a version below what the process had seen', () => {
  // Seen at sequence 2 (its write told done there), then read at 5, sequence 1's value.
  red(seed({ history: (h) => { const r = h.reads[0]; if (r !== undefined) { (r as { floor: Parts }).floor = parts(2); r.answer = { ok: true, value: 5 } } } }), 'M-mono', /row p3 gave 5, which no version at or past sequence 2 holds/)
  checkSeed(seed({ history: (h) => { const r = h.reads[0]; if (r !== undefined) r.answer = { ok: true, value: 5 } } }))
  red(seed({ history: (h) => { const r = h.reads[0]; if (r !== undefined) r.answer = { ok: true, value: undefined } } }), 'M-mono', /gave absent/)
})

test('fresh-read: a fresh read below what a client was told done, by its value or by its version, and one whose version names another value (spec/READS.md)', () => {
  // Made at tick 12, once p3's second write was told done at sequence 2.
  const read = (answer: { value: unknown, version?: string }) => (h: History): void => {
    h.at = 12
    const op = h.invokeRead({ process: PROCESS + 1, resource: 'orders', row: 'p3', slot: P3, floor: h.told('orders', 'p3'), fresh: true })
    h.answerRead(op, { ok: true, ...answer })
  }
  checkSeed(seed({ history: read({ value: 7, version: v(2) }) }))
  red(seed({ history: read({ value: 5, version: v(1) }) }), 'fresh-read', /row p3 gave 5, which no version at or past sequence 2 holds/)
  red(seed({ history: read({ value: undefined }) }), 'fresh-read', /gave absent/)
  red(seed({ history: read({ value: 7, version: v(1) }) }), 'fresh-read', /at version .*, below sequence 2, told done before it/)
  red(seed({ history: read({ value: 7, version: v(3) }) }), 'fresh-read', /where the log holds another value/)
})

test('loop-last: a pair whose callback or whose loop\'s last turn is not the log\'s row (spec/READS.md)', () => {
  const { folds } = seed()
  const pair = (called: unknown, turned: unknown): Pair => ({ client: PROCESS, row: 'p3', by: 'loop', called, turned, end: () => {} })
  const last = (p: Pair): string | null => loopLast([p], folds.get('orders') as Fold)
  assert.equal(last(pair(7, 7)), null)
  assert.match(last(pair(5, 7)) ?? '', /^loop-last: client 3: the callback on totals row p3 gave 5, where the log leaves 7$/)
  assert.match(last(pair(7, 5)) ?? '', /the loop's last turn on totals row p3 gave 5/)
  assert.match(last(pair(undefined, 7)) ?? '', /the callback on totals row p3 gave undefined/)
})

test('M-flow and M-time over the frames: each planted frame is red', () => {
  const pic = (w: Watch, h: History, rows: Row[], place: SlotAt[]): void => {
    h.at = 1
    w.sent(1, frame(sub(1, 0)))
    h.at = 2
    w.handed(1, frame(snap(1, rows, place)))
  }
  const run = (timeStep: number, ...records: LogRecord[]): RunIn => ({ timeStep, records })
  red(seed({ frames: (w, h) => pic(w, h, [row('p3', 1, 6)], [at(P3, 1)]) }), 'M-flow', /picture's row p3 is 6 at sequence 1, the fold's 5/)
  red(seed({ frames: (w, h) => pic(w, h, [], [at(P3, 1)]) }), 'M-flow', /picture lacks row p3/)
  red(seed({ frames: (w, h) => pic(w, h, [row('p0', 1, 2)], [at(P3, 1)]) }), 'M-flow', /picture holds row p0/)
  // A one-time read's holds what its key names: a partition's rows, or one row of a room alone.
  const once = (key: string[], rows: Row[]) => (w: Watch): void => {
    w.sent(1, frame((o) => putSub(o, { sub: 1, resource: ID, selector: ONE_READ, mode: STATE, group: 0, cursor: [], key })))
    w.handed(1, frame(snap(1, rows, [at(P3, 1)], true)))
    w.handed(1, frame(end(1, 143)))
  }
  checkSeed(seed({ frames: once(['p3'], [row('p3', 1, 5)]) }))
  checkSeed(seed({ frames: once(['p3', 'a'], []) }))
  red(seed({ frames: once(['p3'], []) }), 'M-flow', /picture lacks row p3/)
  red(seed({ frames: once(['p3', 'a'], [row('p3', 1, 5)]) }), 'M-flow', /picture holds row p3/)
  // Its slots: the group's written to by its entry, each at its last there, and no other.
  red(seed({ frames: (w, h) => pic(w, h, [row('p3', 1, 5)], [at(P3, 1), at(P4, 1)].sort((a, b) => a.slot - b.slot)) }), 'M-flow', /a picture names slots .*, the fold's at its entry are 1876 at 1/)
  // A run's entry is its batch's.
  red(seed({ frames: (w) => { w.sent(1, frame(sub(1, 0))); w.handed(1, frame(delta(1, [at(P3, 1)], [{ index: 2, ...run(1000, change(1, S1, 1, 'p3', 5)) }]))) } }), 'M-flow', /a run of entry 2, its batch's entry 1/)
  // A record skipped: from the start, the DELTA brings sequence 2 alone.
  red(seed({ frames: (w) => { w.sent(1, frame(sub(1, 0))); w.handed(1, frame(delta(1, [at(P3, 2)], [run(1010, change(2, S1, 2, 'p3', 7))]))) } }), 'M-flow', /sequence 2, where the log's next after its start is slot 1876 sequence 1/)
  red(seed({ frames: (w, h) => { pic(w, h, [row('p3', 1, 5)], [at(P3, 1)]); w.handed(1, frame(delta(1, [at(P3, 3)], [run(1030, change(3, S1, 3, 'p3', 8))]))) } }), 'M-flow', /sequence 3 the group's log does not hold/)
  red(seed({ frames: (w, h) => { pic(w, h, [row('p3', 1, 5)], [at(P3, 1)]); w.handed(1, frame(snap(1, [row('p3', 1, 5)], [at(P3, 1)]))) } }), 'M-flow', /2 pictures on one subscription/)
  red(seed({ frames: (w) => { w.sent(1, frame(sub(1, 0))); w.handed(1, frame(delta(1, [at(P3, 1)], [run(1000, change(1, S1, 1, 'p3', 5))]), snap(1, [row('p3', 1, 5)], [at(P3, 1)]))) } }), 'M-flow', /a run before its picture/)
  red(seed({ frames: (w) => { w.sent(1, frame(sub(1, 0))); w.handed(1, frame(delta(1, [at(P3, 2)], [run(1000, change(1, S1, 1, 'p3', 5), change(2, S1, 2, 'p3', 7))]))) } }), 'M-time', /one run holds records of 2 batches/)
  red(seed({ frames: (w) => { w.sent(1, frame(sub(1, 0))); w.handed(1, frame(delta(1, [at(P3, 1)], [run(999, change(1, S1, 1, 'p3', 5))]))) } }), 'M-time', /a run's time is 999, its batch's writer time 1000/)
  // A run's time step after the first adds to the time before it.
  red(seed({ frames: (w) => { w.sent(1, frame(sub(1, 0))); w.handed(1, frame(delta(1, [at(P3, 2)], [run(1000, change(1, S1, 1, 'p3', 5)), run(1010, change(2, S1, 2, 'p3', 7))]))) } }), 'M-time', /a run's time is 2010/)
  checkSeed(seed({ frames: (w) => { w.sent(1, frame(sub(1, 0))); w.handed(1, frame(delta(1, [at(P3, 2)], [run(1000, change(1, S1, 1, 'p3', 5)), run(10, change(2, S1, 2, 'p3', 7))]))) } }))
})

test('M-flow: a picture\'s part holds rows past the part cap only as one row alone, which a cut would make no smaller', () => {
  const p3 = row('p3', 1, 5)
  const size = rowBytes(p3)
  assert.ok(size.value >= 2)
  const pic = (cap: number, rows: Row[]) => (w: Watch, h: History): void => {
    w.partCap = cap
    h.at = 1
    w.sent(1, frame(sub(1, 0)))
    h.at = 2
    w.handed(1, frame(snap(1, rows, [at(P3, 1)])))
  }
  // A row as long as the cap fits it, and the watch counts it.
  const w0 = new Watch(PROCESS, () => 0)
  pic(size.row, [p3])(w0, new History())
  assert.equal(w0.rowMost, size.row)
  assert.equal(w0.subs[0]?.fault ?? null, null)
  // Two rows past the cap in one part; one row past it, which `flow` would have cut.
  red(seed({ frames: pic(size.row, [p3, p3]) }), 'M-flow', new RegExp(`part of 2 rows in ${2 * size.row} bytes, past the part cap of ${size.row}`))
  red(seed({ frames: pic(size.row - 1, [p3]) }), 'M-flow', /part of 1 rows in .* bytes, past the part cap/)
  // A row whose value is one byte cannot be cut: alone, it may pass the cap.
  const one = row('p3', 1, null)
  assert.ok(rowBytes(one).value < 2)
  const w1 = new Watch(PROCESS, () => 0)
  pic(1, [one])(w1, new History())
  assert.equal(w1.subs[0]?.fault ?? null, null)
})

test('the watch: a frame it cannot read, a run for a sub never named, one after the server\'s END; one after the client\'s own END is on its way', () => {
  red(seed({ frames: (w) => { const f = frame(sub(1, 0)); f[f.length - 1] = (f[f.length - 1] as number) ^ 1; w.sent(1, f) } }), 'M-flow', /a frame sent on link 1 the watch cannot read/)
  red(seed({ frames: (w) => { w.handed(1, frame(delta(4, [at(P3, 1)], [{ timeStep: 1000, records: [change(1, S1, 1, 'p3', 5)] }]))) } }), 'M-flow', /a DELTA on link 1 for sub 4, which no SUB opened/)
  red(seed({ frames: (w) => { w.sent(1, frame(sub(1, 0))); w.handed(1, frame(end(1, 143))); w.handed(1, frame(delta(1, [at(P3, 1)], [{ timeStep: 1000, records: [change(1, S1, 1, 'p3', 5)] }]))) } }), 'M-flow', /for sub 1, which no SUB opened/)
  checkSeed(seed({ frames: (w) => { w.sent(1, frame(sub(1, 0))); w.sent(1, frame(end(1, 143))); w.handed(1, frame(delta(1, [at(P3, 1)], [{ timeStep: 1000, records: [change(1, S1, 1, 'p3', 5)] }]))) } }))
  red(seed({ frames: (w) => { w.sent(1, frame((x) => putSub(x, { sub: 1, resource: OTHER, selector: WHOLE, mode: STATE, group: 0, cursor: [], key: null }))) } }), 'M-flow', /a SUB of a resource the world does not open/)
  // A link's loss ends its subs: a run after it, for a sub never named again, is a fault.
  red(seed({ frames: (w) => { w.sent(1, frame(sub(1, 0))); w.down(1); w.handed(1, frame(delta(1, [at(P3, 1)], [{ timeStep: 1000, records: [change(1, S1, 1, 'p3', 5)] }]))) } }), 'M-flow', /for sub 1, which no SUB opened/)
})

test('the log is read strictly: another group, a gap in the offsets, bytes after the last batch, a change the plain fold does not read, a slot\'s sequence that falls', () => {
  const fault = (bytes: Uint8Array, text: RegExp): void => {
    assert.throws(() => readLog('orders', ID, 0, bytes), (e: unknown) => e instanceof LogFault && text.test(e.message))
  }
  fault(logBytes(0, [{ ...(G0[0] as BatchIn), group: 1 }]), /batch 0 names group 1/)
  fault(logBytes(0, [G0[0] as BatchIn, { ...(G0[1] as BatchIn), base: 3 }]), /starts at offset 3, after one that ends at 2/)
  fault(logBytes(0, [{ ...(G0[0] as BatchIn), base: 0 }]), /batch 0 starts at offset 0, not 1/)
  fault(logBytes(0, [G0[0] as BatchIn, { ...(G0[1] as BatchIn), resource: OTHER }]), /batch 1 names another resource's id/)
  fault(logBytes(0, [G0[0] as BatchIn, { time: 1020, records: [] }]), /batch 1 holds no record/)
  fault(logBytes(0, [G0[0] as BatchIn, { ...(G0[1] as BatchIn), time: 999 }]), /batch 1's writer time 999 is before 1000/)
  const b = logBytes(0, G0)
  const longer = new Uint8Array(b.length + 2)
  longer.set(b)
  assert.throws(() => readLog('orders', ID, 0, longer), (e: unknown) => e instanceof LogFault && /2 bytes after the last batch/.test(e.message))
  const flipped = b.slice()
  flipped[20] = (flipped[20] as number) ^ 1
  assert.throws(() => readLog('orders', ID, 0, flipped), (e: unknown) => e instanceof LogFault && /batch 0 does not read/.test(e.message))
  const inserted: LogRecord = { seq: 1, more: NONE, tail: NONE, body: { kind: 'change', numbers: { stream: S1, number: 1, floor: 0 }, change: { type: 'insert', rows: ['p3'], path: [], at: 0, value: 5 } } }
  assert.throws(() => readLog('orders', ID, 0, logBytes(0, [{ time: 1, records: [inserted] }])), (e: unknown) => e instanceof LogFault && /a change of type insert/.test(e.message))
  const deep = { ...change(1, S1, 1, 'p3', 5) }
  // One to three field steps read, a push's item in an array two steps down the deepest; four do not, nor a number step.
  const at = (path: string[]): void => { deep.body = { kind: 'change', numbers: { stream: S1, number: 1, floor: 0 }, change: { type: 'update', rows: ['p3'], path, at: null, value: 5 } } }
  at(['a', 'b', '0'])
  assert.deepEqual(readLog('orders', ID, 0, logBytes(0, [{ time: 1, records: [deep] }])).records[0]?.path, ['a', 'b', '0'])
  at(['a', 'b', 'c', 'd'])
  assert.throws(() => readLog('orders', ID, 0, logBytes(0, [{ time: 1, records: [deep] }])), (e: unknown) => e instanceof LogFault && /4 field steps/.test(e.message))
  deep.body = { kind: 'change', numbers: { stream: S1, number: 1, floor: 0 }, change: { type: 'update', rows: ['p3'], path: [0], at: null, value: 5 } }
  assert.throws(() => readLog('orders', ID, 0, logBytes(0, [{ time: 1, records: [deep] }])), (e: unknown) => e instanceof LogFault && /1 field steps/.test(e.message))
  // A field's remove reads, as a remove that names its field.
  deep.body = { kind: 'change', numbers: { stream: S1, number: 1, floor: 0 }, change: { type: 'remove', rows: ['p3'], path: ['a'], at: null, value: undefined } }
  assert.deepEqual(readLog('orders', ID, 0, logBytes(0, [{ time: 1, records: [deep] }])).records.map((r) => [r.row, r.path, r.value]), [['p3', ['a'], undefined]])
  assert.throws(() => foldOf([{ time: 1, records: [change(2, S1, 1, 'p3', 5), change(2, S1, 2, 'p3', 6)] }]), (e: unknown) => e instanceof LogFault && /sequence 2 after 2/.test(e.message))
})

test('the log steps over system batches, records alone, which no reader is handed; their records count in the offsets', () => {
  const after = G0.map((b, i) => ({ ...b, base: 4 + i }))
  const log = readLog('orders', ID, 0, joined(systemBatch(0, 1, 900, 3), logBytes(0, after)))
  assert.deepEqual(log.records.map((r) => [r.at, r.batch, r.row]), [[0, 1, 'p3'], [1, 2, 'p3']])
  assert.deepEqual(log.times, [900, 1000, 1010])
  // A group's opening, and growth's placement and group records after data batches, in either group (spec/HEAL.md 2.3, 2.4).
  const g1 = G1.map((b, i) => ({ ...b, base: 2 + i }))
  assert.deepEqual(readLog('orders', ID, 1, joined(systemBatch(1, 1, 900, 1), logBytes(1, g1))).records.map((r) => [r.at, r.batch, r.row]), [[0, 1, 'p0'], [1, 2, 'p0']])
  const later = readLog('orders', ID, 0, joined(logBytes(0, [G0[0] as BatchIn]), systemBatch(0, 2, 1005, 2), logBytes(0, [{ ...(G0[1] as BatchIn), base: 4 }])))
  assert.deepEqual(later.records.map((r) => [r.at, r.batch, r.row]), [[0, 0, 'p3'], [1, 2, 'p3']])
  assert.deepEqual(later.times, [1000, 1005, 1010])
  const fault = (group: number, bytes: Uint8Array, text: RegExp): void => {
    assert.throws(() => readLog('orders', ID, group, bytes), (e: unknown) => e instanceof LogFault && text.test(e.message))
  }
  // Beside a data record, or out of the offsets, it does not read.
  fault(0, systemBatch(0, 1, 900, 3, [change(1, S1, 1, 'p3', 5)]), /batch 0 does not read: .*system records beside others/)
  fault(0, joined(systemBatch(0, 1, 900, 3), logBytes(0, G0)), /batch 1 starts at offset 1, after one that ends at 4/)
})

test('a field write: the fold sets the field as data 5 does; F-02 holds the record\'s field steps', () => {
  const field = (seq: number, number: number, value: unknown): LogRecord => ({
    seq, more: NONE, tail: NONE,
    body: { kind: 'change', numbers: { stream: S1, number, floor: 0 }, change: { type: 'update', rows: ['p3'], path: ['n'], at: null, value } },
  })
  // Onto a number, a clean object; onto an object, the field set beside the others; after a remove, a clean object.
  const f = foldOf([...G0, { time: 1030, records: [field(3, 3, 9)] }, { time: 1040, records: [change(4, S1, 4, 'p3', { n: 1, m: 2 }), field(5, 5, 8)] }, { time: 1050, records: [change(6, S1, 6, 'p3', undefined), field(7, 7, 4)] }])
  assert.deepEqual(f.rowAt('p3', parts(3))?.value, { n: 9 })
  assert.deepEqual(f.rowAt('p3', parts(5))?.value, { n: 8, m: 2 })
  assert.deepEqual(f.rowAt('p3', parts(7))?.value, { n: 4 })
  assert.deepEqual(f.at(P3, 3)?.path, ['n'])
  assert.equal(f.at(P3, 3)?.value, 9)
  assert.deepEqual(withField(Number.NaN, ['n'], 1), { n: 1 })
  // As `data` 5's `pathCopy`: an array stays an array, a string spreads its characters.
  const list = withField([1], ['n'], 1) as unknown[] & { n?: number }
  assert.ok(Array.isArray(list))
  assert.equal(list[0], 1)
  assert.equal(list.n, 1)
  assert.deepEqual(withField('ab', ['n'], 1), { 0: 'a', 1: 'b', n: 1 })
  assert.deepEqual(withField({ m: 'x' }, ['n', 'k'], 1), { m: 'x', n: { k: 1 } })
  // F-02: a field write told done holds its record's field steps; a whole write of the same value at that record does not.
  const writes = (path: readonly string[] | undefined) => (h: History): void => {
    h.at = 30
    const op = h.invokeWrite({ process: PROCESS, resource: 'orders', row: 'p3', slot: P3, value: 9, ...(path === undefined ? {} : { path }), guard: null, stream: S1, number: 3n })
    h.at = 31
    h.answerWrite(op, { done: true, version: parts(3), text: v(3) })
  }
  const g0 = [...G0, { time: 1030, records: [field(3, 3, 9)] }]
  notRed(seed({ g0, history: writes(['n']) }), 'F-02', 'a field write')
  red(seed({ g0, history: writes(undefined) }), 'F-02', /row p3 of 9 told done at .*, where the log holds a change of row p3 field n to 9/)
})

test('the fold at a place: a row\'s last version at or below its slot\'s position; a remove leaves it out', () => {
  const f = foldOf([...G0, { time: 1030, records: [change(3, S1, 3, 'p3', undefined)] }])
  assert.equal(f.rowAt('p3', parts(0)), undefined)
  assert.equal(f.rowAt('p3', parts(1))?.value, 5)
  assert.equal(f.rowAt('p3', parts(2))?.value, 7)
  assert.deepEqual([...f.rowsAt(f.placed(placeAt(2, 1)))].map(([k, x]) => [k, x.value]), [['p3', 7], ['p0', 2]])
  assert.deepEqual([...f.rowsAt(f.placed(placeAt(3, 1)))].map(([k]) => k), ['p0'])
  assert.deepEqual(f.between(P3, parts(1), parts(3)).map((r) => r.seq), [2, 3])
  assert.equal(f.at(P0, 2)?.refusal, 61)
})

test('the history\'s lines: a write\'s invoke and answer, a read, and a callback naming the slots its place moved', () => {
  const h = seed().history
  const lines = h.text().trim().split('\n').map((l) => JSON.parse(l) as Record<string, unknown>)
  assert.deepEqual(lines[0], { process: PROCESS, type: 'invoke', f: 'write', key: 'orders/p3', value: 5, version: null, stream: S1.toString(16).padStart(16, '0'), slot: P3, number: '1', at: 0 })
  assert.deepEqual(lines.filter((l) => l.type === 'commit').map((l) => (l.positions as object[]).length), [2, 1])
  assert.deepEqual(lines.filter((l) => l.type === 'commit')[1], { process: PROCESS, type: 'commit', positions: [{ group: 0, epoch: 0, index: 2 }], at: 12 })
  const cas = lines.find((l) => l.f === 'cas' && l.type === 'invoke' && l.key === 'orders/p0')
  assert.equal(cas?.version, v(0))
  assert.deepEqual(lines.find((l) => l.key === 'orders/p0' && l.type !== 'invoke' && l.f === 'cas'), { process: PROCESS, type: 'fail', f: 'cas', key: 'orders/p0', value: 'conflict', version: null, stream: S2.toString(16).padStart(16, '0'), slot: P0, number: '2', at: 22 })
  assert.deepEqual(lines.find((l) => l.f === 'read' && l.type === 'ok'), { process: PROCESS, type: 'ok', f: 'read', key: 'orders/p3', value: 7, version: null, stream: null, slot: P3, number: null, at: 14 })
})

test('what a place says of a slot: a row\'s own; a whole\'s, the slot\'s last record up to each group\'s entry, an entry read in part up to its count; an entry with no batch holds none (spec/LOG.md, "A whole resource\'s place")', () => {
  // Group 0's entries: Raft's own, p3 with p4 twice, Raft's own, p3.
  const own = new Uint8Array(4)
  const bytes = joined(own, logBytes(0, [{ time: 1, records: [change(1, S1, 1, 'p3', 1), change(1, S1, 2, 'p4', 2), change(2, S1, 3, 'p4', 3)] }]), own, logBytes(0, [{ base: 4, time: 2, records: [change(2, S1, 4, 'p3', 4)] }]))
  const log = readLog('orders', ID, 0, bytes)
  assert.deepEqual([log.indexes, log.records.map((r) => [r.batch, r.index, r.nth])], [[2, 4], [[0, 2, 0], [0, 2, 1], [0, 2, 2], [1, 4, 0]]])
  const f = new Fold([log, readLog('orders', ID, 1, logBytes(1, G1))])
  const says = (index: number, count = 0): (number | undefined)[] => [P3, P4].map((s) => f.placed([{ group: 0, ...entry(index, count) }]).get(s)?.seq)
  assert.deepEqual([says(0), says(1), says(2, 1), says(2, 2), says(2), says(3), says(4)], [[0, 0], [0, 0], [1, 0], [1, 1], [1, 2], [1, 2], [2, 2]])
  assert.equal(f.placed([{ group: 0, ...entry(4) }]).get(P0), undefined, 'a group it does not name')
  assert.deepEqual([P3, P4].map((s) => f.placed(at(P3, 1)).get(s)?.seq), [1, undefined])
})

test('F-02, field by field: a done write whose record has another row, value, stream or number; a refusal after the attempt applied', () => {
  const edit = (f: (w: { row: string, value: number, stream: bigint | null, number: bigint | null }) => void) => (h: History) => {
    const w = h.writes[2]
    if (w !== undefined) f(w as unknown as { row: string, value: number, stream: bigint | null, number: bigint | null })
  }
  red(seed({ history: edit((w) => { w.row = 'p9' }) }), 'F-02', /row p9 of 7 told done/)
  red(seed({ history: edit((w) => { w.value = 8 }) }), 'F-02', /row p3 of 8 told done/)
  red(seed({ history: edit((w) => { w.stream = S2 }) }), 'F-02', /row p3 of 7 told done .* \(stream 123456789ab, number 2\)/)
  red(seed({ history: edit((w) => { w.number = 3n }) }), 'F-02', /row p3 of 7 told done/)
  red(seed({ g0: [...G0, { time: 1030, records: [refusal(3, S1, 2, 'p3', 61)] }] }), 'F-02', /record 2 refuses the attempt record 1 applied/)
})

test('a picture\'s row at another version than the fold\'s, with the right value', () => {
  red(seed({ frames: (w) => { w.sent(1, frame(sub(1, 0))); w.handed(1, frame(snap(1, [row('p3', 2, 5)], [at(P3, 1)]))) } }), 'M-flow', /picture's row p3 is 5 at sequence 2, the fold's 5 at sequence 1/)
})

test('M-flow reads each record\'s bytes, its group, its row on a partition, and a resume\'s records before its start', () => {
  const run = (timeStep: number, ...records: LogRecord[]): RunIn => ({ timeStep, records })
  const whole = (w: Watch, from: number | null, ...runs: RunIn[]): void => {
    w.sent(1, frame(sub(1, 0, from)))
    w.handed(1, frame(delta(1, [at(P3, 2)], runs)))
  }
  // At p3's slot and sequence 2, another stream, number and value than the log's.
  red(seed({ frames: (w) => whole(w, null, run(1000, change(1, S1, 1, 'p3', 5)), run(10, change(2, S2, 9, 'p3', 99))) }), 'M-flow', /slot 1876 sequence 2 is not the log's record there \(group 0 record 1\)/)
  red(seed({ frames: (w) => whole(w, null, run(1005, change(1, S2, 1, 'p0', 2))) }), 'M-flow', /a record of slot 3181 sequence 1 the group's log does not hold/)
  // A resume from p3 at 1: sequence 1 may come again in the run that joins, never after.
  checkSeed(seed({ frames: (w) => whole(w, 1, run(1000, change(1, S1, 1, 'p3', 5)), run(10, change(2, S1, 2, 'p3', 7))) }))
  red(seed({ frames: (w) => { w.sent(1, frame(part(1, 'p3', [at(P3, 1)]))); w.handed(1, frame(delta(1, [at(P3, 2)], [run(1010, change(2, S1, 2, 'p3', 7)), run(0, change(1, S1, 1, 'p3', 5))], true))) } }), 'M-flow', /sequence 1, from before its start, in a run after one past it/)
  // A partition's link: its row's records alone; p4 has none in the log.
  checkSeed(seed({ frames: (w) => { w.sent(1, frame(part(1, 'p4'))); w.handed(1, frame(snap(1, [], [at(P4, 0)], true))) } }))
  red(seed({ frames: (w) => { w.sent(1, frame(part(1, 'p4'))); w.handed(1, frame(snap(1, [], [at(P4, 0)], true))); w.handed(1, frame(delta(1, [at(P3, 1)], [run(1000, change(1, S1, 1, 'p3', 5))], true))) } }), 'M-flow', /a record of row p3 on a link of row p4/)
  checkSeed(seed({ frames: (w) => { w.sent(1, frame(part(1, 'p3'))); w.handed(1, frame(snap(1, [row('p3', 1, 5)], [at(P3, 1)], true))); w.handed(1, frame(delta(1, [at(P3, 2)], [run(1010, change(2, S1, 2, 'p3', 7))], true))) } }))
})

test('after the heal a subscription still open has every record of its log after its start; one ended need not', () => {
  const pic = (w: Watch): void => {
    w.sent(1, frame(sub(1, 0)))
    w.handed(1, frame(snap(1, [row('p3', 1, 5)], [at(P3, 1)])))
  }
  red(seed({ frames: pic }), 'M-flow', /after the heal, link 1 sub 1, open, has 0 of the 1 records of orders group 0 after its start, the next slot 1876 sequence 2/)
  checkSeed(seed({ frames: (w) => { pic(w); w.handed(1, frame(end(1, 143))) } }))
  checkSeed(seed({ frames: (w) => { pic(w); w.sent(1, frame(end(1, 143))) } }))
  checkSeed(seed({ frames: (w) => { pic(w); w.down(1) } }))
})

test('M-rows on each link\'s last state: its place at the log\'s last record of each slot, its rows the fold\'s there', () => {
  const final = (rows: [string, unknown][], place: Place, partOf: string | null = null): Final[] => [{ process: PROCESS, resource: 'orders', part: partOf, rows: new Map(rows), place }]
  red(seed({ finals: final([['p3', 7], ['p0', 2]], placeAt(2, 1)) }), 'M-rows', /orders ends at sequence 1 in slot 3181, where the log's last record is at 2/)
  red(seed({ finals: final([['p3', 5], ['p0', 2]], placeAt(2, 2)) }), 'M-rows', /orders, after the heal, row p3 is 5, the fold's 7/)
  checkSeed(seed({ finals: final([['p3', 7]], at(P3, 2), 'p3') }))
  red(seed({ finals: final([['p3', 5]], at(P3, 1), 'p3') }), 'M-rows', /orders \(the link on row p3\) ends at sequence 1 in slot 1876/)
})

test('a partition\'s callbacks: its one slot, its row', () => {
  const cb = (h: History, place: Place, rows: [string, unknown][], diff: DiffEntry[]): void => {
    h.callback({ process: PROCESS, resource: 'orders', part: 'p3', first: true, time: undefined, place, rows: new Map(rows), diff })
  }
  checkSeed(seed({ history: (h) => cb(h, at(P3, 1), [['p3', 5]], [{ type: 'add', key: 'p3', row: 5, prev: undefined, version: v(1) }]) }))
  red(seed({ history: (h) => cb(h, placeAt(1, 1), [['p3', 5]], [{ type: 'add', key: 'p3', row: 5, prev: undefined, version: v(1) }]) }), 'M-cover', /orders \(the link on row p3\) has a place of 2 groups, not its row's slot/)
  red(seed({ history: (h) => cb(h, at(P3, 1), [['p3', 5], ['p0', 2]], [{ type: 'add', key: 'p3', row: 5, prev: undefined, version: v(1) }]) }), 'M-rows', /orders \(the link on row p3\) holds row p0/)
  // A link made again: its first call starts afresh, its row an add at the version the last link
  // held.
  const again = (first: boolean) => (h: History): void => {
    cb(h, at(P3, 1), [['p3', 5]], [{ type: 'add', key: 'p3', row: 5, prev: undefined, version: v(1) }])
    h.callback({ process: PROCESS, resource: 'orders', part: 'p3', first, time: undefined, place: at(P3, 1), rows: new Map([['p3', 5]]), diff: [{ type: 'add', key: 'p3', row: 5, prev: undefined, version: v(1) }] })
  }
  checkSeed(seed({ history: again(true) }))
  red(seed({ history: again(false) }), 'F-04', /an entry for orders \(the link on row p3\) row p3, whose version did not move/)
})

test('TEST-13 orders only a write answered strictly before another is invoked, and wants a later version, not an equal one', () => {
  // p3's first write invoked at the tick its second is told done: not ordered, so green.
  checkSeed(seed({ history: (h) => { const [a, , c] = h.writes; if (a !== undefined && c !== undefined) { (a as { invoked: number }).invoked = 12; c.answered = 12 } } }))
  // A second op of p3's second attempt, invoked after the first was told done, told done at the same version.
  red(seed({
    history: (h) => {
      h.at = 13
      const twin = h.invokeWrite({ process: PROCESS, resource: 'orders', row: 'p3', slot: P3, value: 7, guard: v(1), stream: S1, number: 2n })
      h.at = 15
      h.answerWrite(twin, { done: true, version: parts(2), text: v(2) })
    },
  }), 'TEST-13', /invoked at tick 13 is done at .*, not past .*, told at tick 12/)
})

test('M-ryw and M-inside, as the app calls them', () => {
  const w = 'a write to orders row p3'
  const done = { process: 1, resource: 'orders', row: 'p3', at: 12, version: parts(2) }
  assert.equal(rywFault(done, 'the selection holding it', parts(2)), null)
  assert.equal(rywFault(done, 'the selection holding it', parts(1))?.message, 'monitor: M-ryw: client 1: a write to orders row p3 told done at sequence 2, where the selection holding it is at sequence 1')
  assert.match(rywFault(done, 'the partition link\'s cursor', undefined)?.message ?? '', /where the partition link's cursor is at no place$/)
  // A whole link's cursor, at the seed's end.
  checkSeed(seed({ history: (h) => { h.dones.push({ ...done, place: placeAt(2, 0) }) } }))
  red(seed({ history: (h) => { h.dones.push({ ...done, place: placeAt(1, 2) }) } }), 'M-ryw', /row p3 told done at sequence 2, where the whole link's cursor is at sequence 1/)
  const fe = (code: unknown, outcome: unknown = 'refused', hint: unknown = 'Read it again.') => ({ isFeroError: true, code, outcome, hint, text: '' })
  assert.equal(insideFault(1, fe('conflict'), w), null)
  assert.equal(insideFault(1, fe('timeout', 'unknown'), w), null)
  assert.match(insideFault(1, { isFeroError: false, code: undefined, outcome: undefined, hint: undefined, text: 'Error: x' }, w) ?? '', /^monitor: M-inside: client 1: a write to orders row p3 failed with no FeroError: Error: x$/)
  for (const code of ['no-leader', 'moved', 'empty', 'code 148', 'code 159']) assert.match(insideFault(1, fe(code), w) ?? '', /failed with code/, code)
  assert.equal(insideFault(1, fe('code 160'), w), null)
  assert.match(insideFault(1, fe('conflict', 'done'), w) ?? '', /outcome done/)
  assert.match(insideFault(1, fe('conflict', 'refused', ''), w) ?? '', /hint ""/)
})

test('a cursor\'s text is read strictly: its one base64url form, a place of one slot or of groups, no byte after', () => {
  const text = (place: Place, extra: number[] = []): string => {
    const w = new Writer(64)
    putCursor(w, { resource: ID, incarnation: 0, place })
    for (const b of extra) w.u8(b)
    return Buffer.from(w.copy()).toString('base64url')
  }
  for (const place of [at(5, 2), placeAt(2, 7), [{ group: 1, ...entry(9, 3) }]]) assert.deepEqual(placeOfCursor(text(place)), place)
  const good = text(at(5, 2))
  assert.throws(() => placeOfCursor(`${good}=`), /one base64url form/)
  // Node's reader takes the standard alphabet too: a 0xfb byte is `+` there, `-` in base64url.
  let seq = 0
  while (!text(at(5, seq)).includes('-')) seq++
  assert.throws(() => placeOfCursor(text(at(5, seq)).replace(/-/g, '+')), /one base64url form/)
  assert.throws(() => placeOfCursor(text(at(5, 1), [0])), /bytes after its place/)
})

// The calls (client DESIGN 5.1). They go to a second resource, `totals`, whose group 0 holds
// the take records, so `orders`' monitors read the seed as before. Three calls: `stamp` on p3,
// told done (stream S1, number 1, call id 1); `boom` on p4, told threw (number 1, call id 2); and
// `fan` on the root, told done (number 0, call id 3). Each sends one ASK on link 2 and is
// answered there.
const take = (seq: number, stream: bigint, number: number, row: string): LogRecord => ({
  seq, more: NONE, tail: NONE,
  body: { kind: 'outcome', numbers: { stream, number, floor: 0 }, rows: [row], outcome: { kind: 'call-taken' } },
})
const T0: BatchIn[] = [{ time: 1000, resource: OTHER, records: [take(1, S1, 1, 'p3')] }, { time: 1010, resource: OTHER, records: [take(1, S1, 1, 'p4')] }]
const callAsk = (n: number, number: number, callId: number, row: string | null) => (w: Writer) => putAsk(w, {
  ask: n, kind: 'call', resource: OTHER, check: null, numbers: { stream: S1, number, floor: 0, before: 0 }, copy: 0, callId, timeLeft: 5000, stage: 0,
  rows: row === null ? [] : [row], path: [], item: null, call: { method: 'stamp', arg: 1 },
})
const answer = (n: number, code: number) => (w: Writer) => putAnswer(w, {
  ask: n, stage: 0, code, version: null, skipped: false, retryAfter: code === RETRY ? 10 : null, where: null, current: null,
  reason: code === THREW ? 'boom' : null, result: code === 0 ? { value: 'totals.p3' } : null, check: null, home: null,
})

interface CallPlant {
  takes?: BatchIn[]
  /** The calls' frames after the seed's, in place of one ASK and one answer each on link 2. */
  frames?: (w: Watch, h: History) => void
  history?: (h: History) => void
}

const callFrames = (w: Watch, h: History): void => {
  h.at = 30
  w.sent(2, frame(callAsk(1, 1, 1, 'p3'), callAsk(2, 1, 2, 'p4'), callAsk(3, 0, 3, null)))
  h.at = 32
  w.handed(2, frame(answer(1, 0), answer(2, THREW), answer(3, 0)))
}

/** The seed with its calls, with one plant or none. */
const callSeed = (plant: CallPlant = {}): SeedView => {
  const view = seed({
    frames: (w, h) => { seedFrames(w, h); (plant.frames ?? callFrames)(w, h) },
    history: (h) => {
      h.at = 30
      const a = h.invokeCall({ process: PROCESS, resource: 'totals', row: 'p3', slot: P3, method: 'stamp', arg: 1, stream: S1, number: 1n, call: 1 })
      const b = h.invokeCall({ process: PROCESS, resource: 'totals', row: 'p4', slot: P4, method: 'boom', arg: 2, stream: S1, number: 1n, call: 2 })
      const c = h.invokeCall({ process: PROCESS, resource: 'totals', row: null, slot: null, method: 'fan', arg: 3, stream: S1, number: 0n, call: 3 })
      h.at = 32
      h.answerCall(a, { ok: true, value: 'totals.p3' })
      h.answerCall(b, { ok: false, code: 'threw', outcome: 'refused' })
      h.answerCall(c, { ok: true, value: 'totals.p3' })
      plant.history?.(h)
    },
  })
  const t = plant.takes ?? T0
  const totals = new Fold([readLog('totals', OTHER, 0, logBytes(0, t.filter((b) => b.group !== 1))), readLog('totals', OTHER, 1, logBytes(1, t.filter((b) => b.group === 1)))])
  return { ...view, folds: new Map([...view.folds, ['totals', totals]]) }
}

test('the calls\' seed as made is green; CL7 counts its three calls, each still with one copy', () => {
  assert.deepEqual(callSeed().watches[0]?.calls.get(callKey(S1, 2))?.first, { code: THREW, at: 32 })
  assert.deepEqual(checkSeed(callSeed()), { calls: 3, still: 3, copies: 3 })
})

test('the history\'s call lines: its invoke with the method and argument, its end, a root call keyed by its resource', () => {
  const lines = callSeed().history.text().trim().split('\n').map((l) => JSON.parse(l) as Record<string, unknown>).filter((l) => l.f === 'call')
  const s1 = S1.toString(16).padStart(16, '0')
  assert.deepEqual(lines[0], { process: PROCESS, type: 'invoke', f: 'call', key: 'totals/p3', value: ['stamp', 1], version: null, stream: s1, slot: P3, number: '1', at: 30 })
  assert.deepEqual(lines[2], { process: PROCESS, type: 'invoke', f: 'call', key: 'totals', value: ['fan', 3], version: null, stream: s1, slot: null, number: '0', at: 30 })
  assert.deepEqual(lines.slice(3).map((l) => [l.type, l.key, l.value]), [['ok', 'totals/p3', 'totals.p3'], ['fail', 'totals/p4', 'threw'], ['ok', 'totals', 'totals.p3']])
  const h = new History()
  const op = h.invokeCall({ process: 1, resource: 'totals', row: 'p0', slot: P0, method: 'stamp', arg: 4, stream: null, number: null, call: null })
  h.answerCall(op, { ok: false, code: 'unknown', outcome: 'unknown' })
  h.answerCall(op, { ok: true, value: 'late' })
  assert.deepEqual(h.text().trim().split('\n').map((l) => JSON.parse(l) as Record<string, unknown>).map((l) => [l.type, l.value, l.stream]), [['invoke', ['stamp', 4], null], ['info', 'unknown', null]])
  assert.equal(op.reactions, 2)
})

test('M-finish: a call with two reactions, a call with none', () => {
  red(callSeed({ history: (h) => { const c = h.calls[0]; if (c !== undefined) c.reactions = 2 } }), 'M-finish', /call stamp\(1\) on totals\.p3 had 2 reactions/)
  red(callSeed({ history: (h) => { h.invokeCall({ process: PROCESS, resource: 'totals', row: 'p0', slot: P0, method: 'stamp', arg: 5, stream: S1, number: 1n, call: 4 }) } }), 'M-finish', /call stamp\(5\) on totals\.p0 had 0 reactions/)
})

test('F-02\'s call half: a done call with no take record, a threw call with two, one with no copy out taken, a done call never sent, a root call taken, a take record applied again', () => {
  // stamp's take record in another slot: none in its own.
  red(callSeed({ takes: [{ time: 1000, resource: OTHER, records: [take(1, S1, 1, 'p0')], group: 1 }, T0[1] as BatchIn] }), 'F-02', /call stamp\(1\) on totals\.p3 told done has 0 take records in slot/)
  // boom's take record under another number.
  red(callSeed({ takes: [T0[0] as BatchIn, { time: 1010, resource: OTHER, records: [take(1, S1, 2, 'p4')] }] }), 'F-02', /call boom\(2\) on totals\.p4 told threw has 0 take records/)
  // stamp's ASK never sent and the call told unknown, but taken.
  const unknown = (h: History): void => { const c = h.calls[0]; if (c !== undefined) c.answer = { ok: false, code: 'unknown', outcome: 'unknown' } }
  red(callSeed({ history: unknown, frames: (w, h) => { h.at = 30; w.sent(2, frame(callAsk(2, 1, 2, 'p4'), callAsk(3, 0, 3, null))); h.at = 32; w.handed(2, frame(answer(2, THREW), answer(3, 0))) } }), 'F-02', /call stamp\(1\) on totals\.p3 told unknown sent no copy, and has a take record/)
  // stamp and fan told done, with no copy on the frames and no take record: neither was sent.
  const noStamp = (w: Watch, h: History): void => { h.at = 30; w.sent(2, frame(callAsk(2, 1, 2, 'p4'), callAsk(3, 0, 3, null))); h.at = 32; w.handed(2, frame(answer(2, THREW), answer(3, 0))) }
  red(callSeed({ frames: noStamp, takes: [T0[1] as BatchIn] }), 'F-02', /call stamp\(1\) on totals\.p3 told done sent no copy on its client's frames/)
  const noFan = (w: Watch, h: History): void => { h.at = 30; w.sent(2, frame(callAsk(1, 1, 1, 'p3'), callAsk(2, 1, 2, 'p4'))); h.at = 32; w.handed(2, frame(answer(1, 0), answer(2, THREW))) }
  red(callSeed({ frames: noFan }), 'F-02', /call fan\(3\) on totals told done sent no copy on its client's frames/)
  // The root call's number 0 taken in a slot.
  red(callSeed({ takes: [...T0, { time: 1020, resource: OTHER, records: [take(2, S1, 0, 'p3')] }] }), 'F-02', /call fan\(3\) on totals, a root call told done, has a take record/)
  // stamp taken twice: the log's own walk names it.
  red(callSeed({ takes: [...T0, { time: 1020, resource: OTHER, records: [take(2, S1, 1, 'p3')] }] }), 'F-02', /applies the attempt of record 0 again/)
  // A call told unknown may have no take record, or one.
  checkSeed(callSeed({ takes: [T0[1] as BatchIn], history: (h) => { const c = h.calls[0]; if (c !== undefined) c.answer = { ok: false, code: 'unknown', outcome: 'unknown' } } }))
  checkSeed(callSeed({ history: (h) => { const c = h.calls[0]; if (c !== undefined) c.answer = { ok: false, code: 'unknown', outcome: 'unknown' } } }))
})

test('M-order: a call told done changes its row before its writer\'s later asks do', () => {
  // stamp(1) on p3, then its client's write of 9 there, number 2.
  const then = (value: number, seq: number) => (h: History): void => {
    const w = h.invokeWrite({ process: PROCESS, resource: 'totals', row: 'p3', slot: P3, value, guard: null, stream: S1, number: 2n })
    h.answerWrite(w, { done: true, version: parts(seq), text: v(seq) })
  }
  const late = { time: 1000, resource: OTHER, records: [take(1, S1, 1, 'p3'), change(2, S1, 2, 'p3', 9), change(3, 0n, 3, 'p3', 1)] }
  red(callSeed({ takes: [late, T0[1] as BatchIn], history: then(9, 2) }), 'M-order', /call stamp\(1\) on totals\.p3 told done changed its row at sequence 3, after its writer's later ask 2 did at 2/)
  const right = { time: 1000, resource: OTHER, records: [take(1, S1, 1, 'p3'), change(2, 0n, 2, 'p3', 1), change(3, S1, 2, 'p3', 9)] }
  assert.equal(behindCalls(callSeed({ takes: [right, T0[1] as BatchIn], history: then(9, 3) })), 1)
  // A value two asks have tells nothing.
  const shared = { time: 1000, resource: OTHER, records: [take(1, S1, 1, 'p3'), change(2, 0n, 2, 'p3', 1), change(3, S1, 2, 'p3', 1)] }
  assert.equal(behindCalls(callSeed({ takes: [shared, T0[1] as BatchIn], history: then(1, 3) })), 0)
})

test('alone: an add writes right after what it read, a twice its two values together, and a boom leaves nothing', () => {
  // Two more calls on p3, after the seed's own: `add(5)`, then `twice(7)`.
  const more = (was: unknown) => (h: History): void => {
    const call = (method: string, arg: number, number: bigint, value: unknown): void => {
      const op = h.invokeCall({ process: PROCESS, resource: 'totals', row: 'p3', slot: P3, method, arg, stream: S1, number, call: Number(number) + 3 })
      h.answerCall(op, { ok: true, value })
    }
    call('add', 5, 2n, { at: 'totals.p3', was, now: 2006 })
    call('twice', 7, 3n, 'totals.p3')
  }
  const log = (...values: number[]): BatchIn[] => [{ time: 1000, resource: OTHER, records: values.map((x, k) => change(k + 1, S2, k + 1, 'p3', x)) }]
  const held = (was: unknown, ...values: number[]): number => aloneCalls(callSeed({ takes: log(...values), history: more(was) }))
  const no = (was: unknown, says: RegExp, ...values: number[]): void => { assert.throws(() => held(was, ...values), says) }
  assert.equal(held(1, 1, 2006, 7, 8), 3)
  assert.equal(held(0, 2006, 7, 8), 3, 'a row not there reads 0')
  no(1, /monitor: alone: client 3: a call add\(5\) on totals\.p3 read 1 and wrote 2006, which no version of its row is right after/, 1, 9, 2006, 7, 8)
  no(1, /a call twice\(7\) on totals\.p3 did not write 7 and 8 one right after the other/, 1, 2006, 7, 9, 8)
  const kept = { time: 1000, resource: OTHER, records: [change(1, S2, 1, 'p4', 2)] }
  assert.throws(() => aloneCalls(callSeed({ takes: [kept] })), /a call boom\(2\) on totals\.p4 threw, and its row holds what it wrote at sequence 1/)
})

test('CL7: a still call with two copies is red; one answered retry first, or whose link went down, is not still', () => {
  // stamp sent twice on its link, then answered done: red.
  const twice = (w: Watch, h: History): void => { callFrames(w, h); h.at = 31; w.sent(2, frame(callAsk(4, 1, 1, 'p3'))) }
  red(callSeed({ frames: (w, h) => { h.at = 30; w.sent(2, frame(callAsk(1, 1, 1, 'p3'))); h.at = 31; w.sent(2, frame(callAsk(4, 1, 1, 'p3'), callAsk(2, 1, 2, 'p4'), callAsk(3, 0, 3, null))); h.at = 32; w.handed(2, frame(answer(4, 0), answer(2, THREW), answer(3, 0))) } }), 'CL7', /still call \(stream 123456789ab, call 1, answered 0\) sent 2 copies/)
  // A copy after its first answer ended it counts too.
  red(callSeed({ frames: twice }), 'CL7', /sent 2 copies/)
  // Answered retry first, then sent again and told done: not still.
  const retry = (w: Watch, h: History): void => {
    h.at = 30
    w.sent(2, frame(callAsk(1, 1, 1, 'p3'), callAsk(2, 1, 2, 'p4'), callAsk(3, 0, 3, null)))
    h.at = 31
    w.handed(2, frame(answer(1, RETRY), answer(2, THREW), answer(3, 0)))
    w.sent(2, frame(callAsk(4, 1, 1, 'p3')))
    h.at = 32
    w.handed(2, frame(answer(4, 0)))
  }
  assert.deepEqual(checkSeed(callSeed({ frames: retry })), { calls: 3, still: 2, copies: 2 })
  // Its link went down with the copy unanswered, then sent on link 3: not still.
  const lost = (w: Watch, h: History): void => {
    h.at = 30
    w.sent(2, frame(callAsk(1, 1, 1, 'p3'), callAsk(2, 1, 2, 'p4'), callAsk(3, 0, 3, null)))
    h.at = 31
    w.handed(2, frame(answer(2, THREW), answer(3, 0)))
    w.down(2)
    w.sent(3, frame(callAsk(1, 1, 1, 'p3')))
    h.at = 32
    w.handed(3, frame(answer(1, 0)))
  }
  assert.deepEqual(checkSeed(callSeed({ frames: lost })), { calls: 3, still: 2, copies: 2 })
  // A link down after the answer leaves it still.
  assert.deepEqual(checkSeed(callSeed({ frames: (w, h) => { callFrames(w, h); w.down(2) } })), { calls: 3, still: 3, copies: 3 })
})

// `churn` (client DESIGN 5.1): a remove of a row not there is logged as a record with no
// change and told done at the row's version as it stood (`judged-writes.4`), 0 before its first
// change. Two such removes of p4, then a read of p4 from that floor, absent.
const S3 = 0x0abc_def0_1234n
const NOTHING: BatchIn = { time: 1030, records: [nothing(1, S3, 1, 'p4'), nothing(2, S3, 2, 'p4')] }
const removes = (told: [number, number] = [0, 0], read: unknown = undefined, g0: BatchIn[] = [...G0, NOTHING]): SeedView => seed({
  g0,
  frames: (w, h) => {
    seedFrames(w, h)
    h.at = 30
    w.handed(1, frame(delta(1, [at(P4, 2)], [{ index: 3, timeStep: 20, records: NOTHING.records }])))
  },
  history: (h) => {
    h.at = 24
    const a = h.invokeWrite({ process: PROCESS, resource: 'orders', row: 'p4', slot: P4, value: undefined, guard: null, stream: S3, number: 1n })
    h.at = 26
    h.answerWrite(a, { done: true, version: parts(told[0]), text: v(told[0]) })
    h.at = 27
    const b = h.invokeWrite({ process: PROCESS, resource: 'orders', row: 'p4', slot: P4, value: undefined, guard: null, stream: S3, number: 2n })
    const r = h.invokeRead({ process: PROCESS, resource: 'orders', row: 'p4', slot: P4, floor: parts(told[0]) })
    h.at = 30
    h.answerWrite(b, { done: true, version: parts(told[1]), text: v(told[1]) })
    h.at = 31
    h.answerRead(r, { ok: true, value: read })
  },
  finals: [{ process: PROCESS, resource: 'orders', part: null, rows: new Map<string, unknown>([['p3', 7], ['p0', 2]]), place: placeAt(3, 2) }],
})

test('a remove of nothing: F-02 finds its record with no change, TEST-13 takes two at one version, M-mono reads the row absent at version 0', () => {
  checkSeed(removes())
  // Told a version the row never stood at; or with no record of its own in the log.
  red(removes([1, 1]), 'F-02', /row p4 of absent told done at .*, where the log holds a outcome of row p4/)
  red(removes([0, 0], undefined, [...G0, { time: 1030, records: [nothing(1, S3, 1, 'p4')] }]), 'F-02', /row p4 of absent told done/)
  // A read from that floor that gives a value no version of p4 holds.
  red(removes([0, 0], 5), 'M-mono', /read of orders row p4 gave 5/)
  // A record with no change for a row that was there (set to 5 at sequence 1).
  const S4 = 0x0444_4444_4444n
  red(removes([1, 1], undefined, [...G0, { time: 1030, records: [change(1, S4, 1, 'p4', 5), nothing(2, S3, 1, 'p4'), nothing(3, S3, 2, 'p4')] }]), 'F-02', /row p4 of absent told done at .*, where the log holds a change of row p4 to 5/)
  // A remove told refused whose attempt has its record with no change.
  red(seed({
    g0: [...G0, NOTHING],
    history: (h) => {
      h.at = 24
      const a = h.invokeWrite({ process: PROCESS, resource: 'orders', row: 'p4', slot: P4, value: undefined, guard: null, stream: S3, number: 1n })
      h.at = 26
      h.answerWrite(a, { done: false, code: 'conflict', outcome: 'refused' })
    },
  }), 'F-02', /row p4 told refused \(conflict\) has a change record at sequence 1/)
})

// CL3's count of SUBs (client DESIGN 5.5), on the client's frames at the seed's end.
test('CL3: a row\'s SUB inside a ready whole, a second SUB of a whole; a whole ended in the same turn as the row\'s SUB frees it', () => {
  const after = (put: (w: Watch, h: History) => void) => (w: Watch, h: History): void => { seedFrames(w, h); put(w, h) }
  red(seed({ frames: after((w, h) => { h.at = 30; w.sent(1, frame(part(5, 'p3'))) }) }), 'CL3', /a SUB of row p3 on link 1, sub 5, inside the ready whole sub 1 on link 1/)
  red(seed({ frames: after((w, h) => { h.at = 30; w.sent(2, frame(sub(5, 0))) }) }), 'CL3', /a second SUB of a whole on link 2, sub 5, while sub 1 on link 1 is open/)
  // The client ends its whole and the row subscribes on another link in one turn, its SUB's frame
  // drained first (seen on `churn` seed 80): green.
  const turn = after((w, h) => {
    h.at = 30
    w.sent(2, frame(part(5, 'p3', [at(P3, 2)])))
    w.sent(1, frame(end(1, END_CODE)))
    h.at = 31
    w.handed(2, frame(snap(5, [row('p3', 2, 7)], [at(P3, 2)], true)))
  })
  checkSeed(seed({ frames: turn }))
  // In one tick, the row's SUB and then the whole's picture is green (seen on `grouped` seed 92); the picture first is not.
  const oneTick = (pictureFirst: boolean): string | null => {
    const w = new Watch(PROCESS, () => 7)
    const picture = (): void => { w.handed(1, frame(snap(1, [row('p3', 1, 5)], [at(P3, 1)]))) }
    w.sent(1, frame(sub(1, 0)))
    if (pictureFirst) picture()
    w.sent(2, frame(part(5, 'p3')))
    if (!pictureFirst) picture()
    return cl3Of(w)
  }
  assert.equal(oneTick(false), null)
  assert.match(oneTick(true) as string, /a SUB of row p3 on link 2, sub 5, inside the ready whole/)
})

// `taken`, CL7's route and M-move (client DESIGN 5.1), each red on its planted fault.
const writeAsk = (n: number, copy: number, number = 1) => (w: Writer) => putAsk(w, {
  ask: n, kind: 'write', resource: ID, check: null, numbers: { stream: S1, number, floor: 0, before: 0 }, copy, callId: 1, timeLeft: 5000, stage: 0,
  rows: [], path: [], item: { kind: 'write', write: { change: { type: 'update', rows: ['p3'], path: [], at: null, value: 5 }, guard: { kind: 'none' } } }, call: null,
})
const writeAnswer = (n: number, code = 0) => (w: Writer) => putAnswer(w, {
  ask: n, stage: 0, code, version: code === 0 ? parts(1) : null, skipped: false, retryAfter: null, where: null, current: null, reason: null, result: null, check: null, home: null,
})

test('taken: a write told done by an older copy\'s answer is red; by its latest copy\'s, or before a later copy\'s answer it waited for, green', () => {
  // Write p3 to 5 (stream S1, number 1) goes as ask 10, then again as ask 11; it is told done at 3.
  const copies = (answered: number) => (w: Watch, h: History): void => {
    seedFrames(w, h)
    h.at = 1
    w.sent(5, frame(writeAsk(10, 0)))
    h.at = 2
    w.sent(5, frame(writeAsk(11, 1)))
    h.at = 3
    w.handed(5, frame(writeAnswer(answered)))
  }
  red(seed({ frames: copies(10) }), 'taken', /write to orders row p3 was told done at 3, an answer no copy then its latest had by then \(first handed at 3, an older copy\)/)
  checkSeed(seed({ frames: copies(11) }))
  // The latest copy's done came at 3 and the history's at 3: green; its done only at 4, after the history's: red.
  const late = (w: Watch, h: History): void => { copies(10)(w, h); h.at = 4; w.handed(5, frame(writeAnswer(11))) }
  red(seed({ frames: late }), 'taken', /told done at 3/)
  // An answer other than `done` waits for nothing, so it is held to its copy's tick. Write p3 to 5
  // again (stream S1, number 9), ask 12, refused `bad-shape` at 5, told at 5 or 6.
  const refused = (told: number) => (w: Watch, h: History): void => {
    seedFrames(w, h)
    h.at = 4
    const op = h.invokeWrite({ process: PROCESS, resource: 'orders', row: 'p3', slot: P3, value: 5, guard: null, stream: S1, number: 9n })
    w.sent(5, frame(writeAsk(12, 0, 9)))
    h.at = 5
    w.handed(5, frame(writeAnswer(12, 5)))
    h.at = told
    h.answerWrite(op, { done: false, code: 'bad-shape', outcome: 'refused' })
  }
  checkSeed(seed({ frames: refused(5) }))
  red(seed({ frames: refused(6) }), 'taken', /told bad-shape at 6, an answer no copy then its latest had by then/)
})

test('CL7: a still path call whose copy went elsewhere than its routes named is red; a root call is not held so', () => {
  const routed = (target: string) => (w: Watch, h: History): void => {
    w.addresses.set(2, 'b')
    w.targets = new Map([[callKey(S1, 1), target], [callKey(S1, 3), 'c']])
    callFrames(w, h)
  }
  red(callSeed({ frames: routed('a') }), 'CL7', /a still path call \(stream 123456789ab, call 1\) went to b, where its routes named a/)
  assert.deepEqual(checkSeed(callSeed({ frames: routed('b') })), { calls: 3, still: 3, copies: 3 })
})

/** The seed is not red by `monitor`: green, or red by another. */
const notRed = (view: SeedView, monitor: string, what: string): void => {
  try {
    checkSeed(view)
  } catch (e) {
    assert.ok(e instanceof MonitorRed && e.monitor !== monitor, `${what}: ${String(e)}`)
  }
}

test('M-move: after a subscription with a picture was sent away, a SUB with no cursor; after END retry or backpressure or a lost link, a SUB back to that server', () => {
  const after = (put: (w: Watch, h: History) => void) => (w: Watch, h: History): void => {
    w.members = 3
    w.addresses.set(1, 'a')
    w.addresses.set(2, 'b')
    seedFrames(w, h)
    put(w, h)
    // The new SUB ends, so nothing is left open after the heal.
    h.at = 40
    w.sent(2, frame(end(3, END_CODE)))
    w.sent(1, frame(end(3, END_CODE)))
  }
  const lost = (from: number | null) => after((w, h) => { h.at = 30; w.down(1); h.at = 31; w.sent(2, frame(sub(3, 0, from))) })
  red(seed({ frames: lost(null) }), 'M-move', /sub 3 on link 2 went with no cursor after sub 1, which had a picture, was sent away \(link 0\)/)
  notRed(seed({ frames: lost(2) }), 'M-move', 'a cursor')
  // A picture of the tick its link was lost in, and a run after it, are not taken if it is behind what the client had seen: by now p3 at 2.
  const behind = frame(snap(5, [row('p3', 1, 5)], [at(P3, 1)], true), delta(5, [at(P3, 2)], [{ timeStep: 1010, records: [change(2, S1, 2, 'p3', 7)] }], true))
  const cut = (at3: number, picture = behind) => after((w, h) => {
    w.addresses.set(3, 'c')
    h.at = 28; w.sent(3, frame(part(5, 'p3')))
    h.at = at3; w.handed(3, picture)
    h.at = 30; w.down(3); h.at = 31; w.sent(2, frame(part(4, 'p3')))
    h.at = 40; w.sent(2, frame(end(4, END_CODE)))
  })
  red(seed({ frames: cut(29) }), 'M-move', /sub 4 on link 2 went with no cursor after sub 5, which had a picture/)
  notRed(seed({ frames: cut(30) }), 'M-move', 'a picture behind, and a run, of its link\'s last tick')
  red(seed({ frames: cut(30, frame(snap(5, [row('p3', 2, 7)], [at(P3, 2)], true))) }), 'M-move', /sub 4 on link 2 went with no cursor after sub 5, which had a picture/)
  const back = (link: number, members: number) => after((w, h) => { w.members = members; h.at = 30; w.handed(1, frame(end(1, 142))); h.at = 31; w.sent(link, frame(sub(3, 0, 2))) })
  red(seed({ frames: back(1, 3) }), 'M-move', /sub 3 went back to a, which ended sub 1 with END retry, while 2 member\(s\) were not left/)
  // The app ended its link and made it again: a new selection, held to nothing before it.
  const remade = after((w, h) => { h.at = 30; w.down(1); h.at = 31; w.appEnded('orders', null); w.sent(2, frame(sub(3, 0))) })
  notRed(seed({ frames: remade }), 'M-move', 'a selection made again')
  // Another resource's end is not its own.
  const other = after((w, h) => { h.at = 30; w.down(1); h.at = 31; w.appEnded('rooms', null); w.sent(2, frame(sub(3, 0))) })
  red(seed({ frames: other }), 'M-move', /sub 3 on link 2 went with no cursor/)
  for (const [link, members] of [[2, 3], [1, 1]] as const) {
    notRed(seed({ frames: back(link, members) }), 'M-move', `link ${link}, members ${members}`)
  }
  // The bound on the servers left: a link lost while the selection had no SUB out counts, so with
  // two members both may be left and the client may have cleared its record; one lost while a SUB
  // was out on another link does not count.
  const waited = (down: number) => after((w, h) => { w.members = 2; w.addresses.set(3, 'b'); h.at = down; w.down(3); h.at = 30; w.handed(1, frame(end(1, 142))); h.at = 31; w.sent(1, frame(sub(3, 0, 2))) })
  notRed(seed({ frames: waited(30) }), 'M-move', 'a link lost while it waited')
  // Before its first SUB the selection may have waited on a link lost then (the bound before this
  // counted links lost from the first SUB on, and was red here).
  notRed(seed({ frames: waited(0) }), 'M-move', 'a link lost before the first SUB')
  red(seed({ frames: waited(20) }), 'M-move', /went back to a, which ended sub 1 with END retry, while 1 member\(s\) were not left/)
  // Once the bound held every member, the selection is not held again: here link 2's server, then 1's.
  const twice = after((w, h) => {
    w.members = 2
    h.at = 30; w.handed(1, frame(end(1, 142))); h.at = 31; w.sent(2, frame(sub(3, 0, 2)))
    h.at = 33; w.handed(2, frame(end(3, 142))); h.at = 34; w.sent(1, frame(sub(4, 0, 2)))
    h.at = 36; w.handed(1, frame(end(4, 142))); h.at = 37; w.sent(1, frame(sub(3, 0, 2)))
  })
  notRed(seed({ frames: twice }), 'M-move', 'a record the client may have cleared')
  // A lost link and END backpressure leave the server as END retry does.
  const lostBack = (address: string, members: number) => after((w, h) => {
    w.members = members
    w.addresses.set(3, address)
    h.at = 30; w.down(1); h.at = 31; w.sent(3, frame(sub(3, 0, 2)))
    h.at = 40; w.sent(3, frame(end(3, END_CODE)))
  })
  red(seed({ frames: lostBack('a', 3) }), 'M-move', /sub 3 went back to a, whose link it lost under sub 1, while 2 member\(s\) were not left/)
  notRed(seed({ frames: lostBack('b', 3) }), 'M-move', 'a lost link, then another server')
  notRed(seed({ frames: lostBack('a', 1) }), 'M-move', 'a lost link with one member')
  // Client 1 ends its row link and connects it again in one tick, so the app's end and the new
  // selection's first SUB share a tick. Placed by tick, the end began a new selection at the next
  // SUB too: green here only by the bound it lost, and here red only once placed among the SUBs.
  // (1) A correct client told retry three times goes back to the last server once it has left all
  // three.
  const cycled = after((w, h) => {
    w.addresses.set(3, 'c')
    h.at = 30
    w.appEnded('orders', null)
    w.sent(1, frame(end(1, END_CODE), sub(5, 0)))
    h.at = 32; w.handed(1, frame(end(5, 142)))
    h.at = 33; w.sent(2, frame(sub(6, 0, 2)))
    h.at = 35; w.handed(2, frame(end(6, 142)))
    h.at = 36; w.sent(3, frame(sub(7, 0, 2)))
    h.at = 38; w.handed(3, frame(end(7, 142)))
    h.at = 39; w.sent(3, frame(sub(8, 0, 2)))
    h.at = 40; w.sent(3, frame(end(8, END_CODE)))
  })
  notRed(seed({ frames: cycled }), 'M-move', 'an app end in the tick of the next SUB')
  // (2) After that first SUB its link is lost, and the next SUB goes back to the same server.
  const cycledBack = after((w, h) => {
    w.addresses.set(4, 'a')
    h.at = 30
    w.appEnded('orders', null)
    w.sent(1, frame(end(1, END_CODE), sub(5, 0)))
    h.at = 32; w.down(1)
    h.at = 33; w.sent(4, frame(sub(6, 0)))
    h.at = 40; w.sent(4, frame(end(6, END_CODE)))
  })
  red(seed({ frames: cycledBack }), 'M-move', /sub 6 went back to a, whose link it lost under sub 5, while 2 member\(s\) were not left/)
  // (`.20`) A subscription that carried a cursor and had nothing yet, sent away: the next SUB keeps
  // a cursor.
  const carried = after((w, h) => {
    h.at = 30; w.handed(1, frame(end(1, 142)))
    h.at = 31; w.sent(2, frame(sub(3, 0, 2)))
    h.at = 32; w.down(2)
    h.at = 33; w.sent(1, frame(sub(4, 0)))
    h.at = 40; w.sent(1, frame(end(4, END_CODE)))
  })
  red(seed({ frames: carried }), 'M-move', /sub 4 on link 1 went with no cursor after sub 3, which carried a cursor, was sent away \(link 0\)/)
  // A partition's SUB after the whole's picture covered it is a new subscription: it may go back
  // to the server the one before the whole left, and keeps a cursor.
  const under = (whole: boolean, cursor: SlotAt[]) => after((w, h) => {
    w.addresses.set(3, 'a')
    h.at = 24; w.sent(2, frame(part(6, 'p3')))
    h.at = 25; w.handed(2, frame(snap(6, [row('p3', 1, 5)], [at(P3, 1)], true)))
    w.addresses.set(4, 'b')
    h.at = 26; w.down(2)
    if (whole) {
      h.at = 27; w.sent(3, frame(sub(7, 0)))
      h.at = 28; w.handed(3, frame(snap(7, [row('p3', 1, 5)], [at(P3, 1)])))
      h.at = 29; w.sent(3, frame(end(7, END_CODE)))
    }
    h.at = 30; w.sent(4, frame(part(6, 'p3', cursor)))
    h.at = 40; w.sent(4, frame(end(6, END_CODE)))
  })
  red(seed({ frames: under(false, [at(P3, 1)]) }), 'M-move', /sub 6 went back to b, whose link it lost under sub 6, while \d member\(s\) were not left/)
  notRed(seed({ frames: under(true, [at(P3, 1)]) }), 'M-move', 'a row the whole covered between')
  red(seed({ frames: under(true, []) }), 'M-move', /sub 6 on link 4 went with no cursor after sub 6, which had a picture, was sent away/)
  const pressed = after((w, h) => { h.at = 30; w.handed(1, frame(end(1, 72))); h.at = 31; w.sent(1, frame(sub(3, 0, 2))) })
  red(seed({ frames: pressed }), 'M-move', /sub 3 went back to a, which ended sub 1 with END backpressure, while 2 member\(s\) were not left/)
})

test('awayOf: the last SUB covering a row, sent away by a lost link or by END retry or backpressure, is away until the next one goes', () => {
  const w = new Watch(PROCESS, () => 0)
  assert.equal(awayOf(w, 'p3'), false, 'no SUB yet')
  w.sent(1, frame(sub(1, 0), sub(2, 1)))
  assert.equal(awayOf(w, 'p3'), false, 'the whole live')
  w.down(1)
  assert.equal(awayOf(w, 'p3'), true, 'the whole\'s link lost')
  w.sent(2, frame(sub(1, 0)))
  assert.equal(awayOf(w, 'p3'), false, 'the whole of group 0 sent again')
  // The other group's whole, and another row's own link, do not cover `p3`.
  w.sent(2, frame(sub(2, 1)))
  w.handed(2, frame(end(2, RETRY)))
  assert.equal(awayOf(w, 'p3'), false, 'group 1 sent away')
  w.sent(3, frame(part(1, 'p4')))
  w.down(3)
  assert.equal(awayOf(w, 'p3'), false, 'row p4 lost')
  // The row's own link: sent away by END retry or backpressure, not by another END or the client's own.
  w.sent(2, frame(part(3, 'p3')))
  assert.equal(awayOf(w, 'p3'), false, 'the row link live')
  w.handed(2, frame(end(3, RETRY)))
  assert.equal(awayOf(w, 'p3'), true, 'END retry')
  w.sent(2, frame(part(4, 'p3')))
  w.handed(2, frame(end(4, BACKPRESSURE)))
  assert.equal(awayOf(w, 'p3'), true, 'END backpressure')
  w.sent(2, frame(part(5, 'p3')))
  w.handed(2, frame(end(5, END_CODE)))
  assert.equal(awayOf(w, 'p3'), false, 'END ended stops it for good')
  w.sent(2, frame(part(6, 'p3')))
  w.sent(2, frame(end(6, END_CODE)))
  assert.equal(awayOf(w, 'p3'), false, 'the client ended it')
})

// `directory`'s (1) (spec/HEAL.md 5.1): each check's answer a client is handed names the id the
// world founded its resource with. A hint of `orders` with its check goes as ask 20 on link 6.
const hint = (n: number) => (w: Writer) => putAsk(w, {
  ask: n, kind: 'hint', resource: new Uint8Array(16), check: { name: 'orders', version: 1, incarnation: 0 }, numbers: { stream: S1, number: 0, floor: 0, before: 0 },
  copy: 0, callId: 0, timeLeft: 5000, stage: 0, rows: [], path: [], item: null, call: null,
})
const checked = (n: number, id: Uint8Array) => (w: Writer) => putAnswer(w, {
  ask: n, stage: 0, code: 0, version: null, skipped: false, retryAfter: null, where: null, current: null, reason: null, result: null,
  check: { resource: id, version: 1, incarnation: 0, layout: [{ first: 0, len: 4096, group: 0 }], groups: [{ number: 0, incarnation: 0, members: [{ peer: 1n, id: ID, address: 'a:1' }], leader: 255 }], shape: 0 }, home: null,
})

test('directory (1): a check\'s answer naming another id than the world founded the resource with is red; its own id, green', () => {
  // The id the world's store holds for `orders`.
  const founded = Uint8Array.from({ length: 16 }, (_, i) => 0xa0 + i)
  const run = (id: Uint8Array): string | null => {
    const w = new Watch(PROCESS, () => 0, (name) => (name === 'orders' ? founded : null))
    w.finds = true
    w.sent(6, frame(hint(20)))
    w.handed(6, frame(checked(20, id)))
    return w.fault ?? w.found
  }
  assert.match(run(ID) ?? '', /^monitor: directory: \(1\) client \d+: the check of orders on 6\/20 named another id than the world founded it with$/)
  assert.equal(run(founded), null)
})

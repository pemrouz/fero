// The client's monitors (world/monitor.ts; client DESIGN 2.16 pick 11), the log they read
// (world/log.ts), the history (world/history.ts) and the frame watch (world/watch.ts), on one
// small seed made by hand: two batches in each group of `orders`, one client's writes, reads,
// callbacks and frames. The seed as made is green. Each test then plants one mistake, the kind
// its monitor exists for, and the seed must turn red by that monitor's name.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { Writer } from '../../client/src/codec/num.ts'
import { putBatch } from '../../client/src/codec/batch.ts'
import { type LogRecord } from '../../client/src/codec/record.ts'
import { type SlotAt } from '../../client/src/codec/cursor.ts'
import { SLOTS, slotOfStep } from '../../client/src/codec/slot.ts'
import { type Parts, versionText } from '../../client/src/codec/version.ts'
import { beginFrame, sealFrame } from '../../client/src/codec/frame.ts'
import { type Row, type Run, STATE, WHOLE, putDelta, putEnd, putSnap, putSub } from '../../client/src/codec/flow.ts'
import { Fold, LogFault, readLog } from '../log.ts'
import { type DiffEntry, History, Place } from '../history.ts'
import { Watch } from '../watch.ts'
import { MonitorRed, type SeedView, checkSeed } from '../monitor.ts'

const ID = Uint8Array.from({ length: 16 }, (_, k) => k + 1)
const OTHER = Uint8Array.from({ length: 16 }, (_, k) => 99 - k)
const P3 = slotOfStep('p3') // group 0
const P0 = slotOfStep('p0') // group 1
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

interface BatchIn { base?: number, time: number, records: LogRecord[], group?: number }

/** One group's committed batches as `full_log` gives them, one after another. */
const logBytes = (group: number, batches: readonly BatchIn[]): Uint8Array => {
  const w = new Writer(256)
  let base = 0
  for (const b of batches) {
    putBatch(w, { resource: ID, group: b.group ?? group, term: 1, base: b.base ?? base, time: b.time }, b.records)
    base = (b.base ?? base) + b.records.length
  }
  return w.copy()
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
  new Fold([readLog('orders', 0, logBytes(0, g0)), readLog('orders', 1, logBytes(1, g1))])

/** A whole link's place: every slot at sequence 0 but those given. */
const placeAt = (at: Record<number, number>): Place => {
  const p = new Place()
  for (let s = 0; s < SLOTS; s++) p.set(s, { epoch: 0, seq: at[s] ?? 0 })
  return p
}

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
const sub = (n: number, group: number, cursor: SlotAt[] = []) => (w: Writer) => putSub(w, { sub: n, resource: ID, selector: WHOLE, mode: STATE, group, cursor, key: null })
const snap = (n: number, rows: Row[], place: SlotAt[]) => (w: Writer) => putSnap(w, { sub: n, first: true, last: true, place, rows })
const delta = (n: number, touched: SlotAt[], runs: Run[]) => (w: Writer) => putDelta(w, { sub: n, touched, runs })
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
    process: PROCESS, resource: 'orders', first: true, time: undefined, place: placeAt({ [P3]: 1, [P0]: 1 }),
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
    process: PROCESS, resource: 'orders', first: false, time: 1010, place: placeAt({ [P3]: 2, [P0]: 1 }),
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

test('M-cover, F-04, M-rows, total and M-time at each callback', () => {
  const short = placeAt({ [P3]: 1, [P0]: 1 })
  const cut = new Place()
  for (const s of short.moved(undefined)) if (s !== 7) cut.set(s, short.get(s) as Parts)
  red(seed({ first: { place: cut } }), 'M-cover', /names 4095 of 4096 slots/)
  red(seed({ second: { place: placeAt({ [P3]: 2, [P0]: 0 }) } }), 'F-04', /slot 3181's place went back from sequence 1 to 0/)
  red(seed({ second: { rows: new Map<string, unknown>([['p3', 6], ['p0', 2]]) } }), 'M-rows', /row p3 is 6, the fold's 7/)
  red(seed({ second: { rows: new Map<string, unknown>([['p3', 7]]) } }), 'M-rows', /lacks row p0/)
  red(seed({ second: { diff: [{ type: 'update', key: 'p3', row: 7, prev: 5, version: v(2) }, { type: 'update', key: 'p0', row: 2, prev: 2, version: v(1) }] } }), 'F-04', /entry for orders row p0, whose version did not move/)
  red(seed({ second: { diff: [] } }), 'F-04', /row p3 went from 5 to 7 with no entry/)
  red(seed({ second: { diff: [{ type: 'update', key: 'p3', row: 7, prev: 5, version: v(1) }] } }), 'F-04', /row p3 at version .*, the fold's at sequence 2/)
  // An entry's prev is read by nothing but the running total.
  red(seed({ second: { diff: [{ type: 'update', key: 'p3', row: 7, prev: 4, version: v(2) }] } }), 'total', /rows sum to 9, the entries kept 10, the fold sums to 9/)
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

test('M-flow and M-time over the frames: each planted frame is red', () => {
  const pic = (w: Watch, h: History, rows: Row[], place: SlotAt[]): void => {
    h.at = 1
    w.sent(1, frame(sub(1, 0)))
    h.at = 2
    w.handed(1, frame(snap(1, rows, place)))
  }
  const run = (timeStep: number, ...records: LogRecord[]): Run => ({ timeStep, records })
  red(seed({ frames: (w, h) => pic(w, h, [row('p3', 1, 6)], [at(P3, 1)]) }), 'M-flow', /picture's row p3 is 6 at sequence 1, the fold's 5/)
  red(seed({ frames: (w, h) => pic(w, h, [], [at(P3, 1)]) }), 'M-flow', /picture lacks row p3/)
  red(seed({ frames: (w, h) => pic(w, h, [row('p0', 1, 2)], [at(P3, 1), at(P0, 1)]) }), 'M-flow', /picture holds row p0/)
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
  assert.throws(() => readLog('orders', 0, logBytes(0, [{ ...(G0[0] as BatchIn), group: 1 }])), (e: unknown) => e instanceof LogFault && /batch 0 names group 1/.test(e.message))
  assert.throws(() => readLog('orders', 0, logBytes(0, [G0[0] as BatchIn, { ...(G0[1] as BatchIn), base: 2 }])), (e: unknown) => e instanceof LogFault && /starts at offset 2, after one that ends at 1/.test(e.message))
  const b = logBytes(0, G0)
  const longer = new Uint8Array(b.length + 2)
  longer.set(b)
  assert.throws(() => readLog('orders', 0, longer), (e: unknown) => e instanceof LogFault && /2 bytes after the last batch/.test(e.message))
  const flipped = b.slice()
  flipped[20] = (flipped[20] as number) ^ 1
  assert.throws(() => readLog('orders', 0, flipped), (e: unknown) => e instanceof LogFault && /batch 0 does not read/.test(e.message))
  const inserted: LogRecord = { seq: 1, more: NONE, tail: NONE, body: { kind: 'change', numbers: { stream: S1, number: 1, floor: 0 }, change: { type: 'insert', rows: ['p3'], path: [], at: 0, value: 5 } } }
  assert.throws(() => readLog('orders', 0, logBytes(0, [{ time: 1, records: [inserted] }])), (e: unknown) => e instanceof LogFault && /a change of type insert/.test(e.message))
  const deep = { ...change(1, S1, 1, 'p3', 5) }
  deep.body = { kind: 'change', numbers: { stream: S1, number: 1, floor: 0 }, change: { type: 'update', rows: ['p3'], path: ['a'], at: null, value: 5 } }
  assert.throws(() => readLog('orders', 0, logBytes(0, [{ time: 1, records: [deep] }])), (e: unknown) => e instanceof LogFault && /0 field steps|1 field steps/.test(e.message))
  assert.throws(() => foldOf([{ time: 1, records: [change(2, S1, 1, 'p3', 5), change(2, S1, 2, 'p3', 6)] }]), (e: unknown) => e instanceof LogFault && /sequence 2 after 2/.test(e.message))
})

test('the fold at a place: a row\'s last version at or below its slot\'s position; a remove leaves it out', () => {
  const f = foldOf([...G0, { time: 1030, records: [change(3, S1, 3, 'p3', undefined)] }])
  assert.equal(f.rowAt('p3', parts(0)), undefined)
  assert.equal(f.rowAt('p3', parts(1))?.value, 5)
  assert.equal(f.rowAt('p3', parts(2))?.value, 7)
  assert.deepEqual([...f.rowsAt(placeAt({ [P3]: 2, [P0]: 1 }), slotOfStep)].map(([k, x]) => [k, x.value]), [['p3', 7], ['p0', 2]])
  assert.deepEqual([...f.rowsAt(placeAt({ [P3]: 3, [P0]: 1 }), slotOfStep)].map(([k]) => k), ['p0'])
  assert.deepEqual(f.between(P3, parts(1), parts(3)).map((r) => r.seq), [2, 3])
  assert.equal(f.at(P0, 2)?.refusal, 61)
})

test('the history\'s lines: a write\'s invoke and answer, a read, and a callback naming the slots its place moved', () => {
  const h = seed().history
  const lines = h.text().trim().split('\n').map((l) => JSON.parse(l) as Record<string, unknown>)
  assert.deepEqual(lines[0], { process: PROCESS, type: 'invoke', f: 'write', key: 'orders/p3', value: 5, version: null, stream: S1.toString(16).padStart(16, '0'), slot: P3, number: '1', at: 0 })
  assert.deepEqual(lines.filter((l) => l.type === 'commit').map((l) => (l.positions as { slot: number }[]).length), [SLOTS, 1])
  assert.deepEqual(lines.filter((l) => l.type === 'commit')[1], { process: PROCESS, type: 'commit', positions: [{ slot: P3, epoch: 0, seq: 2 }], at: 12 })
  const cas = lines.find((l) => l.f === 'cas' && l.type === 'invoke' && l.key === 'orders/p0')
  assert.equal(cas?.version, v(0))
  assert.deepEqual(lines.find((l) => l.key === 'orders/p0' && l.type !== 'invoke' && l.f === 'cas'), { process: PROCESS, type: 'fail', f: 'cas', key: 'orders/p0', value: 'conflict', version: null, stream: S2.toString(16).padStart(16, '0'), slot: P0, number: '2', at: 22 })
  assert.deepEqual(lines.find((l) => l.f === 'read' && l.type === 'ok'), { process: PROCESS, type: 'ok', f: 'read', key: 'orders/p3', value: 7, version: null, stream: null, slot: P3, number: null, at: 14 })
})

test('a place\'s moved slots: those it names whose position differs, all with nothing before', () => {
  const a = Place.of([at(1, 1), at(5, 2), at(9, 3)])
  const b = Place.of([at(1, 1), at(5, 3), at(9, 3)])
  assert.deepEqual(a.moved(undefined), [1, 5, 9])
  assert.deepEqual(b.moved(a), [5])
  assert.deepEqual(Place.of([at(1, 1), at(2, 1)]).moved(a), [2])
  const e = new Place()
  e.set(5, { epoch: 1, seq: 2 })
  assert.deepEqual(e.moved(a), [5])
})

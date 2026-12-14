// The client's monitors in the full-stack world (client DESIGN 5.1; 2.16 picks 6 to 9), run at
// a seed's end over its history, its watches and each group's committed log: M-finish, F-02,
// M-order, F-04 with M-rows, `total`, M-cover and M-time at each callback, TEST-13's fast check,
// M-mono, and M-flow with M-time over the frames. M-ryw and M-inside run inline, in the app.
// Each red is `monitor: <name>: [client <e>: ]<text>`, with the tick of the line it read where
// it has one.
import { SLOTS, slotOfStep } from '../client/src/codec/slot.ts'
import { type Parts, readVersionText } from '../client/src/codec/version.ts'
import { WHOLE } from '../client/src/codec/flow.ts'
import { type LogRecord } from '../client/src/codec/record.ts'
import { type Fold, type Rec, type Version, past } from './log.ts'
import { type CallbackOp, type History, type Place } from './history.ts'
import { type Subscription, type Watch } from './watch.ts'

/** A red: its monitor, the tick it names where it has one, and its text. */
export class MonitorRed extends Error {
  readonly monitor: string
  readonly tick: number | null
  constructor(monitor: string, process: number | null, tick: number | null, text: string) {
    super(`monitor: ${monitor}: ${process === null ? '' : `client ${process}: `}${text}`)
    this.monitor = monitor
    this.tick = tick
  }
}

/** What the monitors read of one seed. */
export interface SeedView {
  /** Each resource's plain fold over its two groups' logs. */
  readonly folds: ReadonlyMap<string, Fold>
  readonly history: History
  readonly watches: readonly Watch[]
  /** A resource's name by its id, or null for an id the world does not open. */
  readonly nameOf: (id: Uint8Array) => string | null
  /** The whole links that are not ready after the heal, each in words with its client. */
  readonly notReady: readonly { process: number, what: string }[]
}

/** A value as the monitors compare it: the world's rows are numbers, so `Object.is` but for objects. */
export const same = (a: unknown, b: unknown): boolean =>
  Object.is(a, b) || (typeof a === 'object' && a !== null && typeof b === 'object' && b !== null && JSON.stringify(a) === JSON.stringify(b))

const seqText = (v: Version | undefined): string => (v === undefined ? 'no version' : `sequence ${v.seq}`)
const show = (x: unknown): string => (x === undefined ? 'absent' : JSON.stringify(x))
const big = (n: number | bigint | null): bigint | null => (n === null ? null : BigInt(n))

/** The group of a slot: two groups split at slot 2,048 (the server page 2.4). */
export const groupOf = (slot: number): number => (slot >= SLOTS / 2 ? 1 : 0)

/** Runs every monitor; throws a MonitorRed at the first red. */
export const checkSeed = (v: SeedView): void => {
  finish(v)
  f02(v)
  order(v)
  callbacks(v)
  realTime(v)
  mono(v)
  for (const w of v.watches) flowOf(v, w)
}

/** M-finish: every write and read had one reaction, and every whole link is ready. */
const finish = (v: SeedView): void => {
  for (const w of v.history.writes) {
    if (w.answer === null || w.reactions !== 1) throw new MonitorRed('M-finish', w.process, w.invoked, `a write to ${w.resource} row ${w.row} had ${w.reactions} reactions after the heal`)
  }
  for (const r of v.history.reads) {
    if (r.answer === null || r.reactions !== 1) throw new MonitorRed('M-finish', r.process, r.invoked, `a read of ${r.resource} row ${r.row} had ${r.reactions} reactions after the heal`)
  }
  for (const n of v.notReady) throw new MonitorRed('M-finish', n.process, null, n.what)
}

const foldOf = (v: SeedView, resource: string): Fold => {
  const f = v.folds.get(resource)
  if (f === undefined) throw new MonitorRed('F-02', null, null, `no log of ${resource}`)
  return f
}

/**
 * F-02: an attempt applies at most once, and has no change after its refusal's record; a write
 * told `done` at v has its change record at v; one told `refused` has none.
 */
const f02 = (v: SeedView): void => {
  for (const [res, fold] of v.folds) {
    for (const log of fold.logs) {
      const changed = new Map<string, Rec>()
      const refused = new Map<string, Rec>()
      for (const r of log.records) {
        if (r.kind !== 'change' && r.kind !== 'outcome') continue
        const id = `${r.stream}/${r.slot}/${big(r.number)}`
        const what = `${res} group ${log.group} record ${r.at}`
        if (r.kind === 'change') {
          const was = changed.get(id)
          if (was !== undefined) throw new MonitorRed('F-02', null, null, `${what} applies the attempt of record ${was.at} again (stream ${r.stream?.toString(16)}, slot ${r.slot}, number ${r.number})`)
          const no = refused.get(id)
          if (no !== undefined) throw new MonitorRed('F-02', null, null, `${what} applies an attempt whose refusal record ${no.at} came before it`)
          changed.set(id, r)
        } else if (r.refusal !== null) {
          const was = changed.get(id)
          if (was !== undefined) throw new MonitorRed('F-02', null, null, `${what} refuses the attempt record ${was.at} applied`)
          refused.set(id, r)
        }
      }
    }
  }
  for (const w of v.history.writes) {
    const a = w.answer
    if (a === null) continue
    const fold = foldOf(v, w.resource)
    if (a.done) {
      const r = a.version.epoch === 0 ? fold.at(w.slot, a.version.seq) : undefined
      const holds = r !== undefined && r.kind === 'change' && r.stream === w.stream && big(r.number) === w.number && r.row === w.row && same(r.value, w.value)
      if (!holds) {
        const there = r === undefined ? 'no record' : `a ${r.kind} of row ${r.row} to ${show(r.value)} (stream ${r.stream?.toString(16)}, number ${r.number})`
        throw new MonitorRed('F-02', w.process, w.answered, `a write to ${w.resource} row ${w.row} of ${w.value} told done at ${a.text}, where the log holds ${there}`)
      }
    } else if (a.outcome === 'refused' && w.stream !== null) {
      const r = (fold.bySlot.get(w.slot) ?? []).find((x) => x.kind === 'change' && x.stream === w.stream && big(x.number) === w.number)
      if (r !== undefined) throw new MonitorRed('F-02', w.process, w.answered, `a write to ${w.resource} row ${w.row} told refused (${a.code}) has a change record at sequence ${r.seq}`)
    }
  }
}

/** M-order: each stream's change records in one slot have rising numbers, in log order. */
const order = (v: SeedView): void => {
  for (const [res, fold] of v.folds) {
    for (const log of fold.logs) {
      const last = new Map<string, bigint>()
      for (const r of log.records) {
        if (r.kind !== 'change' || r.stream === null) continue
        const id = `${r.stream}/${r.slot}`
        const n = big(r.number) as bigint
        const was = last.get(id)
        if (was !== undefined && n <= was) throw new MonitorRed('M-order', null, null, `${res} group ${log.group} record ${r.at}: stream ${r.stream.toString(16)} slot ${r.slot} commits number ${n} after ${was}`)
        last.set(id, n)
      }
    }
  }
}

/**
 * A number of a row, for `total`: an absent row is 0, and so is a NaN, which `base`'s scripted
 * frames write to `orders` row `p0`: no running total can carry a NaN once it is overwritten.
 */
const num = (x: unknown, process: number, at: number, what: string): number => {
  if (x === undefined || Number.isNaN(x)) return 0
  if (typeof x !== 'number' || !Number.isFinite(x)) throw new MonitorRed('total', process, at, `${what} is ${show(x)}, not a number`)
  return x
}

/** F-04, M-rows, `total`, M-cover and M-time at each callback of each whole link. */
const callbacks = (v: SeedView): void => {
  const links = new Map<string, CallbackOp[]>()
  for (const c of v.history.callbacks) {
    const id = `${c.process}/${c.resource}`
    const list = links.get(id)
    if (list === undefined) links.set(id, [c])
    else list.push(c)
  }
  for (const list of links.values()) {
    let prev: CallbackOp | null = null
    let total = 0
    for (const c of list) {
      const p = c.process
      const fold = foldOf(v, c.resource)
      if (c.place.size !== SLOTS) throw new MonitorRed('M-cover', p, c.at, `a callback's place names ${c.place.size} of ${SLOTS} slots`)
      if (prev !== null) {
        for (const slot of c.place.moved(prev.place)) {
          const was = prev.place.get(slot)
          const at = c.place.get(slot) as Parts
          if (was !== undefined && past(was, at)) throw new MonitorRed('F-04', p, c.at, `slot ${slot}'s place went back from sequence ${was.seq} to ${at.seq}`)
        }
      }
      const want = fold.rowsAt(c.place, slotOfStep)
      for (const [row, value] of c.rows) {
        const w = want.get(row)
        if (w === undefined) throw new MonitorRed('M-rows', p, c.at, `${c.resource} holds row ${row} at ${show(value)}, which the fold at its place does not hold`)
        if (!same(value, w.value)) throw new MonitorRed('M-rows', p, c.at, `${c.resource} row ${row} is ${show(value)}, the fold's ${show(w.value)} at ${seqText(w)}`)
      }
      for (const [row, w] of want) {
        if (!c.rows.has(row)) throw new MonitorRed('M-rows', p, c.at, `${c.resource} lacks row ${row}, which the fold holds at ${seqText(w)}`)
      }
      // The rows whose version moved since the callback before; all, at the first.
      const moved = new Set<string>()
      for (const row of fold.rows.keys()) {
        const slot = slotOfStep(row)
        const now = fold.rowAt(row, c.place.get(slot))
        const was = prev === null ? undefined : fold.rowAt(row, prev.place.get(slot))
        if (now?.seq !== was?.seq) moved.add(row)
      }
      for (const e of c.diff) {
        const w = want.get(e.key)
        if (prev !== null && !moved.has(e.key)) throw new MonitorRed('F-04', p, c.at, `an entry for ${c.resource} row ${e.key}, whose version did not move`)
        if (e.type === 'remove') {
          if (w !== undefined) throw new MonitorRed('F-04', p, c.at, `a remove of ${c.resource} row ${e.key}, which the fold holds at ${seqText(w)}`)
          continue
        }
        if (w === undefined) throw new MonitorRed('F-04', p, c.at, `an entry for ${c.resource} row ${e.key}, which the fold at the place does not hold`)
        const ver = e.version === undefined ? null : readVersionText(e.version)
        if (ver === null || ver.epoch !== 0 || ver.seq !== w.seq) throw new MonitorRed('F-04', p, c.at, `an entry for ${c.resource} row ${e.key} at version ${e.version}, the fold's at ${seqText(w)}`)
        if (!same(e.row, w.value)) throw new MonitorRed('F-04', p, c.at, `an entry for ${c.resource} row ${e.key} of ${show(e.row)}, the fold's ${show(w.value)}`)
      }
      for (const row of moved) {
        const slot = slotOfStep(row)
        const before = prev === null ? undefined : fold.rowAt(row, prev.place.get(slot))?.value
        const now = want.get(row)?.value
        if (!same(before, now) && !c.diff.some((e) => e.key === row)) throw new MonitorRed('F-04', p, c.at, `${c.resource} row ${row} went from ${show(before)} to ${show(now)} with no entry`)
      }
      // `total`: the rows' sum, the total kept from the entries, the fold's sum.
      let rows = 0
      for (const [row, value] of c.rows) rows += num(value, p, c.at, `row ${row}`)
      for (const e of c.diff) total += num(e.row, p, c.at, `an entry's row ${e.key}`) - num(e.prev, p, c.at, `an entry's prev of ${e.key}`)
      let folded = 0
      for (const [row, w] of want) folded += num(w.value, p, c.at, `the fold's row ${row}`)
      if (rows !== total || total !== folded) throw new MonitorRed('total', p, c.at, `${c.resource}: the rows sum to ${rows}, the entries kept ${total}, the fold sums to ${folded}`)
      // M-time: a commit's entries are one run's, of one batch, and its time is that batch's
      // writer time. A run with no row changed (a refusal's record alone) makes no commit, so the
      // place may move past other batches' records too.
      if (c.time !== undefined && c.diff.length > 0) {
        const batches = new Map<string, Rec>()
        for (const e of c.diff) {
          if (e.version === undefined) continue
          const ver = readVersionText(e.version)
          const r = fold.at(slotOfStep(e.key), ver.seq)
          if (r !== undefined) batches.set(`${r.group}/${r.batch}`, r)
        }
        if (batches.size > 1) {
          const which = [...batches.values()].map((r) => `group ${r.group} batch ${r.batch} (time ${r.time})`).join(', ')
          throw new MonitorRed('M-time', p, c.at, `one commit of ${c.resource}, time ${c.time}, has entries of ${batches.size} batches: ${which}`)
        }
        for (const r of batches.values()) {
          if (r.time !== c.time) throw new MonitorRed('M-time', p, c.at, `a commit of ${c.resource} has time ${c.time}, its batch's writer time is ${r.time}`)
        }
      }
      prev = c
    }
  }
}

/** TEST-13's fast check: of two writes to a row told `done`, one answered before the other was invoked has the lower version. */
const realTime = (v: SeedView): void => {
  const rows = new Map<string, typeof v.history.writes>()
  for (const w of v.history.writes) {
    if (w.answer === null || !w.answer.done) continue
    const id = `${w.resource}/${w.row}`
    const list = rows.get(id)
    if (list === undefined) rows.set(id, [w])
    else list.push(w)
  }
  for (const list of rows.values()) {
    for (const a of list) {
      for (const b of list) {
        if (a === b || a.answered === null || !(a.answered < b.invoked)) continue
        const va = (a.answer as { version: Parts, text: string }), vb = (b.answer as { version: Parts, text: string })
        if (!past(vb.version, va.version)) {
          throw new MonitorRed('TEST-13', b.process, b.answered, `a write to ${b.resource} row ${b.row} invoked at tick ${b.invoked} is done at ${vb.text}, not past ${va.text}, told at tick ${a.answered} to client ${a.process}`)
        }
      }
    }
  }
}

/** M-mono: a read's value is the row's at some version at or past the highest the process had seen of it. */
const mono = (v: SeedView): void => {
  for (const r of v.history.reads) {
    if (r.answer === null || !r.answer.ok) continue
    const fold = foldOf(v, r.resource)
    const value = r.answer.value
    const floor = r.floor
    const vs = (fold.rows.get(r.row) ?? []).filter((x) => floor === null || x.seq >= floor.seq)
    const fits = (floor === null && value === undefined) || vs.some((x) => same(x.value, value))
    if (!fits) {
      throw new MonitorRed('M-mono', r.process, r.answered, `a read of ${r.resource} row ${r.row} gave ${show(value)}, which no version at or past ${floor === null ? 'the start' : `sequence ${floor.seq}`} holds`)
    }
  }
}

/** A record's slot as a reader finds it: its row's, or a bare mark's own. */
const slotOfRecord = (rec: LogRecord): number | null => {
  const b = rec.body
  if (b.kind === 'change') return b.change.rows.length === 1 ? slotOfStep(b.change.rows[0] as string | number) : null
  if (b.kind === 'outcome') return b.rows.length === 1 ? slotOfStep(b.rows[0] as string | number) : null
  if (b.kind === 'mark') return b.slot
  return null
}

/** M-flow and M-time over one client's frames. */
const flowOf = (v: SeedView, w: Watch): void => {
  const p = w.process
  if (w.fault !== null) throw new MonitorRed('M-flow', p, null, w.fault)
  for (const s of w.subs) {
    const where = `link ${s.link} sub ${s.sub}`
    if (s.fault !== null) throw new MonitorRed('M-flow', p, s.at, `${where}: ${s.fault}`)
    const name = v.nameOf(s.resource)
    if (name === null) throw new MonitorRed('M-flow', p, s.at, `${where}: a SUB of a resource the world does not open`)
    const fold = foldOf(v, name)
    const log = fold.logs[s.group]
    if (log === undefined) throw new MonitorRed('M-flow', p, s.at, `${where}: a SUB of group ${s.group} of ${name}`)
    const mine = (row: string | null): boolean => (s.selector === WHOLE ? true : row === s.key)
    if (s.pictures.length > 1) throw new MonitorRed('M-flow', p, s.at, `${where}: ${s.pictures.length} pictures on one subscription`)
    const pic = s.pictures[0]
    for (const pi of s.pictures) picture(s, pi, fold, where, mine)
    const before = s.runs.filter((r) => !r.afterPicture)
    if (pic !== undefined && before.length > 0) throw new MonitorRed('M-flow', p, before[0]?.at ?? s.at, `${where}: a run before its picture`)
    if (s.selector !== WHOLE && s.key === null) throw new MonitorRed('M-flow', p, s.at, `${where}: a selector ${s.selector} with no key`)
    const start: Place = pic === undefined ? s.cursor : pic.place
    const expected = log.records.filter((r) => mine(r.row) && r.seq > (start.get(r.slot)?.seq ?? 0))
    let next = 0
    let time = 0
    let firstRun = true
    for (const { run, at } of s.runs) {
      time = firstRun ? run.timeStep : time + run.timeStep
      firstRun = false
      const batches = new Map<number, Rec>()
      for (const rec of run.records) {
        const slot = slotOfRecord(rec)
        const r = slot === null ? undefined : fold.at(slot, rec.seq)
        if (slot === null || r === undefined || r.group !== s.group) {
          throw new MonitorRed('M-flow', p, at, `${where}: a record of slot ${slot} sequence ${rec.seq} the group's log does not hold`)
        }
        batches.set(r.batch, r)
        if (!mine(r.row)) throw new MonitorRed('M-flow', p, at, `${where}: a record of row ${r.row} on a link of row ${s.key}`)
        if (r.seq <= (start.get(slot)?.seq ?? 0)) {
          if (next > 0) throw new MonitorRed('M-flow', p, at, `${where}: slot ${slot} sequence ${r.seq}, from before its start, after a record past it`)
          continue
        }
        const want = expected[next]
        if (want !== r) {
          const what = want === undefined ? 'no record' : `slot ${want.slot} sequence ${want.seq}`
          throw new MonitorRed('M-flow', p, at, `${where}: slot ${slot} sequence ${r.seq}, where the log's next after its start is ${what}`)
        }
        next++
      }
      if (batches.size > 1) throw new MonitorRed('M-time', p, at, `${where}: one run holds records of ${batches.size} batches`)
      for (const r of batches.values()) {
        if (r.time !== time) throw new MonitorRed('M-time', p, at, `${where}: a run's time is ${time}, its batch's writer time ${r.time}`)
      }
    }
  }
}

/** A picture's rows are the plain fold's at its place: the group's rows, or the key's row. */
const picture = (s: Subscription, pic: NonNullable<Subscription['pictures'][number]>, fold: Fold, where: string, mine: (row: string | null) => boolean): void => {
  const p = s.process
  const want = new Map<string, Version>()
  for (const [row, w] of fold.rowsAt(pic.place, slotOfStep)) {
    if (groupOf(slotOfStep(row)) === s.group && mine(row)) want.set(row, w)
  }
  const got = new Set<string>()
  for (const row of pic.rows) {
    const key = row.key.length === 1 ? String(row.key[0]) : JSON.stringify(row.key)
    got.add(key)
    const w = want.get(key)
    if (w === undefined) throw new MonitorRed('M-flow', p, pic.at, `${where}: a picture holds row ${key}, which the fold at its place does not`)
    if (row.version.epoch !== 0 || row.version.seq !== w.seq || !same(row.value, w.value)) {
      throw new MonitorRed('M-flow', p, pic.at, `${where}: a picture's row ${key} is ${show(row.value)} at sequence ${row.version.seq}, the fold's ${show(w.value)} at ${seqText(w)}`)
    }
  }
  for (const [row, w] of want) {
    if (!got.has(row)) throw new MonitorRed('M-flow', p, pic.at, `${where}: a picture lacks row ${row}, which the fold holds at ${seqText(w)}`)
  }
}

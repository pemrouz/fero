// The deriver in the full-stack world (server/derive/DESIGN.md 5.1): `fn`, the record of what `fn`
// and its writes did, and the D-monitors over the committed logs.
//
// `fn` reads `orders` and writes `totals`, under the one name `world`. Per record at row `k`: a
// row whose key starts with `x` gives nothing; a whole-row set of `v` gives a marked set of `o:k`
// to `v`, then of `s:k` to the record's sequence, and, when `v` is a multiple of 4, of `u:k`
// guarded by the source record's own version; a remove gives a marked remove of `o:k`. Every
// eighth record, by its sequence, waits for the server's next step first.
//
// A source slot's cursor is the record its done stream's highest mark names: a bare mark at the
// name's home slot, sent once every write of every record of the slot up to it was answered.
//
// On `derive-rows` it is given the row after and before each record instead, and writes the one to
// `o:k`, or removes it, the other to `p:k`, and the guarded `u:k`.
//
// The monitors, at the seed's end: D-once, D-fold, D-answer, D-rows, which holds each row given to
// the log, D-bare, which holds each done mark to what it says, and D-done, whose check the heal
// waits on: each slot's cursor is at its last change record. After every outside step, D-lost, over
// the committed logs as the copy with the highest commit holds them, read as they grow; at each
// `expired` stop, D-stop. And 5.3's reach counts.
import { type Given, Loop } from '../server/derive/derive.ts'
import { type Around } from '../server/derive/rows.ts'
import type { Runner } from '../server/types.ts'
import { DONE_PART, homeSlot, namePart, sid } from '../server/derive/issue.ts'
import { type Main } from '../server/main.ts'
import { type ServerOpened } from '../server/open.ts'
import { FeroError } from '../client/src/error.ts'
import { slotOfStep, slotOfText } from '../client/src/codec/slot.ts'
import { readVersionText } from '../client/src/codec/version.ts'
import { MARK_STREAM } from '../client/src/codec/record.ts'
import { type Fold, type Rec, readEntry } from './log.ts'
import { type Cut } from './wasm.ts'

/** The deriver's name, its source and its target. */
export const NAME = 'world'
export const SOURCE = 'orders'
export const TARGET = 'totals'

/** The refusal codes a marked write is logged with on its row (`srchi-marks.6`), by the error's code. */
const ROW_REFUSALS: Readonly<Record<string, number>> = { conflict: 50, 'absent-row': 15 }

/** One write `fn` made in a run of a record: its row, its output slot and its `w` there. */
interface Out { readonly row: string, readonly o: number, readonly w: number }

/** One of `fn`'s writes for a record, as planned: its row, and what it writes there. */
interface Planned { readonly row: string, readonly kind: 'value' | 'remove' | 'seq' | 'guarded' | 'row' | 'prev' }

/**
 * `fn`'s writes for a record at row `k`: a function of the record alone, so D-lost reads them from
 * the log for records no life ran too.
 */
export const plan = (k: string, remove: boolean, value: unknown): Planned[] => {
  if (k.startsWith('x')) return []
  if (remove) return [{ row: `o:${k}`, kind: 'remove' }]
  if (value === undefined) return []
  const out: Planned[] = [{ row: `o:${k}`, kind: 'value' }, { row: `s:${k}`, kind: 'seq' }]
  if (typeof value === 'number' && value % 4 === 0) out.push({ row: `u:${k}`, kind: 'guarded' })
  return out
}

/** `fn`'s writes for a record at row `k` where it is given rows. */
const rowPlan = (k: string): Planned[] => (k.startsWith('x') ? [] : [{ row: `o:${k}`, kind: 'row' }, { row: `p:${k}`, kind: 'prev' }, { row: `u:${k}`, kind: 'guarded' }])

/** A value as text, an object's fields in order of their names. */
const text = (v: unknown): string => JSON.stringify(v, (_k, x: unknown) => (typeof x === 'object' && x !== null && !Array.isArray(x) ? Object.fromEntries(Object.entries(x).sort(([a], [b]) => (a < b ? -1 : 1))) : x)) ?? 'absent'

/** Each planned write's output slot and its `w` there, counted per slot. */
const outsOf = (p: readonly Planned[]): Out[] => {
  const count = new Map<number, number>()
  return p.map((x) => {
    const o = slotOfText(x.row)
    const w = count.get(o) ?? 0
    count.set(o, w + 1)
    return { row: x.row, o, w }
  })
}

/** An `expired` life end, from the step it came in to the stop or the jump after it. */
interface Window {
  readonly runner: Runner | null
  readonly lives: number
  /** The floors as the life ended: each cut slot's position. */
  readonly floors: ReadonlyMap<number, number>
  /** Each floor slot's lowest cursor over the steps since. */
  readonly low: Map<number, bigint>
}

/** A runner's counts of lives started and `expired` stops: `derive()` gives the loop itself. */
export const livesOf = (r: Runner): { readonly lives: number, readonly expired: number, readonly jumps: number } => {
  if (!(r instanceof Loop)) throw new Error('world: a runner derive() gave that is not its loop')
  return r.counts
}

/** 5.3's counts of one seed, (a) and (f) the world's. */
export interface Reach { a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number }

/** A seed's committed reads: one group's entries from an index, as the copy with the highest commit holds them. */
export type Committed = (name: string, group: number, from: number) => { commit: number, batches: Uint8Array }

/** What one of `fn`'s writes was told: `done` with a version (null when skipped, a repeat at or below the mark), or a refusal's code. */
interface Said {
  readonly at: string
  readonly o: number
  readonly stream: bigint
  readonly number: bigint
  readonly answer: { readonly done: true, readonly seq: number | null } | { readonly done: false, readonly code: string }
  /** The world's time when the answer came, in milliseconds since 1970. */
  readonly when: number
}

/** A red D-monitor: `monitor: D-<name>: ...`. */
export class DeriveRed extends Error {}

/** A source slot with a change record: the last of them, and the record its done stream names (D-done). */
interface Point { readonly s: number, readonly last: number, readonly d: bigint }

export class Derivation {
  /** The name part of `world`. */
  readonly h = namePart(NAME)
  /** The world's time, milliseconds since 1970: when each answer came. */
  readonly #now: () => number
  /** Whether `fn` is given the source's rows (`derive-rows`). */
  readonly rows: boolean
  /** With rows, what `fn` was given with each record, `<s>/<q>`: the row after and before it, as text. */
  readonly #given = new Map<string, string>()

  constructor(now: () => number, rows = false) {
    this.#now = now
    this.rows = rows
  }

  /** `fn`'s writes for a record at row `k`, read from the record alone. */
  #plan(k: string, remove: boolean, value: unknown): Planned[] { return this.rows ? rowPlan(k) : plan(k, remove, value) }

  /**
   * Each source record `fn` ran, `<s>/<q>`: its outputs, the same in every run, how many runs, the
   * world's event of its first, and each run's world time.
   */
  readonly runs = new Map<string, { readonly s: number, readonly q: number, readonly outs: readonly Out[], n: number, readonly first: number, readonly times: number[] }>()
  /** The world's own count of events: each record's first run, each done mark sent. */
  #event = 0
  /** Each done mark a life client sent: the server, the source slot, the record it names and its event. */
  readonly dones: { readonly at: number, readonly s: number, readonly q: bigint, readonly event: number }[] = []
  readonly answers: Said[] = []
  /** The deriver's one-line prints. */
  readonly says: string[] = []
  /** Prints of an `expired` end, with its window, or of a stop, not yet read by a step, in order. */
  #heard: { readonly at: number, readonly end: Window | null }[] = []
  /** Each server's `expired` end with no stop or jump yet (D-stop). */
  readonly #windows = new Map<number, Window>()
  /** The floors: each slot's position in the latest cut of its group. */
  readonly #floors = new Map<number, number>()
  /** `expired` stops. */
  stops = 0
  /** Records run, writes made, `fn`'s waits for a step. */
  readonly counts = { runs: 0, writes: 0, waits: 0 }
  /** The first fault of `fn`: a run that made other outputs than an earlier run of its record. */
  fault: string | null = null
  /** D-lost's reads: each log's next index, by `<name>/<group>`. */
  readonly #next = new Map<string, number>()
  /** Each source slot's change records with outputs that no cursor has passed yet, in order. */
  readonly #owed = new Map<number, { readonly q: number, readonly outs: readonly Out[] }[]>()
  /** Each source slot's change records with outputs, all of them, in order. */
  readonly #recs = new Map<number, { readonly q: number, readonly outs: readonly Out[] }[]>()
  /** How many of `dones` a step's end has checked. */
  #donesSeen = 0
  /** Each done stream's last number sent, by server, life and source slot. */
  readonly #chain = new Map<string, bigint>()
  /** The target's changes and outcomes on the name's streams, `<o>/<stream>/<number>`. */
  readonly #held = new Set<string>()
  /** Each source slot's done record, as the target's committed done marks name it. */
  readonly #done = new Map<number, bigint>()
  readonly #home = homeSlot(NAME)

  /** `fn` for one life of server `at`, on its main thread and its handle of the target. */
  fn(at: number, main: Main, target: ServerOpened): (e: Given, rows?: Around) => Promise<void> {
    return async (e, rows) => {
      const k = e.partition
      const s = slotOfText(k)
      const q = readVersionText(e.version).seq
      if (this.rows) this.#rowsGiven(at, `${s}/${q}`, rows as Around)
      const planned = this.#plan(k, e.rec.type === 'remove', e.value)
      const writes = planned.map((x) => ({
        row: x.row,
        value: x.kind === 'remove' ? undefined : x.kind === 'seq' || (x.kind === 'guarded' && this.rows) ? q : x.kind === 'row' ? rows?.row : x.kind === 'prev' ? rows?.prev ?? null : e.value,
        guard: x.kind === 'guarded' ? e.version : null,
      }))
      if (q % 8 === 0) {
        this.counts.waits++
        await new Promise<void>((go) => {
          const off = main.ticker({ tick: () => { off(); go(); return true }, due: () => 0 })
        })
      }
      const outs = outsOf(planned)
      this.#ran(at, s, q, outs)
      const stream = sid(this.h, s)
      writes.forEach((x, n) => {
        const { o, w } = outs[n] as Out
        const number = BigInt(q) * 256n + BigInt(w)
        const said = `server ${at}: record ${s}/${q}'s write to ${x.row}`
        const handle = x.value === undefined
          ? target.remove([x.row], { from: e })
          : target.set([x.row], x.value, x.guard === null ? { from: e } : { from: e, if: { version: x.guard } })
        this.counts.writes++
        handle.then((ack) => {
          const when = this.#now()
          if (ack.version !== undefined) this.answers.push({ at: said, o, stream, number, answer: { done: true, seq: readVersionText(ack.version).seq }, when })
          else if (ack.skipped === true) this.answers.push({ at: said, o, stream, number, answer: { done: true, seq: null }, when })
          else this.fault ??= `monitor: D-answer: ${said} told done with no version, and not skipped`
        }, (err: unknown) => {
          this.answers.push({ at: said, o, stream, number, answer: { done: false, code: err instanceof FeroError ? err.code : String(err) }, when: this.#now() })
        })
      })
    }
  }

  /** Notes the rows given with a record; another run of it must be given the same. */
  #rowsGiven(at: number, key: string, { row, prev }: Around): void {
    const now = `${text(row)} after ${text(prev)}`
    const before = this.#given.get(key) ?? now
    this.#given.set(key, before)
    if (before !== now) this.fault ??= `monitor: D-rows: server ${at} was given record ${key} with ${now}, where an earlier run had ${before}`
  }

  /** Notes one run of record `s`/`q`; another run must have made the same outputs. */
  #ran(at: number, s: number, q: number, outs: readonly Out[]): void {
    this.counts.runs++
    const key = `${s}/${q}`
    const before = this.runs.get(key)
    if (before === undefined) {
      this.runs.set(key, { s, q, outs, n: 1, first: ++this.#event, times: [this.#now()] })
      return
    }
    before.n++
    before.times.push(this.#now())
    if (JSON.stringify(before.outs) !== JSON.stringify(outs)) this.fault ??= `monitor: D-once: server ${at} ran record ${key} with other outputs than before`
  }

  /**
   * A life client's bare mark, as it goes: its server, stream and number, and the life it went in
   * (`life`: the server's life and its stream's, so one deriver life on one client). It goes on a
   * done stream, where it must rise within a life.
   */
  sent(at: number, stream: bigint, number: bigint, life = ''): void {
    const s = Number(stream & 0xfffn)
    if (!this.#isDone(stream)) {
      if (this.#isOurs(stream)) this.fault ??= `monitor: D-bare: server ${at} sent a bare mark on source slot ${s}'s stream of writes`
      return
    }
    const key = `${at}/${life}/${s}`
    const before = this.#chain.get(key)
    if (before !== undefined && number <= before) this.fault ??= `monitor: D-bare: server ${at} sent a done mark of source slot ${s} at record ${number >> 8n} after one at record ${before >> 8n} in the same life: not chained`
    this.#chain.set(key, number)
    this.dones.push({ at, s, q: number >> 8n, event: ++this.#event })
  }

  /**
   * One of server `at`'s deriver prints, `runner` its deriver: an `expired` end or stop is read at
   * the step's end (D-stop). The life is counted here, since a jump may start the next in the same step.
   */
  said(at: number, line: string, runner: Runner | null): void {
    this.says.push(line)
    if (line.includes('stopped (expired)')) this.#heard.push({ at, end: null })
    else if (line.includes('no longer keeps records from its place')) {
      this.#heard.push({ at, end: { runner, lives: runner === null ? 0 : livesOf(runner).lives, floors: new Map(this.#floors), low: new Map() } })
    }
  }

  /** The world's cut of the source's log: each cut slot's floor. */
  cut(cuts: readonly Cut[]): void {
    for (const c of cuts) for (const [slot, seq] of c.at) this.#floors.set(slot, seq)
  }

  /** Whether a stream is one of the name's: a deriver's, bit 63, with the name's part. */
  #isOurs(stream: bigint | null): stream is bigint {
    return stream !== null && (stream & MARK_STREAM) !== 0n && ((stream & ~MARK_STREAM) >> 12n) === this.h
  }

  /** Whether a stream is one of the name's done streams: bit 63, bit 62, the name's part. */
  #isDone(stream: bigint | null): stream is bigint {
    return stream !== null && (stream & MARK_STREAM) !== 0n && ((stream & ~MARK_STREAM) >> 12n) === (this.h | DONE_PART)
  }

  /** A source slot's cursor, read as committed: the record its done stream names. */
  #cursor(s: number): bigint { return this.#done.get(s) ?? 0n }

  /**
   * After each outside step: what each log committed since, then D-lost over the change records
   * each source slot's cursor passed, then D-stop over the `expired` ends and stops the step's
   * prints named. `runnerOf` gives a server's runner now, or null.
   */
  step(read: Committed, runnerOf: (at: number) => Runner | null): void {
    for (const name of [SOURCE, TARGET]) {
      for (const g of [0, 1]) {
        const key = `${name}/${g}`
        const from = this.#next.get(key) ?? 1
        const got = read(name, g, from)
        if (got.commit < from) continue
        this.#next.set(key, got.commit + 1)
        this.#take(name, got.batches)
      }
    }
    // D-bare: by the end of the step that sent a done mark, the target's log has
    // committed each write of each change record of its slot up to the record it names, as the
    // issuer sends it only once each is answered, or its life's cursor had passed it.
    for (; this.#donesSeen < this.dones.length; this.#donesSeen++) {
      const d = this.dones[this.#donesSeen] as { readonly at: number, readonly s: number, readonly q: bigint }
      const stream = sid(this.h, d.s)
      for (const r of this.#recs.get(d.s) ?? []) {
        if (BigInt(r.q) > d.q) break
        for (const x of r.outs) {
          if (!this.#held.has(`${x.o}/${stream}/${BigInt(r.q) * 256n + BigInt(x.w)}`)) {
            throw new DeriveRed(`monitor: D-bare: server ${d.at} sent a done mark of source slot ${d.s} at record ${d.q}, where record ${r.q}'s write to ${x.row} was not in the target's log by the step's end`)
          }
        }
      }
    }
    // D-lost: a cursor passes a change record only once the target holds each of its outputs.
    for (const [s, owed] of this.#owed) {
      const cursor = this.#cursor(s)
      const stream = sid(this.h, s)
      let k = 0
      for (; k < owed.length; k++) {
        const r = owed[k] as { readonly q: number, readonly outs: readonly Out[] }
        if (BigInt(r.q) > cursor) break
        for (const x of r.outs) {
          if (!this.#held.has(`${x.o}/${stream}/${BigInt(r.q) * 256n + BigInt(x.w)}`)) {
            throw new DeriveRed(`monitor: D-lost: source slot ${s}'s cursor is record ${cursor}, past its change record ${r.q}, whose write to ${x.row} the target does not hold`)
          }
        }
      }
      if (k > 0) owed.splice(0, k)
    }
    // D-stop: a stop's cursors, at some step since its life ended, below a floor.
    for (const h of this.#heard) {
      if (h.end !== null) {
        this.#windows.set(h.at, h.end)
        continue
      }
      const w = this.#windows.get(h.at)
      if (w === undefined) throw new DeriveRed(`monitor: D-stop: server ${h.at}'s deriver stopped (expired) with no life ended expired before`)
      this.#lower(w)
      this.#windows.delete(h.at)
      this.stops++
      if (![...w.floors].some(([slot, f]) => (w.low.get(slot) ?? 0n) < BigInt(f))) {
        throw new DeriveRed(`monitor: D-stop: server ${h.at}'s deriver stopped (expired), where each cut slot's cursor was at or past its floor at every step since its life ended expired`)
      }
    }
    this.#heard = []
    for (const [at, w] of this.#windows) {
      const runner = runnerOf(at)
      if (runner !== w.runner) {
        this.#windows.delete(at)
      } else if (runner !== null && livesOf(runner).lives > w.lives) {
        this.#windows.delete(at)
      } else {
        this.#lower(w)
      }
    }
  }

  /** A window's lowest cursors, with the logs as read now. */
  #lower(w: Window): void {
    for (const slot of w.floors.keys()) {
      const c = this.#cursor(slot)
      const had = w.low.get(slot)
      if (had === undefined || c < had) w.low.set(slot, c)
    }
  }

  /** One log's batches, given one after another, into D-lost's state. */
  #take(name: string, bytes: Uint8Array): void {
    const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength)
    for (let at = 0; at < bytes.length;) {
      const len = dv.getUint32(at, true)
      const b = readEntry(bytes.subarray(at, at + len))
      at += len
      for (const r of b.records) {
        const body = r.body
        if (body.kind === 'skipped') continue
        if (name === SOURCE) {
          const row = body.kind === 'change' ? body.change.rows[0] : undefined
          if (body.kind !== 'change' || typeof row !== 'string') continue
          // As fn's entry reads it: a value only for a whole-row update.
          const c = body.change
          const whole = c.type === 'update' && c.path.length === 0 && c.at === null
          const outs = outsOf(this.#plan(row, c.type === 'remove', whole ? c.value : undefined))
          if (outs.length === 0) continue
          const s = slotOfStep(row)
          let list = this.#owed.get(s)
          if (list === undefined) this.#owed.set(s, list = [])
          list.push({ q: r.seq, outs })
          let all = this.#recs.get(s)
          if (all === undefined) this.#recs.set(s, all = [])
          all.push({ q: r.seq, outs })
        } else if (name === TARGET) {
          const stream = body.numbers.stream
          if (this.#isDone(stream)) {
            // A done stream holds bare marks at home alone.
            const n = BigInt(body.numbers.number)
            if (body.kind !== 'mark' || body.slot !== this.#home || (n & 255n) !== 255n) {
              throw new DeriveRed(`monitor: D-bare: a ${body.kind} on source slot ${Number(stream & 0xfffn)}'s done stream numbered ${n}${body.kind === 'mark' ? ` at slot ${body.slot}` : ''}, not a bare mark at home`)
            }
            const s = Number(stream & 0xfffn)
            if (n >> 8n > (this.#done.get(s) ?? 0n)) this.#done.set(s, n >> 8n)
            continue
          }
          if (!this.#isOurs(stream)) continue
          if (body.kind === 'mark') throw new DeriveRed(`monitor: D-bare: a bare mark on source slot ${Number(stream & 0xfffn)}'s stream of writes`)
          const step = body.kind === 'change' ? body.change.rows[0] : body.kind === 'outcome' ? body.rows[0] : undefined
          this.#held.add(`${slotOfStep(step as string | number)}/${stream}/${BigInt(body.numbers.number)}`)
        }
      }
    }
  }

  /** The records of the target on the name's done streams. */
  #doneRecs(target: Fold): Rec[] {
    const out: Rec[] = []
    for (const log of target.logs) for (const r of log.records) if (this.#isDone(r.stream)) out.push(r)
    return out
  }

  /** The records of the target on the name's streams. */
  #ours(target: Fold): Rec[] {
    const out: Rec[] = []
    for (const log of target.logs) {
      for (const r of log.records) if (this.#isOurs(r.stream)) out.push(r)
    }
    return out
  }

  /** Per source slot with a change record: the last of them, and the record its done stream names (D-done). */
  points(source: Fold, target: Fold): Point[] {
    const done = new Map<number, bigint>()
    for (const r of this.#doneRecs(target)) {
      const s = Number((r.stream as bigint) & 0xfffn)
      const d = BigInt(r.number as number | bigint) >> 8n
      if (d > (done.get(s) ?? 0n)) done.set(s, d)
    }
    const out: Point[] = []
    for (const [s, recs] of source.bySlot) {
      let last = 0
      for (const r of recs) if (r.kind === 'change') last = r.seq
      if (last > 0) out.push({ s, last, d: done.get(s) ?? 0n })
    }
    return out
  }

  /** D-done's check, for the heal's wait: the first slot whose cursor is below its last change record, or null. */
  behind(source: Fold, target: Fold, runners: readonly { runner: Runner, main: Main }[], running = true): string | null {
    for (const { runner, main } of runners) {
      if (runner.lag > 0) return `a deriver holds ${runner.lag} records not run`
      // A ticker's due, not the life's lease's, which is always due.
      if (main.tickersDue() !== null) return 'a deriver waits for its pause to end'
    }
    if (this.#windows.size > 0) return 'a deriver reads its marks again after `expired`'
    // After a stop for good, with no deriver running, nothing is left to wait for.
    if (this.stops > 0 && !running) return null
    for (const p of this.points(source, target)) {
      if (p.d < BigInt(p.last)) return `D-done: source slot ${p.s}'s done mark names record ${p.d}, below its last change record ${p.last}`
    }
    return null
  }

  /**
   * The D-monitors at the seed's end; a DeriveRed names the first that fails. `running` says
   * whether a deriver of the last lives runs at the end: with none after an `expired` stop, D-fold
   * and D-done do not hold.
   */
  check(source: Fold, target: Fold, running = true): void {
    const red = (text: string): never => { throw new DeriveRed(`monitor: ${text}`) }
    if (this.fault !== null) red(this.fault.replace(/^monitor: /, ''))
    // D-rows: what `fn` was given with each record is the log's fold right after and before it.
    for (const vs of this.rows ? source.rows.values() : []) {
      for (const [i, v] of vs.entries()) {
        const key = `${v.rec.slot}/${v.seq}`, got = this.#given.get(key)
        const want = `${text(v.value)} after ${text(vs[i - 1]?.value)}`
        if (got !== undefined && got !== want) red(`D-rows: record ${key} was given with ${got}, where the log has ${want}`)
      }
    }
    const gone = this.stops > 0 && !running
    const points = this.points(source, target)
    const cursors = new Map(points.map((p) => [p.s, p.d]))
    // D-once: each output of each record run is one record of the target, and no record is not
    // one; after a stop for good, at most one past its slot's cursor.
    const want = new Map<string, { what: string, loose: boolean }>()
    for (const { s, q, outs } of this.runs.values()) {
      const stream = sid(this.h, s)
      const loose = gone && BigInt(q) > (cursors.get(s) ?? 0n)
      for (const x of outs) want.set(`${x.o}/${stream}/${BigInt(q) * 256n + BigInt(x.w)}`, { what: `record ${s}/${q}'s write to ${x.row}`, loose })
    }
    const found = new Map<string, Rec[]>()
    for (const r of this.#ours(target)) {
      const id = `${r.slot}/${r.stream as bigint}/${BigInt(r.number as number | bigint)}`
      const list = found.get(id)
      if (list === undefined) found.set(id, [r])
      else list.push(r)
    }
    for (const [id, { what, loose }] of want) {
      const n = found.get(id)?.length ?? 0
      if (n !== 1 && !(loose && n === 0)) red(`D-once: ${what} is ${n} records of the target's log, not ${loose ? 'one or none' : 'one'}`)
    }
    // D-bare: each done mark is a bare mark at home (`step`) and names a record of its slot.
    for (const r of this.#doneRecs(target)) {
      const n = BigInt(r.number as number | bigint)
      const s = Number((r.stream as bigint) & 0xfffn)
      const last = (source.bySlot.get(s) ?? []).reduce((m, c) => Math.max(m, c.seq), 0)
      if (n >> 8n > BigInt(last)) red(`D-bare: a done mark of source slot ${s} at record ${n >> 8n}, past the slot's last record ${last}`)
    }
    // Each sent after fn first ran each change record of its slot up to it; that each write of
    // them was in the log by then is checked at the step's end (`step`).
    for (const d of this.dones) {
      for (const c of source.bySlot.get(d.s) ?? []) {
        if (c.kind !== 'change' || BigInt(c.seq) > d.q) continue
        const run = this.runs.get(`${d.s}/${c.seq}`)
        if (run === undefined || run.first > d.event) red(`D-bare: server ${d.at} sent a done mark of source slot ${d.s} at record ${d.q} before fn ${run === undefined ? 'ever ran' : 'first ran'} its change record ${c.seq}`)
      }
    }
    for (const [id, recs] of found) {
      if (!want.has(id)) red(`D-once: the target's record ${(recs[0] as Rec).group}/${(recs[0] as Rec).at}, at ${id}, is no output fn made`)
    }
    // D-answer: `done` names a change there with that version; `skipped`, a later number there
    // committed before the answer; a refusal on the row, its outcome record.
    const byStream = new Map<string, Rec[]>()
    for (const r of this.#ours(target)) {
      const id = `${r.slot}/${r.stream as bigint}`
      const list = byStream.get(id)
      if (list === undefined) byStream.set(id, [r])
      else list.push(r)
    }
    for (const a of this.answers) {
      const recs = found.get(`${a.o}/${a.stream}/${a.number}`)
      const rec = recs?.[0]
      if (a.answer.done && a.answer.seq === null) {
        // A repeat whose kept answer was replaced: a later number at its slot on its stream was
        // committed before the answer came (a later write of this life, an earlier life's, or the
        // other deriver's). Its own record is D-once's.
        const later = (byStream.get(`${a.o}/${a.stream}`) ?? []).some((r) => BigInt(r.number as number | bigint) > a.number && r.time <= a.when)
        if (!later) red(`D-answer: ${a.at} told skipped, where no later number at its slot and stream was committed before the answer`)
      } else if (a.answer.done) {
        if (rec === undefined || rec.kind !== 'change' || rec.seq !== a.answer.seq) red(`D-answer: ${a.at} told done at ${a.answer.seq}, where the log holds ${rec === undefined ? 'nothing' : `a ${rec.kind} at ${rec.seq}`}`)
      } else {
        const code = ROW_REFUSALS[a.answer.code]
        if (code === undefined) continue
        if (rec === undefined || rec.kind !== 'outcome' || rec.refusal !== code) red(`D-answer: ${a.at} refused ${a.answer.code}, where the log holds ${rec === undefined ? 'nothing' : `a ${rec.kind}${rec.refusal === null ? '' : ` refused ${rec.refusal}`}`}`)
      }
    }
    if (gone) return
    // D-fold: each `o:` row is the source's row through fn.
    const fold = new Map<string, string>()
    for (const [row, vs] of source.rows) {
      const v = vs[vs.length - 1]?.value
      if (!row.startsWith('x') && v !== undefined) fold.set(`o:${row}`, text(v))
    }
    const got = new Map<string, string>()
    for (const [row, vs] of target.rows) {
      const v = vs[vs.length - 1]?.value
      if (row.startsWith('o:') && v !== undefined) got.set(row, text(v))
    }
    for (const [row, v] of fold) if (got.get(row) !== v) red(`D-fold: ${row} is ${got.get(row) ?? 'absent'}, where the source's fold through fn gives ${v}`)
    for (const [row, v] of got) if (!fold.has(row)) red(`D-fold: ${row} is ${v}, where the source's fold through fn gives none`)
    // D-done: each slot's cursor is at its last change record.
    for (const p of points) {
      if (p.d < BigInt(p.last)) red(`D-done: source slot ${p.s}'s done mark names record ${p.d}, below its last change record ${p.last}`)
    }
  }

  /** 5.3's counts this record holds: (b), (c), (e) and (h). */
  reach(target: Fold): Pick<Reach, 'b' | 'c' | 'e' | 'h'> {
    let b = 0, c = 0, e = 0
    for (const a of this.answers) {
      if (a.answer.done && a.answer.seq === null) b++
      else if (!a.answer.done && ROW_REFUSALS[a.answer.code] !== undefined) c++
    }
    // (e): a run later than the writer time of one of its record's outputs.
    const time = new Map<string, number>()
    for (const r of this.#ours(target)) {
      const id = `${r.slot}/${r.stream as bigint}/${BigInt(r.number as number | bigint)}`
      if (!time.has(id)) time.set(id, r.time)
    }
    for (const { s, q, outs, times } of this.runs.values()) {
      if (times.length < 2) continue
      const stream = sid(this.h, s)
      let first: number | null = null
      for (const x of outs) {
        const t = time.get(`${x.o}/${stream}/${BigInt(q) * 256n + BigInt(x.w)}`)
        if (t !== undefined && (first === null || t < first)) first = t
      }
      if (first !== null && times.slice(1).some((t) => t > (first as number))) e++
    }
    return { b, c, e, h: this.stops }
  }
}

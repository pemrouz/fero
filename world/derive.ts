// The deriver in the full-stack world (server/derive/DESIGN.md 6.4, R4b's picks): `fn`, the
// record of what `fn` and its writes did, and the D-monitors over the committed logs.
//
// `fn` (pick 3) reads `orders` and writes `totals`, under the one name `world`. Per record at row
// `k`: a row whose key starts with `x` gives nothing; a whole-row set of `v` gives a marked set of
// `o:k` to `v`, then of `s:k` to the record's sequence, and, when `v` is a multiple of 4, of `u:k`
// guarded by the source record's own version; a remove gives a marked remove of `o:k`. Every
// eighth record, by its sequence, waits for the server's next step first.
//
// The monitors (pick 7), at the seed's end: D-once, D-fold, D-answer, D-bare and D-done; the heal
// waits on D-done's check (pick 6).
//
// Since R4c (its picks 5 to 8): D-lost after every outside step, over the committed logs as the
// copy with the highest commit holds them, read as they grow; D-stop at each `expired` stop;
// D-bare's order, by the world's own count of events; and 5.3's reach counts.
//
// Since R5 (its picks 2 and 7): each source slot's done stream. A done mark is a bare mark at home,
// sent once each write of every record of its slot up to it was answered; D-lost and D-stop read
// a cursor as the higher of the lowest mark's and the done mark's, and D-done holds each slot's
// done mark at its last change record.
import { type Entry, Loop, type Runner } from '../server/derive/derive.ts'
import { DONE_PART, hid, namePart, partitionOf, sid } from '../server/derive/issue.ts'
import { homeSlot } from '../server/derive/marks.ts'
import { type Main } from '../server/main.ts'
import { type ServerOpened } from '../server/open.ts'
import { FeroError } from '../client/src/error.ts'
import { readBatch } from '../client/src/codec/batch.ts'
import { slotOfStep, slotOfText } from '../client/src/codec/slot.ts'
import { readVersionText } from '../client/src/codec/version.ts'
import { MARK_STREAM } from '../client/src/codec/record.ts'
import { type Fold, type Rec } from './log.ts'
import { type Cut } from './wasm.ts'

/** The deriver's name, its source and its target. */
export const NAME = 'world'
export const SOURCE = 'orders'
export const TARGET = 'totals'
export const GROUPS = '#groups'

/** The refusal codes a marked write is logged with on its row (`srchi-marks.6`), by the error's code. */
const ROW_REFUSALS: Readonly<Record<string, number>> = { conflict: 50, 'absent-row': 15 }

/** One write `fn` made in a run of a record: its row, its output slot and its `w` there. */
interface Out { readonly row: string, readonly o: number, readonly w: number }

/** One of `fn`'s writes for a record, as planned: its row, and what it writes there. */
interface Planned { readonly row: string, readonly kind: 'value' | 'remove' | 'seq' | 'guarded' }

/**
 * `fn`'s writes for a record at row `k` (pick 3 of R4b): a function of the record alone, so D-lost
 * reads them from the log for records no life ran too (R4c's pick 5).
 */
export const plan = (k: string, remove: boolean, value: unknown): Planned[] => {
  if (k.startsWith('x')) return []
  if (remove) return [{ row: `o:${k}`, kind: 'remove' }]
  if (value === undefined) return []
  const out: Planned[] = [{ row: `o:${k}`, kind: 'value' }, { row: `s:${k}`, kind: 'seq' }]
  if (typeof value === 'number' && value % 4 === 0) out.push({ row: `u:${k}`, kind: 'guarded' })
  return out
}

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

/** A cursor from a slot's lowest mark (2.4 step 4), the world's own: records at or below it are done; R5's done mark may raise it (`#lowOf`). */
const cursorOf = (m: bigint): bigint => {
  const r = m >> 8n
  return r === 0n ? 0n : r - 1n
}

/** A source slot's restart cursor, the output slot whose mark was lowest, that mark, and the record the done stream names (R5). */
interface Low { readonly c: bigint, readonly o: number, readonly m: bigint, readonly d: bigint }

/** An `expired` life end, from the step it came in to the stop or the jump after it (R4c's pick 6). */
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

/** 5.3's counts of one seed (R4c's pick 8), (a) and (f) the world's. */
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

/** A source slot's restart point (D-done): by pick 2's rule, the record after the higher of the lowest mark's cursor and the done mark; which output holds the lowest mark, that mark, and the record its done stream names (R5). */
interface Point { readonly s: number, readonly r: bigint, readonly last: number, readonly o: number, readonly m: bigint, readonly d: bigint }

export class Derivation {
  /** The name part of `world`. */
  readonly h = namePart(NAME)
  /** The world's time, milliseconds since 1970: when each answer came. */
  readonly #now: () => number

  constructor(now: () => number) {
    this.#now = now
  }

  /**
   * Each source record `fn` ran, `<s>/<q>`: its outputs, the same in every run, how many runs, the
   * world's event of its first, and each run's world time.
   */
  readonly runs = new Map<string, { readonly s: number, readonly q: number, readonly outs: readonly Out[], n: number, readonly first: number, readonly times: number[] }>()
  /** The world's own count of events (R4c's pick 7): each record's first run, each bare mark sent. */
  #event = 0
  /** Each bare mark a life client sent: the server, the source slot, the output slot, the record it names, its event. */
  readonly bares: { readonly at: number, readonly s: number, readonly o: number, readonly q: bigint, readonly event: number }[] = []
  /** Each done mark a life client sent (R5): the server, the source slot, the output slot, the record it names, its event and world time. */
  readonly dones: { readonly at: number, readonly s: number, readonly o: number, readonly q: bigint, readonly event: number, readonly when: number }[] = []
  readonly answers: Said[] = []
  /** The deriver's one-line prints. */
  readonly says: string[] = []
  /** Prints of an `expired` end or stop not yet read by a step, by server, in order. */
  #heard: { readonly at: number, readonly stop: boolean }[] = []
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
  /** D-lost's reads (R4c's pick 5): each log's next index, by `<name>/<group>`. */
  readonly #next = new Map<string, number>()
  /** Each source slot's change records with outputs that no cursor has passed yet, in order. */
  readonly #owed = new Map<number, { readonly q: number, readonly outs: readonly Out[] }[]>()
  /** Each source slot's change records with outputs, all of them, in order (R5's done marks). */
  readonly #recs = new Map<number, { readonly q: number, readonly outs: readonly Out[] }[]>()
  /** How many of `dones` a step's end has checked. */
  #donesSeen = 0
  /** Each done stream's last number sent, by server, life and source slot (R5's pick 7, chained). */
  readonly #chain = new Map<string, bigint>()
  /** The target's changes and outcomes on the name's streams, `<o>/<stream>/<number>`. */
  readonly #held = new Set<string>()
  /** The target's highest number at each output slot on each of the name's streams, `<o>/<stream>`. */
  readonly #marks = new Map<string, bigint>()
  /** Each source slot's joined output slots, as `#groups` holds them. */
  readonly #joined = new Map<number, Set<number>>()
  /** Each source slot's done record, as the target's committed done marks name it (R5). */
  readonly #done = new Map<number, bigint>()
  readonly #home = homeSlot(NAME)
  readonly #part = partitionOf(TARGET, this.h)

  /** `fn` for one life of server `at`, on its main thread and its handle of the target. */
  fn(at: number, main: Main, target: ServerOpened): (e: Entry) => Promise<void> {
    return async (e) => {
      const k = e.partition
      const s = slotOfText(k)
      const q = readVersionText(e.version).seq
      const planned = plan(k, e.rec.type === 'remove', e.value)
      const writes = planned.map((x) => ({
        row: x.row,
        value: x.kind === 'remove' ? undefined : x.kind === 'seq' ? q : e.value,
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
   * A life client's bare mark, as it goes (R4c's pick 7): its server, stream, output slot and
   * number, and the life it went in (`life`: the server's life and its stream's, so one deriver
   * life on one client). A done mark must rise on its stream within a life (R5's pick 7, chained).
   */
  sent(at: number, stream: bigint, o: number, number: bigint, life = ''): void {
    if (this.#isDone(stream)) {
      const s = Number(stream & 0xfffn)
      const key = `${at}/${life}/${s}`
      const before = this.#chain.get(key)
      if (before !== undefined && number <= before) this.fault ??= `monitor: D-bare: server ${at} sent a done mark of source slot ${s} at record ${number >> 8n} after one at record ${before >> 8n} in the same life: not chained`
      this.#chain.set(key, number)
      this.dones.push({ at, s, o, q: number >> 8n, event: ++this.#event, when: this.#now() })
      return
    }
    if (!this.#isOurs(stream)) return
    this.bares.push({ at, s: Number(stream & 0xfffn), o, q: number >> 8n, event: ++this.#event })
  }

  /** One of server `at`'s deriver prints: an `expired` end or stop is read at the step's end (D-stop). */
  said(at: number, line: string): void {
    this.says.push(line)
    if (line.includes('stopped (expired)')) this.#heard.push({ at, stop: true })
    else if (line.includes('no longer keeps records from its place')) this.#heard.push({ at, stop: false })
  }

  /** The world's cut of the source's log (R4c's pick 4): each cut slot's floor. */
  cut(cuts: readonly Cut[]): void {
    for (const c of cuts) for (const [slot, seq] of c.at) this.#floors.set(slot, seq)
  }

  /** Whether a stream is one of the name's: a deriver's, bit 63, with the name's part. */
  #isOurs(stream: bigint | null): stream is bigint {
    return stream !== null && (stream & MARK_STREAM) !== 0n && ((stream & ~MARK_STREAM) >> 12n) === this.h
  }

  /** Whether a stream is one of the name's done streams (R5): bit 63, bit 62, the name's part. */
  #isDone(stream: bigint | null): stream is bigint {
    return stream !== null && (stream & MARK_STREAM) !== 0n && ((stream & ~MARK_STREAM) >> 12n) === (this.h | DONE_PART)
  }

  /**
   * A source slot's cursor, read as committed: the higher of the lowest mark's over its joined
   * output slots and home, and the record its done stream names (R5, pick 2).
   */
  #lowOf(s: number): Low {
    const stream = sid(this.h, s)
    const d = this.#done.get(s) ?? 0n
    let low: Low | null = null
    for (const o of [...(this.#joined.get(s) ?? []), this.#home]) {
      const m = this.#marks.get(`${o}/${stream}`) ?? 0n
      if (low === null || m < low.m) low = { c: cursorOf(m) > d ? cursorOf(m) : d, o, m, d }
    }
    return low as Low
  }

  /**
   * After each outside step (R4c's picks 5 and 6): what each log committed since, then D-lost over
   * the change records each source slot's cursor passed, then D-stop over the `expired` ends and
   * stops the step's prints named. `runnerOf` gives a server's runner now, or null.
   */
  step(read: Committed, runnerOf: (at: number) => Runner | null): void {
    for (const name of [SOURCE, TARGET, GROUPS]) {
      for (const g of [0, 1]) {
        const key = `${name}/${g}`
        const from = this.#next.get(key) ?? 1
        const got = read(name, g, from)
        if (got.commit < from) continue
        this.#next.set(key, got.commit + 1)
        this.#take(name, got.batches)
      }
    }
    // D-bare's done half (R5's pick 7): by the end of the step that sent a done mark, the target's
    // log has committed each write of each change record of its slot up to the record it names,
    // as the issuer sends it only once each is answered, or its life's cursor had passed it.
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
      const low = this.#lowOf(s)
      const stream = sid(this.h, s)
      let k = 0
      for (; k < owed.length; k++) {
        const r = owed[k] as { readonly q: number, readonly outs: readonly Out[] }
        if (BigInt(r.q) > low.c) break
        for (const x of r.outs) {
          if (!this.#held.has(`${x.o}/${stream}/${BigInt(r.q) * 256n + BigInt(x.w)}`)) {
            throw new DeriveRed(`monitor: D-lost: source slot ${s}'s cursor is record ${low.c} (output slot ${low.o}'s mark ${low.m}, the done mark's record ${low.d}), past its change record ${r.q}, whose write to ${x.row} the target does not hold`)
          }
        }
      }
      if (k > 0) owed.splice(0, k)
    }
    // D-stop: a stop's cursors, at some step since its life ended, below a floor.
    for (const h of this.#heard) {
      if (!h.stop) {
        const runner = runnerOf(h.at)
        this.#windows.set(h.at, { runner, lives: runner === null ? 0 : livesOf(runner).lives, floors: new Map(this.#floors), low: new Map() })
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
      const c = this.#lowOf(slot).c
      const had = w.low.get(slot)
      if (had === undefined || c < had) w.low.set(slot, c)
    }
  }

  /** One log's batches, given one after another, into D-lost's state. */
  #take(name: string, bytes: Uint8Array): void {
    const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength)
    for (let at = 0; at < bytes.length;) {
      const len = dv.getUint32(at, true)
      const b = readBatch(bytes.subarray(at, at + len))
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
          const outs = outsOf(plan(row, c.type === 'remove', whole ? c.value : undefined))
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
            // A done stream holds bare marks at home alone (R5's pick 7).
            const n = BigInt(body.numbers.number)
            if (body.kind !== 'mark' || body.slot !== this.#home || (n & 255n) !== 255n) {
              throw new DeriveRed(`monitor: D-bare: a ${body.kind} on source slot ${Number(stream & 0xfffn)}'s done stream numbered ${n}${body.kind === 'mark' ? ` at slot ${body.slot}` : ''}, not a bare mark at home`)
            }
            const s = Number(stream & 0xfffn)
            if (n >> 8n > (this.#done.get(s) ?? 0n)) this.#done.set(s, n >> 8n)
            continue
          }
          if (!this.#isOurs(stream)) continue
          const step = body.kind === 'change' ? body.change.rows[0] : body.kind === 'outcome' ? body.rows[0] : undefined
          const o = body.kind === 'mark' ? body.slot : slotOfStep(step as string | number)
          const n = BigInt(body.numbers.number)
          if (body.kind !== 'mark') this.#held.add(`${o}/${stream}/${n}`)
          const id = `${o}/${stream}`
          if (n > (this.#marks.get(id) ?? 0n)) this.#marks.set(id, n)
        } else if (body.kind === 'change' && body.change.type !== 'remove') {
          const [p, row] = body.change.rows
          const m = p === this.#part && typeof row === 'string' ? /^j:(\d+):(\d+)$/.exec(row) : null
          if (m === null) continue
          const s = Number(m[1])
          let set = this.#joined.get(s)
          if (set === undefined) this.#joined.set(s, set = new Set())
          set.add(Number(m[2]))
        }
      }
    }
  }

  /** Each output slot `#groups` holds a join to, per source slot (`j:<s>:<o>` rows of the name's partition). */
  joins(groups: readonly Uint8Array[]): Map<number, Set<number>> {
    const part = partitionOf(TARGET, this.h)
    const out = new Map<number, Set<number>>()
    for (const bytes of groups) {
      const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength)
      for (let at = 0; at < bytes.length;) {
        const len = dv.getUint32(at, true)
        const b = readBatch(bytes.subarray(at, at + len))
        for (const r of b.records) {
          if (r.body.kind !== 'change') continue
          const [p, row] = r.body.change.rows
          if (p !== part || typeof row !== 'string') continue
          const m = /^j:(\d+):(\d+)$/.exec(row)
          if (m === null || r.body.change.type === 'remove') continue
          const s = Number(m[1]), o = Number(m[2])
          let set = out.get(s)
          if (set === undefined) out.set(s, set = new Set())
          set.add(o)
        }
        at += len
      }
    }
    return out
  }

  /** The records of the target on the name's done streams (R5). */
  #doneRecs(target: Fold): Rec[] {
    const out: Rec[] = []
    for (const log of target.logs) for (const r of log.records) if (this.#isDone(r.stream)) out.push(r)
    return out
  }

  /** The records of the target on the name's streams. */
  #ours(target: Fold): Rec[] {
    const out: Rec[] = []
    for (const log of target.logs) {
      for (const r of log.records) if (r.stream !== null && (r.stream & MARK_STREAM) !== 0n && ((r.stream & ~MARK_STREAM) >> 12n) === this.h) out.push(r)
    }
    return out
  }

  /** Per source slot with a change record: its restart point and its last change record (D-done). */
  points(source: Fold, target: Fold, joins: Map<number, Set<number>>): Point[] {
    const marks = new Map<string, bigint>()
    for (const r of this.#ours(target)) {
      const id = `${r.slot}/${r.stream as bigint}`
      const n = BigInt(r.number as number | bigint)
      if (n > (marks.get(id) ?? 0n)) marks.set(id, n)
    }
    const done = new Map<number, bigint>()
    for (const r of this.#doneRecs(target)) {
      const s = Number((r.stream as bigint) & 0xfffn)
      const d = BigInt(r.number as number | bigint) >> 8n
      if (d > (done.get(s) ?? 0n)) done.set(s, d)
    }
    const home = homeSlot(NAME)
    const out: Point[] = []
    for (const [s, recs] of source.bySlot) {
      let last = 0
      for (const r of recs) if (r.kind === 'change') last = r.seq
      if (last === 0) continue
      const stream = sid(this.h, s)
      let low: bigint | null = null
      let at = home
      for (const o of [...(joins.get(s) ?? []), home]) {
        const m = marks.get(`${o}/${stream}`) ?? 0n
        if (low === null || m < low) {
          low = m
          at = o
        }
      }
      // R5's amendment: the restart point is the record after pick 2's cursor, so a done mark
      // raises it past an output whose bare mark was lost with its life.
      const d = done.get(s) ?? 0n
      const r = (low ?? 0n) >> 8n
      out.push({ s, r: d > 0n && d + 1n > r ? d + 1n : r, last, o: at, m: low ?? 0n, d })
    }
    return out
  }

  /** D-done's check, for the heal's wait: the first slot whose restart point is below its last change record, or null. */
  behind(source: Fold, target: Fold, groups: readonly Uint8Array[], runners: readonly { runner: Runner, main: Main }[], running = true): string | null {
    for (const { runner, main } of runners) {
      if (runner.lag > 0) return `a deriver holds ${runner.lag} records not run`
      // A ticker's due, not the life's lease's, which is always due (S5b's pick 11).
      if (main.tickersDue() !== null) return 'a deriver waits for its pause to end'
    }
    // R4c's pick 6: after a stop for good, with no deriver running, nothing is left to wait for.
    if (this.stops > 0 && !running) return null
    for (const p of this.points(source, target, this.joins(groups))) {
      if (p.r < BigInt(p.last)) return `D-done: source slot ${p.s}'s restart point is record ${p.r}, below its last change record ${p.last} (output slot ${p.o}'s mark ${p.m})`
      if (p.d < BigInt(p.last)) return `D-done: source slot ${p.s}'s done mark names record ${p.d}, below its last change record ${p.last}`
    }
    return null
  }

  /**
   * The D-monitors at the seed's end (pick 7); a DeriveRed names the first that fails. `running`
   * says whether a deriver of the last lives runs at the end: with none after an `expired` stop,
   * D-fold and D-done do not hold (R4c's pick 6).
   */
  check(source: Fold, target: Fold, groups: readonly Uint8Array[], running = true): void {
    const red = (text: string): never => { throw new DeriveRed(`monitor: ${text}`) }
    if (this.fault !== null) red(this.fault.replace(/^monitor: /, ''))
    const gone = this.stops > 0 && !running
    const points = this.points(source, target, this.joins(groups))
    const restart = new Map(points.map((p) => [p.s, p.r]))
    // D-once: each output of each record run is one record of the target, and no record is not
    // one; after a stop for good, at most one at or past its slot's last restart point.
    const want = new Map<string, { what: string, loose: boolean }>()
    for (const { s, q, outs } of this.runs.values()) {
      const stream = sid(this.h, s)
      const loose = gone && BigInt(q) >= (restart.get(s) ?? 0n)
      for (const x of outs) want.set(`${x.o}/${stream}/${BigInt(q) * 256n + BigInt(x.w)}`, { what: `record ${s}/${q}'s write to ${x.row}`, loose })
    }
    const found = new Map<string, Rec[]>()
    for (const r of this.#ours(target)) {
      if (r.kind === 'mark') {
        // D-bare: numbered (q, 255), after fn ran each change record of its slot up to q.
        const n = BigInt(r.number as number | bigint)
        const s = Number((r.stream as bigint) & 0xfffn)
        if ((n & 255n) !== 255n) red(`D-bare: a bare mark at slot ${r.slot} numbered ${n}, not q × 256 + 255`)
        // The record it names may be no change (an outcome, a mark: a join names the record before
        // its own), so it must be a record of the slot, and every change record up to it must have run.
        const recs = source.bySlot.get(s) ?? []
        const last = recs.reduce((m, c) => Math.max(m, c.seq), 0)
        if (n >> 8n > BigInt(last)) red(`D-bare: a bare mark of source slot ${s} at record ${n >> 8n}, past the slot's last record ${last}`)
        for (const c of recs) {
          if (c.kind === 'change' && BigInt(c.seq) <= n >> 8n && !this.runs.has(`${s}/${c.seq}`)) {
            red(`D-bare: a bare mark of source slot ${s} at record ${n >> 8n}, past its change record ${c.seq}, which fn never ran`)
          }
        }
        continue
      }
      const id = `${r.slot}/${r.stream as bigint}/${BigInt(r.number as number | bigint)}`
      const list = found.get(id)
      if (list === undefined) found.set(id, [r])
      else list.push(r)
    }
    for (const [id, { what, loose }] of want) {
      const n = found.get(id)?.length ?? 0
      if (n !== 1 && !(loose && n === 0)) red(`D-once: ${what} is ${n} records of the target's log, not ${loose ? 'one or none' : 'one'}`)
    }
    // D-bare's order (R4c's pick 7): each bare mark sent after fn first ran each change record of
    // its slot up to the record it names, in any life of any deriver.
    for (const b of this.bares) {
      for (const c of source.bySlot.get(b.s) ?? []) {
        if (c.kind !== 'change' || BigInt(c.seq) > b.q) continue
        const run = this.runs.get(`${b.s}/${c.seq}`)
        if (run === undefined || run.first > b.event) red(`D-bare: server ${b.at} sent a bare mark of source slot ${b.s} at record ${b.q} to output slot ${b.o} before fn ${run === undefined ? 'ever ran' : 'first ran'} its change record ${c.seq}`)
      }
    }
    // The done marks (R5's pick 7): each a bare mark at home, of a record of its slot, every change
    // record up to it run; and each sent once every write of each of those records was answered.
    for (const r of this.#doneRecs(target)) {
      const n = BigInt(r.number as number | bigint)
      const s = Number((r.stream as bigint) & 0xfffn)
      if (r.kind !== 'mark' || r.slot !== this.#home || (n & 255n) !== 255n) red(`D-bare: a ${r.kind} on source slot ${s}'s done stream numbered ${n} at slot ${r.slot}, not a bare mark at home`)
      const recs = source.bySlot.get(s) ?? []
      const last = recs.reduce((m, c) => Math.max(m, c.seq), 0)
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
        // committed before the answer came (a later write or bare mark of this life, an earlier
        // life's, or the other deriver's). Its own record is D-once's.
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
      if (!row.startsWith('x') && v !== undefined) fold.set(`o:${row}`, JSON.stringify(v))
    }
    const got = new Map<string, string>()
    for (const [row, vs] of target.rows) {
      const v = vs[vs.length - 1]?.value
      if (row.startsWith('o:') && v !== undefined) got.set(row, JSON.stringify(v))
    }
    for (const [row, v] of fold) if (got.get(row) !== v) red(`D-fold: ${row} is ${got.get(row) ?? 'absent'}, where the source's fold through fn gives ${v}`)
    for (const [row, v] of got) if (!fold.has(row)) red(`D-fold: ${row} is ${v}, where the source's fold through fn gives none`)
    // D-done: each slot's restart point at or past its last change record, and its done mark (R5).
    for (const p of points) {
      if (p.r < BigInt(p.last)) red(`D-done: source slot ${p.s}'s restart point is record ${p.r}, below its last change record ${p.last}`)
      if (p.d < BigInt(p.last)) red(`D-done: source slot ${p.s}'s done mark names record ${p.d}, below its last change record ${p.last}`)
    }
  }

  /** 5.3's counts this record holds (R4c's pick 8): (b), (c), (e) and (h). */
  reach(target: Fold): Pick<Reach, 'b' | 'c' | 'e' | 'h'> {
    let b = 0, c = 0, e = 0
    for (const a of this.answers) {
      if (a.answer.done && a.answer.seq === null) b++
      else if (!a.answer.done && ROW_REFUSALS[a.answer.code] !== undefined) c++
    }
    // (e): a run later than the writer time of one of its record's outputs.
    const time = new Map<string, number>()
    for (const r of this.#ours(target)) {
      if (r.kind === 'mark') continue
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

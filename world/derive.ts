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
import { type Entry, type Runner } from '../server/derive/derive.ts'
import { namePart, partitionOf, sid } from '../server/derive/issue.ts'
import { homeSlot } from '../server/derive/marks.ts'
import { type Main } from '../server/main.ts'
import { type ServerOpened } from '../server/open.ts'
import { FeroError } from '../client/src/error.ts'
import { readBatch } from '../client/src/codec/batch.ts'
import { slotOfText } from '../client/src/codec/slot.ts'
import { readVersionText } from '../client/src/codec/version.ts'
import { MARK_STREAM } from '../client/src/codec/record.ts'
import { type Fold, type Rec } from './log.ts'

/** The deriver's name, its source and its target. */
export const NAME = 'world'
export const SOURCE = 'orders'
export const TARGET = 'totals'
export const GROUPS = '#groups'

/** The refusal codes a marked write is logged with on its row (`srchi-marks.6`), by the error's code. */
const ROW_REFUSALS: Readonly<Record<string, number>> = { conflict: 50, 'absent-row': 15 }

/** One write `fn` made in a run of a record: its row, its output slot and its `w` there. */
interface Out { readonly row: string, readonly o: number, readonly w: number }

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

/** A source slot's restart point (D-done): the lowest mark over its joined outputs and home, and which output holds it. */
interface Point { readonly s: number, readonly r: bigint, readonly last: number, readonly o: number, readonly m: bigint }

export class Derivation {
  /** The name part of `world`. */
  readonly h = namePart(NAME)
  /** The world's time, milliseconds since 1970: when each answer came. */
  readonly #now: () => number

  constructor(now: () => number) {
    this.#now = now
  }

  /** Each source record `fn` ran, `<s>/<q>`: its outputs, the same in every run, and how many runs. */
  readonly runs = new Map<string, { readonly s: number, readonly q: number, readonly outs: readonly Out[], n: number }>()
  readonly answers: Said[] = []
  /** The deriver's one-line prints. */
  readonly says: string[] = []
  /** Records run, writes made, `fn`'s waits for a step. */
  readonly counts = { runs: 0, writes: 0, waits: 0 }
  /** The first fault of `fn`: a run that made other outputs than an earlier run of its record. */
  fault: string | null = null

  /** `fn` for one life of server `at`, on its main thread and its handle of the target. */
  fn(at: number, main: Main, target: ServerOpened): (e: Entry) => Promise<void> {
    return async (e) => {
      const k = e.partition
      const s = slotOfText(k)
      const q = readVersionText(e.version).seq
      const writes: { row: string, value: unknown, guard: string | null }[] = []
      if (!k.startsWith('x')) {
        if (e.rec.type === 'remove') writes.push({ row: `o:${k}`, value: undefined, guard: null })
        else if (e.value !== undefined) {
          writes.push({ row: `o:${k}`, value: e.value, guard: null }, { row: `s:${k}`, value: q, guard: null })
          if (typeof e.value === 'number' && e.value % 4 === 0) writes.push({ row: `u:${k}`, value: e.value, guard: e.version })
        }
      }
      if (q % 8 === 0) {
        this.counts.waits++
        await new Promise<void>((go) => {
          const off = main.ticker({ tick: () => { off(); go(); return true }, due: () => 0 })
        })
      }
      const count = new Map<number, number>()
      const outs: Out[] = writes.map((x) => {
        const o = slotOfText(x.row)
        const w = count.get(o) ?? 0
        count.set(o, w + 1)
        return { row: x.row, o, w }
      })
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
      this.runs.set(key, { s, q, outs, n: 1 })
      return
    }
    before.n++
    if (JSON.stringify(before.outs) !== JSON.stringify(outs)) this.fault ??= `monitor: D-once: server ${at} ran record ${key} with other outputs than before`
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
      out.push({ s, r: (low ?? 0n) >> 8n, last, o: at, m: low ?? 0n })
    }
    return out
  }

  /** D-done's check, for the heal's wait: the first slot whose restart point is below its last change record, or null. */
  behind(source: Fold, target: Fold, groups: readonly Uint8Array[], runners: readonly { runner: Runner, main: Main }[]): string | null {
    for (const { runner, main } of runners) {
      if (runner.lag > 0) return `a deriver holds ${runner.lag} records not run`
      if (main.due() !== null) return 'a deriver waits for its pause to end'
    }
    for (const p of this.points(source, target, this.joins(groups))) {
      if (p.r < BigInt(p.last)) return `D-done: source slot ${p.s}'s restart point is record ${p.r}, below its last change record ${p.last} (output slot ${p.o}'s mark ${p.m})`
    }
    return null
  }

  /** The D-monitors at the seed's end (pick 7); a DeriveRed names the first that fails. */
  check(source: Fold, target: Fold, groups: readonly Uint8Array[]): void {
    const red = (text: string): never => { throw new DeriveRed(`monitor: ${text}`) }
    if (this.fault !== null) red(this.fault.replace(/^monitor: /, ''))
    // D-once: each output of each record run is one record of the target, and no record is not one.
    const want = new Map<string, string>()
    for (const { s, q, outs } of this.runs.values()) {
      const stream = sid(this.h, s)
      for (const x of outs) want.set(`${x.o}/${stream}/${BigInt(q) * 256n + BigInt(x.w)}`, `record ${s}/${q}'s write to ${x.row}`)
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
    for (const [id, what] of want) {
      const n = found.get(id)?.length ?? 0
      if (n !== 1) red(`D-once: ${what} is ${n} records of the target's log, not one`)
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
    // D-done: each slot's restart point at or past its last change record.
    for (const p of this.points(source, target, this.joins(groups))) {
      if (p.r < BigInt(p.last)) red(`D-done: source slot ${p.s}'s restart point is record ${p.r}, below its last change record ${p.last}`)
    }
  }
}

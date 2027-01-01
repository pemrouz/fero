// The hand-made source the deriver's tests share: its log's batches behind a stub of call 3.
import { Writer } from '../../../client/src/codec/num.ts'
import { type Change } from '../../../client/src/codec/change.ts'
import { type LogRecord } from '../../../client/src/codec/record.ts'
import { type End, type Sub, readSub } from '../../../client/src/codec/flow.ts'
import { MESSAGE_HEAD } from '../../../client/src/codec/frame.ts'
import { slotOfText } from '../../../client/src/codec/slot.ts'
import { type Fed, type Feed } from '../reader.ts'
import { putBatch } from '../../../client/test/server-half.ts'

/** The source's resource id. */
export const SRC = new Uint8Array(16).fill(7)
const NONE = new Uint8Array(0)

/** A whole-row write, a field write or a remove of source row `k`. */
export const set = (k: string, value: unknown): Change => ({ type: 'update', rows: [k], path: [], at: null, value })
export const field = (k: string, f: string, value: unknown): Change => ({ type: 'update', rows: [k], path: [f], at: null, value })
export const gone = (k: string, ...path: string[]): Change => ({ type: 'remove', rows: [k], path, at: null, value: undefined })

/** The source behind a stub of call 3: its batches, served to each SUB from its start, as flow's log read does. */
export class Source implements Feed {
  readonly subs: { sub: Sub, fed: Fed, closed: boolean, served: number }[] = []
  readonly batches: { group: number, bytes: Uint8Array }[] = []
  readonly #seq = new Map<number, number>()
  #n = 100
  #base = [1, 1]
  time = 1_700_000_000_000

  nextSub(): number { return ++this.#n }
  sub(message: Uint8Array, fed: Fed): void {
    this.subs.push({ sub: readSub(message[1] as number, message.subarray(MESSAGE_HEAD)), fed, closed: false, served: 0 })
  }
  close(sub: number): void {
    const x = this.subs.find((y) => y.sub.sub === sub)
    if (x === undefined) throw new Error(`closed sub ${sub}, which was never made`)
    x.closed = true
  }

  /** The subscriptions open now. */
  live(): { sub: Sub, fed: Fed, closed: boolean, served: number }[] { return this.subs.filter((x) => !x.closed) }

  /** A batch of group `group`: each change takes its slot's next sequence, or each record is as given. */
  commit(group: number, recs: readonly (Change | { outcome: string } | LogRecord)[]): void {
    const records = recs.map((r): LogRecord => {
      if ('seq' in r) return r
      const k = 'outcome' in r ? r.outcome : r.rows[0] as string
      const s = slotOfText(k)
      const seq = (this.#seq.get(s) ?? 0) + 1
      this.#seq.set(s, seq)
      if ('outcome' in r) return { seq, more: NONE, body: { kind: 'outcome', numbers: { stream: 1n, number: seq, floor: 0 }, rows: [k], outcome: { kind: 'refusal', code: 50 } }, tail: NONE }
      return { seq, more: NONE, body: { kind: 'change', numbers: { stream: 1n, number: seq, floor: 0 }, change: r }, tail: NONE }
    })
    const w = new Writer(256)
    putBatch(w, { resource: SRC, group, term: 1, base: this.#base[group] as number, time: this.time }, records)
    this.#base[group] = (this.#base[group] as number) + records.length
    this.batches.push({ group, bytes: w.copy() })
  }

  /** Each open SUB gets the batches of its group it has not had, as a take hands them on. */
  serve(): void {
    for (const x of this.live()) {
      const mine = this.batches.filter((b) => b.group === x.sub.group)
      for (; x.served < mine.length; x.served++) x.fed.batch({ id: SRC, group: x.sub.group }, (mine[x.served] as { bytes: Uint8Array }).bytes)
    }
  }

  /** The server ends the open SUB of `group`. */
  end(group: number, e: Omit<End, 'sub'>): void {
    const x = this.live().find((y) => y.sub.group === group)
    if (x === undefined) throw new Error(`no open SUB of group ${group}`)
    x.closed = true
    x.fed.end({ ...e, sub: x.sub.sub })
  }
}

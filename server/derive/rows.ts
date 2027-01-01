// The source's rows as `fn` is given them (server/derive/DESIGN.md 2.10): the fold of the
// source's log up to the record that runs, with the client's own fold, so the row before and
// after a record are the same in every run of it.
//
// Each source slot has its place, the last record folded. A record at or below the life's cursor
// is folded as it is read and not run; one past it as it runs. The rows outlive a life: what a
// record past the next cursor did is put back from the `prev` kept of it, until a done mark has
// passed it.
import { rule } from '../../client/src/rule.ts'
import { type RowKey, type Store, freeze, runtime, store } from '../../client/src/data.ts'
import { type Folder, foldIn, ownTally, pictureWrite, runWrite } from '../../client/src/fold.ts'
import { type Cursors } from './marks.ts'
import { type Rec } from './reader.ts'

/** A source row right after a record and right before it, frozen; undefined where there was none. */
export interface Around { readonly row: unknown, readonly prev: unknown }

/** What puts a record's row back: its sequence, its row's key, and the row before it. */
interface Undo { readonly q: number, readonly key: RowKey, readonly prev: unknown }

/** Every row of a deriver's source, at the record that runs. */
export class Rows {
  readonly #f: Folder
  readonly #store: Store
  /** Per source slot, the last record folded. */
  readonly #place = new Map<number, number>()
  /** Per source slot, its records run that no done mark has passed, in order. */
  readonly #undo = new Map<number, Undo[]>()

  /** `grouped`: the source's rows are in groups. `fault` takes what `data` refuses of a record, and the fold goes on, as a client's does. */
  constructor(grouped: boolean, fault: (e: unknown) => void) {
    this.#store = store(runtime(), grouped, fault, false)
    this.#f = { store: this.#store, tally: ownTally(), fault }
  }

  /** How many records' rows it can put back. */
  get kept(): number { return [...this.#undo.values()].reduce((n, list) => n + list.length, 0) }

  /** Where a life reads each source slot from: the last record folded of it. */
  place(): ReadonlyMap<number, number> { return this.#place }

  /**
   * A life starts at `cursors`: the records past them are put back, the last first, but for those a
   * done mark has passed. So a place may stay above its cursor, where this server's copy of the
   * target lags behind a mark this process was told is taken: the life goes on from the place.
   */
  start(cursors: Cursors): void {
    for (const [s, list] of this.#undo) {
      const c = Number(cursors.get(s) ?? 0n)
      for (let u = list.pop(); u !== undefined; u = list.pop()) {
        if (u.q <= c) break
        foldIn(this.#f, u.prev === undefined ? pictureWrite([u.key], []) : pictureWrite([], [{ key: u.key, version: 0, value: u.prev }]))
        this.#place.set(s, u.q - 1)
      }
    }
    this.#undo.clear()
  }

  /** Records at or below the life's cursors, in the log's order: folded, and run by none. */
  pass(recs: readonly Rec[]): void {
    foldIn(this.#f, runWrite(this.#store, recs.map((r) => ({ change: r.change, version: { epoch: 0, seq: r.q } }))))
    for (const r of recs) this.#place.set(r.s, r.q)
  }

  /** The record that runs now, folded. */
  run(r: Rec): Around {
    const [part, key] = r.change.rows as unknown as RowKey
    const prev = freeze(this.#store.row(part, key))
    foldIn(this.#f, runWrite(this.#store, [{ change: r.change, version: { epoch: 0, seq: r.q } }]))
    this.#place.set(r.s, r.q)
    const list = this.#undo.get(r.s)
    const u: Undo = { q: r.q, key: this.#store.key(part, key as string), prev }
    if (list === undefined) this.#undo.set(r.s, [u])
    else list.push(u)
    const row = freeze(this.#store.row(part, key))
    // Off, the row before is the row after.
    return Object.freeze({ row, prev: rule('derive-rows.1', () => prev, row) })
  }

  /** A done mark of source slot `s` at record `q` is taken: no record up to it runs again. */
  marked(s: number, q: number): void {
    const list = this.#undo.get(s)
    if (list === undefined) return
    const left = list.findIndex((u) => u.q > q)
    if (left < 0) this.#undo.delete(s)
    else list.splice(0, left)
  }
}

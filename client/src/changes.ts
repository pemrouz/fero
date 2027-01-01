// A loop over the log, `changes(opts)` on a lens (client DESIGN 2.30; spec/LOG.md picks 9 to 13): an
// async iterable of entries, frozen, each made once (`changes.2`) of a record its parts give (log.ts).
//
// What the loop has not taken waits here, an entry for each record and, behind each message's
// entries, its bytes: freed of the sub's credit once the loop has taken them all, so a slow loop
// pauses its own reader, and the client holds at most its window and one message. Below a row the
// reader keeps the lens's value, from the first `SNAP`'s row when it reads from now, else from the
// feed, and gives an entry only when that value changed (`log-reader.7`). A reader whose entry is a
// lined write's `from` waits for the line to be short before it gives another (`srchi-marks.13`).
import { rule } from './rule.ts'
import { type GroupAt, type SlotAt } from './codec/cursor.ts'
import { type Change } from './codec/change.ts'
import { type Reason } from './codec/record.ts'
import { type Parts, versionText } from './codec/version.ts'
import { type RowKey, store as newStore } from './data.ts'
import { cursorText } from './positions.ts'
import { type Folder, foldIn, ownTally, pictureWrite, recOf, runWrite, versionNo } from './fold.ts'
import { valueHere } from './get.ts'
import { refused } from './error.ts'
import { type Free, type Given, LogRead } from './log.ts'
import type { Logs } from './logs.ts'
import { type Resource } from './opens.ts'
import { now } from './world.ts'
import { READ } from './write.ts'
import type { Changes, Cursor, Entry, Version } from './types.ts'

// ---- The lens's value below a row ----

/** An entry's value at a row or wider: the whole row's a record wrote (`Reader.entry`). */
const WHOLE = Symbol('whole')

/** Whether two values of a lens are one: the same value, or bytes of the same bytes. */
const same = (a: unknown, b: unknown): boolean =>
  Object.is(a, b) || (a instanceof Uint8Array && b instanceof Uint8Array && a.length === b.length && a.every((x, i) => x === b[i]))

/** Whether a record is on the field path `path` of its row: at, above or below it, not beside it. */
export const onPath = (c: Change, path: readonly string[]): boolean => {
  const n = Math.min(c.path.length, path.length)
  for (let i = 0; i < n; i++) if (c.path[i] !== path[i]) return false
  return true
}

/**
 * Whether a record on the path of a lens gave the lens a change, its value having been `was` and
 * now being `now`: always at the lens or below it, above it for an object, or a value not the one
 * before (`log-reader.7`). A server counts a position back by the same test, with no value below the
 * lens to look at (`log-reader.8`), so a write below that wrote what was there is one here too.
 */
export const changed = (c: Change, path: readonly string[], was: unknown, now: unknown): boolean =>
  c.path.length >= path.length || (typeof now === 'object' && now !== null && !ArrayBuffer.isView(now)) || !same(was, now)

// ---- A reader ----

type Want = { ok: (r: IteratorResult<Entry>) => void, err: (e: unknown) => void }

/** One `changes()`: what waits for its loop, its place, and how it ends. */
export class Reader extends LogRead implements Changes<Entry> {
  /** Its number in the client, on each of its entries: a write from one names it so, and an entry printed shows no more. */
  readonly id: number
  readonly closed: Promise<void>
  /** When it was made, in ms since 1970, for `f.cluster`. */
  readonly since = now()
  #closes: { ok: () => void, err: (e: unknown) => void } | null = null
  readonly #buf: (Given | Free)[] = []
  #head = 0
  readonly #wants: Want[] = []
  /** Whether it was `placed`. */
  #begun = false
  /** Its wait for the line to be short, while a lined write came from its last entry. */
  #paused: Promise<void> | null = null
  /** Below a row: the row, folded as a selection's is (fold.ts), and the lens's value. */
  #folder: Folder | null = null
  #value: unknown = undefined
  /** The lens's steps below its partition: in groups its row's first, then its field path. */
  readonly #lens: readonly string[]

  constructor(logs: Logs, res: Resource, rows: string[], path: string[], credit: number) {
    super(logs, res, rows, path, credit, false)
    this.id = ++logs.made
    this.#lens = [...rows.slice(1), ...path]
    this.closed = new Promise<void>((ok, err) => { this.#closes = { ok, err } })
    // No one need read `closed`: its rejection is not left unhandled.
    this.closed.catch(() => {})
  }

  readonly disconnect = (): void => { this.end() }

  /** The place after the last entry given; a row's from a whole's place, that place until its own is known. */
  get cursor(): Cursor {
    const at = this.parts.map((p) => p.given)
    const place = this.key === null ? this.placed ? at as GroupAt[] : null : at[0] as SlotAt | null | undefined ?? this.plan?.from ?? null
    if (place === null) throw refused('not-ready', this.res.name, { detail: 'a reader\'s cursor before its start is placed', hint: 'Read cursor once the loop has an entry: before, the start\'s place is not known.' })
    return cursorText(this.res.id, this.res.incarnation, place) as Cursor
  }

  // ---- Entries ----

  /**
   * An entry of `c` of `value`, its record made here, once. At a row or wider (`WHOLE`) its value
   * is the whole row a whole-row record wrote, never looked up (`changes.2`); off, a field write's too.
   */
  entry(c: Change, v: Parts, time: number, reason: Reason | undefined, value: unknown): Entry {
    const rec = recOf(c)
    if (value === WHOLE) value = rule('changes.2', () => (c.path.length === 0 && c.type !== 'remove' ? rec.value : undefined), rec.value)
    const e = { rec, value, partition: c.rows[0] as string, version: versionText(v.epoch, v.seq) as Version, time, source: this.res.name, [READ]: this.id }
    return Object.freeze(reason === undefined ? e : { ...e, reason })
  }

  seed(row: { version: Parts, value: unknown } | null): void {
    const net = this.logs.net, fault = (e: unknown): void => { net.fault(-1, e) }
    const f = (this.#folder ??= { store: newStore(net.rt, this.res.depth === 2, fault, false), tally: ownTally(), fault })
    const key = this.rows as unknown as RowKey
    foldIn(f, row !== null ? pictureWrite([], [{ key, version: versionNo(row.version), value: row.value }]) : pictureWrite(f.store.row(key[0], key[1]) === undefined ? [] : [key], []))
    this.#value = valueHere(f.store, key[0], this.#lens, false)
  }

  /**
   * Below a row (`log-reader.7`): a record beside the lens gives nothing; one on its path is folded
   * into the row, and with `give`, gives an entry of the lens's value after it if it `changed` that.
   * Off, an entry for each record on its path.
   */
  below(c: Change, v: Parts, time: number, reason: Reason | undefined, give: boolean): Entry | null {
    if (!onPath(c, this.path)) return null
    if (!rule('log-reader.7', () => true, false)) return give ? this.entry(c, v, time, reason, WHOLE) : null
    const f = this.#folder as Folder
    const was = this.#value
    // A feed from a place before now may begin at a write at or above the lens, on a row the store
    // does not hold (LOG.md pick 6): the row is a clean object there, as the plain fold makes it.
    const key = this.rows as unknown as RowKey
    if (c.path.length > 0 && f.store.row(key[0], key[1]) === undefined) foldIn(f, pictureWrite([], [{ key, version: versionNo(v), value: {} }]))
    foldIn(f, runWrite(f.store, [{ change: c, version: v }]))
    const now = this.#value = valueHere(f.store, key[0], this.#lens, false)
    // Its record is made only for an entry.
    return give && changed(c, this.path, was, now) ? this.entry(c, v, time, reason, now) : null
  }

  before(c: Change, v: Parts): void { if (this.deep) this.below(c, v, 0, undefined, false) }

  gives(c: Change, v: Parts, time: number, reason: Reason | undefined): Entry | null {
    return this.deep ? this.below(c, v, time, reason, true) : this.entry(c, v, time, reason, WHOLE)
  }

  push(x: Given | Free): void { this.#buf.push(x) }

  // ---- The loop ----

  [Symbol.asyncIterator](): AsyncIterator<Entry> {
    return {
      next: () => new Promise<IteratorResult<Entry>>((ok, err) => { this.#wants.push({ ok, err }); this.settle() }),
      // `break` ends the reader.
      return: () => { this.end(); return Promise.resolve({ done: true, value: undefined }) },
    }
  }

  /** Gives what waits to the loop's `next()`s, and frees each message whose entries it took. */
  settle(): void {
    this.#frees()
    while (this.#wants.length > 0) {
      if (this.done) {
        for (const w of this.#wants.splice(0)) {
          if (this.error === null) w.ok({ done: true, value: undefined })
          else { w.err(this.error); this.error = null }
        }
        return
      }
      // A lined write came from its last entry: it gives no more until the line is short (`srchi-marks.13`). Off, it goes on.
      if (rule('srchi-marks.13', () => this.logs.net.lined(this.id), false)) {
        this.#paused ??= this.logs.net.whenShort().then(() => { this.#paused = null; this.settle() })
        return
      }
      const g = this.#buf[this.#head] as Given | undefined
      if (g === undefined || !(this.#begun ||= this.placed)) { if (!this.ending) return; this.#finish(); continue }
      this.#take()
      g.part.given = g.at
      ;(this.#wants.shift() as Want).ok({ value: g.entry, done: false })
      this.#frees()
    }
    if (this.ending && this.#head === this.#buf.length) this.#finish()
  }

  #take(): void {
    if (++this.#head >= 1024 && this.#head * 2 >= this.#buf.length) { this.#buf.splice(0, this.#head); this.#head = 0 }
  }

  /** Each message at the head, its entries taken: its bytes freed of its sub's credit, and the cursor past it. */
  #frees(): void {
    for (let x = this.#buf[this.#head]; x !== undefined && 'sub' in x; x = this.#buf[this.#head]) {
      this.#take()
      const p = x.part
      p.given = x.at
      // A message of a sub it left frees nothing: that sub's credit went with it.
      if (p.sub !== x.sub || x.sub.no !== x.no || !x.sub.on) continue
      p.owed += x.bytes
      if (p.owed >= this.credit / 4) this.logs.net.poke()
    }
  }

  /** No frame comes and the loop took all: it ends, with its error if it failed. */
  #finish(): void {
    if (this.done) return
    this.over()
    if (this.error === null) this.#closes?.ok()
    else this.#closes?.err(this.error)
  }

  end(): void {
    if (this.done) return
    this.stop()
    this.#buf.length = 0
    this.#head = 0
    this.error = null
    this.#finish()
    this.settle()
  }
}

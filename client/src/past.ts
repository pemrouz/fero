// A row, a room or a field as it was: `lens.past(pos, { to })` (client DESIGN 2.31; spec/PAST.md).
//
// A past is one read of the log (log.ts), whose feed begins where its row's whole value is known, or
// at the log's start for a room (`past-reader.1`). It is folded here once (`past-reader.2`), a
// commit at a time, in a store of its own that goes when its promise resolves. What is kept is the
// window: each commit that gave the lens a change, as a link is handed one, the place right after
// it, and the lens's value there, a room's as each row's states in order.
//
// The promise gives a value: the window and a place in it. It holds no `SUB` and no link, and never
// changes (`past-reader.3`); `step(n)` gives another place of the same window (`past-reader.4`), and a
// walk its commits from there on (`past-reader.5`).
import { on, rule } from './rule.ts'
import { type Change } from './codec/change.ts'
import { type SlotAt } from './codec/cursor.ts'
import { type Parts } from './codec/version.ts'
import { type Rt, freeze, store as newStore } from './data.ts'
import { type Commit, type Entry, type Folder, type Taken, commit, entryOf, fold, foldIn, ownTally, runWrite } from './fold.ts'
import { changed, onPath } from './changes.ts'
import { type Ends, valueHere } from './get.ts'
import { refused } from './error.ts'
import { type Free, type LogPart, LogRead, type Spot } from './log.ts'
import { type LogPlan, ZERO, cursorText, past } from './positions.ts'
import { type Resource } from './opens.ts'
import { View } from './view.ts'
import type { Logs } from './logs.ts'

/** A past's window, 1 MiB as a `changes()` unset: it is folded as it comes, so it pauses for nothing. */
const CREDIT = 2 ** 20

// ---- What a lens held, commit by commit ----

/** A lens's value after each commit: at `n`, after the first `n`. */
interface States {
  /** One more commit, which did `diff` to the rows. */
  add(diff: readonly Entry[]): void
  at(n: number): unknown
}

/** A row's or a field's: its values in order, none at first, each as `now` gives it after its commit. */
const single = (now: () => unknown): States => {
  const values: unknown[] = [undefined]
  return { add: () => { values.push(now()) }, at: (n) => values[n] }
}

/** How many of `at`, which rises, are at most `n`. */
const upTo = (at: readonly number[], n: number): number => {
  let [lo, hi] = [0, at.length]
  while (lo < hi) {
    const mid = (lo + hi) >> 1
    if ((at[mid] as number) <= n) lo = mid + 1
    else hi = mid
  }
  return lo
}

/** A room's: each row's states in order, so a row at a place is one search, and a view of them there. */
const room = (): States => {
  const rows = new Map<string, { at: number[], row: unknown[] }>()
  // How many rows there are after each commit.
  const sizes = [0]
  return {
    add: (diff) => {
      let size = sizes[sizes.length - 1] as number
      for (const e of diff) {
        size += e.type === 'add' ? 1 : e.type === 'remove' ? -1 : 0
        let s = rows.get(e.key)
        if (s === undefined) rows.set(e.key, s = { at: [], row: [] })
        s.at.push(sizes.length)
        s.row.push(e.row)
      }
      sizes.push(size)
    },
    at: (n) => {
      if (sizes[n] === 0) return undefined
      const row = (key: string): unknown => {
        const s = rows.get(key)
        // Off, a place's rows are the window's last.
        return s?.row[rule('past-reader.2', () => upTo(s.at, n), s.at.length) - 1]
      }
      const has = (key: string): boolean => row(key) !== undefined
      return new View({ has, keys: () => [...rows.keys()].filter(has), row }).proxy
    },
  }
}

// ---- The window ----

/** The window of one past: its commits, folded as they come, and where in them it was asked for. */
class Span {
  readonly res: Resource
  readonly #rows: readonly [part: string, key?: string]
  readonly #path: readonly string[]
  readonly #folder: Folder
  /** A field's value, and the lens's steps below its partition. */
  #value: unknown = undefined
  readonly #lens: readonly string[]
  readonly #room: boolean
  readonly states: States
  /** Each commit that gave the lens a change, and the place right after it. */
  readonly commits: Commit[] = []
  readonly ends: Parts[] = []
  /** The first place whose value is known: after the first commit, where what was there before that one is not known. */
  least = 0
  #opened = false
  /** How many of the commits lie before the place asked for, how many before its walk, and that place. */
  asked = 0
  start = 0
  place: Parts = ZERO

  constructor(res: Resource, rows: readonly string[], path: readonly string[], rt: Rt, fault: (e: unknown) => void) {
    this.res = res
    this.#rows = rows as unknown as [string, string?]
    this.#path = path
    this.#lens = [...rows.slice(1), ...path]
    const grouped = res.depth === 2
    const store = newStore(rt, grouped, fault, true), [part, key] = this.#rows
    this.#folder = { store, tally: ownTally(), fault }
    this.#room = grouped && key === undefined
    this.states = this.#room ? room() : single(() => (path.length === 0 ? freeze(store.row(part, key)) : this.#value))
  }

  /** One commit's records of the lens's rows, `last` the place after it; `before` the start or not. */
  take(taken: readonly Taken[], last: Parts, time: number, before: boolean): void {
    // A row's feed that begins before the start does so at its whole value: what was there before, and
    // so what this commit changed, is not known. A room's begins with the log, where nothing was.
    const first = !this.#opened && before && !this.#room
    this.#opened = true
    // Its own records ahead of the whole one are on a row that is not known, and leave nothing.
    const known = first ? taken.slice(Math.max(taken.findIndex((t) => t.change.path.length === 0), 0)) : taken
    const diff = this.#path.length === 0 ? fold(this.#folder, runWrite(this.#folder.store, known)) : this.#below(known, first)
    if (diff === null) return
    if (first) this.least = 1
    const { res } = this, slot = this.#slot
    const at = (taken[taken.length - 1] as Taken).version
    this.commits.push(commit(this.#folder.tally, this.#folder.store.grouped, first, diff, time, at, () => cursorText(res.id, res.incarnation, { slot, at: last }), () => taken.map((t): Change => t.change), res.name))
    this.ends.push(last)
    this.states.add(diff)
  }

  /**
   * A commit on a field's row: each record folded alone, since one commit may move the value and move
   * it back. Its row's entry, or null where it gave the field no change (`log-reader.7`) and is not
   * the one the feed begins with.
   */
  #below(taken: readonly Taken[], first: boolean): Entry[] | null {
    const f = this.#folder, [part, key] = this.#rows
    const before = f.store.row(part, key)
    let gave = first
    for (const t of taken) {
      foldIn(f, runWrite(f.store, [t]))
      if (!onPath(t.change, this.#path)) continue
      const was = this.#value
      this.#value = valueHere(f.store, part, this.#lens, false)
      gave = changed(t.change, this.#path, was, this.#value) || gave
    }
    if (!gave) return null
    const row = f.store.row(part, key)
    return row === before ? [] : [entryOf(part, key ?? part, before, row, (taken[taken.length - 1] as Taken).version)]
  }

  /** The slot of its partition, and the place its start was found at, known once its `SNAP`s are in. */
  #slot = 0
  starts(at: SlotAt): void {
    this.#slot = at.slot
    this.place = at.at
  }

  /**
   * The place after the first `n` commits, as text. Before them all is the log's start, since no
   * step goes before the first of a feed that begins later.
   */
  cursor(n: number): string {
    const at = n === this.asked ? this.place : this.ends[n - 1] ?? ZERO
    return cursorText(this.res.id, this.res.incarnation, { slot: this.#slot, at })
  }
}

// ---- The value ----

/** What `past()` gives: a lens at a place in its past. */
export class Past {
  /** What was there. */
  readonly value: unknown
  readonly #span: Span
  /** How many of the window's commits come before it, and before its walk. */
  readonly #at: number
  readonly #from: number

  constructor(w: Span, at: number, from: number) {
    this.value = w.states.at(at)
    this.#span = w
    this.#at = at
    this.#from = from
    Object.freeze(this)
  }

  /** The commit that made it; none before the first. */
  get version(): string | undefined { return this.#span.commits[this.#at - 1]?.version }
  /** The place right after that, for `changes({ from })` or another `past()`. */
  get cursor(): string { return this.#span.cursor(this.#at) }

  /** The value `n` commits on, or back for a negative `n`: undefined past the window's edge (`past-reader.4`). */
  step(n: number): Past | undefined {
    const w = this.#span
    if (!Number.isSafeInteger(n)) throw refused('bad-arg', w.res.name, { detail: `step() given ${typeof n === 'number' ? n : `a ${typeof n}`}`, hint: 'Pass a whole number of commits: step(1) is the next, step(-1) the one before.' })
    const at = this.#at + n
    // Off, a step past an edge gives the edge.
    const out = at < w.least || at > w.commits.length
    if (out && rule('past-reader.4', on, false)) return undefined
    const to = Math.min(Math.max(at, w.least), w.commits.length)
    return new Past(w, to, Math.max(to - 1, 0))
  }

  /** Each commit from it to the window's end, with the value after it (`past-reader.5`). Off, from the window's start. */
  * [Symbol.iterator](): Generator<readonly [value: unknown, c: Commit]> {
    const { commits, states } = this.#span
    for (let i = rule('past-reader.5', () => this.#from, 0); i < commits.length; i++) yield [states.at(i + 1), commits[i] as Commit]
  }
}

// ---- The read ----

/** One `past()` on its way: its feed folded into a window, until its end. */
export class PastRead extends LogRead {
  readonly #ends: Ends<Past>
  #span: Span
  /** The records of the lens's rows in the run under way. */
  #taken: Taken[] = []
  /** What this client had seen of its slot as its `SUB` went. */
  #floor: Parts | undefined = undefined

  constructor(logs: Logs, res: Resource, rows: string[], path: string[], ends: Ends<Past>) {
    super(logs, res, rows, path, CREDIT, true)
    this.#ends = ends
    this.#span = this.#empty()
  }

  #empty(): Span {
    const { net } = this.logs
    return new Span(this.res, this.rows, this.path, net.rt, (e) => { net.fault(-1, e) })
  }

  /** A read that goes again is folded again, from the start found first: a version is one as it stands. */
  override again(p: LogPart): Spot | null {
    this.#span = this.#empty()
    this.#taken = []
    this.#floor = this.logs.seen(this.res).at(p.slot)
    return (this.plan as LogPlan).start.kind === 'version' ? null : p.given
  }

  /** From now, or up to now, it is read where nothing this client had seen as its `SUB` went is missing (M-mono). */
  override behind(now: Spot): boolean {
    const { start, end } = this.plan as LogPlan
    return this.#floor !== undefined && past(this.#floor, (now as SlotAt).at) && (start.kind === 'time' || end.kind === 'time' || this.parts.some((p) => p.holds))
  }

  before(change: Change, version: Parts): void { this.#taken.push({ change, version }) }

  gives(change: Change, version: Parts): null {
    this.#taken.push({ change, version })
    return null
  }

  override ran(first: Parts, last: Parts, time: number): void {
    const [taken, w, start] = [this.#taken, this.#span, (this.plan as LogPlan).start]
    // A commit is whole: one with a record past the start, of any row, comes after it.
    const before = !past(last, w.place)
    if (taken.length > 0) {
      this.#taken = []
      w.take(taken, last, time, before)
      if (before) w.asked = w.start = w.commits.length
    }
    // A version's place is right after its commit, where the walk begins.
    if (start.kind === 'version' && !before && !past(first, start.version)) {
      w.asked = w.commits.length
      w.place = last
    }
  }

  override opened(p: LogPart): void {
    if (p.given !== null) this.#span.starts(p.given as SlotAt)
    super.opened(p)
  }

  seed(): void {}

  push(x: Free): void {
    x.part.owed += x.bytes
    if (x.part.owed >= CREDIT / 4) this.logs.net.poke()
  }

  settle(): void {
    if (!this.ending || this.done) return
    // Off, it stays with the client after its answer, as an open link does.
    rule('past-reader.3', () => { this.over() })
    if (this.error !== null) return this.#ends.err(this.error)
    const w = this.#span
    this.#ends.ok(new Past(w, w.asked, w.start))
  }

  /** Nobody waits for it. */
  drop(): void {
    if (this.done) return
    this.stop()
    this.over()
  }

  end(): void { this.fail(refused('closed', this.res.name, { key: [...this.rows, ...this.path], detail: 'close() while a past was being read' })) }
}

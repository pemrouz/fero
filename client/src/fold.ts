// The fold (client DESIGN 2.9): records and pictures into a resource's
// store, and the commit objects its links are handed. The only file that writes the store
// (`write-surface.10`: no row shows before its commit is folded).
//
// A run's change records go to `data`'s `lane()` in one call, each with its version as a
// number, epoch × 2^47 + sequence (`fold-all.1`, `data-lane.2`); each row the call touches is
// read before it, its `prev`, and after it. One entry per changed row (`commit-object.2`), and
// one commit object per selection per commit, shared by every link on it (`commit-object.1`).
// A record `data` refuses, and a throw from the commit, go to the fault printer, and the fold
// goes on (`fold-all.4`). What cannot fold at all, a version past 2^53 or a key the client
// does not hold, is `Unfoldable`, checked before the call, and stops its subscription.
import { rule } from './rule.ts'
import { type Rec as LaneRec, type RowKey, type Store, freeze } from './data.ts'
import { Refused } from './codec/num.ts'
import { type Change, type Step, typeCode } from './codec/change.ts'
import { type Parts, partsOf, versionNumber, versionText } from './codec/version.ts'
import { type Printer } from './fault.ts'
import { type Callback, type LiveLink, call } from './connect.ts'
import { refused } from './error.ts'
import { NAMED } from './get.ts'
import type { Rec } from './types.ts'

/** One changed row of a commit (API 3.10's `c.diff`). */
export interface Entry {
  readonly type: 'add' | 'update' | 'remove'
  /** The row's own key: in groups, its key in its room. */
  readonly key: string
  /** The row's partition: its room, or with no groups its own key. */
  readonly partition: string
  readonly row: unknown
  readonly prev: unknown
  /** The row's version after the commit, as its text; none for a row a picture removed. */
  readonly version: string | undefined
}

/** A commit as a link is handed it. */
export interface Commit {
  readonly first: boolean
  readonly diff: readonly Entry[]
  /** The run's writer time, milliseconds since 1970; none on a picture. */
  readonly time: number | undefined
  /**
   * On a partition's commit: the version of its last change there, the row's version after it;
   * on its first commit, the row's at the picture, a room's the newest of its rows'. Made into
   * text when first read (`connect.9`).
   */
  readonly version: string | undefined
  /** The place right after the commit, as text (SHAPES 3.3, base64url). */
  readonly cursor: string
  /** Its records as API's `Rec`, made once, frozen, shared by its links (`commit-object.4`). */
  recs(): readonly Rec[]
  /** Their JSON text, made once; a commit holding bytes has none. */
  text(): string
}

/** A change as a `Rec`, its value frozen deeply: an entry's `rec`, and each of `c.recs()`. */
export const recOf = (c: Change): Rec => {
  const key = Object.freeze([...c.rows, ...c.path])
  return Object.freeze(c.at === null ? { type: c.type, key, value: freeze(c.value) } : { type: c.type, key, value: freeze(c.value), at: c.at })
}

/**
 * A row a picture put, as a whole-row set, and a row it removed, as a remove: what `c.recs()`
 * holds where no record made the commit, a first one or a skip's picture (V5-103; owner's
 * 7.3 item 37, answered as a lean).
 */
const rowRec = (e: Entry, grouped: boolean): Rec =>
  Object.freeze({ type: e.type === 'remove' ? 'remove' as const : 'update' as const, key: Object.freeze(grouped ? [e.partition, e.key] : [e.key]), value: e.type === 'remove' ? undefined : e.row })

/** A change a run took, with its version. */
export interface Taken { readonly change: Change, readonly version: Parts }

/** What cannot fold: its subscription stops with this named fault (2.9). */
export class Unfoldable extends Error {
  constructor(what: string) {
    super(`fero: ${what}`)
    this.name = 'Unfoldable'
  }
}

/** A key the store takes: its row's text steps, two in groups and else one, then text steps (7.2 item 4). */
export const checkKey = (store: Store, rows: readonly Step[], path: readonly Step[]): void => {
  const depth = store.grouped ? 2 : 1
  if (rows.length !== depth) throw new Unfoldable(`a row key of ${rows.length} steps, where a row of this resource has ${depth}`)
  for (const s of rows) if (typeof s !== 'string') throw new Unfoldable('a number step in a key, which no client writes')
  for (const s of path) if (typeof s !== 'string') throw new Unfoldable('a number step in a key, which no client writes')
}

/** A version as `lane()` takes it, a number below 2^53; past it, Unfoldable. */
export const versionNo = (p: Parts): number => {
  try {
    return versionNumber(p.epoch, p.seq)
  } catch (e) {
    if (e instanceof Refused) throw new Unfoldable(`a version past 2^53 (epoch ${p.epoch}), which no JavaScript number holds`)
    throw e
  }
}

/** A row's stored version as text, or undefined. */
export const storedText = (store: Store, part: string, key?: string): string | undefined => {
  const p = storedAt(store, part, key)
  return p === undefined ? undefined : versionText(p.epoch, p.seq)
}

/** A row's stored version as its place, an epoch and a sequence, or undefined. */
export const storedAt = (store: Store, part: string, key?: string): Parts | undefined => {
  const v = store.version(part, key)
  return v === undefined ? undefined : partsOf(v)
}

/** A partition's version: its row's, or a room's newest row's; undefined with none. */
export const partAt = (store: Store, part: string): Parts | undefined => {
  if (!store.grouped) return storedAt(store, part)
  let top = 0
  store.each((_p, key) => { top = Math.max(top, store.version(part, key) ?? 0) }, part)
  return top === 0 ? undefined : partsOf(top)
}

/**
 * The selections' counts for CL3 and CL6 (5.5): `lane()` calls, and the runs folded, one for each
 * write with records; commit objects made; in `deliver`, the calls that called a link and the
 * objects they made; each `get` that made a trip while its row was held; and the parts of
 * pictures taken, by which one still on its way is told from silence (2.8). CL3 holds `lanes` to
 * `runs` and `made` to `delivered`, and CL6 `heldTrips` to 0.
 */
export interface FoldTally {
  lanes: number, runs: number, commits: number, delivered: number, made: number, heldTrips: number, parts: number,
  /** The version texts commit objects made, each when its `c.version` was first read (`connect.9`; spec/SURFACE.md 5.5 test C4). */
  versions?: number,
}

/** What a fold writes to and tells. */
export interface Folder {
  readonly store: Store
  readonly tally: FoldTally
  /** Where a refused record and a commit's throw go. */
  readonly fault: (e: unknown) => void
}

/**
 * One store write of a run or a picture: its records, each with its version as `lane()` takes it,
 * 0 for a picture's remove, which names none ((0, 0) is no record's: SHAPES 3.1).
 */
interface Write { recs: LaneRec[], versions: number[] }

/** A run's changes as a store write. Throws Unfoldable before anything is applied. */
export const runWrite = (store: Store, taken: readonly Taken[]): Write => {
  const w: Write = { recs: [], versions: [] }
  for (const t of taken) {
    const c = t.change
    checkKey(store, c.rows, c.path)
    const version = versionNo(t.version)
    const rec: LaneRec = c.at === null
      ? { type: typeCode(c.type), key: [...c.rows, ...c.path], value: c.value }
      : { type: typeCode(c.type), key: [...c.rows, ...c.path], value: c.value, at: c.at }
    w.recs.push(rec)
    w.versions.push(version)
  }
  // Off, a field write is dropped: only whole-row records reach the store.
  if (!rule('fold-all.1', () => true, false)) {
    const keep = taken.map((t) => t.change.path.length === 0)
    return { recs: w.recs.filter((_, i) => keep[i]), versions: w.versions.filter((_, i) => keep[i]) }
  }
  return w
}

/** A row as a picture brings it, its version as `lane()` takes it (`versionNo`). */
export interface Put { readonly key: RowKey, readonly version: number, readonly value: unknown }

/** A picture's change as a store write: its removes, then its puts. */
export const pictureWrite = (removes: readonly RowKey[], puts: readonly Put[]): Write => {
  const w: Write = { recs: [], versions: [] }
  for (const key of removes) {
    w.recs.push({ type: typeCode('remove'), key: key as readonly string[] })
    w.versions.push(0)
  }
  for (const p of puts) {
    w.versions.push(p.version)
    w.recs.push({ type: typeCode('update'), key: p.key as readonly string[], value: p.value })
  }
  return w
}

/** The entry of a row that was `before` its commit and is `row` after it, `at` its place. */
export const entryOf = (part: string, key: string, before: unknown, row: unknown, at: Parts | undefined): Entry => Object.freeze({
  type: before === undefined ? 'add' : row === undefined ? 'remove' : 'update',
  key, partition: part, row: freeze(row),
  // Off, prev is the row after the commit.
  prev: freeze(rule('commit-object.2', () => before, row)),
  version: at === undefined ? undefined : versionText(at.epoch, at.seq),
})

/** The counts of a fold that is no subscription's (CL3): a log read's own. */
export const ownTally = (): FoldTally => ({ lanes: 0, runs: 0, commits: 0, delivered: 0, made: 0, heldTrips: 0, parts: 0, versions: 0 })

/**
 * Applies one write in one `lane()` call, and gives one entry per row it changed, its version the
 * row's after the commit as `data`'s diff gives it (`data-sink.4`): the version column's for a row
 * there, the version its remove named for a row removed, none for a picture's remove. A row whose
 * writes in the run cancel out is a new object that `data`'s diff leaves out: its version is the
 * column's, read from the store. With
 * `places`, pushes each entry's place there, at the entry's index, the same version as an epoch
 * and a sequence (a commit's `c.version`, made when read; `connect.9`).
 */
export const fold = (f: Folder, w: Write, places?: (Parts | undefined)[]): Entry[] => {
  if (w.recs.length === 0) return []
  const { store } = f
  const { grouped } = store
  // Each touched row by name, read once before the call: its prev (`data-store.5`: by reference).
  // A plain row's name is its key; for one in groups its record's key is kept beside it, in turn.
  const prev = new Map<string, unknown>()
  const keys: (readonly string[])[] = []
  for (const { key } of w.recs as readonly { key: readonly string[] }[]) {
    const part = key[0] as string
    const name = grouped ? store.name(part, key[1] as string) : part
    if (prev.has(name)) continue
    prev.set(name, store.row(part, key[1]))
    if (grouped) keys.push(key)
  }
  f.tally.runs++
  // Off, the run is folded twice.
  const times = rule('subscribe.15', () => 1, 2)
  for (let i = 0; i < times; i++) {
    f.tally.lanes++
    // Off, a record data refuses, or a throw from the commit, goes up into the link's step.
    if (rule('fold-all.4', () => true, false)) {
      try {
        store.apply(w.recs, w.versions, true)
      } catch (e) {
        f.fault(e)
      }
    } else {
      store.apply(w.recs, w.versions, false)
    }
  }
  // Each changed row's version after the commit, from `data`'s diff.
  const versions = store.changed()
  const entries: Entry[] = []
  let i = 0
  for (const [name, before] of prev) {
    const rec = grouped ? keys[i++] as readonly string[] : null
    const part = rec === null ? name : rec[0] as string, key = rec === null ? name : rec[1] as string
    const row = store.row(part, key)
    if (row === before) continue
    // A row the diff leaves out: the run's writes on it cancel out, so `data` sends no update,
    // but its store holds a new row object and its column the run's last version on it.
    // A picture's remove named 0, no record's version: its entry has none.
    const v = versions.has(name) ? versions.get(name) : store.version(part, key)
    const at = v === undefined || v === 0 ? undefined : partsOf(v)
    entries.push(entryOf(part, key, before, row, at))
    places?.push(at)
  }
  return entries
}

/**
 * One write whose diff no one reads, one `lane()` call with no entries: a log reader's row below its
 * lens (`log-reader.7`), rows no one holds any more, and rows a hold kept (`share.3`).
 */
export const foldIn = (f: Folder, w: Write): void => {
  f.tally.runs++
  f.tally.lanes++
  try { f.store.apply(w.recs, w.versions, true, false) } catch (e) { f.fault(e) }
}

/**
 * A run's writer time (2.5; `subscribe.41`): a subscription's first run's step is milliseconds
 * since 1970, and each later run's adds to the last. Off, every step reads 0.
 */
export const timeOf = (last: number | null, step: number): number => {
  const s = rule('subscribe.41', () => step, 0)
  return last === null ? s : last + s
}

/** Whether each run of a `DELTA` is a commit of its own (`connect.3`). Off, one call per frame. */
export const perRun = (): boolean => rule('connect.3', () => true, false)

/** The rows a selection holds, as a link's first commit hands them: adds. None given, every row; a room's `key`, that row alone. */
export const adds = (store: Store, part?: string, key?: string): Entry[] => {
  const out: Entry[] = []
  const add = (partition: string, k: string, row: unknown): void => {
    if (row !== undefined) out.push(Object.freeze({ type: 'add' as const, key: k, partition, row: freeze(row), prev: undefined, version: storedText(store, partition, k) }))
  }
  if (part !== undefined && key !== undefined) add(part, key, store.row(part, key))
  else store.each(add, part)
  return out
}

/**
 * A commit object: its fields, and its version and cursor made when first read (`connect.9`).
 * The version is made from the place the fold took for it, an epoch and a sequence, and kept, so
 * a second read gives the same string; each made counts in the tally. Off, both are made with
 * the object.
 */
class Made implements Commit {
  readonly first: boolean
  readonly diff: readonly Entry[]
  readonly time: number | undefined
  readonly #tally: FoldTally
  /** Its rows are in groups. */
  readonly #grouped: boolean
  #at: Parts | string | undefined
  #version: string | undefined = undefined
  readonly #cursor: () => string
  readonly #from: (() => readonly Change[]) | null
  readonly #resource: string
  #recs: readonly Rec[] | null = null
  #text: string | null = null

  constructor(tally: FoldTally, grouped: boolean, first: boolean, diff: readonly Entry[], time: number | undefined, at: Parts | string | undefined, cursor: () => string,
    from: (() => readonly Change[]) | null, resource: string) {
    this.first = first
    this.diff = Object.freeze(diff.slice())
    this.time = time
    this.#tally = tally
    this.#grouped = grouped
    this.#at = at
    this.#cursor = cursor
    this.#from = from
    this.#resource = resource
    if (!rule('connect.9', () => true, false)) {
      void this.version
      void this.cursor
    }
    Object.freeze(this)
  }

  get version(): string | undefined {
    const at = this.#at
    if (at !== undefined) {
      this.#at = undefined
      this.#version = typeof at === 'string' ? at : versionText(at.epoch, at.seq)
      this.#tally.versions = (this.#tally.versions ?? 0) + 1
    }
    return this.#version
  }

  get cursor(): string { return this.#cursor() }

  /** The run's records, mapped once (`commit-object.4`); with none, its rows put and gone. Off, none. */
  recs(): readonly Rec[] {
    const from = this.#from
    return this.#recs ??= Object.freeze(rule('commit-object.4', () => (from === null ? this.diff.map((e) => rowRec(e, this.#grouped)) : from().map(recOf)), []))
  }

  /** Their JSON text, made once: bytes have none. */
  text(): string {
    const resource = this.#resource
    return this.#text ??= JSON.stringify(this.recs(), (_k, v: unknown) => {
      if (ArrayBuffer.isView(v)) throw refused('unencodable', resource, { detail: 'c.text() of a commit that holds bytes', hint: 'Read c.recs(): bytes have no JSON text.' })
      return v
    })
  }

  /** A room's commit cut to `row`'s entry and records alone, its version the row's (`commit-object.3`). */
  cut(row: string): Commit {
    const from = this.#from
    const mine = this.diff.filter((e) => e.key === row)
    return commit(this.#tally, this.#grouped, this.first, mine, this.time, mine[0]?.version, this.#cursor,
      from === null ? null : () => from().filter((c) => c.rows[1] === row), this.#resource)
  }
}

/**
 * A new commit object, of rows in groups or not. `at`: the place its `c.version` is made from, or
 * that text, the partition's last change (its entry's), or on a first commit the row's at the
 * picture; none on a whole's commit. `from` gives the records that made it, read only by
 * `c.recs()`; null where none did.
 */
export const commit = (tally: FoldTally, grouped: boolean, first: boolean, diff: readonly Entry[], time: number | undefined, at: Parts | string | undefined, cursor: () => string,
  from: (() => readonly Change[]) | null = null, resource = ''): Commit => {
  tally.commits++
  return new Made(tally, grouped, first, diff, time, at, cursor, from, resource)
}

/**
 * The state rule (`state-rule.1`, SURFACE 5.21 pick 11): whether a commit that reached a lens's
 * selection gives the lens a change, its value having been `last` and now being `now`. A write at
 * or below the lens gives one; above it, one only when the lens's value changed, a new object
 * counting; beside it, none. Data keeps a subtree no write touched as the same object, so all of
 * that is one `Object.is` (`state-rule.2`'s skip). A lens with no path, a row or the root, takes
 * every commit that reaches it: each is a write at or below it. A callback, `get({ when })` and
 * the loop ask here, and nothing else does.
 */
export const moved = (path: readonly Step[], last: unknown, now: unknown): boolean =>
  // Off, every commit counts, a write beside the lens too. It is asked only for a value that did
  // not change, and its body is an arrow written here, which the call takes in: an imported one
  // cost a call a link a commit.
  path.length === 0 || !Object.is(last, now) || !rule('state-rule.1', () => true, false)

/**
 * Hands one commit to every link of a selection that has had its first call (`connect.3`): one
 * object, shared (`commit-object.1`). A link on a field is called only when its value is not
 * the last it gave (API 3.10). In groups a link on a row of a room, or on a field of one (`cut`),
 * takes the commit cut to its row, one object for the links of a row (`commit-object.3`). Gives
 * how many calls were made, and counts them for CL3.
 */
export const deliver = (tally: FoldTally, links: Iterable<LiveLink>, made: () => Commit, print: Printer, cut = false): number => {
  const make = (): Commit => {
    tally.made++
    return made()
  }
  let shared: Commit | null = null
  let cuts: Map<string, Commit> | null = null
  let calls = 0
  for (const l of links) {
    if (l.first !== 'done' || (l.fn === null && l.path.length === 0)) continue
    const v = l.value()
    // A row's or the root's link meets no name step, and takes every commit (`state-rule.1`).
    if (l.path.length > 0) {
      // A name into an array is never a link's last value, so a skip needs no test for it.
      if (!moved(l.path, l.last, v)) continue
      // A link with no callback is called for nothing, but a name into an array ends it too (`lens.6`).
      if (v === NAMED) {
        l.named()
        continue
      }
      if (l.fn === null) continue
      l.last = v
    }
    // Off, each link gets an object of its own.
    let c = rule('commit-object.1', () => true, false) ? (shared ??= make()) : make()
    if (cut && l.path.length > 0) {
      const [row, whole] = [l.path[0] as string, c as Made]
      // Off, it takes the whole commit.
      c = rule('commit-object.3', () => { const m = (cuts ??= new Map()); return m.get(row) ?? (m.set(row, whole.cut(row)).get(row) as Commit) }, c)
    }
    call(l.fn as Callback, v, c, print)
    calls++
  }
  if (calls > 0) tally.delivered++
  return calls
}

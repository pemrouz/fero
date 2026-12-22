// The fold (client DESIGN 2.9; 2.14 picks 12 and 13): records and pictures into a resource's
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
import { type Rec, type Store, freeze } from './data.ts'
import { Refused } from './codec/num.ts'
import { type Change, type Step, typeCode } from './codec/change.ts'
import { type Parts, partsOf, versionNumber, versionText } from './codec/version.ts'
import { type Printer } from './fault.ts'
import { type Sink, call } from './connect.ts'

/** One changed row of a commit (API 3.10's `c.diff`). */
export interface Entry {
  readonly type: 'add' | 'update' | 'remove'
  readonly key: string
  /** The row's partition: at depth 1, its own key. */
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
   * on its first commit, the row's at the picture. Made into text when first read (`connect.9`).
   */
  readonly version: string | undefined
  /** The place right after the commit, as text (SHAPES 3.3, base64url). */
  readonly cursor: string
}

/** A change a run took, with its version. */
export interface Taken { readonly change: Change, readonly version: Parts }

/** What cannot fold: its subscription stops with this named fault (2.14 pick 12). */
export class Unfoldable extends Error {
  constructor(what: string) {
    super(`fero: ${what}`)
    this.name = 'Unfoldable'
  }
}

/** A key the store takes: one text step, the row, at depth 1, then text steps (7.2 item 4). */
export const checkKey = (rows: readonly Step[], path: readonly Step[]): void => {
  if (rows.length !== 1) throw new Unfoldable(`a row key of ${rows.length} steps, where a client holds a user resource at depth 1`)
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
export const storedText = (store: Store, key: string): string | undefined => {
  const p = storedAt(store, key)
  return p === undefined ? undefined : versionText(p.epoch, p.seq)
}

/** A row's stored version as its place, an epoch and a sequence, or undefined. */
export const storedAt = (store: Store, key: string): Parts | undefined => {
  const v = store.version(key)
  return v === undefined ? undefined : partsOf(v)
}

/** The counts the pins read: `lane()` calls and commit objects made. */
/**
 * The selections' counts for CL3 and CL6 (5.5; C9c's picks 2 and 3): `lane()` calls, and the
 * runs folded, one for each write with records; commit objects made; in `deliver`, the calls
 * that called a link and the objects they made; and each `get` that made a trip while its row
 * was held. CL3 holds `lanes` to `runs` and `made` to `delivered`, and CL6 `heldTrips` to 0.
 */
export interface FoldTally {
  lanes: number, runs: number, commits: number, delivered: number, made: number, heldTrips: number,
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
interface Write { recs: Rec[], versions: number[] }

/** A run's changes as a store write. Throws Unfoldable before anything is applied. */
export const runWrite = (taken: readonly Taken[]): Write => {
  const w: Write = { recs: [], versions: [] }
  for (const t of taken) {
    const c = t.change
    checkKey(c.rows, c.path)
    const version = versionNo(t.version)
    const rec: Rec = c.at === null
      ? { type: typeCode(c.type), key: [...c.rows, ...c.path], value: c.value }
      : { type: typeCode(c.type), key: [...c.rows, ...c.path], value: c.value, at: c.at }
    w.recs.push(rec)
    w.versions.push(version)
  }
  // Off, a field write is dropped: only whole-row records reach the store.
  if (!rule('fold-all.1', () => true, false)) {
    const keep = w.recs.map((r) => r.key.length === 1)
    return { recs: w.recs.filter((_, i) => keep[i]), versions: w.versions.filter((_, i) => keep[i]) }
  }
  return w
}

/** A picture's change as a store write: its removes, then its puts. Throws Unfoldable before anything is applied. */
export const pictureWrite = (removes: readonly string[], puts: readonly { key: string, version: Parts, value: unknown }[]): Write => {
  const w: Write = { recs: [], versions: [] }
  for (const key of removes) {
    w.recs.push({ type: typeCode('remove'), key: [key] })
    w.versions.push(0)
  }
  for (const p of puts) {
    w.versions.push(versionNo(p.version))
    w.recs.push({ type: typeCode('update'), key: [p.key], value: p.value })
  }
  return w
}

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
  // Each touched row, read once before the call: its prev (`data-store.5`: by reference).
  const prev = new Map<string, unknown>()
  for (const r of w.recs) {
    const key = r.key[0] as string
    if (!prev.has(key)) prev.set(key, f.store.row(key))
  }
  f.tally.runs++
  // Off, the run is folded twice.
  const times = rule('subscribe.15', () => 1, 2)
  for (let i = 0; i < times; i++) {
    f.tally.lanes++
    // Off, a record data refuses, or a throw from the commit, goes up into the link's step.
    if (rule('fold-all.4', () => true, false)) {
      try {
        f.store.apply(w.recs, w.versions, true)
      } catch (e) {
        f.fault(e)
      }
    } else {
      f.store.apply(w.recs, w.versions, false)
    }
  }
  // Each changed row's version after the commit, from `data`'s diff.
  const versions = f.store.changed()
  const entries: Entry[] = []
  for (const [key, before] of prev) {
    const row = f.store.row(key)
    if (row === before) continue
    const type = before === undefined ? 'add' : row === undefined ? 'remove' : 'update'
    // Off, prev is the row after the commit.
    const was = rule('commit-object.2', () => before, row)
    // A row the diff leaves out: the run's writes on it cancel out, so `data` sends no update,
    // but its store holds a new row object and its column the run's last version on it.
    // A picture's remove named 0, no record's version: its entry has none.
    const v = versions.has(key) ? versions.get(key) : f.store.version(key)
    const at = v === undefined || v === 0 ? undefined : partsOf(v)
    entries.push(Object.freeze({ type, key, partition: key, row: freeze(row), prev: freeze(was), version: at === undefined ? undefined : versionText(at.epoch, at.seq) }))
    places?.push(at)
  }
  return entries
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

/** The rows a selection holds, as a link's first commit hands them: adds. */
export const adds = (store: Store, keys: readonly string[]): Entry[] =>
  keys.flatMap((key) => {
    const row = store.row(key)
    return row === undefined ? [] : [Object.freeze({ type: 'add' as const, key, partition: key, row: freeze(row), prev: undefined, version: storedText(store, key) })]
  })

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
  #at: Parts | undefined
  #version: string | undefined = undefined
  readonly #cursor: () => string

  constructor(tally: FoldTally, first: boolean, diff: readonly Entry[], time: number | undefined, at: Parts | undefined, cursor: () => string) {
    this.first = first
    this.diff = Object.freeze(diff.slice())
    this.time = time
    this.#tally = tally
    this.#at = at
    this.#cursor = cursor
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
      this.#version = versionText(at.epoch, at.seq)
      this.#tally.versions = (this.#tally.versions ?? 0) + 1
    }
    return this.#version
  }

  get cursor(): string { return this.#cursor() }
}

/**
 * A new commit object. `at`: the place its `c.version` is made from, the partition's last change
 * (its entry's), or on a first commit the row's at the picture; none on a whole's commit.
 */
export const commit = (tally: FoldTally, first: boolean, diff: readonly Entry[], time: number | undefined, at: Parts | undefined, cursor: () => string): Commit => {
  tally.commits++
  return new Made(tally, first, diff, time, at, cursor)
}

/**
 * Hands one commit to every link of a selection that has had its first call (`connect.3`): one
 * object, shared (`commit-object.1`). A link on a field is called only when its value is not
 * the last it gave (API 3.10). Gives how many calls were made, and counts them for CL3.
 */
export const deliver = (tally: FoldTally, sinks: Iterable<Sink>, made: () => Commit, print: Printer): number => {
  const make = (): Commit => {
    tally.made++
    return made()
  }
  let shared: Commit | null = null
  let calls = 0
  for (const s of sinks) {
    if (s.first !== 'done' || s.fn === null) continue
    const v = s.value()
    if (s.path.length > 0) {
      if (Object.is(v, s.last)) continue
      s.last = v
    }
    // Off, each link gets an object of its own.
    const c = rule('commit-object.1', () => true, false) ? (shared ??= make()) : make()
    call(s, v, c, print)
    calls++
  }
  if (calls > 0) tally.delivered++
  return calls
}

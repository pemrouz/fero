// The one seam onto `data` 5 (client DESIGN 1, 2.9). Only this file imports
// `data` (section 1's wall), so the rest of the client names none of its types.
//
// `data` 5 is not on npm yet: `node_modules/data` links to a checkout of its `data-5` branch,
// built into its `dist/`, so the import below resolves as a published package's does, and a
// published pre-release takes the link's place with no change here.
//
// A client makes one `data` Runtime (2.9), and each resource it reads one
// store on it: a keyed source fed by every group and every selection of the resource
// (`whole-hold.1`'s client half). Its rows are written only through `lane()`, one call a run,
// with one version a record (`data-lane.2`); fold.ts is the one writer. A row is read by key,
// by reference, so two reads of an unchanged row give the same object (`data-store.5`), and its
// version from the version column, never from the row (`data-store.2`). A commit's changed rows
// and their versions come from `data`'s own diff, through one `connect(fn)` link on the source
// (`data-sink.4`), so the fold keeps no copy of a version beside `data`'s.
import { $, Runtime, bytesPerRow, lane, rowOf, versionOf, type Commit, type Grouped, type HotRecord } from 'data'

/** A record as `lane()` takes it: the type's code (0 update, 1 insert, 2 remove), `[row, ...path]`, the value. */
export type Rec = HotRecord

/** A process's own `data` Runtime: a store on it commits on it, never on `data`'s default. */
export type Rt = Runtime

/** A new Runtime, one per client. */
export const runtime = (): Rt => new Runtime()

/** A row's key, as a record carries it: one step, or in groups its partition's and its own. */
export type RowKey = readonly [part: string, key?: string]

/** A row in groups as one text, for a map: its partition's length goes first, so no two rows share one. */
export const pairText = (part: string, key: string): string => `${part.length}:${part}${key}`

/**
 * One resource's rows. Each row has its partition and its key, which in groups are two and else
 * one: a row's `key` is read in groups alone (spec/GROUPED.md).
 */
export interface Store {
  readonly grouped: boolean
  /**
   * One run's records in one commit, `versions[i]` the version of `records[i]`. `guarded`: a
   * record `data` refuses goes to `refused` and the rest commit; else the refusal throws, after
   * the commit, as `data` throws it. With `told` false no one reads `changed()` after it, and the
   * commit, which holds each row's value before it, is let go.
   */
  apply(records: readonly Rec[], versions: ArrayLike<number>, guarded: boolean, told?: boolean): void
  /**
   * Each row the last commit that changed a row changed, with its version after that commit, as
   * `data`'s diff gives it (`data-sink.4`): the version column's for a row there, and for a row a
   * remove took out, the version the remove named; each by `name`. Read once, after `apply`: the
   * commit is let go, and a second read is empty.
   */
  changed(): ReadonlyMap<string, number | undefined>
  /** A row's name as one text, for a map. */
  name(part: string, key: string): string
  /** A row's key, as a record carries it. */
  key(part: string, key: string): RowKey
  /** The row, by reference, or undefined. */
  row(part: string, key?: string): unknown
  /** The row's version, a number, or undefined. */
  version(part: string, key?: string): number | undefined
  /** `fn` is given every row, or each of `part`'s. */
  each(fn: (part: string, key: string, row: unknown) => void, part?: string): void
  /** Whether `part` has a row. */
  has(part: string): boolean
  /** Every partition that has a row. */
  parts(): string[]
  /**
   * The most bytes it asks for in one piece over its next `rows`: its lists grow by half, as a copy
   * beside the old one, and its map by key doubles as its rows pass a power of two.
   */
  grows(rows: number): number
  /** The bytes all its rows take, as `data` counts a few hundred of them. */
  weighs(): number
  /** The bytes a row takes, as `data` counts them (`data-store.9`): the store's, or of `part`'s rows in a store alone. */
  bytes(part: string | null): number
}

/** What a store's shape decides: `data`'s source, and how a row of it is named, read and walked. */
type Shape = Pick<Store, 'grouped' | 'name' | 'key' | 'row' | 'version' | 'each' | 'has'>

/** Rows of one step: a partition is its one row. */
const plain = (rt: Rt) => {
  const d = $({} as Record<string, unknown>, { runtime: rt, name: 'fero' })
  const shape: Shape = {
    grouped: false,
    name: (part) => part,
    key: (part) => [part],
    row: (part) => rowOf(d, part),
    version: (part) => versionOf(d, part),
    each: (fn, part) => {
      if (part === undefined) return d.each((k, row) => { const key = String(k); fn(key, key, row) })
      const row = rowOf(d, part)
      if (row !== undefined) fn(part, part, row)
    },
    has: (part) => rowOf(d, part) !== undefined,
  }
  return { d, shape }
}

/** Rows in groups: `data`'s source of two levels (`data-store.6`), which `lane()`, a link and the count of bytes take as they take the other. */
const inGroups = (rt: Rt) => {
  const d = $({} as Grouped<unknown>, { runtime: rt, name: 'fero', rows: 'grouped' })
  const shape: Shape = {
    grouped: true,
    name: pairText,
    key: (part, key) => [part, key],
    row: (part, key) => rowOf(d, part, key as string),
    version: (part, key) => versionOf(d, part, key as string),
    each: (fn, part) => {
      if (part === undefined) d.each((key, row, p) => { fn(p, key, row) })
      else d.at(part).each((key, row) => { fn(part, key, row) })
    },
    has: (part) => d.at(part).rowCount() > 0,
  }
  return { d: d as unknown as ReturnType<typeof plain>['d'], shape }
}

/**
 * A new store on `rt`, its rows in groups or not; `refused` takes each record `data` refuses, with
 * why. Not `watched`, it keeps no commit and `changed()` is empty: a log reader's row below its
 * lens, which no diff reads.
 */
export const store = (rt: Rt, grouped: boolean, refused: (why: unknown) => void, watched = true): Store => {
  const { d, shape } = grouped ? inGroups(rt) : plain(rt)
  // `onReject` runs inside the `lane()` call, after its commit: a `refused` that folded into
  // this store again would let go of that commit (kept below), and the outer fold would read
  // none. Only `ClientOptions.fault` runs there, and no public path sets it to app code.
  const guarded = lane(d, { onReject: (r) => refused(r.error) })
  const bare = lane(d)
  // The last commit that changed a row, kept until `changed()` reads it: `data` hands a link made
  // by `connect(fn)` one commit object a commit, and its diff carries each row's version
  // (`data-sink.4`).
  let last: Commit<unknown> | null = null
  if (watched) d.connect((_v, c) => { if (!c.first) last = c })
  // A row is read with `rowOf(d, key)`, `data`'s read by key: the row `d.at(key).get()` gives, by
  // reference, with no lens made, no node made and nothing subscribed. Before `data`'s lens,
  // `d.get(key)` kept a child handle for the source's life, one for each key ever read, so a store
  // read by 100,000 keys kept 100,000 handles (2.9).
  return {
    ...shape,
    apply: (records, versions, safe, told = true) => {
      // A commit kept from a call whose fold threw before `changed()` is not this call's: a call
      // that commits nothing (its writes cancel out) would read it.
      last = null
      ;(safe ? guarded : bare)(records, versions)
      if (!told) last = null
    },
    changed: () => {
      const out = new Map<string, number | undefined>()
      if (last !== null) for (const e of last.diff) out.set(grouped ? pairText(String(e.partition), String(e.key)) : String(e.key), e.version)
      last = null
      return out
    },
    parts: () => {
      const out: string[] = []
      // `data` gives the rows room by room.
      shape.each((part) => { if (out[out.length - 1] !== part) out.push(part) })
      return out
    },
    grows: (rows) => {
      const n = d.rowCount(), full = 2 ** Math.floor(Math.log2(n + rows))
      return full > n ? 56 * full : 12 * (n + rows)
    },
    weighs: () => d.rowCount() * (bytesPerRow(d) ?? 0),
    bytes: (part) => {
      if (part === null) return bytesPerRow(d) ?? 0
      const rows: Record<string, unknown> = Object.create(null)
      shape.each((_p, key, row) => { rows[key] = row }, part)
      return bytesPerRow($(rows, { runtime: rt })) ?? 0
    },
  }
}

/**
 * A value frozen deeply, as a row is when it is first handed to app code (API 3.10). A part
 * frozen already was frozen deeply, children first, so the walk stops there. A view of bytes
 * cannot be frozen: JavaScript refuses to freeze a typed array that holds bytes, and Node 22 has
 * no immutable buffer. A copy for each read would break `data-store.5` (two reads, one object),
 * and a table of copies kept by row would break `fold-all.6`, so it stays as it is: the row
 * around it is frozen, its bytes are not (7.2 item 15).
 */
export const freeze = <T>(v: T): T => {
  if (v === null || typeof v !== 'object' || Object.isFrozen(v) || ArrayBuffer.isView(v)) return v
  for (const k of Object.keys(v)) freeze((v as Record<string, unknown>)[k])
  return Object.freeze(v)
}

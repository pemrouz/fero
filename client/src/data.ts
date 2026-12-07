// The one seam onto `data` 5 (client DESIGN 1, 2.9; 2.14 picks 2 and 3). Only this file imports
// `data` (section 1's wall), so the rest of the client names none of its types.
//
// `data` 5 is not on npm yet: `node_modules/data` links to a checkout of its `data-5` branch,
// built into its `dist/`, so the import below resolves as a published package's does, and a
// published pre-release takes the link's place with no change here (2.14 pick 2).
//
// A client makes one `data` Runtime (the server page's pick 4), and each resource it reads one
// store on it: a keyed source fed by every group and every selection of the resource
// (`whole-hold.1`'s client half). Its rows are written only through `lane()`, one call a run,
// with one version a record (`data-lane.2`); fold.ts is the one writer. A row is read by key,
// by reference, so two reads of an unchanged row give the same object (`data-store.5`), and its
// version from the version column, never from the row (`data-store.2`).
import { $, HOT, Runtime, lane, node, versionOf, type HotRecord } from 'data'

/** A record as `lane()` takes it: the type's code (0 update, 1 insert, 2 remove), `[row, ...path]`, the value. */
export type Rec = HotRecord

/** The type codes `lane()` reads (`data`'s HOT, fero's change types 0 to 2). */
export const TYPES: readonly number[] = [HOT.update, HOT.insert, HOT.remove]

/** A process's own `data` Runtime: a store on it commits on it, never on `data`'s default. */
export type Rt = Runtime

/** A new Runtime, one per client. */
export const runtime = (): Rt => new Runtime()

/** One resource's rows. */
export interface Store {
  /**
   * One run's records in one commit, `versions[i]` the version of `records[i]`. `guarded`: a
   * record `data` refuses goes to `refused` and the rest commit; else the refusal throws, after
   * the commit, as `data` throws it.
   */
  apply(records: readonly Rec[], versions: ArrayLike<number>, guarded: boolean): void
  /** The row of `key`, by reference, or undefined. */
  row(key: string): unknown
  /** The row's version, a number, or undefined. */
  version(key: string): number | undefined
  /** Every row's key. */
  keys(): string[]
}

/** A new store on `rt`; `refused` takes each record `data` refuses, with why. */
export const store = (rt: Rt, refused: (why: unknown) => void): Store => {
  const d = $({} as Record<string, unknown>, { runtime: rt, name: 'fero' })
  const guarded = lane(d, { onReject: (r) => refused(r.error) })
  const bare = lane(d)
  // A row is read from the source's own node, `d[node]`, by key: the same read `d.get(key)`'s
  // value makes, by reference. `d.get(key)` makes a child handle and keeps it for the source's
  // life, one for each key ever read, so a store read by 100,000 keys kept 100,000 handles
  // (C5's review). `data`'s types keep the node opaque, so its one read is named here.
  const raw = d[node] as { get(key: string): unknown }
  return {
    apply: (records, versions, safe) => {
      (safe ? guarded : bare)(records, versions)
    },
    row: (key) => raw.get(key),
    version: (key) => versionOf(d, key),
    keys: () => {
      const out: string[] = []
      d.each((k) => { out.push(String(k)) })
      return out
    },
  }
}

/**
 * A value frozen deeply, as a row is when it is first handed to app code (API 3.10). A part
 * frozen already was frozen deeply, children first, so the walk stops there. A view of bytes
 * cannot be frozen: JavaScript refuses to freeze a typed array that holds bytes, and Node 22 has
 * no immutable buffer. A copy for each read would break `data-store.5` (two reads, one object),
 * and a table of copies kept by row would break `fold-all.6`, so it stays as it is: the row
 * around it is frozen, its bytes are not (2.14 pick 3's amendment; 7.2 item 15).
 */
export const freeze = <T>(v: T): T => {
  if (v === null || typeof v !== 'object' || Object.isFrozen(v) || ArrayBuffer.isView(v)) return v
  for (const k of Object.keys(v)) freeze((v as Record<string, unknown>)[k])
  return Object.freeze(v)
}

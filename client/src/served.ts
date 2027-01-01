// What a subscription of a resource's read side serves (client DESIGN 2.8, 2.9): a whole
// resource's selection, a partition's, or a one-time read. reads.ts keeps them.
import type { Step } from './codec/change.ts'
import type { Parts } from './codec/version.ts'
import type { LiveLink } from './connect.ts'
import type { GetOpts } from './get.ts'
import type { Places, WholeAt } from './positions.ts'
import type { Reads } from './reads.ts'
import type { Sub } from './subs.ts'

/** What the two kinds of selection have. */
interface Base {
  readonly reads: Reads
  holds: number
  /** While it lingers, its last link ended: the drop of the timer that ends it (`share.2`). */
  linger: (() => void) | null
  ready: boolean
  readonly links: Set<LiveLink>
  /** Its count of commits: only `selection.2`'s off form reads it. */
  commits: number
  done: boolean
  /** Its place per slot. */
  readonly places: Places
  /**
   * Per slot, the floor it must reach before it is ready: the highest position this process had
   * seen there when its rows came, where they came from behind it (2.8).
   */
  readonly need: Map<number, Parts>
}

/** A whole resource's selection. */
export interface Whole extends Base, WholeAt {
  readonly kind: 'whole'
  readonly subs: Map<number, Sub>
  /** The groups whose picture is in. */
  readonly has: Set<number>
  /**
   * The rows that were ahead of its place as their partitions handed over, each with its own place:
   * the partition applied the records up to there, so none may put the row back (`positions.2`).
   */
  readonly left: Map<string, { readonly slot: number, readonly at: Parts }>
}

/** A partition's selection. */
export interface Part extends Base {
  readonly kind: 'part'
  readonly key: string
  readonly slot: number
  /** Its slot's group; -1 while the layout is not known (`open.4`). */
  group: number
  /** Its own subscription, or null while the whole covers it. */
  sub: Sub | null
}

/** A one-time read. */
export interface Read {
  readonly kind: 'read'
  readonly reads: Reads
  /** Its partition. */
  readonly key: string
  readonly slot: number
  /** What it reads there, which its picture holds: a row, or in groups a room, its one step; and the path below. */
  readonly rows: readonly string[]
  readonly path: readonly Step[]
  /** Whether it answers `{ value, version }`, and whether its group's leader does (`get.3`). */
  readonly opts: GetOpts
  readonly ok: (v: unknown) => void
  readonly err: (e: unknown) => void
}

/** A link that is open, and its lens's path. */
export interface LinkAt { readonly path: readonly Step[], readonly link: LiveLink }

/** What a subscription serves: a selection, or a one-time read. */
export type Served = Whole | Part | Read

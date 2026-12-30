// The rows closed selections leave under a hold as a size (`share.3`; client DESIGN 2.8): beside
// the store, so no read is served from them, each with the place they were good at, up to the
// size, the least recently used first to go.
import { type Parts } from './codec/version.ts'
import { type Places } from './positions.ts'
import { type Put } from './fold.ts'

/** One closed selection's rows, their place, the whole's or a partition's in its slot, and their bytes as `data` counts them. */
export interface Kept { readonly rows: readonly Put[], readonly at: Places | Parts, readonly bytes: number }

/** One of the list, between the one used before it and the one used after; the list's own end closes the ring. */
class Link { older: Link = this; newer: Link = this; readonly key: string | null = null; readonly kept: Kept | null = null }

export class KeptRows {
  /** Each by its partition's key, or null for the whole. */
  readonly #all = new Map<string | null, Link>()
  /** The ring's end: `newer` is the least recently used. One goes in as its last link ends and out as the next is made. */
  readonly #end = new Link()
  #bytes = 0

  /** The bytes kept (for the tests). */
  get bytes(): number { return this.#bytes }

  /** Takes out what the selection of `key` left, if it is here. */
  take(key: string | null): Kept | null {
    const l = this.#all.get(key)
    if (l === undefined) return null
    this.#all.delete(key)
    l.older.newer = l.newer
    l.newer.older = l.older
    const kept = l.kept as Kept
    // Bytes may be a fraction, a row's mean by the count: with none left, their sum is 0.
    this.#bytes = this.#all.size === 0 ? 0 : this.#bytes - kept.bytes
    return kept
  }

  /** Keeps `kept`, whose bytes fit `size` alone, and lets go of the least recently used past it. */
  put(key: string | null, kept: Kept, size: number): void {
    // Off `hold.1`, two selections of one key may leave theirs.
    this.take(key)
    const l: Link = { older: this.#end.older, newer: this.#end, key, kept }
    l.older.newer = l.newer.older = l
    this.#all.set(key, l)
    this.#bytes += kept.bytes
    this.fit(size)
  }

  /** Lets go of the least recently used until the rest fit `size`. */
  fit(size: number): void {
    while (this.#bytes > size) this.take(this.#end.newer.key)
  }
}

// The rows closed selections leave under a hold as a size (`share.3`; client DESIGN 2.8): beside
// the store, so no read is served from them, each with the place they were good at, up to the
// size, the least recently used first to go.
import { type Parts } from './codec/version.ts'
import { type Places } from './positions.ts'
import { type Put } from './fold.ts'

/** One closed selection's rows, their place, the whole's or a partition's in its slot, and their bytes as `data` counts them. */
export interface Kept { readonly rows: readonly Put[], readonly at: Places | Parts, readonly bytes: number }

export class KeptRows {
  /** Each by its partition's key, or null for the whole. One goes in as its last link ends and out as the next is made, so the first is the least recently used. */
  readonly #all = new Map<string | null, Kept>()
  #bytes = 0

  /** Takes out what the selection of `key` left, if it is here. */
  take(key: string | null): Kept | null {
    const k = this.#all.get(key)
    if (k === undefined) return null
    this.#all.delete(key)
    this.#bytes -= k.bytes
    return k
  }

  /** Keeps `k`, whose bytes fit `size` alone, and lets go of the least recently used past it. */
  put(key: string | null, k: Kept, size: number): void {
    this.take(key)
    this.#all.set(key, k)
    this.#bytes += k.bytes
    this.fit(size)
  }

  /** Lets go of the least recently used until the rest fit `size`. */
  fit(size: number): void {
    for (const key of this.#all.keys()) {
      if (this.#bytes <= size) return
      this.take(key)
    }
  }
}

// What waits for a selection here to catch up: a write's `done`, until the selection that holds
// its row has its version (`subscribe.25`; client DESIGN 2.3, "The handle and the answer"), and a
// `set(fn)`'s next read, until the selection has passed its conflict's `current`
// (`write-surface.9`; 2.27).
import { type Parts } from './codec/version.ts'
import { refused } from './error.ts'
import { atOrPast } from './positions.ts'
import { type Holder } from './client.ts'
import { type Selections } from './select.ts'

/** One wait: the row, and the position its selection must reach. */
export interface Wait {
  readonly res: string
  readonly slot: number
  /** The row's key as text; null for a write that names none. */
  readonly row: string | null
  readonly at: Parts
  /** Called once no selection here is behind `at`. */
  readonly go: () => void
  /** A `set(fn)`'s: the handle that issued it, and what ends it at that handle's destroy(). */
  readonly fn?: { readonly holder: Holder | null, readonly stop: (e: unknown) => void }
}

/** The waits, in the order they began. */
export class Behind {
  readonly #reads: Selections
  #waits: Wait[] = []

  constructor(reads: Selections) { this.#reads = reads }

  /** Whether anything waits. */
  get any(): boolean { return this.#waits.length > 0 }

  /**
   * Whether a selection here holds the row and has not reached the position, or holds it with its
   * picture still to come, which may be behind it.
   */
  #behind(w: Wait): boolean {
    const held = this.#reads.heldAt(w.res, w.slot, w.row)
    return held !== null && (held.at === null || !atOrPast(held.at, w.at))
  }

  /** Waits, if a selection here is behind; else gives false, and `go` is never called. */
  add(w: Wait): boolean {
    if (!this.#behind(w)) return false
    this.#waits.push(w)
    return true
  }

  /** A selection of `res` moved or ended: what need not wait now goes. */
  moved(res: string): void {
    this.#take((w) => w.res === res && !this.#behind(w)).forEach((w) => { w.go() })
  }

  /** Ends each `set(fn)` that waits for handle `h`, or, at its resource's last handle, for any or none. */
  stop(h: Holder, last: boolean): void {
    for (const w of this.#take((x) => x.fn !== undefined && (x.fn.holder === h || (last && x.res === h.res.name)))) {
      // None of its writes is out, so it ends refused.
      w.fn?.stop(refused('destroyed', w.res, { key: [w.row as string], detail: 'destroy() while set(fn) waited to read again' }))
    }
  }

  /** Takes out the waits `which` names. */
  #take(which: (w: Wait) => boolean): Wait[] {
    const out = this.#waits.filter(which)
    if (out.length > 0) this.#waits = this.#waits.filter((w) => !out.includes(w))
    return out
  }
}

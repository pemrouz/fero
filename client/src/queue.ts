// The app's writes not yet answered (`write-surface.12`, `admission-credits.4`; spec/SURFACE.md
// 5.10 pick 8, 5.19 pick 9): how many wait, those waiting for a grant too, and their encoded
// bytes. Past either limit, or behind the line, a plain write is refused `backpressure` where it
// is issued, with nothing sent and no number taken; a marked one waits in line (5.19 pick 12). A
// deriver's life counts its own in one of these, and its loop waits where an app's write is
// refused (`srchi-marks.13`).
import { rule } from './rule.ts'
import { FeroError, refused } from './error.ts'
import { NOT_NOW_MS } from './route.ts'

/** The most app writes a client holds unanswered. */
export const QUEUE_MOST = 512
/** Their most encoded bytes: 64 MiB. */
export const QUEUE_BYTES = 2 ** 26

/** The writes that wait. */
export class Queue {
  #writes = 0
  #bytes = 0

  /** Whether a write of `bytes` more is past a limit. */
  past(bytes: number): boolean { return this.#writes >= QUEUE_MOST || this.#bytes + bytes > QUEUE_BYTES }

  /** Whether a write of `bytes` finds no room. Off, there is no limit. */
  over(bytes: number): boolean {
    return rule('admission-credits.4', () => this.past(bytes), false)
  }

  /**
   * Why a write of `bytes` to `key` cannot wait too, or null: no room, or `lined`, a marked write
   * in line before it. Its `retryAfter` is the client's own wait after a not-now refusal.
   */
  full(resource: string, key: readonly string[] | undefined, bytes: number, lined = false): FeroError | null {
    // Off, a full queue refuses nothing.
    if (!rule('write-surface.12', () => lined || this.over(bytes), false)) return null
    // Behind the line, the limit its head met: the count's if it is full, else the bytes'.
    const detail = this.#writes >= QUEUE_MOST ? `${QUEUE_MOST} writes wait for their answers` : 'the writes that wait for their answers would pass 64 MiB'
    return refused('backpressure', resource, { ...(key === undefined ? {} : { key }), retryAfter: NOT_NOW_MS, detail })
  }

  /** A write of `bytes` waits. */
  add(bytes: number): void {
    this.#writes++
    this.#bytes += bytes
  }

  /** One of `bytes` has its answer. */
  drop(bytes: number): void {
    this.#writes--
    this.#bytes -= bytes
  }
}

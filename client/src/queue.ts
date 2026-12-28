// The app's writes not yet answered (`write-surface.12`; spec/SURFACE.md 5.10 pick 8): how many
// wait and their encoded bytes. Past either limit a write is refused `backpressure` where it is
// issued, with nothing sent and no number taken. A deriver's life counts its own in one of these,
// and its loop waits where an app's write is refused (`srchi-marks.13`).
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

  /** Why a write of `bytes` to `key` cannot wait too, or null. Its `retryAfter` is the client's own wait after a not-now refusal. */
  full(resource: string, key: readonly string[] | undefined, bytes: number): FeroError | null {
    // Off, there is no limit.
    if (!rule('write-surface.12', () => this.past(bytes), false)) return null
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

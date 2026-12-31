// The session's lease, the client's half (client DESIGN 2.7). The client writes its lease
// row in `#sessions` once, at its first open, and renews it every `session.ms / 3` with `if: {
// version }`, one renew out at a time (`presence-rows.1`). The row is keyed by the session's id
// in hex; its value is a count, 0 at the register and n at the n-th renew, so that each renew
// changes the row and takes the version the next one names. A renew answered `conflict` is the
// session's lapse: the client takes a new session and this lease starts again for it. A write
// that ends any other way does not stop it: it goes on a span later, or at once after one no link
// was up for until its `timeout`. The lease holds no clock
// and sends nothing: the client asks it what to write, at its first open and at each tick, and
// tells it each answer.
import { rule } from './rule.ts'
import { streamHex } from './error.ts'

/** `session.ms`'s default: a lease lapses 10 s after the writer time of its last renew (API 9). */
export const SESSION_MS = 10_000

/** What the lease asks the client to write: the count, and the version the renew's guard names (null: none). */
export interface LeaseWrite {
  readonly count: number
  readonly version: string | null
}

/** One session's lease, as the client keeps it. */
export class Lease {
  /** A renew's span: `session.ms / 3`. */
  readonly span: number
  /** Whether it renews: off before its register, after a stop, and on the line. */
  #on = false
  /** Whether its register or a renew is out, its answer not yet in. */
  #out = false
  /** The count of its last write. */
  #count = 0
  /** The version its last `done` gave: what the next renew's guard names. */
  #version: string | null = null
  /** When the next renew goes, on the client's clock; null while one is out or before a `done`. */
  #due: number | null = null

  constructor(sessionMs: number) {
    // A span under 1 ms would renew at every tick (2.7).
    if (!Number.isSafeInteger(sessionMs) || sessionMs < 3) throw new RangeError(`fero: session.ms must be a whole number of at least 3, not ${String(sessionMs)}`)
    this.span = Math.floor(sessionMs / 3)
  }

  /** The register: a plain write of count 0. */
  start(): LeaseWrite {
    this.#on = true
    this.#out = true
    this.#count = 0
    this.#version = null
    this.#due = null
    return { count: 0, version: null }
  }

  /**
   * The `done`, at `now`, of the register or a renew made at `made`: the next renew is due a span
   * later, or at once when that `done` was longer than a span on its way: the lease counts from
   * the log's time for it, which may be that of a leader before an outage. A `done` with no
   * version keeps the last: a renew on it may then meet `conflict`, a lapse that costs a new
   * session only.
   */
  done(version: string | undefined, made: number, now: number): void {
    this.#out = false
    if (version !== undefined) this.#version = version
    this.#due = now - made > this.span ? now : now + this.span
  }

  /**
   * Its write ended at `now` with no `done` and no lapse (a refusal at issue, a not-now code,
   * `wrong-cluster`, `closed`): the lease goes on a span later, unless it was stopped; at the next
   * tick when the write `waited` out its time unsent, so that one is always on its way while no
   * server is there. A renew goes with the same guard; a register never done makes the next write a new
   * session's register (`tick`).
   */
  failed(now: number, waited = false): void {
    this.#out = false
    this.#due = this.#on ? now + (waited ? 0 : this.span) : null
  }

  /** The lease ends: no renew goes; one out ends as it does. Gives whether the session was on, its register `done`. */
  stop(): boolean {
    const was = this.#on && this.#version !== null
    this.#on = false
    this.#due = null
    return was
  }

  /**
   * When the next renew is due, on the client's clock, or null while none is (one is out, or the
   * lease is off): what a shell that steps the client only when asked steps it at.
   */
  get due(): number | null { return this.#on && !this.#out ? this.#due : null }

  /**
   * At the client's tick: the write due now, if one is: a renew; or, where no register of this
   * session got its `done`, a register (`version` null), which the client gives a new session
   * first, since a register names a session never registered before.
   */
  tick(now: number): LeaseWrite | null {
    if (!this.#on || this.#out || this.#due === null || now < this.#due) return null
    // Off, no renew goes: the session lapses once `session.ms` passes.
    if (!rule('presence-rows.1', () => true, false)) return null
    this.#due = null
    if (this.#version === null) return { count: 0, version: null }
    this.#out = true
    this.#count++
    return { count: this.#count, version: this.#version }
  }
}

/** The lease row's key: the session's id in 16 hex digits, as SHAPES 2 writes a stream. */
export const leaseKey = streamHex

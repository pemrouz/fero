// What the client gives its parts (client DESIGN 2.1): its time, its links and its ways out.
import { type Printer } from './fault.ts'
import { type Link } from './link.ts'
import { type Rt } from './data.ts'
import { type FoldTally } from './fold.ts'
import { type Resource } from './opens.ts'

/**
 * The wait before another try: of a subscription sent away, of a hint whose link is lost, of an
 * attempt or a hint whose dial failed. So a server that refuses every dial meets one dial a wait.
 */
export const AGAIN_MS = 200

/** What the client gives its selections (select.ts), its opens (opens.ts) and its attempts (attempts.ts). */
export interface Net {
  /** The client's time, its last tick's. */
  readonly now: number
  /** The resend span: how long an ask waits for its answer before it goes again (2.4). */
  readonly span: number
  /** The session's id: a hint's stream, and what turns the order of a group's members (2.8). */
  readonly session: bigint
  readonly rt: Rt
  readonly tally: FoldTally
  /** The link to `address`, dialed if there is none. */
  linkTo(address: string): Link
  /** Whether a link to `address` is up. */
  isUp(address: string): boolean
  /** A hint with `res`'s check on `link`, unless one is out there (2.2). */
  hint(res: Resource, link: Link): void
  /** Asks the driver for a drain. */
  poke(): void
  /** A link's fault, or a named fault (link -1). */
  fault(link: number, e: unknown): void
  /** Where app code's throws go. */
  readonly print: Printer
  /** A selection's cursor moved or a selection ended: writes waiting on it may resolve (`subscribe.25`). */
  moved(res: string): void
  /** Whether the queue's line holds a write whose `from` is an entry of `reader` (`srchi-marks.13`). */
  lined(reader: unknown): boolean
  /** Resolves once the queue's line is short. */
  whenShort(): Promise<void>
  /** Runs `fire` at the first tick `ms` from now, unless the drop it gives is called first. */
  after(ms: number, fire: () => void): () => void
}

/** A deadline: `fire` runs at the first tick at or past `at`. */
interface Timer { readonly at: number, readonly fire: () => void }

/**
 * The client's deadlines, a `get()`'s timeout among them (spec/READS.md pick 7), on its ticks:
 * the host's timers stay in world.ts. Few are ever set at once, so a set and a walk serve.
 */
export class Timers {
  readonly #all = new Set<Timer>()

  add(at: number, fire: () => void): () => void {
    const t = { at, fire }
    this.#all.add(t)
    return () => { this.#all.delete(t) }
  }

  /** The soonest deadline, or null. */
  next(): number | null {
    let at: number | null = null
    for (const t of this.#all) if (at === null || t.at < at) at = t.at
    return at
  }

  /** Each deadline at or before `now` runs, dropped first. */
  tick(now: number): void {
    if (this.#all.size === 0) return
    for (const t of [...this.#all]) {
      if (t.at > now) continue
      this.#all.delete(t)
      t.fire()
    }
  }
}

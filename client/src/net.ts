// What the client gives its parts (client DESIGN 2.1): its time, its links and its ways out.
import { type Printer, type Sink } from './fault.ts'
import { type Link } from './link.ts'
import { type Rt } from './data.ts'
import { type FoldTally } from './fold.ts'
import { type Resource } from './opens.ts'
import { type Stream } from './stream.ts'
import { type Outcomes, type Pulse } from './cluster.ts'
import { type Guard } from './memory.ts'

/**
 * The wait before another try: of a subscription sent away, of a hint whose link is lost, of an
 * attempt or a hint whose dial failed. So a server that refuses every dial meets one dial a wait.
 */
export const AGAIN_MS = 200

/** How often the live client is ticked, in milliseconds. */
export const TICK_MS = 10

/** What the client gives its selections (select.ts), its opens (opens.ts) and its attempts (attempts.ts). */
export interface Net {
  /** The client's time, the latest it was told. */
  readonly now: number
  /** The time at this moment, from the driver's clock where it gave one: what a deadline starts at. */
  readonly clock: () => number
  /** The resend span: how long an ask waits for its answer before it goes again (2.4). */
  readonly span: number
  /** How long an ask refused `retry`, `no-leader` or `moved` on the line waits before it goes again there (2.4, "The wait after not now"); 0 off it. */
  readonly lineWait: number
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
  /** Where a line of fero's own goes. */
  readonly say: Sink
  /** A selection's cursor moved or a selection ended: writes waiting on it may resolve (`subscribe.25`). */
  moved(res: string): void
  /** Whether the queue's line holds a write whose `from` is an entry of `reader` (`srchi-marks.13`). */
  lined(reader: unknown): boolean
  /** Resolves once the queue's line is short. */
  whenShort(): Promise<void>
  /** Beats as what an app sees of the servers, the connections and its open links changes (cluster.ts). */
  readonly pulse: Pulse
  /** What bounds the wholes this process holds (memory.ts); null where nothing says what it uses. */
  readonly guard: Guard | null
  /** How its writes end, as an app sees them (cluster.ts). */
  readonly outcomes: Outcomes
  /** An attempt of `s` was answered `lapsed`: its session has ended (2.7). */
  lapsed(s: Stream): void
  /** A server said that the table of `res` is being removed (spec/DROP.md 3): `res` ends at the next drain, once the answers that came beside that word are read. */
  dropped(res: Resource): void
  /** Runs `fire` at the first tick `ms` from now, unless the drop it gives is called first. */
  after(ms: number, fire: () => void): () => void
}

/** The least of `times`, null for no time; null when none is. */
export const soonest = (...times: readonly (number | null)[]): number | null => {
  let at: number | null = null
  for (const t of times) if (t !== null && (at === null || t < at)) at = t
  return at
}

/** A deadline: `fire` runs at the first tick at or past `at`. */
interface Timer { readonly at: number, readonly fire: () => void }

/**
 * The client's deadlines, a `get()`'s timeout, a selection's linger and an open's `connect.wait`
 * among them (spec/READS.md picks 7, 16 and 19), on its ticks: the host's timers stay in world.ts. They are kept in deadline
 * order, so the soonest is the first and a tick stops at the first not due. Most come in that
 * order, as the lingers of a resource do, all of one length, so each is put in place from the
 * end; a drop looks for its deadline from the end too, where the lately set ones are.
 */
export class Timers {
  readonly #all: Timer[] = []

  add(at: number, fire: () => void): () => void {
    const t = { at, fire }
    let i = this.#all.length
    while (i > 0 && (this.#all[i - 1] as Timer).at > at) i--
    this.#all.splice(i, 0, t)
    return () => {
      const j = this.#all.lastIndexOf(t)
      if (j >= 0) this.#all.splice(j, 1)
    }
  }

  /** The soonest deadline, or null. */
  next(): number | null { return this.#all[0]?.at ?? null }

  /**
   * Each deadline at or before `now` runs, dropped first, the soonest first; one an earlier one's
   * run drops does not run, and one set as they run is a later tick's, since none is set for now.
   */
  tick(now: number): void {
    while ((this.#all[0]?.at ?? Infinity) <= now) (this.#all.shift() as Timer).fire()
  }
}

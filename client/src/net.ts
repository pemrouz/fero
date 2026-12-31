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
  /** A selection's cursor moved or a selection ended: writes waiting on it may resolve (`subscribe.25`). */
  moved(res: string): void
  /** Whether the queue's line holds a write whose `from` is an entry of `reader` (`srchi-marks.13`). */
  lined(reader: unknown): boolean
  /** Resolves once the queue's line is short. */
  whenShort(): Promise<void>
}

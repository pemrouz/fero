// A failure nobody reads (`error-shape.2`; spec/METHODS.md pick 5): a write or a call that ended
// refused or unknown, whose handle no one awaited within a second, is one line on stderr, and the
// process runs on. The client has one of these for the handles its opens give, and a server's main
// thread one for its own and for what its handlers make. Its owner ticks it; it sets no timer.
import { type Sink, CLIENT_ROOT, clean, errText, placeOf } from './fault.ts'
import { FeroError } from './error.ts'
import { type Handle, asHandle } from './handle.ts'
import { rule } from './rule.ts'
import { soon } from './world.ts'

/** How long a failure waits to be read, and how many wait at once. */
export const UNREAD_MS = 1_000
export const UNREAD_MAX = 64

/** What was asked, as the line names it: `set() on orders/17/note`. */
interface Asked { readonly name: string, readonly verb: string, readonly steps: readonly unknown[] }

/** A failure that waits: its handle, what it ended with, when it is said, and how many came after it that only it counts. */
interface Failure { readonly handle: Handle<unknown>, readonly asked: Asked, readonly error: unknown, readonly at: number, more: number }

/** A path as text: `orders/17/note`. A step is app code's value still, so reading it may throw. */
const pathText = ({ name, steps }: Asked): string => {
  try { return [name, ...steps.map(String)].join('/') } catch { return name }
}

/** A call's verb, as the line names it: its method's name, or `call` where it was given none. */
export const wordOf = (method: unknown): string => (typeof method === 'string' ? method : 'call')

export class Unread {
  readonly #now: () => number
  readonly #say: Sink
  readonly #own: readonly string[]
  /** Those that wait, in the order they ended. */
  #waiting: Failure[] = []
  /** The soonest of them to be said. */
  #next = Infinity
  #ended = false
  /** Told as one comes to wait: a live client's owner holds the process for it from then on, not from its next tick. */
  onWait: (() => void) | null = null

  /** `own`: fero's own files, passed over where a throw's place is named. */
  constructor(now: () => number, say: Sink, own: readonly string[] = [CLIENT_ROOT]) {
    this.#now = now
    this.#say = say
    this.#own = own
  }

  /**
   * What an issue gave, as its caller's handle (`asHandle`), watched: if it fails and no one reads
   * it, that is said. `assigned`: an assignment or a `delete` made it, so no one can read it, and
   * it is said at the next tick.
   */
  given<T>(r: Handle<T> | Error, name: string, verb: string, steps: readonly unknown[], assigned = false): Handle<T> {
    const handle = asHandle(name, r)
    // Off, no one hears of it.
    handle.whenLeft((error) => {
      rule('error-shape.2', () => { this.#add({ handle, asked: { name, verb, steps }, error, at: assigned ? 0 : this.#now() + UNREAD_MS, more: 0 }) })
    })
    return handle
  }

  #add(f: Failure): void {
    if (this.#ended) soon(() => { this.tick(Infinity) })
    // Those read since make room. The first ones wait, not the last: under a loop that fails
    // faster than 64 a second, the last would each be pushed out before its second had passed.
    if (this.#waiting.length >= UNREAD_MAX) this.#waiting = this.#waiting.filter((w) => !w.handle.awaited)
    if (this.#waiting.length >= UNREAD_MAX) {
      (this.#waiting.at(-1) as Failure).more++
      return
    }
    this.#waiting.push(f)
    this.#next = Math.min(this.#next, f.at)
    this.onWait?.()
  }

  /** How many it holds, those read since among them. */
  get size(): number { return this.#waiting.length }

  /** Whether one waits that no one has read yet: its owner holds the process for it. */
  get waits(): boolean { return this.#waiting.some((w) => !w.handle.awaited) }

  /** When the next one is said, or null: its owner ticks it then. */
  due(): number | null { return this.waits ? this.#next : null }

  /** Says each whose time has come and that no one has read: those of one verb, resource and code as one line. */
  tick(now: number): void {
    if (now < this.#next) return
    const due = this.#waiting.filter((w) => w.at <= now)
    this.#waiting = this.#waiting.filter((w) => w.at > now)
    this.#next = this.#waiting.reduce((at, w) => Math.min(at, w.at), Infinity)
    const kinds = new Map<string, { first: Failure, n: number }>()
    for (const w of due) {
      if (w.handle.awaited) continue
      const { name, verb } = w.asked
      const kind = JSON.stringify([name, verb, w.error instanceof FeroError ? w.error.code : null])
      const k = kinds.get(kind) ?? { first: w, n: -1 }
      k.n += 1 + w.more
      kinds.set(kind, k)
    }
    for (const { first, n } of kinds.values()) this.#say(this.#line(first, n))
  }

  /** No tick comes any more: what waits, and what comes after, is said once the code that runs now has had its turn. */
  end(): void {
    this.#ended = true
    soon(() => { this.tick(Infinity) })
  }

  #line({ asked, error }: Failure, more: number): string {
    const why = error instanceof FeroError ? `${clean(error.message.replace(/^fero: /, ''))}. ${clean(error.hint)}` : `${clean(errText(error))}${placeOf(error, this.#own)}`
    return `fero: ${clean(asked.verb, 80)}() on ${clean(pathText(asked))} failed and nothing read its answer: ${why}${more > 0 ? ` (and ${more} more)` : ''}`
  }
}

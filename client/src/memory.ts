// What this process may hold: the guard that ends a whole resource's rows before the computer or
// Node ends the process (client DESIGN 2.33; spec/MEMORY.md).
//
// It goes by what the process uses of two limits, whichever is nearer: what the computer sees it use
// against the `memory` key, and V8's heap against the most this Node gives it. It looks as a whole
// is opened, after each STEP bytes the subscriptions took while one is open, and once a second.
// Past the line it lets go of what no link uses, has V8 collect, and only then ends a whole, the one
// opened last first.
import { looks } from './cluster.ts'
import { type FeroError, refused } from './error.ts'
import { sizeText } from './opening.ts'
import { rule } from './rule.ts'
import type { HealthRow } from './types.ts'
import { now } from './world.ts'

/** What a process uses, in bytes, and the collection that gives memory back to the computer: Node's half (node.ts). */
export interface Room {
  /** What the computer sees the process use; its JavaScript heap, garbage and all; the most that heap may be. */
  read(): { readonly rss: number, readonly heap: number, readonly most: number }
  collect(): void
}

/** A whole resource's rows, held here. */
export interface Whole {
  readonly name: string
  /** It ends with `why`, and its rows go. */
  over(why: FeroError): void
  /** The most bytes it asks for in one piece over its next `rows`. */
  grows(rows: number): number
  /** The bytes its rows take. */
  weighs(): number
}

/** What the guard is given of its client. */
export interface GuardHost {
  after(ms: number, fire: () => void): () => void
  /** Lets go of the rows that no link uses: gives their bytes. */
  spare(): number
  /** What `health()` gives has changed. */
  changed(): void
  /** What an app can do for the process to hold less, before the word `or`. */
  readonly less: string
}

/** The shares of a limit at which health warns, a whole may have to end, and, once V8 has collected, one does. */
const WARN = 0.8
const LINE = 0.95
const FULL = 0.9
/** The share the wholes hold together below which none ends: it is not their rows that fill the process. */
const LIGHT = 0.05
/** The bytes the subscriptions take between two looks, and the most rows that are in them. */
const STEP = 256 * 1024
const ROWS = 2 ** 15
/** What those rows take as objects, the garbage of reading them, and the app's own in that time: always kept free. */
const FREE = 2 ** 23

/** What is used of the nearer limit, and what to do about it. */
interface Used { readonly share: number, readonly limit: number, readonly said: string, readonly fix: string }

const refusal = (w: Whole, { said, fix }: Used): FeroError => refused('not-held', w.name, { detail: `every row of it does not fit: ${said}`, hint: fix })

export class Guard {
  readonly #room: Room
  readonly #memory: number | null
  readonly #host: GuardHost
  /** The wholes open, in the order they were opened. */
  readonly #wholes = new Set<Whole>()
  #taken = 0
  #warning: HealthRow | null = null
  /** Ends the look of each second; null while there is none. */
  #stop: (() => void) | null = null

  /** `memory`: the key, in bytes; null where no layer gives it. */
  constructor(room: Room, memory: number | null, host: GuardHost) {
    this.#room = room
    this.#memory = memory
    this.#host = host
    this.#watch()
  }

  /** A whole is opened: null, or the refusal where it will not fit (`memory-guard.2`). */
  opens(w: Whole): FeroError | null {
    // Off, it is taken, and ends at a look.
    const full = rule('memory-guard.2', () => {
      if (this.#used().share < LINE) return null
      this.#host.spare()
      return this.#collected()
    }, null)
    if (full !== null) return refusal(w, full)
    this.#wholes.add(w)
    this.#watch()
    return null
  }

  /** A whole that only lingered is linked again: it is the one opened last. */
  again(w: Whole): void {
    this.#wholes.delete(w)
    this.#wholes.add(w)
  }

  /** A whole ended, by its links or by this guard. */
  ended(w: Whole): void {
    this.#wholes.delete(w)
    this.#watch()
  }

  /** The subscriptions took `bytes`. */
  took(bytes: number): void {
    this.#taken += bytes
    if (this.#taken >= STEP && this.#wholes.size > 0) this.look()
  }

  /** What an app is told of it: a row while much of a limit is used, as of the last look. */
  health(): HealthRow[] { return this.#warning === null ? [] : [this.#warning] }

  /** Reads what the process uses, and ends what it has no room for. */
  look(): void {
    for (let used = this.#used(); used.share >= LINE; used = this.#used()) {
      // Else what fills the process is not fero's to let go of.
      if (this.#host.spare() < LIGHT * used.limit && this.#next(used.limit) === null) return
      const full = this.#collected(), w = full === null ? null : this.#next(full.limit)
      if (full === null || w === null) return
      this.#wholes.delete(w)
      // Off, it goes on, and no look ends it.
      rule('memory-guard.3', () => { w.over(refusal(w, full)) })
    }
  }

  /**
   * The whole that ends next: the last opened of those that hold half an even share or more, as one
   * of a few rows gives nothing back. Null where all of them hold too little of `limit`.
   */
  #next(limit: number): Whole | null {
    const all = [...this.#wholes].map((w) => ({ w, bytes: w.weighs() })), sum = all.reduce((n, { bytes }) => n + bytes, 0)
    if (sum < LIGHT * limit) return null
    const heavy = all.filter(({ bytes }) => bytes >= sum / all.length / 2)
    // Off, the first opened ends first.
    return heavy[rule('memory-guard.6', () => heavy.length - 1, 0)]?.w ?? null
  }

  /** What is used once V8 has collected, where the process is still full; else null. */
  #collected(): Used | null {
    // Off, garbage counts as rows do.
    rule('memory-guard.5', () => { this.#room.collect() })
    const used = this.#used()
    return used.share >= FULL ? used : null
  }

  /** What is used of the nearer limit; health's row goes by it. */
  #used(): Used {
    this.#taken = 0
    const { rss, heap, most } = this.#room.read()
    const memory = this.#memory ?? Infinity
    // What comes before the next look has to fit: a table of many rows grows in one piece.
    const next = FREE + Math.max(0, ...[...this.#wholes].map((w) => w.grows(ROWS)))
    // Off, `memory` bounds nothing.
    const ofMemory = rule('memory-guard.1', () => (rss + next) / memory, 0), ofHeap = (heap + next) / most
    const mine = ofMemory >= ofHeap, share = mine ? ofMemory : ofHeap, limit = mine ? memory : most
    const said = mine ? `this process uses ${sizeText(rss)} of its ${sizeText(memory)}` : `this process's JavaScript heap is at ${sizeText(heap)} of the ${sizeText(most)} Node gives it`
    const used: Used = {
      share,
      limit,
      said: next < (1 - LINE) * limit ? said : `${said}, and its next rows may need ${sizeText(next)} at once`,
      fix: `${this.#host.less}, or ${mine ? 'give memory a larger size' : 'start Node with a larger --max-old-space-size'}.`,
    }
    const had = this.#warning
    this.#warning = share < WARN ? null : { kind: 'memory', severity: 'warn', since: had?.since ?? now(), message: used.said, fix: used.fix }
    if (had?.message !== this.#warning?.message) this.#host.changed()
    return used
  }

  /** It looks once a second where `memory` is given or a whole is open. */
  #watch(): void {
    if (this.#memory === null && this.#wholes.size === 0) {
      this.#stop?.()
      this.#stop = null
    } else this.#stop ??= looks((ms, fire) => this.#host.after(ms, fire), () => { this.look() })
  }
}

// The time of an app's test world (spec/WORLD.md 2 and 3): what it is, what is due in it, and the
// platform's clocks, timers and random source that read it from `take()` to `give()`.
//
// This is the second file that names them (client/src/world.ts is the first, the clock lint's
// one): it puts its own in their place, for the whole process, so app code runs unchanged.
// What app code took from a module (`node:timers/promises`, `process.hrtime`) stays as it is.
import type { Timers } from '../../client/src/world.ts'

/** A timer of the app's, or one of fero's set once. */
interface Timer { at: number, readonly fn: () => void, readonly every: number | null }

/** Something fero runs whenever it is due: its server's step, its client's tick. */
interface Beat { readonly due: () => number | null, readonly fn: () => void }

const real = { Date, setTimeout, clearTimeout, setInterval, clearInterval, setImmediate }

/** The longest a timer may be set for; a longer one runs at once, as the platform's does. */
const MOST = 2 ** 31 - 1

export class Clock implements Timers {
  /** World time, in milliseconds since 1970. */
  now: number
  readonly #start: number
  readonly #fill: (into: Uint8Array) => void
  /** Runs what waits, once, soon after something moved. */
  readonly #pump: () => void
  /** Lets go of some of what is held back; false when nothing is. */
  readonly #loosen: () => boolean
  /** The timers by the handle each was given, in the order they were set. */
  readonly #timers = new Map<object, Timer>()
  readonly #beats = new Set<Beat>()
  /** What moved so far, and what is to run soon: the world is still once neither changes. */
  #moves = 0
  #waits = 0
  #pumping = false
  /** The wait for stillness under way: one for all who ask, since each lets go of what is held. */
  #rest: Promise<void> | null = null

  constructor(start: number, fill: (into: Uint8Array) => void, pump: () => void, loosen: () => boolean) {
    this.now = this.#start = start
    this.#fill = fill
    this.#pump = pump
    this.#loosen = loosen
  }

  /** Something may wait to be handed out, or to be due now. */
  moved(): void {
    this.#moves++
    if (this.#pumping) return
    this.#pumping = true
    this.soon(() => {
      this.#pumping = false
      void this.still()
    })
  }

  /** Hands out what waits, then runs each of fero's own that is due. */
  run(): void {
    this.#pump()
    for (const b of this.#beats) {
      const due = b.due()
      if (due !== null && due <= this.now) { this.#moves++; b.fn() }
    }
  }

  /** Resolves once nothing is left to happen at this time: two turns of the process with nothing moved, and nothing held back. */
  still(): Promise<void> {
    // What the caller did may move something yet.
    this.#moves++
    this.run()
    return this.#rest ??= this.#still()
  }

  async #still(): Promise<void> {
    do {
      for (let quiet = 0, seen = -1; quiet < 2; quiet = seen === this.#moves && this.#waits === 0 ? quiet + 1 : 0) {
        seen = this.#moves
        await new Promise<void>((ok) => { real.setImmediate(ok) })
      }
    } while (this.#loosen())
    this.#rest = null
  }

  /** When something is next due, past now, or `until`. */
  next(until: number): number {
    let at = until
    for (const t of this.#timers.values()) at = Math.min(at, t.at)
    for (const b of this.#beats) at = Math.min(at, b.due() ?? at)
    return Math.max(at, this.now + 1)
  }

  /** Runs the first timer due by now, by its time and then in the order they were set; false when none is. */
  fire(): boolean {
    let first: object | null = null
    let at = this.now + 1
    for (const [handle, t] of this.#timers) if (t.at < at) { first = handle; at = t.at }
    if (first === null) return false
    const t = this.#timers.get(first) as Timer
    this.#timers.delete(first)
    if (t.every !== null) this.#timers.set(first, { ...t, at: t.at + t.every })
    t.fn()
    return true
  }

  // ── fero's own timers (client/src/world.ts) ───────────────────────────────────────────────

  every(_ms: number, fn: () => void, due: () => number | null): () => void {
    const b: Beat = { due, fn }
    this.#beats.add(b)
    return () => { this.#beats.delete(b) }
  }

  later(ms: number, fn: () => void): () => void {
    const handle = this.#set(fn, ms)
    return () => { this.#timers.delete(handle) }
  }

  soon(fn: () => void): void {
    this.#waits++
    real.setImmediate(() => { this.#waits--; this.#moves++; fn() })
  }

  // ── The platform's, for app code ──────────────────────────────────────────────────────────

  #set(fn: () => void, ms: unknown, again = false): object {
    const n = Math.trunc(Number(ms))
    const wait = n >= 1 && n <= MOST ? n : 1
    // As Node.js's timers are: an object an app may hold, whose calls keep nothing alive here.
    const handle = {
      ref: () => handle, unref: () => handle, hasRef: () => true,
      refresh: () => { const t = this.#timers.get(handle); if (t !== undefined) { this.#timers.delete(handle); this.#timers.set(handle, { ...t, at: this.now + wait }) } return handle },
      close: () => { this.#timers.delete(handle); return handle },
      [Symbol.dispose]: () => { this.#timers.delete(handle) },
    }
    this.#timers.set(handle, { at: this.now + wait, fn, every: again ? wait : null })
    return handle
  }

  /** Puts this world's in the platform's place; what it gives puts the platform's own back. */
  take(): () => void {
    const now = (): number => this.now
    const RealDate = real.Date
    const clear = (handle: unknown): void => { if (handle !== null && typeof handle === 'object') this.#timers.delete(handle) }
    const fill = (into: ArrayBufferView): void => { this.#fill(new Uint8Array(into.buffer, into.byteOffset, into.byteLength)) }
    const puts: readonly [object, Readonly<Record<string, unknown>>][] = [
      [globalThis, {
        // A date is the platform's own, so every way to read one stays; only "now" is the world's.
        Date: new Proxy(RealDate, {
          construct: (d, args, made) => Reflect.construct(d, args.length === 0 ? [now()] : args, made),
          apply: () => new RealDate(now()).toString(),
          get: (d, k) => (k === 'now' ? now : Reflect.get(d, k)),
        }),
        setTimeout: (fn: (...a: unknown[]) => void, ms?: number, ...a: unknown[]) => this.#set(() => { fn(...a) }, ms),
        setInterval: (fn: (...a: unknown[]) => void, ms?: number, ...a: unknown[]) => this.#set(() => { fn(...a) }, ms, true),
        clearTimeout: clear,
        clearInterval: clear,
      }],
      [performance, { now: () => this.now - this.#start }],
      [Math, { random: () => { const b = new Uint8Array(8); this.#fill(b); return Number(new DataView(b.buffer).getBigUint64(0) >> 11n) / 2 ** 53 } }],
      [crypto, {
        getRandomValues: <T extends ArrayBufferView>(into: T): T => { fill(into); return into },
        randomUUID: () => {
          const b = new Uint8Array(16)
          this.#fill(b)
          b[6] = (b[6] as number) & 0x0f | 0x40
          b[8] = (b[8] as number) & 0x3f | 0x80
          return Array.from(b, (x) => x.toString(16).padStart(2, '0')).join('').replace(/^(.{8})(.{4})(.{4})(.{4})/, '$1-$2-$3-$4-')
        },
      }],
    ]
    const backs = puts.map(([on, names]) => {
      const was = Object.keys(names).map((k) => [k, Object.getOwnPropertyDescriptor(on, k)] as const)
      for (const [k, value] of Object.entries(names)) Object.defineProperty(on, k, { value, writable: true, configurable: true, enumerable: true })
      return () => { for (const [k, d] of was) if (d === undefined) Reflect.deleteProperty(on, k); else Object.defineProperty(on, k, d) }
    })
    return () => { for (const back of backs) back() }
  }
}

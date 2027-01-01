// The one file that reads a clock, a random source, a timer or the collector (client DESIGN 1,
// its walls; spec/RECORDER.md 2.9, TEST-02's clock lint). Every other file asks here, so a
// test world can stand in for all of them and a seed runs the same way twice.
//
// Live, these are the platform's: the wall clock, a monotonic clock, the platform's random
// source and its timers. Under a world (install), the clock is world time and the bytes are
// the world's seeded ones for the process it is running now (world.2; the server page's
// 2.2). No timer is set under a world: its runner steps each process itself, and the client
// is a step object that takes the time it is given (client DESIGN 2.1). An app's own test world
// has no runner (spec/WORLD.md): its server and client step themselves as live ones do, on timers
// it gives.
//
// This is one of the four places that ask whether a world is on (the server page's wall 4).
// A socket and a child process are Node's half, for a live process, and live in node.ts
// (spec/SHELL.md 2.12): this file names no `node:` module and has no `await` at its top, so a
// browser loads client/ alone (BUILD 2.1), whatever its bundler.
import { rule } from './rule.ts'

/** What a test world gives the processes it runs. */
export interface World {
  /** World time, in milliseconds since 1970: the run's start plus one a tick. */
  now(): number
  /** Fills `into` with the seeded bytes of the process the world runs now. */
  fill(into: Uint8Array): void
  /** Whether the world binds a resource name (`world.1`): a name it does not is refused. */
  binds(name: string): boolean
  /** The timers its processes step themselves by, as live ones do; none where a runner steps them. */
  readonly timers?: Timers
  /** How long a session's lease is in it, in ms; none, as long as a live one's. */
  readonly leaseMs?: number
}

/** What steps a live process: the platform's timers, or those of an app's test world. */
export interface Timers {
  every(ms: number, fn: () => void, due: () => number | null): () => void
  later(ms: number, fn: () => void): () => void
  soon(fn: () => void): void
}

let world: World | null = null

/** Puts a world in place. Only a test world's runner calls it, once, before any process. */
export const install = (w: World): void => {
  if (world !== null) throw new Error('fero: a world is already installed')
  world = w
}

/** Takes the world away: the live clock, random source and timers come back. */
export const uninstall = (): void => { world = null }

/** Whether a world is on. */
export const worldOn = (): boolean => world !== null

/**
 * The world whose clock and seeded bytes the sources read: the one in place, or null live
 * (`world.2`, the server page's J11). Off, null under a world too, so the clocks and bytes are
 * the live ones and a seed no longer runs the same twice.
 */
const sources = (): World | null => (world !== null && rule('world.2', () => true, false) ? world : null)

/** A session's lease: `live` ms, or what the world says. */
export const leaseMs = (live: number): number => world?.leaseMs ?? live

/** Milliseconds since 1970: the wall clock, or world time. */
export const now = (): number => sources()?.now() ?? Date.now()

/** A handler's clock, `now()`'s (`world.5`). Off, the live clock under a world too. */
export const handlerNow = (): number => rule('world.5', () => now, Date.now)()

/**
 * The milliseconds of a Date app code gave as a time (a position, spec/LOG.md pick 10), NaN
 * for one not valid, or null for a value that is no Date. It reads no clock: it lives here
 * because only this file names the Date class.
 */
export const dateMs = (v: unknown): number | null => (v instanceof Date ? v.getTime() : null)

/** A time as app code's types give it (a position): only this file names the Date class. */
export type When = Date

/** A signal that ends a read, as app code's types give it (`changes({ signal })`): only this file names it. */
export type Stop = AbortSignal

/** A stop fero gives to app code, and what pulls it: a handler's `ctx.signal`. */
export interface Stopper { readonly signal: Stop, abort(why: unknown): void }

/** A new one. */
export const stopper = (): Stopper => new AbortController()

/** What tells of an object the collector took: only this file names the class. */
export type Collected<T> = FinalizationRegistry<T>

/**
 * A registry of objects: `fn` is given what each was registered with, some time after the
 * collector took it. Live alone, null under a world, where when the collector runs is no seed's.
 */
export const collected = <T>(fn: (held: T) => void): Collected<T> | null => (world === null ? new FinalizationRegistry(fn) : null)

/** A clock that never goes back, in milliseconds, for timers and deadlines: world time under a world. */
export const mono = (): number => sources()?.now() ?? performance.now()

/** `n` random bytes: the platform's, or the world's seeded ones. */
export const randomBytes = (n: number): Uint8Array => {
  const b = new Uint8Array(n)
  const w = sources()
  if (w !== null) w.fill(b)
  else crypto.getRandomValues(b)
  return b
}

/**
 * Whether a name may be opened: every name when live, and only the ones it binds under a world
 * (`world.1`'s client half; client DESIGN 2.2). The refusal, `unbound`, is the open's.
 */
export const binds = (name: string): boolean =>
  // Off, every name reads as bound, as live.
  rule('world.1', () => world === null || world.binds(name), true)

/** `t`, which never keeps a Node process alive. */
const loose = <T>(t: T): T => {
  const { unref } = t as { unref?: () => void }
  if (typeof unref === 'function') unref.call(t)
  return t
}

/** The platform's timers. */
const platform: Timers = {
  every: (ms, fn) => { const t = loose(setInterval(fn, ms)); return () => { clearInterval(t) } },
  later: (ms, fn) => { const t = loose(setTimeout(fn, ms)); return () => { clearTimeout(t) } },
  soon: (fn) => { if (typeof setImmediate === 'function') setImmediate(fn); else setTimeout(fn, 0) },
}

/** The timers of this process. Under a world with a runner, which steps each process itself, it throws. */
const timers = (): Timers => {
  const t = world === null ? platform : world.timers
  if (t === undefined) throw new Error('fero: no timer is set under a world; its runner steps each process')
  return t
}

/**
 * Runs `fn` every `ms` milliseconds, the live shell's tick, and gives back what stops it. `due`
 * is when `fn` next has something to do, or null: an app's test world runs it then and passes
 * over the ticks between.
 */
export const every: Timers['every'] = (ms, fn, due) => timers().every(ms, fn, due)

/**
 * Runs `fn` once, in a macrotask of its own, after the one running and its promise reactions:
 * the live shell's wait before a step's finish() (spec/SHELL.md 2.8), as a world's runner waits
 * one.
 */
export const soon: Timers['soon'] = (fn) => { timers().soon(fn) }

/** Runs `fn` once after `ms` milliseconds, and gives back what stops it. */
export const later: Timers['later'] = (ms, fn) => timers().later(ms, fn)

/**
 * Throws a plain `Error` naming `what` when a world is on: the guard of node.ts's calls, which
 * no world may make. With `own`, only under one with a runner. It tells the caller nothing else,
 * so it asks nobody whether a world is on.
 */
export const onlyLive = (what: string, own = false): void => {
  if (world !== null && !(own && world.timers !== undefined)) throw new Error(`fero: ${what}`)
}

/**
 * Seeded bytes for a world's runner and for tests: the same seed gives the same bytes on
 * every engine. It is sfc32, PractRand's small fast counter: its 128 bits of state are
 * filled from the seed's two 32-bit halves and warmed by 12 rounds. A seed is a whole number
 * from 0 below 2^64; any other is refused, never folded onto one in range. The bytes are one
 * stream, however the fills cut it: fills of 5 and 3 bytes give the bytes one fill of 8 does.
 */
export const seeded = (seed: bigint): ((into: Uint8Array) => void) => {
  if (typeof seed !== 'bigint' || seed < 0n || seed >= 1n << 64n) throw new RangeError('fero: a seed is a bigint from 0 below 2^64')
  let a = Number(seed & 0xffffffffn) | 0, b = Number((seed >> 32n) & 0xffffffffn) | 0, c = 0x9e3779b9 | 0, d = 1
  const next = (): number => {
    const t = (((a + b) | 0) + d) | 0
    d = (d + 1) | 0
    a = b ^ (b >>> 9)
    b = (c + (c << 3)) | 0
    c = (c << 21) | (c >>> 11)
    c = (c + t) | 0
    return t >>> 0
  }
  for (let i = 0; i < 12; i++) next()
  // The word being handed out, low byte first, and how many of its bytes are left.
  let word = 0, left = 0
  return (into: Uint8Array): void => {
    for (let k = 0; k < into.length; k++) {
      if (left === 0) { word = next(); left = 4 }
      into[k] = word & 0xff
      word >>>= 8
      left--
    }
  }
}

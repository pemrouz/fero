// The one file that reads a clock, a random source, a timer or a socket (client DESIGN 1,
// its walls; spec/RECORDER.md 2.9, TEST-02's clock lint). Every other file asks here, so a
// test world can stand in for all of them and a seed runs the same way twice.
//
// Live, these are the platform's: the wall clock, a monotonic clock, the platform's random
// source and its timers. Under a world (install), the clock is world time and the bytes are
// the world's seeded ones for the process it is running now (world.2; the server page's
// 2.2). No timer is set under a world: its runner steps each process itself, and the client
// is a step object that takes the time it is given (client DESIGN 2.1).
//
// This is one of the three places that ask whether a world is on (the server page's wall 4).
// Sockets come here too, with the links that need them, and child processes: Node's half, for
// a live process (spec/SHELL.md 2.12, "As built at H9", pick 3). It is loaded only when Node is
// the runtime, so a browser still loads client/ alone (BUILD 2.1), and never used under a world.
import { rule } from './rule.ts'

const onNode = typeof globalThis.process?.versions?.node === 'string'
const net = onNode ? await import('node:net') : null
const kids = onNode ? await import('node:child_process') : null

/** What a test world gives the processes it runs. */
export interface World {
  /** World time, in milliseconds since 1970: the run's start plus one a tick. */
  now(): number
  /** Fills `into` with the seeded bytes of the process the world runs now. */
  fill(into: Uint8Array): void
  /** Whether the world binds a resource name (`world.1`): a name it does not is refused. */
  binds(name: string): boolean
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

/** Milliseconds since 1970: the wall clock, or world time. */
export const now = (): number => {
  const w = sources()
  return w !== null ? w.now() : Date.now()
}

/** A clock that never goes back, in milliseconds, for timers and deadlines: world time under a world. */
export const mono = (): number => {
  const w = sources()
  return w !== null ? w.now() : performance.now()
}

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
 * (`world.1`'s client half; client DESIGN 2.12 pick 11). The refusal, `unbound`, is the open's.
 */
export const binds = (name: string): boolean =>
  // Off, every name reads as bound, as live.
  rule('world.1', () => world === null || world.binds(name), true)

/**
 * Runs `fn` every `ms` milliseconds on the platform's timer, the live shell's tick, and gives
 * back what stops it. The timer never keeps a Node process alive. Under a world it throws:
 * the world's runner ticks each process.
 */
export const every = (ms: number, fn: () => void): (() => void) => {
  if (world !== null) throw new Error('fero: no timer is set under a world; its runner ticks each process')
  const t = setInterval(fn, ms) as unknown as { unref?: () => void }
  if (typeof t.unref === 'function') t.unref()
  return () => clearInterval(t as unknown as number)
}

/**
 * Runs `fn` once, in a macrotask of its own, after the one running and its promise reactions:
 * the live shell's wait before a step's finish() (spec/SHELL.md 2.8, "As built at H8", pick
 * 12), as a world's runner waits one. Under a world it throws: the runner steps each process.
 */
export const soon = (fn: () => void): void => {
  if (world !== null) throw new Error('fero: no timer is set under a world; its runner steps each process')
  if (typeof setImmediate === 'function') setImmediate(fn)
  else setTimeout(fn, 0)
}

/**
 * Runs `fn` once after `ms` milliseconds on the platform's timer, and gives back what stops it.
 * The timer never keeps a Node process alive. Under a world it throws.
 */
export const later = (ms: number, fn: () => void): (() => void) => {
  if (world !== null) throw new Error('fero: no timer is set under a world; its runner steps each process')
  const t = setTimeout(fn, ms) as unknown as { unref?: () => void }
  if (typeof t.unref === 'function') t.unref()
  return () => clearTimeout(t as unknown as number)
}

/** What a link's owner gives `dial`: the link is up, bytes came, the link is down (once). */
export interface Ends {
  up(): void
  data(bytes: Uint8Array): void
  down(): void
}

/** A link `dial` made: bytes go out on it, and `close` ends it. */
export interface Dialed {
  write(bytes: Uint8Array): void
  close(): void
}

/**
 * Dials `address` (`host:port`, a host in brackets for IPv6) over TCP with Nagle's wait off, a
 * client's live link. `ends.down` is called once, when the link ends for any reason, a failed
 * dial and `close` included. Under a world, and off Node, it throws: the runner links each
 * process, and a browser's link is a later slice's.
 */
export const dial = (address: string, ends: Ends): Dialed => {
  if (world !== null) throw new Error('fero: no socket is dialed under a world; its runner links each process')
  if (net === null) throw new Error('fero: a live link needs Node.js here')
  const at = address.lastIndexOf(':')
  const host = address.slice(0, at).replace(/^\[(.*)\]$/, '$1')
  const s = net.createConnection({ host, port: Number(address.slice(at + 1)), noDelay: true })
  s.on('connect', () => ends.up())
  s.on('data', (b: Uint8Array) => ends.data(b))
  // An error is followed by 'close', which says the link is down.
  s.on('error', () => {})
  s.on('close', () => ends.down())
  return {
    write: (bytes) => { if (!s.destroyed) s.write(bytes) },
    close: () => { s.destroy() },
  }
}

/** A child process `child` started. */
export type Child = InstanceType<NonNullable<typeof kids>['ChildProcess']>

/**
 * Starts `file` with `args` in a child process of this Node.js, its standard input as `stdin`
 * says and its output piped (`fero.spawn`, `spawn.1`). Under a world, and off Node, it throws.
 */
export const child = (file: string, args: readonly string[], stdin: 'pipe' | 'ignore'): Child => {
  if (world !== null) throw new Error('fero: no child process is started under a world')
  if (kids === null) throw new Error('fero: a child process needs Node.js')
  return kids.spawn(globalThis.process.execPath, [file, ...args], { stdio: [stdin, 'pipe', 'pipe'] })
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

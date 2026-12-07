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
// Sockets come here too, with the links that need them.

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

/** Milliseconds since 1970: the wall clock, or world time. */
export const now = (): number => (world !== null ? world.now() : Date.now())

/** A clock that never goes back, in milliseconds, for timers and deadlines: world time under a world. */
export const mono = (): number => (world !== null ? world.now() : performance.now())

/** `n` random bytes: the platform's, or the world's seeded ones. */
export const randomBytes = (n: number): Uint8Array => {
  const b = new Uint8Array(n)
  if (world !== null) world.fill(b)
  else crypto.getRandomValues(b)
  return b
}

/** Whether a name may be opened: every name when live, and only the ones it binds under a world. */
export const binds = (name: string): boolean => world === null || world.binds(name)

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
 * Seeded bytes for a world's runner and for tests: the same seed gives the same bytes on
 * every engine. It is sfc32, PractRand's small fast counter: its 128 bits of state are
 * filled from the seed's two 32-bit halves and warmed by 12 rounds.
 */
export const seeded = (seed: bigint): ((into: Uint8Array) => void) => {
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
  return (into: Uint8Array): void => {
    for (let i = 0; i < into.length; i += 4) {
      let w = next()
      for (let k = i; k < i + 4 && k < into.length; k++) { into[k] = w & 0xff; w >>>= 8 }
    }
  }
}

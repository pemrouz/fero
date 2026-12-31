// The server of an app's test world (spec/WORLD.md 5): the kernel alone in memory
// (crates/solo), a WebAssembly module, behind the two seams a live process has of its own. As an
// `Addon` it is what the line runs over (server/line.ts), and as a `Half` what a client dials
// (client/src/live.ts); so the shell, the main thread and the client above them are the ones that
// run live.
//
// The module answers a call at once and never calls back. So each call into it is followed by
// `moved()`, and the world then has `pump()` hand out what waits: a frame to its link's client,
// the main thread its wake.
import { existsSync, readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { randomBytes } from '../../client/src/world.ts'
import type { Ends, Half } from '../../client/src/live.ts'
import { moduleNamed } from '../config.ts'
import type { Addon } from '../line.ts'
import { TAKE_ROOM } from '../main.ts'

/** What is used of the platform's, which Node.js's types leave out. */
declare const WebAssembly: {
  readonly Module: new (bytes: Uint8Array) => object
  readonly Instance: new (module: object) => { readonly exports: unknown }
}

/** The module's exports (crates/wasm/src/solo.rs, whose head says what each does). */
interface Exports {
  readonly memory: { readonly buffer: ArrayBuffer }
  solo_in(len: number): number
  solo_out(): number
  solo_out_len(): number
  solo_begin(len: number, lo: number, hi: number, shuffle: number): void
  solo_end(): void
  solo_run(lo: number, hi: number): number
  solo_line(kind: number, len: number): number
  solo_woke(): number
  solo_dial(link: number): void
  solo_frame(link: number, len: number): void
  solo_hang_up(link: number): void
  solo_next(): number
  solo_loosen(): number
  solo_journal(): void
  panic_ptr(): number
  panic_len(): number
}

/** The module's file: the one a variable names, else the packed install's, else the repo's build. */
const moduleFile = (): string => {
  const named = moduleNamed()
  if (named !== undefined) return named
  const packed = fileURLToPath(new URL('../../native/world.wasm', import.meta.url))
  return existsSync(packed) ? packed : fileURLToPath(new URL('../../target/wasm32-unknown-unknown/solo/fero_sim.wasm', import.meta.url))
}

/** The project every server and client of a world is of. */
export const PROJECT = 'world'

/** The module, compiled once a process. */
let compiled: object | null = null
/** An instance a closed world left, for the next one: making one, and its memory, is most of a small world's cost. */
let spare: Exports | null = null
/** The take room, one for the process as the addon's is: one world at a time fills it. */
const room = new ArrayBuffer(TAKE_ROOM)

const TWO32 = 2 ** 32

export class Core {
  readonly #x: Exports
  /** The module failed once: it is of no more use, to this world or another. */
  #failed = false
  readonly #now: () => number
  readonly #moved: () => void
  readonly #shuffle: boolean
  /** The main thread's wake while a server runs, else null. */
  #wake: (() => void) | null = null
  readonly #links = new Map<number, Ends>()
  #link = 0

  /** `now`: the world's time. `moved` is told of every call that may leave something for `pump()`. `shuffle`: whether changes are held back. */
  constructor(now: () => number, moved: () => void, shuffle: boolean) {
    compiled ??= new WebAssembly.Module(readFileSync(moduleFile()))
    this.#x = spare ?? new WebAssembly.Instance(compiled).exports as Exports
    spare = null
    this.#now = now
    this.#moved = moved
    this.#shuffle = shuffle
  }

  /** One call into the module. A fault in it is said with the words it left, and spends the world. */
  #call<T>(f: (x: Exports) => T): T {
    try {
      return f(this.#x)
    } catch (e) {
      this.#failed = true
      const why = new TextDecoder().decode(this.#bytes(this.#x.panic_ptr(), this.#x.panic_len()))
      throw new Error(`fero: the test world's server failed: ${why === '' ? String(e) : why}`, { cause: e })
    }
  }

  /** The module's bytes, a view until its next call. */
  #bytes(at: number, len: number): Uint8Array { return new Uint8Array(this.#x.memory.buffer, at, len) }

  #put(bytes: Uint8Array): number {
    this.#bytes(this.#x.solo_in(bytes.length), bytes.length).set(bytes)
    return bytes.length
  }

  #out(): Uint8Array { return this.#bytes(this.#x.solo_out(), this.#x.solo_out_len()) }

  /** What the line runs over. */
  readonly addon: Addon = {
    start: (_settings, wake) => {
      // The life's bytes; the module's server takes any project's name, since each client here gives the same.
      const life = new Uint8Array([...randomBytes(16), ...new TextEncoder().encode(PROJECT)])
      const now = this.#now()
      this.#call((x) => { x.solo_begin(this.#put(life), now % TWO32, Math.floor(now / TWO32), Number(this.#shuffle)) })
      this.#wake = wake
      this.#moved()
    },
    step: (kind, input, buf) => {
      const n = this.#call((x) => x.solo_line(kind, this.#put(input)))
      if (buf !== null) buf.set(this.#out())
      this.#moved()
      return n
    },
    room: () => room,
    // An open waits for a disk or another server, and here is neither.
    why: () => null,
    stop: () => {
      this.#wake = null
      for (const link of [...this.#links.keys()]) this.#down(link)
    },
  }

  /** What a client dials: any address is the one server's. */
  readonly half: Half = {
    dial: (_address, ends) => {
      const link = ++this.#link
      this.#links.set(link, ends)
      this.#asked.push(link)
      this.#moved()
      return {
        write: (bytes) => {
          if (this.#wake === null || !this.#links.has(link)) return
          this.#call((x) => { x.solo_frame(link, this.#put(bytes)) })
          this.#moved()
        },
        close: () => {
          if (!this.#links.has(link)) return
          if (this.#wake !== null) this.#call((x) => { x.solo_hang_up(link) })
          this.#down(link)
        },
      }
    },
    // A test holds its own process.
    hold: () => () => {},
  }

  /** The dials not answered yet, and the links that went, each to be told so. */
  #asked: number[] = []
  #gone: Ends[] = []

  #down(link: number): void {
    const ends = this.#links.get(link)
    this.#links.delete(link)
    if (ends === undefined) return
    this.#gone.push(ends)
    this.#moved()
  }

  /** Hands out what waits: the links that went, the dials, the frames in order, then the main thread's wake. */
  pump(): void {
    for (const link of this.#asked.splice(0)) {
      const ends = this.#links.get(link)
      if (ends === undefined) continue
      // With no server up, a dial is refused, as a port no one listens on is.
      if (this.#wake === null) { this.#down(link); continue }
      this.#call((x) => { x.solo_dial(link) })
      ends.up()
    }
    for (const ends of this.#gone.splice(0)) ends.down()
    if (this.#wake === null) return
    for (let link: number; (link = this.#call((x) => x.solo_next())) !== 0;) {
      const frame = this.#out().slice()
      if (frame.length === 0) this.#down(link)
      else this.#links.get(link)?.data(frame)
    }
    if (this.#call((x) => x.solo_woke()) !== 0) this.#wake()
  }

  /** Hands out one lane's changes held back on their way to a client (`world.3`); false when none are. */
  loosen(): boolean {
    const link = this.#wake === null ? 0 : this.#call((x) => x.solo_loosen())
    if (link === 0) return false
    this.#links.get(link)?.data(this.#out().slice())
    this.#moved()
    return true
  }

  /** Moves the server's time to `until`, or to the first before it at which something waits for `pump()`; gives the time it reached. */
  run(until: number): number {
    if (this.#wake === null) return until
    return this.#call((x) => x.solo_run(until % TWO32, Math.floor(until / TWO32)))
  }

  /** The world is closed: its server and its rows go. */
  end(): void {
    if (this.#failed) return
    this.#call((x) => { x.solo_end() })
    spare = this.#x
  }

  /** The journal so far (SHAPES 6.3): what two runs of one seed are compared by. */
  journal(): Uint8Array {
    this.#call((x) => { x.solo_journal() })
    return this.#out().slice()
  }
}

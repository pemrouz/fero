// The app code a world server runs, one a life (server/DESIGN.md 2.10, as built at S5, "What
// the runner hands over"): at its start, each resource of its configuration by the product's
// open, `fero(name, { server: true })`, with `listen: false` on a world of one server (TEST-01's
// world); once, a name the world does not bind, which must be refused `unbound`; and with the
// TypeScript clients `#sessions` by the main thread's own open, the stand-in until S5b. With the
// readers' dial, at their due turn, a local reader of each group of the first resource, from 0
// on that group's first partition's slot, in log mode; each throws at its first batch, so the
// turn's fault boundary is met on seeds (J9).
import { fero, type ServerOpened } from '../server/open.ts'
import { type Main } from '../server/main.ts'
import { FeroError } from '../client/src/error.ts'
import { Writer } from '../client/src/codec/num.ts'
import { putSub, LOG, WHOLE } from '../client/src/codec/flow.ts'
import { slotOfText } from '../client/src/codec/slot.ts'
import { PARTS } from './wasm.ts'

/** A name no configuration binds: its open must be refused `unbound` (world.1, J10). */
export const UNBOUND = 'nowhere'

export class ServerApp {
  readonly at: number
  readonly #main: Main
  readonly #resources: readonly string[]
  readonly #solo: boolean
  readonly #sessions: boolean
  /** The opens made, by name: whether each resolved. */
  readonly #opens = new Map<string, boolean>()
  /** Names resolved since the runner last read them, for the `open` monitor. */
  #fresh: string[] = []
  /** Whether the unbound open was refused as it must be. */
  #unbound: 'waiting' | 'refused' = 'waiting'
  /** The first fault: an open refused, or resolved where it must not be. */
  fault: string | null = null
  /** Batches the life's readers took, and the throws they made. */
  batches = 0
  throws = 0

  constructor(at: number, main: Main, resources: readonly string[], solo: boolean, sessions: boolean) {
    this.at = at
    this.#main = main
    this.#resources = resources
    this.#solo = solo
    this.#sessions = sessions
  }

  /** The life's start: the opens. */
  start(): void {
    for (const name of this.#resources) this.#open(name)
    fero(UNBOUND, { server: true }).then(
      () => { this.fault ??= `monitor: world: server ${this.at}: ${UNBOUND}, which the world does not bind, opened` },
      (e: unknown) => {
        if (e instanceof FeroError && e.code === 'unbound') this.#unbound = 'refused'
        else this.fault ??= `monitor: world: server ${this.at}: ${UNBOUND} refused with ${e instanceof FeroError ? e.code : String(e)}, not unbound`
      })
    if (this.#sessions) this.#main.system('#sessions')
  }

  #open(name: string): void {
    this.#opens.set(name, false)
    const opts = this.#solo ? { server: true, listen: false } : { server: true }
    fero(name, opts).then((h) => {
      if ((h as ServerOpened).name !== name) this.fault ??= `monitor: open: server ${this.at}: ${name} resolved with a handle of ${(h as ServerOpened).name}`
      this.#opens.set(name, true)
      this.#fresh.push(name)
    }, (e: unknown) => {
      this.fault ??= `monitor: open: server ${this.at}: ${name} refused: ${e instanceof Error ? e.message : String(e)}`
    })
  }

  /** The names resolved since the last read. */
  resolved(): string[] {
    const r = this.#fresh
    this.#fresh = []
    return r
  }

  /** What still waits: an open not resolved, or the unbound open not refused. */
  waiting(): string | null {
    for (const [name, done] of this.#opens) if (!done) return `the open of ${name} never resolved`
    return this.#unbound === 'waiting' ? `the open of ${UNBOUND} was never refused` : null
  }

  /** A local reader on each group of `resource`, from 0 on its first partition's slot, in log mode (call 3). */
  readers(resource: Uint8Array): void {
    for (let group = 0; group < 2; group++) {
      const slot = PARTS.map((p) => slotOfText(p)).find((x) => (x >= 2048 ? 1 : 0) === group)
      if (slot === undefined) continue
      const w = new Writer(64)
      putSub(w, { sub: group + 1, resource, selector: WHOLE, mode: LOG, group, cursor: [{ slot, at: { epoch: 0, seq: 0 } }], key: null })
      let first = true
      this.#main.sub(w.copy(), {
        batch: () => {
          this.batches++
          if (!first) return
          first = false
          this.throws++
          throw new Error(`server ${this.at}'s reader of group ${group} throws at its first batch`)
        },
        end: () => {},
      })
    }
  }
}

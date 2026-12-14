// The app code a world client runs (server/DESIGN.md 2.1, as built at S4b, "The app"): the Rust
// scripted client's writes, made through the product client's API. At its first tick it opens
// each resource of its configuration, its hosts the servers' addresses from its own index on.
// Each tick before the heal, with a chance of 300 in 1,000, it makes a write: a resource and one
// of six partitions drawn, skipped when that row has a write not yet answered; a whole-row set
// of an integer below 1,000; with a version guard on one in five, the last version known of the
// row, or the one before on one in ten of those. Client 0 also connects to `orders` whole once
// its open resolves. Its draws come from a stream of its own, so they never move the client's
// own seeded bytes.
import { type Opened, open } from '../client/src/index.ts'
import { FeroError } from '../client/src/error.ts'
import { type Ack } from '../client/src/write.ts'
import { Writer } from '../client/src/codec/num.ts'
import { putSteps } from '../client/src/codec/change.ts'
import { putText } from '../client/src/codec/text.ts'
import { putPosition, readVersionText } from '../client/src/codec/version.ts'
import { seeded } from '../client/src/world.ts'
import { PARTS } from './wasm.ts'

/** A seeded draw of whole numbers. */
export class Draw {
  readonly #fill: (into: Uint8Array) => void
  readonly #b = new Uint8Array(4)
  constructor(seed: bigint) { this.#fill = seeded(seed) }
  /** A number from 0 below `n`. */
  below(n: number): number {
    this.#fill(this.#b)
    const b = this.#b
    return (((b[0] as number) | ((b[1] as number) << 8) | ((b[2] as number) << 16) | ((b[3] as number) << 24)) >>> 0) % n
  }
  /** True `perMille` times in 1,000. */
  chance(perMille: number): boolean { return this.below(1000) < perMille }
}

/** One write the app made, and what its handle told. */
interface Write {
  readonly resource: string
  readonly part: number
  readonly handle: { readonly settled: boolean }
  /** Its answer, once its handle's reaction ran: the version of a `done`, or the error's code. */
  answer: { done: true, version: string } | { done: false, code: string } | null
}

/** What a seed's writes came to, for the runner's counts. */
export interface Tally { writes: number, done: number, refused: number }

export class App {
  readonly #index: number
  readonly #hosts: string[]
  readonly #resources: readonly string[]
  readonly #draw: Draw
  readonly #opened = new Map<string, Opened>()
  /** Opens made whose promise has not settled. */
  #opening = 0
  #asked = false
  readonly #writes: Write[] = []
  /** Each row's versions known: the last and the one before. */
  readonly #known = new Map<string, { last: string, before: string | null }>()
  /** An open that failed, or an answer the app cannot read: the seed is red. */
  fault: string | null = null

  /** Client 0's connect to `orders`: none yet, made and its first call not yet come, or called. */
  #connect: 'none' | 'made' | 'called' = 'none'

  constructor(index: number, servers: readonly string[], resources: readonly string[], draw: Draw) {
    this.#index = index
    this.#hosts = servers.map((_, k) => servers[(index + k) % servers.length] as string)
    this.#resources = resources
    this.#draw = draw
  }

  /** Set by the runner: in the heal, no write of the seed is told done yet, so the app writes on (2.1, S4b's heal note). */
  writeInHeal = false

  /** Whether one of its writes was told `done`. */
  hasDone(): boolean {
    return this.#writes.some((x) => x.answer?.done === true)
  }

  /** The app's tick: its opens at the first, then a write drawn, none in the heal but while `writeInHeal`. */
  tick(healing: boolean): void {
    if (!this.#asked) {
      this.#asked = true
      for (const name of this.#resources) this.#open(name)
    }
    if ((healing && !this.writeInHeal) || !this.#draw.chance(300)) return
    const name = this.#resources[this.#draw.below(this.#resources.length)] as string
    const part = this.#draw.below(PARTS.length)
    const f = this.#opened.get(name)
    if (f === undefined || this.#writes.some((w) => w.resource === name && w.part === part && !w.handle.settled)) return
    const row = `${name}/${part}`
    let guard: string | null = null
    if (this.#draw.chance(200)) {
      const known = this.#known.get(row)
      guard = (this.#draw.chance(100) ? known?.before : known?.last) ?? null
    }
    const value = this.#draw.below(1000)
    const handle = f.set([PARTS[part]], value, guard === null ? undefined : { if: { version: guard } })
    const w: Write = { resource: name, part, handle, answer: null }
    this.#writes.push(w)
    handle.then((ack: Ack) => {
      if (ack.version === undefined) {
        this.fault ??= `a write to ${name} row ${PARTS[part]} told done with no version`
        return
      }
      w.answer = { done: true, version: ack.version }
      this.#see(row, ack.version)
    }, (e: unknown) => {
      if (!(e instanceof FeroError)) {
        this.fault ??= `a write to ${name} row ${PARTS[part]} failed with no FeroError: ${String(e)}`
        return
      }
      w.answer = { done: false, code: e.code }
      if (e.code === 'conflict' && e.current !== undefined) this.#see(row, e.current)
    })
  }

  #open(name: string): void {
    this.#opening++
    open(name, { hosts: this.#hosts }).then((f) => {
      this.#opening--
      this.#opened.set(name, f)
      if (this.#index === 0 && name === 'orders') {
        this.#connect = 'made'
        ;(f.data as { connect(fn: () => void): unknown }).connect(() => { this.#connect = 'called' })
      }
    }, (e: unknown) => {
      this.#opening--
      this.fault ??= `the open of ${name} failed: ${e instanceof Error ? e.message : String(e)}`
    })
  }

  #see(row: string, version: string): void {
    const k = this.#known.get(row)
    if (k?.last === version) return
    this.#known.set(row, { last: version, before: k?.last ?? null })
  }

  /**
   * Whether the last step may have left a reaction to run: an open, a write's answer, or a
   * connect's first call, which the client queues as a microtask once its picture is in.
   */
  started(): boolean {
    return this.#opening > 0 || this.#connect === 'made' || this.#writes.some((w) => w.answer === null && w.handle.settled)
  }

  /** Every open resolved and every write ended: none to wait for. */
  settled(): boolean { return this.#opening === 0 && this.#asked && this.#writes.every((w) => w.handle.settled) }

  /** What is still open, for a seed that does not settle. */
  unsettled(): string | null {
    if (this.#opening > 0) return `${this.#opening} open not resolved`
    const w = this.#writes.find((x) => !x.handle.settled)
    return w === undefined ? null : `a write to ${w.resource} row ${PARTS[w.part]} not answered`
  }

  /** The writes told `done`, in `full_acked`'s bytes: a name, a row key and a version each. Gives how many. */
  acked(w: Writer): number {
    let n = 0
    for (const x of this.#writes) {
      if (x.answer === null) throw new Error(`a write to ${x.resource} row ${PARTS[x.part]} ended and its answer was never read`)
      if (!x.answer.done) continue
      const v = readVersionText(x.answer.version)
      putText(w, x.resource)
      putSteps(w, [PARTS[x.part] as string])
      putPosition(w, v.epoch, v.seq)
      n++
    }
    return n
  }

  tally(t: Tally): void {
    for (const x of this.#writes) {
      t.writes++
      if (x.answer?.done === true) t.done++
      else t.refused++
    }
  }
}

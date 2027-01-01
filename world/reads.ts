// The reads of `reads` (spec/READS.md, "The world") and `shared-root`: each client's fresh reads, waits
// and links on a row, drawn from a stream of their own. A fresh read and a wait are the history's,
// which `fresh-read` and M-mono hold (monitor.ts). A pair is a callback's link and a loop's on one
// row of `totals`, ended together one of four ways and made again, often inside the linger; at the
// seed's end `loop-last` holds each pair left open to the log.
import { EventEmitter } from 'node:events'
import { FeroError } from '../client/src/error.ts'
import { slotOfText } from '../client/src/codec/slot.ts'
import { type App, type Draw } from './app.ts'
import { type History, type ReadOp } from './history.ts'
import { type Fold } from './log.ts'
import { insideFault } from './monitor.ts'
import { PARTS } from './wasm.ts'

/** How a pair ends: `disconnect()`, its signal, its `until`, or the end of its loop. */
export type EndBy = 'disconnect' | 'signal' | 'until' | 'loop'
const ENDS: readonly EndBy[] = ['disconnect', 'signal', 'until', 'loop']
/** The most fresh reads a client has out at once. */
const FRESH_MOST = 3
/** The resource the pairs are on: neither client's app holds a link on it. */
const LINKED = 'totals'
/** Before a link's first value. */
const NONE = Symbol('none')

interface Link { readonly closed: Promise<void>, disconnect(): void }
interface Lens {
  get(o: object): Promise<unknown>
  connect(fn: (value: unknown) => void, o: object): Link
  connect(o: object): Link & AsyncIterable<readonly [unknown, unknown]>
}

/** Two links on one row, ended together: what the callback was last given, and the loop's last turn's value. */
export interface Pair { readonly client: number, readonly row: string, readonly by: EndBy, called: unknown, turned: unknown, readonly end: () => void }

/** What the reads of a run did (reach.ts): fresh reads and waits by their answers, pairs by their ends, those made again inside a linger, and last turns held to the log. */
export const READS = { fresh: 0, 'fresh of no row': 0, 'waits met': 0, 'waits timed out': 0, disconnect: 0, signal: 0, until: 0, loop: 0, 'made again in a linger': 0, 'last turns': 0 }

/** A client's reads, drawn at its ticks. */
export class Reads {
  /** The pairs open now, one a row at most. */
  readonly pairs = new Map<string, Pair>()
  readonly counts = { ...READS }
  readonly #app: App
  readonly #client: number
  readonly #history: History
  readonly #draw: Draw
  readonly #linger: number
  #fresh = 0
  #wait = false
  /** The links of the pairs ended, each until it closes. */
  #closing = 0
  /** Each row's last pair's end, by tick. */
  readonly #ended = new Map<string, number>()

  constructor(app: App, client: number, history: History, draw: Draw, linger: number) {
    this.#app = app
    this.#client = client
    this.#history = history
    this.#draw = draw
    this.#linger = linger
  }

  /** Whether a read waits for its answer, or a loop for its turn: the runner then lets the client's promises run. */
  started(): boolean { return this.#fresh > 0 || this.#wait || this.#closing > 0 || this.pairs.size > 0 }

  /** What the heal still waits for: a read's answer, an ended link's close, or a pair's first values; null with none. */
  unsettled(): string | null {
    if (this.#fresh > 0) return `${this.#fresh} fresh reads not answered`
    if (this.#wait) return 'a get({ when }) not answered'
    if (this.#closing > 0) return `${this.#closing} links on ${LINKED} ended and not closed`
    for (const p of this.pairs.values()) if (p.called === NONE || p.turned === NONE) return `a link on ${LINKED} row ${p.row} with no ${p.called === NONE ? 'first call' : 'first turn'}`
    return null
  }

  /** A client tick before the heal: a fresh read, a wait, and a pair made or ended, each drawn. */
  tick(): void {
    const d = this.#draw
    if (d.chance(150) && this.#fresh < FRESH_MOST) this.#freshRead(d)
    if (d.chance(100) && !this.#wait) this.#when(d)
    if (d.chance(60)) this.#link(d, this.#history.at)
  }

  /** A read's lens and its entry in the history, its floor the place `fresh-read` or M-mono holds it to. */
  #read(d: Draw, fresh: boolean): { lens: Lens, op: ReadOp } | null {
    // A wait keeps its row live, so it is on `totals`, where the watch is told each end (`#over`).
    const resource = fresh && d.chance(500) ? 'orders' : LINKED
    const row = PARTS[d.below(PARTS.length)] as string
    const f = this.#app.handleOf(resource)
    if (f === undefined) return null
    const floor = fresh ? this.#history.told(resource, row) : this.#app.seen(resource, row)
    return { lens: (f.data as unknown as Record<string, Lens>)[row] as Lens, op: this.#history.invokeRead({ process: this.#client, resource, row, slot: slotOfText(row), floor, fresh }) }
  }

  #freshRead(d: Draw): void {
    const r = this.#read(d, true)
    if (r === null) return
    const { op } = r
    this.#fresh++
    r.lens.get({ fresh: true, version: true }).then((got) => {
      this.#fresh--
      const g = got as { value: unknown, version: string } | undefined
      this.counts[g === undefined ? 'fresh of no row' : 'fresh']++
      this.#history.answerRead(op, { ok: true, value: g?.value, ...(g === undefined ? {} : { version: g.version }) })
      if (g !== undefined) this.#app.saw(op.resource, op.row, g.version)
    }, (e: unknown) => {
      this.#fresh--
      this.#refused(op, e)
    })
  }

  /** `get({ when })` for one value in four, given up at a timeout of 20 to 219 ms. */
  #when(d: Draw): void {
    const k = d.below(4)
    const timeout = `${20 + d.below(200)}ms`
    const r = this.#read(d, false)
    if (r === null) return
    const test = (v: unknown): boolean => typeof v === 'number' && v % 4 === k
    this.#wait = true
    r.lens.get({ when: test, timeout }).then((value) => {
      this.#over(r.op)
      this.counts['waits met']++
      if (!test(value)) this.#app.fault ??= `monitor: when: client ${this.#client}: a get({ when }) of ${r.op.resource} row ${r.op.row} gave ${JSON.stringify(value)}, which its test refuses`
      this.#history.answerRead(r.op, { ok: true, value })
    }, (e: unknown) => {
      this.#over(r.op)
      if (e instanceof FeroError && e.code === 'aborted') this.counts['waits timed out']++
      this.#refused(r.op, e)
    })
  }

  /** The wait ended, and may have been the last to keep its row live: a pair on it now may be younger. The watch is told, as of a pair's end. */
  #over({ resource, row }: ReadOp): void {
    this.#wait = false
    this.#app.onEnd?.(resource, row)
  }

  #refused(op: ReadOp, e: unknown): void {
    const fe = e instanceof FeroError ? e : null
    this.#app.fault ??= insideFault(this.#client, { isFeroError: fe !== null, code: fe?.code, outcome: fe?.outcome, hint: fe?.hint, text: String(e) }, `a read of ${op.resource} row ${op.row}`)
    if (fe !== null) this.#history.answerRead(op, { ok: false, code: fe.code })
  }

  /** A row's pair ended, or made where it has none. */
  #link(d: Draw, tick: number): void {
    const row = PARTS[d.below(PARTS.length)] as string
    const by = ENDS[d.below(ENDS.length)] as EndBy
    const f = this.#app.handleOf(LINKED)
    const was = this.pairs.get(row)
    if (was !== undefined) {
      this.pairs.delete(row)
      this.#ended.set(row, tick)
      this.counts[was.by]++
      this.#closing += 2
      was.end()
      this.#app.onEnd?.(LINKED, row)
      return
    }
    if (f === undefined) return
    if (tick - (this.#ended.get(row) ?? -Infinity) < this.#linger) this.counts['made again in a linger']++
    const stop = new AbortController()
    const until = Object.assign(new EventEmitter(), { destroyed: false })
    const opts = by === 'signal' ? { signal: stop.signal } : by === 'until' ? { until } : {}
    const lens = (f.data as unknown as Record<string, Lens>)[row] as Lens
    const back = lens.connect((value) => { pair.called = value }, opts)
    const looped = lens.connect(opts)
    const loop = looped[Symbol.asyncIterator]()
    const end = (): void => {
      if (by === 'signal') stop.abort()
      else if (by === 'until') {
        until.destroyed = true
        until.emit('close')
      } else {
        back.disconnect()
        if (by === 'loop') void loop.return?.()
        else looped.disconnect()
      }
    }
    const pair: Pair = { client: this.#client, row, by, called: NONE, turned: NONE, end }
    this.pairs.set(row, pair)
    const what = `monitor: link-ends: client ${this.#client}: a link on ${LINKED} row ${row}, to end by its ${by},`
    const bad = (how: string) => (e: unknown): void => { this.#app.fault ??= `${what} ${how}: ${String(e)}` }
    // The app alone ends these, so each closes with no error, and only once its pair ended.
    const closed = (): void => {
      if (this.pairs.get(row) === pair) this.#app.fault ??= `${what} closed before its end`
      this.#closing--
    }
    back.closed.then(closed, bad('was closed'))
    looped.closed.then(closed, bad('was closed'))
    const turn = (): void => {
      loop.next().then((t) => {
        if (t.done === true) return
        pair.turned = t.value[0]
        turn()
      }, bad('threw in its loop'))
    }
    turn()
  }
}

/**
 * `loop-last`: each pair left open was last given, by its callback and by its loop's last turn, the row as
 * the log leaves it. Null, or the first that was not, in words: the heal waits on it, and at the end it is red.
 */
export const loopLast = (pairs: Iterable<Pair>, fold: Fold): string | null => {
  for (const p of pairs) {
    const want = JSON.stringify(fold.rows.get(p.row)?.at(-1)?.value)
    for (const [how, got] of [['callback', p.called], ['loop\'s last turn', p.turned]] as const) {
      if (JSON.stringify(got) !== want) return `loop-last: client ${p.client}: the ${how} on ${LINKED} row ${p.row} gave ${got === NONE ? 'nothing' : String(JSON.stringify(got))}, where the log leaves ${want}`
    }
  }
  return null
}

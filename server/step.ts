// A throwaway sketch (sketches/two-methods/FRAME.md), never shipped: form A, a method on a
// partition as a step. The handler reads the newest judged rows of its partition and its own
// writes. Its writes are kept back until it returns, then go down as one list with the versions
// of all it read. The kernel answers at once: taken, a clash (the handler runs again), or late.
// A handler that has not settled one macrotask after it began waits for something outside: the
// step is refused. Steps of one partition run one after the other when the dial says so.
import { type LensHost, isLens, lens } from '../client/src/lens.ts'
import { FeroError, UNKNOWN, codeNumber } from '../client/src/error.ts'
import { Ack, Handle, type Tally, encodeWrite, ended, keyAtIssue } from '../client/src/write.ts'
import type { Step } from '../client/src/codec/change.ts'
import { putSteps } from '../client/src/codec/change.ts'
import { Writer } from '../client/src/codec/num.ts'
import { slotOfStep } from '../client/src/codec/slot.ts'
import { type Parts, putPosition } from '../client/src/codec/version.ts'
import { type HandOutcome, putChange, putHandIn } from './hand.ts'
import { line } from './line.ts'
import { type Ctx, type Handler, type Place, THREW, UNENCODABLE, encode, reasonOf, text } from './run.ts'
import { type Dials, frozen, readPart, readRows, tally, valueAt, withAt } from './sketch.ts'
import { DEEP } from '../client/src/write.ts'

/** Writes numbered from here answer nothing by themselves. */
const QUIET = 2 ** 40
const TRIES = 8
const CONFLICT = 50
const STEP = 1
const CLASH = 2

interface Row { here: boolean, value: unknown }
type End = { ok: true, value: unknown } | { ok: false, error: unknown }

/** One call as a step. */
export class StepRun {
  readonly place: Place
  readonly #handler: Handler
  readonly #arg: unknown
  readonly #path: readonly Step[]
  readonly #dials: Dials
  readonly part: Step
  readonly #deep: boolean
  /** What its run now knows of its partition's rows, its own writes in them. */
  #rows = new Map<Step, Row>()
  #whole = false
  #checks: ((w: Writer) => void)[] = []
  #writes: Uint8Array[] = []
  /** Rises with each run of the handler, so an old run's lens writes nothing. */
  #run = 0
  #tries = 0
  #settled = true
  over = false
  readonly #next: () => void
  readonly #tally: Tally = { encodes: 0, frames: 0 }

  constructor(place: Place, handler: Handler, arg: unknown, path: readonly Step[], dials: Dials, next: () => void) {
    this.place = place
    this.#handler = handler
    this.#arg = arg
    this.#path = path
    this.#dials = dials
    this.part = path[0] as Step
    this.#deep = DEEP.has(place.name)
    this.#next = next
  }

  /** Whether its handler ever began. */
  get began(): boolean { return this.#run > 0 }

  /** Whether its handler began and has not settled. */
  get waits(): boolean { return !this.#settled && !this.over }

  /** Runs the handler, from the start each time. */
  go(): void {
    const run = ++this.#run
    this.#tries++
    tally.runs++
    this.#settled = false
    this.#rows.clear()
    this.#whole = false
    this.#checks = []
    this.#writes = []
    const host = this.#host(run)
    const ctx: Ctx = Object.freeze({ at: lens(host, this.#path.map(String)), data: lens(host, []), batch: () => { throw this.#no('batch()', 'Write each row: a step lands whole.') } })
    const settle = (end: End): void => { if (run === this.#run && !this.over) this.#settle(end) }
    let got: unknown
    try {
      got = this.#handler(this.#arg, ctx)
    } catch (error) {
      settle({ ok: false, error })
      return
    }
    if (got !== null && typeof got === 'object' && typeof (got as { then?: unknown }).then === 'function') {
      Promise.resolve(got).then((value) => settle({ ok: true, value }), (error) => settle({ ok: false, error }))
    } else settle({ ok: true, value: got })
  }

  /** One macrotask has passed and the handler has not settled: it waits for something outside. */
  stuck(): void {
    this.#run++
    tally.waited++
    this.#checks = []
    this.#writes = []
    this.#settle({ ok: false, error: this.#no('a wait for something outside', 'Do the outside work in a root method first, then call this one with its answer; or write what is wanted in a row and let an outbox worker do it.') })
  }

  lose(): void { this.over = true }

  #settle(end: End): void {
    this.#settled = true
    let o: HandOutcome
    if (end.ok) {
      const v = encode(end.value)
      o = typeof v === 'string' ? { kind: 'refused', code: UNENCODABLE, reason: text(`the return value: ${v}`) } : { kind: 'ended', value: v }
    } else {
      const code = end.error instanceof FeroError ? codeNumber(end.error.code) : -1
      o = { kind: 'refused', code: code > 0 && code !== THREW && code !== UNKNOWN ? code : THREW, reason: text(reasonOf(end.error)) }
    }
    // A refusal writes nothing, and is judged on what it read as an answer is.
    const verdict = this.#hand(o, o.kind === 'ended' ? this.#writes : [], this.#dials.check ? this.#checks : [])
    if (verdict === CLASH) {
      tally.clashes++
      if (this.#tries < TRIES) {
        if (this.#dials.reads === 'newest') this.go()
        else void this.place.nextTake().then(() => { if (!this.over) this.go() })
        return
      }
      tally.gaveUp++
      this.#hand({ kind: 'refused', code: CONFLICT, reason: text(`what it read changed ${TRIES} times`) }, [], [])
    }
    // Late: the group was lost, and the kernel answers for it.
    this.over = true
    this.#next()
  }

  #hand(o: HandOutcome, writes: readonly Uint8Array[], checks: readonly ((w: Writer) => void)[]): number {
    tally.steps++
    const p = this.place
    const c = new Writer(64)
    c.varint(checks.length)
    for (const put of checks) put(c)
    const h = new Writer(128)
    putHandIn(h, { resource: p.id, group: p.group as number, link: p.link, ask: p.ask }, o, writes.length)
    writes.forEach((b, i) => putChange(h, QUIET + i, b))
    const cb = c.copy(), hb = h.copy()
    const w = new Writer(cb.length + hb.length + 16)
    w.u32(0)
    w.u8(STEP)
    w.u8(0)
    w.u32(4 + cb.length + hb.length)
    w.u32(cb.length)
    w.raw(cb)
    w.raw(hb)
    return line().handIn(w.b, w.n)
  }

  /** A misuse an author must see: its words ride back as the call's reason. */
  #no(what: string, hint: string): Error { return new Error(`${what} in a step of ${this.place.name}. ${hint}`) }

  #key(id: Step): Step[] { return this.#deep ? [this.part, id] : [this.part] }

  /** Its row `id` as this run sees it. */
  #row(id: Step): Row {
    let row = this.#rows.get(id)
    if (row !== undefined) return row
    if (this.#whole) return { here: false, value: undefined }
    const key = this.#key(id)
    const [r] = readRows(this.place.number, [key], this.#dials.reads === 'newest')
    if (r === undefined) throw new Error('fero: a read gave no row')
    this.#sees(key, r.version)
    row = { here: r.here, value: r.value }
    this.#rows.set(id, row)
    return row
  }

  #sees(key: readonly Step[], v: Parts): void {
    this.#checks.push((w) => { w.u8(1); putSteps(w, key); putPosition(w, v.epoch, v.seq) })
  }

  /** The whole partition, its own writes in it. */
  #part(): unknown {
    if (!this.#whole) {
      const { moved, rows } = readPart(this.place.number, this.part, this.#dials.reads === 'newest')
      const slot = slotOfStep(this.part)
      this.#checks.push((w) => { w.u8(2); w.u16(slot); w.varint(moved) })
      for (const [id, r] of rows) if (!this.#rows.has(id)) this.#rows.set(id, { here: true, value: r.value })
      this.#whole = true
    }
    const out: Record<string, unknown> = {}
    for (const [id, r] of this.#rows) if (r.here) out[String(id)] = r.value
    return Object.freeze(out)
  }

  #host(run: number): LensHost {
    const name = this.place.name
    const mine = (steps: readonly unknown[]): void => {
      if (run !== this.#run || this.over || this.#settled) throw this.#no('a lens used after its step ended', 'Await everything before returning.')
      if (steps.length === 0 || String(steps[0]) !== String(this.part)) {
        throw this.#no(`reaching for ${steps.length === 0 ? 'the root' : String(steps[0])} while on ${String(this.part)}`, 'A step reads and writes only what it was called on.')
      }
    }
    return {
      name,
      get: (steps) => {
        mine(steps)
        if (this.#deep && steps.length === 1) return ended(name, true, this.#part())
        const depth = this.#deep ? 2 : 1
        const row = this.#row((this.#deep ? steps[1] : this.part) as Step)
        return ended(name, true, row.here ? valueAt(row.value, steps.slice(depth) as Step[]) : undefined)
      },
      write: (steps, verb, value, opts, assign) => {
        mine(steps)
        if (opts !== undefined) throw this.#no('an option on a write', 'Leave it out: a step lands only if nothing it read has changed.')
        if (typeof value === 'function' && !isLens(value)) throw this.#no('set(fn)', 'Read with get(), then set the value.')
        const gone = verb === 'remove'
        const key = keyAtIssue(name, steps, { type: gone ? 'remove' : 'update', value })
        if (key instanceof FeroError) throw key
        const body = encodeWrite(name, key, { type: gone ? 'remove' : 'update', rows: key.rows, path: key.path, at: null, value: gone ? undefined : value }, { kind: 'none' }, false, this.#tally)
        if (body instanceof FeroError) throw body
        const id = (this.#deep ? key.rows[1] : this.part) as Step
        const whole = key.path.length === 0
        const now = whole ? { here: !gone, value: gone ? undefined : frozen(structuredClone(value)) } : this.#row(id)
        if (!whole) {
          // A remove of a field of no row changes nothing.
          if (gone && !now.here) return assign ? undefined : ended(name, true, new Ack(key.text, undefined, false, null))
          this.#rows.set(id, { here: true, value: frozen(withAt(now.value, key.path, gone ? undefined : structuredClone(value), gone)) })
        } else this.#rows.set(id, now)
        this.#writes.push(body.bytes)
        return assign ? undefined : ended(name, true, new Ack(key.text, undefined, false, null))
      },
      call: (_s, method) => { throw this.#no(`a call of ${method}`, 'A step calls no other method: call it from a root method.') },
      connect: () => { throw this.#no('connect()', 'Read with get().') },
    }
  }
}

/** The steps of one life's main thread, in line by partition. */
export class Steps {
  readonly #lines = new Map<string, StepRun[]>()
  #lone = 0

  add(place: Place, handler: Handler, arg: unknown, path: readonly Step[], dials: Dials): StepRun {
    const k = dials.line ? `${place.name}\n${String(path[0])}` : `${++this.#lone}`
    const run: StepRun = new StepRun(place, handler, arg, path, dials, () => {
      const l = this.#lines.get(k)
      if (l === undefined) return
      l.shift()
      while (l[0]?.over === true) l.shift()
      if (l.length === 0) this.#lines.delete(k)
      // The next begins as this one's hand-in came back, in a microtask of its own.
      else queueMicrotask(() => { l[0]?.go() })
    })
    const l = this.#lines.get(k)
    if (l === undefined) this.#lines.set(k, [run])
    else l.push(run)
    tally.calls++
    return run
  }

  /** Begins the first of each line that has not begun: after a take. */
  begin(): void {
    for (const [k, l] of [...this.#lines]) {
      while (l[0]?.over === true) l.shift()
      if (l[0] === undefined) this.#lines.delete(k)
      else if (!l[0].began) l[0].go()
    }
  }

  /** One macrotask after the turn: a handler still running waits for something outside. */
  end(): boolean {
    let any = false
    for (const l of [...this.#lines.values()]) if (l[0]?.waits === true) { any = true; l[0].stuck() }
    return any
  }
}

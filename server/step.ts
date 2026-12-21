// A throwaway sketch (sketches/two-methods/FRAME.md), never shipped: form A, a method on a
// partition as a step. The handler reads the newest judged rows of its partition and its own
// writes. Its writes are kept back until it returns, then go down as one list with the versions
// of all it read. The kernel answers at once: taken, a clash (the handler runs again), or late.
// The steps of one turn share a round: each reads what the ones before it wrote, and all go down in
// one line call, each judged on its own, so one that clashes takes with it only those that read it.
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
import { type Dials, type RowRead, type Rows, frozen, holdPart, readNow, readSoon, tally, valueAt, withAt } from './sketch.ts'
import { DEEP } from '../client/src/write.ts'

/** Writes numbered from here answer nothing by themselves. */
const QUIET = 2 ** 40
const TRIES = 8
const CONFLICT = 50
const STEP = 1
/** A round's most steps, its longest time to gather them, and a turn's longest time in rounds, ms. */
const ROUND = 48, GATHER_MS = 2, TURN_MS = 8
const LATE = 2 ** 50

/** Where a row's value in a round came from: its version at the read, or a step of the round. */
type From = { v: Parts } | { by: number }
interface Row { readonly here: boolean, readonly value: unknown, readonly from: From | null }
interface Part { readonly moved: number, readonly rows: Map<Step, Row> }
type End = { ok: true, value: unknown } | { ok: false, error: unknown }

/** What the steps of one line call share. */
class Round {
  most = ROUND
  readonly at = performance.now()
  readonly rows = new Map<string, Row>()
  readonly parts = new Map<string, Part>()
  /** Each slot of a resource: how many steps of the round changed it, and the last. */
  readonly slots = new Map<string, { n: number, last: number }>()
  readonly list: { readonly run: StepRun, readonly bytes: Uint8Array }[] = []
}

/** One call as a step. */
export class StepRun {
  readonly place: Place
  readonly #handler: Handler
  readonly #arg: unknown
  readonly #path: readonly Step[]
  readonly dials: Dials
  readonly part: Step
  readonly #slot: number
  readonly #deep: boolean
  /** What its run now knows of its partition's rows, its own writes in them. */
  #rows = new Map<Step, Row>()
  #whole = false
  #checks: ((w: Writer) => void)[] = []
  #writes: Uint8Array[] = []
  #wrote = new Set<Step>()
  #round: Round | null = null
  /** Rises with each run of the handler, so an old run's lens writes nothing. */
  #run = 0
  tries = 0
  #settled = true
  readonly #done: (run: StepRun) => void
  readonly #tally: Tally = { encodes: 0, frames: 0 }

  constructor(place: Place, handler: Handler, arg: unknown, path: readonly Step[], dials: Dials, done: (run: StepRun) => void) {
    this.place = place
    this.#handler = handler
    this.#arg = arg
    this.#path = path
    this.dials = dials
    this.part = path[0] as Step
    this.#slot = slotOfStep(this.part)
    this.#deep = DEEP.has(place.name)
    this.#done = done
  }

  /** Runs the handler, from the start each time. */
  go(round: Round): void {
    const run = ++this.#run
    this.tries++
    tally.runs++
    this.#round = round
    this.#settled = false
    this.#rows.clear()
    this.#wrote.clear()
    this.#whole = false
    this.#checks = []
    this.#writes = []
    if (this.dials.hold > 0 && this.tries >= this.dials.hold) holdPart(this.place.number, this.part)
    const host = this.#host(run)
    const ctx: Ctx = Object.freeze({ at: lens(host, this.#path.map(String)), data: lens(host, []), batch: () => { throw this.#no('batch()', 'Write each row: a step lands whole.') } })
    const settle = (end: End): void => { if (run === this.#run && !this.#settled) this.#settle(end) }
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
    this.#wrote.clear()
    this.#settle({ ok: false, error: this.#no('a wait for something outside', 'Do the outside work in a root method first, then call this one with its answer; or write what is wanted in a row and let an outbox worker do it.') })
  }

  /** Its end goes in its round's line call, and what it wrote is there for the round's next steps. */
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
    const r = this.#round as Round
    // A refusal writes nothing, and is judged on what it read as an answer is.
    const takes = o.kind === 'ended'
    if (takes && this.#wrote.size > 0) {
      const by = r.list.length
      const known = r.parts.get(this.#partKey)
      for (const id of this.#wrote) {
        const now = this.#rows.get(id) as Row
        const row = { here: now.here, value: now.value, from: { by } }
        r.rows.set(this.#rowKey(id), row)
        known?.rows.set(id, row)
      }
      const s = r.slots.get(this.#slotKey) ?? { n: 0, last: 0 }
      r.slots.set(this.#slotKey, { n: s.n + 1, last: by })
    }
    r.list.push({ run: this, bytes: this.#bytes(o, takes ? this.#writes : [], this.dials.check ? this.#checks : []) })
    this.#done(this)
  }

  /** The refusal of a step that clashed too often. */
  gaveUp(): Uint8Array {
    tally.gaveUp++
    return this.#bytes({ kind: 'refused', code: CONFLICT, reason: text(`what it read changed ${TRIES} times`) }, [], [])
  }

  #bytes(o: HandOutcome, writes: readonly Uint8Array[], checks: readonly ((w: Writer) => void)[]): Uint8Array {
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
    return w.copy()
  }

  /** A misuse an author must see: its words ride back as the call's reason. */
  #no(what: string, hint: string): Error { return new Error(`${what} in a step of ${this.place.name}. ${hint}`) }

  get #partKey(): string { return `${this.place.number}\n${String(this.part)}` }
  get #slotKey(): string { return `${this.place.number}\n${this.#slot}` }
  #rowKey(id: Step): string { return `${this.place.number}\n${this.#deep ? String(this.part) : ''}\n${String(id)}` }
  #key(id: Step): Step[] { return this.#deep ? [this.part, id] : [id] }

  /** Its row `id` as this run or an earlier step of its round left it, if either knows it. */
  #known(id: Step): Row | undefined {
    const mine = this.#rows.get(id)
    if (mine !== undefined) return mine
    if (this.#whole) return { here: false, value: undefined, from: null }
    const row = (this.#round as Round).rows.get(this.#rowKey(id))
    return row === undefined ? undefined : this.#sees(id, row)
  }

  /** Notes that this run read `row`: its check, and its value from now on. */
  #sees(id: Step, row: Row): Row {
    const key = this.#key(id), from = row.from as From
    this.#checks.push('by' in from
      ? (w) => { w.u8(3); putSteps(w, key); w.varint(from.by) }
      : (w) => { w.u8(1); putSteps(w, key); putPosition(w, from.v.epoch, from.v.seq) })
    this.#rows.set(id, row)
    return row
  }

  /** Row `id` as a line read gave it, kept for the round; another run may have brought or made it meanwhile. */
  #brought(id: Step, got: RowRead): Row {
    const known = this.#known(id)
    if (known !== undefined) return known
    const row = { here: got.here, value: got.value, from: { v: got.version } }
    ;(this.#round as Round).rows.set(this.#rowKey(id), row)
    return this.#sees(id, row)
  }

  get #form(): 'end' | 'taken' { return this.dials.reads === 'newest' ? 'end' : 'taken' }

  /** Its row `id`, read at once if no one knows it: for a field write that no read came before. */
  #row(id: Step): Row {
    return this.#known(id) ?? this.#brought(id, readNow(this.place.number, this.#form, this.#key(id)) as RowRead)
  }

  /** The whole partition as the round knows it, its own writes in it, or undefined. */
  #part(): unknown {
    if (!this.#whole) {
      const r = this.#round as Round
      const part = r.parts.get(this.#partKey)
      if (part === undefined) return undefined
      const slot = this.#slot, moved = part.moved
      const { n, last } = r.slots.get(this.#slotKey) ?? { n: 0, last: 0 }
      this.#checks.push((w) => { w.u8(2); w.u16(slot); w.varint(moved); w.varint(n); w.varint(last) })
      for (const [id, x] of part.rows) if (!this.#rows.has(id)) this.#rows.set(id, x)
      this.#whole = true
    }
    const out: Record<string, unknown> = {}
    for (const [id, r] of this.#rows) if (r.here) out[String(id)] = r.value
    return Object.freeze(out)
  }

  /** The partition as a line read gave it, kept for the round. */
  #broughtPart(got: Rows): void {
    const r = this.#round as Round
    if (r.parts.has(this.#partKey)) return
    const rows = new Map<Step, Row>([...got.rows].map(([id, x]) => [id, { here: true, value: x.value, from: { v: x.version } }]))
    // What the round's steps wrote before this first read of the whole.
    const at = `${this.#partKey}\n`
    for (const [k, row] of r.rows) if (k.startsWith(at) && 'by' in (row.from as From)) rows.set(k.slice(at.length), row)
    r.parts.set(this.#partKey, { moved: got.moved, rows })
  }

  #host(run: number): LensHost {
    const name = this.place.name
    const mine = (steps: readonly unknown[]): void => {
      if (run !== this.#run || this.#settled) throw this.#no('a lens used after its step ended', 'Await everything before returning.')
      // A resource kept in one log: a step reaches every row there. Here, every row of its group.
      const near = this.dials.wide && !this.#deep && steps.length > 0 && this.place.groupOf(slotOfStep(String(steps[0]))) === this.place.group
      if (!near && (steps.length === 0 || String(steps[0]) !== String(this.part))) {
        throw this.#no(`reaching for ${steps.length === 0 ? 'the root' : String(steps[0])} while on ${String(this.part)}`, 'A step reads and writes only what it was called on.')
      }
    }
    return {
      name,
      get: (steps) => {
        mine(steps)
        const res = this.place.number
        if (this.#deep && steps.length === 1) {
          const now = this.#part()
          if (now !== undefined) return ended(name, true, now)
          const out = new Handle<unknown>(name)
          readSoon(res, this.dials.reads === 'newest' ? 'endPart' : 'takenPart', [this.part], (got) => {
            if (run !== this.#run) return
            this.#broughtPart(got as Rows)
            out.end(true, this.#part())
          })
          return out
        }
        const path = steps.slice(this.#deep ? 2 : 1) as Step[]
        const id = String(steps[this.#deep ? 1 : 0]) as Step
        const show = (row: Row): unknown => row.here ? valueAt(row.value, path) : undefined
        const row = this.#known(id)
        if (row !== undefined) return ended(name, true, show(row))
        const out = new Handle<unknown>(name)
        readSoon(res, this.#form, this.#key(id), (got) => { if (run === this.#run) out.end(true, show(this.#brought(id, got as RowRead))) })
        return out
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
        const id = String(key.rows[this.#deep ? 1 : 0]) as Step
        const ack = assign ? undefined : ended(name, true, new Ack(key.text, undefined, false, null))
        if (key.path.length === 0) this.#rows.set(id, { here: !gone, value: gone ? undefined : frozen(structuredClone(value)), from: null })
        else {
          const now = this.#row(id)
          // A remove of a field of no row changes nothing.
          if (gone && !now.here) return ack
          if (!now.here) throw this.#no(`a write to a field of ${String(id)}, a row that is not there`, 'Set the whole row first.')
          this.#rows.set(id, { here: true, value: frozen(withAt(now.value, key.path, gone ? undefined : structuredClone(value), gone)), from: null })
        }
        this.#writes.push(body.bytes)
        this.#wrote.add(id)
        return ack
      },
      call: (_s, method) => { throw this.#no(`a call of ${method}`, 'A step calls no other method: call it from a root method.') },
      connect: () => { throw this.#no('connect()', 'Read with get().') },
    }
  }
}

/** The steps of one life's main thread: in line by partition, and gathered in rounds. */
export class Steps {
  /** Asks for one more step of the main thread. */
  readonly #poke: () => void
  readonly #lines = new Map<string, StepRun[]>()
  readonly #keys = new WeakMap<StepRun, string>()
  readonly #busy = new Set<string>()
  readonly #active = new Set<StepRun>()
  #round: Round | null = null
  #lone = 0
  #starting = false
  #turn = 0

  constructor(poke: () => void) { this.#poke = poke }

  add(place: Place, handler: Handler, arg: unknown, path: readonly Step[], dials: Dials): void {
    const run = new StepRun(place, handler, arg, path, dials, (r) => { this.#settled(r) })
    const k = dials.line ? `${place.number}\n${String(path[0])}` : `${++this.#lone}`
    this.#keys.set(run, k)
    this.#wait(run, false)
    tally.calls++
  }

  #wait(run: StepRun, first: boolean): void {
    const k = this.#keys.get(run) as string
    const l = this.#lines.get(k)
    if (l === undefined) this.#lines.set(k, [run])
    else if (first) l.unshift(run)
    else l.push(run)
  }

  get #full(): boolean {
    const r = this.#round
    // A step that clashed goes again with fewer others, so what it read has less time to change.
    return r !== null && (r.list.length + this.#active.size >= r.most || performance.now() - r.at > GATHER_MS)
  }

  /** Begins what may begin: at a main thread's step, after its take. */
  begin(): void {
    this.#turn = performance.now()
    this.#start()
  }

  #start(): void {
    if (this.#starting) return
    this.#starting = true
    for (let again = true; again;) {
      again = false
      for (const [k, l] of [...this.#lines]) {
        if (this.#full) break
        if (this.#busy.has(k)) continue
        const run = l.shift()
        if (l.length === 0) this.#lines.delete(k)
        if (run === undefined) continue
        this.#busy.add(k)
        this.#active.add(run)
        this.#round ??= new Round()
        this.#round.most = Math.min(this.#round.most, Math.max(1, ROUND >> (2 * run.tries)))
        run.go(this.#round)
        again = true
      }
      // None runs, and the round can take no more or no more waits: it goes down.
      if (this.#active.size === 0 && this.#round !== null && (this.#full || this.#lines.size === 0)) {
        this.#flush()
        again = this.#lines.size > 0
        if (again && performance.now() - this.#turn > TURN_MS) {
          this.#poke()
          break
        }
      }
    }
    this.#starting = false
  }

  #settled(run: StepRun): void {
    this.#active.delete(run)
    this.#busy.delete(this.#keys.get(run) as string)
    this.#start()
  }

  #flush(): void {
    const r = this.#round as Round
    this.#round = null
    const missed = this.#hand(r.list.map((x) => x.bytes))
    if (missed === 0) return
    // Late: a group was lost, and the kernel answers for its calls.
    const again: StepRun[] = []
    const over: Uint8Array[] = []
    r.list.forEach(({ run }, i) => {
      if (Math.floor(missed / 2 ** i) % 2 === 0) return
      if (missed >= LATE && run.tries >= 2) return
      tally.clashes++
      if (run.tries >= TRIES) over.push(run.gaveUp())
      else again.push(run)
    })
    if (over.length > 0) this.#hand(over)
    // In their old order, before those that came after.
    for (const run of again.reverse()) {
      if (run.dials.reads === 'newest') this.#wait(run, true)
      else void run.place.nextTake().then(() => { this.#wait(run, true); this.begin() })
    }
  }

  #hand(list: readonly Uint8Array[]): number {
    const w = new Writer(list.reduce((n, b) => n + b.length, 0))
    for (const b of list) w.raw(b)
    tally.rounds++
    return line().handIn(w.b, w.n)
  }

  /** One macrotask after the main thread's step: a handler still running waits for something outside. */
  end(): boolean {
    const l = [...this.#active]
    for (const run of l) run.stuck()
    return l.length > 0
  }
}

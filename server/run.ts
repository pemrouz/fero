// A run (server/DESIGN.md 2.9, as built at S7, "In the main thread", S7a): one call's handler on
// this life's main thread, from its kind 2 item to its last hand-in.
//
// The handler is called in the turn as `handler(arg, ctx)`: `ctx.at` is a lens on the call's
// path, `ctx.data` the resource's root (`methods.2`). The run is the two lenses' host: `set`,
// `remove` and an assignment are its writes. Each write is checked and encoded at issue as a
// client's write is, takes the run's next number from 1, and waits for the step's end.
//
// The main thread cannot see an `await`, so at each step's end (`entries()`) a run hands down
// what it made: one hand-in of outcome 0 with its writes waiting, or, once the handler has
// settled, its end. A value ends in outcome 1; a FeroError of a code SHAPES 11.7 names but
// `threw` or `unknown`, or a value the codec cannot encode, in outcome 2 with no change, its
// writes waiting in an entry before it; any other throw, an `unknown` let through among them
// (V5-55), in outcome 2, `threw`, with the writes waiting, which stay (`methods.10`). A FeroError
// let through ends with the reason it carries, when it carries one, so a nested call's `threw`
// keeps its callee's reason one level up; else with its message. Each write's handle ends at its
// kind 9 item. A loss of the run's group ends the run: its writes waiting end `unknown` as never
// sent. A close of its resource also ends those handed in `unknown`, since no answer comes for them.
//
// Since S7b (2.9, as built at S7b) a run also makes own asks: a write to a row of the other
// group, every write of a root call's run, which has no group, and a method call through
// `ctx.at` or `ctx.data`. Each goes through the life's client on a stream of the run's own
// (`stream-numbers.15`), made at its first own ask, and its handle is the client's. A run whose
// handler has settled hands its end down only once each of its own asks has ended
// (`writer-judging.10`'s half here). A root call's end names group "none".
//
// Not built yet, each refused `bad-arg` where it is called: `get` and `connect` in a handler
// (the backing's).
import { isLens, lens, type LensHost } from '../client/src/lens.ts'
import { rule } from '../client/src/rule.ts'
import { DONE, FeroError, UNKNOWN, codeNumber, fromWire, refused } from '../client/src/error.ts'
import { Ack, Handle, type Tally, carriesOp, encodeWrite, ended, guardOf, keyAtIssue, optsOf } from '../client/src/write.ts'
import { opAtIssue } from '../client/src/op.ts'
import type { Change, Step } from '../client/src/codec/change.ts'
import type { AskBody } from '../client/src/codec/ask.ts'
import type { Answer } from '../client/src/codec/answer.ts'
import { Writer } from '../client/src/codec/num.ts'
import { putValue } from '../client/src/codec/value.ts'
import { slotOfStep } from '../client/src/codec/slot.ts'
import { versionText } from '../client/src/codec/version.ts'
import { type HandOutcome, putChange, putHandIn } from './hand.ts'
import type { Client, Resource } from '../client/src/client.ts'
import type { Stream } from '../client/src/session.ts'

/** SHAPES 11.7's codes a run's end names itself. */
const UNENCODABLE = 2
const NO_SUCH_METHOD = 22
const THREW = 56

/** What a handler is given beside its argument. */
export interface Ctx {
  /** The lens the call was made on. */
  readonly at: unknown
  /** The resource's root lens. */
  readonly data: unknown
}

/** A method's handler, as app code gives it in `methods`. */
export type Handler = (arg: unknown, ctx: Ctx) => unknown

/** Where a run's own asks go (S7b): the life's client, the run's resource there, and a new stream. */
export interface Own {
  readonly client: Client
  readonly resource: Resource
  /** A new stream the client numbers: 8 of the life's seeded bytes, bit 63 clear. */
  stream(): Stream
}

/** Where a run runs: its call, its resource and group, and the term its group's copy leads in. */
export interface Place {
  readonly link: number
  readonly ask: number
  readonly name: string
  readonly id: Uint8Array
  /** The call's group; null for a root call, which has none (S7b). */
  readonly group: number | null
  /** The term its group's copy leads in; 0 for a root call. */
  readonly term: number
  /** The group of a slot, by the layout kind 10 gave. */
  readonly groupOf: (slot: number) => number
  /** Where its own asks go; null when the shell gave the life no client. */
  readonly own: () => Own | null
}

/** Group "none"'s 16 bytes of resource id: a root call's end (SHAPES 10.2). */
const NO_RESOURCE = new Uint8Array(16)

/** A write the run made: its number in the run, its item encoded once, its handle and key. */
interface Made { readonly number: number, readonly body: AskBody, readonly handle: Handle<Ack>, readonly key: readonly string[] }

/** How a run ended: the handler's value or throw, or a refusal the main thread made. */
type End = { kind: 'value', value: unknown } | { kind: 'error', error: unknown } | { kind: 'refuse', code: number, reason: string }

/** A value's bytes, or why the codec cannot encode it. */
const encode = (v: unknown): Uint8Array | string => {
  try {
    const w = new Writer(64)
    putValue(w, v)
    return w.copy()
  } catch (e) {
    return e instanceof Error ? e.message : 'a value the codec cannot encode'
  }
}

/** A text's bytes, as SHAPES 4 holds it. */
const text = (s: string): Uint8Array => encode(s) as Uint8Array

/**
 * A throw's reason: the reason a FeroError carries, a nested call's callee's words as its answer
 * brought them (2.9, "A nested call's reason, kept one level up"); else an Error's message; else
 * the value as text.
 */
const reasonOf = (e: unknown): string => {
  if (e instanceof FeroError && typeof e.reason === 'string') return e.reason
  if (e instanceof Error) return e.message
  try {
    return String(e)
  } catch {
    return `(${typeof e})`
  }
}

export class Run {
  readonly place: Place
  #next = 1
  /** Writes made and not yet handed in, in order. */
  #waiting: Made[] = []
  /** Writes handed in and not yet answered, by their number. */
  readonly #sent = new Map<number, Made>()
  #end: End | null = null
  /** Whether its last entry has gone, or a loss or a close ended it: nothing more goes down. */
  #over = false
  readonly #tally: Tally = { encodes: 0, frames: 0 }
  /** Its own stream, made at its first own ask (S7b). */
  #stream: Stream | null = null
  /** Its own asks' handles not yet seen ended. */
  #asks: { readonly settled: boolean }[] = []

  constructor(place: Place) { this.place = place }

  /** Ends the run at once with `no-such-method`: its table holds no `method`. */
  static none(place: Place, method: string): Run {
    const r = new Run(place)
    r.#end = { kind: 'refuse', code: NO_SUCH_METHOD, reason: method }
    return r
  }

  /** Calls the handler, in the turn: a throw before its first `await` is the run's throw. */
  start(handler: Handler, arg: unknown, path: readonly Step[]): void {
    const host = this.#host()
    const root = lens(host, [])
    // Off, ctx.at is the root (J1).
    const at = rule('methods.2', () => lens(host, path.map(String)), root)
    const ctx: Ctx = Object.freeze({ at, data: root })
    let got: unknown
    try {
      got = handler(arg, ctx)
    } catch (e) {
      this.#end = { kind: 'error', error: e }
      return
    }
    const then = got !== null && (typeof got === 'object' || typeof got === 'function') ? (got as { then?: unknown }).then : undefined
    if (typeof then !== 'function') {
      this.#end = { kind: 'value', value: got }
      return
    }
    Promise.resolve(got).then(
      (value) => { this.#settle({ kind: 'value', value }) },
      (error) => { this.#settle({ kind: 'error', error }) },
    )
  }

  #settle(end: End): void {
    if (this.#end === null && !this.#over) this.#end = end
  }

  #host(): LensHost {
    const name = this.place.name
    const later = (what: string): FeroError =>
      refused('bad-arg', name, { detail: `${what} in a handler`, hint: `Leave ${what} out of the handler: it is not built there yet.` })
    return {
      name,
      write: (steps, verb, value, opts, assign) => {
        const made = this.#write(steps, verb === 'set' ? 'update' : 'remove', value, opts)
        if (made instanceof Handle) return assign ? undefined : made
        // A refusal at issue: an assignment throws it, a verb's handle ends with it.
        if (assign) throw made
        return ended<Ack>(name, false, made)
      },
      call: (steps, method, arg, opts) => this.#call(steps, method, arg, opts),
      get: () => ended(name, false, later('get()')),
      connect: () => { throw later('connect()') },
    }
  }

  /** Where its own asks go: the life's client and resource, and the run's own stream. */
  #ownWay(): { client: Client, resource: Resource, stream: Stream } | Error {
    const o = this.place.own()
    if (o === null) return new Error('fero: this server life has no client for a handler\'s own asks: its shell gave none')
    // Each run is a writer of its own (`stream-numbers.15`): its asks go in a stream of its own,
    // made at its first own ask. Off, in the life's session, the stream of the server's own code (J4).
    const stream = rule('stream-numbers.15', () => (this.#stream ??= o.stream()), o.client.session)
    return { client: o.client, resource: o.resource, stream }
  }

  /**
   * A method call from the handler, on a path or the root: an own ask (S7b). Its options are
   * checked as a client's: none is built yet, so any is refused `bad-arg` (client/src/call.ts).
   */
  #call(steps: readonly unknown[], method: string, arg: unknown, opts: unknown): Handle<unknown> {
    const name = this.place.name
    if (this.#over || this.#end !== null) {
      return ended(name, false, refused('unknown', name, { detail: 'a call after its run ended', hint: 'Make each call before the handler returns: this one never left.' }))
    }
    const way = this.#ownWay()
    if (way instanceof Error) return ended(name, false, way)
    const h = way.client.call(way.resource, steps, method, arg, opts, way.stream)
    if (h instanceof FeroError) return ended(name, false, h)
    this.#asks.push(h)
    return h
  }

  /** A write to a row outside the run's group: an own ask, checked and encoded once by the client (S7b). */
  #ownWrite(steps: readonly unknown[], type: 'update' | 'remove', value: unknown, opts: unknown): Handle<Ack> | Error {
    const way = this.#ownWay()
    if (way instanceof Error) return way
    const h = way.client.write(way.resource, steps, type, value, opts, { stream: way.stream })
    if (h instanceof Error) return h
    const handle = h as Handle<Ack>
    this.#asks.push(handle)
    return handle
  }

  /** One write, checked and encoded at issue as a client's (client/src/write.ts). */
  #write(steps: readonly unknown[], type: 'update' | 'remove', value: unknown, opts: unknown): Handle<Ack> | Error {
    const name = this.place.name
    if (this.#over || this.#end !== null) {
      return refused('unknown', name, { detail: 'a write after its run ended', hint: 'Make each write before the handler returns: this one never left.' })
    }
    const o = optsOf(name, opts)
    if (o instanceof FeroError) return o
    if (o.from !== undefined) return refused('bad-arg', name, { detail: 'a from in a handler', hint: 'Leave from out: only a running deriver\'s write carries it.' })
    const guard = guardOf(name, o.cond)
    if (guard instanceof FeroError) return guard
    if (type === 'update' && typeof value === 'function' && !isLens(value)) {
      return refused('bad-arg', name, { detail: 'set(fn)', hint: 'Set a value: set(fn) is not built yet.' })
    }
    // An op as the set's whole value, as a client's (client/src/op.ts): its operand is the change's value.
    const made = type === 'update' ? opAtIssue(name, value) : null
    if (made instanceof FeroError) return made
    const set = made === null ? value : made.operand
    const key = keyAtIssue(name, steps, { type, value: set })
    if (key instanceof FeroError) return key
    // A row of the run's own group goes down in a hand-in, in its slot leader's stream; any other
    // write is an own ask in the run's stream (`stream-numbers.12`, S7b). A root call's run has no
    // group, so every write of it is an own ask.
    const group = this.place.group
    if (group === null || this.place.groupOf(slotOfStep(key.rows[0] as Step)) !== group) return this.#ownWrite(steps, type, value, opts)
    const change: Change = { type, rows: key.rows, path: key.path, at: null, value: type === 'remove' ? undefined : set }
    const body = encodeWrite(name, key, change, guard, false, this.#tally, made?.op)
    if (body instanceof FeroError) return body
    const handle = new Handle<Ack>(name)
    this.#waiting.push({ number: this.#next++, body, handle, key: key.text })
    return handle
  }

  /**
   * This step's entries for call 1, each one whole hand-in, in order: none while the handler runs
   * with no write waiting, one of outcome 0 while it runs with some, and at its end one or two.
   */
  entries(): Uint8Array[] {
    if (this.#over) return []
    const end = this.#end
    this.#asks = this.#asks.filter((h) => !h.settled)
    // The end waits for each own ask to end (`writer-judging.10`'s half here, S7b); the writes
    // waiting go down meanwhile. Off, it goes at once (J3).
    const waits = end !== null && rule('writer-judging.10', () => this.#asks.length > 0, false)
    if (end === null || waits) return this.#waiting.length > 0 ? [this.#hand({ kind: 'goes' }, this.#take())] : []
    this.#over = true
    switch (end.kind) {
      case 'refuse': return this.#refuse(end.code, end.reason)
      case 'value': {
        const v = encode(end.value)
        if (typeof v === 'string') return this.#refuse(UNENCODABLE, `the return value: ${v}`)
        return [this.#hand({ kind: 'ended', value: v }, this.#take())]
      }
      case 'error': {
        const e = end.error
        const code = e instanceof FeroError ? codeNumber(e.code) : -1
        // An `unknown` let through, a write's or a nested call's, is no code of the call's own:
        // the call ran, so it ends `threw` as any other throw (V5-55). Off, it ends `unknown`.
        const own = code > 0 && code !== THREW && rule('methods.10', () => code !== UNKNOWN, true)
        if (own) return this.#refuse(code, reasonOf(e))
        // Any other throw: `threw`, with the writes made before it, which stay (`methods.10`).
        // Off, they are dropped, and their handles never end (J2).
        const keep = rule('methods.10', () => true, false)
        const writes = this.#take()
        return [this.#hand({ kind: 'refused', code: THREW, reason: text(reasonOf(e)) }, keep ? writes : [])]
      }
    }
  }

  /** An end of outcome 2 with no change: the writes waiting go first, in an entry of their own. */
  #refuse(code: number, reason: string): Uint8Array[] {
    const out: Uint8Array[] = []
    if (this.#waiting.length > 0) out.push(this.#hand({ kind: 'goes' }, this.#take()))
    out.push(this.#hand({ kind: 'refused', code, reason: text(reason) }, []))
    return out
  }

  #take(): Made[] {
    const w = this.#waiting
    this.#waiting = []
    return w
  }

  #hand(o: HandOutcome, writes: readonly Made[]): Uint8Array {
    const p = this.place
    const w = new Writer(64)
    // A root call's end names group "none": 18 zero bytes (SHAPES 10.2, E3).
    const head = p.group === null ? { resource: NO_RESOURCE, group: 0 } : { resource: p.id, group: p.group }
    putHandIn(w, { ...head, link: p.link, ask: p.ask }, o, writes.length)
    for (const m of writes) {
      putChange(w, m.number, m.body.bytes)
      this.#sent.set(m.number, m)
    }
    return w.copy()
  }

  /** A kind 9 item for write `number`: its handle ends. False when the run holds no such write. */
  answered(number: number, said: Answer): boolean {
    const m = this.#sent.get(number)
    if (m === undefined) return false
    this.#sent.delete(number)
    if (said.code === DONE) {
      const version = said.version === null ? undefined : versionText(said.version.epoch, said.version.seq)
      // An op's answer carries the number it made (field 10), handed in or not (spec/SURFACE.md 5.6 pick 8).
      m.handle.end(true, new Ack(m.key, version, said.skipped, null, carriesOp(m.body) ? said.result : null))
      return true
    }
    m.handle.end(false, fromWire(said.code, {
      outcome: said.code === UNKNOWN ? 'unknown' : 'refused', resource: this.place.name, key: m.key,
      ...(said.current === null ? {} : { current: versionText(said.current.epoch, said.current.seq) }),
      ...(said.reason === null ? {} : { reason: said.reason }),
    }))
    return true
  }

  /**
   * A loss of the run's group, or a close of its resource: nothing more goes down, and each write
   * waiting ends `unknown`, refused, since it never left. A write handed in waits for its kind 9.
   */
  lose(): void {
    if (this.#over) return
    this.#over = true
    for (const m of this.#take()) {
      m.handle.end(false, refused('unknown', this.place.name, { key: m.key, detail: 'the call\'s server lost its group before the write left', hint: 'Call again: this write never left.' }))
    }
  }

  /**
   * A close of the resource: lost, and each write handed in ends `unknown`, since its group goes
   * with the close and no kind 9 comes for it.
   */
  closed(): void {
    this.lose()
    for (const m of this.#sent.values()) {
      m.handle.end(false, fromWire(UNKNOWN, { outcome: 'unknown', resource: this.place.name, key: m.key, detail: 'the resource closed before its answer' }))
    }
    this.#sent.clear()
  }

  /** Whether nothing more is owed: its last entry gone, or lost, and every write handed in answered. */
  get done(): boolean { return this.#over && this.#sent.size === 0 }

  /** Whether the run's last entry has gone, or a loss ended it. */
  get over(): boolean { return this.#over }
}

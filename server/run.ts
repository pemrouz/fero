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
// (the backing's), and `touch` (spec/SURFACE.md 7.2 item 28).
import { isLens, lens, type LensHost } from '../client/src/lens.ts'
import { rule } from '../client/src/rule.ts'
import { DONE, FeroError, UNKNOWN, codeNumber, fromWire, refused } from '../client/src/error.ts'
import { Ack, Handle, ended } from '../client/src/handle.ts'
import { depthOf, keyAtIssue, stepOf } from '../client/src/key.ts'
import { type Tally, carriesOp, encodeWrite, guardOf, optsOf } from '../client/src/write.ts'
import { batchAtIssue } from '../client/src/batch.ts'
import { mergeAtIssue, opAtIssue, ttlOnMerge } from '../client/src/op.ts'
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

/**
 * The hint of a handler's room write on a room of its own group, refused until A9's step orders a
 * handler's writes (spec/SURFACE.md 5.9, item 4; 7.3 item 21, the owner's to reword).
 */
export const ROOM_OWN = 'Write this room from a client, or from a handler of another group: in a handler of its own group a room write is not built yet (A9 orders a handler\'s writes).'

/** What a handler is given beside its argument. */
export interface Ctx {
  /** The lens the call was made on. */
  readonly at: unknown
  /** The resource's root lens. */
  readonly data: unknown
  /** Several changes to one partition, all or none, as `f.batch` (spec/SURFACE.md 5.8 pick 11). */
  batch(writes: readonly unknown[], opts?: unknown): Handle<Ack[]>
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

/**
 * A write the run made: its number in the run, its item encoded once, its handle and key; or one
 * change of a batch, which has its batch (`whole`) and its place there in its handle's stead.
 */
type Made =
  | { readonly number: number, readonly body: AskBody, readonly handle: Handle<Ack>, readonly key: readonly string[], readonly whole: null }
  | { readonly number: number, readonly body: AskBody, readonly key: readonly string[], readonly whole: Whole, readonly at: number }

/**
 * A handler's batch of its own group's rows (spec/SURFACE.md 5.8 pick 11): its changes go down in
 * one hand-in of their own, taken whole. Its handle ends once each change is answered done, or at
 * the first answer that is not done: a refusal names its item, and the kernel answers no other
 * change of it then (pick 8); `unknown` names none, and the kernel may answer each change so.
 */
interface Whole { readonly handle: Handle<Ack[]>, readonly items: Made[], readonly acks: Ack[], left: number }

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
  /**
   * The other changes of a batch ended `unknown` in this step: an answer to one of them is taken
   * and ends nothing, until the step's end (`#wholeAnswered`).
   */
  readonly #absorb = new Set<number>()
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
    const ctx: Ctx = Object.freeze({ at, data: root, batch: (writes: readonly unknown[], opts?: unknown) => this.#batch(writes, opts) })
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
        // A room's verbs, on a lens of one step of a resource held at depth 2: an own ask, refused
        // on a room of the run's own group until A9 (`#room`; spec/SURFACE.md 5.9, the client's room
        // forms, item 4). An assignment is `bad-path`.
        if (!assign && steps.length === 1 && depthOf(name) === 2) return this.#room(steps, verb === 'set' ? 'update' : 'remove', value, opts)
        const made = this.#write(steps, verb === 'set' ? 'update' : 'remove', value, opts)
        if (made instanceof Handle) return assign ? undefined : made
        // A refusal at issue: an assignment throws it, a verb's handle ends with it.
        if (assign) throw made
        return ended<Ack>(name, false, made)
      },
      // A hand-in's cap is reckoned from its bytes, and a touch's record holds the row's value:
      // so not built in a handler yet (spec/SURFACE.md 7.2 item 28).
      touch: () => ended(name, false, later('touch()')),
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

  /**
   * A room write from the handler: checked and encoded once by the client's room path
   * (client/src/room.ts), an own ask on the run's stream. A hand-in carries no room write, since
   * its removes are known only once the judge reads the room; so a room of the run's own group,
   * whose rows' writes go down in the run's hand-in, could take it in another order than made,
   * and is refused `bad-arg` until A9's step orders a handler's writes. A room of the other group,
   * or any room in a root call's run, goes: the run's writes to its rows are own asks in the same
   * stream and slot, numbered in the order made (spec/SURFACE.md 5.9, the client's room forms,
   * item 4, as fixed at the step's review).
   */
  #room(steps: readonly unknown[], type: 'update' | 'remove', rows: unknown, opts: unknown): Handle<Ack> {
    const name = this.place.name
    if (this.#over || this.#end !== null) {
      return ended(name, false, refused('unknown', name, { detail: 'a write after its run ended', hint: 'Make each write before the handler returns: this one never left.' }))
    }
    const room = stepOf(steps[0])
    const group = this.place.group
    // A step the room path refuses (not text or a number) goes on to its refusal there.
    if (group !== null && (typeof room === 'string' || typeof room === 'number') && this.place.groupOf(slotOfStep(room)) === group) {
      return ended(name, false, refused('bad-arg', name, { key: [String(room)], detail: 'a room write in a handler of the room\'s own group', hint: ROOM_OWN }))
    }
    const way = this.#ownWay()
    if (way instanceof Error) return ended(name, false, way)
    const h = way.client.room(way.resource, steps, type, rows, opts, { stream: way.stream })
    if (h instanceof FeroError) return ended(name, false, h)
    this.#asks.push(h)
    return h
  }

  /** One write, checked and encoded at issue as a client's (client/src/write.ts). */
  #write(steps: readonly unknown[], type: 'update' | 'remove', value: unknown, opts: unknown): Handle<Ack> | Error {
    const name = this.place.name
    if (this.#over || this.#end !== null) {
      return refused('unknown', name, { detail: 'a write after its run ended', hint: 'Make each write before the handler returns: this one never left.' })
    }
    // A field write's ttl or while is field-ttl, as on a client (`field-records.2`; spec/SURFACE.md 5.8 pick 10).
    const o = optsOf(name, opts, steps.length > depthOf(name))
    if (o instanceof FeroError) return o
    if (o.from !== undefined) return refused('bad-arg', name, { detail: 'a from in a handler', hint: 'Leave from out: only a running deriver\'s write carries it.' })
    // A set's ttl, as a client's (spec/SURFACE.md 5.13 pick 12): a hand-in's change carries it.
    const ttl = o.ttl
    if (ttl !== undefined && type === 'remove') return refused('bad-arg', name, { detail: 'a ttl on a remove', hint: 'Leave ttl out of a remove: a ttl is a row\'s, given with its set.' })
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
    // A merge on a row's lens only, as a client's (spec/SURFACE.md 5.9, what changed, item 1).
    const merged = mergeAtIssue(name, made, key.path.length > 0, false)
    if (merged !== null) return merged
    const tied = ttlOnMerge(name, made, ttl, key.text)
    if (tied !== null) return tied
    // A row of the run's own group goes down in a hand-in, in its slot leader's stream; any other
    // write is an own ask in the run's stream (`stream-numbers.12`, S7b). A root call's run has no
    // group, so every write of it is an own ask.
    const group = this.place.group
    if (group === null || this.place.groupOf(slotOfStep(key.rows[0] as Step)) !== group) return this.#ownWrite(steps, type, value, opts)
    const change: Change = { type, rows: key.rows, path: key.path, at: null, value: type === 'remove' ? undefined : set }
    const body = encodeWrite(name, key, change, guard, false, this.#tally, made?.op, ttl)
    if (body instanceof FeroError) return body
    const handle = new Handle<Ack>(name)
    this.#waiting.push({ number: this.#next++, body, handle, key: key.text, whole: null })
    return handle
  }

  /**
   * A batch from the handler (spec/SURFACE.md 5.8 pick 11), checked at issue as a client's
   * (client/src/batch.ts). Rows of the run's own group go down in a hand-in of their own, taken
   * whole: each item a change with the run's next number, encoded as one write. A root call's
   * run, or rows of the other group, send the batch as an own ask, one ask of its items (pick 1).
   */
  #batch(writes: unknown, opts: unknown): Handle<Ack[]> {
    const name = this.place.name
    if (this.#over || this.#end !== null) {
      return ended(name, false, refused('unknown', name, { detail: 'a batch after its run ended', hint: 'Make each batch before the handler returns: this one never left.' }))
    }
    const b = batchAtIssue(name, writes, opts)
    if (b instanceof FeroError) return ended(name, false, b)
    const first = b.items[0]
    if (first === undefined) return ended(name, true, [])
    const group = this.place.group
    if (group === null || this.place.groupOf(slotOfStep(first.key.rows[0] as Step)) !== group) {
      const way = this.#ownWay()
      if (way instanceof Error) return ended(name, false, way)
      const h = way.client.batch(way.resource, writes, opts, { stream: way.stream })
      if (h instanceof FeroError) return ended(name, false, h)
      this.#asks.push(h)
      return h
    }
    const bodies: AskBody[] = []
    for (const i of b.items) {
      const body = encodeWrite(name, i.key, i.change, i.guard, false, this.#tally, i.op, i.ttl)
      if (body instanceof FeroError) return ended(name, false, body)
      bodies.push(body)
    }
    const whole: Whole = { handle: new Handle<Ack[]>(name), items: [], acks: [], left: b.items.length }
    b.items.forEach((i, at) => {
      const m: Made = { number: this.#next++, body: bodies[at] as AskBody, key: i.key.text, whole, at }
      whole.items.push(m)
      this.#waiting.push(m)
    })
    return whole.handle
  }

  /**
   * This step's entries for call 1, each one whole hand-in, in order: none while the handler runs
   * with no write waiting, one of outcome 0 while it runs with some, and at its end one or two.
   */
  entries(): Uint8Array[] {
    // The step's turn has ended, and with it every answer a batch ended `unknown` could still get.
    this.#absorb.clear()
    if (this.#over) return []
    const end = this.#end
    this.#asks = this.#asks.filter((h) => !h.settled)
    // The end waits for each own ask to end (`writer-judging.10`'s half here, S7b); the writes
    // waiting go down meanwhile. Off, it goes at once (J3).
    const waits = end !== null && rule('writer-judging.10', () => this.#asks.length > 0, false)
    // Each batch waiting goes in a hand-in of its own, after the writes made before it (pick 11):
    // `#wholes()` gives those hand-ins, and leaves waiting the writes after the last batch.
    if (end === null || waits) {
      const before = this.#wholes()
      return this.#waiting.length > 0 ? [...before, this.#hand({ kind: 'goes' }, this.#take())] : before
    }
    this.#over = true
    switch (end.kind) {
      case 'refuse': return [...this.#wholes(), ...this.#refuse(end.code, end.reason)]
      case 'value': {
        const v = encode(end.value)
        if (typeof v === 'string') return [...this.#wholes(), ...this.#refuse(UNENCODABLE, `the return value: ${v}`)]
        return [...this.#wholes(), this.#hand({ kind: 'ended', value: v }, this.#take())]
      }
      case 'error': {
        const e = end.error
        const code = e instanceof FeroError ? codeNumber(e.code) : -1
        // An `unknown` let through, a write's or a nested call's, is no code of the call's own:
        // the call ran, so it ends `threw` as any other throw (V5-55). Off, it ends `unknown`.
        const own = code > 0 && code !== THREW && rule('methods.10', () => code !== UNKNOWN, true)
        if (own) return [...this.#wholes(), ...this.#refuse(code, reasonOf(e))]
        // Any other throw: `threw`, with the writes made before it, which stay (`methods.10`).
        // Off, they are dropped, and their handles never end (J2).
        const keep = rule('methods.10', () => true, false)
        const before = keep ? this.#wholes() : []
        const writes = this.#take()
        return [...before, this.#hand({ kind: 'refused', code: THREW, reason: text(reasonOf(e)) }, keep ? writes : [])]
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

  /**
   * The writes waiting up to the last batch among them, as hand-ins in order: the plain writes
   * between batches each in one of outcome 0, each batch in one of its own, taken whole. The plain
   * writes after the last batch stay waiting, for the hand-in that goes after them.
   */
  #wholes(): Uint8Array[] {
    const w = this.#waiting
    let last = -1
    for (let i = 0; i < w.length; i++) if ((w[i] as Made).whole !== null) last = i
    if (last < 0) return []
    this.#waiting = w.slice(last + 1)
    const out: Uint8Array[] = []
    let from = 0
    for (let i = 1; i <= last + 1; i++) {
      const a = w[from] as Made
      if (i <= last && (w[i] as Made).whole === a.whole) continue
      const run = w.slice(from, i)
      // Off, a batch goes down as plain writes, each judged alone (`writer-judging.6`'s half here).
      out.push(this.#hand({ kind: 'goes' }, run, a.whole !== null && rule('writer-judging.6', () => true, false)))
      from = i
    }
    return out
  }

  #hand(o: HandOutcome, writes: readonly Made[], whole = false): Uint8Array {
    const p = this.place
    const w = new Writer(64)
    // A root call's end names group "none": 18 zero bytes (SHAPES 10.2, E3).
    const head = p.group === null ? { resource: NO_RESOURCE, group: 0 } : { resource: p.id, group: p.group }
    putHandIn(w, { ...head, link: p.link, ask: p.ask }, o, writes.length, whole)
    for (const m of writes) {
      putChange(w, m.number, m.body.bytes)
      this.#sent.set(m.number, m)
    }
    return w.copy()
  }

  /** A kind 9 item for write `number`: its handle ends. False when the run holds no such write. */
  answered(number: number, said: Answer): boolean {
    if (this.#absorb.delete(number)) return true
    const m = this.#sent.get(number)
    if (m === undefined) return false
    this.#sent.delete(number)
    if (m.whole !== null) {
      this.#wholeAnswered(m, said)
      return true
    }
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
   * A kind 9 item for one change of a batch taken whole (pick 8): done, its Ack waits for the
   * others'. Refused, the batch's handle ends with it, naming its item, and the run waits for no
   * other change of it, since the kernel answers only the refused one.
   *
   * `unknown` ends the handle with no key: the batch's fate is not known, and no one item is to
   * blame. The kernel answers EACH change of a batch it took `unknown` when it drops it, loses its
   * group, or finds the hand-in late (`writer-judging.11`, `stream-numbers.13`), but only the
   * refused change of one it put back whose refusal waited on a batch that went so, the first
   * change or another (`crates/kernel/tests/hand.rs`, B7). Each of those answers comes from one
   * step of the kernel, so in one gather and one turn (spec/SHELL.md 2.15, "a turn gathers at
   * most once"): the run takes the other changes' answers until the step's end, and owes none
   * after it.
   */
  #wholeAnswered(m: Made & { whole: Whole }, said: Answer): void {
    const w = m.whole
    if (said.code === DONE) {
      const version = said.version === null ? undefined : versionText(said.version.epoch, said.version.seq)
      w.acks[m.at] = new Ack(m.key, version, said.skipped, null, carriesOp(m.body) ? said.result : null)
      if (--w.left === 0) w.handle.end(true, w.acks)
      return
    }
    const unknown = said.code === UNKNOWN
    for (const x of w.items) {
      if (this.#sent.delete(x.number) && unknown) this.#absorb.add(x.number)
    }
    w.handle.end(false, fromWire(said.code, {
      outcome: unknown ? 'unknown' : 'refused', resource: this.place.name, ...(unknown ? {} : { key: m.key }),
      ...(said.current === null ? {} : { current: versionText(said.current.epoch, said.current.seq) }),
      ...(said.reason === null ? {} : { reason: said.reason }),
    }))
  }

  /**
   * A loss of the run's group, or a close of its resource: nothing more goes down, and each write
   * waiting ends `unknown`, refused, since it never left, a batch with no key. A write handed in
   * waits for its kind 9.
   */
  lose(): void {
    if (this.#over) return
    this.#over = true
    for (const m of this.#take()) {
      const detail = 'the call\'s server lost its group before the write left'
      if (m.whole === null) m.handle.end(false, refused('unknown', this.place.name, { key: m.key, detail, hint: 'Call again: this write never left.' }))
      else m.whole.handle.end(false, refused('unknown', this.place.name, { detail, hint: 'Call again: this batch never left.' }))
    }
  }

  /**
   * A close of the resource: lost, and each write handed in ends `unknown`, since its group goes
   * with the close and no kind 9 comes for it.
   */
  closed(): void {
    this.lose()
    for (const m of this.#sent.values()) {
      const detail = 'the resource closed before its answer'
      if (m.whole === null) m.handle.end(false, fromWire(UNKNOWN, { outcome: 'unknown', resource: this.place.name, key: m.key, detail }))
      else m.whole.handle.end(false, fromWire(UNKNOWN, { outcome: 'unknown', resource: this.place.name, detail }))
    }
    this.#sent.clear()
    this.#absorb.clear()
  }

  /**
   * Whether nothing more is owed: its last entry gone, or lost, every write handed in answered,
   * and no answer a batch ended `unknown` could still get in this step.
   */
  get done(): boolean { return this.#over && this.#sent.size === 0 && this.#absorb.size === 0 }

  /** Whether the run's last entry has gone, or a loss ended it. */
  get over(): boolean { return this.#over }
}

// A run (server/DESIGN.md 2.9): one call's handler on this life's main thread, from its kind 2 item
// to its last hand-in.
//
// The handler is called in the turn as `handler(arg, ctx)`: `ctx.at` is a lens on the call's
// path, `ctx.data` the resource's root (`methods.2`). The run is the two lenses' host: `set`,
// `remove` and an assignment are its writes. Each write is checked and encoded at issue as a
// client's write is, takes the run's next number from 1, and waits for the step's end.
//
// The main thread cannot see an `await`, so at each step's end (`entries()`) a run hands down
// what it made: one hand-in of outcome 0 with its writes waiting, or, once the handler has
// settled, its end. A value ends in outcome 1; a FeroError of a code SHAPES 11.7 names but
// `threw` or `unknown`, in outcome 2 with no change, its writes waiting in an entry before it; any
// other throw, an `unknown` let through among them (V5-55), and a value the codec cannot encode, in
// outcome 2, `threw`, with the writes waiting, which stay (`methods.10`). A FeroError
// let through ends with the reason it carries, when it carries one, so a nested call's `threw`
// keeps its callee's reason one level up; else with its message. Each write's handle ends at its
// kind 9 item. What the run makes after an await that left the step, a write or its end, pokes
// the shell for a step (spec/SHELL.md 2.8). A loss of the run's group ends the run: its writes waiting end `unknown` as never
// sent. A close of its resource also ends those handed in `unknown`, since no answer comes for them.
//
// A run also makes own asks (2.9): a write to a row of the other group, every write of a root
// call's run, which has no group, and a method call through `ctx.at` or `ctx.data`. Each goes
// through the life's client on a stream of the run's own (`stream-numbers.15`), made at its first
// own ask, and its handle is the client's. A run whose handler has settled hands its end down only
// once each of its own asks has ended (`writer-judging.10`'s half here). A root call's end names
// group "none".
//
// A run's `get()` is a read of this server's own copy (reads.ts; spec/METHODS.md picks 6 to 9),
// and its `set(fn)` is a client's own (client/src/setfn.ts) over that copy and the run's writes:
// the run's end waits for it as for an own ask. `ctx.signal` aborts once the handler has settled,
// or the run's group or resource went first (`methods.3`).
//
// Not built yet, each refused `bad-arg` where it is called: `connect`, `changes`, and `touch`
// (spec/SURFACE.md 7.2 item 28).
import { isFn, lens, type LensHost } from '../../client/src/lens.ts'
import { runSetFn, setFnAtIssue } from '../../client/src/setfn.ts'
import { type Printer } from '../../client/src/fault.ts'
import { type Stop, type Stopper, stopper } from '../../client/src/world.ts'
import { rule } from '../../client/src/rule.ts'
import { DONE, THREW, UNKNOWN, codeNumber } from '../../client/src/codec/code.ts'
import { FeroError, fromWire, refused } from '../../client/src/error.ts'
import { type Ack, Handle, ended } from '../../client/src/handle.ts'
import { type Unread, wordOf } from '../../client/src/unread.ts'
import { depthOf, stepOf } from '../../client/src/key.ts'
import { IN_HANDLER, type Tally, ackOf, encodeWrite, itemAtIssue, optsOf, refusalOf } from '../../client/src/write.ts'
import { batchAtIssue } from '../../client/src/batch.ts'
import type { Step } from '../../client/src/codec/change.ts'
import type { AskBody } from '../../client/src/codec/ask.ts'
import type { Answer } from '../../client/src/codec/answer.ts'
import { Writer } from '../../client/src/codec/num.ts'
import { putValue } from '../../client/src/codec/value.ts'
import { slotOfStep } from '../../client/src/codec/slot.ts'
import { idText } from '../../client/src/id.ts'
import { type Asker, type Copy, type Life } from './reads.ts'
import { type Given } from './given.ts'
import { type HandOutcome, putChange, putHandIn } from './hand.ts'
import { PLACES_MOST, type SlotAt } from '../../client/src/codec/cursor.ts'
import { Positions } from '../../client/src/positions.ts'
import type { Client } from '../../client/src/client.ts'
import type { Resource } from '../../client/src/opens.ts'
import type { Stream } from '../../client/src/stream.ts'

/**
 * The hint of a handler's room write on a room of its own group, refused while nothing orders a
 * handler's writes (spec/SURFACE.md 5.9, the client's room forms, item 4; 7.3 item 21, the owner's
 * to reword).
 */
export const ROOM_OWN = 'Write this room from a client, or from a handler of another group: in a handler of its own group a room write is not built yet.'

/** What a handler is given beside its argument. */
export interface Ctx {
  /** The lens the call was made on. */
  readonly at: unknown
  /** The resource's root lens. */
  readonly data: unknown
  /** Several changes to one partition, all or none, as `f.batch` (spec/SURFACE.md 5.8 pick 11). */
  batch(writes: readonly unknown[], opts?: unknown): Handle<Ack[]>
  /** Aborts once the handler has ended, or the call can no more be answered from here (`methods.3`). */
  readonly signal: Stop
  /** The clock, in milliseconds since 1970: read at the first ask, and the same until the handler next waits. */
  now(): number
  /** A new id at each call, as text to use as a row's key: ids sort by the millisecond they were made in. */
  id(): string
}

/** A method's handler, as app code gives it in `methods` (methods.ts). */
export type Handler = (arg: unknown, ctx: Ctx) => unknown

/** Where a run's own asks go: the life's client, the run's resource there, and a new stream. */
export interface Own {
  readonly client: Client
  readonly resource: Resource
  /** A new stream the client numbers, by the id the run is given. */
  stream(): Stream
}

/** Where a run runs: its call, its resource and group, and the term its group's copy leads in. */
export interface Place {
  readonly link: number
  readonly ask: number
  readonly name: string
  readonly id: Uint8Array
  /** The call's group; null for a root call, which has none. */
  readonly group: number | null
  /** The term its group's copy leads in; 0 for a root call. */
  readonly term: number
  /** The group of a slot, by the layout kind 10 gave. */
  readonly groupOf: (slot: number) => number
  /** Where its own asks go; null when the shell gave the life no client. */
  readonly own: () => Own | null
  /** This server's copy of the resource, which its reads are answered from; null once the resource closed. */
  readonly copy: () => Copy | null
  /** The clock, the ids and the stream it is given, each noted (given.ts). */
  readonly given: Given
  /** Where app code's throws go that nothing else hears. */
  readonly print: Printer
  /** Where what its handler asked and never read is said (`error-shape.2`). */
  readonly unread: Unread
  /**
   * Told when the run makes a write or a batch, or its end settles: the live shell steps soon if no
   * step runs, else it waits for the next wake (spec/SHELL.md 2.8). None in a world or a replay,
   * whose runner steps.
   */
  readonly poke?: () => void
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

/**
 * A reason's bytes, always a value: a kernel stops on a hand-in it cannot read. Half a character,
 * as a cut text ends in, has no bytes, so U+FFFD stands for it; a message app code set to what
 * has no form is empty.
 */
const text = (s: unknown): Uint8Array => {
  const b = encode(typeof s === 'string' ? s.replace(/\p{Surrogate}/gu, '\ufffd') : s)
  return typeof b === 'string' ? encode('') as Uint8Array : b
}

/**
 * A throw's reason: the reason a FeroError carries, a nested call's callee's words as its answer
 * brought them (2.9, "A nested call's reason, kept one level up"); else an Error's message; else
 * the value as text. Reading it may run app code, which may throw.
 */
const reasonOf = (e: unknown): string => {
  try {
    if (e instanceof FeroError && typeof e.reason === 'string') return e.reason
    return e instanceof Error ? e.message : String(e)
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
  /** Its own stream, made at its first own ask, and the client it is one of. */
  #stream: Stream | null = null
  #client: Client | null = null
  /** The time given since the handler last waited. */
  #now: number | null = null
  /** Its own asks' handles not yet seen ended. */
  #asks: { readonly settled: boolean }[] = []
  /**
   * Where its own asks wrote, by their answers (spec/METHODS.md pick 20): null before the first, and
   * whether one may have written more than its answer said; and how many of its nested calls did.
   */
  #wrote: Positions | null = null
  #more = false
  #dark = 0
  /** Its `ctx.signal`, made when the handler first reads it. */
  #stopper: Stopper | null = null
  /** The run as its reads know it. */
  readonly #asker: Asker
  /** What a read of the handler's own waits no longer than, and one of its `set(fn)`s. */
  readonly #handler: Life = { over: () => this.#over || this.#end !== null, waits: new Set() }
  readonly #whole: Life = { over: () => this.#over, waits: new Set() }

  constructor(place: Place) {
    this.place = place
    this.#asker = { called: () => this.#dark, held: 0, reads: 0, given: place.given }
  }

  /** Ends the run at once with `code`, its handler never called: no such `method`, or one not called there. */
  deny(code: number, method: string): void { this.#end = { kind: 'refuse', code, reason: method } }

  /** Calls the handler, in the turn: a throw before its first `await` is the run's throw. */
  start(handler: Handler, arg: unknown, path: readonly Step[]): void {
    const host = this.#host()
    const root = lens(host, [])
    // Off, ctx.at is the root (J1).
    const at = rule('methods.2', () => lens(host, path.map(String)), root)
    const signal = (): Stop => this.#signal()
    const ctx: Ctx = Object.freeze({
      at, data: root,
      batch: (writes: readonly unknown[], opts?: unknown) => this.#given(this.#batch(writes, opts), 'batch', []),
      get signal() { return signal() },
      now: () => this.#clock(),
      id: () => idText(this.place.given.id()),
    })
    let got: unknown
    let then: unknown
    try {
      got = handler(arg, ctx)
      // Reading `then` may run app code too: a throw there is the run's (`fault.1`).
      then = got !== null && (typeof got === 'object' || typeof got === 'function') ? (got as { then?: unknown }).then : undefined
    } catch (e) {
      this.#settle({ kind: 'error', error: e })
      return
    }
    if (typeof then !== 'function') {
      this.#settle({ kind: 'value', value: got })
      return
    }
    Promise.resolve(got).then(
      (value) => { this.#settle({ kind: 'value', value }) },
      (error) => { this.#settle({ kind: 'error', error }) },
    )
  }

  #settle(end: End): void {
    if (this.#end !== null || this.#over) return
    this.#end = end
    this.#finish(this.#handler)
    this.place.poke?.()
  }

  #host(): LensHost {
    const name = this.place.name
    const later = (what: string): FeroError =>
      refused('bad-arg', name, { detail: `${what} in a handler`, hint: `Leave ${what} out of the handler: it is not built there yet.` })
    return {
      name,
      // `every`: line.2's not-held is not a server's refusal, since a server serves the resource,
      // though it may host some of its groups only and so not hold every row (READS.md pick 18).
      every: true,
      write: (steps, verb, value, opts, assign) => {
        // A room's verbs, on a lens of one step of a resource held at depth 2: an own ask, refused
        // on a room of the run's own group (`#room`; spec/SURFACE.md 5.9, the client's room
        // forms, item 4). An assignment is `bad-path`.
        const room = !assign && steps.length === 1 && depthOf(name) === 2
        const type = verb === 'set' ? 'update' : 'remove'
        const made = room ? this.#room(steps, type, value, opts)
          : type === 'update' && isFn(value) ? this.#setFn(steps, value, opts) : this.#write(steps, type, value, opts)
        // A refusal at issue: an assignment throws it, a verb's handle ends with it.
        if (assign && made instanceof Error) throw made
        return this.#given(made, verb, steps, assign)
      },
      // A hand-in's cap is reckoned from its bytes, and a touch's record holds the row's value:
      // so not built in a handler yet (spec/SURFACE.md 7.2 item 28).
      touch: (steps) => this.#given<Ack>(later('touch()'), 'touch', steps),
      call: (steps, method, arg, opts) => this.#given(this.#call(steps, method, arg, opts), wordOf(method), steps),
      get: (steps, args) => this.#get(steps, args, this.#handler),
      connect: () => { throw later('connect()') },
      changes: () => { throw later('changes()') },
    }
  }

  /** What the handler's issue gave, as its handle, said once it fails unread (`error-shape.2`). */
  #given<T>(r: Handle<T> | Error, verb: string, steps: readonly unknown[], assigned = false): Handle<T> {
    return this.place.unread.given(r, this.place.name, verb, steps, assigned)
  }

  /** `get()` at `steps`, or of every row on the root: this server's own copy (reads.ts). */
  #get(steps: readonly unknown[], args: readonly unknown[], life: Life): Promise<unknown> {
    const copy = this.place.copy()
    if (copy === null) return Promise.reject(refused('closed', this.place.name, { detail: 'get() in a handler, after its resource closed' }))
    return copy.get(this.#asker, life, steps, args)
  }

  /** Its own stream, which tells it where each ask on it wrote. */
  #told(stream: Stream): Stream {
    const wrote = this.#wrote = new Positions()
    stream.onWrote = (places, call) => {
      if (places !== null) return wrote.seeAll(places)
      this.#more = true
      if (call) this.#dark++
    }
    return stream
  }

  /** The places its end brings: null when its own asks wrote nothing, none for more than it can name. */
  #places(): readonly SlotAt[] | null {
    const at = this.#wrote?.all() ?? []
    return this.#more || at.length > PLACES_MOST ? [] : at.length > 0 ? at : null
  }

  /** `ctx.signal`: made at its first read, so a handler that never asks pays nothing, and aborted once at the handler's end. */
  #signal(): Stop {
    if (this.#stopper !== null) return this.#stopper.signal
    const s = this.#stopper = stopper()
    const pull = (): void => {
      s.abort(refused('aborted', this.place.name, { detail: 'ctx.signal: the handler ended, or its server lost the row or closed the resource', hint: 'Stop what the handler began: its call has its answer, or gets none from here.' }))
    }
    // Off, it never aborts.
    if (rule('methods.3', () => true, false)) {
      if (this.#handler.over()) pull()
      else this.#handler.waits.add(pull)
    }
    return s.signal
  }

  /** `ctx.now()`. A handler that waited goes on in a later microtask, past the one that forgets the time here. */
  #clock(): number {
    if (this.#now === null) {
      this.#now = this.place.given.now()
      queueMicrotask(() => { this.#now = null })
    }
    return this.#now
  }

  /** An end, the handler's or the run's: a read that waits no longer than it ends too. */
  #finish(life: Life): void { for (const end of [...life.waits]) end() }

  /** The refusal of a `what` made after the run ended, which never leaves; null while it runs. */
  #late(what: 'call' | 'write' | 'batch'): FeroError | null {
    if (!this.#over && this.#end === null) return null
    return refused('unknown', this.place.name, { detail: `a ${what} after its run ended`, hint: `Make each ${what} before the handler returns: this one never left.` })
  }

  /**
   * An own ask: `issue` sends it through the life's client on the run's stream. The run's end
   * waits for its handle.
   */
  #ownAsk<T>(issue: (client: Client, resource: Resource, stream: Stream) => Handle<T> | FeroError): Handle<T> | Error {
    const o = this.place.own()
    if (o === null) return new Error('fero: this server life has no client for a handler\'s own asks: its shell gave none')
    // Each run is a writer of its own (`stream-numbers.15`): its asks go in a stream of its own,
    // made at its first own ask. Off, in the life's session, the stream of the server's own code (J4).
    const stream = rule('stream-numbers.15', () => (this.#stream ??= this.#told(o.stream())), o.client.session)
    this.#client = o.client
    const h = issue(o.client, o.resource, stream)
    if (h instanceof Handle) this.#asks.push(h)
    return h
  }

  /**
   * A method call from the handler, on a path or the root: an own ask. Its options are checked as a
   * client's: none is built yet, so any is refused `bad-arg` (client/src/call.ts).
   */
  #call(steps: readonly unknown[], method: unknown, arg: unknown, opts: unknown): Handle<unknown> | Error {
    return this.#late('call') ?? this.#ownAsk((c, res, stream) => c.call(res, steps, method, arg, opts, stream))
  }

  /**
   * Whether partition `step` is outside the run's group, so a write there is an own ask. A root
   * call's run has no group: every write of it is one. A step that names no partition is not:
   * the checks at issue refuse it.
   */
  #outside(step: unknown): boolean {
    const group = this.place.group
    const s = stepOf(step)
    return group === null || ((typeof s === 'string' || typeof s === 'number') && this.place.groupOf(slotOfStep(s)) !== group)
  }

  /**
   * A room write from the handler: checked and encoded once by the client's room path
   * (client/src/room.ts), an own ask on the run's stream. A hand-in carries no room write, since
   * its removes are known only once the judge reads the room; so a room of the run's own group,
   * whose rows' writes go down in the run's hand-in, could take it in another order than made,
   * and is refused `bad-arg` while nothing orders a handler's writes. A room of the other group,
   * or any room in a root call's run, goes: the run's writes to its rows are own asks in the same
   * stream and slot, numbered in the order made (spec/SURFACE.md 5.9, the client's room forms,
   * item 4).
   */
  #room(steps: readonly unknown[], type: 'update' | 'remove', rows: unknown, opts: unknown): Handle<Ack> | Error {
    const name = this.place.name
    const late = this.#late('write')
    if (late !== null) return late
    // A step the room path refuses (not text or a number) goes on to its refusal there.
    const room = stepOf(steps[0])
    if ((typeof room === 'string' || typeof room === 'number') && !this.#outside(room)) {
      return refused('bad-arg', name, { key: [String(room)], detail: 'a room write in a handler of the room\'s own group', hint: ROOM_OWN })
    }
    return this.#ownAsk((c, res, stream) => c.room(res, steps, type, rows, opts, stream))
  }

  /**
   * `set(fn)` from the handler: a client's own (client/src/setfn.ts), over this server's copy, each
   * of its writes one of the run's. The run's end waits for it, as for an own ask, so one the
   * handler never awaited lands before the call is answered.
   */
  #setFn(steps: readonly unknown[], fn: (now: unknown) => unknown, opts: unknown): Handle<unknown> | Error {
    const name = this.place.name
    const late = this.#late('write')
    if (late !== null) return late
    const key = setFnAtIssue(name, steps, opts)
    if (key instanceof FeroError) return key
    const at = [...key.rows, ...key.path]
    const handle = new Handle<unknown>(name)
    this.#asks.push(handle)
    runSetFn(name, key.text, key.path.length > 0, fn, {
      read: () => this.#get(at, [{ version: true }], this.#whole),
      // The read itself waits until this copy holds the refusal's `current` (reads.ts).
      wait: () => false,
      write: (value, cond, told) => {
        const h = this.#write(at, 'update', value, { if: cond }, true)
        if (h instanceof Error) return h
        void h.then((ack) => { told(true, ack) }, (e: unknown) => { told(false, e) })
        return null
      },
      over: () => {},
      print: (where, e) => { this.place.print(where, e) },
    }, handle)
    return handle
  }

  /**
   * One write, checked and encoded at issue as a client's, in the same order (client DESIGN 2.3).
   * `owed` is a `set(fn)`'s, which the run's end waits for, so it may come after the handler's.
   */
  #write(steps: readonly unknown[], type: 'update' | 'remove', value: unknown, opts: unknown, owed = false): Handle<Ack> | Error {
    const name = this.place.name
    const late = owed && !this.#over ? null : this.#late('write')
    if (late !== null) return late
    const o = optsOf(name, opts, steps.length > depthOf(name))
    if (o instanceof FeroError) return o
    if (o.from !== undefined) return refused('bad-arg', name, { detail: 'a from in a handler', hint: 'Leave from out: only a running deriver\'s write carries it.' })
    // A handler's stream has no lease yet, so its while is bad-arg (spec/SURFACE.md 5.17 pick 1; the server page's 2.12).
    const w = itemAtIssue(name, steps, type, value, o, IN_HANDLER)
    if (w instanceof FeroError) return w
    // A row of the run's own group goes down in a hand-in, in its slot leader's stream; any other
    // write is an own ask in the run's stream (`stream-numbers.12`). Every check comes first, so a
    // refusal is the same on either row and makes no stream.
    if (this.#outside(w.key.rows[0])) return this.#ownAsk((c, res, stream) => c.writeChecked(res, w, stream))
    const body = encodeWrite(name, w, false, this.#tally)
    if (body instanceof FeroError) return body
    const handle = new Handle<Ack>(name)
    this.#waiting.push({ number: this.#next++, body, handle, key: w.key.text, whole: null })
    this.place.poke?.()
    return handle
  }

  /**
   * A batch from the handler (spec/SURFACE.md 5.8 pick 11), checked at issue as a client's
   * (client/src/batch.ts). Rows of the run's own group go down in a hand-in of their own, taken
   * whole: each item a change with the run's next number, encoded as one write. A root call's
   * run, or rows of the other group, send the batch as an own ask, one ask of its items (pick 1).
   */
  #batch(writes: unknown, opts: unknown): Handle<Ack[]> | Error {
    const name = this.place.name
    const late = this.#late('batch')
    if (late !== null) return late
    const b = batchAtIssue(name, writes, opts, this.#tally, IN_HANDLER)
    if (b instanceof FeroError) return b
    const first = b.items[0]
    if (first === undefined) return ended(name, true, [])
    if (this.#outside(first.key.rows[0])) return this.#ownAsk((c, res, stream) => c.batchChecked(res, b, stream))
    // The items were encoded together for their bounds (`write-surface.4`); a hand-in takes each alone.
    const bodies: AskBody[] = []
    for (const i of b.items) {
      const body = encodeWrite(name, i, false, this.#tally)
      if (body instanceof FeroError) return body
      bodies.push(body)
    }
    const whole: Whole = { handle: new Handle<Ack[]>(name), items: [], acks: [], left: b.items.length }
    b.items.forEach((i, at) => {
      const m: Made = { number: this.#next++, body: bodies[at] as AskBody, key: i.key.text, whole, at }
      whole.items.push(m)
      this.#waiting.push(m)
    })
    this.place.poke?.()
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
    // The end waits for each own ask to end (`writer-judging.10`'s half here); the writes waiting
    // go down meanwhile. Off, it goes at once (J3).
    const waits = end !== null && rule('writer-judging.10', () => this.#asks.length > 0, false)
    // Each batch waiting goes in a hand-in of its own, after the writes made before it (pick 11):
    // `#wholes()` gives those hand-ins, and leaves waiting the writes after the last batch.
    if (end === null || waits) {
      const before = this.#wholes()
      return this.#waiting.length > 0 ? [...before, this.#hand({ kind: 'goes' }, this.#take())] : before
    }
    this.#ends()
    switch (end.kind) {
      case 'refuse': return [...this.#wholes(), ...this.#refuse(end.code, end.reason)]
      case 'value': {
        const v = encode(end.value)
        // No form: the call ran and its writes stay, and `unencodable` says that nothing went.
        if (typeof v === 'string') return this.#threw(`the return value: ${v}`)
        return [...this.#wholes(), this.#hand({ kind: 'ended', value: v, places: this.#places() }, this.#take())]
      }
      case 'error': {
        const e = end.error
        const code = e instanceof FeroError ? codeNumber(e.code) : -1
        // An `unknown` let through, a write's or a nested call's, is no code of the call's own:
        // the call ran, so it ends `threw` as any other throw (V5-55). Off, it ends `unknown`.
        const own = code > 0 && code !== THREW && rule('methods.10', () => code !== UNKNOWN, true)
        if (own) return [...this.#wholes(), ...this.#refuse(code, reasonOf(e))]
        return this.#threw(reasonOf(e))
      }
    }
  }

  /** Nothing more goes down, so no more of its own asks come on its stream: the client lets it go. */
  #ends(): void {
    this.#over = true
    if (this.#stream !== null) this.#client?.streamOver(this.#stream)
  }

  /** An end of outcome 2 with no change: the writes waiting go first, in an entry of their own. */
  #refuse(code: number, reason: string): Uint8Array[] {
    const out: Uint8Array[] = []
    if (this.#waiting.length > 0) out.push(this.#hand({ kind: 'goes' }, this.#take()))
    out.push(this.#hand({ kind: 'refused', code, reason: text(reason) }, []))
    return out
  }

  /** `threw`, with the writes made before it, which stay (`methods.10`). Off, they are dropped, and their handles never end (J2). */
  #threw(reason: string): Uint8Array[] {
    const keep = rule('methods.10', () => true, false)
    const before = keep ? this.#wholes() : []
    const writes = this.#take()
    return [...before, this.#hand({ kind: 'refused', code: THREW, reason: text(reason) }, keep ? writes : [])]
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
    // The copy may not hold it yet, and the handler's next read is not behind it (`positions.2`).
    const at = said.version ?? said.current
    if (at !== null) this.place.copy()?.tell(m.key[0] as string, at)
    if (m.whole !== null) {
      this.#wholeAnswered(m, said)
      return true
    }
    if (said.code === DONE) {
      m.handle.end(true, ackOf(m.key, said, m.body, null))
      return true
    }
    m.handle.end(false, refusalOf(said, { outcome: said.code === UNKNOWN ? 'unknown' : 'refused', resource: this.place.name, key: m.key }))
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
      w.acks[m.at] = ackOf(m.key, said, m.body, null)
      if (--w.left === 0) w.handle.end(true, w.acks)
      return
    }
    const unknown = said.code === UNKNOWN
    for (const x of w.items) {
      if (this.#sent.delete(x.number) && unknown) this.#absorb.add(x.number)
    }
    w.handle.end(false, refusalOf(said, { outcome: unknown ? 'unknown' : 'refused', resource: this.place.name, key: unknown ? undefined : m.key }))
  }

  /**
   * A loss of the run's group, or a close of its resource: nothing more goes down, and each write
   * waiting ends `code`, refused, since it never left, a batch with no key. A write handed in
   * waits for its kind 9.
   */
  lose(code: 'unknown' | 'closed' = 'unknown', detail = 'the call\'s server lost its group before the write left'): void {
    if (this.#over) return
    this.#ends()
    this.#finish(this.#handler)
    this.#finish(this.#whole)
    for (const m of this.#take()) {
      if (m.whole === null) m.handle.end(false, refused(code, this.place.name, { key: m.key, detail, hint: 'Call again: this write never left.' }))
      else m.whole.handle.end(false, refused(code, this.place.name, { detail, hint: 'Call again: this batch never left.' }))
    }
  }

  /**
   * A close of the resource, its writes ending `unknown`, or the server's stop, `closed`: lost,
   * and each write handed in ends too, since no kind 9 comes for it.
   */
  closed(code: 'unknown' | 'closed' = 'unknown', detail = 'the resource closed before its answer'): void {
    if (code === 'unknown') this.lose()
    else this.lose(code, detail)
    for (const m of this.#sent.values()) {
      const why = { outcome: 'unknown', resource: this.place.name, detail } as const
      if (m.whole === null) m.handle.end(false, fromWire(codeNumber(code), { ...why, key: m.key }))
      else m.whole.handle.end(false, fromWire(codeNumber(code), why))
    }
    this.#sent.clear()
    this.#absorb.clear()
  }

  /**
   * Whether nothing more is owed: its last entry gone, or lost, every write handed in answered,
   * and no answer a batch ended `unknown` could still get in this step.
   */
  get done(): boolean { return this.#over && this.#sent.size === 0 && this.#absorb.size === 0 }
}

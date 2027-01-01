// A root call's run (server/DESIGN.md 2.9): its handler on this life's main thread, an ordinary one,
// from its kind 2 item to its end. A call on a row is a step (step.ts).
//
// Every write and every method call it makes is an own ask (2.10): it goes through the life's client
// on a stream of the run's own (`stream-numbers.15`), made at its first, and its handle is the
// client's. A run whose handler has settled hands its end down only once each of its own asks has
// ended (`writer-judging.10`'s half here), and then once: an entry of call 1, with the places its
// asks wrote (spec/METHODS.md pick 20). What it makes after an await that left the step, an ask or
// its end, pokes the shell for a step (spec/SHELL.md 2.8).
//
// Its `get()` is a read of this server's own copy (reads.ts; spec/METHODS.md picks 6 to 9), and its
// `set(fn)` a client's own (client/src/setfn.ts) over that copy and the run's writes: the run's end
// waits for it as for an own ask.
import { runSetFn, setFnAtIssue } from '../../client/src/setfn.ts'
import { type Printer } from '../../client/src/fault.ts'
import { rule } from '../../client/src/rule.ts'
import { FeroError, refused } from '../../client/src/error.ts'
import { type Ack, Handle, ended } from '../../client/src/handle.ts'
import { type Unread } from '../../client/src/unread.ts'
import { IN_HANDLER, type Item, type Tally } from '../../client/src/write.ts'
import { batchAtIssue } from '../../client/src/batch.ts'
import { Writer } from '../../client/src/codec/num.ts'
import { type Asker, type Copy, type Life } from './reads.ts'
import { type Given } from './given.ts'
import { Running } from './ctx.ts'
import { endedAs } from './end.ts'
import { putRootEnd } from './ask.ts'
import { PLACES_MOST, type SlotAt } from '../../client/src/codec/cursor.ts'
import { Positions } from '../../client/src/positions.ts'
import type { Client } from '../../client/src/client.ts'
import type { Held } from '../../client/src/key.ts'
import type { Resource } from '../../client/src/opens.ts'
import type { Stream } from '../../client/src/stream.ts'

/** Where a run's own asks go: the life's client, the run's resource there, and a new stream. */
export interface Own {
  readonly client: Client
  readonly resource: Resource
  /** A new stream the client numbers, by the id the run is given. */
  stream(): Stream
}

/** Where a run runs: its call and its resource. */
export interface Place extends Held {
  readonly link: number
  readonly ask: number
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
   * Told when its end settles: the live shell steps soon if no step runs, else it waits for the
   * next wake (spec/SHELL.md 2.8). None in a world or a replay, whose runner steps.
   */
  readonly poke?: () => void
}

export class Run extends Running {
  readonly place: Place
  /** Its own stream, made at its first own ask, and the client it is one of. */
  #stream: Stream | null = null
  #client: Client | null = null
  /** Its own asks' handles not yet seen ended. */
  #asks: { readonly settled: boolean }[] = []
  /**
   * Where its own asks wrote, by their answers (spec/METHODS.md pick 20): null before the first, and
   * whether one may have written more than its answer said; and how many of its nested calls did.
   */
  #wrote: Positions | null = null
  #more = false
  #dark = 0
  readonly #tally: Tally = { encodes: 0, frames: 0 }
  /** The run as its reads know it. */
  readonly #asker: Asker
  /** What its `set(fn)`s wait no longer than. */
  readonly #whole: Life = { over: () => this.over, waits: new Set() }

  constructor(place: Place) {
    super(place, place.given)
    this.place = place
    this.#asker = { called: () => this.#dark, held: 0, reads: 0, given: place.given }
  }

  protected settled(): void { this.place.poke?.() }

  /** Said once it fails unread (`error-shape.2`). */
  protected given<T>(r: Handle<T> | Error, verb: string, steps: readonly unknown[], assigned: boolean): Handle<T> {
    return this.place.unread.given(r, this.name, verb, steps, assigned)
  }

  /** `get()` at `steps`, or of every row on the root: this server's own copy (reads.ts). */
  protected get(steps: readonly unknown[], args: readonly unknown[], life = this.handler): Promise<unknown> {
    const copy = this.place.copy()
    if (copy === null) return Promise.reject(refused('closed', this.name, { detail: 'get() in a handler, after its resource closed' }))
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

  /**
   * An own ask: `issue` sends it through the life's client on the run's stream. The run's end
   * waits for its handle.
   */
  #ask<T>(issue: (client: Client, resource: Resource, stream: Stream) => Handle<T> | FeroError): Handle<T> | Error {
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

  /** Its options are checked as a client's: none is built yet, so any is refused `bad-arg` (client/src/call.ts). */
  protected call(steps: readonly unknown[], method: unknown, arg: unknown, opts: unknown): Handle<unknown> | Error {
    return this.#ask((c, res, stream) => c.call(res, steps, method, arg, opts, stream))
  }

  protected write(w: Item): Handle<Ack> | Error { return this.#ask((c, res, stream) => c.writeChecked(res, w, stream)) }

  protected room(steps: readonly unknown[], type: 'update' | 'remove', rows: unknown, opts: unknown): Handle<Ack> | Error {
    return this.#ask((c, res, stream) => c.room(res, steps, type, rows, opts, stream))
  }

  /**
   * `set(fn)`: a client's own (client/src/setfn.ts), over this server's copy, each of its writes one
   * of the run's. The run's end waits for it, as for an own ask, so one the handler never awaited
   * lands before the call is answered.
   */
  protected setFn(steps: readonly unknown[], fn: (now: unknown) => unknown, opts: unknown): Handle<unknown> | Error {
    const { name } = this
    const key = setFnAtIssue(this.res, steps, opts)
    if (key instanceof FeroError) return key
    const at = [...key.rows, ...key.path]
    const handle = new Handle<unknown>(name)
    this.#asks.push(handle)
    runSetFn(name, key.text, key.path.length > 0, fn, {
      read: () => this.get(at, [{ version: true }], this.#whole),
      // The read itself waits until this copy holds the refusal's `current` (reads.ts).
      wait: () => false,
      write: (value, cond, told) => {
        // It may come after the handler's end, which the run's end waits for, not after the run's.
        const h = (this.over ? this.late('write') : null) ?? this.plain(at, 'update', value, { if: cond })
        if (h instanceof Error) return h
        void h.then((ack) => { told(true, ack) }, (e: unknown) => { told(false, e) })
        return null
      },
      over: () => {},
      print: (where, e) => { this.place.print(where, e) },
    }, handle)
    return handle
  }

  /** A batch (spec/SURFACE.md 5.8 pick 11), checked at issue as a client's (client/src/batch.ts), and sent as one ask of its items. */
  protected batch(writes: unknown, opts: unknown): Handle<Ack[]> | Error {
    const b = batchAtIssue(this.res, writes, opts, this.#tally, IN_HANDLER)
    if (b instanceof FeroError) return b
    return b.items.length === 0 ? ended(this.name, true, []) : this.#ask((c, res, stream) => c.batchChecked(res, b, stream))
  }

  /** Its end, for call 1, at the first step's end that finds each of its own asks ended; null at every other. */
  handIn(): Uint8Array | null {
    if (this.over) return null
    this.#asks = this.#asks.filter((h) => !h.settled)
    // Off, it goes at once (J3).
    if (this.end === null || rule('writer-judging.10', () => this.#asks.length > 0, false)) return null
    this.#ends()
    const w = new Writer(64)
    const end = endedAs(this.end)
    putRootEnd(w, this.place, end, end.code === 0 ? this.#places() : null)
    return w.copy()
  }

  /** Nothing more goes down, so no more of its own asks come on its stream: the client lets it go. */
  #ends(): void {
    this.over = true
    if (this.#stream !== null) this.#client?.streamOver(this.#stream)
  }

  /** Its resource closed, or its server stopped: nothing more goes down. */
  close(): void {
    if (this.over) return
    this.#ends()
    this.stop(this.handler)
    this.stop(this.#whole)
  }

  /** Whether nothing more is owed: its end gone, or its resource closed. */
  get done(): boolean { return this.over }
}

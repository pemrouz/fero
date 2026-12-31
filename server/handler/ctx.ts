// A handler as it runs (server/DESIGN.md 2.9), a root call's (run.ts) or a step's try (step.ts):
// what it is given, `ctx`, and how it ended. `ctx.at` is a lens on the call's path and `ctx.data` the
// resource's root (`methods.2`). Every check a verb makes at issue is a client's own; what a write, a
// call and a read then do is the kind's.
//
// `connect` and `changes` are refused `bad-arg` where they are called (spec/METHODS.md pick 24).
// `ctx.signal` aborts once the handler has ended, or its call gets no answer from here (`methods.3`).
import { isFn, lens, type LensHost } from '../../client/src/lens.ts'
import { type Stop, type Stopper, stopper } from '../../client/src/world.ts'
import { rule } from '../../client/src/rule.ts'
import { FeroError, refused } from '../../client/src/error.ts'
import type { Ack, Handle } from '../../client/src/handle.ts'
import { wordOf } from '../../client/src/unread.ts'
import { depthOf } from '../../client/src/key.ts'
import { IN_HANDLER, type Item, itemAtIssue, optsOf, touchAtIssue } from '../../client/src/write.ts'
import type { Step } from '../../client/src/codec/change.ts'
import { idText } from '../../client/src/id.ts'
import type { End } from './end.ts'
import type { Life } from './reads.ts'

/** What does the work of each verb a handler has not (spec/METHODS.md pick 24). */
const INSTEAD = {
  connect: 'Read with get(), or, in a method called on the root, wait for a value with get({ when }): a link made in a handler would live as long as its one call.',
  changes: 'Read the changes on the handle its open gave, outside the handler.',
}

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

/** The clock and the ids a handler is given. */
export interface Clock { now(): number, id(): Uint8Array }

export abstract class Running {
  readonly name: string
  readonly #clock: Clock
  /** How its handler ended, once it has. */
  protected end: End | null = null
  /** Whether nothing more of it goes down. */
  protected over = false
  /** The time given since the handler last waited. */
  #now: number | null = null
  /** Its `ctx.signal`, made when the handler first reads it. */
  #stopper: Stopper | null = null
  /** What waits no longer than the handler. */
  protected readonly handler: Life = { over: () => this.over || this.end !== null, waits: new Set() }

  constructor(name: string, clock: Clock) {
    this.name = name
    this.#clock = clock
  }

  /** The handler has ended, `end` saying how. */
  protected abstract settled(): void
  /** What a verb's issue gave, as its caller's handle. */
  protected abstract given<T>(r: Handle<T> | Error, verb: string, steps: readonly unknown[], assigned: boolean): Handle<T>
  /** A write or a touch its checks passed. */
  protected abstract write(w: Item): Handle<Ack> | Error
  /** `room.set(rows)` or `room.remove()` (spec/METHODS.md pick 22). */
  protected abstract room(steps: readonly unknown[], type: 'update' | 'remove', rows: unknown, opts: unknown): Handle<Ack> | Error
  protected abstract setFn(steps: readonly unknown[], fn: (now: unknown) => unknown, opts: unknown): Handle<unknown> | Error
  protected abstract batch(writes: unknown, opts: unknown): Handle<Ack[]> | Error
  protected abstract call(steps: readonly unknown[], method: unknown, arg: unknown, opts: unknown): Handle<unknown> | Error
  protected abstract get(steps: readonly unknown[], args: readonly unknown[]): Promise<unknown>

  /** Ends it at once with `code`, `reason` its words: no such method, one not called there, or a run too long. */
  deny(code: number, reason: string): void {
    this.end = { kind: 'refuse', code, reason }
    this.stop(this.handler)
  }

  /** Calls the handler: a throw before its first `await` is the call's throw. */
  start(handler: Handler, arg: unknown, path: readonly Step[]): void {
    const host = this.#host()
    const root = lens(host, [])
    // Off, ctx.at is the root (J1).
    const at = rule('methods.2', () => lens(host, path.map(String)), root)
    const signal = (): Stop => this.#signal()
    const ctx: Ctx = Object.freeze({
      at, data: root,
      batch: (writes: readonly unknown[], opts?: unknown) => this.given(this.late('batch', opts) ?? this.batch(writes, opts), 'batch', [], false),
      get signal() { return signal() },
      now: () => this.#time(),
      id: () => idText(this.#clock.id()),
    })
    let got: unknown
    let then: unknown
    try {
      got = handler(arg, ctx)
      // Reading `then` may run app code too: a throw there is the call's (`fault.1`).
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
    if (this.end !== null || this.over) return
    this.end = end
    this.stop(this.handler)
    this.settled()
  }

  #host(): LensHost {
    const { name } = this
    const none = (verb: 'connect' | 'changes'): FeroError => refused('bad-arg', name, { detail: `${verb}() in a handler`, hint: INSTEAD[verb] })
    return {
      name,
      // `every`: line.2's not-held is not a server's refusal, since a server serves the resource,
      // though it may host some of its groups only and so not hold every row (READS.md pick 18).
      every: true,
      write: (steps, verb, value, opts, assign) => {
        // A room's verbs, on a lens of one step of a resource held at depth 2. An assignment is `bad-path`.
        const room = !assign && steps.length === 1 && depthOf(name) === 2
        const type = verb === 'set' ? 'update' : 'remove'
        const made = this.late('write', opts) ?? (room ? this.room(steps, type, value, opts)
          : type === 'update' && isFn(value) ? this.setFn(steps, value, opts) : this.plain(steps, type, value, opts))
        // A refusal at issue: an assignment throws it, a verb's handle ends with it.
        if (assign && made instanceof Error) throw made
        return this.given(made, verb, steps, assign)
      },
      touch: (steps, opts) => this.given(this.late('write', opts) ?? this.#checked(touchAtIssue(name, steps, opts)), 'touch', steps, false),
      call: (steps, method, arg, opts) => this.given(this.late('call') ?? this.call(steps, method, arg, opts), wordOf(method), steps, false),
      get: (steps, args) => this.get(steps, args),
      connect: () => { throw none('connect') },
      changes: () => { throw none('changes') },
    }
  }

  #checked(w: Item | FeroError): Handle<Ack> | Error { return w instanceof FeroError ? w : this.write(w) }

  /** One write, checked at issue as a client's, in the same order (client DESIGN 2.3). */
  protected plain(steps: readonly unknown[], type: 'update' | 'remove', value: unknown, opts: unknown): Handle<Ack> | Error {
    const { name } = this
    const o = optsOf(name, opts, steps.length > depthOf(name))
    if (o instanceof FeroError) return o
    if (o.from !== undefined) return refused('bad-arg', name, { detail: 'a from in a handler', hint: 'Leave from out: only a running deriver\'s write carries it.' })
    // A handler's stream has no lease, so its while is bad-arg (spec/SURFACE.md 5.17 pick 1; the server page's 2.12).
    return this.#checked(itemAtIssue(name, steps, type, value, o, IN_HANDLER))
  }

  /** `ctx.signal`: made at its first read, so a handler that never asks pays nothing, and aborted once at the handler's end. */
  #signal(): Stop {
    if (this.#stopper !== null) return this.#stopper.signal
    const s = this.#stopper = stopper()
    const pull = (): void => {
      s.abort(refused('aborted', this.name, { detail: 'ctx.signal: the handler ended, or its server lost the row or closed the resource', hint: 'Stop what the handler began: its call has its answer, or gets none from here.' }))
    }
    // Off, it never aborts.
    if (rule('methods.3', () => true, false)) {
      if (this.handler.over()) pull()
      else this.handler.waits.add(pull)
    }
    return s.signal
  }

  /** `ctx.now()`. A handler that waited goes on in a later microtask, past the one that forgets the time here. */
  #time(): number {
    if (this.#now === null) {
      this.#now = this.#clock.now()
      queueMicrotask(() => { this.#now = null })
    }
    return this.#now
  }

  /** An end, the handler's or the run's: what waits no longer than it ends too. */
  protected stop(life: Life): void { for (const end of [...life.waits]) end() }

  /**
   * The refusal of a `what` made after the handler ended, which never leaves, and of a write whose
   * `opts` give a `timeout`: the handler's call has its own (spec/SURFACE.md 5.10 pick 12). Else null.
   */
  protected late(what: 'call' | 'write' | 'batch', opts?: unknown): FeroError | null {
    if (!this.over && this.end === null) {
      return (opts as { timeout?: unknown } | null | undefined)?.timeout === undefined ? null
        : refused('bad-arg', this.name, { detail: 'a timeout in a handler', hint: 'Leave timeout out: the call that runs the handler has its own.' })
    }
    return refused('unknown', this.name, { detail: `a ${what} after its run ended`, hint: `Make each ${what} before the handler returns: this one never left.` })
  }
}

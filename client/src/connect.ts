// The live link's handle (client DESIGN 2.9): what `connect()` gives.
//
// `connect()` keeps the lens's partition live here, or the whole resource on the root, and gives
// a handle with `value`, `ready`, `closed`, `cursor` and a bound `disconnect` (`connect.1`), and
// no `then`, so code that resolves values neither awaits a link nor loses it (`connect.5`).
// `value` throws `not-ready` until the selection's picture is in (`connect.2`). `connect(fn)`
// calls `fn(value, c)` once with the picture, a microtask after `connect()` returned (so the
// callback may end its own link, `link-ends.4`), then once per commit (`connect.3`). A throw
// in `fn` is one line of the fault printer, never a throw into the link's step (`fault.1`).
// A link ends by `disconnect()` or its resource's end, never by the collector (`link-ends.1`):
// nothing here is weak. At an end by the app `closed` resolves, and `ready`, if the picture had not
// come, rejects `aborted` (`connect.10`); at an end for a reason both reject with it (`connect.8`).
// `closed` is made when first read, with a quiet handler, so no rejection is ever unhandled; an
// end for a reason that no one reads `closed` for is one fault line (`connect.7`).
import { rule } from './rule.ts'
import { type Printer } from './fault.ts'
import { type Step } from './codec/change.ts'
import { type Commit } from './fold.ts'
import { FeroError, refused } from './error.ts'
import { type Stop } from './world.ts'
import { type Target, isSignal, listen, untilOf } from './ends.ts'
import { isFn, isLens, isPlainObject } from './lens.ts'
import { NAMED, namedStep } from './get.ts'

/** A link's callback. */
export type Callback = (value: unknown, c: Commit) => void

/** What a link asks of its selection. */
export interface LinkSource {
  readonly resource: string
  /** The selection's row key: empty on the root. */
  readonly key: readonly string[]
  ready(): boolean
  /** The value at `path` below the selection's row, or of the whole, now. */
  value(path: readonly Step[]): unknown
  /** The selection's place as text. */
  cursor(): string
  /** A link's first commit: the rows the selection holds, as adds. */
  first(): Commit
  /** The link ends: the selection's count drops. */
  drop(link: LiveLink): void
  readonly print: Printer
  /** The one fault line of an end for a reason (`connect.7`). */
  fault(e: Error): void
}

/** An end by the app (spec/READS.md pick 12). */
export type By = 'disconnect' | 'signal' | 'until' | 'close'

/**
 * The ends by the app that reject `ready` `aborted` before the first picture (`connect.10`). 7.3
 * item 47's lean: each of them, so `await h.ready` never waits for good. Its other way, a
 * signal's alone: `new Set<By>(['signal'])`.
 */
const ABORTS_READY: ReadonlySet<By> = new Set<By>(['disconnect', 'signal', 'until', 'close'])

const ENDED_BY: Readonly<Record<By, string>> = { disconnect: 'disconnect()', signal: 'its signal', until: 'its until', close: 'close()' }

/** A marker's body that holds no state, so asking it makes nothing. */
const on = (): boolean => true

/**
 * Whether an end for a reason prints its one fault line (`connect.7`): where some link it ends
 * never had `closed` read. Off, every such end prints it, as a stop did before.
 */
export const says = (unread: boolean): boolean => unread || !rule('connect.7', on, false)

/** Calls a link's callback; a throw goes to the fault printer (`fault.1`). */
export const call = (l: LiveLink, v: unknown, c: Commit, print: Printer): void => {
  const fn = l.fn as Callback
  // Off, the throw goes up into the link's step.
  if (rule('fault.1', () => true, false)) {
    try {
      // An async callback throws as a promise's rejection. No one else reads the promise, and a
      // rejection left unhandled would stop the process.
      const p: unknown = fn(v, c)
      if (p instanceof Promise) p.then(undefined, (e: unknown) => { print('connect callback', e) })
    } catch (e) {
      print('connect callback', e)
    }
  } else {
    fn(v, c)
  }
}

/** What `connect()` asks (spec/READS.md pick 12): a callback or none, and what ends the link. */
export interface LinkArgs { readonly fn: Callback | null, readonly signal: Stop | null, readonly until: Target | null }

/** The hints of options that are other words' (API.md's steers). */
const STEERS: Readonly<Record<string, string>> = {
  from: 'connect() is the newest state; every commit from a place is the log: lens.changes({ from }).',
  at: 'connect() is now; the lens as it was is await lens.past(pos).',
  once: 'To read once: await lens.get().',
}

/**
 * `connect`'s arguments, checked at issue (2.11): `()`, `(fn)`, `(opts)` or `(fn, opts)`, `fn` a
 * function that is no lens (`connect.6`) and `opts` a plain object of `signal`, an AbortSignal,
 * and `until`, a target `untilOf` takes, else `bad-target`. Anything else is `bad-arg`.
 */
export const linkArgs = (resource: string, args: readonly unknown[]): LinkArgs | FeroError => {
  const [a, b] = args
  const bad = (detail: string, hint = 'Pass connect() a callback, options of signal and until, or both.'): FeroError => refused('bad-arg', resource, { detail, hint })
  if (args.length > 2 && args.slice(2).some((x) => x !== undefined)) return bad('connect() given more than a callback and its options')
  const fn = isFn(a) ? a as Callback : null
  if (fn === null && a !== undefined && b !== undefined) return bad('an argument to connect() that is not a callback')
  const o = fn !== null || a === undefined ? b : a
  if (o === undefined) return fn === null ? BARE : { fn, signal: null, until: null }
  if (!isPlainObject(o)) return bad(`an argument to connect() that is ${isLens(o) ? 'a lens' : `of type ${o === null ? 'null' : typeof o}`}, neither a callback nor its options`)
  let signal: Stop | null = null
  let until: Target | null = null
  for (const k of Reflect.ownKeys(o)) {
    const d = Object.getOwnPropertyDescriptor(o, k)
    if (typeof k !== 'string' || (k !== 'signal' && k !== 'until') || d === undefined || !('value' in d) || d.enumerable !== true) {
      return bad(`connect() option ${String(k)}`, (typeof k === 'string' ? STEERS[k] : undefined) ?? 'connect() takes signal and until.')
    }
    const v: unknown = d.value
    if (v === undefined) continue
    if (k === 'signal') {
      if (!isSignal(v)) return bad('a signal that is no AbortSignal', 'Pass signal as an AbortController\'s signal.')
      signal = v
    } else {
      const u = untilOf(resource, 'connect()', v)
      if (u instanceof FeroError) return u
      until = u
    }
  }
  return { fn, signal, until }
}

const BARE: LinkArgs = Object.freeze({ fn: null, signal: null, until: null })

/** A promise and its two ends. A quiet handler is on it, so a rejection nobody reads is never unhandled. */
interface Promised<T> { readonly promise: Promise<T>, readonly ok: (v: T) => void, readonly err: (e: unknown) => void }
const promised = <T>(): Promised<T> => {
  let ok: (v: T) => void = () => {}
  let err: (e: unknown) => void = () => {}
  const promise = new Promise<T>((a, b) => { ok = a; err = b })
  promise.catch(() => {})
  return { promise, ok, err }
}

/** A link: what its selection and the fold call, and the handle app code holds. */
export class LiveLink {
  readonly fn: Callback | null
  /** Its path below its row: empty on a row or on the root. */
  readonly path: readonly Step[]
  /** Its first call: not due yet, queued, made, or never (the link ended). */
  first: 'wait' | 'queued' | 'done' | 'ended' = 'wait'
  /** The value its last call gave, for a link on a field. */
  last: unknown = undefined
  readonly #source: LinkSource
  readonly handle: Handle
  #ready: Promised<Handle> | null = null
  #closed: Promised<void> | null = null
  /** Its picture came: `ready` resolves. */
  #readied = false
  #ended = false
  /** Why it ended, where it ended for a reason, not by the app: `closed` rejects with it. */
  #why: Error | null = null
  /** What `ready` rejects with, where the link ended before its picture: the reason, or `aborted`. */
  #noReady: Error | null = null
  /** Its signal's and its until's listeners, dropped at its end, whichever end it is (`link-ends.2`). */
  #unlisten: (() => void) | null = null

  constructor(source: LinkSource, path: readonly Step[], fn: Callback | null) {
    this.#source = source
    this.path = path
    this.fn = fn
    this.handle = new Handle(this)
  }

  get ended(): boolean { return this.#ended }

  get resource(): string { return this.#source.resource }

  /** Its value now. */
  value(): unknown { return this.#source.value(this.path) }

  /** It ends at its signal or its until too; at once where either has (spec/READS.md pick 12). */
  listen(signal: Stop | null, until: Target | null): void {
    // The first to fire ends it, so where the signal has aborted it was the signal.
    if (!this.#ended) this.#unlisten = listen(signal, until, () => { this.end(signal?.aborted === true ? 'signal' : 'until') })
  }

  /** The selection is ready: the first call is queued, and `ready` resolves behind it. */
  due(): void {
    if (this.first !== 'wait') return
    if (this.value() === NAMED) return this.named()
    this.#readied = true
    this.first = this.fn === null ? 'done' : 'queued'
    if (this.fn !== null) {
      // Off, the first call is made at once: before connect() returns, when the selection is ready.
      if (rule('link-ends.4', () => true, false)) queueMicrotask(() => this.#call())
      else this.#call()
    }
    this.#ready?.ok(this.handle)
  }

  /** The first call: the link's own commit, the rows it holds as adds. */
  #call(): void {
    if (this.first !== 'queued') return
    this.first = 'done'
    const v = this.value()
    if (v === NAMED) return this.named()
    this.last = v
    call(this, v, this.#source.first(), this.#source.print)
  }

  readyPromise(): Promise<Handle> {
    if (this.#ready === null) {
      this.#ready = promised()
      if (this.#readied) this.#ready.ok(this.handle)
      else if (this.#noReady !== null) this.#ready.err(this.#noReady)
    }
    return this.#ready.promise
  }

  closedPromise(): Promise<void> {
    if (this.#closed === null) {
      this.#closed = promised()
      if (this.#ended) this.#settle(this.#closed)
    }
    return this.#closed.promise
  }

  /** `closed` resolves at an end by the app, and rejects with the reason at any other (`connect.8`). Off, it resolves at each. */
  #settle(closed: Promised<void>): void {
    if (this.#why === null || !rule('connect.8', on, false)) closed.ok()
    else closed.err(this.#why)
  }

  readValue(): unknown {
    if (!this.#source.ready()) {
      // Off, value reads undefined before the picture is in.
      return rule('connect.2', () => { throw this.#notReady('value') }, undefined)
    }
    const v = this.value()
    if (v === NAMED) throw this.#named()
    return v
  }

  #named(): FeroError { return namedStep(this.#source.resource, [...this.#source.key, ...this.path]) }

  /** Its value steps into an array by a name (`lens.6`): it ends with that `bad-path`. */
  named(): void {
    const e = this.#named()
    if (says(this.fail(e))) this.#source.fault(e)
  }

  /**
   * Ends the link for a reason, not by the app: `ready`, if it is still to come, and `closed`
   * reject with `e`. Gives whether it ended here with `closed` never read, for the line.
   */
  fail(e: Error): boolean {
    if (this.#ended) return false
    this.#why = e
    if (!this.#readied) {
      this.#noReady = e
      this.#ready?.err(e)
    }
    this.#stop()
    return this.#closed === null
  }

  readCursor(): string {
    if (!this.#source.ready()) throw this.#notReady('cursor')
    return this.#source.cursor()
  }

  #notReady(what: string): FeroError {
    return refused('not-ready', this.#source.resource, { detail: `h.${what} before the link's first picture`, hint: 'Wait for h.ready, or read the value in the callback.' })
  }

  /**
   * Ends the link by the app, once: no call comes after it, `closed` resolves, and `ready`, if
   * the picture had not come, rejects `aborted` (`connect.10`; off, it waits for good).
   */
  end(by: By): void {
    if (this.#ended) return
    if (!this.#readied && ABORTS_READY.has(by) && rule('connect.10', on, false)) {
      this.#noReady = refused('aborted', this.#source.resource, {
        key: [...this.#source.key, ...this.path].map(String),
        detail: `the link ended by ${ENDED_BY[by]} before its first picture`,
        hint: 'connect() again to read: the link ended before its picture came.',
      })
      this.#ready?.err(this.#noReady)
    }
    this.#stop()
  }

  #stop(): void {
    this.#ended = true
    this.first = 'ended'
    this.#unlisten?.()
    this.#source.drop(this)
    if (this.#closed !== null) this.#settle(this.#closed)
  }
}

/** The handle `connect()` gives (API 3.10). It has no `then` (`connect.5`). */
export class Handle {
  readonly #link: LiveLink
  /** Ends the link; bound, so it can be passed on, and safe twice. */
  readonly disconnect: () => void

  constructor(link: LiveLink) {
    this.#link = link
    this.disconnect = () => { link.end('disconnect') }
  }

  /** The state now: throws `not-ready` until the picture is in (`connect.2`). */
  get value(): unknown { return this.#link.readValue() }
  /** Resolves to the handle once the picture is in. */
  get ready(): Promise<Handle> { return this.#link.readyPromise() }
  /** Resolves when the link ends by its own end. */
  get closed(): Promise<void> { return this.#link.closedPromise() }
  /** The place of this state, as text. */
  get cursor(): string { return this.#link.readCursor() }

  /** A loop over a link is not built yet (`connect.4`): refused where it starts (2.11). */
  [Symbol.asyncIterator](): never {
    throw refused('bad-path', this.#link.resource, { detail: 'a for await loop over connect()', hint: 'Pass connect() a callback: a loop over it is not built yet.' })
  }
}

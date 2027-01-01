// The live link's handle (client DESIGN 2.9): what `connect()` gives.
//
// `connect()` keeps the lens's partition live here, or the whole resource on the root, and gives
// a handle with `value`, `ready`, `closed`, `cursor` and a bound `disconnect` (`connect.1`), and
// no `then`, so code that resolves values neither awaits a link nor loses it (`connect.5`).
// `value` throws `not-ready` until the selection's picture is in (`connect.2`). `connect(fn)`
// calls `fn(value, c)` once with the picture, a microtask after `connect()` returned (so the
// callback may end its own link, `link-ends.4`), then once per commit (`connect.3`). A throw
// in `fn` is one line of the fault printer, never a throw into the link's step (`fault.1`).
// A link ends by `disconnect()`, its signal, its `until` (ends.ts) or its resource's `close()`,
// never by the collector (`link-ends.1`): nothing here is weak. At an end by the app `closed`
// resolves, and `ready`, if the link's first step had not come, rejects `aborted` (`connect.10`);
// at an end for a reason both reject with it (`connect.8`).
// A loop over the handle (`connect.4`) is a callback of its own that merges what it is handed
// until the loop asks for its next turn.
// `closed` is made when first read, with a quiet handler, so no rejection is ever unhandled; an
// end for a reason that no one reads `closed` for is one fault line (`connect.7`).
import { on, rule } from './rule.ts'
import { type Printer, type Sink, clean } from './fault.ts'
import { type Step } from './codec/change.ts'
import { type Commit, type Entry, moved } from './fold.ts'
import { FeroError, refused } from './error.ts'
import { type Collected, type Stop, now } from './world.ts'
import { type Target, listen, signalOf, untilOf } from './ends.ts'
import { isFn, isLens, isPlainObject, optionsOf } from './lens.ts'
import { NAMED, namedStep } from './get.ts'
import { type View } from './view.ts'
import { pairText } from './data.ts'

/** A link's callback. */
export type Callback = (value: unknown, c: Commit) => void

/** What a link asks of its selection. */
export interface LinkSource {
  readonly resource: string
  /** The selection's partition: empty on the root. */
  readonly key: readonly string[]
  ready(): boolean
  /** The value at `path` below the selection's partition, now; of the whole, or a room, `link`'s own view. */
  value(path: readonly Step[], link: LiveLink): unknown
  /** The selection's place now, made into text when called (`connect.9`). */
  cursor(): () => string
  /** The first commit of a link on `path`: the rows it holds, as adds. */
  first(path: readonly Step[]): Commit
  /** The link ends: the selection's count drops. */
  drop(link: LiveLink): void
  readonly print: Printer
  /** The one fault line of an end for a reason (`connect.7`). */
  fault(e: Error): void
}

/** An end by the app (spec/READS.md pick 12). */
export type By = 'disconnect' | 'signal' | 'until' | 'close' | 'loop'

const ENDED_BY: Readonly<Record<By, string>> = { disconnect: 'disconnect()', signal: 'its signal', until: 'its until', close: 'close()', loop: 'the end of its loop' }

/**
 * Whether an end for a reason prints its one fault line (`connect.7`): where some link it ends
 * never had `closed` read. Off, every such end prints it, as a stop did before.
 */
export const says = (unread: boolean): boolean => unread || !rule('connect.7', on, false)

/** Calls a link's callback; a throw goes to the fault printer (`fault.1`). */
export const call = (fn: Callback, v: unknown, c: Commit, print: Printer): void => {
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
const STEERS: ReadonlyMap<string, string> = new Map([
  ['from', 'connect() is the newest state; every commit from a place is the log: lens.changes({ from }).'],
  ['at', 'connect() is now; the lens as it was is await lens.past(pos).'],
  ['once', 'To read once: await lens.get().'],
])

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
  const given = optionsOf(o, ['signal', 'until'])
  if (typeof given === 'string') return bad(`connect() option ${given}`, STEERS.get(given) ?? 'connect() takes signal and until.')
  const signal = given.signal === undefined ? null : signalOf(resource, given.signal)
  const until = given.until === undefined ? null : untilOf(resource, 'connect()', given.until)
  if (signal instanceof FeroError) return signal
  return until instanceof FeroError ? until : { fn, signal, until }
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
  /** Its callback: the app's, or its loop's, set when the loop starts. */
  fn: Callback | null
  /** Its path below its partition: empty on a row or on the root; in groups empty on a room, and its first step the row's key. */
  readonly path: readonly Step[]
  /** Its first call: not due yet, queued, made, or never (the link ended). */
  first: 'wait' | 'queued' | 'done' | 'ended' = 'wait'
  /** The value its last call gave, for a link on a field. */
  last: unknown = undefined
  /** An open waits for its pictures: its end is the open's rejection, with no line (`open.3`). */
  opening = false
  /** On the root, its own view of the whole, and on a room of its rows, made at its first read (`link-ends.7`). */
  view: View | null = null
  /** When it was made, in ms since 1970, for `f.cluster`. */
  readonly since = now()
  readonly #source: LinkSource
  /** The two ends of its one `ready`, kept until its picture comes: they hold the handle, which nothing else here does (`link-ends.6`). */
  #ready: { readonly ok: () => void, readonly err: (e: unknown) => void } | null = null
  #closed: Promised<void> | null = null
  /** Its picture came: `ready` resolves. */
  #readied = false
  #ended = false
  /** Why it ended, where it ended for a reason, not by the app: `closed` rejects with it. */
  #why: Error | null = null
  /** What `ready` rejects with, where the link ended before its picture: the reason, or `aborted`. */
  #noReady: Error | null = null
  /** Its signal's and its until's listeners, or what watches its handle, dropped at its end, whichever end it is (`link-ends.2`). */
  #unlisten: (() => void) | null = null
  #loop: Loop | null = null
  /** Its place at its end, where its picture had come: its cursor from then on, as its selection moves on. */
  #endAt: (() => string) | null = null

  constructor(source: LinkSource, path: readonly Step[], fn: Callback | null) {
    this.#source = source
    this.path = path
    this.fn = fn
  }

  get ended(): boolean { return this.#ended }

  get resource(): string { return this.#source.resource }

  /** Its value now. */
  value(): unknown { return this.#source.value(this.path, this) }

  /** It ends at its signal or its until too; at once where either has (spec/READS.md pick 12). */
  listen(signal: Stop | null, until: Target | null): void {
    // The first to fire ends it, so where the signal has aborted it was the signal.
    if (!this.#ended) this.#unlisten = listen(signal, until, () => { this.end(signal?.aborted === true ? 'signal' : 'until') })
  }

  /**
   * The selection is ready: the link's first step is queued, a microtask after `connect()`
   * returned, held here or not, so the app may end the link or read `closed` first (`link-ends.4`).
   */
  due(): void {
    if (this.first !== 'wait') return
    this.first = 'queued'
    // Off, the first step is made at once: before connect() returns, when the selection is ready.
    if (rule('link-ends.4', on, false)) queueMicrotask(() => { this.#call() })
    else this.#call()
  }

  /**
   * The first step: a name into an array ends the link (`lens.6`); else `ready` resolves, behind
   * the first call where there is a callback: the link's own commit, the rows it holds as adds.
   */
  #call(): void {
    if (this.first !== 'queued') return
    const v = this.value()
    if (v === NAMED) return this.named()
    this.first = 'done'
    this.#readied = true
    this.#ready?.ok()
    this.#ready = null
    if (this.fn === null) return
    // Only a field's link asks its last value (`state-rule.1`): a row's would keep its old row.
    if (this.path.length > 0) this.last = v
    call(this.fn, v, this.#source.first(this.path), this.#source.print)
  }

  /** A `ready` that resolves to `v`: its handle's to the handle, which asks once and keeps it; or the open's, for its whole. */
  readyPromise<T>(v: T): Promise<T> {
    const { promise, ok, err } = promised<T>()
    if (this.#readied) ok(v)
    else if (this.#noReady !== null) err(this.#noReady)
    else this.#ready = { ok: () => { ok(v) }, err }
    return promise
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
    // Off, the value reads the store after the end.
    if (this.#ended && rule('link-ends.7', on, false)) throw this.#endedRead()
    if (!this.#source.ready()) {
      // Off, value reads undefined before the picture is in.
      return rule('connect.2', () => { throw this.#notReady('value') }, undefined)
    }
    const v = this.value()
    if (v === NAMED) throw this.#named()
    return v
  }

  #named(): FeroError { return namedStep(this.#source.resource, [...this.#source.key, ...this.path]) }

  /** A read of its value after its end (`link-ends.7`, spec/READS.md pick 13). Where its table was removed the hint says so. */
  #endedRead(): FeroError {
    const why = this.#why
    return refused('ended', this.#source.resource, {
      key: [...this.#source.key, ...this.path].map(String),
      detail: 'a read of a link\'s value after the link ended',
      hint: why instanceof FeroError && why.code === 'closed' ? why.hint : 'Copy what you keep while the link is live, { ...h.value }, or connect() again.',
    })
  }

  /** Its value steps into an array by a name (`lens.6`): it ends with that `bad-path`. */
  named(): void {
    const e = this.#named()
    if (says(this.fail(e))) this.#source.fault(e)
  }

  /**
   * Ends the link for a reason, not by the app: `ready`, if it is still to come, and `closed`
   * reject with `e`. Gives whether it ended here with `closed` never read, for the line; an open
   * that waits for its pictures rejects instead.
   */
  fail(e: Error): boolean {
    if (this.#ended) return false
    this.#why = e
    if (!this.#readied) {
      this.#noReady = e
      this.#ready?.err(e)
    }
    this.#stop()
    // A loop reads the reason: its next turn rejects with it.
    return this.#closed === null && this.#loop === null && !this.opening
  }

  readCursor(): string {
    if (this.#endAt === null && (this.#ended || !this.#source.ready())) throw this.#notReady('cursor')
    return (this.#endAt ?? this.#source.cursor())()
  }

  #notReady(what: string): FeroError {
    return refused('not-ready', this.#source.resource, { detail: `h.${what} before the link's first picture`, hint: 'Wait for h.ready, or read the value in the callback.' })
  }

  /**
   * Ends the link by the app, once: no call comes after it, `closed` resolves, and `ready`, if
   * the picture had not come, rejects `aborted` (`connect.10`; off, it waits for good). At every
   * end by the app (V5-108), so `await h.ready` never waits for good.
   */
  end(by: By): void {
    if (this.#ended) return
    if (!this.#readied && rule('connect.10', on, false)) {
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
    if (this.#source.ready()) this.#endAt = this.#source.cursor()
    this.#source.drop(this)
    if (this.#closed !== null) this.#settle(this.#closed)
    this.#loop?.ended(this.#why)
    // Off, a view taken before the end reads the store after it.
    const view = this.view
    if (view !== null) rule('link-ends.7', () => { view.end(() => this.#endedRead()) })
  }

  /**
   * In development: it has no signal, `until` or parent, so `lost` is told when `h`, its handle, is
   * collected, until its end (spec/READS.md pick 14). The end takes it out at once, since an
   * error it keeps (`ready`'s `aborted`) may hold the handle by its stack.
   */
  watch(h: Handle, lost: Collected<LiveLink>): void {
    lost.register(h, this, this)
    this.#unlisten = () => { lost.unregister(this) }
  }

  /**
   * Its handle was collected while it is open, unless a loop runs over it, which ends it
   * (`link-ends.6`). It runs on: the collector ends no link. One such link on a path may be meant
   * to live as long as its program; where `gone` has the path of another still open, a line says so.
   */
  lost(say: Sink, gone: Set<string>): void {
    if (this.#loop !== null) return
    rule('link-ends.6', () => {
      const path = clean([this.resource, ...this.#source.key, ...this.path].join('.'))
      if (gone.has(path)) return say(`fero: another link on ${path} was collected while open, with no signal, until or parent; each of them still runs. End such a link with disconnect(), a signal or until.`)
      gone.add(path)
      this.#unlisten = () => { gone.delete(path) }
    })
  }

  /**
   * Its loop (`connect.4`): one a handle, on a handle made with no callback, else `bad-path`. The
   * loop is the link's callback from here; over a link whose picture came, its first turn is the
   * picture now.
   */
  loop(): Loop {
    const no = this.#loop !== null ? ['a second loop over one connect()', 'A handle has one loop: connect() again for another.']
      : this.fn !== null ? ['a loop over a connect() given a callback', 'Loop over connect() with no callback, or read the rows in the callback.'] : null
    if (no !== null) throw refused('bad-path', this.#source.resource, { detail: no[0], hint: no[1] })
    const loop = this.#loop = new Loop(this)
    this.fn = (v, c) => { loop.take(v, c) }
    if (this.first === 'done') {
      const v = this.value()
      if (this.path.length > 0) this.last = v
      loop.take(v, this.#source.first(this.path))
    } else if (this.first === 'ended') {
      loop.ended(this.#why)
    }
    return loop
  }
}

/** A loop's turn's `c` (API 3.10): `first`, the changes since the last turn and the last commit's time, version and cursor; no `recs()` or `text()`. */
class Turn {
  readonly first: boolean
  readonly diff: readonly Entry[]
  readonly #last: Commit

  constructor(first: boolean, diff: readonly Entry[], last: Commit) {
    this.first = first
    this.diff = diff
    this.#last = last
  }

  get time(): number | undefined { return this.#last.time }
  get version(): string | undefined { return this.#last.version }
  get cursor(): string { return this.#last.cursor }
}

type Next = IteratorResult<readonly [unknown, Turn], undefined>
const DONE: Next = Object.freeze({ done: true, value: undefined })
/** A promise kept resolved: a turn's microtask is a reaction on it, which in Node costs less than `queueMicrotask`. */
const NOW = Promise.resolve()

/** A row's changes since the last turn, past one commit: its first `prev` and its last entry. */
interface Span { readonly prev: unknown, last: Entry }

const merge = (rows: Map<string, Span>, e: Entry): void => {
  const name = pairText(e.partition, e.key)
  const was = rows.get(name)
  if (was === undefined) rows.set(name, { prev: e.prev, last: e })
  else was.last = e
}

/**
 * The turn's entries (`connect.4`): a row changed once keeps its entry; one changed again is the
 * first `prev` and the last row, and an add then a remove leave none. Off, it keeps its last entry.
 */
const merged = (rows: Map<string, Span>): readonly Entry[] => {
  const out: Entry[] = []
  for (const { prev: first, last: e } of rows.values()) {
    const prev = rule('connect.4', on, false) ? first : e.prev
    if (prev === undefined && e.row === undefined) continue
    const type = prev === undefined ? 'add' : e.row === undefined ? 'remove' : 'update'
    // A row changed once, or back to its first prev, keeps its last entry: a new one would say the same.
    out.push(Object.is(prev, e.prev) ? e : Object.freeze({ type, key: e.key, partition: e.partition, row: e.row, prev, version: e.version }))
  }
  return Object.freeze(out)
}

/**
 * A loop over a link (`connect.4`, spec/READS.md pick 9). Each call of the link hands it the value
 * and the commit; it keeps the newest value and the changes since its last turn: one commit as it
 * came, with no copy, or past one, merged a row, so a slow loop holds one entry a changed row and
 * skips to the newest. A turn comes for changes, and on a field for a value that is not `Object.is`
 * the last turn's (`state-rule.1`); the first is the picture. A turn waited for is made a
 * microtask after the call, so the commits folded in one step make one turn. An end by the app
 * ends the loop; an end for a reason rejects its next turn with it, once.
 */
class Loop implements AsyncIterableIterator<readonly [unknown, Turn], undefined> {
  readonly #link: LiveLink
  /** The last commit since the last turn, none once the turn is made: its time, version and cursor are the turn's. */
  #last: Commit | null = null
  /** Past one commit, the changes merged a row; with one, its diff is the turn's, as it came. */
  #rows: Map<string, Span> | null = null
  /** The changes held start at the picture: the next turn is the first. */
  #first = false
  #value: unknown = undefined
  /** The last turn's value, for a field's. */
  #turned: unknown = undefined
  /** The `next()` that waits for a turn: its promise and its two ends. One asked meanwhile comes after it. */
  #wait: { readonly promise: Promise<Next>, readonly ok: (r: Next) => void, readonly err: (e: unknown) => void } | null = null
  #due = false
  #done = false
  /** An end's reason, for the next turn asked. */
  #why: Error | null = null

  constructor(link: LiveLink) { this.#link = link }

  take(v: unknown, c: Commit): void {
    this.#value = v
    if (c.first) this.#first = true
    const was = this.#last
    this.#last = c
    if (was !== null && this.#rows === null) {
      this.#rows = new Map()
      for (const e of was.diff) merge(this.#rows, e)
    }
    if (this.#rows !== null) for (const e of c.diff) merge(this.#rows, e)
    if (this.#wait !== null && !this.#due) {
      this.#due = true
      void NOW.then(this.#fire)
    }
  }

  /** A microtask after a call that a turn waits for, or a `next()`: the turn, if the changes held give one. */
  readonly #fire = (): void => {
    this.#due = false
    const w = this.#wait
    const t = w === null ? null : this.#turn()
    if (w === null || t === null) return
    this.#wait = null
    w.ok({ done: false, value: t })
  }

  /** The next turn, made from the changes held; none where they give none. */
  #turn(): readonly [unknown, Turn] | null {
    const last = this.#last
    if (last === null) return null
    const diff = this.#rows === null ? last.diff : merged(this.#rows)
    if (!this.#first) {
      if (diff.length === 0) {
        this.#last = this.#rows = null
        return null
      }
      if (!moved(this.#link.path, this.#turned, this.#value)) return null
    }
    const t = [this.#value, new Turn(this.#first, diff, last)] as const
    this.#last = this.#rows = null
    this.#first = false
    this.#turned = this.#value
    return t
  }

  ended(why: Error | null): void {
    this.#done = true
    this.#last = this.#rows = null
    const w = this.#wait
    this.#wait = null
    if (w === null) this.#why = why
    else if (why !== null) w.err(why)
    else w.ok(DONE)
  }

  next(): Promise<Next> {
    const why = this.#why
    if (why !== null) {
      this.#why = null
      return Promise.reject(why)
    }
    if (this.#done) return Promise.resolve(DONE)
    const w = this.#wait
    if (w !== null) return w.promise.then(() => this.next(), () => this.next())
    let ok!: (r: Next) => void, err!: (e: unknown) => void
    const promise = new Promise<Next>((a, b) => { ok = a; err = b })
    this.#wait = { promise, ok, err }
    // A turn the changes held give already is this one.
    this.#fire()
    return promise
  }

  /** `break`, `return()` or a throw in the loop: the link ends by the app. */
  return(): Promise<Next> {
    this.#link.end('loop')
    this.#why = null
    return Promise.resolve(DONE)
  }

  [Symbol.asyncIterator](): this { return this }
}

/** The handle `connect()` gives (API 3.10). It has no `then` (`connect.5`). */
export class Handle {
  readonly #link: LiveLink
  /** Ends the link; bound, so it can be passed on, and safe twice. Held alone it holds the handle, so the link is no lost one (`link-ends.6`). */
  readonly disconnect: () => void
  #ready: Promise<Handle> | null = null

  constructor(link: LiveLink) {
    this.#link = link
    this.disconnect = () => { this.#link.end('disconnect') }
  }

  /** The state now: throws `not-ready` until the picture is in (`connect.2`). */
  get value(): unknown { return this.#link.readValue() }
  /** Resolves to the handle once the picture is in. */
  get ready(): Promise<Handle> { return this.#ready ??= this.#link.readyPromise(this) }
  /** Resolves when the app ends the link, and rejects with the reason at any other end (`connect.8`). */
  get closed(): Promise<void> { return this.#link.closedPromise() }
  /** The place of this state, as text. */
  get cursor(): string { return this.#link.readCursor() }

  /** A loop over the link (`connect.4`): the newest value each turn, and the changes since the last. */
  [Symbol.asyncIterator](): AsyncIterableIterator<readonly [unknown, Turn], undefined> { return this.#link.loop() }
}

// What a write or a call gives back: its handle, and the Ack a committed write ends with.
//
// The handle is a PromiseLike whose promise is made at the first `then`, so a refusal nobody
// awaits makes no unhandled rejection.
import { type AttemptName, FeroError, attemptText, refused } from './error.ts'
import { PLAIN } from './codec/value.ts'

/**
 * The committed answer to a write (API 6's Ack). Its version is the version's text, `38S9`
 * (SHAPES 3.2), as `if: { version }` takes it back. Its attempt is shown as its text (SHAPES 2).
 * `value` is the number an op made (the answer's field 10; spec/SURFACE.md 5.6 pick 8), on an
 * op's answer only. A write sent again is told both too (5.8 pick 16).
 */
export class Ack {
  readonly key: readonly string[]
  // Declared alone, so one it has not is no key of it.
  declare readonly version?: string
  declare readonly skipped?: true
  declare readonly value?: unknown
  readonly #name: AttemptName | null

  constructor(key: readonly string[], version: string | undefined, skipped: boolean, name: AttemptName | null, result: { value: unknown } | null = null) {
    this.key = key
    if (version !== undefined) this.version = version
    if (skipped) this.skipped = true
    if (result !== null) this.value = result.value
    this.#name = name
  }

  /** The attempt's text: the stream in hex, a dash, the call id (SHAPES 2). */
  get attempt(): string | undefined {
    return this.#name === null ? undefined : attemptText(this.#name)
  }

  /** What a method that gives it back gives: its fields. */
  [PLAIN](): object { return { ...this } }
}

/** A write's or a call's handle: a PromiseLike whose promise is made only when it is awaited (2.3 step 4). */
export class Handle<T> implements Promise<T> {
  /** As a promise's: what takes a promise by its type, `assert.rejects` among them, takes a handle. */
  get [Symbol.toStringTag](): string { return 'Promise' }
  #state: 0 | 1 | 2 = 0
  #value: unknown = undefined
  #promise: Promise<T> | null = null
  #ok: ((v: unknown) => void) | null = null
  #err: ((e: unknown) => void) | null = null
  /** Told if it ends with an error that no one awaits. */
  #left: ((e: unknown) => void) | null = null
  readonly #resource: string

  constructor(resource: string) { this.#resource = resource }

  /** Ends the handle: once, with a value or an error. */
  end(ok: boolean, value: unknown): void {
    if (this.#state !== 0) return
    this.#state = ok ? 1 : 2
    this.#value = value
    if (this.#promise !== null) {
      if (ok) (this.#ok as (v: unknown) => void)(value)
      else (this.#err as (e: unknown) => void)(value)
    } else if (!ok) this.#left?.(value)
  }

  /** Whether it has ended. */
  get settled(): boolean { return this.#state !== 0 }

  /** Whether anyone has awaited it: its promise is made at the first `then` (2.15). */
  get awaited(): boolean { return this.#promise !== null }

  /**
   * `fn` is told the error it ends with while no one awaits it: at once, if it has. The first `fn`
   * alone is kept, so a handle whose maker says its own failures is not said twice.
   */
  whenLeft(fn: (e: unknown) => void): void {
    if (this.#left !== null) return
    this.#left = fn
    if (this.#state === 2 && this.#promise === null) fn(this.#value)
  }

  #made(): Promise<T> {
    if (this.#promise === null) {
      if (this.#state === 1) this.#promise = Promise.resolve(this.#value as T)
      else if (this.#state === 2) this.#promise = Promise.reject(this.#value)
      else this.#promise = new Promise<T>((ok, err) => { this.#ok = ok as (v: unknown) => void; this.#err = err })
    }
    return this.#promise
  }

  then<A = T, B = never>(ok?: ((v: T) => A | PromiseLike<A>) | null, err?: ((e: unknown) => B | PromiseLike<B>) | null): Promise<A | B> {
    return this.#made().then(ok, err)
  }

  catch<B = never>(err: (e: unknown) => B | PromiseLike<B>): Promise<T | B> {
    return this.#made().catch(err)
  }

  finally(fn?: (() => void) | null): Promise<T> {
    return this.#made().finally(fn)
  }

  /**
   * Stage 1, not built in slice 1 (SHAPES 11.6; 2.11): a handle ended `bad-arg`. Like the write's
   * own, its promise is made only when it is awaited, so a stage read and never awaited makes no
   * unhandled rejection.
   */
  get received(): Handle<never> { return ended<never>(this.#resource, false, this.#stage('received')) }
  /** Stage 2, not built in slice 1: a handle ended `bad-arg`, as `received`. */
  get replicated(): Handle<never> { return ended<never>(this.#resource, false, this.#stage('replicated')) }

  #stage(name: string): FeroError {
    return refused('bad-arg', this.#resource, { detail: `w.${name}`, hint: `Await the write itself: w.${name} is not built yet.` })
  }
}

/** A handle that has ended already. */
export const ended = <T>(resource: string, ok: boolean, value: unknown): Handle<T> => {
  const h = new Handle<T>(resource)
  h.end(ok, value)
  return h
}

/** What an issue gave as its caller's handle: an error becomes a handle that has ended with it. */
export const asHandle = <T>(resource: string, r: Handle<T> | Error): Handle<T> => r instanceof Error ? ended(resource, false, r) : r

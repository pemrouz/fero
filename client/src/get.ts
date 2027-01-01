// `get()` (client DESIGN 2.9): a value read once.
//
// On a row or a field, the store answers, with no trip (`get.2`), where the partition is held
// on purpose here (its own selection's subscription goes on, or the whole resource's picture of
// its group is in) and the holder's place for the slot is at or past the floor, the highest position this process has seen there (M-mono).
// Else one `SUB` of selector 3, a one-time read, goes to a copy of the partition's group with
// that floor as its cursor (`positions.2`): its picture is the answer, `END end` follows it, and
// nothing is kept (`get.1`, `subscribe.28`). On the root, the ready whole's rows once its place
// is at the floor in every slot; refused `not-held` with no whole ready. reads.ts decides and takes the answer; this file holds the
// checks and the rules, and the one reader of its options (spec/READS.md pick 7).
// `{ version: true }` (`get.3`; spec/SURFACE.md 5.5 picks 1 to 3): on a row's or a field's lens
// the answer is `{ value, version }`, the row's version as text, from the store's version column
// where held and from the picture's row on a trip, or `undefined` with no row there; on the root,
// `version` is the whole's place in its logs (spec/LOG.md, "A whole resource's place"). `{ when }`
// waits (`get.4`; pick 8); `signal` and `timeout` end a wait `aborted`. `{ fresh: true }` (pick 6)
// always makes the trip, to the group's leader, which answers once it holds every write answered
// before the `SUB` came.
import { on, rule } from './rule.ts'
import { type Store, freeze } from './data.ts'
import { type Step } from './codec/change.ts'
import { FeroError, refused } from './error.ts'
import { type Stop } from './world.ts'
import { listen, signalOf } from './ends.ts'
import { isFn, isLens, isPlainObject, optionsOf } from './lens.ts'
import { durationOf } from './duration.ts'

/** What a `get()` asks (spec/READS.md pick 7): its value, with its version or not; a test to wait for; what ends a wait. */
export interface GetOpts {
  readonly version: boolean
  /** The newest row there is: from the group's leader, or a handler's by a point asked now. */
  readonly fresh: boolean
  /** `get({ when })`'s test (`get.4`): read once it gives a truthy answer. */
  readonly when: ((value: unknown) => unknown) | null
  readonly signal: Stop | null
  /** In whole milliseconds. */
  readonly timeout: number | null
}

/** A `get()` with no options. */
export const PLAIN: GetOpts = Object.freeze({ version: false, fresh: false, when: null, signal: null, timeout: null })
/** `get({ version: true })`, as `set(fn)` reads its row. */
export const VERSIONED: GetOpts = Object.freeze({ ...PLAIN, version: true })

const OPTIONS = ['version', 'fresh', 'when', 'signal', 'timeout']
const TAKES = 'get() takes version: true, fresh: true, when: a function, signal: an AbortSignal and timeout: a Duration such as \'5s\'.'

/**
 * `get()`'s one option reader (spec/READS.md pick 7), which A9's handler reads take too: nothing,
 * or a plain object (its prototype `Object.prototype`, or none) of enumerable data properties
 * named `version`, `fresh`, `when`, `signal` and `timeout`, each `undefined` or its one form.
 * `when` beside `version` or `fresh` is `bad-arg`; so is `fresh` on the root (`root`): it has no
 * one leader to ask. Anything else is `bad-arg`. Off, `version` is read as absent (`get.3`).
 */
export const getArgs = (resource: string, args: readonly unknown[], root: boolean): GetOpts | FeroError => {
  const bad = (detail: string, hint = TAKES): FeroError => refused('bad-arg', resource, { detail, hint })
  const o = args[0]
  if (args.every((a) => a === undefined)) return PLAIN
  if (args.some((a, i) => i > 0 && a !== undefined) || !isPlainObject(o)) {
    return bad('an argument to get() that is not one options object', 'Call get() with nothing, or with one options object, such as { version: true }, { when } or { timeout: \'5s\' }.')
  }
  let version = false
  let fresh = false
  let when: ((value: unknown) => unknown) | null = null
  let signal: Stop | null = null
  let timeout: number | null = null
  const given = optionsOf(o, OPTIONS)
  if (typeof given === 'string') return bad(`get() option ${given}`)
  for (const [k, v] of Object.entries(given)) {
    if (k === 'version' || k === 'fresh') {
      if (v !== true) return bad(`get() given ${k}: ${typeof v === 'string' ? JSON.stringify(v.slice(0, 32)) : String(v)}`, `Pass ${k}: true, or leave it out.`)
      if (k === 'version') version = true
      else fresh = true
    } else if (k === 'when') {
      if (!isFn(v)) return bad(`a when that is ${isLens(v) ? 'a lens' : `of type ${typeof v}`}`, 'Pass when a function of the value that gives true once the wait is over.')
      when = v
    } else if (k === 'signal') {
      const sig = signalOf(resource, v)
      if (sig instanceof FeroError) return sig
      signal = sig
    } else {
      const ms = durationOf(resource, v, 'timeout')
      if (ms instanceof FeroError) return ms
      timeout = ms
    }
  }
  if (when !== null && (version || fresh)) {
    return bad(`get() given when beside ${version ? 'version' : 'fresh'}`, 'Wait with when alone; then read the version with get({ version: true }): when gives the value alone.')
  }
  if (fresh && root) return bad('get({ fresh: true }) of every row', 'Call it on a row\'s lens, get({ fresh: true }).')
  return { version: version && rule('get.3', on, false), fresh, when, signal, timeout }
}

/** The refusal of `get({ version: true })` on a room, a client's or a handler's (spec/GROUPED.md). */
export const roomVersion = (resource: string): FeroError => refused('bad-arg', resource, { detail: 'get({ version: true }) of every row of a partition', hint: 'Call it on a row\'s lens: a partition has no version of its own.' })

/** A read that waits, as its refusal says it. */
export type Wait = 'get()' | 'get({ when })' | 'past()'
/** The wait of a `get()`, with a `when` or none. */
export const waitOf = (when: boolean): Wait => (when ? 'get({ when })' : 'get()')

/** A read's wait ended by its signal (`ms` null) or by its timeout of `ms` (spec/READS.md pick 7). */
export const aborted = (resource: string, key: readonly Step[], what: Wait, ms: number | null): FeroError => refused('aborted', resource, {
  key: key.map(String),
  detail: `${what} ${ms === null ? 'ended by its signal' : `waited past its timeout of ${ms} ms`}`,
  hint: ms === null ? `Its signal was aborted: call ${what === 'past()' ? what : 'get()'} again with a signal that is not.` : `Call ${what === 'past()' ? what : 'get()'} again with a longer timeout, or with none.`,
})

/** How a `get()` that waits settles. */
export interface Ends<T> { readonly ok: (v: T) => void, readonly err: (e: unknown) => void }

/**
 * The ends of a wait, `what` (spec/READS.md pick 7), a client's or a handler's: `ok` and `err` as given, and
 * with a `signal` or a `timeout`, an end at either, which lets go of what the wait holds (`drop`)
 * and rejects `aborted`. Settled either way, its listener and its timer are dropped. `after` is a
 * timer on the caller's clock.
 */
export const endsOf = <T>(resource: string, after: (ms: number, fire: () => void) => () => void, opts: Pick<GetOpts, 'signal' | 'timeout'>, key: readonly Step[], what: Wait, drop: () => void, ok: (v: T) => void, err: (e: unknown) => void): Ends<T> => {
  const { signal, timeout } = opts
  if (signal === null && timeout === null) return { ok, err }
  let off = (): void => {}
  const end = (ms: number | null): void => {
    off()
    drop()
    err(aborted(resource, key, what, ms))
  }
  // The signal's one listener, shared with every read that names it (`link-ends.5`).
  const unlisten = listen(signal, null, () => { end(null) })
  const untime = timeout === null ? null : after(timeout, () => { end(timeout) })
  off = () => {
    off = () => {}
    unlisten?.()
    untime?.()
  }
  return { ok: (v) => { off(); ok(v) }, err: (e) => { off(); err(e) } }
}

/** A `get({ version: true })`'s answer: `{ value, version }`, or undefined with no row there; `NAMED` as `leafAt` gives it. */
export const withVersion = (row: unknown, path: readonly Step[], version: string | undefined): { value: unknown, version: string } | undefined | typeof NAMED => {
  if (row === undefined || version === undefined) return undefined
  const value = leafAt(freeze(row), path)
  return value === NAMED ? NAMED : Object.freeze({ value, version })
}

/** Whether the store answers: the partition is held on purpose here (`get.2`). Off, every get makes a trip. */
export const answersHere = (held: boolean): boolean => rule('get.2', () => held, false)

/** Whether a one-time read's row is kept in the store. It never is (`get.1`); off, it is. */
export const keepsRow = (): boolean => !rule('get.1', () => true, false)

/**
 * What a read gives where a step meets an array by a name, not an index's text (`lens.6`;
 * spec/READS.md pick 23): no value, and `bad-path` where it is read. The client sees the array
 * only when its rows come, so the test is here, in the read.
 */
export const NAMED: unique symbol = Symbol('fero.named')

/** An array index's text: 0, or no leading 0, below 2^32 - 1. `'01'`, `'-1'` and `'length'` are names. */
const INDEX = /^(?:0|[1-9]\d{0,9})$/

/**
 * The value at `path`, or at its steps past the first `from`, in a row, or undefined where a step
 * finds nothing. A step into an array by a name gives `NAMED` (`lens.6`); with `strict` false, it
 * reads as a field, as a log reader below a row reads it.
 */
export const leafAt = (row: unknown, path: readonly Step[], strict = true, from = 0): unknown => {
  let v = row
  for (let i = from; i < path.length; i++) {
    const s = path[i] as Step
    if (v === null || typeof v !== 'object') return undefined
    const own = Object.prototype.hasOwnProperty.call(v, s)
    // An array's own keys are its indexes and `length`, so only a miss or `length` may be a name.
    // Off, a name steps into an array as into an object: `length` reads its length.
    if (strict && (!own || s === 'length') && Array.isArray(v) && !(INDEX.test(String(s)) && Number(s) < 2 ** 32 - 1) && rule('lens.6', on, false)) return NAMED
    v = own ? (v as Record<string, unknown>)[String(s)] : undefined
  }
  return v
}

/** `lens.6`'s refusal of a read of `key`, the lens's row and its path. */
export const namedStep = (resource: string, key: readonly Step[]): FeroError =>
  refused('bad-path', resource, { key: key.map(String), detail: 'a read that steps into an array by a name', hint: 'Step into an array by an index, such as 0 or \'1\': a name such as length is no step into one.' })

/**
 * The value at `path` below a partition, from the store, frozen; `NAMED` as `leafAt` gives it. With
 * no groups the partition is the row; in groups the path's first step is the row's key in its room.
 */
export const valueHere = (store: Store, part: string, path: readonly Step[], strict = true): unknown =>
  (store.grouped ? leafAt(freeze(store.row(part, path[0] as string)), path, strict, 1) : leafAt(freeze(store.row(part)), path, strict))

/**
 * A plain object of the rows `each` puts, frozen with each row. Every key is an own property: the
 * one a plain assignment would not make so, `__proto__`, is defined.
 */
export const rowsObject = (each: (put: (key: string, row: unknown) => void) => void): Record<string, unknown> => {
  const out: Record<string, unknown> = {}
  each((key, row) => {
    if (key === '__proto__') Object.defineProperty(out, key, { value: freeze(row), enumerable: true })
    else out[key] = freeze(row)
  })
  return Object.freeze(out)
}

/** Every row of the store, or of its room `part`: undefined for a room with none. */
export const everyRow = (store: Store, part?: string): Record<string, unknown> | undefined => {
  if (part === undefined && store.grouped) return rowsObject((put) => { for (const p of store.parts()) put(p, everyRow(store, p)) })
  if (part !== undefined && !store.has(part)) return undefined
  return rowsObject((put) => { store.each((_p, key, row) => { put(key, row) }, part) })
}

/** The refusal of `what`, a read, where the resource keeps no rows (`stream-rows.2`). */
export const noRows = (resource: string, what: string): FeroError =>
  refused('no-rows', resource, { detail: `${what} on a resource opened with rows: false`, hint: 'A stream keeps no rows to read: read its records with changes().' })

/** The refusal of `get()` on the root with no whole resource held (7.3 item 6). */
export const notHeld = (resource: string): FeroError =>
  refused('not-held', resource, { detail: 'get() of every row with no whole resource held', hint: 'connect() the root and read its value, or open with hold: \'all\': a one-time read of every row is not built yet.' })

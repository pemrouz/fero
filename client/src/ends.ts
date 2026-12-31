// How a read ends (spec/READS.md pick 12; `link-ends.2`, `.3`, `.5`). The app's ends of a link
// are `disconnect()`, a signal, an `until`, a loop's end and the resource's `close()`; a
// `changes()` reader and a `get()` that waits take a signal the same way. A signal carries one
// `abort` listener however many reads name it: a map from the signal to its set of ends, an
// entry a read, the listener dropped with the last. An `until` target carries one close listener
// so. Each read keeps the drop `listen` gives it and calls it at its end, whichever end it is.
import { on, rule } from './rule.ts'
import { type Stop } from './world.ts'
import { type FeroError, refused } from './error.ts'

/** Whether `v` is an `AbortSignal`, as a read takes it: an `aborted` flag, and a listener it can put and drop. */
export const isSignal = (v: unknown): v is Stop =>
  typeof (v as Stop | null)?.aborted === 'boolean' && typeof (v as Stop).addEventListener === 'function' && typeof (v as Stop).removeEventListener === 'function'

/** A read's `signal` (spec/READS.md pick 7), else its `bad-arg`: `connect()`, `get()` and `changes()` take it so. */
export const signalOf = (resource: string, v: unknown): Stop | FeroError =>
  isSignal(v) ? v : refused('bad-arg', resource, { detail: 'a signal that is no AbortSignal', hint: 'Pass signal as an AbortController\'s signal.' })

/** What ends a read when it closes (API.md's `Closes`): a Node socket, stream or response, a `ws` socket, a WebSocket. */
type Once = { once(ev: 'close', fn: () => void): unknown }
export type Closes = (Once & { readonly destroyed: boolean, readonly method?: never }) | (Once & { readonly readyState: number }) | { close(): void, readonly readyState: number, onclose: unknown }

/** A target as `untilOf` took it, with what it is listened to by. */
type Emits = (ev: 'close', fn: () => void) => unknown
export type Target =
  | { readonly once: Emits, readonly off?: Emits, readonly removeListener?: Emits, readonly destroyed: boolean }
  | { readonly once: Emits, readonly off?: Emits, readonly removeListener?: Emits, readonly readyState: number }
  | { readonly close: () => void, readonly readyState: number, readonly onclose: unknown, readonly addEventListener: Emits, readonly removeEventListener: Emits }

const UNTIL = 'Pass until as what says it closed: a Node socket, stream or response, a ws socket or a WebSocket.'

/**
 * `until`'s target, by shape (`link-ends.3`): a Node socket, stream or response (`once` and
 * `destroyed`), a `ws` socket (`once` and `readyState`), a WebSocket (`close`, `readyState` and
 * `onclose`, listened to by `addEventListener`, which every WebSocket has). An HTTP request has a
 * `method` as text (a client's response has none): it may say it closed once
 * its body is read, while its client stays, so it is refused, as anything else is: `bad-target`.
 * Off, an HTTP request is taken as the stream it is.
 */
export const untilOf = (resource: string, what: string, v: unknown): Target | FeroError => {
  const u = v as Record<string, unknown> | null
  if (u === null || (typeof u !== 'object' && typeof u !== 'function')) return refused('bad-target', resource, { detail: `${what} given an until of type ${u === null ? 'null' : typeof u}`, hint: UNTIL })
  if (typeof u.method === 'string' && rule('link-ends.3', () => true, false)) {
    return refused('bad-target', resource, { detail: `${what} given an HTTP request as its until`, hint: 'Pass the response, or its socket: a request may say it closed once its body is read, while its client stays.' })
  }
  const node = typeof u.once === 'function' && (typeof u.destroyed === 'boolean' || typeof u.readyState === 'number')
  const browser = typeof u.close === 'function' && typeof u.readyState === 'number' && 'onclose' in u && typeof u.addEventListener === 'function'
  return node || browser ? u as Target : refused('bad-target', resource, { detail: `${what} given an until that says no close fero can hear`, hint: UNTIL })
}

/** Whether a target has closed, or is closing: a socket destroyed, or `readyState` 2 or 3. */
const shut = (u: Target): boolean => ('destroyed' in u && u.destroyed) || ('readyState' in u && typeof u.readyState === 'number' && u.readyState >= 2)

/** One thing listened to for every read that names it: their ends, and how to stop listening. */
interface Watch { readonly ends: Set<() => void>, readonly off: () => void }
const signals = new Map<object, Watch>()
const targets = new Map<object, Watch>()

/**
 * Adds `end` to the ends that `key` fires; the first puts its one listener (`link-ends.5`). Gives
 * the drop, which takes the listener off with the last end. Off, each end is listened to alone.
 */
const join = (map: Map<object, Watch>, key: object, listen: (fire: () => void) => () => void, end: () => void): () => void => {
  const shared = rule('link-ends.5', on, false)
  let w = shared ? map.get(key) : undefined
  if (w === undefined) {
    const ends = new Set<() => void>()
    w = { ends, off: listen(() => { for (const e of [...ends]) e() }) }
    if (shared) map.set(key, w)
  }
  const watch = w
  watch.ends.add(end)
  return () => {
    if (!watch.ends.delete(end) || watch.ends.size > 0) return
    if (map.get(key) === watch) map.delete(key)
    watch.off()
  }
}

/**
 * A read's signal and `until` (either may be null): `end` runs at the first of them. Gives the
 * drop that the read calls at whichever end comes (`link-ends.2`), or null with neither; with
 * one already aborted or closed, `end` runs now and none is listened to.
 */
export const listen = (signal: Stop | null, until: Target | null, end: () => void): (() => void) | null => {
  if (signal === null && until === null) return null
  if (signal?.aborted === true || (until !== null && shut(until))) {
    end()
    return null
  }
  const a = signal === null ? null : join(signals, signal, (fire) => {
    signal.addEventListener('abort', fire)
    return () => { signal.removeEventListener('abort', fire) }
  }, end)
  const b = until === null ? null : join(targets, until, (fire) => {
    if ('once' in until) {
      until.once('close', fire)
      return () => { (until.off ?? until.removeListener)?.call(until, 'close', fire) }
    }
    until.addEventListener('close', fire)
    return () => { until.removeEventListener('close', fire) }
  }, end)
  let dropped = false
  return () => {
    // Off, an end leaves the other ends' listeners on.
    if (dropped || !rule('link-ends.2', on, false)) return
    dropped = true
    a?.()
    b?.()
  }
}

// set(fn) on a client (spec/SURFACE.md 5.10 picks 3 to 7; API 3.7): read, call `fn` with what
// was read, write what it gives guarded by that read, and on a `conflict` read and call again.
//
// Each try reads as `get({ version: true })` reads: the store where the partition is held here,
// else a one-time read. `fn(now)` gets the frozen row or field, or `undefined` when there is none.
// `undefined` from `fn` writes nothing and answers `undefined`. Anything else is written as a
// set's value, `if: { version }` of the row it read, or `if: { absent: true }` when it read none
// (`write-surface.7`); on a field, `if: { equals: now }` of the value it read, or the field's
// absence when it read none (`write-surface.8`; spec/SURFACE.md 5.11). After a `conflict` the next read is at or past
// the refusal's `current`: a one-time read by `positions.2`, since the refusal's `current` is a
// position seen and every one-time read carries the slot's highest seen as its floor; a held row
// once its fold has passed it (`write-surface.9`). The eighth `conflict` gives up, as it came. The
// handle answers at the commit only, as a write's does.
import { rule } from './rule.ts'
import { type Parts, readVersionText } from './codec/version.ts'
import { FeroError, refused } from './error.ts'
import { type Handle } from './handle.ts'
import { depthOf, textKey } from './key.ts'
import { noWhile, optsOf } from './write.ts'
import { isFn } from './lens.ts'

/** The tries `set(fn)` makes before it gives up `conflict`: 8 writes sent (API 3.7). */
export const TRIES = 8

/** Where it says a promise an async `fn` gave was rejected (`fault.1`). */
export const ASYNC = 'set(fn)\'s async fn'

/** What `set(fn)` asks of its client. */
export interface SetFnHost {
  /**
   * Reads the row, or the field, as `get({ version: true })` does: `{ value, version }`, or
   * undefined when the row is missing. It is at or past every position this process has seen
   * in the row's slot (`positions.2`), a refusal's `current` among them.
   */
  read(): Promise<unknown>
  /**
   * Where a selection here holds the row and its fold has not reached `at`, waits until it has
   * and then calls `go`, or `stop` with why it never will: true when it waits.
   */
  wait(at: Parts, go: () => void, stop: (e: unknown) => void): boolean
  /** Writes `value` as a set does, with `cond` as its `if`, and what is left of its `timeout`; `told` at its end. An error when refused at issue. */
  write(value: unknown, cond: unknown, told: (ok: boolean, value: unknown) => void): Error | null
  /** `fire` is called after `ms`, unless what it gives back is called first. A handler has none: it takes no `timeout`. */
  after?(ms: number, fire: () => void): () => void
  /** The `set(fn)` has ended. */
  over(): void
  /** What no one will read, as one line of the fault printer: where, and what was thrown. */
  print(where: string, e: unknown): void
}

/**
 * `set(fn)`'s options (5.10 pick 6): as a write's, but for `from`, which is `bad-arg` since
 * `set(fn)` takes no mark (`srchi-marks.15`, its `set(fn)` half), and `if`, which is `bad-arg`
 * since `set(fn)` makes its own guard. Gives its `timeout` when they pass.
 */
const setFnOpts = (resource: string, opts: unknown, field: boolean): number | undefined | FeroError => {
  const o = optsOf(resource, opts, field)
  if (o instanceof FeroError) return o
  // Off, a from is let through and left unread.
  if (o.from !== undefined && rule('srchi-marks.15', () => true, false)) {
    return refused('bad-arg', resource, { detail: 'a from on set(fn)', hint: 'Leave from out: set(fn) takes no mark.' })
  }
  if (o.cond !== undefined) {
    return refused('bad-arg', resource, { detail: 'an if on set(fn)', hint: 'Leave if out: set(fn) makes its own guard from what it read.' })
  }
  // Not built with set(fn) (spec/SURFACE.md 5.13): each try writes with its guard alone.
  if (o.ttl !== undefined) {
    return refused('bad-arg', resource, { detail: 'a ttl on set(fn)', hint: 'Leave ttl out of set(fn): set the row with a value to give it a ttl.' })
  }
  // Nor a tie (5.17 pick 1).
  return o.tie ? noWhile(resource, undefined, 'set(fn)') : o.timeout
}

/** `set(fn)`'s checks at issue: its options, then its key, checked as a write's is. */
export const setFnAtIssue = (resource: string, steps: readonly unknown[], opts: unknown): Exclude<ReturnType<typeof textKey>, FeroError> & { readonly timeout: number | undefined } | FeroError => {
  const timeout = setFnOpts(resource, opts, steps.length > depthOf(resource))
  if (timeout instanceof FeroError) return timeout
  const key = textKey(resource, steps, { type: 'update', value: undefined }, 'set(fn)')
  return key instanceof FeroError ? key : { ...key, timeout }
}

/** A refusal's `current` as a position, or null when it names none. */
const currentOf = (e: FeroError): Parts | null => {
  const c = e.current
  return c === undefined ? null : readVersionText(c)
}

/** What `fn` makes of `now`, to write at `key`, `undefined` for no write; or what the `set(fn)` ends with. */
export const valueFrom = (resource: string, key: readonly string[], fn: (now: unknown) => unknown, now: unknown, print: SetFnHost['print']): { value: unknown } | { error: unknown } => {
  let value: unknown
  try {
    value = fn(now)
  } catch (error) {
    return { error }
  }
  if (isFn(value)) return { error: refused('bad-arg', resource, { key, detail: 'set(fn) whose fn gave a function', hint: 'Give back the new value from fn, or undefined to write nothing.' }) }
  if (!(value instanceof Promise)) return { value }
  // An async fn gives a promise, which is no value: refused as the codec would refuse it,
  // with a hint that names it. No one reads the promise, so a rejection of it is printed,
  // never left unhandled to stop the process (`fault.1`; off, it is left so).
  const left = value
  rule('fault.1', () => { left.then(undefined, (e: unknown) => { print(ASYNC, e) }) })
  return { error: refused('unencodable', resource, { key, detail: 'set(fn) whose fn gave a promise', hint: 'Give back the new value itself, not a promise: fn cannot be async.' }) }
}

/**
 * Runs one `set(fn)` of `key` to its end on `handle`: its tries, each a read, a call of `fn` and
 * a write. `field`: the key names a field of its row. `timeout`: how long its caller waits, one time
 * for every try (spec/SURFACE.md 5.10 pick 12).
 */
export const runSetFn = (resource: string, key: readonly string[], field: boolean, fn: (now: unknown) => unknown,
  host: SetFnHost, handle: Handle<unknown>, timeout?: number): void => {
  // Off, the first conflict gives up.
  const most = rule('write-surface.7', () => TRIES, 1)
  // A field is guarded by what it read of itself: `equals` of its value, or its absence; off, by
  // its row's version, as a row is.
  const byField = field && rule('write-surface.8', () => true, false)
  let tries = 0
  // A write out has what is left of the time as its own `timeout`, and ends by it.
  let out = false
  const untime = timeout === undefined ? undefined : host.after?.(timeout, () => {
    if (!out) end(false, refused('timeout', resource, { key, detail: 'set(fn) past its timeout, with no write of it out', hint: 'Nothing was written: call it again with a longer timeout, or with none.' }))
  })
  const end = (ok: boolean, value: unknown): void => {
    if (handle.settled) return
    untime?.()
    host.over()
    handle.end(ok, value)
  }
  const readNow = (): void => {
    if (handle.settled) return
    host.read().then(take, (e: unknown) => { end(false, e) })
  }
  // A read the fold lets go is made in a later microtask, once the frame is folded, so no read
  // is made inside the fold.
  const readLater = (): void => { void Promise.resolve().then(readNow) }
  const read = (current: Parts | null): void => {
    // Where a selection here holds the row, wait until its fold has passed the conflict's current,
    // so the store answers and no trip is made. Off, read at once: the store is behind the
    // position seen, so the read is a trip, still at or past current (`positions.2`).
    if (current !== null && rule('write-surface.9', () => host.wait(current, readLater, (e) => { end(false, e) }), false)) return
    readNow()
  }
  const take = (got: unknown): void => {
    if (handle.settled) return
    const row = got as { value: unknown, version: string } | undefined
    const now = row?.value
    const made = valueFrom(resource, key, fn, now, host.print)
    if ('error' in made || made.value === undefined) {
      end(!('error' in made), 'error' in made ? made.error : undefined)
      return
    }
    const { value } = made
    // The value read goes back as the guard's operand: frozen, so fn cannot have changed it.
    const cond = byField ? (now === undefined ? { absent: true } : { equals: now }) : row === undefined ? { absent: true } : { version: row.version }
    tries++
    out = true
    const refusal = host.write(value, cond, (ok, answer) => {
      out = false
      if (ok) end(true, answer)
      else if (answer instanceof FeroError && answer.code === 'conflict' && tries < most) {
        const current = currentOf(answer)
        // Read again in a later microtask, outside the turn that took the answer.
        void Promise.resolve().then(() => { read(current) })
      } else end(false, answer)
    })
    if (refusal !== null) end(false, refusal)
  }
  read(null)
}

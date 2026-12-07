// `get()` (client DESIGN 2.9; 2.14 pick 15): a value read once.
//
// On a row or a field, the store answers, with no trip (`get.2`), where the partition is held
// on purpose here (its own selection's subscription goes on, or the whole resource's picture of
// its group is in and its subscription there has not stopped) and the holder's place for the
// slot is at or past the floor, the highest position this process has seen there (M-mono).
// Else one `SUB` of selector 3, a one-time read, goes to a copy of the partition's group with
// that floor as its cursor (`positions.2`): its picture is the answer, `END end` follows it, and
// nothing is kept (`get.1`, `subscribe.28`). On the root, the ready whole's rows once its place
// is at the floor in every slot; refused `not-held` with no whole ready, or where a stopped
// group is behind the floor. select.ts decides, sends and reads the frames; this file holds the
// checks and the two rules. `get`'s options are not built (2.11).
import { rule } from './rule.ts'
import { type Store, freeze } from './data.ts'
import { type Step } from './codec/change.ts'
import { type FeroError, refused } from './error.ts'

/** `get()`'s arguments: none, else `bad-arg` (2.11). */
export const getArgs = (resource: string, args: readonly unknown[]): FeroError | null =>
  args.some((a) => a !== undefined)
    ? refused('bad-arg', resource, { detail: 'an argument to get()', hint: 'Call get() with nothing: its options are not built yet.' })
    : null

/** Whether the store answers: the partition is held on purpose here (`get.2`). Off, every get makes a trip. */
export const answersHere = (held: boolean): boolean => rule('get.2', () => held, false)

/** Whether a one-time read's row is kept in the store. It never is (`get.1`); off, it is. */
export const keepsRow = (): boolean => !rule('get.1', () => true, false)

/** The value at `path` in a row, or undefined where a step finds nothing. */
export const leafAt = (row: unknown, path: readonly Step[]): unknown => {
  let v = row
  for (const s of path) {
    if (v === null || typeof v !== 'object') return undefined
    v = Object.prototype.hasOwnProperty.call(v, s) ? (v as Record<string, unknown>)[String(s)] : undefined
  }
  return v
}

/** The value of a row's field, or of the row, from the store, frozen. */
export const valueHere = (store: Store, key: string, path: readonly Step[]): unknown => leafAt(freeze(store.row(key)), path)

/**
 * A plain object of every row the store holds, frozen with each row: a ready whole resource's
 * `get()`. A key is set as an own property, so a key such as `__proto__` is a row, not the
 * object's prototype.
 */
export const everyRow = (store: Store): Record<string, unknown> => {
  const out: Record<string, unknown> = {}
  for (const k of store.keys()) Object.defineProperty(out, k, { value: freeze(store.row(k)), enumerable: true, writable: false, configurable: false })
  return Object.freeze(out)
}

/**
 * The refusal of `get()` on the root with no whole resource held (7.3 item 6), or with one whose
 * subscription of group `stopped` stopped behind this process's floor there (2.14 pick 15's
 * recheck amendment).
 */
export const notHeld = (resource: string, stopped: number | null = null): FeroError =>
  stopped === null
    ? refused('not-held', resource, { detail: 'get() of every row with no whole resource held', hint: 'connect() the root and read its value: a one-time read of every row is not built yet.' })
    : refused('not-held', resource, {
      detail: `get() of every row: the whole resource's live link stopped for group ${stopped}, behind a position this process has seen there`,
      hint: 'connect() the root again: it takes the stopped group as a fresh picture, and get() answers once it is in.',
    })

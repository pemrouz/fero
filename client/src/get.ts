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
// checks and the rules. One option is built, `{ version: true }` (`get.3`; spec/SURFACE.md 5.5
// picks 1 to 3): on a row's or a field's lens the answer is `{ value, version }`, the row's
// version as text, from the store's version column where held and from the picture's row on a
// trip, or `undefined` with no row there. `{ fresh }` and `{ when }` are not built (2.11).
import { rule } from './rule.ts'
import { type Store, freeze } from './data.ts'
import { type Step } from './codec/change.ts'
import { type FeroError, refused } from './error.ts'

/** What a `get()` asks: its value alone, or its value with the row's version. */
export interface GetOpts { readonly version: boolean }

/**
 * Whether `o` is `{ version: true }`: a plain object (its prototype `Object.prototype`, or none)
 * whose one own key is `version`, an enumerable data property whose value is `true`. So an object
 * that inherits another option, a class's instance and a hidden `version` are not it.
 */
const versionOnly = (o: unknown): boolean => {
  if (o === null || typeof o !== 'object') return false
  const proto: unknown = Object.getPrototypeOf(o)
  if (proto !== Object.prototype && proto !== null) return false
  const keys = Reflect.ownKeys(o)
  if (keys.length !== 1 || keys[0] !== 'version') return false
  const d = Object.getOwnPropertyDescriptor(o, 'version')
  return d !== undefined && 'value' in d && d.value === true && d.enumerable === true
}

/**
 * `get()`'s arguments (spec/SURFACE.md 5.5 pick 3): none, or `{ version: true }` alone on a row's
 * or a field's lens (`get.3`); anything else is `bad-arg` (2.11). On the root (`root`) it is
 * refused too, as not built yet: what it answers there is open (spec/SURFACE.md 7.2 item 12).
 * Off, `{ version: true }` is read as no argument: the value alone.
 */
export const getArgs = (resource: string, args: readonly unknown[], root: boolean): GetOpts | FeroError => {
  const given = args.filter((a) => a !== undefined)
  if (given.length === 0) return { version: false }
  if (given.length === 1 && versionOnly(args[0])) {
    if (root) return refused('bad-arg', resource, { detail: 'get({ version: true }) of every row', hint: 'Call get({ version: true }) on a row\'s lens: on the root it is not built yet.' })
    return { version: rule('get.3', () => true, false) }
  }
  return refused('bad-arg', resource, { detail: 'an argument to get()', hint: 'Call get() with nothing, or with { version: true }: its other options are not built yet.' })
}

/** A `get({ version: true })`'s answer: `{ value, version }`, or undefined with no row there. */
export const withVersion = (row: unknown, path: readonly Step[], version: string | undefined): { value: unknown, version: string } | undefined =>
  row === undefined || version === undefined ? undefined : Object.freeze({ value: leafAt(freeze(row), path), version })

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

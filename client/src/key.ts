// A write's key at issue (client DESIGN 2.3): how many of its steps are its row, a step's one form,
// and the checks that refuse a bad key with nothing sent.
//
// A resource is held at depth 1: a key's first step is its row and its partition, the rest its
// field path. The names in `DEEP` are held at depth 2 (`record-key.1`). A number step becomes its
// text in every form, so an assignment, `lens.set(v)` and `f.set(path, v)` make one record
// (`write-surface.1`).
import { rule } from './rule.ts'
import { type ChangeType, type Step } from './codec/change.ts'
import { DEPTH_MAX } from './codec/value.ts'
import { FeroError, refused } from './error.ts'
import { nameBytes, pastCap } from './size.ts'

/** `Object.prototype`'s own names, as `wire`'s INHERITED lists them: a key the fold cannot take. */
// 'constructor' is not first: the clock lint reads a quoted 'constructor' just after [ as an index.
const INHERITED = new Set(['__defineGetter__', 'constructor', '__defineSetter__', 'hasOwnProperty', '__lookupGetter__',
  '__lookupSetter__', 'isPrototypeOf', 'propertyIsEnumerable', 'toString', 'valueOf', '__proto__', 'toLocaleString'])

/**
 * The names held at depth 2, a room's partition each row's first step
 * (spec/SURFACE.md 5.9, the client's room forms, item 3). No step builds a user resource's depth
 * yet, so only tests fill it; the package's entry does not export it.
 */
export const DEEP = new Set<string>()

/** How many steps of a key are its row: 2 for the names in `DEEP`, 1 for every other resource. */
export const depthOf = (resource: string): number => (DEEP.has(resource) ? 2 : 1)

/** A step as app code gave it, made a key's step: a number becomes its text (`write-surface.1`). */
export const stepOf = (s: unknown): unknown =>
  // Off, a number step stays a number.
  typeof s === 'number' ? rule<unknown>('write-surface.1', () => String(s), s) : s

/** The hint of every other way to write a whole room (`write-surface.5`; 7.3 item 21, the owner's to reword). */
export const ROOM_WAY = 'Write a room with room.set(rows) or room.remove(): a room is replaced or emptied whole.'

/** How deep a value nests: objects and arrays one inside another. Stops counting past the limit. */
const nestOf = (v: unknown, around = 0): number => {
  if (v === null || typeof v !== 'object' || around > DEPTH_MAX) return around
  let most = around + 1
  const items = Array.isArray(v) ? v : Object.getPrototypeOf(v) === Object.prototype || Object.getPrototypeOf(v) === null ? Object.values(v as object) : []
  for (const x of items) most = Math.max(most, nestOf(x, around + 1))
  return most
}

/** What a write asks: its type and value, as a verb or an assignment gave them. */
export interface WriteAsk { type: ChangeType, value: unknown }

/** A write's key: its row key and field path. */
export interface Key { rows: Step[], path: Step[], text: string[] }

/** The key of an ask that names no row, a root call's or a bare mark's: a new one each time, since its text reaches app code. */
export const noKey = (): Key => ({ rows: [], path: [], text: [] })

/** A step as text, as String gives it; one String cannot read (an object with no prototype) by its type. */
export const textOf = (s: unknown): string => {
  try {
    return String(s)
  } catch {
    return `(${typeof s})`
  }
}

/**
 * A write at the root (`write-surface.5`, its root half; spec/SURFACE.md 5.10 pick 2): `bad-path`,
 * its hint naming the ways. Off, the plain hint of `bad-path`.
 */
export const rootWrite = (resource: string): FeroError =>
  rule('write-surface.5', () => refused('bad-path', resource, {
    detail: 'a write at the root',
    hint: 'Write each row, or each room, on its own; to empty the whole resource, use fero.drop(name), which is not built yet.',
  }), refused('bad-path', resource, { detail: 'a write at the root' }))

/** Whether a step or a field's name is empty or one of Object.prototype's: no key holds it. */
export const badStep = (s: string): boolean => s === '' || INHERITED.has(s)

/**
 * Why the steps of a key are refused, or null: `made` are `steps`, as the app gave them, after
 * `stepOf`, and `text` their text. A write's key and a room's are read by it.
 */
export const stepFault = (resource: string, steps: readonly unknown[], made: readonly unknown[], text: readonly string[]): FeroError | null => {
  // A number step at or past 2^53, as the app gave it: two such numbers can be one number, so the step could
  // name another field or row on the server than the app meant (SHAPES 5.1). A text step of the same digits is the app's own word.
  if (steps.some((s) => typeof s === 'number' && Math.abs(s) >= 2 ** 53)) {
    return refused('invalid-key', resource, { key: text, detail: 'a number step at or past 2^53' })
  }
  for (const s of made) {
    if (typeof s !== 'string' && typeof s !== 'number') return refused('invalid-key', resource, { key: text, detail: `a step of ${typeof s}` })
    if (typeof s === 'string' && badStep(s)) return refused('invalid-key', resource, { key: text, detail: s === '' ? 'an empty step' : `the step ${s}` })
  }
  return null
}

/**
 * A write's key from its steps, and the checks at issue (`write-surface.3`): the root is
 * `bad-path`; an empty step, a step that is not text after `stepOf`, or one of Object.prototype's
 * names is `invalid-key`, and so is a number step at or past 2^53 as the app gave it (V5-61); a field write
 * whose path and value nest past 60 is `unencodable`.
 */
export const keyAtIssue = (resource: string, steps: readonly unknown[], ask: WriteAsk): Key | FeroError => {
  const depth = depthOf(resource)
  const made = steps.map(stepOf)
  // A step's text for a refusal: an object with no text form names its type, so nothing throws here.
  const text = made.map(textOf)
  // Off, nothing is checked at issue but what the codec refuses.
  const fault = rule('write-surface.3', () => {
    if (made.length === 0) return rootWrite(resource)
    if (made.length < depth) {
      const plain = refused('bad-path', resource, { key: text, detail: `a key of ${made.length} step, where a row of ${resource} takes ${depth}` })
      // A room's key, one step on a resource held at depth 2: its hint names the way to write a
      // room (`write-surface.5`, its room half; room.ts). Off, the plain bad-path, with no hint.
      return rule('write-surface.5', () => (made.length === 1 && depth === 2
        ? refused('bad-path', resource, { key: text, detail: 'a write of a whole room by a way other than room.set or room.remove', hint: ROOM_WAY })
        : plain), plain)
    }
    const bad = stepFault(resource, steps, made, text)
    if (bad !== null) return bad
    if (ask.type !== 'remove' && made.length - depth + nestOf(ask.value) > DEPTH_MAX) {
      return refused('unencodable', resource, { key: text, detail: 'a field write nested past 60' })
    }
    return null
  }, null)
  if (fault !== null) return fault
  return { rows: made.slice(0, depth) as Step[], path: made.slice(depth) as Step[], text }
}

/** The key of a row or a field this client reads (`where`), its steps all text: a number step names no row here. */
export const textKey = (resource: string, steps: readonly unknown[], ask: WriteAsk, where: string): { rows: string[], path: string[], text: string[] } | FeroError => {
  const key = keyAtIssue(resource, steps, ask)
  if (key instanceof FeroError) return key
  if (![...key.rows, ...key.path].every((s) => typeof s === 'string')) return refused('invalid-key', resource, { key: key.text, detail: `a number step in ${where}` })
  // The row goes out in a SUB: one that could not be put there is refused here, never in a drain,
  // where its throw would keep every later message of the client from leaving.
  const bytes = nameBytes(key.rows[0] as string)
  if (bytes === null) return refused('unencodable', resource, { key: key.text, detail: `a row key with no UTF-8 form in ${where}`, hint: 'Give a key of whole letters: this one holds half of a pair, as when text is cut inside an emoji.' })
  if (pastCap(resource, bytes, 0)) return refused('too-large', resource, { key: key.text, detail: `a row key past one frame in ${where}`, hint: 'Name the row with a shorter key: it must fit one frame.' })
  return key as { rows: string[], path: string[], text: string[] }
}

/** A read's key: none on the root; else a row and a path, checked as a write's key is. */
export const keyToRead = (resource: string, steps: readonly unknown[]): { rows: string[], path: string[] } | FeroError =>
  steps.length === 0 ? { rows: [], path: [] } : textKey(resource, steps, { type: 'remove', value: undefined }, 'a read')

/** A path for the array forms: an array, else `bad-path`. */
export const pathOf = (name: string, path: unknown): readonly unknown[] | FeroError =>
  Array.isArray(path) ? path : refused('bad-path', name, { detail: 'a path that is not an array', hint: 'Give the path as an array: f.set([k, \'field\'], v).' })

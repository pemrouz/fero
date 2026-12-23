// Ops (API.md 3.7 and 6; spec/SURFACE.md 5.6 picks 3 to 6 and 12): a value the leader works out
// on what a write's path holds at the log end, so a read-then-write needs no read here. The
// answer carries the result, `ack.value`.
//
// `op.incr(n, { min, max })` adds `n`, and with bounds is refused `conflict` when the sum would
// pass one; `op.max(x)` and `op.min(x)` keep the larger or the smaller. Each takes numbers, and
// the leader works them as JavaScript's numbers do. An op is a set's whole value, on a row's lens
// or a field's, in a verb, the array form or an assignment.
//
// An op does nothing until a write takes it, so `op.*` never throws: what it was given is checked
// where the write is issued (`opAtIssue`), as every other check at issue is, and a fault is
// `bad-arg` there, with nothing sent. Not built, each `bad-arg` with a hint that says so:
// `op.push` and `op.now` (5.6, held back 7), a text for `max` or `min` (held back 6). Also
// `bad-arg`: a bound that is not a number, a bounds object with another key, more arguments
// than the op takes, and an op inside a value.
//
// `op.merge(fields)` (since the merges' step, spec/SURFACE.md 5.9; `field-records.1`) sets each
// key of `fields` as a field of the row, all or none, or the whole row when there is none. Its
// one argument must be a plain object with a key (`bad-arg`), each key a step a field can take
// (`invalid-key`). It is taken on a row's lens only, and not as a batch's item yet: the write
// that takes it checks that (`mergeAtIssue`). Its answer carries no value (5.8 pick 15).
import { rule } from './rule.ts'
import type { Op as WireOp } from './codec/ask.ts'
import { FeroError, refused } from './error.ts'
import type { Change } from './codec/change.ts'
import { INHERITED, type Key, keyAtIssue } from './key.ts'

/** An op's name, as API.md 6 declares them. */
export type OpName = 'incr' | 'push' | 'merge' | 'max' | 'min' | 'now'

/** What a write takes from an op: its bytes' kind and bounds, and its operand, the change's value. */
export interface OpAtIssue { op: WireOp, operand: unknown }

/** An op as app code holds it: frozen, read only by the write it is given to. */
export class Op {
  readonly __op: OpName
  readonly #args: readonly unknown[]

  constructor(name: OpName, args: readonly unknown[]) {
    this.__op = name
    this.#args = Object.freeze([...args])
    Object.freeze(this)
  }

  /** What it was given, for the write that takes it. */
  static args(o: Op): readonly unknown[] { return o.#args }

  get [Symbol.toStringTag](): string { return 'fero.op' }
}

/** Whether `v` is an op. */
export const isOp = (v: unknown): v is Op => v instanceof Op

/** The ops, as values: `set(op.incr(-1, { min: 0 }))`. */
export const op = Object.freeze({
  incr: (...args: unknown[]): Op => new Op('incr', args),
  push: (...args: unknown[]): Op => new Op('push', args),
  merge: (...args: unknown[]): Op => new Op('merge', args),
  max: (...args: unknown[]): Op => new Op('max', args),
  min: (...args: unknown[]): Op => new Op('min', args),
  now: (...args: unknown[]): Op => new Op('now', args),
}) as {
  incr(n: number, bounds?: { min?: number, max?: number }): Op
  push(...items: unknown[]): Op
  merge(fields: Record<string, unknown>): Op
  max(x: number | string): Op
  min(x: number | string): Op
  now(plus?: unknown): Op
}

/** A bound, boxed for the bytes, or null when it is not given. A FeroError when it is not a number. */
const boundOf = (resource: string, bounds: Record<string, unknown>, name: 'min' | 'max'): { value: number } | null | FeroError => {
  const b = bounds[name]
  if (b === undefined) return null
  if (typeof b !== 'number') return refused('bad-arg', resource, { detail: `op.incr's ${name} of ${typeof b}`, hint: `Give op.incr a ${name} that is a number.` })
  return { value: b }
}

/**
 * What a write takes from `value`, its whole value at issue: null when it is no op, else the op's
 * kind and bounds and its operand, or `bad-arg` for anything not built or an op does not take
 * (5.6 pick 12).
 */
export const opAtIssue = (resource: string, value: unknown): OpAtIssue | FeroError | null => {
  if (!isOp(value)) return null
  const name = value.__op
  const args = Op.args(value)
  const notBuilt = (what: string, hint: string): FeroError => refused('bad-arg', resource, { detail: what, hint })
  switch (name) {
    case 'incr': {
      const [n, bounds] = args
      if (args.length > 2) return notBuilt('op.incr with more than two arguments', 'Give op.incr a number, and bounds if you need them: op.incr(n, { min, max }).')
      if (typeof n !== 'number') return notBuilt(`op.incr of ${typeof n}`, 'Give op.incr a number.')
      if (bounds === undefined) return { op: { kind: 'add' }, operand: n }
      if (bounds === null || typeof bounds !== 'object' || Object.getPrototypeOf(bounds) !== Object.prototype) {
        return notBuilt('op.incr\'s bounds that are not an object', 'Give op.incr its bounds as { min, max }, each a number.')
      }
      const other = Object.keys(bounds).find((k) => k !== 'min' && k !== 'max')
      if (other !== undefined) return notBuilt(`op.incr's bound ${other}`, 'Give op.incr its bounds as { min, max }: it takes no other key.')
      const min = boundOf(resource, bounds as Record<string, unknown>, 'min')
      if (min instanceof FeroError) return min
      const max = boundOf(resource, bounds as Record<string, unknown>, 'max')
      if (max instanceof FeroError) return max
      // Bounds with neither given bound nothing: the plain add.
      if (min === null && max === null) return { op: { kind: 'add' }, operand: n }
      return { op: { kind: 'bounded', min, max }, operand: n }
    }
    case 'max':
    case 'min': {
      const [x] = args
      if (args.length !== 1) return notBuilt(`op.${name} with ${args.length} arguments`, `Give op.${name} one number.`)
      if (typeof x === 'string') return notBuilt(`op.${name} of a text`, `Give op.${name} a number: on a text it is not built yet.`)
      if (typeof x !== 'number') return notBuilt(`op.${name} of ${typeof x}`, `Give op.${name} a number.`)
      return { op: { kind: name }, operand: x }
    }
    case 'merge': {
      const [fields] = args
      if (args.length !== 1) return notBuilt(`op.merge with ${args.length} arguments`, 'Give op.merge one object of the fields to set: op.merge({ name, age }).')
      const proto: unknown = fields !== null && typeof fields === 'object' ? Object.getPrototypeOf(fields) : undefined
      if (proto !== Object.prototype && proto !== null) {
        return notBuilt('op.merge of a value that is not a plain object', 'Give op.merge one object of the fields to set: op.merge({ name, age }).')
      }
      const keys = Object.keys(fields as object)
      if (keys.length === 0) return notBuilt('op.merge of an object with no key', 'Give op.merge at least one field to set.')
      const bad = keys.find((k) => k === '' || INHERITED.has(k))
      if (bad !== undefined) return refused('invalid-key', resource, { detail: bad === '' ? 'op.merge of an empty key' : `op.merge of the key ${bad}` })
      return { op: { kind: 'merge' }, operand: fields }
    }
    default:
      return notBuilt(`op.${name}`, `Use op.incr, op.max, op.min or op.merge: op.${name} is not built yet.`)
  }
}

/** Whether a value holds an op inside it, in a plain object or an array, at any depth up to 61. */
export const holdsOp = (v: unknown, depth = 0): boolean => {
  if (isOp(v)) return true
  if (v === null || typeof v !== 'object' || depth > 61) return false
  const proto: unknown = Object.getPrototypeOf(v)
  if (proto === Array.prototype) return (v as unknown[]).some((x) => holdsOp(x, depth + 1))
  if (proto === Object.prototype || proto === null) return Object.values(v as object).some((x) => holdsOp(x, depth + 1))
  return false
}

/**
 * Where a merge is taken (spec/SURFACE.md 5.9, what changed, item 1): on a row's lens, its key no
 * longer than a row's, and not as a batch's item. Null when `made` is no merge or is taken here.
 */
export const mergeAtIssue = (resource: string, made: OpAtIssue | null, field: boolean, item: boolean): FeroError | null => {
  if (made?.op.kind !== 'merge') return null
  if (field) return refused('bad-arg', resource, { detail: 'op.merge on a field', hint: 'Merge into a row: set(op.merge(fields)) on the row\'s lens.' })
  if (item) return refused('bad-arg', resource, { detail: 'op.merge as a batch item', hint: 'Write a merge on its own: in a batch it is not built yet.' })
  return null
}

/**
 * `field-ttl` for a merge with a ttl (`field-records.2`; spec/SURFACE.md 5.13 picks 9 and 12): a
 * merge makes field records, and a lifetime is a row's. Null when `made` is no merge or there is
 * no ttl. Off, the ttl goes with the merge, for the leader to refuse.
 */
export const ttlOnMerge = (resource: string, made: OpAtIssue | null, ttl: number | undefined, key: readonly string[]): FeroError | null =>
  made?.op.kind === 'merge' && ttl !== undefined && rule('field-records.2', () => true, false)
    ? refused('field-ttl', resource, { key, detail: 'a ttl on op.merge', hint: 'Set the ttl with a whole-row set: a merge writes fields, and a field takes no ttl.' })
    : null

/**
 * What one write changes, checked at issue: its op, when its value is one, whose operand is then
 * the change's value; its key; and a merge's place and ttl. A FeroError at the first that is wrong.
 */
export const changeAtIssue = (resource: string, steps: readonly unknown[], type: 'update' | 'remove', value: unknown, ttl: number | undefined):
{ key: Key, change: Change, op: WireOp | undefined } | FeroError => {
  const made = type === 'update' ? opAtIssue(resource, value) : null
  if (made instanceof FeroError) return made
  const set = made === null ? value : made.operand
  const key = keyAtIssue(resource, steps, { type, value: set })
  if (key instanceof FeroError) return key
  // A merge on a row's lens only (spec/SURFACE.md 5.9, what changed, item 1).
  const merged = mergeAtIssue(resource, made, key.path.length > 0, false)
  if (merged !== null) return merged
  // A merge makes field records, so its ttl is a field's (spec/SURFACE.md 5.13 picks 9 and 12).
  const tied = ttlOnMerge(resource, made, ttl, key.text)
  if (tied !== null) return tied
  return { key, change: { type, rows: key.rows, path: key.path, at: null, value: type === 'remove' ? undefined : set }, op: made?.op }
}

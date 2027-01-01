// What a write or a batch's item changes, checked where it is issued (spec/SURFACE.md 5.6 pick 12):
// its op (op.ts), when its value is one, its key, and what the two may not do together. A fault is
// `bad-arg`, with nothing sent, a merge's key a field cannot take `invalid-key`. A text for
// `op.max` or `op.min` is not built (5.6, held back 6): `bad-arg`.
import { rule } from './rule.ts'
import { durationOf } from './duration.ts'
import type { Op as WireOp } from './codec/ask.ts'
import { FeroError, refused } from './error.ts'
import type { Change } from './codec/change.ts'
import { type Held, type Key, badStep, keyAtIssue } from './key.ts'
import { holds } from './lens.ts'
import { Op, isOp } from './op.ts'

/** What a write takes from an op: its bytes' kind and bounds, and its operand, the change's value. */
export interface OpAtIssue { op: WireOp, operand: unknown }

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
      const bad = keys.find(badStep)
      if (bad !== undefined) return refused('invalid-key', resource, { detail: bad === '' ? 'op.merge of an empty key' : `op.merge of the key ${bad}` })
      return { op: { kind: 'merge' }, operand: fields }
    }
    case 'push':
      if (args.length === 0) return notBuilt('op.push with no item', 'Give op.push the items to put at the array\'s end: op.push(a, b).')
      if (args.includes(undefined)) return notBuilt('op.push of undefined', 'Give op.push items with a value: null, where there is none.')
      return { op: { kind: 'push' }, operand: args }
    case 'now': {
      const [plus] = args
      if (args.length > 1) return notBuilt(`op.now with ${args.length} arguments`, 'Give op.now nothing, or how much later: op.now(\'30s\').')
      const ms = plus === undefined || plus === 0 ? 0 : durationOf(resource, plus, 'time for op.now')
      return ms instanceof FeroError ? ms : { op: { kind: 'now' }, operand: ms }
    }
  }
}

/** Whether a value holds an op inside it, in a plain object or an array, at any depth up to 61. */
export const holdsOp = (v: unknown): boolean => holds(v, isOp)

/**
 * Whether an op makes a record for each part of its operand, on what is there: a merge a key's, a
 * push an item's. Those are fields' records, so such a write takes no row's `ttl` or `while`.
 */
export const inParts = (op: WireOp | undefined): boolean => op?.kind === 'merge' || op?.kind === 'push'

/**
 * What one write or a batch's item changes, checked at issue: its op, when its value is one, whose
 * operand is then the change's value; its key; a merge's place, a row's lens (spec/SURFACE.md 5.9,
 * merges, item 1); and that no merge or push has a `ttl`, `field-ttl` (`field-records.2`; 5.13
 * picks 9 and 12; off, the leader refuses it). A FeroError at the first that is wrong.
 */
export const changeAtIssue = (on: Held, steps: readonly unknown[], type: 'update' | 'remove', value: unknown, ttl: boolean):
{ key: Key, change: Change, op: WireOp | undefined } | FeroError => {
  const resource = on.name
  const made = type === 'update' ? opAtIssue(resource, value) : null
  if (made instanceof FeroError) return made
  const set = made === null ? value : made.operand
  const key = keyAtIssue(on, steps, { type, value: set })
  if (key instanceof FeroError) return key
  if (made?.op.kind === 'merge' && key.path.length > 0) {
    return refused('bad-arg', resource, { detail: 'op.merge on a field', hint: 'Merge into a row: set(op.merge(fields)) on the row\'s lens.' })
  }
  if (ttl && inParts(made?.op) && rule('field-records.2', () => true, false)) {
    const what = `op.${made?.op.kind}`
    return refused('field-ttl', resource, { key: key.text, detail: `a ttl on ${what}`, hint: `Set the ttl with a whole-row set: ${what} writes fields, and a field takes no ttl.` })
  }
  return { key, change: { type, rows: key.rows, path: key.path, at: null, value: type === 'remove' ? undefined : set }, op: made?.op }
}

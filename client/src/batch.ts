// A batch at issue and at its answer (spec/SURFACE.md 5.8 picks 1, 2, 9 and 10; API 3.6): several
// changes to one partition, judged as one by the leader, all or none (`writer-judging.6`).
//
// `f.batch(writes, opts)` takes a list of items, each `{ key, value }` or `{ key, remove: true }`,
// with `if` and, on a row, `ttl`. Everything is checked where it is issued, and nothing is sent
// on a refusal: a list that is not an array, an item that is not a plain object, that has another
// key, both `value` and `remove` or neither, `bad-arg`; each key as a write's is (`write-surface.3`);
// items in two partitions, `cross-partition` (`write-surface.6`); `from` in the options, `bad-arg`,
// since a batch takes no mark (`srchi-marks.15`); `once`, `timeout` and a row item's `while`,
// `bad-arg`, not built yet, as a write's options are; a field item's `ttl` or `while`,
// `field-ttl` (`field-records.2`); an op as an item's whole value, as on a `set`. A row item's
// `ttl` (since A3's ttl step; spec/SURFACE.md 5.13 pick 12) is read as a set's, and a remove
// item's is `bad-arg`. A list of no item answers `[]` and sends nothing; a list of one goes as
// that one write.
//
// Two items or more are encoded once together (`encodeAskItems`) and go as one ask of that count,
// with one number in the stream (pick 1). The done answer carries, in field 10, a list with one
// entry an item, in the batch's order: the item's version as a position's bytes and, for an op,
// its result (pick 2). So each `Ack` has its own version, and only an op's its value. A repeat's
// answer, from the leader's kept answer, carries the last item's version alone: each `Ack` then
// has no version (spec/SURFACE.md 7.3 item 16).
import { rule } from './rule.ts'
import { Reader, Refused, varintLen } from './codec/num.ts'
import { type AskBody, type AskWrite, type Guard, type Op, encodeAskItems } from './codec/ask.ts'
import { type Change } from './codec/change.ts'
import { readPosition, versionText } from './codec/version.ts'
import { FeroError, refused } from './error.ts'
import { type Key, keyAtIssue } from './key.ts'
import { TTL_MORE, changeBytes, pastCap, pastRoom } from './size.ts'
import { durationOf, guardOf } from './write.ts'
import { holdsOp, mergeAtIssue, opAtIssue } from './op.ts'
import { isLens } from './lens.ts'

/** One item of a batch, checked: its key, its change, its guard, its op and its row's ttl in milliseconds. */
export interface BatchItem { key: Key, change: Change, guard: Guard, op?: Op, ttl?: number }

/** A batch, checked at issue: its items, and, for two or more, their body encoded once. */
export interface Batched { items: BatchItem[], body: AskBody | null }

/** The keys an item may hold: `while` only so a field item's is `field-ttl` (pick 10). */
const ITEM_KEYS: ReadonlySet<string> = new Set(['key', 'value', 'remove', 'if', 'ttl', 'while'])

/** The hint of an item that is not one. */
const ITEM_HINT = 'Give each item as { key, value } or { key, remove: true }, with an if when it needs a guard.'

/** The options a batch takes: none is built yet, and `from` never is (`srchi-marks.15`). */
const batchOpts = (resource: string, opts: unknown): FeroError | null => {
  if (opts === undefined) return null
  if (opts === null || typeof opts !== 'object') return refused('bad-arg', resource, { detail: 'options that are not an object' })
  const keys = Object.keys(opts)
  // Off, a from is let through and left unread: the batch goes unmarked.
  if (rule('srchi-marks.15', () => keys.includes('from'), false)) {
    return refused('bad-arg', resource, { detail: 'a from on a batch', hint: 'Write a marked write on its own: a batch takes no mark.' })
  }
  for (const k of keys) {
    if (k === 'from') continue
    return refused('bad-arg', resource, { detail: `the option ${k}`, hint: `Leave ${k} out: it is not built yet.` })
  }
  return null
}

/** One item, checked as a write is (pick 9): its shape, its key, its options, its value. */
const itemOf = (resource: string, x: unknown): BatchItem | FeroError => {
  if (x === null || typeof x !== 'object' || Array.isArray(x) || isLens(x)) {
    return refused('bad-arg', resource, { detail: 'a batch item that is not an object', hint: ITEM_HINT })
  }
  const o = x as Record<string, unknown>
  for (const k of Object.keys(o)) {
    if (!ITEM_KEYS.has(k)) return refused('bad-arg', resource, { detail: `a batch item's key ${k}`, hint: ITEM_HINT })
  }
  const hasValue = Object.hasOwn(o, 'value')
  const hasRemove = Object.hasOwn(o, 'remove')
  if (hasValue === hasRemove) {
    return refused('bad-arg', resource, { detail: hasValue ? 'a batch item with both value and remove' : 'a batch item with neither value nor remove', hint: ITEM_HINT })
  }
  if (hasRemove && o['remove'] !== true) return refused('bad-arg', resource, { detail: 'a batch item whose remove is not true', hint: ITEM_HINT })
  const steps = o['key']
  if (!Array.isArray(steps)) {
    return refused('bad-path', resource, { detail: 'a batch item\'s key that is not an array', hint: 'Give each item\'s key as an array: { key: [k, \'field\'], value }.' })
  }
  const type = hasRemove ? 'remove' : 'update'
  const value = o['value']
  if (type === 'update' && typeof value === 'function' && !isLens(value)) {
    return refused('bad-arg', resource, { detail: 'a batch item\'s value that is a function', hint: 'Give each item a value: a function goes to set(fn), outside a batch.' })
  }
  const made = type === 'update' ? opAtIssue(resource, value) : null
  if (made instanceof FeroError) return made
  const set = made === null ? value : made.operand
  const key = keyAtIssue(resource, steps, { type, value: set })
  if (key instanceof FeroError) return key
  // A field item's ttl or while is field-ttl before it is looked at as not built (pick 10).
  const field = key.path.length > 0
  // A merge as an item is not built yet (spec/SURFACE.md 5.9, what changed, item 1).
  const merged = mergeAtIssue(resource, made, field, true)
  if (merged !== null) return merged
  for (const k of ['ttl', 'while']) {
    if (!Object.hasOwn(o, k)) continue
    if (field && rule('field-records.2', () => true, false)) {
      return refused('field-ttl', resource, { key: key.text, detail: `${k} on a field item`, hint: `A ${k} is a row's: a field takes none.` })
    }
    if (k === 'ttl') continue
    return refused('bad-arg', resource, { key: key.text, detail: `a batch item's ${k}`, hint: `Leave ${k} out: it is not built yet.` })
  }
  // A row item's ttl (since A3's ttl step; spec/SURFACE.md 5.13 pick 12), as a set's.
  let ttl: number | undefined
  if (Object.hasOwn(o, 'ttl')) {
    if (type === 'remove') return refused('bad-arg', resource, { key: key.text, detail: 'a ttl on a remove item', hint: 'Leave ttl out of a remove: a ttl is a row\'s, given with its value.' })
    const d = durationOf(resource, o['ttl'])
    if (d instanceof FeroError) return d
    ttl = d
  }
  const guard = guardOf(resource, o['if'])
  if (guard instanceof FeroError) return guard
  const change: Change = { type, rows: key.rows, path: key.path, at: null, value: type === 'remove' ? undefined : set }
  const item: BatchItem = { key, change, guard }
  if (made !== null) item.op = made.op
  if (ttl !== undefined) item.ttl = ttl
  return item
}

/** One item as the codec writes it: its change, its guard, and its op and ttl when it has them. */
const askOf = (i: BatchItem): AskWrite => {
  const w: AskWrite = { change: i.change, guard: i.guard }
  if (i.op !== undefined) w.op = i.op
  if (i.ttl !== undefined) w.ttl = i.ttl
  return w
}

/** A batch's items encoded once together, as wire's `batch` reads them (pick 1); the codec's refusal thrown. */
export const encodeItems = (items: readonly BatchItem[]): AskBody => encodeAskItems(items.map(askOf))

/** Whether two keys' first steps, their partitions, are one (API 3.6). */
const samePartition = (a: Key, b: Key): boolean => a.rows[0] === b.rows[0]

/**
 * A batch at issue (pick 9): its options, its items checked in order, the first refusal given
 * back, then their partition, then, for two items or more, their one encode.
 */
export const batchAtIssue = (resource: string, writes: unknown, opts: unknown): Batched | FeroError => {
  if (!Array.isArray(writes)) {
    return refused('bad-arg', resource, { detail: 'a batch that is not an array', hint: 'Give batch() an array of items: f.batch([{ key: [k], value }]).' })
  }
  const bad = batchOpts(resource, opts)
  if (bad !== null) return bad
  const items: BatchItem[] = []
  for (const x of writes as unknown[]) {
    const item = itemOf(resource, x)
    if (item instanceof FeroError) return item
    items.push(item)
  }
  const first = items[0]
  // Off, items in two partitions go, in the first item's slot.
  if (first !== undefined && rule('write-surface.6', () => items.some((i) => !samePartition(i.key, first.key)), false)) {
    const other = items.find((i) => !samePartition(i.key, first.key)) as BatchItem
    return refused('cross-partition', resource, {
      detail: `items in the partitions ${String(first.key.text[0])} and ${String(other.key.text[0])}`,
      hint: 'Batch the changes of one partition: a batch is all or none in one partition, and across partitions there is no order.',
    })
  }
  if (items.length < 2) return { items, body: null }
  try {
    const body = encodeItems(items)
    // Its records past what an empty batch takes in, summed as the kernel reckons a batch taken
    // whole (`write-surface.4`; spec/SURFACE.md 5.10 pick 1). Off, only the frame's cap.
    const ops = items.filter((i) => i.op !== undefined).length
    const ttls = items.filter((i) => i.ttl !== undefined).length * TTL_MORE
    if (rule('write-surface.4', () => pastRoom(body.bytes.length, items.length, ops, () => items.reduce((n, i) => n + changeBytes(i.change), 0), ttls), false)) {
      return refused('too-large', resource, { detail: `a batch of ${items.length} items past the 1 MiB a batch holds`, hint: 'Write less in one batch: a batch holds at most 1 MiB.' })
    }
    // The count takes a byte in the head already; one of 128 items or more takes more.
    if (pastCap(resource, 2, body.bytes.length + varintLen(items.length) - 1)) {
      return refused('too-large', resource, { detail: `a batch of ${body.bytes.length} bytes, past one frame with its head`, hint: 'Write less in one batch: it must fit one frame.' })
    }
    return { items, body }
  } catch (e) {
    if (!(e instanceof Refused)) throw e
    const at = items.find((i) => holdsOp(i.change.value))
    if (at !== undefined) {
      return refused('bad-arg', resource, { key: at.key.text, detail: 'an op inside a value', hint: 'Give an op as an item\'s whole value: { key: [k, \'n\'], value: op.incr(1) }.' })
    }
    return refused('unencodable', resource, { detail: e.message })
  }
}

/**
 * The `Ack`s of a batch's done answer (pick 2): one an item, in its order, each with its key and
 * the batch's attempt. `list` is field 10's value, or null for a repeat's answer, whose `Ack`s
 * have no version (7.3 item 16). Null when the list is not one entry an item, each a position's
 * bytes and, maybe, a result: the caller's link fault.
 */
export const acksOf = <A>(keys: readonly (readonly string[])[], list: { value: unknown } | null,
  ack: (key: readonly string[], version: string | undefined, result: { value: unknown } | null) => A): A[] | null => {
  if (list === null) return keys.map((k) => ack(k, undefined, null))
  const v = list.value
  if (!Array.isArray(v) || v.length !== keys.length) return null
  const out: A[] = []
  for (let i = 0; i < keys.length; i++) {
    const e: unknown = v[i]
    if (!Array.isArray(e) || (e.length !== 1 && e.length !== 2) || !(e[0] instanceof Uint8Array)) return null
    const r = new Reader(e[0])
    let version: string
    try {
      const p = readPosition(r)
      if (!r.done()) return null
      version = versionText(p.epoch, p.seq)
    } catch (x) {
      if (x instanceof Refused) return null
      throw x
    }
    out.push(ack(keys[i] as readonly string[], version, e.length === 2 ? { value: e[1] } : null))
  }
  return out
}

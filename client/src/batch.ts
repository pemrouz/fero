// A batch at issue and at its answer (spec/SURFACE.md 5.8 picks 1, 2, 9 and 10; API 3.6): several
// changes to one partition, judged as one by the leader, all or none (`writer-judging.6`).
//
// `f.batch(writes, opts)` takes a list of items, each `{ key, value }` or `{ key, remove: true }`,
// with `if` and, on a row, `ttl`. Everything is checked where it is issued, and nothing is sent
// on a refusal: a list that is not an array, an item that is not a plain object, that has another
// key, both `value` and `remove` or neither, `bad-arg`; each key as a write's is (`write-surface.3`);
// items in two partitions, `cross-partition` (`write-surface.6`); `from` in the options, `bad-arg`,
// since a batch takes no mark (`srchi-marks.15`); `once`, `bad-arg`, not built yet,
// as a write's options are; a field item's `ttl` or `while`, `field-ttl` (`field-records.2`); an
// op as an item's whole value, as on a `set`. A row item's `ttl` (spec/SURFACE.md 5.13 pick 12)
// and `while: 'session'` (5.17 pick 1) are read as a set's, and a remove item's are `bad-arg`. A
// list of no item answers `[]` and sends nothing; a list of one goes as that one write.
//
// Two items or more are encoded once together (`encodeAskItems`) and go as one ask of that count,
// with one number in the stream (pick 1). The done answer carries, in field 10, a list with one
// entry an item, in the batch's order: the item's version as a position's bytes and, for an op,
// its result (pick 2). So each `Ack` has its own version, and only an op's its value. A repeat's
// answer says the same, read back from the log (pick 16). Two versions it may not know: a remove's
// of nothing whose row was written since, and, with no list, every one, once the log is cut.
import { rule } from './rule.ts'
import { Reader, Refused, varintLen } from './codec/num.ts'
import { type AskBody, encodeAskItems } from './codec/ask.ts'
import { type Parts, readPosition, versionText } from './codec/version.ts'
import { durationOf } from './duration.ts'
import { FeroError, refused } from './error.ts'
import { type Held, type Key } from './key.ts'
import { LinkFault } from './link.ts'
import { past } from './positions.ts'
import { pastCap, pastRoom } from './size.ts'
import { type Item, type NoTie, type Tally, askOf, guardOf, noWhile, timeoutAlone, whileOf } from './write.ts'
import { changeAtIssue, holdsOp, inParts } from './change.ts'
import { isFn, isLens } from './lens.ts'

/** A batch, checked at issue: its items, and, for two or more, their body encoded once; and its `timeout`. */
export interface Batched { items: Item[], body: AskBody | null, timeout: number | undefined }

/** The keys an item may hold. */
const ITEM_KEYS: ReadonlySet<string> = new Set(['key', 'value', 'remove', 'if', 'ttl', 'while'])

/** The hint of an item that is not one. */
const ITEM_HINT = 'Give each item as { key, value } or { key, remove: true }, with an if when it needs a guard.'

/**
 * One item, checked as a write is (pick 9): its shape, its key, its options, its value. `noTie`
 * says why no item may tie its row, null where one may (spec/SURFACE.md 5.17 pick 1).
 */
const itemOf = (on: Held, x: unknown, noTie: NoTie | null): Item | FeroError => {
  const resource = on.name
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
  if (type === 'update' && isFn(value)) {
    return refused('bad-arg', resource, { detail: 'a batch item\'s value that is a function', hint: 'Give each item a value: a function goes to set(fn), outside a batch.' })
  }
  const w = changeAtIssue(on, steps, type, value, Object.hasOwn(o, 'ttl'))
  if (w instanceof FeroError) return w
  const { key } = w
  // A field item's ttl or while is field-ttl before it is looked at (pick 10).
  const field = key.path.length > 0
  for (const k of ['ttl', 'while']) {
    if (!Object.hasOwn(o, k)) continue
    if (field && rule('field-records.2', () => true, false)) {
      return refused('field-ttl', resource, { key: key.text, detail: `${k} on a field item`, hint: `A ${k} is a row's: a field takes none.` })
    }
  }
  // A row item's ttl (spec/SURFACE.md 5.13 pick 12), as a set's.
  let ttl: number | undefined
  if (Object.hasOwn(o, 'ttl')) {
    if (type === 'remove') return refused('bad-arg', resource, { key: key.text, detail: 'a ttl on a remove item', hint: 'Leave ttl out of a remove: a ttl is a row\'s, given with its value.' })
    const d = durationOf(resource, o['ttl'])
    if (d instanceof FeroError) return d
    ttl = d
  }
  // And its while, as a set's (5.17 pick 1).
  let tie = false
  if (Object.hasOwn(o, 'while')) {
    const t = whileOf(resource, o['while'])
    if (t instanceof FeroError) return t
    if (type === 'remove') return noWhile(resource, key.text, 'a remove item')
    if (inParts(w.op)) return noWhile(resource, key.text, `op.${w.op?.kind}`)
    if (noTie !== null) return refused('bad-arg', resource, { key: key.text, ...noTie })
    tie = t
  }
  const guard = guardOf(resource, o['if'])
  if (guard instanceof FeroError) return guard
  return { ...w, guard, ttl, tie }
}

/** Whether two keys' first steps, their partitions, are one (API 3.6). */
const samePartition = (a: Key, b: Key): boolean => a.rows[0] === b.rows[0]

/**
 * A batch at issue (pick 9): its options, its items checked in order, the first refusal given
 * back, then their partition, then, for two items or more, their one encode, counted in `tally`.
 * `noTie` says why no item may tie its row, null where one may (spec/SURFACE.md 5.17 pick 1).
 */
export const batchAtIssue = (on: Held, writes: unknown, opts: unknown, tally: Tally, noTie: NoTie | null): Batched | FeroError => {
  const resource = on.name
  if (!Array.isArray(writes)) {
    return refused('bad-arg', resource, { detail: 'a batch that is not an array', hint: 'Give batch() an array of items: f.batch([{ key: [k], value }]).' })
  }
  const timeout = timeoutAlone(resource, opts, 'a batch')
  if (timeout instanceof FeroError) return timeout
  const items: Item[] = []
  for (const x of writes as unknown[]) {
    const item = itemOf(on, x, noTie)
    if (item instanceof FeroError) return item
    items.push(item)
  }
  const first = items[0]
  // Off, items in two partitions go, in the first item's slot.
  if (first !== undefined && rule('write-surface.6', () => items.some((i) => !samePartition(i.key, first.key)), false)) {
    const other = items.find((i) => !samePartition(i.key, first.key)) as Item
    return refused('cross-partition', resource, {
      detail: `items in the partitions ${String(first.key.text[0])} and ${String(other.key.text[0])}`,
      hint: 'Batch the changes of one partition: a batch is all or none in one partition, and across partitions there is no order.',
    })
  }
  if (items.length < 2) return { items, body: null, timeout }
  try {
    const asks = items.map((i) => askOf(i))
    const body = encodeAskItems(asks)
    // Its records past what an empty batch takes in, summed as the kernel reckons a batch taken
    // whole (`write-surface.4`; spec/SURFACE.md 5.10 pick 1). Off, only the frame's cap.
    if (rule('write-surface.4', () => pastRoom(body.bytes.length, asks), false)) {
      return refused('too-large', resource, { detail: `a batch of ${items.length} items past the 1 MiB a batch holds`, hint: 'Write less in one batch: a batch holds at most 1 MiB.' })
    }
    // The count takes a byte in the head already; one of 128 items or more takes more.
    if (pastCap(resource, 2, body.bytes.length + varintLen(items.length) - 1)) {
      return refused('too-large', resource, { detail: `a batch of ${body.bytes.length} bytes, past one frame with its head`, hint: 'Write less in one batch: it must fit one frame.' })
    }
    tally.encodes++
    return { items, body, timeout }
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
 * the batch's attempt. `list` is field 10's value, or null for a repeat's answer whose write the
 * log no longer holds, whose `Ack`s have no version (pick 16). Beside them `newest`, the newest
 * version among the items': in a room the last item's may be an older row's. A list that is not one
 * entry an item, each a position's bytes, or none, and, maybe, a result, is the link's fault.
 */
export const acksOf = <A>(keys: readonly (readonly string[])[], list: { value: unknown } | null,
  ack: (key: readonly string[], version: string | undefined, result: { value: unknown } | null) => A): { acks: A[], newest: Parts | null } => {
  if (list === null) return { acks: keys.map((k) => ack(k, undefined, null)), newest: null }
  const bad = (): LinkFault => new LinkFault('a batch\'s done whose list is not one version an item')
  const v = list.value
  if (!Array.isArray(v) || v.length !== keys.length) throw bad()
  const acks: A[] = []
  let newest: Parts | null = null
  for (let i = 0; i < keys.length; i++) {
    const e: unknown = v[i]
    if (!Array.isArray(e) || (e.length !== 1 && e.length !== 2) || !(e[0] instanceof Uint8Array)) throw bad()
    const r = new Reader(e[0])
    let version: string | undefined
    if (!r.done()) {
      const p = readPosition(r)
      if (!r.done()) throw bad()
      version = versionText(p.epoch, p.seq)
      if (newest === null || past(p, newest)) newest = p
    }
    acks.push(ack(keys[i] as readonly string[], version, e.length === 2 ? { value: e[1] } : null))
  }
  return { acks, newest }
}

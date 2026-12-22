// A write at issue (client DESIGN 2.3; 2.12 picks 13 and 14): its key, its checks, its one
// encode and its handle.
//
// (1) The key: a user resource is held at depth 1, so a key's first step is its row and its
// partition, the rest its field path; `#groups`, which only a server's own asks write, at depth
// 2, its first two steps the row (2.15 pick 2). A number step becomes its text in every form, so
// assignment, `lens.set(v)` and `f.set(path, v)` make one record (`write-surface.1`). (2) The
// checks at issue (`write-surface.3`): `invalid-key`, `bad-path`, and a field write that nests
// past 60; the codec's value writer is the last check, `unencodable`. Nothing is sent: a
// verb's handle rejects, an assignment throws. (3) The item is encoded once, and every copy
// puts a fresh head before those bytes (`write-surface.2`). (4) The handle is a PromiseLike
// whose promise is made at the first `then`: a refusal nobody awaits makes no rejection.
// (5) It resolves at its answer, once the write has committed (`subscribe.24`), with its
// version (`subscribe.26`); under a live selection it waits for the fold, which is C5's.
//
// A version reaches app code as its text, and comes back from it as text (SHAPES 3.2: "the
// same text is used everywhere", an answer's version and `if: { version }` among them). The
// client keeps a version's two parts inside and makes no number of it, so a version past
// 2^53 is no fault here.
import { rule } from './rule.ts'
import { Refused, Writer, varintLen } from './codec/num.ts'
import { type AskBody, type AskWrite, type Guard, type Op, MORE_OP, TTL_MOST, encodeAskItem } from './codec/ask.ts'
import { type Change, type ChangeType, type Step, HAS_MORE, putChange, putSteps } from './codec/change.ts'
import { utf8Len } from './codec/text.ts'
import { CAP } from './codec/frame.ts'
import { EMPTY } from './codec/batch.ts'
import { DEPTH_MAX } from './codec/value.ts'
import { readVersionText } from './codec/version.ts'
import { type AttemptName, FeroError, attemptText, refused } from './error.ts'
import { holdsOp } from './op.ts'
import { ROOM_WAY } from './room.ts'

/** `Object.prototype`'s own names, as `wire`'s INHERITED lists them: a key the fold cannot take. */
// 'constructor' is not first: the clock lint reads a quoted 'constructor' just after [ as an index.
export const INHERITED = new Set(['__defineGetter__', 'constructor', '__defineSetter__', 'hasOwnProperty', '__lookupGetter__',
  '__lookupSetter__', 'isPrototypeOf', 'propertyIsEnumerable', 'toString', 'valueOf', '__proto__', 'toLocaleString'])

/** The most an item may take, so its ASK fits one frame with room for the head (pick 13). */
/**
 * The most bytes an ASK takes but its check's name, its path and its body: the message's head
 * (6) and SHAPES 7.5 fields 1 to 13 and 19 at their widest (8 + 1 + 16 + 1 + 8 + 8 + 10 + 10 +
 * 8 + 8 + 8 + 10 + 1 + 1, the call id the third 8). The name, the path and the body are counted
 * as they are, so `too-large` refuses at issue any ask whose message would pass one frame's cap,
 * on any copy. `gaps.test.ts` holds it to the widest head the writer puts.
 */
export const HEAD_MOST = 104

/** The bytes a resource's name takes in an ask's check: its length, then its UTF-8; null when it has none. */
export const nameBytes = (name: string): number | null => {
  try {
    const n = utf8Len(name)
    return varintLen(n) + n
  } catch (e) {
    if (e instanceof Refused) return null
    throw e
  }
}

/** The bytes a call's row key and field path take in its head (field 12): 2 when both are empty. */
export const stepBytes = (rows: readonly Step[], path: readonly Step[]): number => {
  if (rows.length === 0 && path.length === 0) return 2
  const w = new Writer(64)
  putSteps(w, rows)
  putSteps(w, path)
  return w.n
}

/** Whether an ASK on `name` whose path takes `steps` bytes and whose body takes `body` would pass one frame's cap. */
export const pastCap = (name: string, steps: number, body: number): boolean =>
  HEAD_MOST + (nameBytes(name) ?? CAP) + steps + body > CAP

/**
 * The most bytes a record adds to a batch past its change's (SHAPES 5.2): `wire`'s
 * `record::HEAD_MOST`, 49, and 3 for an outcome's own bytes, as the kernel's `RECORD_MOST`.
 */
export const RECORD_MOST = 52
/** The most an op's result adds past its operand, as the kernel's `OP_MORE` (spec/SURFACE.md 5.6 pick 9). */
export const OP_MORE = 8
/** The most bytes an empty batch takes in: 2^20 less its head and checksum, as the kernel's `ROOM_MOST` (`links.4`). */
export const ROOM_MOST = 2 ** 20 - EMPTY
/** The bytes a merge's field set adds past its key's value: its path's count and its step's tag, as the kernel's `FIELD_MORE`. */
export const FIELD_MORE = 2
/** The bytes a record with a ttl adds: its more-flags byte and its end's varint, as the kernel's `TTL_MORE` (spec/SURFACE.md 5.13 pick 8). */
export const TTL_MORE = 11

/**
 * What a merge adds past its change and a record's most, as the kernel's `merge_most` reckons it
 * (spec/SURFACE.md 5.9, 5.12): for each own key of its operand, the field set it makes on a row
 * that is an object, a record's most, the row key's bytes (its list, count first) and
 * `FIELD_MORE`. A merge carries no op's 8: on a row not there its record is its operand.
 */
export const mergeMore = (change: Change): number => {
  const value = change.value
  if (typeof value !== 'object' || value === null) return 0
  const w = new Writer(32)
  putSteps(w, change.rows)
  return Object.keys(value).length * (RECORD_MOST + w.n + FIELD_MORE)
}

/** The bytes of a change's fields 2 to 4 (SHAPES 5.1), as a record takes it whole. */
export const changeBytes = (change: Change): number => {
  const w = new Writer(64)
  putChange(w, change)
  return w.n
}

/**
 * Whether changes whose items took `item` bytes, `ops` of them ops, would make records past an
 * empty batch's room, as the kernel's batch cut reckons them (spec/SURFACE.md 5.10 pick 1): each
 * a record's most past its change's bytes, 8 more for an op, and for a merge `more`, its keys'
 * records ([`mergeMore`]). `changes` measures them, and is called only near the bound, since an
 * item's bytes hold its change's.
 */
export const pastRoom = (item: number, count: number, ops: number, changes: () => number, more = 0): boolean => {
  const records = count * RECORD_MOST + ops * OP_MORE + more
  return item + records > ROOM_MOST && changes() + records > ROOM_MOST
}

/** The hint of a write past a record's bound (`write-surface.4`; spec/SURFACE.md 7.3 item 19). */
export const RECORD_HINT = 'Write less in one write: a write holds at most 1 MiB.'

/** The hook a deriver's `e` carries (the deriver's page 2.1 step 7): only derive.ts sets it. */
export const FROM = Symbol('fero.from')

/**
 * A write, checked and encoded, as the deriver's hook takes it; `text`, its key as text, names it
 * in an Ack. `op` is its op's kind and bounds, when its value was an op (op.ts): its change's
 * value is then the operand. `ttl` is its row's ttl in milliseconds, when it has one.
 */
export interface Issued { resource: string, rows: Step[], path: Step[], text: string[], change: Change, guard: Guard, op?: Op, ttl?: number, body: AskBody }

/** fero's resource of joined slots, held at depth 2 (`record-key.1`; 2.15 pick 2). */
export const GROUPS = '#groups'

/**
 * The names held at depth 2 besides `#groups`, a room's partition each row's first step
 * (spec/SURFACE.md 5.9, the client's room forms, item 3). No step builds a user resource's depth
 * yet, so only tests fill it; the package's entry does not export it.
 */
export const DEEP = new Set<string>()

/** How many steps of a key are its row: 2 for `#groups` and the names in `DEEP`, 1 for every other resource. */
export const depthOf = (resource: string): number => (resource === GROUPS || DEEP.has(resource) ? 2 : 1)

/** A step as app code gave it, made a key's step: a number becomes its text (`write-surface.1`). */
export const stepOf = (s: unknown): unknown =>
  // Off, a number step stays a number.
  typeof s === 'number' ? rule<unknown>('write-surface.1', () => String(s), s) : s

/**
 * The committed answer to a write (API 6's Ack). Its version is the version's text, `38S9`
 * (SHAPES 3.2), as `if: { version }` takes it back. Its attempt is shown as its text (SHAPES 2).
 * `value` is the number an op made (the answer's field 10; spec/SURFACE.md 5.6 pick 8), on an
 * op's answer only. A repeat's answer, from the leader's kept answer, has none (5.6 pick 8, 7.3
 * item 12).
 */
export class Ack {
  readonly key: readonly string[]
  readonly version?: string
  readonly skipped?: true
  readonly value?: unknown
  readonly #name: AttemptName | null

  constructor(key: readonly string[], version: string | undefined, skipped: boolean, name: AttemptName | null, result: { value: unknown } | null = null) {
    this.key = key
    if (version !== undefined) this.version = version
    if (skipped) this.skipped = true
    if (result !== null) this.value = result.value
    this.#name = name
  }

  /** The attempt's text: the stream in hex, a dash, the call id (SHAPES 2). */
  get attempt(): string | undefined {
    return this.#name === null ? undefined : attemptText(this.#name)
  }
}

/** A write's or a call's handle: a PromiseLike whose promise is made only when it is awaited (2.3 step 4). */
export class Handle<T> implements PromiseLike<T> {
  #state: 0 | 1 | 2 = 0
  #value: unknown = undefined
  #promise: Promise<T> | null = null
  #ok: ((v: T) => void) | null = null
  #err: ((e: unknown) => void) | null = null
  readonly #resource: string

  constructor(resource: string) { this.#resource = resource }

  /** Ends the handle: once, with a value or an error. */
  end(ok: boolean, value: unknown): void {
    if (this.#state !== 0) return
    this.#state = ok ? 1 : 2
    this.#value = value
    if (this.#promise !== null) {
      if (ok) (this.#ok as (v: T) => void)(value as T)
      else (this.#err as (e: unknown) => void)(value)
    }
  }

  /** Whether it has ended. */
  get settled(): boolean { return this.#state !== 0 }

  /** Whether anyone has awaited it: its promise is made at the first `then` (2.15 pick 1). */
  get awaited(): boolean { return this.#promise !== null }

  #made(): Promise<T> {
    if (this.#promise === null) {
      if (this.#state === 1) this.#promise = Promise.resolve(this.#value as T)
      else if (this.#state === 2) this.#promise = Promise.reject(this.#value)
      else this.#promise = new Promise<T>((ok, err) => { this.#ok = ok; this.#err = err })
    }
    return this.#promise
  }

  then<A = T, B = never>(ok?: ((v: T) => A | PromiseLike<A>) | null, err?: ((e: unknown) => B | PromiseLike<B>) | null): Promise<A | B> {
    return this.#made().then(ok, err)
  }

  catch<B = never>(err: (e: unknown) => B | PromiseLike<B>): Promise<T | B> {
    return this.#made().catch(err)
  }

  /**
   * Stage 1, not built in slice 1 (SHAPES 11.6; 2.11): a handle ended `bad-arg`. Like the write's
   * own, its promise is made only when it is awaited, so a stage read and never awaited makes no
   * unhandled rejection.
   */
  get received(): Handle<never> { return ended<never>(this.#resource, false, this.#stage('received')) }
  /** Stage 2, not built in slice 1: a handle ended `bad-arg`, as `received`. */
  get replicated(): Handle<never> { return ended<never>(this.#resource, false, this.#stage('replicated')) }

  #stage(name: string): FeroError {
    return refused('bad-arg', this.#resource, { detail: `w.${name}`, hint: `Await the write itself: w.${name} is not built yet.` })
  }
}

/** A handle that has ended already. */
export const ended = <T>(resource: string, ok: boolean, value: unknown): Handle<T> => {
  const h = new Handle<T>(resource)
  h.end(ok, value)
  return h
}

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

/** A step as text, as String gives it; one String cannot read (an object with no prototype) by its type. */
const textOf = (s: unknown): string => {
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
    // A number step at or past 2^53, as the app gave it: two such numbers can be one number, so the step could
    // name another field or row on the server than the app meant (SHAPES 5.1). A text step of the same digits is the app's own word.
    if (steps.some((s) => typeof s === 'number' && Math.abs(s) >= 2 ** 53)) {
      return refused('invalid-key', resource, { key: text, detail: 'a number step at or past 2^53' })
    }
    for (const s of made) {
      if (typeof s !== 'string' && typeof s !== 'number') return refused('invalid-key', resource, { key: text, detail: `a step of ${typeof s}` })
      if (s === '' || (typeof s === 'string' && INHERITED.has(s))) return refused('invalid-key', resource, { key: text, detail: s === '' ? 'an empty step' : `the step ${s}` })
    }
    if (ask.type !== 'remove' && made.length - depth + nestOf(ask.value) > DEPTH_MAX) {
      return refused('unencodable', resource, { key: text, detail: 'a field write nested past 60' })
    }
    return null
  }, null)
  if (fault !== null) return fault
  return { rows: made.slice(0, depth) as Step[], path: made.slice(depth) as Step[], text }
}

/**
 * A guard from `opts.if` (2.11; spec/SURFACE.md 5.5 pick 5, 5.6 pick 12, 5.11, 5.13 pick 10), or
 * a FeroError. `{ version }` on any lens; `{ absent: true }` and `{ present: true }`, guard kinds
 * 3 and 4, on any lens too: the leader judges them on the row's presence at the log end on a row's
 * lens (`judged-writes.1`), and on the field's on a field's (`field-guards.1`, since A2).
 * `{ expired: true }`, guard kind 6 (since A3's ttl step), on any lens: the leader judges it on the
 * row, a field write's too: it passes on a row not there or past its end. `{ equals: v }`,
 * guard kind 2, on any lens too (since A2's last part, 5.11): `v` goes as a value, `undefined`
 * among them, and the leader compares it deeply with the row or the field at the log end. `v` is
 * encoded once, with the write; a `v` the codec refuses makes the write `unencodable`, nothing
 * sent. `bad-arg` for any other `if`, one of two keys or more among them; `bad-position` for a
 * version that is not one version's one text, read strictly (SHAPES 3.2; a number, the old form,
 * included).
 */
export const guardOf = (resource: string, cond: unknown): Guard | FeroError => {
  if (cond === undefined) return { kind: 'none' }
  const keys = cond !== null && typeof cond === 'object' ? Object.keys(cond) : []
  const one = keys.length === 1 ? keys[0] : undefined
  if ((one === 'absent' || one === 'present' || one === 'expired') && (cond as Record<string, unknown>)[one] === true) return { kind: one }
  if (one === 'equals') return { kind: 'equals', value: (cond as { equals: unknown }).equals }
  if (one !== 'version') {
    return refused('bad-arg', resource, {
      detail: 'an if that is not { version }, { absent: true }, { present: true }, { expired: true } or { equals }',
      hint: 'Use if: { version }, if: { absent: true }, if: { present: true }, if: { expired: true } or if: { equals: value }: the other conditions are not built yet.',
    })
  }
  const v = (cond as { version: unknown }).version
  try {
    if (typeof v !== 'string') throw new Refused('BadVersionText', `a version of ${typeof v}, not its text`)
    const { epoch, seq } = readVersionText(v)
    return { kind: 'version', version: { epoch, seq } }
  } catch (e) {
    if (!(e instanceof Refused)) throw e
    return refused('bad-position', resource, { detail: `if: { version }: ${e.message}` })
  }
}

/**
 * The options a write takes: `if`, a deriver's `from` (2.11) and, on a row, `ttl` (since A3's
 * ttl step; spec/SURFACE.md 5.13 pick 12), read by [`durationOf`]. On a field write (`field`), a
 * `ttl` or a `while` is `field-ttl` before it is looked at (`field-records.2`, its issuing half;
 * 5.8 pick 10). `ttl` is the row's ttl in whole milliseconds, undefined when there is none; the
 * caller refuses it where a write takes none (a remove, `set(fn)`).
 */
export const optsOf = (resource: string, opts: unknown, field = false): { cond: unknown, from: unknown, ttl: number | undefined } | FeroError => {
  if (opts === undefined) return { cond: undefined, from: undefined, ttl: undefined }
  if (opts === null || typeof opts !== 'object') return refused('bad-arg', resource, { detail: 'options that are not an object' })
  for (const k of Object.keys(opts)) {
    if (k === 'if' || k === 'from') continue
    const tie = fieldTie(resource, field, k)
    if (tie !== null) return tie
    if (k === 'ttl') continue
    return refused('bad-arg', resource, { detail: `the option ${k}`, hint: `Leave ${k} out: it is not built yet.` })
  }
  const o = opts as { if?: unknown, from?: unknown, ttl?: unknown }
  const ttl = Object.hasOwn(o, 'ttl') ? durationOf(resource, o.ttl) : undefined
  if (ttl instanceof FeroError) return ttl
  return { cond: o.if, from: o.from, ttl }
}

/** Each `Duration` unit's milliseconds (API 3.1's `Duration`). */
const UNITS: Readonly<Record<string, number>> = { ms: 1, s: 1000, m: 60_000, h: 3_600_000, d: 86_400_000 }

/** A `Duration` text's unit, at its end, `ms` before `s`; its number is the text before it. */
const UNIT = /(ms|s|m|h|d)$/

/** A number's text in decimal, trimmed, as `Number()` reads one of 0 or more: digits, maybe a point, maybe an exponent. */
const DECIMAL = /^\+?(\d*)(?:\.(\d*))?(?:[eE]([+-]?\d+))?$/

/** The hint of a ttl that is not a `Duration`. */
const TTL_HINT = 'Give a ttl as milliseconds, or as text such as \'30s\', \'10m\', \'2h\' or \'7d\': more than 0 and less than 2^53 ms.'

/**
 * The milliseconds of a `Duration` text's number `t` in a unit of `per` ms, rounded up: the number
 * as `Number()` reads it (as the type `${number}` takes it), null when that is not finite or is
 * below 0. A decimal is read exactly from its digits once `Number()` has read it, so `'2.007s'`
 * and `'2.007e0s'` are 2,007 ms, where a float's product gives 2,008; a hex, octal or binary whole
 * number from `Number()`, exact below 2^53. Far from the bounds the float decides: none (0), a
 * part of a millisecond below a half (1), or past 2^54 (past the most).
 */
const textMs = (t: string, per: number): number | null => {
  const n = Number(t)
  if (!Number.isFinite(n) || n < 0) return null
  const ms = n * per
  if (ms === 0) return 0
  if (ms < 0.5) return 1
  if (ms > 2 ** 54) return ms
  const d = DECIMAL.exec(t.trim())
  if (d === null) return Math.ceil(ms)
  const frac = d[2] ?? ''
  const scaled = BigInt(((d[1] ?? '') + frac) || '0') * BigInt(per)
  const shift = BigInt(d[3] ?? '0') - BigInt(frac.length)
  if (shift >= 0n) return Number(scaled * 10n ** shift)
  const scale = 10n ** -shift
  return Number((scaled + scale - 1n) / scale)
}

/**
 * A `Duration` (API 3.1; spec/SURFACE.md 5.13 pick 12) in whole milliseconds, rounded up: a
 * number of milliseconds, or a text of a number and one of `ms`, `s`, `m`, `h` or `d`, its number
 * read as the type `Duration` takes it, by `Number()` ([`textMs`]), so `'1e3s'`, `'.5s'`, `'+1s'`,
 * `' 1s'` and `'0x10s'` are taken. From 1 to 2^53 − 1 ms once rounded; anything else, a negative
 * or `'NaNs'` among them, `bad-arg`, nothing sent.
 */
export const durationOf = (resource: string, v: unknown): number | FeroError => {
  let ms: number | null = null
  if (typeof v === 'number') {
    if (Number.isFinite(v) && v > 0) ms = Math.ceil(v)
  } else if (typeof v === 'string') {
    const unit = UNIT.exec(v)
    if (unit !== null) ms = textMs(v.slice(0, unit.index), UNITS[unit[1] as string] as number)
  }
  if (ms === null || ms < 1 || ms > TTL_MOST) {
    return refused('bad-arg', resource, { detail: `a ttl of ${typeof v === 'string' ? JSON.stringify(v.slice(0, 32)) : typeof v === 'number' ? String(v) : typeof v}`, hint: TTL_HINT })
  }
  return ms
}

/**
 * `field-ttl` for a `ttl` or a `while` on a field write or a field batch item (`field-records.2`,
 * its issuing half): a lifetime is a row's (API 3.4). Null when `k` is neither, or not on a field.
 */
const fieldTie = (resource: string, field: boolean, k: string): FeroError | null =>
  // Off, it is looked at as any option not built yet: bad-arg.
  field && (k === 'ttl' || k === 'while') && rule('field-records.2', () => true, false)
    ? refused('field-ttl', resource, { detail: `${k} on a field write`, hint: `A ${k} is a row's: a field takes none.` })
    : null

/** Counts of the client's work, for the counted pins (CL1, CL2). */
export interface Tally { encodes: number, frames: number }

/**
 * The item of a write, encoded once (`write-surface.2`), with its op when it has one: a FeroError
 * when the codec refuses it. A value the codec refuses because an op sits inside it is `bad-arg`:
 * an op is a set's whole value only (spec/SURFACE.md 5.6 pick 12).
 */
export const encodeWrite = (resource: string, key: Key, change: Change, guard: Guard, marked: boolean, tally: Tally, op?: Op, ttl?: number): AskBody | FeroError => {
  try {
    tally.encodes++
    const write: AskWrite = { change, guard, marked }
    if (op !== undefined) write.op = op
    if (ttl !== undefined) write.ttl = ttl
    const body = encodeAskItem({ kind: 'write', write })
    // The record it makes past what an empty batch takes in (`write-surface.4`, its record half;
    // spec/SURFACE.md 5.10 pick 1): what the kernel refuses as never fitting; a merge by its keys'
    // records, as the kernel reckons it (5.12); a ttl by its end's bytes (5.13 pick 8). A touch's
    // record holds the row's value, which only the leader reads: its op adds no result. Off, only
    // the frame's cap.
    const merge = op?.kind === 'merge'
    const ops = op === undefined || merge || op.kind === 'touch' ? 0 : 1
    const more = (merge ? mergeMore(change) : 0) + (ttl !== undefined ? TTL_MORE : 0)
    if (rule('write-surface.4', () => pastRoom(body.bytes.length, 1, ops, () => changeBytes(change), more), false)) {
      return refused('too-large', resource, { key: key.text, detail: 'a write past the 1 MiB a record holds', hint: RECORD_HINT })
    }
    if (pastCap(resource, 2, body.bytes.length)) return refused('too-large', resource, { key: key.text, detail: `an item of ${body.bytes.length} bytes, past one frame with its head` })
    return body
  } catch (e) {
    if (!(e instanceof Refused)) throw e
    if (holdsOp(change.value)) {
      return refused('bad-arg', resource, { key: key.text, detail: 'an op inside a value', hint: 'Give an op as a set\'s whole value: set(op.incr(1)) on the lens of the number.' })
    }
    return refused('unencodable', resource, { key: key.text, detail: e.message })
  }
}

/**
 * Whether a write's encoded item carries an op: its kind byte's bit 7 and a more-flags byte of
 * bit 5. A room write sets bit 7 too, with bit 6 (spec/SURFACE.md 5.9): it carries none.
 */
export const carriesOp = (body: AskBody): boolean => body.kind === 'item' && ((body.bytes[0] ?? 0) & HAS_MORE) !== 0 && body.bytes[1] === MORE_OP

/** A deriver's bare mark (SHAPES 7.5 field 14), encoded once: its output slot alone. */
export const encodeMark = (resource: string, slot: number, tally: Tally): AskBody | FeroError => {
  try {
    tally.encodes++
    return encodeAskItem({ kind: 'mark', slot })
  } catch (e) {
    if (!(e instanceof Refused)) throw e
    return refused('bad-arg', resource, { detail: e.message })
  }
}

/** The body a copy carries: the bytes encoded once at issue. */
export const bodyOf = (body: AskBody, again: () => AskBody): AskBody =>
  // Off, each copy encodes the write again from what app code handed in.
  rule('write-surface.2', () => true, false) ? body : again()

/** The deriver's hook on `from`, if it carries one. */
export const hookOf = (from: unknown): ((w: Issued) => unknown) | null => {
  const hook = from !== null && typeof from === 'object' ? (from as { [FROM]?: unknown })[FROM] : undefined
  return typeof hook === 'function' ? hook as (w: Issued) => unknown : null
}

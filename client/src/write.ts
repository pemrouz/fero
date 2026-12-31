// A write at issue (client DESIGN 2.3): its guard, its options, and its one encode.
//
// The key is checked in key.ts (`write-surface.3`): `bad-path`, `invalid-key`, and a field write
// that nests past 60. The codec's value writer is the last check, `unencodable`. Nothing is sent
// for a refused write: a verb's handle rejects, an assignment throws. The item is encoded once,
// and every copy puts a fresh head before those bytes (`write-surface.2`).
//
// A version reaches app code as its text, and comes back from it as text (SHAPES 3.2). The client
// keeps a version's two parts inside and makes no number of it, so a version past 2^53 is no
// fault here.
import { rule } from './rule.ts'
import { Refused } from './codec/num.ts'
import { type AskBody, type AskWrite, type Guard, type Op, MORE_OP, TTL_MOST, encodeAskItem } from './codec/ask.ts'
import { type Change, HAS_MORE } from './codec/change.ts'
import { type Answer } from './codec/answer.ts'
import { BAD_ARG, FENCED, METHODS_ONLY, NO_ROWS, NO_SUCH_METHOD } from './codec/code.ts'
import { type Parts, readVersionText, versionText } from './codec/version.ts'
import { type AttemptName, type ErrorParts, FeroError, fromWire, refused } from './error.ts'
import { Ack, type Handle } from './handle.ts'
import { type Key, depthOf, keyAtIssue } from './key.ts'
import { type Attempt } from './attempt.ts'
import { isFn } from './lens.ts'
import { changeAtIssue, holdsOp } from './op.ts'
import { TIE_MORE, TTL_MORE, changeBytes, lockMore, mergeMore, pastCap, pastRoom } from './size.ts'

/** The hint of a write past a record's bound (`write-surface.4`; spec/SURFACE.md 7.3 item 19). */
export const RECORD_HINT = 'Write less in one write: a write holds at most 1 MiB.'

/** The hook a deriver's `e` carries (the deriver's page 2.1 step 7): only derive.ts sets it. */
export const FROM = Symbol('fero.from')

/** The reader a log entry came from, on the entry (log.ts): a write whose `from` is that entry waits in line beside it (`srchi-marks.13`). */
export const READ = Symbol('fero.read')

/**
 * One write as its checks leave it, a batch's item too: its key, what it changes, its guard. `op`
 * is its op's kind and bounds, when its value was an op (op.ts): its change's value is then the
 * operand. `ttl` is its row's ttl in milliseconds, when it has one; `tie`, whether it ties its row
 * to the session (spec/SURFACE.md 5.17); `timeout`, a write's own ([`timeoutOf`]).
 */
export interface Item { key: Key, change: Change, guard: Guard, op?: Op | undefined, ttl?: number | undefined, tie?: boolean | undefined, timeout?: number | undefined }

/** A write, checked and encoded, as the deriver's hook takes it. */
export interface Issued extends Item { resource: string, body: AskBody, reader?: unknown }

/**
 * A guard from `opts.if` (2.23; spec/SURFACE.md 5.5 pick 5, 5.6 pick 12, 5.11, 5.13 pick 10, 5.16
 * pick 4), or a FeroError. `{ version }` on any lens; `{ absent: true }` and `{ present: true }`,
 * guard kinds 3 and 4, on any lens too: the leader judges them on the row's presence at the log
 * end on a row's lens (`judged-writes.1`), and on the field's on a field's (`field-guards.1`). `{
 * expired: true }`, guard kind 6, on any lens: the leader judges it on the row, a field write's
 * too: it passes on a row not there or past its end. `{ equals: v }`, guard kind 2, on any lens
 * too (5.11): `v` goes as a value, `undefined` among them, and the leader compares it deeply with
 * the row or the field at the log end. `v` is encoded once, with the write; a `v` the codec
 * refuses makes the write `unencodable`, nothing sent. `{ lock: { name, token } }`, guard kind 5,
 * on any lens (5.16): `name` a string, `token` one version's text, read as `{ version }`'s is; the
 * leader refuses the write `fenced` below the lock's fence, and a name the codec cannot write
 * makes it `unencodable`. `bad-arg` for any other `if`, one of two keys or more among them, and
 * for any other lock form; `bad-position` for a version or a token that is not one version's one
 * text, read strictly (SHAPES 3.2; a number, the old form, included).
 */
export const guardOf = (resource: string, cond: unknown): Guard | FeroError => {
  if (cond === undefined) return { kind: 'none' }
  const keys = cond !== null && typeof cond === 'object' ? Object.keys(cond) : []
  const one = keys.length === 1 ? keys[0] : undefined
  if ((one === 'absent' || one === 'present' || one === 'expired') && (cond as Record<string, unknown>)[one] === true) return { kind: one }
  if (one === 'equals') return { kind: 'equals', value: (cond as { equals: unknown }).equals }
  if (one === 'lock') return lockOf(resource, (cond as { lock: unknown }).lock)
  if (one !== 'version') return notBuilt(resource, 'an if that is not { version }, { absent: true }, { present: true }, { expired: true }, { equals } or { lock }')
  const version = versionAt(resource, 'if: { version }', (cond as { version: unknown }).version)
  return version instanceof FeroError ? version : { kind: 'version', version }
}

/** The `bad-arg` of an `if` that is not built, `detail` saying what it is. */
const notBuilt = (resource: string, detail: string): FeroError =>
  refused('bad-arg', resource, {
    detail,
    hint: 'Use if: { version }, if: { absent: true }, if: { present: true }, if: { expired: true }, if: { equals: value } or if: { lock: { name, token } }: the other conditions are not built yet.',
  })

/** One version's one text `v`, read strictly, as `what` takes it; `bad-position` else (SHAPES 3.2). */
const versionAt = (resource: string, what: string, v: unknown): Parts | FeroError => {
  try {
    if (typeof v !== 'string') throw new Refused('BadVersionText', `a version of ${typeof v}, not its text`)
    const { epoch, seq } = readVersionText(v)
    return { epoch, seq }
  } catch (e) {
    if (!(e instanceof Refused)) throw e
    return refused('bad-position', resource, { detail: `${what}: ${e.message}` })
  }
}

/**
 * The guard of `if: { lock: l }` (spec/SURFACE.md 5.16 pick 4): `l` an object of exactly `name`, a
 * string, and `token`, one version's text, the version of the write that took the lock.
 */
const lockOf = (resource: string, l: unknown): Guard | FeroError => {
  const keys = l !== null && typeof l === 'object' && !Array.isArray(l) ? Object.keys(l).sort() : []
  const { name, token } = (keys.length === 2 && keys[0] === 'name' && keys[1] === 'token' ? l : {}) as { name?: unknown, token?: unknown }
  if (typeof name !== 'string') return notBuilt(resource, 'an if: { lock } that is not { name, token }, its name a string')
  const at = versionAt(resource, 'if: { lock }', token)
  return at instanceof FeroError ? at : { kind: 'lock', name, token: at }
}

/** A write's options, read: its `if`, its `from`, its ttl in milliseconds, whether it ties its row, and its `timeout`. */
export interface Opts { cond: unknown, from: unknown, ttl: number | undefined, tie: boolean, timeout: number | undefined }

/**
 * The options a write takes: `if`, a deriver's `from` (2.11) and, on a row, `ttl` (spec/SURFACE.md
 * 5.13 pick 12), read by [`durationOf`], and `while: 'session'` (5.17 pick 1), read by
 * [`whileOf`]. On a field write (`field`), a `ttl` or a `while` is `field-ttl` before it is looked
 * at (`field-records.2`, its issuing half; 5.8 pick 10). `ttl` is the row's ttl in whole
 * milliseconds, undefined when there is none; `tie` whether the row is tied. The caller refuses
 * either where a write takes none (a remove, `set(fn)`, a touch, ...). `timeout` is read by
 * [`timeoutOf`].
 */
export const optsOf = (resource: string, opts: unknown, field = false): Opts | FeroError => {
  if (opts === undefined) return { cond: undefined, from: undefined, ttl: undefined, tie: false, timeout: undefined }
  if (opts === null || typeof opts !== 'object') return refused('bad-arg', resource, { detail: 'options that are not an object' })
  for (const k of Object.keys(opts)) {
    if (k === 'if' || k === 'from' || k === 'timeout') continue
    const tie = fieldTie(resource, field, k)
    if (tie !== null) return tie
    if (k === 'ttl' || k === 'while') continue
    return refused('bad-arg', resource, { detail: `the option ${k}`, hint: `Leave ${k} out: it is not built yet.` })
  }
  const o = opts as { if?: unknown, from?: unknown, ttl?: unknown, while?: unknown, timeout?: unknown }
  const ttl = Object.hasOwn(o, 'ttl') ? durationOf(resource, o.ttl) : undefined
  if (ttl instanceof FeroError) return ttl
  const tie = Object.hasOwn(o, 'while') ? whileOf(resource, o.while) : false
  if (tie instanceof FeroError) return tie
  const timeout = timeoutOf(resource, o.timeout)
  return timeout instanceof FeroError ? timeout : { cond: o.if, from: o.from, ttl, tie, timeout }
}

/**
 * A row's `while` (spec/SURFACE.md 5.17 pick 1): `'session'` ties the row to the writer's
 * session, so it goes when the session's lease lapses. Any other value is `bad-arg`.
 */
export const whileOf = (resource: string, v: unknown): true | FeroError =>
  v === 'session' ? true : refused('bad-arg', resource, { detail: `a while of ${typeof v === 'string' ? `'${v}'` : typeof v}`, hint: WHILE_HINT })

/** The hint of a `while` that is not `'session'`. */
const WHILE_HINT = 'Give while: \'session\': a row is tied only to the writer\'s session.'

/**
 * Why a write here takes no `while` (spec/SURFACE.md 5.17 pick 1), as its refusal's detail and
 * hint; null where it may tie its row. A tie is the client's session, which only its lease keeps.
 */
export interface NoTie { readonly detail: string, readonly hint: string }

/** A client made without a lease: no session of it is ever registered, so no row could be tied to one. */
export const NO_LEASE: NoTie = { detail: 'while on a client with no lease', hint: 'Make the client with its lease to tie a row to its session: while needs a session the servers know.' }

/** A deriver's marked write: it rides the deriver's stream, which no lease covers. */
export const MARKED: NoTie = { detail: 'while on a marked write', hint: 'Leave while out: a deriver\'s write rides its own stream, which no lease covers.' }

/** A write on a stream its caller gave (2.4): no lease covers it. */
export const GIVEN: NoTie = { detail: 'while on a stream its caller gave', hint: 'Leave while out: no lease covers a stream its caller gives.' }

/** A handler's write: its stream has no lease yet (the server page's 2.12). */
export const IN_HANDLER: NoTie = { detail: 'while in a handler', hint: 'Leave while out: a handler\'s writes ride no session with a lease.' }

/** The `bad-arg` of a `while` on a write that takes none, `what` saying which. */
export const noWhile = (resource: string, key: readonly string[] | undefined, what: string): FeroError =>
  refused('bad-arg', resource, { key, detail: `while on ${what}`, hint: `Leave while out of ${what}: only a whole row's set ties the row.` })

/** Each `Duration` unit's milliseconds (API 3.1's `Duration`). */
const UNITS: Readonly<Record<string, number>> = { ms: 1, s: 1000, m: 60_000, h: 3_600_000, d: 86_400_000 }

/** A `Duration` text's unit, at its end, `ms` before `s`; its number is the text before it. */
const UNIT = /(ms|s|m|h|d)$/

/** A number's text in decimal, trimmed, as `Number()` reads one of 0 or more: digits, maybe a point, maybe an exponent. */
const DECIMAL = /^\+?(\d*)(?:\.(\d*))?(?:[eE]([+-]?\d+))?$/

/** The hint of a Duration refused: a `ttl`'s, a `lease`'s or a `get()`'s `timeout`. */
const durationHint = (what: string): string => `Give a ${what} as milliseconds, or as text such as '30s', '10m', '2h' or '7d': more than 0 and less than 2^53 ms.`

/**
 * The milliseconds of a `Duration` text's number `t` in a unit of `per` ms, rounded up, or with
 * `up` false down, for a bound that the value before rounding must meet: the number
 * as `Number()` reads it (as the type `${number}` takes it), null when that is not finite or is
 * below 0. A decimal is read exactly from its digits once `Number()` has read it, so `'2.007s'`
 * and `'2.007e0s'` are 2,007 ms, where a float's product gives 2,008; a hex, octal or binary whole
 * number from `Number()`, exact below 2^53. Far from the bounds the float decides: none (0), a
 * part of a millisecond below a half (1), or past 2^54 (past the most).
 */
export const textMs = (t: string, per: number, up = true): number | null => {
  const n = Number(t)
  if (!Number.isFinite(n) || n < 0) return null
  const ms = n * per
  if (ms === 0) return 0
  if (ms < 0.5) return up ? 1 : 0
  if (ms > 2 ** 54) return ms
  const d = DECIMAL.exec(t.trim())
  if (d === null) return up ? Math.ceil(ms) : Math.floor(ms)
  const frac = d[2] ?? ''
  const scaled = BigInt(((d[1] ?? '') + frac) || '0') * BigInt(per)
  const shift = BigInt(d[3] ?? '0') - BigInt(frac.length)
  if (shift >= 0n) return Number(scaled * 10n ** shift)
  const scale = 10n ** -shift
  return Number((scaled + (up ? scale - 1n : 0n)) / scale)
}

/**
 * A `Duration` (API 3.1; spec/SURFACE.md 5.13 pick 12) in whole milliseconds, rounded up: a
 * number of milliseconds, or a text of a number and one of `ms`, `s`, `m`, `h` or `d`, its number
 * read as the type `Duration` takes it, by `Number()` ([`textMs`]), so `'1e3s'`, `'.5s'`, `'+1s'`,
 * `' 1s'` and `'0x10s'` are taken. From 1 to `most` ms once rounded; anything else, a negative
 * or `'NaNs'` among them, is null. With `up` false it is rounded down, for a bound the value as
 * given must meet.
 */
export const durationMs = (v: unknown, most: number, up = true): number | null => {
  let ms: number | null = null
  if (typeof v === 'number') {
    if (Number.isFinite(v) && v > 0) ms = up ? Math.ceil(v) : Math.floor(v)
  } else if (typeof v === 'string') {
    const unit = UNIT.exec(v)
    if (unit !== null) ms = textMs(v.slice(0, unit.index), UNITS[unit[1] as string] as number, up)
  }
  return ms === null || ms < 1 || ms > most ? null : ms
}

/** What a refusal names of the value `v` given as a `what`. */
export const named = (what: string, v: unknown): string =>
  `a ${what} of ${typeof v === 'string' ? JSON.stringify(v.slice(0, 32)) : typeof v === 'number' ? String(v) : typeof v}`

/** A `Duration` of up to 2^53 − 1 ms ([`durationMs`]); anything else is `bad-arg`, nothing sent. */
export const durationOf = (resource: string, v: unknown, what = 'ttl', up = true): number | FeroError =>
  durationMs(v, TTL_MOST, up) ?? refused('bad-arg', resource, { detail: named(what, v), hint: durationHint(what) })

/** The most a call's or a write's `timeout` may be: 24 h. */
export const TIMEOUT_MOST = 86_400_000

/**
 * A write's `timeout` (spec/SURFACE.md 5.10 pick 12), how long its caller waits for its answer: a
 * `Duration` from 1 ms to 24 h, undefined for none.
 */
export const timeoutOf = (resource: string, v: unknown): number | undefined | FeroError =>
  v === undefined ? undefined
    : durationMs(v, TIMEOUT_MOST) ?? refused('bad-arg', resource, { detail: named('timeout', v), hint: 'Give timeout as a Duration from 1 ms to 24 h, such as \'5s\'.' })

/**
 * The options of a batch or a room write, `what` saying which: its `timeout` alone. `from` is
 * refused, since neither takes a mark (`srchi-marks.15`; off, it is left unread and the write goes
 * unmarked), and so is one of `never`; any other is not built yet.
 */
export const timeoutAlone = (resource: string, opts: unknown, what: string, never: readonly string[] = []): number | undefined | FeroError => {
  if (opts === undefined) return undefined
  if (opts === null || typeof opts !== 'object') return refused('bad-arg', resource, { detail: 'options that are not an object' })
  for (const k of Object.keys(opts)) {
    if (k === 'timeout' || (k === 'from' && !rule('srchi-marks.15', () => true, false))) continue
    const why = k === 'from' ? `${what} takes no mark` : never.includes(k) ? `${what} takes none` : 'it is not built yet'
    return refused('bad-arg', resource, { detail: `the option ${k} on ${what}`, hint: `Leave ${k} out: ${why}.` })
  }
  return timeoutOf(resource, (opts as { timeout?: unknown }).timeout)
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

/** An item as the codec writes it: its change, its guard, and its op and ttl when it has them. */
export const askOf = (w: Item, marked = false): AskWrite => {
  const ask: AskWrite = { change: w.change, guard: w.guard, marked }
  if (w.op !== undefined) ask.op = w.op
  if (w.ttl !== undefined) ask.ttl = w.ttl
  if (w.tie === true) ask.tie = true
  return ask
}

/**
 * The item of a write, encoded once (`write-surface.2`), with its op when it has one: a FeroError
 * when the codec refuses it. A value the codec refuses because an op sits inside it is `bad-arg`:
 * an op is a set's whole value only (spec/SURFACE.md 5.6 pick 12).
 */
export const encodeWrite = (resource: string, w: Item, marked: boolean, tally: Tally): AskBody | FeroError => {
  const { key, change, op, ttl } = w
  try {
    tally.encodes++
    const body = encodeAskItem({ kind: 'write', write: askOf(w, marked) })
    // The record it makes past what an empty batch takes in (`write-surface.4`, its record half;
    // spec/SURFACE.md 5.10 pick 1): what the kernel refuses as never fitting; a merge by its keys'
    // records, as the kernel reckons it (5.12); a ttl or a touch by its end's and its length's
    // bytes (5.13 pick 8); a lock by its record's field 13 (5.16); a tie by its more-flags byte
    // (5.17). A touch's record holds the row's value, which only the leader reads: its op adds no
    // result. Off, only the frame's cap.
    const merge = op?.kind === 'merge'
    const touch = op?.kind === 'touch'
    const ops = op === undefined || merge || touch ? 0 : 1
    const more = (merge ? mergeMore(change) : 0) + (ttl !== undefined || touch ? TTL_MORE : 0) + lockMore(w.guard) + (w.tie === true ? TIE_MORE : 0)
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
 * Whether a write's encoded item carries an op: its kind byte's bit 7, and bit 5 of the more-flags
 * byte after it, alone or beside a ttl's and a tie's bits (SHAPES 7.5 field 14).
 */
const carriesOp = (body: AskBody): boolean => body.kind === 'item' && ((body.bytes[0] ?? 0) & HAS_MORE) !== 0 && ((body.bytes[1] ?? 0) & MORE_OP) !== 0

/** The text of a version an answer brought, or undefined for none. */
const versionOf = (v: Parts | null): string | undefined => (v === null ? undefined : versionText(v.epoch, v.seq))

/**
 * The `Ack` of a write's done answer: its version, and, for an op, the number it made (field 10;
 * spec/SURFACE.md 5.6 pick 8). A client's write and a handler's both end with it.
 */
export const ackOf = (key: readonly string[], ans: Pick<Answer, 'version' | 'skipped' | 'result'>, body: AskBody, attempt: AttemptName | null): Ack =>
  new Ack(key, versionOf(ans.version), ans.skipped, attempt, carriesOp(body) ? ans.result : null)

/**
 * What the leader's `bad-arg` of a touch with no ttl names: a row with no end at the log end, which
 * has no length to keep (spec/SURFACE.md 5.13 pick 7). A handler's `bad-arg`, or a call's, names
 * nothing the wire carries.
 */
const LEADER_BAD_ARG = { detail: 'touch() with no ttl on a row with no end', hint: 'Give the ttl: touch({ ttl: \'30s\' }), or set the row with one first.' }

/** What a leader's `no-rows` names: a write a stream does not take (`stream-rows.1`), in the words of the code's own hint. */
const LEADER_NO_ROWS = { detail: 'a write other than a set of a whole row with no if, op, ttl or while, on a resource opened with rows: false' }

/**
 * What a server's refusal says beside its code: its `bad-arg` of a `body` that is a touch with
 * no ttl, its `no-rows`, and the names of the resource's methods, which its `no-such-method` and its
 * `methods-only` bring as their reason (spec/METHODS.md pick 14).
 */
const wordsOf = ({ code, reason }: Pick<Answer, 'code' | 'reason'>, body?: AskBody): Partial<ErrorParts> => {
  if (code === BAD_ARG && body?.kind === 'item' && body.kept === true) return LEADER_BAD_ARG
  if (code === NO_ROWS) return LEADER_NO_ROWS
  const named = (code === NO_SUCH_METHOD || code === METHODS_ONLY) && reason
  return named ? { hint: `Call one of its methods: ${named}.` } : {}
}

/**
 * The FeroError of an answer's refusal (`error-shape.1`), with the version and the reason it
 * brought. Its `body` tells a touch with no ttl; its retry after is the caller's to pass: a
 * handler's error carries none.
 */
export const refusalOf = (ans: Pick<Answer, 'code' | 'current' | 'reason'>, parts: Omit<ErrorParts, 'code'>, body?: AskBody): Error =>
  fromWire(ans.code, { ...wordsOf(ans, body), ...parts, current: versionOf(ans.code === FENCED && isZero(ans.current) ? null : ans.current), reason: ans.reason ?? undefined })

/**
 * Whether a position is (0, 0). A `fenced`'s current of (0, 0) names none (SHAPES 7.5 field 8):
 * a live fence is past a token and never (0, 0), and a repeat of a logged `fenced` carries none.
 */
const isZero = (v: Parts | null): boolean => v !== null && v.epoch === 0 && v.seq === 0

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
export const bodyOf = ({ body }: Pick<Attempt, 'body'>, tally: Tally): AskBody => {
  if (rule('write-surface.2', () => true, false)) return body
  // Off, each copy makes its bytes again. Nothing keeps the app's value, so it shows only in the
  // count of encodes (CL2).
  tally.encodes++
  return { ...body, bytes: body.bytes.slice() }
}

/** The deriver's hook on `from`, if it carries one. */
export const hookOf = (from: unknown): ((w: Issued) => Handle<Ack> | FeroError) | null => {
  const hook = from !== null && typeof from === 'object' ? (from as { [FROM]?: unknown })[FROM] : undefined
  return typeof hook === 'function' ? hook as (w: Issued) => Handle<Ack> | FeroError : null
}

/**
 * A write's checks at issue once its options are read (2.3, "What is checked at issue"): its ttl,
 * its tie, its guard, its op and its key. A client's write and a handler's (server/handler/run.ts) both
 * make them. A function comes here only where `set(fn)` is not built: a client and a handler run
 * their own (2.27). `noTie` says why this write may tie no row, null where it may (spec/SURFACE.md 5.17
 * pick 1): a tie on a remove or a merge is refused first, then `noTie`'s.
 */
export const itemAtIssue = (resource: string, steps: readonly unknown[], type: 'update' | 'remove', value: unknown, o: Opts, noTie: NoTie | null): Item | FeroError => {
  if (o.ttl !== undefined && type === 'remove') {
    return refused('bad-arg', resource, { detail: 'a ttl on a remove', hint: 'Leave ttl out of a remove: a ttl is a row\'s, given with its set.' })
  }
  if (o.tie && type === 'remove') return noWhile(resource, undefined, 'a remove')
  const guard = guardOf(resource, o.cond)
  if (guard instanceof FeroError) return guard
  if (type === 'update' && isFn(value)) return refused('bad-arg', resource, { detail: 'set(fn)', hint: 'Set a value: set(fn) is not built yet.' })
  const w = changeAtIssue(resource, steps, type, value, o.ttl)
  if (w instanceof FeroError) return w
  if (o.tie && w.op?.kind === 'merge') return noWhile(resource, w.key.text, 'op.merge')
  if (o.tie && noTie !== null) return refused('bad-arg', resource, { key: w.key.text, ...noTie })
  return { key: w.key, change: w.change, guard, op: w.op, ttl: o.ttl, tie: o.tie, timeout: o.timeout }
}

/**
 * A touch's checks at issue (`judged-writes.5`; 2.29): an update of the whole row whose value is
 * `undefined`, with op kind 6 and the row's new `ttl`, or none, which keeps the row's length: only
 * the leader knows it, and refuses `bad-arg` on a row with no end (spec/SURFACE.md 5.13 pick 7). A
 * FeroError on a field (`bad-path`: a touch is a row's verb), with a `lease`, which is not built,
 * or with any option a write does not take.
 */
export const touchAtIssue = (resource: string, steps: readonly unknown[], opts: unknown): Item | FeroError => {
  if (steps.length > depthOf(resource)) {
    return refused('bad-path', resource, { key: steps.map(String), detail: 'touch() on a field', hint: 'Touch the row: a ttl is a row\'s, so a field has no touch.' })
  }
  if (opts !== undefined && opts !== null && typeof opts === 'object' && Object.hasOwn(opts, 'lease')) {
    return refused('bad-arg', resource, { detail: 'a touch with a lease', hint: 'Leave lease out: a lease is not built yet.' })
  }
  const o = optsOf(resource, opts)
  if (o instanceof FeroError) return o
  if (o.from !== undefined) return refused('bad-arg', resource, { detail: 'a from on a touch', hint: 'Leave from out: a touch carries no mark.' })
  // A touch keeps its row's tie as it is (spec/SURFACE.md 5.17 pick 1).
  if (o.tie) return noWhile(resource, undefined, 'a touch')
  const guard = guardOf(resource, o.cond)
  if (guard instanceof FeroError) return guard
  const key = keyAtIssue(resource, steps, { type: 'update', value: undefined })
  if (key instanceof FeroError) return key
  return { key, change: { type: 'update', rows: key.rows, path: [], at: null, value: undefined }, guard, op: { kind: 'touch' }, ttl: o.ttl, timeout: o.timeout }
}

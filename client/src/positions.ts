// Positions (client DESIGN 2.8): a place in one slot's order, its epoch
// then its sequence (SHAPES 3.1).
//
// `Positions` is a process's highest position per slot of one resource, from any frame or
// answer: a picture's place, a `DELTA`'s slots touched, an `END`'s earliest place, a write's
// version and a refusal's current one. A one-time read carries its slot's as its floor
// (`positions.2`), so no copy behind what this process saw answers it.
//
// `Places` is a selection's place per slot, by which a record it had is told from a new one. Its
// cursor, what `c.cursor` gives and a `SUB` takes up again from, is its slot's for a row, and for a
// whole resource a list of its groups', each an entry of the group's log (V5-110; spec/LOG.md "A
// whole resource's place"): a commit keeps the list, and the next one makes its own (`withGroup`).
//
// `posOf` reads a position as app code gives one at the call (spec/LOG.md pick 10): 'earliest',
// 'latest', a version's text (2 to 14 characters) or a cursor's (28 or more), a negative safe
// integer as a count back, a valid date from 1970 as a time; a promise is awaited first. Anything
// else is `bad-position` at the call, as is a version or a count back on the root, which no
// partition holds; a text of a cursor's length that is no cursor is `bad-cursor`. `logReadOf`
// makes a log read's plan of a start and an end, whose `SUB`s log.ts makes, one a group.
import { rule } from './rule.ts'
import { Reader, Refused, Writer } from './codec/num.ts'
import { type Parts, readVersionText } from './codec/version.ts'
import { type Cursor, type GroupAt, type Place, type SlotAt, putCursor, readCursor } from './codec/cursor.ts'
import { type Start, type Until } from './codec/flow.ts'
import { FeroError, refused } from './error.ts'
import { dateMs } from './world.ts'

/** Whether `a` is past `b`: a later epoch, or the same epoch and a higher sequence. */
export const past = (a: Parts, b: Parts): boolean => a.epoch > b.epoch || (a.epoch === b.epoch && a.seq > b.seq)

/** Where a slot that holds nothing stands. */
export const ZERO: Parts = { epoch: 0, seq: 0 }

/** Whether `a` is at or past `b`. */
export const atOrPast = (a: Parts, b: Parts): boolean => !past(b, a)

/** A process's highest position per slot of one resource (`positions.2`). */
export class Positions {
  readonly #at = new Map<number, Parts>()

  /** Takes a position seen in a frame or an answer. */
  see(slot: number, p: Parts): void {
    const had = this.#at.get(slot)
    if (had === undefined || past(p, had)) this.#at.set(slot, { epoch: p.epoch, seq: p.seq })
  }

  /** Takes each slot's position of a place. */
  seeAll(slots: readonly SlotAt[]): void {
    for (const s of slots) this.see(s.slot, s.at)
  }

  /** The highest position seen in `slot`, if any. */
  at(slot: number): Parts | undefined { return this.#at.get(slot) }

  /** Each slot's position, by slot rising. */
  all(): SlotAt[] { return [...this.#at].map(([slot, at]) => ({ slot, at })).sort((a, b) => a.slot - b.slot) }

  /** Each slot, of `among`'s or of all, where `places` is behind the position seen (M-mono), with that position; a slot it does not name holds nothing. */
  behind(places: ReadonlyMap<number, Parts>, among: { covers(slot: number): boolean } | null = null): [number, Parts][] {
    const out: [number, Parts][] = []
    for (const x of this.#at) if (past(x[1], places.get(x[0]) ?? ZERO) && among?.covers(x[0]) !== false) out.push(x)
    return out
  }

  /** What a log read that depends on now takes with it: each slot `of` covers, with the highest position seen there, by slot rising. */
  seen(of: { covers(slot: number): boolean }): SlotAt[] {
    // Off, now is whatever the server asked holds.
    return rule('positions.2', () => this.all().filter((x) => of.covers(x.slot)), [])
  }

  /** A one-time read's cursor: its slot at the highest position seen, its floor; empty when none was seen. */
  floor(slot: number): SlotAt[] {
    const p = this.#at.get(slot)
    // Off, a one-time read carries no floor.
    return rule('positions.2', () => (p === undefined ? [] : [{ slot, at: { epoch: p.epoch, seq: p.seq } }]), [])
  }
}

/** A selection's place per slot, set in the order its records come. */
export type Places = Map<number, Parts>

/** A whole resource's place: per slot, and its cursor, in each group's log. */
export interface WholeAt { readonly places: Places, cursor: readonly GroupAt[] }

/** `all` with `x` as its group's place: a new list, so what holds the old one, a commit's cursor, keeps it. */
export const withGroup = (all: readonly GroupAt[], x: GroupAt): GroupAt[] => {
  const out = all.slice()
  const i = out.findIndex((g) => g.group >= x.group)
  out.splice(i < 0 ? out.length : i, out[i]?.group === x.group ? 1 : 0, x)
  return out
}

/** What `place` names for group `g`: a row's slot, or a whole resource's place in the group's log; null for none. */
export const placeIn = (place: Place | null, g: number): SlotAt | GroupAt | null =>
  place === null || 'slot' in place ? place : place.find((x) => x.group === g) ?? null

const B64 = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_'

/** Bytes as base64url, with no padding. */
export const base64url = (b: Uint8Array): string => {
  let out = '', acc = 0, bits = 0
  for (let i = 0; i < b.length; i++) {
    acc = (acc << 8) | (b[i] as number)
    for (bits += 8; bits >= 6;) {
      bits -= 6
      out += B64[(acc >> bits) & 63]
    }
    acc &= 63
  }
  return bits > 0 ? out + B64[(acc << (6 - bits)) & 63] : out
}

/** A cursor's text (SHAPES 3.3, as API 3.10 gives it): its bytes in base64url. */
export const cursorText = (resource: Uint8Array, incarnation: number, place: Place): string => {
  const w = new Writer(64)
  putCursor(w, { resource, incarnation, place })
  return base64url(w.bytes())
}

/** Each letter's value in base64url, -1 for a code that is none. */
const B64_VALUE = Int8Array.from({ length: 128 }, (_, c) => B64.indexOf(String.fromCharCode(c)))

/**
 * Bytes from base64url with no padding, or null for a text that is not one bytes' one text: a
 * letter past the alphabet, a length of one more than a multiple of 4, or bits left over past
 * the last byte that are not 0.
 */
export const fromBase64url = (t: string): Uint8Array | null => {
  const n = t.length
  if (n % 4 === 1) return null
  const out = new Uint8Array(Math.floor((n * 3) / 4))
  let o = 0, acc = 0, bits = 0
  for (let i = 0; i < n; i++) {
    const c = t.charCodeAt(i)
    const d = c < 128 ? (B64_VALUE[c] as number) : -1
    if (d < 0) return null
    acc = (acc << 6) | d
    bits += 6
    if (bits >= 8) {
      bits -= 8
      out[o++] = (acc >> bits) & 255
      acc &= (1 << bits) - 1
    }
  }
  return acc === 0 ? out : null
}

/** A position as app code gives it, read at the call (spec/LOG.md pick 10). */
export type Pos =
  | { kind: 'earliest' } | { kind: 'latest' }
  | { kind: 'cursor', cursor: Cursor }
  | { kind: 'version', version: Parts }
  | { kind: 'back', count: number }
  | { kind: 'time', ms: number }

/** A version's text is 2 to 14 characters, a cursor's 28 or more (SHAPES 3.2, 3.3). */
const VERSION_LEAST = 2
const VERSION_MOST = 14
const CURSOR_LEAST = 28

const WIDE = 'A version or a count back names one partition: on the root give a cursor or a time, new Date(...).'
const ANY = 'Pass a version or a cursor as fero gave it, its text, a Date, a count back such as -5, \'earliest\' or \'latest\'.'

const badPosition = (resource: string, detail: string, hint = ANY): FeroError => refused('bad-position', resource, { detail, hint })

/**
 * The position `v` of a lens, the root when `root` is true, as `what` takes it ('from' or 'to');
 * a promise is awaited first, and read as its value is.
 */
export const posOf = (v: unknown, root: boolean, resource: string, what: string): Pos | FeroError | Promise<Pos | FeroError> =>
  typeof (v as { then?: unknown } | null)?.then === 'function'
    ? Promise.resolve(v).then((x) => readPos(x, root, resource, what))
    : readPos(v, root, resource, what)

const readPos = (v: unknown, root: boolean, resource: string, what: string): Pos | FeroError => {
  if (v === 'earliest' || v === 'latest') return { kind: v }
  if (typeof v === 'string') return textPos(v, root, resource, what)
  if (typeof v === 'number') {
    if (Number.isSafeInteger(v) && v < 0) {
      // A count back names one partition's commits (`log-reader.2`).
      if (root && rule('log-reader.2', () => true, false)) return badPosition(resource, `${what}: a count back on the root`, WIDE)
      return { kind: 'back', count: -v }
    }
    // A count back is a negative literal, and a time only a Date, never a bare number (`position-args.2`).
    return rule('position-args.2', () => badPosition(resource, `${what}: ${v}, a number that is no count back`, 'A count back is negative, such as -5 for 5 commits back; a time is a Date, new Date(ms).'), timeOf(v, resource, what))
  }
  const ms = dateMs(v)
  if (ms !== null) return timeOf(ms, resource, what)
  return badPosition(resource, `${what}: ${typeof v === 'object' ? (v === null ? 'null' : 'an object') : `a ${typeof v}`}, no position`)
}

/** A time in milliseconds since 1970: a whole number from 0 (a Date that is not valid has none). */
const timeOf = (ms: number, resource: string, what: string): Pos | FeroError =>
  Number.isSafeInteger(ms) && ms >= 0 ? { kind: 'time', ms } : badPosition(resource, `${what}: a time that is not valid, or before 1970`, 'Pass a valid Date from 1970 on, new Date(ms).')

/** A version's text or a cursor's, told apart by its length (`positions.6`). */
const textPos = (t: string, root: boolean, resource: string, what: string): Pos | FeroError => {
  // Off, every text is read as a cursor.
  if (rule('positions.6', () => t.length >= CURSOR_LEAST, true)) return cursorPos(t, resource, what)
  if (t.length < VERSION_LEAST || t.length > VERSION_MOST) return badPosition(resource, `${what}: a text of ${t.length} characters, neither a version's nor a cursor's`)
  let version: Parts
  try {
    version = readVersionText(t)
  } catch (e) {
    if (!(e instanceof Refused)) throw e
    return badPosition(resource, `${what}: ${e.message}`)
  }
  // A version names a record, and so one partition's commit.
  return root ? badPosition(resource, `${what}: a version on the root`, WIDE) : { kind: 'version', version }
}

/** A cursor's text, read strictly: its bytes in base64url, one whole cursor. */
const cursorPos = (t: string, resource: string, what: string): Pos | FeroError => {
  const b = fromBase64url(t)
  if (b !== null) {
    try {
      const r = new Reader(b)
      const cursor = readCursor(r)
      if (r.done()) return { kind: 'cursor', cursor }
    } catch (e) {
      if (!(e instanceof Refused)) throw e
    }
  }
  return refused('bad-cursor', resource, { detail: `${what}: a text that is no cursor's`, hint: 'Pass a cursor as fero gave it, its text, whole.' })
}

/** What a cursor is checked against: the resource's id and the incarnation its open learned (`opens.ts`). */
export interface CursorHome { readonly id: Uint8Array, readonly incarnation: number, readonly name: string }

/**
 * `bad-cursor` for a cursor of another resource than `res`, or of another incarnation of it
 * (`subscribe.35`), else null. An incarnation rises at a restore or a recovery, whose log starts
 * again: a cursor from before names no place in it.
 */
export const cursorOfOther = (p: Pos, res: CursorHome): FeroError | null => {
  if (p.kind !== 'cursor' || !rule('subscribe.35', () => true, false)) return null
  const r = p.cursor.resource
  if (r.length !== res.id.length || !r.every((x, i) => x === res.id[i])) return refused('bad-cursor', res.name, { detail: 'a cursor of another resource', hint: 'Pass a cursor this resource gave.' })
  return p.cursor.incarnation === res.incarnation ? null
    : refused('bad-cursor', res.name, { detail: 'a cursor from before a restore of the resource', hint: 'Read again from \'earliest\' or \'latest\': the log started again at the restore, so a cursor from before names no place in it.' })
}

/**
 * A log read's plan (SHAPES 7.6): its start and its end, and the places a cursor gave them. A start
 * or an end at a place with no cursor is now's.
 */
export interface LogPlan { readonly from: Place | null, readonly start: Start, readonly to: Place | null, readonly end: Until }

/** The plan of a start and an end, or none: a count back and 'earliest' start a read and never end one, so as `to` they are `bad-position`. */
export const logReadOf = (from: Pos, to: Pos | null, resource: string): LogPlan | FeroError => {
  let end: Until
  if (to === null) end = { kind: 'never' }
  else if (to.kind === 'latest' || to.kind === 'cursor') end = { kind: 'place', place: [] }
  else if (to.kind === 'version' || to.kind === 'time') end = to
  else return badPosition(resource, `to: ${to.kind === 'back' ? 'a count back' : '\'earliest\''}, which starts a read`, 'End at a version, a cursor, a Date or \'latest\'.')
  const start: Start = from.kind === 'latest' || from.kind === 'cursor' ? { kind: 'place' } : from
  return { from: from.kind === 'cursor' ? from.cursor.place : null, start, to: to?.kind === 'cursor' ? to.cursor.place : null, end }
}

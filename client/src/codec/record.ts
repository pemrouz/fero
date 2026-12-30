// A record in the log (SHAPES 5.2): one write, or one fact about a writer's stream, inside a
// batch. The twin of wire's record.rs.
//
// | # | Field | Bytes |
// |---|---|---|
// | 1 | length | varint: the bytes of the rest of the record |
// | 2 | kind | u8: bits 0 to 1 the change's type, 2 to 4 the record kind, 5 `at` follows, 6 a mark (fields 5 and 6 are a deriver reader's stream and mark), 7 more flags follow |
// | 3 | more flags | u8s, when bit 7 is set: each byte's bit 7 says one more follows |
// | 4 | slot sequence | varint |
// | 5 | stream | u64, kept as a bigint: a stream is 8 bytes, never a number |
// | 6, 7 | number, floor | varints |
// | 8 to 10 | not used | dropped: the stream and number carry the mark |
// | 11 | the change | as SHAPES 5.1; for an outcome, its key with no field-path step, then the outcome; for a bare mark, its output slot as a u16 |
// | 12 to 15 | the tail | the rest, up to the length, kept as bytes and stepped over |
//
// **The kinds** (SHAPES 11.3): 0 a data change; 1 an outcome with no change, then 1 a resent
// attempt's refusal and its code, 2 a remove of nothing, 3 a call taken, or 4 a room write that
// made no record, whose key is its room's one step (BadOutcome else); 2 a bare mark, with no
// change, only its output slot; 3 an expiry, read as a change, the remove of a whole row, with
// its reason. 5 and 6 may be skipped: only fields 1 to 4 are read, and the rest is the tail;
// the skipped record keeps its kind byte's other bits, so it is written back as it came. 4 and
// 7 must be understood, as must change type 3 in a record of any kind: each is refused
// MustUnderstand, never stepped over (`subscribe.42`'s codec half; the selection ends on it).
//
// **An expiry time and an expiry** (spec/SURFACE.md 5.13 picks 3 and 4; wire's record.rs). A
// whole-row set the leader stamps with a row's end has more-flags bit 0, field 12 after the
// change, the end as a varint of milliseconds in writer time, not 0, and field 15 last, its
// length, the ttl it came from, from 1 to 2^53 - 1 (BadTtl else, and for an end with no length
// after it): the read keeps them in the tail, and `expiryOf` and `lengthOf` read them from there.
// An expiry (kind 3) has one form: change type 2,
// no `at`, no mark and no more flags (BadKind else); its key with no field-path step, then its
// reason, 1 ttl, 2 max, 3 where, 4 session (BadOutcome else). A record read from one carries
// `reason`; a record with `reason` is written as one.
//
// **A lock** (spec/SURFACE.md 5.16; wire's record.rs). A write taken under a `lock` guard has
// more-flags bit 2 and field 13 on its first record: the lock's name as text, then its token as
// a position, after field 12 when bit 0 is set too; a remove of nothing taken under one carries
// it on its outcome, before field 15. The read keeps it in the tail, and `lockOf` reads it from
// there. Of the more flags a data change sets only bits 0 to 2, a remove of nothing only bit 2,
// no other outcome nor a bare mark any (BadKind else, both ways), and fields 12, 13 and 15 are
// read strictly when their bits say they follow.
//
// **A tie** (spec/SURFACE.md 5.17; wire's record.rs). A whole-row set written `while: 'session'`
// has more-flags bit 1, with no field: the record's stream names the session (`tiedOf`). Only a
// whole-row update with no `at`, in a stream not 0 and with no bit 63, sets it (BadKind else,
// both ways).
//
// **Marks** (SHAPES 5.2 fields 2, 5 and 6; server/derive/DESIGN.md 3). A deriver reader writes
// on a stream of its own, bit 63 set, and its numbers are its marks: the source record's
// sequence × 256 and the write's place among that record's writes to one output slot, 255 for
// a bare mark. Bit 6 of the kind byte is set exactly when the stream's bit 63 is: a record
// where the two disagree is refused BadMark. The numbers say which they are (`mark: true`), and
// the writer sets bit 6 from them. A mark's number and floor are bigints: past a source
// sequence of 2^45 a mark passes 2^53 (server/derive/DESIGN.md 2.2), and a derived record must
// read on every client however long its source has run.
//
// **The read** is strict, by wire's names and in wire's order, and leaves the reader where it
// was: BadKind for the bits of a kind byte that do not fit together, EmptyFlags for a last
// more-flags byte of 0, BadMark for a bit 6 that does not match the stream, BadSlot for a bare
// mark's output slot of 4,096 or more, BadOutcome, PastEnd for a field past the record's
// length. The slot sequence is a JavaScript number: one at 2^53 or more is refused UnsafeNumber,
// after every check wire makes, so bytes wire refuses get wire's name. A plain stream's number
// and floor are numbers too, and bigints from 2^53 on, never refused: a client of another make may
// write one, no reader here uses it, and a refusal would keep every client off that group.
import { Reader, Refused, SAFE_END } from './num.ts'
import { SLOTS } from './slot.ts'
import { readText } from './text.ts'
import { type Parts, readPosition } from './version.ts'
import { rule } from '../rule.ts'
import { type Change, type Step, HAS_AT, HAS_MARK, HAS_MORE, readChange, readKey, typeOf } from './change.ts'

export const KIND_CHANGE = 0
export const KIND_OUTCOME = 1
export const KIND_MARK = 2
export const KIND_EXPIRY = 3

/** A record's more-flags bit 0 (SHAPES 5.2 field 3): field 12, the row's end, follows the change. */
export const MORE_EXPIRY = 0x01
/** A record's more-flags bit 1 (SHAPES 5.2 field 3): the row is tied to the record's stream, with no field. */
export const MORE_TIE = 0x02
/** A record's more-flags bit 2 (SHAPES 5.2 field 3): field 13, the lock, follows, after field 12 when bit 0 is set too. */
export const MORE_LOCK = 0x04

/** Why fero removed a row: an expiry's reason (SHAPES 5.2 field 11 of kind 3), by its byte from 1. */
export type Reason = 'ttl' | 'max' | 'where' | 'session'
export const REASONS: readonly Reason[] = ['ttl', 'max', 'where', 'session']

/** An expiry's one kind byte: change type 2, a remove, and record kind 3. */
export const EXPIRY_KIND = 2 | (KIND_EXPIRY << 2)

/** The record kind of a kind byte: bits 2 to 4. */
export const recordKind = (kind: number): number => (kind >> 2) & 7

/**
 * A record's stream fields (5 to 7). On a deriver reader's stream (bit 63) the number and floor
 * are marks, bigints, and `mark` is true; on any other they are JavaScript numbers below 2^53, and
 * bigints from there on.
 */
export type Numbers =
  | { mark?: false, stream: bigint, number: number | bigint, floor: number | bigint }
  | { mark: true, stream: bigint, number: bigint, floor: bigint }

/** A stream's bit 63: set on a deriver reader's stream, and on no other (SHAPES 5.2 field 5). */
export const MARK_STREAM = 1n << 63n

/** Whether a stream is a deriver reader's, bit 63 set: then its number is a mark, and bit 6 is set. */
export const isMarkStream = (stream: bigint): boolean => (stream & MARK_STREAM) !== 0n

/**
 * What an outcome record says. A refusal's code is never 0, which means done. A remove of nothing
 * is outcome 2; with `room`, outcome 4, a room write that made no record (spec/SURFACE.md 5.9,
 * "The answers"): one kind, so a reader of outcomes needs no other.
 */
export type Outcome = { kind: 'refusal', code: number } | { kind: 'nothing', room?: true } | { kind: 'call-taken' }

/** What a record holds, by its kind. */
export type Body =
  | { kind: 'change', numbers: Numbers, change: Change }
  | { kind: 'outcome', numbers: Numbers, rows: Step[], outcome: Outcome }
  | { kind: 'mark', numbers: Numbers, slot: number }
  | { kind: 'skipped', code: number, bits: number }

/**
 * A record. `more` is the more-flags bytes, empty when bit 7 is clear; `tail` the bytes stepped
 * over. `reason` is there only on an expiry (kind 3), whose body is the remove of a whole row.
 */
export interface LogRecord { seq: number, more: Uint8Array, body: Body, tail: Uint8Array, reason?: Reason }

/**
 * Field 12, a row's end in writer time, when more-flags bit 0 says it follows the change: the
 * tail's first varint. Null when the bit is clear, or the tail does not start with a varint,
 * which no writer makes.
 */
export const expiryOf = (rec: LogRecord): number | null => {
  if (rec.more.length === 0 || ((rec.more[0] as number) & MORE_EXPIRY) === 0) return null
  try {
    const v = new Reader(rec.tail).varintOrBig()
    return v < SAFE_END ? v : null
  } catch {
    return null
  }
}

/**
 * Field 15, the length of a row's end, the ttl it came from, when more-flags bit 0 says it
 * follows: last in the tail, after fields 12 and 13. Null when the bit is clear; a record read
 * strictly has it.
 */
export const lengthOf = (rec: LogRecord): number | null => {
  const flags = rec.more.length === 0 ? 0 : rec.more[0] as number
  if ((flags & MORE_EXPIRY) === 0) return null
  try {
    const r = new Reader(rec.tail)
    r.varintOrBig()
    if (flags & MORE_LOCK) {
      readText(r)
      readPosition(r)
    }
    const v = r.varintOrBig()
    return v < SAFE_END ? v : null
  } catch {
    return null
  }
}

/**
 * Field 13, the lock a write was taken under, when more-flags bit 2 says it follows: in the tail,
 * after field 12 when bit 0 is set too. Null when the bit is clear; a record read strictly has the
 * field in its form.
 */
export const lockOf = (rec: LogRecord): { name: string, token: Parts } | null => {
  const flags = rec.more.length === 0 ? 0 : rec.more[0] as number
  if ((flags & MORE_LOCK) === 0) return null
  try {
    const r = new Reader(rec.tail)
    if (flags & MORE_EXPIRY) r.varintOrBig()
    const name = readText(r)
    return { name, token: readPosition(r) }
  } catch {
    return null
  }
}

/** Whether a record ties its row to its stream (more-flags bit 1), which a strict read took only on a whole-row update. */
export const tiedOf = (rec: LogRecord): boolean => rec.more.length > 0 && ((rec.more[0] as number) & MORE_TIE) !== 0

/** Whether a data change may tie its row: a whole-row update with no `at`, in a stream not 0 and with no bit 63. */
const mayTie = (numbers: Numbers, c: Change): boolean =>
  c.type === 'update' && c.at === null && c.path.length === 0 && numbers.stream !== 0n && numbers.mark !== true

/**
 * Checks a record's more flags against what it holds, and reads the fields they say follow from
 * its tail, strictly (SHAPES 5.2): a data change sets only bits 0 to 2, bit 1 as `mayTie` says, a
 * remove of nothing only bit 2, no other outcome nor a bare mark any (BadKind). A skipped kind is
 * not checked.
 */
export const checkMoreFields = (more: Uint8Array, body: Body, tail: Uint8Array): void => {
  if (more.length === 0 || body.kind === 'skipped') return
  const may = body.kind === 'change' ? MORE_EXPIRY | MORE_LOCK | (mayTie(body.numbers, body.change) ? MORE_TIE : 0)
    : body.kind === 'outcome' && body.outcome.kind === 'nothing' && body.outcome.room !== true ? MORE_LOCK : 0
  const flags = more[0] as number
  if (more.length !== 1 || (flags & ~may) !== 0) throw new Refused('BadKind', 'a more flag the record\'s kind never sets')
  const r = new Reader(tail)
  // An end is writer time plus a length of 1 at least: never 0.
  if ((flags & MORE_EXPIRY) && r.varintOrBig() === 0) throw new Refused('BadTtl', 'an end of 0')
  if (flags & MORE_LOCK) {
    readText(r)
    readPosition(r)
  }
  // The end's length, last of the fields this reader knows: an end with none is a record of the
  // journal's format version 1.
  if (flags & MORE_EXPIRY) {
    let length: number
    try {
      length = r.varintOrBig()
    } catch (e) {
      if (e instanceof Refused && e.why === 'PastEnd') throw new Refused('BadTtl', 'an end with no length after it')
      throw e
    }
    if (length === 0 || !(length < SAFE_END)) throw new Refused('BadTtl', `an end's length of ${length}`)
  }
}

export const OUTCOME_REFUSAL = 1
export const OUTCOME_NOTHING = 2
export const OUTCOME_CALL_TAKEN = 3
export const OUTCOME_ROOM_NOTHING = 4

/** Outcome 4's key is a room, one step (SHAPES 5.2 field 11): a key of more steps names a row. */
export const NOT_A_ROOM = 'a room write\'s outcome whose key is not one step'

const NONE = new Uint8Array(0)

/** The bits of a skipped record's kind byte kept with it: the change's type, `at` and the mark. */
export const SKIPPED_BITS = 3 | HAS_AT | HAS_MARK

/** An outcome's field 11, read strictly. */
export const readOutcome = (r: Reader): { rows: Step[], outcome: Outcome } => {
  const at = r.at
  try {
    const key = { rows: [] as Step[], path: [] as Step[] }
    readKey(r, key)
    if (key.path.length !== 0) throw new Refused('BadOutcome', 'a field path')
    let outcome: Outcome
    switch (r.u8()) {
      case OUTCOME_REFUSAL: {
        const code = r.u8()
        if (code === 0) throw new Refused('BadOutcome', 'refusal code 0')
        outcome = { kind: 'refusal', code }
        break
      }
      case OUTCOME_NOTHING: outcome = { kind: 'nothing' }; break
      case OUTCOME_CALL_TAKEN: outcome = { kind: 'call-taken' }; break
      case OUTCOME_ROOM_NOTHING:
        if (key.rows.length !== 1) throw new Refused('BadOutcome', NOT_A_ROOM)
        outcome = { kind: 'nothing', room: true }
        break
      default: throw new Refused('BadOutcome')
    }
    return { rows: key.rows, outcome }
  } catch (e) {
    r.at = at
    throw e
  }
}

/** A bare mark's field 11: its output slot, below 4,096. A refused read leaves the reader where it was. */
export const readOutputSlot = (r: Reader): number => {
  const at = r.at
  const slot = r.u16()
  if (slot >= SLOTS) {
    r.at = at
    throw new Refused('BadSlot')
  }
  return slot
}

/** A plain stream's number or floor: a bigint from 2^53 on. */
const readPlain = (r: Reader): number | bigint => {
  const at = r.at
  const v = r.varintOrBig()
  if (v !== Infinity) return v
  r.at = at
  return r.varintBig()
}

/** Fields 5 to 7. */
const readNumbers = (r: Reader): Numbers => {
  const stream = r.u64()
  if (isMarkStream(stream)) return { mark: true, stream, number: r.varintBig(), floor: r.varintBig() }
  return { stream, number: readPlain(r), floor: readPlain(r) }
}

/**
 * One record, read strictly, as wire reads it, but for its slot sequence: one past 2^53 reads as
 * Infinity, for `checkSafe` to refuse once every other check is made.
 */
export const readRecordLoose = (r: Reader): LogRecord => {
  const at = r.at
  try {
    const len = r.varintOrBig()
    const b = r.take(len)
    const inner = new Reader(b)
    const kind = inner.u8()
    let code = recordKind(kind)
    if ((kind & 3) === 3 || code === 4 || code === 7) {
      // A code the client does not know, marked must-understand: refused, never stepped over.
      // Switched off, the record is stepped over as a kind a reader may skip.
      rule('subscribe.42', () => { throw new Refused('MustUnderstand', (kind & 3) === 3 ? 'change type 3' : `record kind ${code}`) })
      code = 5
    } else if (code === KIND_OUTCOME || code === KIND_MARK) {
      if (kind & (3 | HAS_AT) || (code === KIND_MARK && !(kind & HAS_MARK))) throw new Refused('BadKind')
    } else if (code === KIND_EXPIRY && kind !== EXPIRY_KIND) {
      // An expiry has one kind byte: a remove, nothing else set.
      throw new Refused('BadKind', 'an expiry\'s kind byte')
    }
    let more = NONE
    if (kind & HAS_MORE) {
      const from = inner.at
      while (inner.u8() & HAS_MORE) { /* one more follows */ }
      if (inner.b[inner.at - 1] === 0) throw new Refused('EmptyFlags')
      more = b.slice(from, inner.at)
    }
    const seq = inner.varintOrBig()
    let body: Body
    let reason: Reason | undefined
    if (code === KIND_CHANGE || code === KIND_OUTCOME || code === KIND_MARK || code === KIND_EXPIRY) {
      const numbers = readNumbers(inner)
      if (isMarkStream(numbers.stream) !== ((kind & HAS_MARK) !== 0)) throw new Refused('BadMark', 'bit 6 against the stream\'s bit 63')
      if (code === KIND_CHANGE) body = { kind: 'change', numbers, change: readChange(inner, typeOf(kind), (kind & HAS_AT) !== 0) }
      else if (code === KIND_OUTCOME) {
        const o = readOutcome(inner)
        body = { kind: 'outcome', numbers, rows: o.rows, outcome: o.outcome }
      } else if (code === KIND_MARK) {
        body = { kind: 'mark', numbers, slot: readOutputSlot(inner) }
      } else {
        const change = readChange(inner, 'remove', false)
        if (change.path.length !== 0) throw new Refused('BadOutcome', 'an expiry with a field path')
        reason = REASONS[inner.u8() - 1]
        if (reason === undefined) throw new Refused('BadOutcome', 'an expiry\'s reason')
        body = { kind: 'change', numbers, change }
      }
    } else {
      body = { kind: 'skipped', code: recordKind(kind), bits: kind & SKIPPED_BITS }
    }
    const rec: LogRecord = { seq, more, body, tail: b.slice(inner.at) }
    checkMoreFields(more, body, rec.tail)
    if (reason !== undefined) rec.reason = reason
    return rec
  } catch (e) {
    r.at = at
    throw e
  }
}

/** Refuses UnsafeNumber for a record whose slot sequence is 2^53 or more. */
export const checkSafe = (rec: LogRecord): void => {
  if (!(rec.seq < SAFE_END)) throw new Refused('UnsafeNumber', 'a slot sequence of 2^53 or more')
}


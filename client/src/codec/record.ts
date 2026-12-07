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
// attempt's refusal and its code, 2 a remove of nothing, or 3 a call taken; 2 a bare mark, with
// no change, only its output slot. 5 and 6 may be skipped: only fields 1 to 4 are read, and
// the rest is the tail; the skipped record keeps its kind byte's other bits, so it is written
// back as it came. 3, 4 and 7 must be understood, as must change type 3 in a record of any
// kind: each is refused MustUnderstand, never stepped over (`subscribe.42`'s codec half; the
// selection ends on it, at step C5).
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
// length. The slot sequence, and a plain stream's number and floor, are JavaScript numbers: one
// at 2^53 or more is refused UnsafeNumber, after every check wire makes, so bytes wire refuses
// get wire's name.
//
// **The writer** puts the record whole, its length first, and refuses what the read refuses:
// numbers that say `mark` on a stream without bit 63, or a stream with bit 63 in numbers that
// do not, are refused BadMark, as is a bare mark on a plain stream (wire's writer puts that one
// without bit 6, and wire's read refuses it as BadKind). A slot sequence, number or floor of
// 2^53 or more is refused UnsafeNumber only once every other check has passed, as the read
// does: `putRecordLoose` writes 0 in its place and says so, and a caller that puts records
// inside a batch or a DELTA refuses at its own end, so a later record's fault, or the
// message's own, is named first.
import { Reader, Writer, Refused, SAFE_END, isWide, varintLen } from './num.ts'
import { SLOTS } from './slot.ts'
import { rule } from '../rule.ts'
import { type Change, type Step, HAS_AT, HAS_MARK, HAS_MORE, changeBits, putChange, putSteps, readChange, readKey, typeOf } from './change.ts'

export const KIND_CHANGE = 0
export const KIND_OUTCOME = 1
export const KIND_MARK = 2

/** The record kind of a kind byte: bits 2 to 4. */
export const recordKind = (kind: number): number => (kind >> 2) & 7

/**
 * A record's stream fields (5 to 7). On a deriver reader's stream (bit 63) the number and floor
 * are marks, bigints, and `mark` is true; on any other they are JavaScript numbers below 2^53.
 */
export type Numbers =
  | { mark?: false, stream: bigint, number: number, floor: number }
  | { mark: true, stream: bigint, number: bigint, floor: bigint }

/** A stream's bit 63: set on a deriver reader's stream, and on no other (SHAPES 5.2 field 5). */
export const MARK_STREAM = 1n << 63n

/** Whether a stream is a deriver reader's, bit 63 set: then its number is a mark, and bit 6 is set. */
export const isMarkStream = (stream: bigint): boolean => (stream & MARK_STREAM) !== 0n

/** What an outcome record says. A refusal's code is never 0, which means done. */
export type Outcome = { kind: 'refusal', code: number } | { kind: 'nothing' } | { kind: 'call-taken' }

/** What a record holds, by its kind. */
export type Body =
  | { kind: 'change', numbers: Numbers, change: Change }
  | { kind: 'outcome', numbers: Numbers, rows: Step[], outcome: Outcome }
  | { kind: 'mark', numbers: Numbers, slot: number }
  | { kind: 'skipped', code: number, bits: number }

/** A record. `more` is the more-flags bytes, empty when bit 7 is clear; `tail` the bytes stepped over. */
export interface LogRecord { seq: number, more: Uint8Array, body: Body, tail: Uint8Array }

const OUTCOME_REFUSAL = 1
const OUTCOME_NOTHING = 2
const OUTCOME_CALL_TAKEN = 3

const NONE = new Uint8Array(0)

/** The bits of a skipped record's kind byte kept with it: the change's type, `at` and the mark. */
const SKIPPED_BITS = 3 | HAS_AT | HAS_MARK

/** An outcome's field 11: the row's key with no field path, then the outcome. */
export const putOutcome = (w: Writer, rows: readonly Step[], o: Outcome): void => {
  if (rows.length === 0) throw new Refused('EmptyKey')
  const n = w.n
  try {
    putSteps(w, rows)
    w.varint(0)
    switch (o.kind) {
      case 'refusal':
        if (!(Number.isInteger(o.code) && o.code >= 1 && o.code <= 255)) throw new Refused('BadOutcome', `refusal code ${o.code}`)
        w.u8(OUTCOME_REFUSAL)
        w.u8(o.code)
        return
      case 'nothing': w.u8(OUTCOME_NOTHING); return
      case 'call-taken': w.u8(OUTCOME_CALL_TAKEN); return
      default: throw new Refused('BadOutcome')
    }
  } catch (e) {
    w.n = n
    throw e
  }
}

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
      default: throw new Refused('BadOutcome')
    }
    return { rows: key.rows, outcome }
  } catch (e) {
    r.at = at
    throw e
  }
}

/** Checks more-flags bytes: at least one, each but the last with bit 7 set, the last not 0. */
const checkMore = (more: Uint8Array): void => {
  const n = more.length
  for (let i = 0; i < n; i++) {
    const b = more[i] as number
    const last = i === n - 1
    if (last ? b & HAS_MORE : !(b & HAS_MORE)) throw new Refused('Unencodable', 'more flags that do not end at their last byte')
    if (last && b === 0) throw new Refused('EmptyFlags')
  }
}

/** A bare mark's output slot: a whole number below 4,096. */
const checkSlot = (slot: number): void => {
  if (!(Number.isInteger(slot) && slot >= 0)) throw new Refused('Unencodable', `an output slot of ${slot}`)
  if (slot >= SLOTS) throw new Refused('BadSlot')
}

/** A mark's number or floor: a bigint from 0 below 2^64. */
const checkMarkNumber = (v: bigint, what: string): void => {
  if (!(typeof v === 'bigint' && v >= 0n && v < 1n << 64n)) throw new Refused('Unencodable', `a mark's ${what} of ${String(v)}`)
}

/**
 * Puts a record whole, its length first, as putRecord does, but for a slot sequence, or a plain
 * stream's number or floor, of 2^53 or more: it writes 0 in its place and gives true, for its
 * caller to refuse UnsafeNumber once the caller's own checks pass. A refusal leaves the writer
 * as it was; so does the caller's, which drops these bytes.
 */
export const putRecordLoose = (w: Writer, rec: LogRecord): boolean => {
  const start = w.n
  try {
    const body = rec.body
    let kind: number
    if (body.kind === 'change') kind = changeBits(body.change)
    else if (body.kind === 'outcome') kind = KIND_OUTCOME << 2
    else if (body.kind === 'mark') kind = KIND_MARK << 2
    else {
      if (body.code !== 5 && body.code !== 6) throw new Refused('MustUnderstand', `record kind ${body.code}`)
      if (!(Number.isInteger(body.bits) && (body.bits & ~SKIPPED_BITS) === 0)) throw new Refused('Unencodable', `kind byte bits ${body.bits}`)
      if ((body.bits & 3) === 3) throw new Refused('MustUnderstand', 'change type 3')
      kind = (body.code << 2) | body.bits
    }
    if (rec.more.length > 0) {
      checkMore(rec.more)
      kind |= HAS_MORE
    }
    if (body.kind !== 'skipped') {
      const nb = body.numbers
      if (!(typeof nb.stream === 'bigint' && nb.stream >= 0n && nb.stream < 1n << 64n)) throw new Refused('Unencodable', `a stream of ${String(nb.stream)}`)
      // Bit 6 from the numbers, which must say what the stream is: a deriver reader's stream
      // marks its records, and only it.
      if (isMarkStream(nb.stream) !== (nb.mark === true)) throw new Refused('BadMark', 'numbers whose mark is not the stream\'s bit 63')
      if (body.kind === 'mark' && nb.mark !== true) throw new Refused('BadMark', 'a bare mark on a stream without bit 63')
      if (nb.mark === true) kind |= HAS_MARK
      if (body.kind === 'mark') checkSlot(body.slot)
    }
    let wide = isWide(rec.seq, 'slot sequence')
    // One byte kept for the length, which is most often one byte; moved over if it is longer.
    w.room(1)
    w.n++
    w.u8(kind)
    w.raw(rec.more)
    w.varint(wide ? 0 : rec.seq)
    if (body.kind !== 'skipped') {
      const nb = body.numbers
      w.u64(nb.stream)
      if (nb.mark === true) {
        checkMarkNumber(nb.number, 'number')
        checkMarkNumber(nb.floor, 'floor')
        w.varintBig(nb.number)
        w.varintBig(nb.floor)
      } else {
        const number = isWide(nb.number, 'number')
        const floor = isWide(nb.floor, 'floor')
        wide = wide || number || floor
        w.varint(number ? 0 : nb.number)
        w.varint(floor ? 0 : nb.floor)
      }
      if (body.kind === 'change') putChange(w, body.change)
      else if (body.kind === 'outcome') putOutcome(w, body.rows, body.outcome)
      else w.u16(body.slot)
    }
    w.raw(rec.tail)
    const len = w.n - start - 1
    const k = varintLen(len)
    if (k > 1) {
      w.room(k - 1)
      w.b.copyWithin(start + k, start + 1, w.n)
      w.n += k - 1
    }
    w.varintAt(start, len)
    return wide
  } catch (e) {
    w.n = start
    throw e
  }
}

/**
 * Puts a record whole, its length first. A skipped kind writes fields 1 to 4 and its tail. A
 * slot sequence, number or floor of 2^53 or more is refused UnsafeNumber once the record's
 * other checks pass. A refusal leaves the writer as it was.
 */
export const putRecord = (w: Writer, rec: LogRecord): void => {
  const start = w.n
  if (putRecordLoose(w, rec)) {
    w.n = start
    throw new Refused('UnsafeNumber', 'a slot sequence, number or floor of 2^53 or more')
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

/** Fields 5 to 7. */
const readNumbers = (r: Reader): Numbers => {
  const stream = r.u64()
  if (isMarkStream(stream)) return { mark: true, stream, number: r.varintBig(), floor: r.varintBig() }
  return { stream, number: r.varintOrBig(), floor: r.varintOrBig() }
}

/**
 * One record, read strictly, as wire reads it, but for the numbers it keeps as JavaScript
 * numbers (the slot sequence, and a plain stream's number and floor): one past 2^53 reads as
 * Infinity, for `checkSafe` to refuse once every other check is made. A mark's are bigints.
 */
export const readRecordLoose = (r: Reader): LogRecord => {
  const at = r.at
  try {
    const len = r.varintOrBig()
    const b = r.take(len)
    const inner = new Reader(b)
    const kind = inner.u8()
    let code = recordKind(kind)
    if ((kind & 3) === 3 || code === 3 || code === 4 || code === 7) {
      // A code the client does not know, marked must-understand: refused, never stepped over.
      // Switched off, the record is stepped over as a kind a reader may skip.
      rule('subscribe.42', () => { throw new Refused('MustUnderstand', (kind & 3) === 3 ? 'change type 3' : `record kind ${code}`) })
      code = 5
    } else if (code === KIND_OUTCOME || code === KIND_MARK) {
      if (kind & (3 | HAS_AT) || (code === KIND_MARK && !(kind & HAS_MARK))) throw new Refused('BadKind')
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
    if (code === KIND_CHANGE || code === KIND_OUTCOME || code === KIND_MARK) {
      const numbers = readNumbers(inner)
      if (isMarkStream(numbers.stream) !== ((kind & HAS_MARK) !== 0)) throw new Refused('BadMark', 'bit 6 against the stream\'s bit 63')
      if (code === KIND_CHANGE) body = { kind: 'change', numbers, change: readChange(inner, typeOf(kind), (kind & HAS_AT) !== 0) }
      else if (code === KIND_OUTCOME) {
        const o = readOutcome(inner)
        body = { kind: 'outcome', numbers, rows: o.rows, outcome: o.outcome }
      } else {
        body = { kind: 'mark', numbers, slot: readOutputSlot(inner) }
      }
    } else {
      body = { kind: 'skipped', code: recordKind(kind), bits: kind & SKIPPED_BITS }
    }
    return { seq, more, body, tail: b.slice(inner.at) }
  } catch (e) {
    r.at = at
    throw e
  }
}

/** Refuses UnsafeNumber for a record whose slot sequence, or plain stream's number or floor, is 2^53 or more. */
export const checkSafe = (rec: LogRecord): void => {
  const body = rec.body
  if (!(rec.seq < SAFE_END) || (body.kind !== 'skipped' && body.numbers.mark !== true && !(body.numbers.number < SAFE_END && body.numbers.floor < SAFE_END))) {
    throw new Refused('UnsafeNumber', 'a slot sequence, number or floor of 2^53 or more')
  }
}

/** One record, read strictly. A refused read leaves the reader where it was. */
export const readRecord = (r: Reader): LogRecord => {
  const at = r.at
  const rec = readRecordLoose(r)
  try {
    checkSafe(rec)
  } catch (e) {
    r.at = at
    throw e
  }
  return rec
}

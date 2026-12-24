// An ASK (SHAPES 7.5), and one item of it (fields 14 and 15): a write, the change a client asks
// the leader to make and what must hold for the leader to take it, or a deriver's bare mark.
// The twin of wire's ask.rs. The whole ASK is at the end of this file.
//
// | # | Field | Bytes |
// |---|---|---|
// | 14 | the change | a kind byte as SHAPES 5.2 field 2, then the change as 5.1; for a bare mark, the kind byte, then the output slot as a u16 |
// | 15 | the guard | a u8 kind, then its operand; a bare mark has none |
// | 16 | the op | with more-flags bit 5 only: a u8 kind, then for the bounded add its bounds |
// | 17 | not used | dropped: a write's mark is bit 6 with the ask's stream and number |
// | 20 | the ttl | with more-flags bit 0 only: a varint, milliseconds, 1 to 2^53 − 1, after the guard and before the op |
//
// The guard's kinds: 0 none; 1 `version`, a position; 2 `equals`, a value; 3 `absent`; 4
// `present`; 5 `lock`, the lock's name as text, then its token as a position; 6 `expired`. A
// kind of 7 or more is refused BadGuard: a guard the leader does not know is never a write
// taken unguarded.
//
// A write's kind byte has record kind 0. Change type 3 is refused MustUnderstand before anything
// else in the byte (SHAPES 11.11 rule 3); then another record kind is refused BadKind. The
// change's bytes are a record's field 11 as they stand, so the leader copies them once, and a
// resend puts a fresh head before the same bytes (write-surface.2).
//
// **Ops** (field 16; wire's op.rs). A write with an op sets bit 7 of its kind byte, and the
// more-flags byte after it is exactly bit 5 (MORE_OP); any other more-flags byte is BadKind. The
// change is an update with no `at` (else BadOp), and its value is the operand. After the guard
// comes the op: a u8 kind, 1 add, 2 max, 3 min, 4 add with bounds, 5 merge (since the merges'
// step, spec/SURFACE.md 5.9: no bytes past its kind, its operand an object); for 4, a u8 that
// says which bounds follow, bit 0 a min and bit 1 a max, then each as a value, the min first.
// Another kind, or a bounds byte of 0 or with another bit, is BadOp. The bytes say nothing of the
// operand's kind or a bound's: the leader judges them.
//
// **A ttl and a touch** (spec/SURFACE.md 5.13 picks 7 and 8; wire's ask.rs). More-flags bit 0
// (MORE_TTL) says field 20, the write's ttl in milliseconds, follows the guard, before an op: on
// an update with no `at` (else BadTtl), from 1 to 2^53 − 1 (else BadTtl). The legal more-flags
// bytes are 0x01, 0x20, 0x21 and 0x40, and with the tie below 0x02, 0x03, 0x22 and 0x23; any
// other is BadKind. A field write may carry a ttl: the leader refuses it `field-ttl`. Op kind 6
// is `touch`: its change an update of a whole row, no `at`, its value undefined, in an ask of
// one write (each else BadOp).
//
// **A tie** (spec/SURFACE.md 5.17; wire's ask.rs). More-flags bit 1 (MORE_TIE) says the write ties
// its row to the ask's stream, its session, with no field, alone or with a ttl, an op or both: on
// an update with no `at` (else the ttl's or the op's refusal, or BadKind alone), never marked, and
// never on a touch (BadOp); in an ask whose stream is not 0 and has no bit 63 (BadKind, before the
// mark's check). A field write may carry one: the leader refuses it `field-ttl`.
//
// **A room write** (spec/SURFACE.md 5.9, since the merges' and rooms' step; wire's ask.rs). Its
// kind byte sets bit 7 and the more-flags byte after it is exactly bit 6 (MORE_ROOM), the ask's
// alone. `room.set(rows)` is an update of the room's one step, no field path, its value an
// object of the rows; `room.remove()` a remove of it; the guard is none. Anything else is
// BadRoom: a row key of more or fewer steps than one (no step at all is EmptyKey, as for any
// write), a field path, `at` or an insert, an update whose value is not an object, a guard, and a
// room write in a batch. Bits 5 and 6 together are BadKind; a mark on one is BadMark.
//
// **Marks** (SHAPES 7.5 field 14; server/derive/DESIGN.md 3). A deriver's write sets bit 6 of
// its kind byte (`marked`): the ask's stream is the reader's, bit 63 set, and its number the
// mark. The stream is not in the item's bytes, so `checkMark` holds the rule that the two
// agree, for the reader and the writer of the whole ask. A **bare mark** is an item of its own:
// the kind byte 0x48 (record kind 2, bit 6, change type 0, no `at`, no more flags), then its
// output slot as a u16, with no key, change or guard. `readAskItem` reads either form, as wire's
// `ask_item`; `readAskWrite` reads a write alone and refuses a bare mark (BadKind).
import { Reader, Writer, Refused, SAFE_END, checkUint, isWide } from './num.ts'
import { SLOTS } from './slot.ts'
import { readText, putText } from './text.ts'
import { readValue, putValue } from './value.ts'
import { type Parts, putPosition, readPosition } from './version.ts'
import { type Change, type Step, HAS_AT, HAS_MARK, HAS_MORE, changeBits, putChange, putSteps, readChange, readSteps, typeOf } from './change.ts'
import { KIND_CHANGE, KIND_MARK, isMarkStream, readOutputSlot, recordKind } from './record.ts'
import { ASK, beginMessage, checkFlags, endMessage } from './frame.ts'
import { checkId16, isZeroId, readId16 } from './cursor.ts'

/** A write's guard (field 15). Judged at the leader and never logged. */
export type Guard =
  | { kind: 'none' }
  | { kind: 'version', version: Parts }
  | { kind: 'equals', value: unknown }
  | { kind: 'absent' }
  | { kind: 'present' }
  | { kind: 'lock', name: string, token: Parts }
  | { kind: 'expired' }

/**
 * An op (field 16): what the leader works out on the number the write's path holds, the
 * change's value its operand. A bound is boxed, since any value is a bound's bytes (the leader
 * judges its kind); null when it is not there. The bounded add has at least one.
 */
export type Op =
  | { kind: 'add' }
  | { kind: 'max' }
  | { kind: 'min' }
  | { kind: 'bounded', min: { value: unknown } | null, max: { value: unknown } | null }
  | { kind: 'merge' }
  | { kind: 'touch' }

/**
 * One write of an ask. `marked` is bit 6, a deriver's write: absent is false. A read always gives
 * it. `op` is field 16, absent when the write has none; a read gives it only when there is one.
 * `room` is more-flags bit 6, a room write; a read gives it only when it is set. `ttl` is field
 * 20, the row's ttl in milliseconds, 1 to 2^53 − 1; a read gives it only when there is one.
 * `tie` is more-flags bit 1, the row tied to the ask's stream; a read gives it only when it is set.
 */
export interface AskWrite { change: Change, guard: Guard, marked?: boolean, op?: Op, room?: boolean, ttl?: number, tie?: boolean }

/** More-flags bit 5 (field 14): an op follows the guard. */
export const MORE_OP = 0x20

/** More-flags bit 6 (field 14; spec/SURFACE.md 5.9): a room write. */
export const MORE_ROOM = 0x40

/** More-flags bit 0 (field 14; spec/SURFACE.md 5.13 pick 8): the ttl, field 20, follows the guard. */
export const MORE_TTL = 0x01

/** More-flags bit 1 (field 14; spec/SURFACE.md 5.17): the write ties its row to its session, with no field. */
export const MORE_TIE = 0x02

/** The most a ttl may be: 2^53 − 1 milliseconds (SHAPES 7.5 field 20). */
export const TTL_MOST = SAFE_END - 1

/** BadTtl unless `ttl` is a whole number of milliseconds from 1 to 2^53 − 1. */
const checkTtl = (ttl: unknown): number => {
  if (typeof ttl !== 'number' || !Number.isInteger(ttl) || ttl < 1 || ttl > TTL_MOST) throw new Refused('BadTtl', `a ttl of ${String(ttl)}`)
  return ttl
}

/** BadOp unless a touch's change is in its one form (wire's `touch_form`): a whole row, its value undefined. */
const touchForm = (c: Change): void => {
  if (c.path.length !== 0 || c.value !== undefined) throw new Refused('BadOp', 'a touch on a field path, or with a value')
}

/** Whether `v` is written as an object (SHAPES 4): a plain object, its prototype Object's or none. */
const isObject = (v: unknown): boolean => {
  if (v === null || typeof v !== 'object') return false
  const proto: unknown = Object.getPrototypeOf(v)
  return proto === Object.prototype || proto === null
}

/** BadRoom unless a room write's change and guard are in its one form (wire's `room_form`). */
const roomForm = (c: Change, g: Guard): void => {
  if (c.rows.length === 0) throw new Refused('EmptyKey')
  if (c.type === 'insert' || c.at !== null) throw new Refused('BadRoom', 'a room write with at, or an insert')
  if (c.rows.length !== 1) throw new Refused('BadRoom', `a room write of a row key of ${c.rows.length} steps`)
  if (c.path.length !== 0) throw new Refused('BadRoom', 'a room write with a field path')
  if (c.type === 'update' && !isObject(c.value)) throw new Refused('BadRoom', 'a room\'s rows that are not an object')
  if (g.kind !== 'none') throw new Refused('BadRoom', 'a room write with a guard')
}

const OP_ADD = 1
const OP_MAX = 2
const OP_MIN = 3
const OP_BOUNDED = 4
const OP_MERGE = 5
const OP_TOUCH = 6
const BOUND_MIN = 1
const BOUND_MAX = 2

/** An op's field 16: its kind, and for the bounded add which bounds follow, then each. */
const putOp = (w: Writer, op: Op): void => {
  switch (op?.kind) {
    case 'add': w.u8(OP_ADD); return
    case 'max': w.u8(OP_MAX); return
    case 'min': w.u8(OP_MIN); return
    case 'merge': w.u8(OP_MERGE); return
    case 'touch': w.u8(OP_TOUCH); return
    case 'bounded': {
      const { min, max } = op
      const boxed = (b: unknown): boolean => b === null || (typeof b === 'object' && 'value' in (b as object))
      if (!boxed(min) || !boxed(max)) throw new Refused('Unencodable', 'a bound that is not boxed')
      if (min === null && max === null) throw new Refused('BadOp', 'a bounded add with no bound')
      w.u8(OP_BOUNDED)
      w.u8((min === null ? 0 : BOUND_MIN) | (max === null ? 0 : BOUND_MAX))
      if (min !== null) putValue(w, min.value)
      if (max !== null) putValue(w, max.value)
      return
    }
    default: throw new Refused('BadOp', `an op of kind ${String((op as { kind?: unknown } | null)?.kind)}`)
  }
}

/** An op's field 16, read strictly. A refused read leaves the reader where it was. */
const readOp = (r: Reader): Op => {
  const at = r.at
  try {
    switch (r.u8()) {
      case OP_ADD: return { kind: 'add' }
      case OP_MAX: return { kind: 'max' }
      case OP_MIN: return { kind: 'min' }
      case OP_MERGE: return { kind: 'merge' }
      case OP_TOUCH: return { kind: 'touch' }
      case OP_BOUNDED: {
        const which = r.u8()
        if (which === 0 || (which & ~(BOUND_MIN | BOUND_MAX)) !== 0) throw new Refused('BadOp', `a bounds byte of ${which}`)
        const min = which & BOUND_MIN ? { value: readValue(r) } : null
        const max = which & BOUND_MAX ? { value: readValue(r) } : null
        return { kind: 'bounded', min, max }
      }
      default: throw new Refused('BadOp', 'an op kind other than 1 to 6')
    }
  } catch (e) {
    r.at = at
    throw e
  }
}

/** One item of an ask: a write, or a deriver's bare mark and its output slot. */
export type AskItem = { kind: 'write', write: AskWrite } | { kind: 'mark', slot: number }

/** A bare mark's kind byte: record kind 2, bit 6, change type 0, no `at`, no more flags. */
const BARE_MARK = (KIND_MARK << 2) | HAS_MARK

const GUARD_NONE = 0
const GUARD_VERSION = 1
const GUARD_EQUALS = 2
const GUARD_ABSENT = 3
const GUARD_PRESENT = 4
const GUARD_LOCK = 5
const GUARD_EXPIRED = 6

/** A guard: its kind, then its operand. */
export const putGuard = (w: Writer, g: Guard): void => {
  const n = w.n
  try {
    switch (g.kind) {
      case 'none': w.u8(GUARD_NONE); return
      case 'version':
        w.u8(GUARD_VERSION)
        putPosition(w, g.version.epoch, g.version.seq)
        return
      case 'equals':
        w.u8(GUARD_EQUALS)
        putValue(w, g.value)
        return
      case 'absent': w.u8(GUARD_ABSENT); return
      case 'present': w.u8(GUARD_PRESENT); return
      case 'lock':
        w.u8(GUARD_LOCK)
        putText(w, g.name)
        putPosition(w, g.token.epoch, g.token.seq)
        return
      case 'expired': w.u8(GUARD_EXPIRED); return
      default: throw new Refused('BadGuard')
    }
  } catch (e) {
    w.n = n
    throw e
  }
}

/** A guard, read strictly. */
export const readGuard = (r: Reader): Guard => {
  const at = r.at
  try {
    switch (r.u8()) {
      case GUARD_NONE: return { kind: 'none' }
      case GUARD_VERSION: return { kind: 'version', version: readPosition(r) }
      case GUARD_EQUALS: return { kind: 'equals', value: readValue(r) }
      case GUARD_ABSENT: return { kind: 'absent' }
      case GUARD_PRESENT: return { kind: 'present' }
      case GUARD_LOCK: {
        const name = readText(r)
        return { kind: 'lock', name, token: readPosition(r) }
      }
      case GUARD_EXPIRED: return { kind: 'expired' }
      default: throw new Refused('BadGuard')
    }
  } catch (e) {
    r.at = at
    throw e
  }
}

/**
 * One write of an ask: the kind byte, the change, the guard, then a ttl and an op when it has
 * them. A refusal leaves the writer as it was.
 */
export const putAskWrite = (w: Writer, a: AskWrite): void => {
  const n = w.n
  try {
    if (a.marked !== undefined && typeof a.marked !== 'boolean') throw new Refused('Unencodable', `marked of ${String(a.marked)}`)
    const op = a.op
    const ttl = a.ttl === undefined ? 0 : checkTtl(a.ttl)
    const bits = changeBits(a.change) | (a.marked === true ? HAS_MARK : 0)
    if (a.room !== undefined && typeof a.room !== 'boolean') throw new Refused('Unencodable', `room of ${String(a.room)}`)
    if (a.tie !== undefined && typeof a.tie !== 'boolean') throw new Refused('Unencodable', `tie of ${String(a.tie)}`)
    const tie = a.tie === true
    if (a.room === true) {
      if (op !== undefined || ttl !== 0 || tie) throw new Refused('BadKind', 'an op, a ttl or a tie on a room write')
      if (a.marked === true) throw new Refused('BadMark', 'a marked room write')
      roomForm(a.change, a.guard)
      w.u8(bits | HAS_MORE)
      w.u8(MORE_ROOM)
    } else if (op === undefined && ttl === 0 && !tie) {
      w.u8(bits)
    } else {
      const update = a.change.type === 'update' && a.change.at === null
      if (ttl !== 0 && !update) throw new Refused('BadTtl', 'a ttl on a change that is not an update with no at')
      if (op !== undefined && !update) throw new Refused('BadOp', 'an op on a change that is not an update with no at')
      if (tie && (!update || a.marked === true)) throw new Refused('BadKind', 'a tie on a change that is not an update with no at, or on a marked write')
      if (op?.kind === 'touch') {
        if (tie) throw new Refused('BadOp', 'a touch with a tie')
        touchForm(a.change)
      }
      w.u8(bits | HAS_MORE)
      w.u8((ttl !== 0 ? MORE_TTL : 0) | (tie ? MORE_TIE : 0) | (op !== undefined ? MORE_OP : 0))
    }
    putChange(w, a.change)
    putGuard(w, a.guard)
    if (ttl !== 0) w.varint(ttl)
    if (op !== undefined) putOp(w, op)
  } catch (e) {
    w.n = n
    throw e
  }
}

/** One write of an ask, read strictly. A refused read leaves the reader where it was. */
export const readAskWrite = (r: Reader): AskWrite => {
  const at = r.at
  try {
    const kind = r.u8()
    // Change type 3 wins over any other fault in the byte, as in a record (SHAPES 11.11
    // rule 3): a must-understand code first, then the record kind and bit 7.
    const type = typeOf(kind)
    if (recordKind(kind) !== KIND_CHANGE) throw new Refused('BadKind')
    const more = (kind & HAS_MORE) !== 0 ? r.u8() : 0
    const tie = more !== MORE_ROOM && (more & MORE_TIE) !== 0
    const rest = tie ? more & ~MORE_TIE : more
    const legal = rest === MORE_OP || more === MORE_ROOM || rest === MORE_TTL || rest === (MORE_TTL | MORE_OP) || (tie && rest === 0)
    if ((kind & HAS_MORE) !== 0 && !legal) throw new Refused('BadKind', 'a more-flags byte other than 0x01 to 0x03, 0x20 to 0x23 or 0x40')
    const update = type === 'update' && (kind & HAS_AT) === 0
    if ((rest & MORE_TTL) !== 0 && !update) throw new Refused('BadTtl', 'a ttl on a change that is not an update with no at')
    if (rest === MORE_OP && !update) throw new Refused('BadOp', 'an op on a change that is not an update with no at')
    if (tie && (!update || (kind & HAS_MARK) !== 0)) throw new Refused('BadKind', 'a tie on a change that is not an update with no at, or on a marked write')
    if (more === MORE_ROOM) {
      if (kind & HAS_MARK) throw new Refused('BadMark', 'a marked room write')
      if (type === 'insert' || kind & HAS_AT) throw new Refused('BadRoom', 'a room write with at, or an insert')
    }
    const change = readChange(r, type, (kind & HAS_AT) !== 0)
    const guard = readGuard(r)
    const write: AskWrite = { change, guard, marked: (kind & HAS_MARK) !== 0 }
    if (more === MORE_ROOM) {
      roomForm(change, guard)
      write.room = true
    }
    if ((more & MORE_TTL) !== 0) {
      const ttl = r.varintOrBig()
      if (typeof ttl !== 'number' || ttl < 1 || ttl > TTL_MOST) throw new Refused('BadTtl', `a ttl of ${String(ttl)}`)
      write.ttl = ttl
    }
    if ((more & MORE_OP) !== 0) {
      write.op = readOp(r)
      if (write.op.kind === 'touch') {
        if (tie) throw new Refused('BadOp', 'a touch with a tie')
        touchForm(change)
      }
    }
    if (tie) write.tie = true
    return write
  } catch (e) {
    r.at = at
    throw e
  }
}

/** A bare mark as an ask's item: its kind byte, then its output slot. A refusal leaves the writer as it was. */
export const putAskMark = (w: Writer, slot: number): void => {
  if (!(Number.isInteger(slot) && slot >= 0)) throw new Refused('Unencodable', `an output slot of ${slot}`)
  if (slot >= SLOTS) throw new Refused('BadSlot')
  w.u8(BARE_MARK)
  w.u16(slot)
}

/**
 * One item of an ask, read strictly: a write, as `readAskWrite` reads it, or a bare mark. A
 * bare mark's kind byte is refused MustUnderstand for change type 3, as a record's is, and
 * BadKind for any bit but the two it has; its slot BadSlot from 4,096. A refused read leaves
 * the reader where it was.
 */
export const readAskItem = (r: Reader): AskItem => {
  const at = r.at
  const kind = r.u8()
  r.at = at
  if (recordKind(kind) !== KIND_MARK) return { kind: 'write', write: readAskWrite(r) }
  try {
    r.u8()
    typeOf(kind)
    if (kind !== BARE_MARK) throw new Refused('BadKind')
    return { kind: 'mark', slot: readOutputSlot(r) }
  } catch (e) {
    r.at = at
    throw e
  }
}

/**
 * Whether an ask's stream (SHAPES 7.5 field 5) and its item's bit 6 agree: a deriver reader's
 * stream, bit 63 set, exactly when the item is marked (a marked write, or a bare mark, which
 * always is). BadMark when they do not.
 */
export const checkMark = (stream: bigint, item: AskItem): void => markAgrees(stream, isMarked(item))

/** Whether an item is a tied write (more-flags bit 1). */
const isTied = (item: AskItem): boolean => item.kind === 'write' && item.write.tie === true

/**
 * Whether an item is a touch with no ttl, which keeps the row's length: the leader's `bad-arg` names
 * it (spec/SURFACE.md 5.13 pick 7).
 */
const keepsLength = (item: AskItem): boolean => item.kind === 'write' && item.write.op?.kind === 'touch' && item.write.ttl === undefined

/** BadKind unless a tied write's stream is one a lease may bind: not 0, and with no bit 63 (spec/SURFACE.md 5.17). */
const tieStream = (stream: bigint): void => {
  if (stream === 0n || isMarkStream(stream)) throw new Refused('BadKind', 'a tie in stream 0 or of a stream with bit 63')
}

/** Whether an item is marked: a marked write, or a bare mark, which always is. */
const isMarked = (item: AskItem): boolean => item.kind === 'mark' || item.write.marked === true

/** BadMark unless a stream's bit 63 and an item's bit 6 agree. */
const markAgrees = (stream: bigint, marked: boolean): void => {
  if (isMarkStream(stream) !== marked) throw new Refused('BadMark', 'bit 6 against the ask\'s stream')
}

// **The whole ASK** (SHAPES 7.5), its fields in the table's order:
//
// | # | Field | Bytes |
// |---|---|---|
// | 1 | ask number | varint: this link's count of its asks |
// | 2 | ask kind | u8: 1 a write, 2 a call, 5 a hint (3 and 4 have no fields drawn yet: BadCode) |
// | 3 | resource id | id16; zero on a hint |
// | 4 | resource check | with flag bit 0: the resource's name as text, the protocol version as a u8, the home group's incarnation as a varint |
// | 5 | stream | u64, a bigint |
// | 6, 7 | number, floor | varints |
// | 8 | copy number | varint |
// | 19 | call id | varint, after field 8: the writer's count of its attempts under field 5's id, from 1; 0 on a hint |
// | 9 | time left | varint, milliseconds |
// | 10 | number before | varint |
// | 11 | stage wanted | u8: 0 in slice 1; 1 and 2 are named but not built (NotZero), past 2 BadCode (11.6) |
// | 12 | path | a key's two lists; both empty on a write and a hint |
// | 13 | count | varint: 1 on a write, 2 or more on a batch, 0 on a call and a hint (BadCount otherwise) |
// | 14, 15 | a write's one item, or a batch's writes one after another | as above |
// | 18 | a call's method and argument | text, then a value |
//
// By kind, as wire reads it: a write has its one item, whose bit 6 must agree with the
// stream's bit 63 (checkMark, BadMark); a call has its method and argument, and a root call (no
// row key) 0 in fields 6, 7 and 10 (NotZero), and no field path without a row key (EmptyKey); a
// hint carries the check (BadFlags without it), and fields 3, 6, 7, 10 and 19 and its path are 0
// (NotZero). A write's and a call's call id counts from 1, so 0 there is BadCount, checked with
// the count (V5-49 item 2). Fields 6, 7 and 10 are bigints on a deriver's stream, where they are marks, and
// JavaScript numbers on any other, as a record's numbers are. Every whole number kept as a
// JavaScript number is refused UnsafeNumber from 2^53 once every other check has passed. The
// count is not a field here: it is 1 when the ask has an item, else 0, and for a batch 1 and
// the writes in `more`.
//
// **A batch** (field 13 above 1, spec/SURFACE.md 5.8 pick 1; wire's `batch`): a write ask of
// count 2 or more, its writes one after another, all in one partition (which the leader judges).
// It takes one number, as one write does. It takes no mark (`srchi-marks.15`): a first write with
// bit 6 is BadMark, a later one BadMark too, and a bare mark among them BadCount; so is a count
// past the writes given. `item` is its first write and `more` the others. A batch's writes are
// encoded once together (`encodeAskItems`), and every copy puts a fresh head before them, with
// the count the body carries.
//
// **Resends** (`write-surface.2`; client DESIGN 2.3 step 3). A write's item and a call's method
// and argument are checked and encoded once where they are issued, and those bytes are kept:
// `encodeAskItem` and `encodeAskCall` give them. Each copy then puts a fresh head before them:
// `beginAsk` puts fields 1 to 13 and 19, with every check above and the item's bit 6 against the
// head's stream, `putAskBody` puts the kept bytes as they stand, and `endMessage` ends the
// message, as wire's `begin_ask`, `put_item` and `put_call` do. `putAsk` is the one-shot form,
// on the same head writer, its item and call put in place, so their faults come in the read's
// order, after the head's.

/** An ASK's kind (field 2), of those slice 1 reads. */
export type AskKind = 'write' | 'call' | 'hint'

/** An ask's resource check (field 4). The incarnation is 0 on a first contact. */
export interface Check { name: string, version: number, incarnation: number }

/** A call's method and argument (field 18). */
export interface Call { method: string, arg: unknown }

/**
 * An ask's stream and its numbers (fields 5, 6, 7 and 10). On a deriver reader's stream (bit 63)
 * the numbers are marks, bigints, and `mark` is true; on any other they are JavaScript numbers
 * below 2^53. A read gives `mark` only when it is true.
 */
export type AskNumbers =
  | { mark?: false, stream: bigint, number: number, floor: number, before: number }
  | { mark: true, stream: bigint, number: bigint, floor: bigint, before: bigint }

/**
 * An ASK. `item` is a write's one item, or a batch's first, null on a call and a hint; `more` a
 * batch's later writes, absent or empty on any other ask; `call` is a call's field 18.
 */
export interface Ask {
  ask: number
  kind: AskKind
  resource: Uint8Array
  check: Check | null
  numbers: AskNumbers
  copy: number
  /** Field 19: the call id, from 1 on a write and a call; 0 on a hint. */
  callId: number
  timeLeft: number
  stage: number
  rows: Step[]
  path: Step[]
  item: AskItem | null
  more?: AskItem[]
  call: Call | null
}

/** An ASK's head, fields 1 to 12 and 19, to put before a body encoded once: an ask but its item and call. */
export type AskHead = Omit<Ask, 'item' | 'more' | 'call'>

/**
 * What follows an ASK's head, encoded once where it is issued and kept for resends
 * (`write-surface.2`): a write's one item (fields 14 and 15), with `marked`, its bit 6, for the
 * head's stream to agree with; or a call's method and argument (field 18). A hint has none.
 * The bytes are trusted as encodeAskItem and encodeAskCall made them, which froze the object;
 * beginAsk checks again only what a head must agree with: that an item has its kind byte, and
 * that `marked` is that byte's bit 6, the bit it checks against the stream.
 */
export type AskBody = { kind: 'item', marked: boolean, bytes: Uint8Array, count?: number, tied?: boolean, kept?: boolean } | { kind: 'call', bytes: Uint8Array }

/** ASK's flag bit 0: the resource check (field 4) follows field 3. */
const HAS_CHECK = 1
/** The highest answer stage SHAPES 11.6 names: 2, `replicated`. */
export const STAGE_MAX = 2

/**
 * A stage (an ASK's field 11, an ANSWER's field 2), read: past 2 is a code 11.6 does not name
 * (BadCode); 1 and 2 are named but not built, so until they are the field is 0 and they do not
 * decode (NotZero), as wire reads it. A refused read leaves the reader where it was.
 */
export const readStage = (r: Reader): number => {
  const at = r.at
  const stage = r.u8()
  if (stage === 0) return stage
  r.at = at
  if (stage > STAGE_MAX) throw new Refused('BadCode', `stage ${stage}`)
  throw new Refused('NotZero', `stage ${stage}, not built yet`)
}

/** A stage to write: refused as readStage refuses it. */
export const checkStage = (stage: unknown): number => {
  if (checkUint(stage, 0xff, 'stage') > STAGE_MAX) throw new Refused('BadCode', `stage ${String(stage)}`)
  if (stage !== 0) throw new Refused('NotZero', `stage ${String(stage)}, not built yet`)
  return 0
}

const kindCode = (kind: AskKind): number => {
  switch (kind) {
    case 'write': return 1
    case 'call': return 2
    case 'hint': return 5
    default: throw new Refused('Unencodable', `an ask of kind ${String(kind)}`)
  }
}

const isZero = (n: number | bigint): boolean => n === 0 || n === 0n

/** Puts an item of an ask: a write or a bare mark. A refusal leaves the writer as it was. */
export const putAskItem = (w: Writer, item: AskItem): void => {
  if (item.kind === 'write') putAskWrite(w, item.write)
  else if (item.kind === 'mark') putAskMark(w, item.slot)
  else throw new Refused('Unencodable', 'an item that is neither a write nor a mark')
}

/** A call's method and argument (field 18): its name, then its value. A refusal leaves the writer as it was. */
const putCall = (w: Writer, call: Call): void => {
  const n = w.n
  try {
    putText(w, call.method)
    putValue(w, call.arg)
  } catch (e) {
    w.n = n
    throw e
  }
}

/**
 * Puts the message's head and fields 1 to 13 and 19, the count `items` (0 with no item), with
 * every check of those fields and each kind's checks that come before its item or call, in the
 * read's order. Gives where the message starts, and whether a number kept as a JavaScript
 * number is 2^53 or more, for the caller to refuse once its own checks pass.
 */
const askHead = (w: Writer, a: AskHead, items: number): { at: number, wide: boolean } => {
  const hasItem = items > 0
  const at = beginMessage(w, ASK, a.check === null ? 0 : HAS_CHECK)
  let wide = isWide(a.ask, 'ask number')
  w.varint(wide ? 0 : a.ask)
  w.u8(kindCode(a.kind))
  const resource = checkId16(a.resource, 'resource id')
  w.raw(resource)
  if (a.check !== null) {
    putText(w, a.check.name)
    w.u8(checkUint(a.check.version, 0xff, 'protocol version'))
    const incarnation = isWide(a.check.incarnation, 'incarnation')
    wide = wide || incarnation
    w.varint(incarnation ? 0 : a.check.incarnation)
  }
  const nb = a.numbers
  if (!(typeof nb.stream === 'bigint' && nb.stream >= 0n && nb.stream < 1n << 64n)) throw new Refused('Unencodable', `a stream of ${String(nb.stream)}`)
  // The numbers' form follows the stream: marks on a deriver reader's stream, and only there.
  if (isMarkStream(nb.stream) !== (nb.mark === true)) throw new Refused('BadMark', 'numbers whose mark is not the stream\'s bit 63')
  w.u64(nb.stream)
  const mark = (v: bigint, what: string): void => {
    if (!(typeof v === 'bigint' && v >= 0n && v < 1n << 64n)) throw new Refused('Unencodable', `a mark's ${what} of ${String(v)}`)
    w.varintBig(v)
  }
  const plain = (v: number, what: string): void => {
    const big = isWide(v, what)
    wide = wide || big
    w.varint(big ? 0 : v)
  }
  if (nb.mark === true) { mark(nb.number, 'number'); mark(nb.floor, 'floor') } else { plain(nb.number, 'number'); plain(nb.floor, 'floor') }
  plain(a.copy, 'copy number')
  plain(a.callId, 'call id')
  plain(a.timeLeft, 'time left')
  if (nb.mark === true) mark(nb.before, 'number before')
  else plain(nb.before, 'number before')
  w.u8(checkStage(a.stage))
  putSteps(w, a.rows)
  putSteps(w, a.path)
  w.varint(items)
  const noPath = a.rows.length === 0 && a.path.length === 0
  switch (a.kind) {
    case 'write':
      if (!hasItem) throw new Refused('BadCount', 'a write with no item')
      if (a.callId === 0) throw new Refused('BadCount', 'a write\'s call id of 0')
      if (!noPath) throw new Refused('NotZero', 'a write\'s path')
      break
    case 'call':
      if (hasItem) throw new Refused('BadCount', 'an item on a call')
      if (a.callId === 0) throw new Refused('BadCount', 'a call\'s call id of 0')
      if (a.rows.length === 0 && a.path.length !== 0) throw new Refused('EmptyKey')
      if (a.rows.length === 0 && !(isZero(nb.number) && isZero(nb.floor) && isZero(nb.before))) throw new Refused('NotZero', 'a root call\'s numbers')
      break
    default:
      if (a.check === null) throw new Refused('BadFlags', 'a hint without its check')
      if (hasItem) throw new Refused('BadCount', 'an item on a hint')
      if (!isZeroId(resource) || !isZero(nb.number) || !isZero(nb.floor) || !isZero(nb.before) || a.callId !== 0 || !noPath) throw new Refused('NotZero', 'a hint\'s fields')
  }
  return { at, wide }
}

/** Refuses a write a batch may not hold (wire's `batch`): one with a mark (`srchi-marks.15`), a room write, a touch. */
const checkInBatch = (x: AskWrite): void => {
  if (x.marked === true) throw new Refused('BadMark', 'a marked write in a batch')
  if (x.room === true) throw new Refused('BadRoom', 'a room write in a batch')
  if (x.op?.kind === 'touch') throw new Refused('BadOp', 'a touch in a batch')
}

/** Encodes a write's one item once, as putAskItem puts it, for heads to come before (`write-surface.2`). */
export const encodeAskItem = (item: AskItem): AskBody => {
  const w = new Writer(64)
  putAskItem(w, item)
  return Object.freeze({ kind: 'item', marked: isMarked(item), bytes: w.copy(), ...(isTied(item) ? { tied: true } : {}), ...(keepsLength(item) ? { kept: true } : {}) })
}

/**
 * Encodes a batch's writes once together (field 13 above 1), for heads to come before
 * (`write-surface.2`): two or more, none marked, as wire's `batch` reads them. Its body carries
 * the count, which beginAsk puts.
 */
export const encodeAskItems = (writes: readonly AskWrite[]): AskBody => {
  if (writes.length < 2) throw new Refused('BadCount', 'a batch of fewer than two writes')
  const w = new Writer(64 * writes.length)
  for (const x of writes) {
    checkInBatch(x)
    putAskWrite(w, x)
  }
  const tied = writes.some(x => x.tie === true)
  return Object.freeze({ kind: 'item', marked: false, bytes: w.copy(), count: writes.length, ...(tied ? { tied } : {}) })
}

/** Encodes a call's method and argument once (field 18), for heads to come before (`write-surface.2`). */
export const encodeAskCall = (call: Call): AskBody => {
  if (call === null || typeof call !== 'object') throw new Refused('Unencodable', 'a call that is not a method and an argument')
  const w = new Writer(64)
  putCall(w, call)
  return Object.freeze({ kind: 'call', bytes: w.copy() })
}

/**
 * Begins an ASK and puts its head, fields 1 to 13 and 19, before `body`, an item or a call encoded
 * once, or null for a hint: the twin of wire's `begin_ask`. The count is 1 when the body is an
 * item, else 0. It makes every check putAsk makes of the head, refuses a body the kind does not
 * take as the read names it (an item on a call or a hint, or none on a write, BadCount), checks
 * the item's bit 6 against the head's stream (BadMark), and refuses a number of 2^53 or more
 * (UnsafeNumber) last. Gives where the message starts: the caller then puts the body with
 * putAskBody and ends the message with endMessage. A refusal leaves the writer as it was.
 */
export const beginAsk = (w: Writer, h: AskHead, body: AskBody | null): number => {
  const start = w.n
  try {
    if (body !== null && !(body.bytes instanceof Uint8Array && (body.kind === 'call' || (body.kind === 'item' && typeof body.marked === 'boolean')))) {
      throw new Refused('Unencodable', 'a body that is not an encoded item or call')
    }
    // The head's stream is checked against the bit 6 the bytes carry, never a second copy of it.
    if (body !== null && body.kind === 'item' && (body.bytes.length === 0 || body.marked !== (((body.bytes[0] as number) & HAS_MARK) !== 0))) {
      throw new Refused('Unencodable', 'an item whose bit 6 is not its bytes\' own')
    }
    // A batch's body carries its count, two or more, and no mark (srchi-marks.15).
    const items = body === null || body.kind !== 'item' ? 0 : body.count ?? 1
    if (!(Number.isInteger(items) && items >= 0) || (body !== null && body.kind === 'item' && (items === 0 || (items > 1 && body.marked)))) {
      throw new Refused('Unencodable', 'a body whose count is not one item, or two or more unmarked')
    }
    const { at, wide } = askHead(w, h, items)
    switch (h.kind) {
      case 'write':
        if (body !== null && body.kind === 'item') {
          if (body.tied === true) tieStream(h.numbers.stream)
          markAgrees(h.numbers.stream, body.marked)
        }
        break
      case 'call':
        if (body === null) throw new Refused('Unencodable', 'a call with no method')
        break
      default:
        if (body !== null) throw new Refused('Unencodable', 'a call on a hint')
    }
    if (wide) throw new Refused('UnsafeNumber', 'a number of 2^53 or more')
    return at
  } catch (e) {
    w.n = start
    throw e
  }
}

/** Puts an item's or a call's bytes as they were encoded, after beginAsk: the twin of wire's `put_item` and `put_call`. */
export const putAskBody = (w: Writer, body: AskBody): void => w.raw(body.bytes)

/**
 * Puts an ASK message in its one legal form, its item or call put in place: the one-shot form
 * of beginAsk, putAskBody and endMessage, with the same bytes. A refusal leaves the writer as
 * it was.
 */
export const putAsk = (w: Writer, a: Ask): void => {
  const start = w.n
  try {
    const more = a.more ?? []
    if (more.length > 0 && a.item === null) throw new Refused('Unencodable', 'a batch with no first write')
    const { at, wide } = askHead(w, a, a.item === null ? 0 : 1 + more.length)
    switch (a.kind) {
      case 'write': {
        const item = a.item as AskItem
        putAskItem(w, item)
        if (isTied(item)) tieStream(a.numbers.stream)
        checkMark(a.numbers.stream, item)
        // A batch's writes, as wire's `batch` reads them: no bare mark, no mark (srchi-marks.15).
        if (more.length > 0) {
          if (item.kind !== 'write') throw new Refused('BadCount', 'a bare mark in a batch')
          checkInBatch(item.write)
          for (const x of more) {
            if (x.kind !== 'write') throw new Refused('BadCount', 'a bare mark in a batch')
            putAskWrite(w, x.write)
            checkInBatch(x.write)
            if (x.write.tie === true) tieStream(a.numbers.stream)
          }
        }
        if (a.call !== null) throw new Refused('Unencodable', 'a call on a write')
        break
      }
      case 'call':
        if (a.call === null) throw new Refused('Unencodable', 'a call with no method')
        putCall(w, a.call)
        break
      default:
        if (a.call !== null) throw new Refused('Unencodable', 'a call on a hint')
    }
    if (wide) throw new Refused('UnsafeNumber', 'a number of 2^53 or more')
    endMessage(w, at)
  } catch (e) {
    w.n = start
    throw e
  }
}

/** An ASK's body and flags, read strictly, in its one legal form. */
export const readAsk = (flags: number, body: Uint8Array): Ask => {
  checkFlags(ASK, flags)
  const r = new Reader(body)
  const ask = r.varintOrBig()
  let kind: AskKind
  switch (r.u8()) {
    case 1: kind = 'write'; break
    case 2: kind = 'call'; break
    case 5: kind = 'hint'; break
    default: throw new Refused('BadCode', 'an ask kind other than 1, 2 or 5')
  }
  const resource = readId16(r)
  let check: Check | null = null
  if (flags & HAS_CHECK) {
    const name = readText(r)
    const version = r.u8()
    check = { name, version, incarnation: r.varintOrBig() }
  }
  const stream = r.u64()
  const marked = isMarkStream(stream)
  const number = marked ? r.varintBig() : r.varintOrBig()
  const floor = marked ? r.varintBig() : r.varintOrBig()
  const copy = r.varintOrBig()
  const callId = r.varintOrBig()
  const timeLeft = r.varintOrBig()
  const before = marked ? r.varintBig() : r.varintOrBig()
  const numbers = (marked
    ? { mark: true, stream, number, floor, before }
    : { stream, number, floor, before }) as AskNumbers
  const stage = readStage(r)
  const rows = readSteps(r)
  const path = readSteps(r)
  const count = r.varintOrBig()
  const noPath = rows.length === 0 && path.length === 0
  let item: AskItem | null = null
  const more: AskItem[] = []
  let call: Call | null = null
  switch (kind) {
    case 'write':
      if (count === 0 || callId === 0) throw new Refused('BadCount', count === 0 ? 'a write\'s count of 0' : 'a write\'s call id of 0')
      if (!noPath) throw new Refused('NotZero', 'a write\'s path')
      item = readAskItem(r)
      if (isTied(item)) tieStream(stream)
      checkMark(stream, item)
      if (count > 1) {
        // A batch, as wire's `batch` reads it: its first item a write with no mark, then each
        // later one a write with no mark, a bare mark BadCount, and too few BadCount.
        if (item.kind !== 'write') throw new Refused('BadCount', 'a bare mark in a batch')
        checkInBatch(item.write)
        for (let k = 1; k < count; k++) {
          if (r.done()) throw new Refused('BadCount', 'a batch\'s count past its writes')
          if (recordKind(r.b[r.at] as number) === KIND_MARK) throw new Refused('BadCount', 'a bare mark in a batch')
          const write = readAskWrite(r)
          checkInBatch(write)
          if (write.tie === true) tieStream(stream)
          more.push({ kind: 'write', write })
        }
      }
      break
    case 'call': {
      if (count !== 0 || callId === 0) throw new Refused('BadCount', count !== 0 ? 'a call\'s count other than 0' : 'a call\'s call id of 0')
      if (rows.length === 0 && path.length !== 0) throw new Refused('EmptyKey')
      if (rows.length === 0 && !(isZero(number) && isZero(floor) && isZero(before))) throw new Refused('NotZero', 'a root call\'s numbers')
      const method = readText(r)
      call = { method, arg: readValue(r) }
      break
    }
    default:
      if (check === null) throw new Refused('BadFlags', 'a hint without its check')
      if (count !== 0) throw new Refused('BadCount', 'a hint\'s count other than 0')
      if (!isZeroId(resource) || !isZero(number) || !isZero(floor) || !isZero(before) || callId !== 0 || !noPath) throw new Refused('NotZero', 'a hint\'s fields')
  }
  if (!r.done()) throw new Refused('Trailing')
  const safe = (v: number | bigint): boolean => typeof v === 'bigint' || v < SAFE_END
  if (!(ask < SAFE_END && (check === null || check.incarnation < SAFE_END) && safe(number) && safe(floor) && safe(before) && copy < SAFE_END && callId < SAFE_END && timeLeft < SAFE_END)) {
    throw new Refused('UnsafeNumber', 'a number of 2^53 or more')
  }
  return { ask, kind, resource, check, numbers, copy, callId, timeLeft, stage, rows, path, item, ...(more.length === 0 ? {} : { more }), call }
}

// One item of an ask (SHAPES 7.5 fields 14 and 15): a write, the change a client asks the
// leader to make and what must hold for the leader to take it, or a deriver's bare mark. The
// twin of wire's ask.rs. The whole ASK frame comes with the link messages (step C3).
//
// | # | Field | Bytes |
// |---|---|---|
// | 14 | the change | a kind byte as SHAPES 5.2 field 2, then the change as 5.1; for a bare mark, the kind byte, then the output slot as a u16 |
// | 15 | the guard | a u8 kind, then its operand; a bare mark has none |
// | 17 | not used | dropped: a write's mark is bit 6 with the ask's stream and number |
//
// The guard's kinds: 0 none; 1 `version`, a position; 2 `equals`, a value; 3 `absent`; 4
// `present`; 5 `lock`, the lock's name as text, then its token as a position; 6 `expired`. A
// kind of 7 or more is refused BadGuard: a guard the leader does not know is never a write
// taken unguarded.
//
// A write's kind byte has record kind 0 and bit 7 clear: an ask's more flags have no fields
// yet. Change type 3 is refused MustUnderstand before anything else in the byte (SHAPES 11.11
// rule 3); then another record kind, or bit 7, is refused BadKind. The
// change's bytes are a record's field 11 as they stand, so the leader copies them once, and a
// resend puts a fresh head before the same bytes (write-surface.2).
//
// **Marks** (SHAPES 7.5 field 14; server/derive/DESIGN.md 3). A deriver's write sets bit 6 of
// its kind byte (`marked`): the ask's stream is the reader's, bit 63 set, and its number the
// mark. The stream is not in the item's bytes, so `checkMark` holds the rule that the two
// agree, for the reader and the writer of the whole ask (C3). A **bare mark** is an item of its
// own: the kind byte 0x48 (record kind 2, bit 6, change type 0, no `at`, no more flags), then
// its output slot as a u16, with no key, change or guard. `readAskItem` reads either form, as
// wire's `ask_item`; `readAskWrite` reads a write alone and refuses a bare mark (BadKind).
import { Reader, Writer, Refused } from './num.ts'
import { SLOTS } from './slot.ts'
import { readText, putText } from './text.ts'
import { readValue, putValue } from './value.ts'
import { type Parts, putPosition, readPosition } from './version.ts'
import { type Change, HAS_AT, HAS_MARK, HAS_MORE, changeBits, putChange, readChange, typeOf } from './change.ts'
import { KIND_CHANGE, KIND_MARK, isMarkStream, readOutputSlot, recordKind } from './record.ts'

/** A write's guard (field 15). Judged at the leader and never logged. */
export type Guard =
  | { kind: 'none' }
  | { kind: 'version', version: Parts }
  | { kind: 'equals', value: unknown }
  | { kind: 'absent' }
  | { kind: 'present' }
  | { kind: 'lock', name: string, token: Parts }
  | { kind: 'expired' }

/** One write of an ask. `marked` is bit 6, a deriver's write: absent is false. A read always gives it. */
export interface AskWrite { change: Change, guard: Guard, marked?: boolean }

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

/** One write of an ask: the kind byte, the change, then the guard. A refusal leaves the writer as it was. */
export const putAskWrite = (w: Writer, a: AskWrite): void => {
  const n = w.n
  try {
    if (a.marked !== undefined && typeof a.marked !== 'boolean') throw new Refused('Unencodable', `marked of ${String(a.marked)}`)
    w.u8(changeBits(a.change) | (a.marked === true ? HAS_MARK : 0))
    putChange(w, a.change)
    putGuard(w, a.guard)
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
    if (recordKind(kind) !== KIND_CHANGE || kind & HAS_MORE) throw new Refused('BadKind')
    const change = readChange(r, type, (kind & HAS_AT) !== 0)
    const guard = readGuard(r)
    return { change, guard, marked: (kind & HAS_MARK) !== 0 }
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
export const checkMark = (stream: bigint, item: AskItem): void => {
  const marked = item.kind === 'mark' || item.write.marked === true
  if (isMarkStream(stream) !== marked) throw new Refused('BadMark', 'bit 6 against the ask\'s stream')
}

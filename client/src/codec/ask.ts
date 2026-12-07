// One write of an ask (SHAPES 7.5 fields 14 and 15): the change a client asks the leader to
// make, and what must hold for the leader to take it. The twin of wire's ask.rs. The whole
// ASK frame comes with the link messages.
//
// | # | Field | Bytes |
// |---|---|---|
// | 14 | the change | a kind byte as SHAPES 5.2 field 2, then the change as 5.1 |
// | 15 | the guard | a u8 kind, then its operand |
//
// The guard's kinds: 0 none; 1 `version`, a position; 2 `equals`, a value; 3 `absent`; 4
// `present`; 5 `lock`, the lock's name as text, then its token as a position; 6 `expired`. A
// kind of 7 or more is refused BadGuard: a guard the leader does not know is never a write
// taken unguarded.
//
// The kind byte's record kind is 0 and its bit 7 is clear: an ask's more flags have no fields
// yet. Another record kind, or bit 7, is refused BadKind; change type 3 MustUnderstand. Bit 6,
// the mark, is refused MarkNotYet where wire reads a mark today, after the guard, until the
// client takes the marks' bytes at step C2m (the deriver's M1 redraws them: SHAPES 7.5 no longer
// has field 17). The change's bytes are a record's field 11 as they stand, so the
// leader copies them once, and a resend puts a fresh head before the same bytes
// (write-surface.2).
import { Reader, Writer, Refused } from './num.ts'
import { readText, putText } from './text.ts'
import { readValue, putValue } from './value.ts'
import { type Parts, putPosition, readPosition } from './version.ts'
import { type Change, HAS_AT, HAS_MARK, HAS_MORE, changeBits, putChange, readChange, typeOf } from './change.ts'
import { KIND_CHANGE, recordKind } from './record.ts'

/** A write's guard (field 15). Judged at the leader and never logged. */
export type Guard =
  | { kind: 'none' }
  | { kind: 'version', version: Parts }
  | { kind: 'equals', value: unknown }
  | { kind: 'absent' }
  | { kind: 'present' }
  | { kind: 'lock', name: string, token: Parts }
  | { kind: 'expired' }

/** One write of an ask. */
export interface AskWrite { change: Change, guard: Guard }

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
    w.u8(changeBits(a.change))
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
    if (recordKind(kind) !== KIND_CHANGE || kind & HAS_MORE) throw new Refused('BadKind')
    const change = readChange(r, typeOf(kind), (kind & HAS_AT) !== 0)
    const guard = readGuard(r)
    if (kind & HAS_MARK) throw new Refused('MarkNotYet', 'a write with a mark')
    return { change, guard }
  } catch (e) {
    r.at = at
    throw e
  }
}

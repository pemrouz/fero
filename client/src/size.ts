// How large a write may be, reckoned at issue as the kernel reckons it at the log end: an ASK
// under one frame's cap, and its records under an empty batch's room.
import { Refused, Writer, varintLen } from './codec/num.ts'
import { type Change, type Step, putChange, putSteps } from './codec/change.ts'
import { utf8Len } from './codec/text.ts'
import { CAP } from './codec/frame.ts'
import { EMPTY } from './codec/batch.ts'
import { type Guard, putGuard } from './codec/ask.ts'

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
/**
 * The bytes a record with an end adds, a ttl's or a touch's: its more-flags byte, its end's varint
 * and its length's, as the kernel's `TTL_MORE` (spec/SURFACE.md 5.13 pick 8).
 */
export const TTL_MORE = 19

/** The byte a tied record adds, its more-flags byte, as the kernel reckons it (spec/SURFACE.md 5.17; `hand_most`). */
export const TIE_MORE = 1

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

/**
 * The bytes a write's first record adds under a lock, as the kernel's `lock_more` reckons them
 * (spec/SURFACE.md 5.16; SHAPES 5.2 field 13): its more-flags byte, then the lock's name as text
 * and its token as a position, the guard's own bytes but its kind. 0 for any other guard.
 */
export const lockMore = (guard: Guard): number => {
  if (guard.kind !== 'lock') return 0
  const w = new Writer(32)
  putGuard(w, guard)
  return w.n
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

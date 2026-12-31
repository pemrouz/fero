// How large a write may be, reckoned at issue as the kernel reckons it at the log end: an ASK
// under one frame's cap, and its records under an empty batch's room.
import { Refused, Writer, varintLen } from './codec/num.ts'
import { type Change, type Step, putChange, putSteps } from './codec/change.ts'
import { utf8Len } from './codec/text.ts'
import { CAP } from './codec/frame.ts'
import { EMPTY } from './codec/batch.ts'
import { type AskWrite, type Guard, type Op, putGuard } from './codec/ask.ts'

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
/** The byte a merge's key takes as a path's step past the operand's own, its tag, as the kernel's `KEY_MORE`. */
export const KEY_MORE = 1
/** The most bytes an array's index takes as a path's step, as the kernel's `INDEX_MOST`. */
export const INDEX_MOST = 10
/**
 * The bytes a record with an end adds, a ttl's or a touch's: its more-flags byte, its end's varint
 * and its length's, as the kernel's `TTL_MORE` (spec/SURFACE.md 5.13 pick 8).
 */
export const TTL_MORE = 19

/** The byte a tied record adds, its more-flags byte, as the kernel reckons it (spec/SURFACE.md 5.17; `hand_most`). */
export const TIE_MORE = 1

/**
 * What an op adds past its change and a record's most, as the kernel's `write_most` reckons it
 * (spec/SURFACE.md 5.6 picks 9 and 15, 5.9, 5.12): a merge or a push, for each own key or item of
 * its operand, the field set it makes on what is there, a record's most, the row key's and the
 * path's bytes and `KEY_MORE` or `INDEX_MOST`; a touch its record's end, and any other its result.
 */
const opMore = (op: Op | undefined, { rows, path, value }: Change): number => {
  if (op === undefined) return 0
  if (op.kind === 'touch') return TTL_MORE
  if (op.kind !== 'merge' && op.kind !== 'push') return OP_MORE
  return Object.keys(value as object).length * (RECORD_MOST + stepBytes(rows, path) + (op.kind === 'push' ? INDEX_MOST : KEY_MORE))
}

/**
 * The bytes a write's first record adds under a lock, as the kernel's `lock_more` reckons them
 * (spec/SURFACE.md 5.16; SHAPES 5.2 field 13): its more-flags byte, then the lock's name as text
 * and its token as a position, the guard's own bytes but its kind. 0 for any other guard.
 */
const lockMore = (guard: Guard): number => {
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
 * The most bytes a write's records take past its change's, as the kernel reckons them (`most`): a
 * record's, its op's ([`opMore`]), a ttl's end, a lock and a tie. A touch has its end once, with a
 * ttl or without.
 */
export const recordMore = ({ change, guard, op, ttl, tie }: AskWrite): number =>
  RECORD_MOST + opMore(op, change) + (ttl !== undefined && op?.kind !== 'touch' ? TTL_MORE : 0) + lockMore(guard) + (tie === true ? TIE_MORE : 0)

/**
 * Whether `writes`, whose items took `item` bytes, would make records past an empty batch's room,
 * as the kernel's batch cut reckons them (spec/SURFACE.md 5.10 pick 1): the sum of each one's.
 * Their changes are measured only near the bound, since an item's bytes hold its change's.
 */
export const pastRoom = (item: number, writes: readonly AskWrite[]): boolean => {
  const more = writes.reduce((n, w) => n + recordMore(w), 0)
  return item + more > ROOM_MOST && writes.reduce((n, w) => n + changeBytes(w.change), more) > ROOM_MOST
}

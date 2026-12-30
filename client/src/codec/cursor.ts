// A cursor (SHAPES 3.3): where a reader is, one position per slot. The twin of wire's cursor.rs.
//
// | # | Field | Bytes |
// |---|---|---|
// | 1 | format | u8: 1, the one layout slice 1 reads |
// | 2 | resource id | id16 |
// | 3 | incarnation | varint |
// | 4 | count | varint, at most 4,096 |
// | 5 | per slot: slot | u16, below 4,096 |
// | 6 | per slot: position | as 3.1 |
//
// Fields 4 to 6 alone, the slots, also stand inside messages: a SUB's cursor and an END's
// earliest place, a SNAP's place and a DELTA's slots touched (7.6). They are read with
// `readSlots`, the whole cursor with `readCursor`. The places of a call's run (7.5 field 15,
// 10.2 field 8) are the same three, at most 16 of them.
//
// **One legal form.** A count of at most 4,096; slots strictly rising, so none twice, each
// below 4,096 (BadSlot); each position within 3.1's bound (EpochTooBig, SeqTooBig). A count of
// 0 is legal only where a shape says so, as a SUB's "from now": the caller says whether it may
// be empty. A count past 4,096, slots out of order and a count of 0 where none is allowed are
// refused BadCursor. The whole cursor's format must be 1 (BadCode): SHAPES names no other. The
// incarnation is a JavaScript number, refused UnsafeNumber from 2^53 once every other check has
// passed, its caller's too: `readCursorLoose` reads it as Infinity, the caller makes its own
// checks (a cursor that is all of its bytes: Trailing), then `checkCursor` refuses it, as
// `readRecordLoose` and `checkSafe` do for a record. Each writer refuses what its read refuses
// and leaves the writer as it was.
import { Reader, Writer, Refused, SAFE_END, checkList, isWide } from './num.ts'
import { SLOTS } from './slot.ts'
import { type Parts, putPosition, readPosition } from './version.ts'

/** The one cursor layout slice 1 reads and writes (field 1). */
export const FORMAT = 1

/** The most places one answer names (SHAPES 7.5 field 15). */
export const PLACES_MOST = 16

/** One slot and its position: an entry of fields 5 and 6. */
export interface SlotAt { slot: number, at: Parts }

/** A whole cursor. */
export interface Cursor { resource: Uint8Array, incarnation: number, slots: SlotAt[] }

/** A 16-byte id (SHAPES 1 id16), as a copy, never a view of the frame. */
export const readId16 = (r: Reader): Uint8Array => r.take(16).slice()

/** Checks a 16-byte id to write: Unencodable unless it is 16 bytes. */
export const checkId16 = (id: unknown, what: string): Uint8Array => {
  if (!(id instanceof Uint8Array && id.length === 16)) throw new Refused('Unencodable', `a ${what} that is not 16 bytes`)
  return id
}

/** Whether a 16-byte id is all zero. */
export const isZeroId = (id: Uint8Array): boolean => id.every((b) => b === 0)

/**
 * Puts fields 4 to 6: the count, then each slot and its position, in the one legal form;
 * `allowEmpty` says whether a count of 0 is, `most` the highest. A refusal leaves the writer as
 * it was.
 */
export const putSlots = (w: Writer, slots: readonly SlotAt[], allowEmpty: boolean, most = SLOTS): void => {
  const start = w.n
  try {
    checkList(slots, 'slots')
    const count = slots.length
    if (count > most || (count === 0 && !allowEmpty)) throw new Refused('BadCursor')
    w.varint(count)
    let last = -1
    for (const { slot, at } of slots) {
      if (!(Number.isInteger(slot) && slot >= 0)) throw new Refused('Unencodable', `a slot of ${slot}`)
      if (slot >= SLOTS) throw new Refused('BadSlot')
      if (slot <= last) throw new Refused('BadCursor')
      last = slot
      w.u16(slot)
      putPosition(w, at.epoch, at.seq)
    }
  } catch (e) {
    w.n = start
    throw e
  }
}

/**
 * Fields 4 to 6, read strictly: BadCursor for a count past `most`, a count of 0 where
 * `allowEmpty` is false, or slots that do not strictly rise; BadSlot for a slot of 4,096 or
 * more; and as a varint, a u16 and a position read. A refused read leaves the reader where it
 * was.
 */
export const readSlots = (r: Reader, allowEmpty: boolean, most = SLOTS): SlotAt[] => {
  const at = r.at
  try {
    const count = r.varintOrBig()
    if (count > most || (count === 0 && !allowEmpty)) throw new Refused('BadCursor')
    const slots: SlotAt[] = []
    let last = -1
    for (let i = 0; i < count; i++) {
      const slot = r.u16()
      if (slot >= SLOTS) throw new Refused('BadSlot')
      if (slot <= last) throw new Refused('BadCursor')
      last = slot
      slots.push({ slot, at: readPosition(r) })
    }
    return slots
  } catch (e) {
    r.at = at
    throw e
  }
}

/** Puts a whole cursor: format 1, the resource id, the incarnation, then at least one slot. */
export const putCursor = (w: Writer, c: Cursor): void => {
  const start = w.n
  try {
    w.u8(FORMAT)
    w.raw(checkId16(c.resource, 'resource id'))
    const wide = isWide(c.incarnation, 'incarnation')
    w.varint(wide ? 0 : c.incarnation)
    putSlots(w, c.slots, false)
    if (wide) throw new Refused('UnsafeNumber', 'an incarnation of 2^53 or more')
  } catch (e) {
    w.n = start
    throw e
  }
}

/**
 * A whole cursor, read strictly as wire reads it: BadCode for a format other than 1, then as
 * readSlots with no count of 0. An incarnation of 2^53 or more reads as Infinity, for
 * `checkCursor` to refuse once the caller's own checks are made. A refused read leaves the
 * reader where it was.
 */
export const readCursorLoose = (r: Reader): Cursor => {
  const at = r.at
  try {
    if (r.u8() !== FORMAT) throw new Refused('BadCode', 'a cursor format other than 1')
    const resource = readId16(r)
    const incarnation = r.varintOrBig()
    const slots = readSlots(r, false)
    return { resource, incarnation, slots }
  } catch (e) {
    r.at = at
    throw e
  }
}

/** Refuses UnsafeNumber for a cursor whose incarnation is 2^53 or more. */
export const checkCursor = (c: Cursor): void => {
  if (!(c.incarnation < SAFE_END)) throw new Refused('UnsafeNumber', 'an incarnation of 2^53 or more')
}

/**
 * A whole cursor, read strictly, with nothing after it to check: readCursorLoose, then
 * checkCursor. A refused read leaves the reader where it was.
 */
export const readCursor = (r: Reader): Cursor => {
  const at = r.at
  const c = readCursorLoose(r)
  try {
    checkCursor(c)
  } catch (e) {
    r.at = at
    throw e
  }
  return c
}

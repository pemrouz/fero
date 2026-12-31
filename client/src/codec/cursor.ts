// A cursor (SHAPES 3.3): where a reader is, one slot's position for a row, an entry of each
// group's log for a whole resource (V5-110). The twin of wire's cursor.rs, whose text the client
// alone reads and writes.
//
// | # | Field | Bytes |
// |---|---|---|
// | 1 | format | u8: 1, a row's, fields 4 to 6 of one slot; 2, a whole resource's, fields 7 and 8 |
// | 2 | resource id | id16 |
// | 3 | incarnation | varint |
// | 4 | count | varint, at most 4,096 |
// | 5 | per slot: slot | u16, below 4,096 |
// | 6 | per slot: position | as 3.1 |
// | 7 | count of groups | varint, 1 or more |
// | 8 | per group: its place | u16, a position (3.1), the entry's epoch and index, then a varint, how many of its records were read, 0 for all |
//
// Fields 4 to 6 alone, the slots, also stand inside messages: a SUB's cursor and an END's
// earliest place, a SNAP's place and a DELTA's slots touched (7.6). They are read with
// `readSlots`, the whole cursor with `readCursor`. The places of a call's run (7.5 field 15,
// 10.2 field 8) are the same three, at most 16 of them. Field 8 with no group stands in a whole
// resource's SUB: `readPlace`.
//
// **One legal form.** A count of at most 4,096; slots strictly rising, so none twice, each
// below 4,096 (BadSlot); each position within 3.1's bound (EpochTooBig, SeqTooBig). A count of
// 0 is legal only where a shape says so, as a SUB's "from now": the caller says whether it may
// be empty. A count past 4,096, slots out of order and a count of 0 where none is allowed are
// refused BadCursor, as groups out of order or none are; a count of records beside index 0, no
// entry's, is BadCount. The whole cursor's format must be 1 or 2 (BadCode). The
// incarnation and a count of records are JavaScript numbers, refused UnsafeNumber from 2^53 once every other check has
// passed, its caller's too: `readCursorLoose` reads them as Infinity, the caller makes its own
// checks (a cursor that is all of its bytes: Trailing), then `checkCursor` refuses it, as
// `readRecordLoose` and `checkSafe` do for a record. Each writer refuses what its read refuses
// and leaves the writer as it was.
import { Reader, Writer, Refused, SAFE_END, checkList, checkUint, isWide } from './num.ts'
import { SLOTS } from './slot.ts'
import { type Parts, putPosition, readPosition } from './version.ts'

/** A row's cursor (field 1): one slot. */
export const FORMAT = 1
/** A whole resource's cursor (field 1): a place in each group's log. */
export const FORMAT_WHOLE = 2

/** The most places one answer names (SHAPES 7.5 field 15). */
export const PLACES_MOST = 16

/** One slot and its position: an entry of fields 5 and 6. */
export interface SlotAt { slot: number, at: Parts }

/** An entry of a group's log, by its epoch and index, and how many of its records were read, 0 for all (field 8). */
export interface EntryAt { epoch: number, index: number, count: number }

/** A group and its place: an entry of fields 7 and 8. */
export interface GroupAt extends EntryAt { group: number }

/** What a cursor names: a row's slot, or a whole resource's groups, rising. */
export type Place = SlotAt | readonly GroupAt[]

/** A whole cursor. */
export interface Cursor { resource: Uint8Array, incarnation: number, place: Place }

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

/**
 * Puts a place in a group's log: its position, then its count, BadCount beside index 0. Gives
 * whether the count is 2^53 or more, for the caller to refuse after its other checks.
 */
export const putPlace = (w: Writer, p: EntryAt): boolean => {
  putPosition(w, p.epoch, p.index)
  const wide = isWide(p.count, 'count of records')
  if (p.index === 0 && (wide || p.count > 0)) throw new Refused('BadCount', 'records of no entry')
  w.varint(wide ? 0 : p.count)
  return wide
}

/** A place in a group's log, read strictly; a count of 2^53 or more reads as Infinity. A message's reader's, which no one reads again after a refusal. */
export const readPlace = (r: Reader): EntryAt => {
  const { epoch, seq } = readPosition(r)
  const count = r.varintOrBig()
  if (count > 0 && seq === 0) throw new Refused('BadCount', 'records of no entry')
  return { epoch, index: seq, count }
}

/** Fields 7 and 8, put: gives whether a count is 2^53 or more. */
const putGroups = (w: Writer, groups: readonly GroupAt[]): boolean => {
  checkList(groups, 'groups')
  if (groups.length === 0) throw new Refused('BadCursor', 'a cursor of no group')
  w.varint(groups.length)
  let last = -1, wide = false
  for (const g of groups) {
    const group = checkUint(g.group, 0xffff, 'group number')
    if (group <= last) throw new Refused('BadCursor')
    last = group
    w.u16(group)
    wide = putPlace(w, g) || wide
  }
  return wide
}

const readGroups = (r: Reader): GroupAt[] => {
  const count = r.varintOrBig()
  if (count === 0) throw new Refused('BadCursor', 'a cursor of no group')
  const out: GroupAt[] = []
  let last = -1
  for (let i = 0; i < count; i++) {
    const group = r.u16()
    if (group <= last) throw new Refused('BadCursor')
    last = group
    out.push({ group, ...readPlace(r) })
  }
  return out
}

/** Puts a whole cursor: its format, the resource id, the incarnation, then its place. */
export const putCursor = (w: Writer, c: Cursor): void => {
  const start = w.n
  try {
    w.u8('slot' in c.place ? FORMAT : FORMAT_WHOLE)
    w.raw(checkId16(c.resource, 'resource id'))
    const wide = isWide(c.incarnation, 'incarnation')
    w.varint(wide ? 0 : c.incarnation)
    let big = false
    if ('slot' in c.place) putSlots(w, [c.place], false, 1)
    else big = putGroups(w, c.place)
    if (wide || big) throw new Refused('UnsafeNumber', `${wide ? 'an incarnation' : 'a count of records'} of 2^53 or more`)
  } catch (e) {
    w.n = start
    throw e
  }
}

/**
 * A whole cursor, read strictly as wire's golden files have it: BadCode for a format other than 1
 * and 2, then as readSlots of one slot, or its groups. A number of 2^53 or more reads as Infinity,
 * for `checkCursor` to refuse once the caller's own checks are made. A refused read leaves the
 * reader where it was.
 */
export const readCursorLoose = (r: Reader): Cursor => {
  const at = r.at
  try {
    const format = r.u8()
    if (format !== FORMAT && format !== FORMAT_WHOLE) throw new Refused('BadCode', `a cursor format of ${format}`)
    const resource = readId16(r)
    const incarnation = r.varintOrBig()
    return { resource, incarnation, place: format === FORMAT ? readSlots(r, false, 1)[0] as SlotAt : readGroups(r) }
  } catch (e) {
    r.at = at
    throw e
  }
}

/** Refuses UnsafeNumber for a cursor whose incarnation, or a count of records, is 2^53 or more. */
export const checkCursor = (c: Cursor): void => {
  if (!(c.incarnation < SAFE_END)) throw new Refused('UnsafeNumber', 'an incarnation of 2^53 or more')
  if (!('slot' in c.place) && c.place.some((g) => !(g.count < SAFE_END))) throw new Refused('UnsafeNumber', 'a count of records of 2^53 or more')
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

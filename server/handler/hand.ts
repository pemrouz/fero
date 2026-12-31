// A hand-in's writer (SHAPES 10.2; server/DESIGN.md 2.9): what one run hands down to the kernel
// in call 1, the twin of wire's `put_hand_in` and `put_number`, held to wire's golden hand-in
// files by `test/hand.test.ts`.
//
//   1  group        the resource id, 16 bytes, then the group as a u16
//   2  link, ask    a u32, then a varint: the call this answers
//   3  outcome      u8: 0 the handler goes on, 1 it ended, 2 the app code refused; bit 7, taken whole;
//                   bit 6, with outcome 1 alone, places
//   4  code         u8, only after outcome 2
//   5  value        the return value after outcome 1, the reason after outcome 2
//   8  places       a varint count, 0 to 16, then each slot and its position, only with bit 6: where
//                   the run wrote by asks of its own, none for more than it can name (spec/METHODS.md pick 20)
//   7  checks       a varint count, only with bit 7: 0 until methods that act alone draw the kinds
//   6  changes      a varint count, then each change: its number in the run, then its write
//
// **Taken whole** (spec/SURFACE.md 5.8 picks 7 and 11): a handler's batch goes down as a hand-in
// of its own with bit 7, outcome 0 and 0 checks, its changes judged as one, all or none, the
// twin of wire's `put_hand_in_as`.
//
// Like wire's, the writer writes what it is given, legal or not; the kernel's strict read is the
// check. Values come already encoded, since a value the codec cannot encode is the run's to
// answer (`threw`), and each change's write is the item a client's write encodes once.
import type { Writer } from '../../client/src/codec/num.ts'
import { type SlotAt, putSlots } from '../../client/src/codec/cursor.ts'

/** Fields 3 to 5 and 8: how the turn ended. A value is its bytes, as SHAPES 4 holds it. */
export type HandOutcome =
  | { kind: 'goes' }
  | { kind: 'ended', value: Uint8Array, places?: readonly SlotAt[] | null }
  | { kind: 'refused', code: number, reason: Uint8Array }

/** Fields 1 and 2: the group whose log takes it, and the call it answers. */
export interface HandHead { readonly resource: Uint8Array, readonly group: number, readonly link: number, readonly ask: number }

/** Field 3's bit 7: the changes are taken whole, and field 7 follows field 5. */
export const WHOLE = 0x80

/** Field 3's bit 6: field 8 follows field 5. */
const PLACED = 0x40

/**
 * Appends fields 1 to 5, field 8 when an end names places, field 7 when `whole` (a count of 0 checks), and field 6's count; each
 * change then follows by putChange.
 */
export const putHandIn = (w: Writer, h: HandHead, o: HandOutcome, count: number, whole = false): void => {
  if (h.resource.length !== 16) throw new Error('fero: a hand-in names a resource by its 16 bytes')
  w.raw(h.resource)
  w.u16(h.group)
  w.u32(h.link)
  w.varint(h.ask)
  const bit = whole ? WHOLE : 0
  switch (o.kind) {
    case 'goes': w.u8(bit); break
    case 'ended':
      w.u8(1 | bit | (o.places ? PLACED : 0))
      w.raw(o.value)
      if (o.places) putSlots(w, o.places, true)
      break
    case 'refused': w.u8(2 | bit); w.u8(o.code); w.raw(o.reason); break
  }
  if (whole) w.varint(0)
  w.varint(count)
}

/** Appends one change: its number in the run, then its write, as SHAPES 7.5 fields 14 to 16 (16, an op). */
export const putChange = (w: Writer, number: number, write: Uint8Array): void => {
  w.varint(number)
  w.raw(write)
}

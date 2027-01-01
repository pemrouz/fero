// The ask that removes a table, and the directory's two verbs a client speaks.
//
// **A table's removal** (spec/DROP.md 6): an ASK of kind 6 whose one record says that the home group
// takes no ask from here on. It names the table by its id, or by its name and a check, which asks for
// the id; and holds nothing else but the time left.
//
// The directory's (SHAPES 7.3; spec/HEAL.md 2.13, "Finding"): LOOKUP
// out, LISTING in, each of kind 1, a resource by its name. The twin of wire's link_heal.rs for the
// client's half: a client asks no machines, so a LISTING of kind 2 is refused BadKind, as a kind
// the verb does not name is refused BadCode.
//
// **LOOKUP**: the lookup's number, a varint; the kind, u8 1; the name, a text.
// **LISTING**: the lookup's number, a varint; the kind, u8; a varint count; then each address, a
// text. A count of 0 says none was found.
//
// The writer puts a whole message, its head and its length included, and leaves the writer as it
// was when it refuses. The reader takes a message's flags and body as the frame's walk gave them,
// and must take the whole body (Trailing).
import { Reader, Refused, SAFE_END, type Writer } from './num.ts'
import { putText, readText } from './text.ts'
import { type Check, HAS_CHECK, putCheck } from './ask.ts'
import { ASK, LOOKUP, message } from './frame.ts'

/** The kind of a lookup and its listing: a resource, by name. */
export const RESOURCE = 1
/** The kind of the machines, which a leader asks and a client never does. */
export const MACHINES = 2

/** An ASK's kind 6, and its fields from 9's end: 10, 11, the path's two counts and a count of one; its write's kind byte; then the record, body code 7, kind 1, of group 0. */
const SYSTEM = 6
const CLOSED = Uint8Array.of(0, 0, 0, 0, 1, 0x10, 7, 1, 0, 0)

/** Puts ask `ask` of a link: remove the table whose id is `of`, or say which one a check names. A refusal leaves the writer as it was. */
export const putDropAsk = (w: Writer, ask: number, of: Uint8Array | Check, timeLeft: number): void => message(w, ASK, of instanceof Uint8Array ? 0 : HAS_CHECK, () => {
  w.varint(ask)
  w.u8(SYSTEM)
  if (of instanceof Uint8Array) w.raw(of)
  else {
    w.raw(new Uint8Array(16))
    putCheck(w, of)
  }
  // Fields 5 to 8 and 19: no stream, number, floor, copy or call id.
  w.u64(0n)
  w.raw(new Uint8Array(4))
  w.varint(timeLeft)
  w.raw(CLOSED)
})

/** A LISTING of kind 1: the lookup it answers and the addresses found, in the directory's order. */
export interface Listing { number: number, addresses: string[] }

/** Puts a LOOKUP of kind 1: lookup `number`, of the resource `name`. A refusal leaves the writer as it was. */
export const putLookup = (w: Writer, number: number, name: string): void => message(w, LOOKUP, 0, () => {
  w.varint(number)
  w.u8(RESOURCE)
  putText(w, name)
})

/** A LISTING's body, read strictly. It has no flag: the frame's walk refused any. */
export const readListing = (body: Uint8Array): Listing => {
  const r = new Reader(body)
  const number = r.varintOrBig()
  const kind = r.u8()
  if (kind === MACHINES) throw new Refused('BadKind', 'a listing of machines, which a client never asks')
  if (kind !== RESOURCE) throw new Refused('BadCode', `a listing of kind ${kind}`)
  const count = r.varintOrBig()
  const addresses: string[] = []
  // Each address takes a byte at least, so a count past the bytes left ends in PastEnd.
  for (let i = 0; i < count; i++) addresses.push(readText(r))
  if (!r.done()) throw new Refused('Trailing')
  if (!(number < SAFE_END)) throw new Refused('UnsafeNumber', 'a lookup number of 2^53 or more')
  return { number, addresses }
}

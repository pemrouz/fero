// The directory's two verbs a client speaks (SHAPES 7.3; spec/HEAL.md 2.13, "Finding"): LOOKUP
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
import { LOOKUP, beginMessage, endMessage } from './frame.ts'

/** The kind of a lookup and its listing: a resource, by name. */
export const RESOURCE = 1
/** The kind of the machines, which a leader asks and a client never does. */
export const MACHINES = 2

/** A LISTING of kind 1: the lookup it answers and the addresses found, in the directory's order. */
export interface Listing { number: number, addresses: string[] }

/** Puts a LOOKUP of kind 1: lookup `number`, of the resource `name`. A refusal leaves the writer as it was. */
export const putLookup = (w: Writer, number: number, name: string): void => {
  const start = w.n
  try {
    const at = beginMessage(w, LOOKUP, 0)
    w.varint(number)
    w.u8(RESOURCE)
    putText(w, name)
    endMessage(w, at)
  } catch (e) {
    w.n = start
    throw e
  }
}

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

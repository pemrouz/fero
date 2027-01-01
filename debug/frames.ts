// A frame as a tape holds it, read (SHAPES 10.4, kinds 1 and 25): what the debugger and the world's viewer find asks,
// answers and pictures in, and what the pins sort by (trace.ts, pins.ts).

import { type Message, HEAD, MESSAGE_HEAD, PING, REPAIRED, VOTE, readFrame } from '../client/src/codec/frame.ts'
import { Reader, hexOf } from '../client/src/codec/num.ts'

/** Bit 31 of a frame event's link: the event is in its pointer form. */
const POINTED = 2 ** 31
/**
 * `APPEND` (SHAPES 7.4), its flag of a context after its fields, its entry types of a batch, of a member change, whose 9 bytes follow its
 * type, and of a joint one, a count of such changes then each.
 */
const APPEND = 0x12, APPEND_CONTEXT = 1 << 4, BATCH = 1, MEMBER_CHANGE = 2, JOINT_CHANGE = 3
/** What a server tells the box's directory alone: a resource or itself that it holds, and what it no longer does (SHAPES 11.1). */
const ANNOUNCE = 0x05, WITHDRAW = 0x06
/** `PING`'s bits a member's ping alone sets (SHAPES 7.2 field 2): bit 2 its disk full, bit 3 its stop drained. */
const MEMBER_PING = 0b1100

/** A message of a frame received, and its place in the frame. */
export interface Taken extends Message { readonly place: number }

/** What a leader's `APPEND` carries: entries of one group, the first at index `first`, each with its term. `term` is the leader's own. */
export interface Append { readonly resource: string, readonly group: number, readonly term: number, readonly first: number, readonly terms: readonly number[] }

/** The `APPEND` at `at` and where it ends; `pointed`, each batch is left out of it, whatever its length says. */
const appendAt = (frame: Uint8Array, at: number, pointed: boolean): { append: Append, end: number } => {
  const r = new Reader(frame, at + MESSAGE_HEAD)
  const resource = hexOf(r.take(16)), group = r.u16()
  // The incarnation, from and to.
  r.varint()
  r.take(16)
  const term = r.u64OrBig()
  // The previous entry's term and index, then the commit.
  r.take(8)
  const first = r.u64OrBig() + 1
  r.take(8)
  const terms: number[] = []
  for (let k = r.varint(); k > 0; k--) {
    terms.push(r.u64OrBig())
    const type = r.u8()
    if (type === BATCH && !pointed) r.take(r.u32() - 4)
    else if (type === MEMBER_CHANGE) r.take(9)
    else if (type === JOINT_CHANGE) r.take(9 * r.u8())
  }
  if (((frame[at + 1] as number) & APPEND_CONTEXT) !== 0) r.take(r.varint())
  return { append: { resource, group, term, first, terms }, end: r.at }
}

/** Each `APPEND` of a frame that carries entries. */
export const appendsOf = (frame: Uint8Array, pointed: boolean): Append[] => {
  const v = new DataView(frame.buffer, frame.byteOffset, frame.length)
  const out: Append[] = []
  for (let at = HEAD; at + MESSAGE_HEAD <= frame.length;) {
    if (frame[at] !== APPEND) at += MESSAGE_HEAD + v.getUint32(at + 2, true)
    else {
      const { append, end } = appendAt(frame, at, pointed)
      if (append.terms.length > 0) out.push(append)
      at = end
    }
  }
  return out
}

/**
 * A frame's messages, read strictly by the client's reader. That reader does not read what only a
 * server says to another server or to a directory: Node's own Raft verbs, a `PING` with a bit a
 * member's ping alone sets, `ANNOUNCE` and `WITHDRAW`. A frame with one of those is walked by its
 * messages' heads, and gives each but the Raft ones. A frame in its pointer form
 * (`pointed`: R12, kind 1's form) has each `APPEND`'s batches left out, so an `APPEND` is walked by its entries,
 * each a term and a type and a member change's 9 bytes or a joint one's count and changes, and its context if it
 * has one, since its length counts the batches. A frame taken in part (`list`: kind 25, SHAPES 10.4) holds the
 * messages the thread took alone, the places they had in `list`; its checksum covers messages that are not
 * there, so it is not read.
 */
export const messagesOf = (frame: Uint8Array, pointed = false, list?: readonly number[]): Taken[] => {
  const v = new DataView(frame.buffer, frame.byteOffset, frame.length)
  const out: Taken[] = []
  let walked = pointed || list !== undefined
  for (let at = HEAD, n = 0; at + MESSAGE_HEAD <= frame.length; n++) {
    const verb = frame[at] as number, flags = frame[at + 1] as number, len = v.getUint32(at + 2, true)
    if (pointed && verb === APPEND) {
      at = appendAt(frame, at, pointed).end
      continue
    }
    if (verb >= VOTE && verb <= REPAIRED) walked = true
    else {
      if (verb === ANNOUNCE || verb === WITHDRAW || (verb === PING && (flags & MEMBER_PING) !== 0)) walked = true
      out.push({ verb, flags, body: frame.subarray(at + MESSAGE_HEAD, at + MESSAGE_HEAD + len), place: list === undefined ? n : list[n] as number })
    }
    at += MESSAGE_HEAD + len
  }
  // Any other frame, taken whole, is read strictly too: a bad one throws.
  if (!walked) readFrame(frame)
  return out
}

/**
 * A frame event's body (SHAPES 10.4): its link and its frame. Kind 1, a frame taken whole; in its
 * pointer form (the link's bit 31 set), the link with the bit clear, and the frame after the list
 * of rows, its batches left out. Kind 25 (`inPart`), a frame taken in part: the places of the
 * messages the thread took and the frame's count of messages come after the link, and `frame` is
 * the frame's header with those messages alone.
 */
export const frameEvent = (body: Uint8Array, inPart: boolean): { link: number, frame: Uint8Array, pointed: boolean, part: { readonly list: readonly number[], readonly of: number } | null } => {
  const r = new Reader(body)
  const at = r.u32()
  const pointed = at >= POINTED
  let part: { list: number[], of: number } | null = null
  if (inPart) {
    const list: number[] = []
    for (let k = r.varint(); k > 0; k--) list.push(r.varint())
    part = { list, of: r.varint() }
  }
  if (pointed) {
    const count = r.varint()
    r.take(8)
    for (let k = 1; k < count; k++) r.varint()
  }
  return { link: pointed ? at - POINTED : at, frame: body.subarray(r.at), pointed, part }
}

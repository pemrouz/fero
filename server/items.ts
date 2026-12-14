// The main thread's reader of a take (SHAPES 10.3; server/DESIGN.md 2.10, as built at S5).
// Each item is a `u8` kind, a `u32` length and a body exactly that long, and a take ends at its
// last item. It reads the kinds Node gives in slice 1a:
//
//   1  a local reader's batch: its sub number, the group, then one batch, handed on as bytes
//      for its reader, who reads it
//   3  leadership: the group, a u8 1 gained or 0 lost, then the term
//   7  notices: the group, then the notices, handed on as bytes and not read while nothing
//      listens, so a plain write costs the main thread no read of its own (S6 reads them)
//   9  an answer to an own ask (since S5a): the local link, the ask number, then one whole
//      ANSWER message to the item's end, read strictly, whose ask number is the item's
//   10 opened: the resource number, its id, its layout as slot runs, its row count
//   11 a local reader's end: its sub number, then an END body
//
// Kinds 2 and 8 are refused by name with the step that takes them, and any other kind as
// one slice 1a never gives. A take that does not read throws: it is Node's fault or the
// line's, never the app's, so the caller lets it go up.
import { Reader } from '../client/src/codec/num.ts'
import { readId16 } from '../client/src/codec/cursor.ts'
import { type End, readEnd } from '../client/src/codec/flow.ts'
import { readAnswer } from '../client/src/codec/answer.ts'
import { ANSWER, MESSAGE_HEAD } from '../client/src/codec/frame.ts'

export const BATCH = 1, CALL = 2, LEADERSHIP = 3, NOTICES = 7, AGAIN = 8, ANSWERS = 9, OPENED = 10, ENDED = 11

/** A group as an item names it: the resource id and the group's number. */
export interface Group { readonly id: Uint8Array, readonly group: number }

/** One item of a take. Bodies handed on as bytes are views into the take's buffer. */
export type Item =
  | { kind: typeof BATCH, sub: number, group: Group, batch: Uint8Array }
  | { kind: typeof LEADERSHIP, group: Group, gained: boolean, term: number }
  | { kind: typeof NOTICES, group: Group, notices: Uint8Array }
  | { kind: typeof ANSWERS, link: number, ask: number, message: Uint8Array }
  | { kind: typeof OPENED, number: number, id: Uint8Array, runs: number, rows: number }
  | { kind: typeof ENDED, sub: number, end: End }

/** The step that takes each kind 1a's Node does not give yet. */
const LATER: Readonly<Record<number, string>> = { [CALL]: 'S7', [AGAIN]: 'S6' }

const fail = (at: number, kind: number, why: string): never => {
  throw new Error(`fero: a take's item at byte ${at}, kind ${kind}: ${why}`)
}

const groupOf = (r: Reader): Group => ({ id: readId16(r), group: r.u16() })

/** One item's body, read by its kind. */
const body = (kind: number, b: Uint8Array, at: number): Item => {
  const r = new Reader(b)
  switch (kind) {
    case BATCH: {
      const sub = r.varint()
      const group = groupOf(r)
      if (r.done()) fail(at, kind, 'no batch')
      return { kind, sub, group, batch: b.subarray(r.at) }
    }
    case LEADERSHIP: {
      const group = groupOf(r)
      const gained = r.u8()
      if (gained > 1) fail(at, kind, `a gained flag of ${gained}`)
      const term = r.varint()
      if (!r.done()) fail(at, kind, 'bytes after the term')
      return { kind, group, gained: gained === 1, term }
    }
    case NOTICES: {
      const group = groupOf(r)
      if (r.done()) fail(at, kind, 'no notice')
      return { kind, group, notices: b.subarray(r.at) }
    }
    case ANSWERS: {
      const link = r.u32()
      const ask = r.varint()
      const message = b.subarray(r.at)
      if (message.length < MESSAGE_HEAD) fail(at, kind, 'no ANSWER message')
      const verb = r.u8()
      if (verb !== ANSWER) fail(at, kind, `a message of verb ${verb}, not an ANSWER`)
      const flags = r.u8()
      const len = r.u32()
      if (len !== r.left()) fail(at, kind, `an ANSWER of ${len} bytes with ${r.left()} left in the item`)
      const said = readAnswer(flags, r.take(len))
      if (said.ask !== ask) fail(at, kind, `ask ${ask} with an ANSWER to ask ${said.ask}`)
      return { kind, link, ask, message }
    }
    case OPENED: {
      const number = r.varint()
      if (number === 0) fail(at, kind, 'resource number 0')
      const id = readId16(r)
      const runs = r.varint()
      let next = 0
      for (let k = 0; k < runs; k++) {
        const first = r.u16()
        const len = r.varint()
        const group = r.u16()
        const zero = r.u32()
        if (first !== next || len === 0 || first + len > 4096 || group > 1 || zero !== 0) fail(at, kind, `a slot run from ${first} of ${len}`)
        next = first + len
      }
      if (next !== 4096) fail(at, kind, `a layout that ends at slot ${next}`)
      const rows = r.varint()
      if (!r.done()) fail(at, kind, 'bytes after the row count')
      return { kind, number, id, runs, rows }
    }
    case ENDED: {
      const sub = r.varint()
      const end = readEnd(b.subarray(r.at))
      // The item's sub number and the END body's name one subscription (SHAPES 10.3 kind 11, 7.6).
      if (end.sub !== sub) fail(at, kind, `sub ${sub} with an END body for sub ${end.sub}`)
      return { kind, sub, end }
    }
    default: {
      const later = LATER[kind]
      return fail(at, kind, later !== undefined ? `not taken until ${later}` : 'a kind slice 1a never gives')
    }
  }
}

/** Reads every item of a take's `n` bytes in `buf`; throws on the first that does not read. */
export const readItems = (buf: Uint8Array, n: number): Item[] => {
  const items: Item[] = []
  const all = new Reader(buf, 0, n)
  while (!all.done()) {
    const at = all.at
    if (all.left() < 5) fail(at, -1, 'a head cut short')
    const kind = all.u8()
    const len = all.u32()
    if (len > all.left()) fail(at, kind, `a body of ${len} bytes past the take's end`)
    const b = all.take(len)
    try {
      items.push(body(kind, b, at))
    } catch (e) {
      if (e instanceof Error && e.message.startsWith('fero: a take\'s item')) throw e
      fail(at, kind, `its body does not read (${e instanceof Error ? e.message : String(e)})`)
    }
  }
  return items
}

// The main thread's reader of a take (SHAPES 10.3; server/DESIGN.md 2.10). Each item is a `u8`
// kind, a `u32` length and a body exactly that long, and a take ends at its last item. It reads the
// kinds Node gives:
//
//   1  a local reader's batch: its sub number, the group, then one batch, handed on as bytes
//      for its reader, who reads it
//   2  a call up: the link as Node names it, then one whole ASK message to the item's end, read
//      strictly: a call, on a path or a root call with no row step
//   3  leadership: the group, a u8 1 gained or 0 lost, then the term
//   7  notices: the group, then the notices, handed on as bytes and not read while nothing
//      listens, so a plain write costs the main thread no read of its own (the backing reads
//      them while `data` listens: server/backing.ts)
//   8  read again: the group, then the rows, handed on as bytes for the backing
//   9  an answer: the link, the ask number, the number in a run (0 for an own ask, else a run's
//      write), then one whole ANSWER message to the item's end, read strictly, whose ask number
//      is the item's
//   10 opened: the resource number, its id, its layout as slot runs, its row count
//   11 a local reader's end: its sub number, then an END body
//   12 a fresh point ended: its number, then 0 reached or 1 not, and nothing after
//   13 more: no body, and only as the last item of a take that holds another, which
//      left items behind; the turn takes again (10.7). Alone, it is refused: a turn that took
//      until a take ends without it would take for ever
//   15 an open that waits for a holder: the resource number, then the wall time of its open
//   16 writes to check: the resource number, the slot, the look's own number, a u8 1 when
//      another part of the look follows, then the part's bytes, read by server/check.ts
//
// Any other kind is refused as one Node never gives. A take that does not read throws: it is Node's
// fault or the line's, never the app's, so the caller lets it go up.
import { Reader } from '../client/src/codec/num.ts'
import { readId16 } from '../client/src/codec/cursor.ts'
import { SLOTS } from '../client/src/codec/slot.ts'
import { type End, readEnd } from '../client/src/codec/flow.ts'
import { type Answer, GROUPED, type Shape, readAnswer } from '../client/src/codec/answer.ts'
import { type Ask, readAsk } from '../client/src/codec/ask.ts'
import { ANSWER, ASK, MESSAGE_HEAD } from '../client/src/codec/frame.ts'
import { type Rows, rowsAt } from '../client/src/shape.ts'
import type { Look } from './check.ts'

export const BATCH = 1, CALL = 2, LEADERSHIP = 3, NOTICES = 7, AGAIN = 8, ANSWERS = 9, OPENED = 10, ENDED = 11, FRESH = 12, MORE = 13, WAITS = 15, CHECK = 16, DROPPED = 17

/** A group as an item names it: the resource id and the group's number. */
export interface Group { readonly id: Uint8Array, readonly group: number }

/** One slot run of a layout: `len` slots from `first`, held by `group`. */
export interface SlotRun { readonly first: number, readonly len: number, readonly group: number }

/** One item of a take. Bodies handed on as bytes are views into the take's buffer. */
export type Item =
  | { kind: typeof BATCH, sub: number, group: Group, batch: Uint8Array }
  | { kind: typeof CALL, link: number, ask: Ask }
  | { kind: typeof LEADERSHIP, group: Group, gained: boolean, term: number }
  | { kind: typeof NOTICES, group: Group, notices: Uint8Array }
  | { kind: typeof AGAIN, group: Group, rows: Uint8Array }
  | { kind: typeof ANSWERS, link: number, ask: number, message: Uint8Array, said: Answer }
  | { kind: typeof OPENED, number: number, id: Uint8Array, runs: number, layout: SlotRun[], rows: number, holds: Rows }
  | { kind: typeof ENDED, sub: number, end: End }
  | { kind: typeof FRESH, point: number, reached: boolean }
  | { kind: typeof WAITS, number: number, since: number }
  | { kind: typeof CHECK } & Look
  | { kind: typeof DROPPED, number: number }
  | { kind: typeof MORE }

/** One whole message of `verb` from `r` to the item's end: its flags and body. */
const whole = (r: Reader, verb: number, name: string, at: number, kind: number): { flags: number, body: Uint8Array } => {
  if (r.left() < MESSAGE_HEAD) fail(at, kind, `no ${name} message`)
  const v = r.u8()
  if (v !== verb) fail(at, kind, `a message of verb ${v}, not an ${name}`)
  const flags = r.u8()
  const len = r.u32()
  if (len !== r.left()) fail(at, kind, `an ${name} of ${len} bytes with ${r.left()} left in the item`)
  return { flags, body: r.take(len) }
}

const fail = (at: number, kind: number, why: string): never => {
  throw new Error(`fero: a take's item at byte ${at}, kind ${kind}: ${why}`)
}

const groupOf = (r: Reader): Group => ({ id: readId16(r), group: r.u16() })

/** One item's body, read by its kind. */
export const readItem = (kind: number, b: Uint8Array, at: number): Item => {
  const r = new Reader(b)
  switch (kind) {
    case BATCH: {
      const sub = r.varint()
      const group = groupOf(r)
      if (r.done()) fail(at, kind, 'no batch')
      return { kind, sub, group, batch: b.subarray(r.at) }
    }
    case CALL: {
      const link = r.u32()
      const m = whole(r, ASK, 'ASK', at, kind)
      const ask = readAsk(m.flags, m.body)
      if (ask.kind !== 'call' || ask.call === null) fail(at, kind, `an ask of kind ${ask.kind}, not a call`)
      return { kind, link, ask }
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
    case AGAIN: {
      const group = groupOf(r)
      if (r.done()) fail(at, kind, 'no row')
      return { kind, group, rows: b.subarray(r.at) }
    }
    case ANSWERS: {
      const link = r.u32()
      const ask = r.varint()
      const message = b.subarray(r.at)
      const m = whole(r, ANSWER, 'ANSWER', at, kind)
      const said = readAnswer(m.flags, m.body)
      if (said.ask !== ask) fail(at, kind, `ask ${ask} with an ANSWER to ask ${said.ask}`)
      return { kind, link, ask, message, said }
    }
    case OPENED: {
      const number = r.varint()
      if (number === 0) fail(at, kind, 'resource number 0')
      const id = readId16(r)
      const runs = r.varint()
      const layout: SlotRun[] = []
      let next = 0
      for (let k = 0; k < runs; k++) {
        const first = r.u16()
        const len = r.varint()
        const group = r.u16()
        const zero = r.u32()
        if (first !== next || len === 0 || first + len > SLOTS || group > 1 || zero !== 0) fail(at, kind, `a slot run from ${first} of ${len}`)
        layout.push({ first, len, group })
        next = first + len
      }
      if (next !== SLOTS) fail(at, kind, `a layout that ends at slot ${next}`)
      const rows = r.varint()
      const shape = r.u8()
      if (shape > GROUPED) fail(at, kind, `rows of shape ${shape}`)
      if (!r.done()) fail(at, kind, 'bytes after the shape')
      return { kind, number, id, runs, layout, rows, holds: rowsAt(shape as Shape) }
    }
    case ENDED: {
      const sub = r.varint()
      const end = readEnd(0, b.subarray(r.at))
      // The item's sub number and the END body's name one subscription (SHAPES 10.3 kind 11, 7.6), whose places are slots: no flag.
      if (end.sub !== sub) fail(at, kind, `sub ${sub} with an END body for sub ${end.sub}`)
      return { kind, sub, end }
    }
    case FRESH: {
      const point = r.varint()
      if (point === 0) fail(at, kind, 'point 0')
      const state = r.u8()
      if (state > 1) fail(at, kind, `a state of ${state}, not 0 or 1`)
      if (!r.done()) fail(at, kind, 'bytes after the state')
      return { kind, point, reached: state === 0 }
    }
    case WAITS: {
      const number = r.varint()
      if (number === 0) fail(at, kind, 'resource number 0')
      const since = r.varint()
      if (!r.done()) fail(at, kind, 'bytes after the time')
      return { kind, number, since }
    }
    case DROPPED: {
      const number = r.varint()
      if (number === 0) fail(at, kind, 'resource number 0')
      if (!r.done()) fail(at, kind, 'bytes after the number')
      return { kind, number }
    }
    case CHECK: {
      const number = r.varint(), slot = r.u16(), look = r.varint(), more = r.u8()
      if (number === 0 || look === 0 || slot >= SLOTS || more > 1) fail(at, kind, `look ${look} of slot ${slot} of resource ${number}`)
      return { kind, number, slot, look, more: more === 1, part: b.subarray(r.at) }
    }
    case MORE:
      if (!r.done()) fail(at, kind, 'a body')
      return { kind }
    default:
      return fail(at, kind, 'a kind Node never gives here')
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
      items.push(readItem(kind, b, at))
    } catch (e) {
      if (e instanceof Error && e.message.startsWith('fero: a take\'s item')) throw e
      fail(at, kind, `its body does not read (${e instanceof Error ? e.message : String(e)})`)
    }
    if (kind === MORE && !all.done()) fail(at, kind, 'an item after it')
    if (kind === MORE && items.length === 1) fail(at, kind, 'alone in its take')
  }
  return items
}

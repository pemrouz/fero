// A strict reader of a take's items (SHAPES 10.3; server/DESIGN.md 2.5, "Call 2, a take", 2.1,
// 2.10, and 2.8): the world's own, which the `turn` and `open` monitors read every take with,
// beside the product's server/items.ts, so the draft bytes have two readers. It reads each
// notice too, which the product passes over while nothing listens. Each item is a `u8` kind, a
// `u32` length and a body that is exactly that long, and the take ends at its last item. Slice
// 1a's world gives ten kinds:
//
//   1  a local reader's batch: its sub number, the group (16-byte id, u16), then one batch (5.3)
//   2  a call up: the link, then one whole ASK message to the item's end, read
//      strictly: a call on a row, or a root call, with no row step; its link is a
//      client's, or local link 0 with bit 31 set for a server's own call
//   3  leadership: the group, a u8 1 gained or 0 lost, then the term
//   7  notices: the group, then notices to the item's end, each as 10.6 draws it, one a row
//      (a row named twice in an item fails); flag bits 4, 6 and 7 clear, and bits 3 and 5
//      never both set. Lean (nothing listened) when the first notice's bit 2 is clear: then each
//      notice is fields 1 to 3 alone. Listened when it is set: bit 2 on every notice, field 4
//      (a value) when bits 3 and 5 are clear, and field 5, the byte 0 for no row or a value
//   8  read again: the group, then rows to the item's end, at least one, each once,
//      in rising number order: its number, then `u8` 1 with a version and a value, or `u8` 0
//   9  an answer: the link, the ask number, the number in a run (0 for
//      an own ask, on local link 0; else a run's write, on its call's link), then one whole
//      ANSWER message to the item's end, read strictly, whose ask number is the item's; its
//      code is kept, for the `turn` monitor's `retry` check
//   10 opened: the resource number, its id, its layout as slot runs (7.5's field 12 form), its
//      row count
//   11 a local reader's end: its sub number, then an END body (7.6)
//   12 a fresh point ended: its number, from 1, then 0 reached or 1 not, and
//      nothing after
//   13 more: no body, and only last in a take that holds another item: the take
//      left items behind (10.3)
//   15 an open that waits for a holder: the resource number, then the wall time of its open
//
// Anything else is refused, naming the item and what failed, so the runner fails the seed.
// `readHandIn` reads call 1's entries the same way: own asks, and runs' hand-ins
// (SHAPES 10.2), so the `turn` monitor knows each write a run handed in, and the notes.
import { Reader } from '../client/src/codec/num.ts'
import { readId16 } from '../client/src/codec/cursor.ts'
import { readPosition } from '../client/src/codec/version.ts'
import { readBatch } from '../client/src/codec/batch.ts'
import { readEnd } from '../client/src/codec/flow.ts'
import { readAnswer } from '../client/src/codec/answer.ts'
import { readAsk, readAskWrite } from '../client/src/codec/ask.ts'
import { readValue } from '../client/src/codec/value.ts'
import { ANSWER, ASK } from '../client/src/codec/frame.ts'
import { RETRY } from '../client/src/codec/code.ts'
import { NOTES, readNotes } from '../server/test/notes.ts'

export const BATCH = 1, CALL = 2, LEADERSHIP = 3, NOTICES = 7, AGAIN = 8, ANSWERS = 9, OPENED = 10, ENDED = 11, FRESH = 12, MORE = 13, WAITS = 15

/** What a take held, for the runner: each item's kind, and what it named. */
export interface Item {
  kind: number
  /** Kinds 1 and 11: the sub number. Kinds 2 and 9: the ask number. Kinds 10 and 15: the resource number. Kind 12: the point. */
  number?: number
  /** Kinds 2 and 9: the link. */
  link?: number
  /** Kind 9: the number in a run, 0 for an own ask. */
  run?: number
  /** Kind 2: the method called. */
  method?: string
  /** Kind 9: the ANSWER's code. */
  code?: number
  /** Kind 9: the ANSWER's retry-after in ms, or null for none (SHAPES 7.5 field 6). */
  after?: number | null
  /** Kinds 1, 3, 7 and 8: the group's resource id, as hex, and its number. */
  group?: { id: string, group: number }
  /** Kind 7: whether something listened, so its notices carry bytes. */
  listened?: boolean
  /** Kinds 7 and 8: the body's length in bytes (for `text-key`'s reach line). */
  size?: number
  /** Kind 10: the resource id, as hex. */
  id?: string
  /** Kind 12: whether the point was reached. */
  reached?: boolean
}

/** The early open's retry-after, in ms (HEAL 2.13, "An open that comes too early"; `route::EARLY_MS`). */
export const EARLY_MS = 100

/**
 * The `turn` monitor's retry check on `methods` (server/DESIGN.md 2.9): an own ask answered `retry`
 * but the early open's waited behind a call of its own writer (`stream-numbers.15`). Every `retry`
 * carries a retry-after, 0 when the judge gives none.
 */
export const waitedBehind = (it: Item): boolean => it.kind === ANSWERS && it.run === 0 && it.code === RETRY && it.after !== EARLY_MS

export const hex = (b: Uint8Array): string => Array.from(b, (x) => x.toString(16).padStart(2, '0')).join('')

const fail = (at: number, kind: number, why: string): never => {
  throw new Error(`a take's item at byte ${at}, kind ${kind}: ${why}`)
}

/** A notice's flag bits 2, 3 and 5 (SHAPES 10.6): the bytes before follow, the row as it was, a whole remove. */
const BEFORE = 1 << 2, SAME = 1 << 3, GONE = 1 << 5

/** The group a body names first: a 16-byte id and a u16. */
const group = (r: Reader): { id: string, group: number } => ({ id: hex(readId16(r)), group: r.u16() })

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
    const body = all.take(len)
    const r = new Reader(body)
    try {
      switch (kind) {
        case BATCH: {
          const number = r.varint()
          const g = group(r)
          readBatch(body.subarray(r.at))
          items.push({ kind, number, group: g })
          continue
        }
        case CALL: {
          const link = r.u32()
          const verb = r.u8()
          if (verb !== ASK) fail(at, kind, `a message of verb ${verb}, not an ASK`)
          const flags = r.u8()
          const len = r.u32()
          if (len !== r.left()) fail(at, kind, `an ASK of ${len} bytes with ${r.left()} left in the item`)
          const a = readAsk(flags, r.take(len))
          if (a.kind !== 'call' || a.call === null) fail(at, kind, `an ask of kind ${a.kind}, not a call`)
          items.push({ kind, link, number: a.ask, method: a.call?.method as string })
          continue
        }
        case LEADERSHIP: {
          const g = group(r)
          const gained = r.u8()
          if (gained > 1) fail(at, kind, `a gained flag of ${gained}`)
          r.varint()
          if (!r.done()) fail(at, kind, 'bytes after the term')
          items.push({ kind, group: g })
          continue
        }
        case NOTICES: {
          const g = group(r)
          if (r.done()) fail(at, kind, 'no notice')
          const listened = ((r.b[r.at] as number) & BEFORE) !== 0
          const rows = new Set<number>()
          while (!r.done()) {
            const flags = r.u8()
            // Bits 0 and 1: the change type, 0 to 2. Bits 3 and 5 may be set, never both; 2 only
            // when something listened; 4 is not built (10.6); 6 and 7 name nothing.
            if ((flags & 3) === 3 || (flags & 0b1101_0000) !== 0 || (flags & (SAME | GONE)) === (SAME | GONE)) fail(at, kind, `a notice's flags ${flags}`)
            const row = r.varint()
            readPosition(r)
            // One notice a row (spec/SURFACE.md 5.15). Listened, bit 2 is on every notice (10.6
            // field 5); lean, on none.
            if (rows.has(row)) fail(at, kind, `row ${row} has two notices in one item`)
            rows.add(row)
            if (((flags & BEFORE) !== 0) !== listened) fail(at, kind, `row ${row}'s notice with flags ${flags} in a ${listened ? 'listened' : 'lean'} item`)
            if (listened && (flags & (SAME | GONE)) === 0) readValue(r)
            if ((flags & BEFORE) !== 0) {
              if (r.done()) fail(at, kind, `row ${row}'s bytes before cut short`)
              if (r.b[r.at] === 0) r.u8()
              else readValue(r)
            }
          }
          items.push({ kind, group: g, listened, size: len })
          continue
        }
        case AGAIN: {
          const g = group(r)
          if (r.done()) fail(at, kind, 'no row')
          let last = -1
          while (!r.done()) {
            const row = r.varint()
            if (row <= last) fail(at, kind, `row ${row} after row ${last}: not each once in rising order`)
            last = row
            const here = r.u8()
            if (here === 1) {
              readPosition(r)
              readValue(r)
            } else if (here !== 0) fail(at, kind, `row ${row} with a flag of ${here}, not 1 or 0`)
          }
          items.push({ kind, group: g, size: len })
          continue
        }
        case ANSWERS: {
          const link = r.u32()
          const number = r.varint()
          const run = r.varint()
          if (run === 0 && link !== 0) fail(at, kind, `an own ask's answer on local link ${link}: there is local link 0 alone`)
          const verb = r.u8()
          if (verb !== ANSWER) fail(at, kind, `a message of verb ${verb}, not an ANSWER`)
          const flags = r.u8()
          const len = r.u32()
          if (len !== r.left()) fail(at, kind, `an ANSWER of ${len} bytes with ${r.left()} left in the item`)
          const said = readAnswer(flags, r.take(len))
          if (said.ask !== number) fail(at, kind, `ask ${number} with an ANSWER to ask ${said.ask}`)
          items.push({ kind, number, link, run, code: said.code, after: said.retryAfter })
          continue
        }
        case OPENED: {
          const number = r.varint()
          if (number === 0) fail(at, kind, 'resource number 0')
          const id = hex(readId16(r))
          const runs = r.varint()
          let next = 0
          for (let k = 0; k < runs; k++) {
            const first = r.u16()
            const len = r.varint()
            r.u16()
            const zero = r.u32()
            if (first !== next || len === 0 || first + len > 4096 || zero !== 0) fail(at, kind, `a slot run from ${first} of ${len}`)
            next = first + len
          }
          if (next !== 4096) fail(at, kind, `a layout that ends at slot ${next}`)
          r.varint()
          if (!r.done()) fail(at, kind, 'bytes after the row count')
          items.push({ kind, number, id })
          continue
        }
        case ENDED: {
          const number = r.varint()
          const end = readEnd(body.subarray(r.at))
          // The item's sub number and the END body's name one subscription (SHAPES 10.3 kind 11, 7.6).
          if (end.sub !== number) fail(at, kind, `sub ${number} with an END body for sub ${end.sub}`)
          items.push({ kind, number })
          continue
        }
        case FRESH: {
          const number = r.varint()
          if (number === 0) fail(at, kind, 'point 0')
          const state = r.u8()
          if (state > 1) fail(at, kind, `a state of ${state}, not 0 or 1`)
          if (!r.done()) fail(at, kind, 'bytes after the state')
          items.push({ kind, number, reached: state === 0 })
          continue
        }
        case WAITS: {
          const number = r.varint()
          if (number === 0) fail(at, kind, 'resource number 0')
          r.varint()
          if (!r.done()) fail(at, kind, 'bytes after the time')
          items.push({ kind, number })
          continue
        }
        case MORE:
          if (len !== 0) fail(at, kind, `a body of ${len} bytes`)
          if (!all.done()) fail(at, kind, 'an item after it')
          if (items.length === 0) fail(at, kind, 'alone in its take')
          items.push({ kind })
          continue
        default:
          fail(at, kind, 'a kind the world does not give')
      }
    } catch (e) {
      if (e instanceof Error && e.message.startsWith('a take\'s item')) throw e
      fail(at, kind, `its body does not read (${e instanceof Error ? e.message : String(e)})`)
    }
  }
  return items
}

/** One run's hand-in as call 1 carried it: its call's link and ask, and its changes' numbers. */
export interface HandEntry { link: number, ask: number, numbers: number[] }

/**
 * Call 1's entries, read strictly: each a local link, a verb, flags, a length and that many
 * bytes. An own ask is a whole ASK message's verb and body; a run's hand-in (verb 0, flags 0) is
 * SHAPES 10.2's bytes: the group, the link and ask, the outcome with its code and value, then
 * the changes, each numbered above the one before, and nothing after. The notes (verb 255, flags
 * 0) come once at most, last, and are counted.
 */
export const readHandIn = (buf: Uint8Array): { own: number, hands: HandEntry[], notes: number } => {
  const r = new Reader(buf)
  let own = 0, notes = 0
  const hands: HandEntry[] = []
  while (!r.done()) {
    r.u32()
    const verb = r.u8()
    const flags = r.u8()
    const body = r.take(r.u32())
    if (verb === ASK) {
      readAsk(flags, body)
      own++
      continue
    }
    if (verb === NOTES && flags === 0) {
      notes = readNotes(body).length
      if (!r.done()) throw new Error('call 1: an entry after the notes')
      continue
    }
    if (verb !== 0 || flags !== 0) throw new Error(`call 1: an entry of verb ${verb}, flags ${flags}`)
    const h = new Reader(body)
    h.take(18)
    const link = h.u32()
    const ask = h.varint()
    const outcome = h.u8()
    if (outcome === 1) readValue(h)
    else if (outcome === 2) { h.u8(); readValue(h) } else if (outcome !== 0) throw new Error(`call 1: a hand-in of outcome ${outcome}`)
    const count = h.varint()
    const numbers: number[] = []
    for (let k = 0; k < count; k++) {
      const n = h.varint()
      if (n <= (numbers[numbers.length - 1] ?? 0)) throw new Error(`call 1: a hand-in's change numbered ${n}`)
      numbers.push(n)
      readAskWrite(h)
    }
    if (!h.done()) throw new Error('call 1: bytes after a hand-in\'s last change')
    hands.push({ link, ask, numbers })
  }
  return { own, hands, notes }
}

// A strict reader of a take's items (SHAPES 10.3; server/DESIGN.md 2.5, "Call 2, a take", 2.1,
// as built at S4b, and 2.10, as built at S5): the world's own, which the `turn` and `open`
// monitors read every take with, beside the product's server/items.ts, so the draft bytes have
// two readers. It reads each notice too, which the product passes over while nothing listens.
// Each item is a `u8` kind, a `u32` length and a body that is exactly that long, and the take
// ends at its last item. Slice 1a's world gives six kinds:
//
//   1  a local reader's batch: its sub number, the group (16-byte id, u16), then one batch (5.3)
//   3  leadership: the group, a u8 1 gained or 0 lost, then the term
//   7  notices: the group, then notices to the item's end, each fields 1 to 3 of 10.6: nothing
//      listens in S4, so no bytes follow, and flag bits 2, 4, 6 and 7 are clear
//   9  an answer to an own ask (since S5a): local link 0, the ask number, then one whole ANSWER
//      message to the item's end, read strictly, whose ask number is the item's
//   10 opened: the resource number, its id, its layout as slot runs (7.5's field 12 form), its
//      row count
//   11 a local reader's end: its sub number, then an END body (7.6)
//
// Anything else is refused, naming the item and what failed, so the runner fails the seed.
import { Reader } from '../client/src/codec/num.ts'
import { readId16 } from '../client/src/codec/cursor.ts'
import { readPosition } from '../client/src/codec/version.ts'
import { readBatch } from '../client/src/codec/batch.ts'
import { readEnd } from '../client/src/codec/flow.ts'
import { readAnswer } from '../client/src/codec/answer.ts'
import { ANSWER } from '../client/src/codec/frame.ts'

export const BATCH = 1, LEADERSHIP = 3, NOTICES = 7, ANSWERS = 9, OPENED = 10, ENDED = 11

/** What a take held, for the runner: each item's kind, and what it named. */
export interface Item {
  kind: number
  /** Kinds 1 and 11: the sub number. Kind 9: the ask number. Kind 10: the resource number. */
  number?: number
  /** Kinds 1, 3 and 7: the group's resource id, as hex, and its number. */
  group?: { id: string, group: number }
  /** Kind 10: the resource id, as hex. */
  id?: string
}

const hex = (b: Uint8Array): string => Array.from(b, (x) => x.toString(16).padStart(2, '0')).join('')

const fail = (at: number, kind: number, why: string): never => {
  throw new Error(`a take's item at byte ${at}, kind ${kind}: ${why}`)
}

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
          while (!r.done()) {
            const flags = r.u8()
            // Bits 0 and 1: the change type, 0 to 2. Bits 3 and 5 may be set; 2 and 4 only when
            // something listens, which nothing does in S4; 6 and 7 name nothing.
            if ((flags & 3) === 3 || (flags & 0b1101_0100) !== 0) fail(at, kind, `a notice's flags ${flags}`)
            r.varint()
            readPosition(r)
          }
          items.push({ kind, group: g })
          continue
        }
        case ANSWERS: {
          const link = r.u32()
          if (link !== 0) fail(at, kind, `local link ${link}: slice 1 has local link 0 alone`)
          const number = r.varint()
          const verb = r.u8()
          if (verb !== ANSWER) fail(at, kind, `a message of verb ${verb}, not an ANSWER`)
          const flags = r.u8()
          const len = r.u32()
          if (len !== r.left()) fail(at, kind, `an ANSWER of ${len} bytes with ${r.left()} left in the item`)
          const said = readAnswer(flags, r.take(len))
          if (said.ask !== number) fail(at, kind, `ask ${number} with an ANSWER to ask ${said.ask}`)
          items.push({ kind, number })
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
        default:
          fail(at, kind, 'a kind slice 1a\'s world does not give')
      }
    } catch (e) {
      if (e instanceof Error && e.message.startsWith('a take\'s item')) throw e
      fail(at, kind, `its body does not read (${e instanceof Error ? e.message : String(e)})`)
    }
  }
  return items
}

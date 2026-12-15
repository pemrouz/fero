// R2's `Local` over call 6 (server/derive/DESIGN.md 2.4; R4a's picks in its 6.4, pick 4): a
// deriver's reads of its marks on the target and of its rows in `#groups`, from this server's
// copies, and the wait for the next take.
//
//   marks(h)      form 5 on the target: per stream, the output slot u16, the stream u64 and the
//                 applied mark varint, to the end of the bytes; as they stand at the call
//   row(p, row)   form 1 on `#groups`, key [p, row]: u8 1, the row number varint, the version
//                 and the value; or u8 0; as of the last take
//   rows(p)       form 3 on `#groups` over partition p: per row u8 1, its key as a row-key list,
//                 the row number varint, the version and the value; then u8 0 and the cursor to
//                 go on from, 0 once done
//   taken()       the end of the next turn whose takes gave bytes
//   fresh()       a fresh point of the target (call 9, `Main.point`; R5's pick 4)
//
// Each read goes into a room of 1 MiB, the main thread's take room (a dial). Node gives 0 for a
// read past its room. Forms 1 and 3 always give a byte or more, so 0 there is a room too small;
// form 5 gives nothing for a name with no marks, so a read past the room cannot be told apart
// from none (7.2 item 7).
import { type Main, TAKE_ROOM } from '../main.ts'
import { line } from '../line.ts'
import { Reader, Writer } from '../../client/src/codec/num.ts'
import { readValue } from '../../client/src/codec/value.ts'
import { readPosition } from '../../client/src/codec/version.ts'
import { putSteps, readSteps } from '../../client/src/codec/change.ts'
import { type GroupRow, type Local, type MarkAt } from './marks.ts'

/** Reads call 6's form 5 bytes: each of a name part's streams at an output slot, with its mark. */
export const readMarks = (b: Uint8Array): MarkAt[] => {
  const r = new Reader(b)
  const out: MarkAt[] = []
  while (!r.done()) {
    const slot = r.u16()
    const stream = r.u64()
    const mark = r.varintBig()
    out.push({ slot, stream, mark })
  }
  return out
}

/** One row as form 1 gives it, after its 1: the row number, the version and the value. */
const rowAt = (r: Reader): GroupRow => {
  r.varint()
  const version = readPosition(r)
  return { version, value: readValue(r) }
}

/** Reads call 6's form 1 bytes for one key: its row, or null for none. */
export const readOne = (b: Uint8Array): GroupRow | null => {
  const r = new Reader(b)
  const has = r.u8()
  if (has !== 0 && has !== 1) throw new Error(`fero: a read by key that gave ${has} for a row`)
  const row = has === 1 ? rowAt(r) : null
  if (!r.done()) throw new Error('fero: a read by key that gave more than one row')
  return row
}

/** Reads one pass of call 6's form 3: its rows, each key and row, and the cursor to go on from. */
export const readPass = (b: Uint8Array): { rows: { key: unknown[], row: GroupRow }[], cursor: number } => {
  const r = new Reader(b)
  const rows: { key: unknown[], row: GroupRow }[] = []
  for (let more = r.u8(); more !== 0; more = r.u8()) {
    if (more !== 1) throw new Error(`fero: a pass that gave ${more} before a row`)
    const key = readSteps(r)
    rows.push({ key, row: rowAt(r) })
  }
  const cursor = r.varint()
  if (!r.done()) throw new Error('fero: a pass that gave more after its cursor')
  return { rows, cursor }
}

/** R2's reads over this server's copies of `target` and `#groups`. */
export const localOf = (m: Main, target: string, groups: string): Local => {
  const buf = new Uint8Array(TAKE_ROOM)
  const numberOf = (name: string): number => {
    const n = m.number(name)
    if (n === undefined) throw new Error(`fero: a read of ${name}, which is not open`)
    return n
  }
  return {
    marks: (h) => {
      const n = line().read(numberOf(target), { form: 'marks', name: Number(h) }, buf)
      return readMarks(buf.subarray(0, n))
    },
    row: (p, row) => {
      const w = new Writer(32)
      putSteps(w, [p, row])
      const n = line().read(numberOf(groups), { form: 'key', keys: [w.copy()] }, buf)
      if (n === 0) throw new Error(`fero: a read of ${groups} by key past its room of ${buf.length} bytes`)
      return readOne(buf.subarray(0, n))
    },
    rows: (p) => {
      const out: (readonly [string, unknown])[] = []
      const w = new Writer(32)
      putSteps(w, [p])
      const part = w.copy()
      let cursor = 0
      do {
        const n = line().read(numberOf(groups), { form: 'pass', cursor, partition: part }, buf)
        if (n === 0) throw new Error(`fero: a pass of ${groups} past its room of ${buf.length} bytes`)
        const got = readPass(buf.subarray(0, n))
        for (const { key, row } of got.rows) {
          if (key.length !== 2 || key[0] !== p || typeof key[1] !== 'string') throw new Error(`fero: a pass of ${groups} partition ${p} gave the key ${JSON.stringify(key)}`)
          out.push([key[1], row.value])
        }
        cursor = got.cursor
      } while (cursor !== 0)
      return out
    },
    taken: () => m.nextTake(),
    fresh: () => m.point(target),
  }
}

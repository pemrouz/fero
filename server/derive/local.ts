// `Local` over call 6 and call 9 (server/derive/DESIGN.md 2.4): a deriver's reads of its marks
// on the target, from this server's copies.
//
// Call 6's form 5 gives, per stream of a name part, the output slot u16, the stream u64 and the
// applied mark varint, to the end of the bytes. It goes into a room of 1 MiB, the main thread's
// take room (a dial). Node gives 0 for a read past its room, and form 5 gives nothing for a name
// with no marks, so the two cannot be told apart. The done marks of one name are at most one a
// source slot, 4,096, which always fit.
import { type Main, TAKE_ROOM } from '../main.ts'
import { line } from '../line.ts'
import { Reader } from '../../client/src/codec/num.ts'
import { type Local, type MarkAt } from './marks.ts'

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

/** The reads over this server's copies of `target`. */
export const localOf = (m: Main, target: string): Local => {
  const buf = new Uint8Array(TAKE_ROOM)
  return {
    marks: (h) => {
      const number = m.number(target)
      if (number === undefined) throw new Error(`fero: a read of ${target}, which is not open`)
      return readMarks(buf.subarray(0, line().read(number, { form: 'marks', name: Number(h) }, buf)))
    },
    point: () => m.point(target),
  }
}

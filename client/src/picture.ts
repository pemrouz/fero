// A picture as its parts come (client DESIGN 2.8, "A picture"): its rows so far, and a row cut
// across parts, joined from its pieces (2.10, "The reader's half of a cut row"). A part out of
// order is a link fault. Where the rows go is its selection's (reads.ts).
import { type Step } from './codec/change.ts'
import { type Row, type Snap } from './codec/flow.ts'
import { Reader, Refused } from './codec/num.ts'
import { readValue } from './codec/value.ts'
import { type Parts } from './codec/version.ts'
import { LinkFault } from './link.ts'

/**
 * A row cut across parts (SHAPES question 27): its key and version, its whole length, and its
 * bytes so far, `n` of them, in a buffer that grows with them.
 */
interface Cut { readonly key: Step[], readonly version: Parts, readonly whole: number, bytes: Uint8Array, n: number }

/**
 * What a cut row's buffer starts at, at most: the buffer grows with the pieces, doubling, to its
 * whole length at most, so a head of a few bytes cannot make the client hold 64 MiB at once.
 */
const CUT_START = 1 << 16

/** A cut row's buffer, with room for `n` bytes: the same one, or one twice as big, to the whole length at most. */
const room = (c: Cut, n: number): Uint8Array => {
  if (n <= c.bytes.length) return c.bytes
  const b = new Uint8Array(Math.min(c.whole, Math.max(n, c.bytes.length * 2)))
  b.set(c.bytes.subarray(0, c.n))
  return b
}

/** What a row read takes beside its own bytes, about. */
const ROW = 200

/** One picture on its way in. */
export class Picture {
  #rows: Row[] = []
  /** What its parts so far take here, about, in bytes. */
  weighs = 0
  /** The row being joined, from the head that began it. */
  #cut: Cut | null = null

  /** The rows here. */
  get size(): number { return this.#rows.length }

  /** Takes the next part, of `bytes`. */
  take(snap: Snap, bytes: number): void {
    this.weighs += bytes + snap.rows.length * ROW
    const joined = this.#join(snap)
    if (joined !== null) this.#rows.push(joined)
    for (const r of snap.rows) this.#rows.push(r)
    if (snap.head !== null) {
      const h = snap.head
      const bytes = new Uint8Array(Math.min(h.whole, Math.max(h.piece.length, CUT_START)))
      bytes.set(h.piece)
      this.#cut = { key: h.key, version: h.version, whole: h.whole, bytes, n: h.piece.length }
    }
  }

  /** Gives the rows so far, whole ones only, and lets them go. */
  rows(): Row[] {
    const rows = this.#rows
    this.#rows = []
    return rows
  }

  /**
   * The row a part's leading piece completes, or null. The checks across parts that `wire`
   * leaves to the reader close the link: a piece with no row cut before it, a cut with no piece
   * after it, a middle piece that brings its row to its whole length or past it, and a last
   * piece that does not bring it there exactly. The joined bytes are read as a whole row's are:
   * exactly one value, a must-understand item as in any row.
   */
  #join(snap: Snap): Row | null {
    const c = this.#cut
    if (snap.piece === null) {
      if (c !== null) throw new LinkFault('a picture\'s row cut with no piece after it')
      return null
    }
    if (c === null) throw new LinkFault('a picture\'s piece with no row cut before it')
    // A piece alone, flagged cut with no row begun in its part: the row goes on past it.
    const middle = snap.cut && snap.head === null
    const n = c.n + snap.piece.length
    if (middle && n >= c.whole) throw new LinkFault('a picture\'s middle piece that brings its row to its whole length')
    if (!middle && n !== c.whole) throw new LinkFault(`a picture's last piece that brings its row to ${n} of ${c.whole} bytes`)
    c.bytes = room(c, n)
    c.bytes.set(snap.piece, c.n)
    c.n = n
    if (middle) return null
    this.#cut = null
    const r = new Reader(c.bytes)
    const value = readValue(r)
    if (!r.done()) throw new Refused('Trailing', 'a cut row\'s bytes past its value')
    return { key: c.key, version: c.version, value }
  }
}

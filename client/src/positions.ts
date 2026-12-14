// Positions (client DESIGN 2.8; 2.14 picks 11 and 13): a place in one slot's order, its epoch
// then its sequence (SHAPES 3.1).
//
// `Positions` is a process's highest position per slot of one resource, from any frame or
// answer: a picture's place, a `DELTA`'s slots touched, an `END`'s earliest place, a write's
// version and a refusal's current one. A one-time read carries its slot's as its floor
// (`positions.2`), so no copy behind what this process saw answers it.
//
// `Places` is a selection's cursor: one position per slot it covers, all 4,096 for a whole
// resource, one for a partition. Each commit object keeps a copy of it, for its cursor, so it
// is kept in 64 pieces of 64 slots, and a copy shares the pieces until a slot in one moves.
import { rule } from './rule.ts'
import { Writer } from './codec/num.ts'
import { SLOTS } from './codec/slot.ts'
import { type Parts } from './codec/version.ts'
import { type SlotAt, putCursor } from './codec/cursor.ts'

/** Whether `a` is past `b`: a later epoch, or the same epoch and a higher sequence. */
export const past = (a: Parts, b: Parts): boolean => a.epoch > b.epoch || (a.epoch === b.epoch && a.seq > b.seq)

/** Whether `a` is at or past `b`. */
export const atOrPast = (a: Parts, b: Parts): boolean => !past(b, a)

/** A process's highest position per slot of one resource (`positions.2`). */
export class Positions {
  readonly #at = new Map<number, Parts>()

  /** Takes a position seen in a frame or an answer. */
  see(slot: number, p: Parts): void {
    const had = this.#at.get(slot)
    if (had === undefined || past(p, had)) this.#at.set(slot, { epoch: p.epoch, seq: p.seq })
  }

  /** Takes each slot's position of a place. */
  seeAll(slots: readonly SlotAt[]): void {
    for (const s of slots) this.see(s.slot, s.at)
  }

  /** The highest position seen in `slot`, if any. */
  at(slot: number): Parts | undefined { return this.#at.get(slot) }

  /** Whether a selection's places are at or past every position seen, slot by slot (M-mono). */
  reached(places: Places): boolean {
    for (const [slot, p] of this.#at) {
      const at = places.get(slot)
      if (at === null || past(p, at)) return false
    }
    return true
  }

  /** Each slot where a selection's place is behind the position seen, or has none. */
  behind(places: Places): number[] {
    const out: number[] = []
    for (const [slot, p] of this.#at) {
      const at = places.get(slot)
      if (at === null || past(p, at)) out.push(slot)
    }
    return out
  }

  /** A one-time read's cursor: its slot at the highest position seen, its floor; empty when none was seen. */
  floor(slot: number): SlotAt[] {
    const p = this.#at.get(slot)
    // Off, a one-time read carries no floor.
    return rule('positions.2', () => (p === undefined ? [] : [{ slot, at: { epoch: p.epoch, seq: p.seq } }]), [])
  }
}

const PIECE = 64
const PIECES = SLOTS / PIECE
/** A piece no slot of which has a place: shared by every Places until one is set. */
const NONE = new Float64Array(PIECE * 2).fill(Number.NaN)

/** A copy of a selection's places, as a commit keeps it. */
export type PlacesCopy = readonly Float64Array[]

/** A selection's cursor: per slot, its epoch and sequence, or none. */
export class Places {
  #pieces: Float64Array[] = new Array<Float64Array>(PIECES).fill(NONE)
  /** Whether each piece is shared with a copy, or is NONE: a set copies it first. */
  #shared: boolean[] = new Array<boolean>(PIECES).fill(true)
  /** How many slots have a place. */
  count = 0

  /** The place of `slot`, or null. */
  get(slot: number): Parts | null {
    const p = this.#pieces[slot >> 6] as Float64Array
    const i = (slot & (PIECE - 1)) * 2
    const epoch = p[i] as number
    return Number.isNaN(epoch) ? null : { epoch, seq: p[i + 1] as number }
  }

  /** Sets the place of `slot`. */
  set(slot: number, at: Parts): void {
    const n = slot >> 6
    if (this.#shared[n]) {
      this.#pieces[n] = (this.#pieces[n] as Float64Array).slice()
      this.#shared[n] = false
    }
    const p = this.#pieces[n] as Float64Array
    const i = (slot & (PIECE - 1)) * 2
    if (Number.isNaN(p[i] as number)) this.count++
    p[i] = at.epoch
    p[i + 1] = at.seq
  }

  /** A copy that later sets do not change. */
  copy(): PlacesCopy {
    this.#shared.fill(true)
    return this.#pieces.slice()
  }

  /** Every slot with a place, rising. */
  slots(): SlotAt[] { return slotsOf(this.#pieces) }
}

/** Every slot with a place in a copy, rising. */
export const slotsOf = (pieces: PlacesCopy): SlotAt[] => {
  const out: SlotAt[] = []
  for (let n = 0; n < PIECES; n++) {
    const p = pieces[n] as Float64Array
    if (p === NONE) continue
    for (let j = 0; j < PIECE; j++) {
      const epoch = p[j * 2] as number
      if (!Number.isNaN(epoch)) out.push({ slot: n * PIECE + j, at: { epoch, seq: p[j * 2 + 1] as number } })
    }
  }
  return out
}

const B64 = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_'
const B64_CODES = Uint8Array.from(B64, (c) => c.charCodeAt(0))
const ascii = new TextDecoder()

/**
 * Bytes as base64url, with no padding. The letters go into a byte array that is read as text
 * once: a whole link's cursor is some 16 KB, and a string built a letter at a time costs several
 * times as much, most of it when the string is first read.
 */
export const base64url = (b: Uint8Array): string => {
  const n = b.length
  const out = new Uint8Array(Math.ceil((n * 4) / 3))
  let o = 0
  let i = 0
  for (; i + 2 < n; i += 3) {
    const x = ((b[i] as number) << 16) | ((b[i + 1] as number) << 8) | (b[i + 2] as number)
    out[o++] = B64_CODES[x >> 18] as number
    out[o++] = B64_CODES[(x >> 12) & 63] as number
    out[o++] = B64_CODES[(x >> 6) & 63] as number
    out[o++] = B64_CODES[x & 63] as number
  }
  const left = n - i
  if (left > 0) {
    const x = ((b[i] as number) << 16) | ((left > 1 ? (b[i + 1] as number) : 0) << 8)
    out[o++] = B64_CODES[x >> 18] as number
    out[o++] = B64_CODES[(x >> 12) & 63] as number
    if (left > 1) out[o++] = B64_CODES[(x >> 6) & 63] as number
  }
  return ascii.decode(out)
}

/** A cursor's text (SHAPES 3.3, as API 3.10 gives it): its bytes in base64url. */
export const cursorText = (resource: Uint8Array, incarnation: number, slots: readonly SlotAt[]): string => {
  const w = new Writer(64)
  putCursor(w, { resource, incarnation, slots: slots.slice() })
  return base64url(w.bytes())
}

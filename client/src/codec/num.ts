// Whole numbers in bytes (SHAPES 1), the strict reader and the growing writer: the base of
// the client's own codec (client DESIGN 3.3). It is the twin of `wire`'s num.rs, byte for
// byte, and its golden files are the oracle (client DESIGN 3.3).
//
// - u8, u16, u32, u64: least significant byte first. A u64 is a bigint here, since a
//   JavaScript number is exact only below 2^53 (a stream id is 8 bytes, never a number).
// - varint: a whole number below 2^64, seven bits a byte, low bits first, the top bit of
//   each byte saying more follow. Only the shortest form is legal.
// - int: a signed number as a varint through zigzag (0, -1, 1, -2, ... become 0, 1, 2, 3).
//
// A read never reads past the end. It throws a Refused that names what was wrong, with the
// same names as wire's, and leaves the reader where it was. Three names are the client's own:
// UnsafeNumber, a whole number read as a JavaScript number that is 2^53 or more, which such a
// number cannot hold exactly; Unencodable, a JavaScript value with no form in bytes
// (value.ts); and BadVersionText (version.ts).

/** Why bytes were refused: wire's names (crates/wire/src/lib.rs), and the client's own three. */
export type Why =
  | 'PastEnd' | 'LongVarint' | 'BigVarint' | 'NotUtf8' | 'EpochTooBig' | 'SeqTooBig' | 'NumberTooBig'
  | 'BadTag' | 'IntAsFloat' | 'OtherNan' | 'IntTooBig' | 'DuplicateKey' | 'TooDeep' | 'Trailing'
  | 'BadStep' | 'StepTooBig' | 'EmptyKey' | 'MustUnderstand' | 'BadKind' | 'BadMark' | 'EmptyFlags' | 'BadSlot'
  | 'BadOutcome' | 'BadLength' | 'BadCrc' | 'BadEntryKind' | 'BadGuard'
  | 'BadMagic' | 'NotZero' | 'TooBig' | 'BadVerb' | 'VerbNotYet' | 'BadFlags' | 'BadCode' | 'BadCursor'
  | 'BadCount' | 'BadLayout' | 'BadOp' | 'BadRoom' | 'BadTtl' | 'BadList'
  | 'UnsafeNumber' | 'Unencodable' | 'BadVersionText'

/** Bytes, or a value to write, that the codec refuses, by name. */
export class Refused extends Error {
  readonly why: Why
  constructor(why: Why, detail?: string) {
    super(detail === undefined ? `refused: ${why}` : `refused: ${why}: ${detail}`)
    this.name = 'Refused'
    this.why = why
  }
}

/** 2^53: the first whole number a JavaScript number does not hold exactly with its neighbours. */
export const SAFE_END = 2 ** 53

/** `bytes` as text, two lower-case hex digits each. */
export const hexOf = (bytes: Uint8Array): string => Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('')

/** Whether `a` and `b` hold the same bytes. */
export const sameBytes = (a: Uint8Array, b: Uint8Array): boolean => a.length === b.length && a.every((x, k) => x === b[k])

/**
 * Checks `v`, a whole number a writer keeps as a JavaScript number, before it is written:
 * Unencodable if it is not a whole number from 0. Gives true when it is 2^53 or more, so the
 * writer refuses UnsafeNumber once its other checks pass, as the read does.
 */
export const isWide = (v: unknown, what: string): boolean => {
  if (!(typeof v === 'number' && Number.isInteger(v) && v >= 0)) throw new Refused('Unencodable', `a ${what} of ${String(v)}`)
  return v >= SAFE_END
}

/** Checks `v` is a whole number from 0 to `max`, a u8's or a u16's: Unencodable if not. */
export const checkUint = (v: unknown, max: number, what: string): number => {
  if (!(typeof v === 'number' && Number.isInteger(v) && v >= 0 && v <= max)) throw new Refused('Unencodable', `a ${what} of ${String(v)}`)
  return v
}

/** Checks `v` is a list to write: Unencodable if not, never a TypeError or a string's letters. */
export const checkList = (v: unknown, what: string): void => {
  if (!Array.isArray(v)) throw new Refused('Unencodable', `${what} that are not a list`)
}

/** How many bytes `v`, a whole number from 0 below 2^53, takes as a varint. */
export const varintLen = (v: number): number => {
  if (v < 0x80) return 1
  if (v < 0x4000) return 2
  if (v < 0x200000) return 3
  if (v < 0x10000000) return 4
  let n = 4
  for (let x = Math.floor(v / 0x10000000); x > 0; x = Math.floor(x / 0x80)) n++
  return n
}

/** A strict reader: each read takes one field from the front of `b`, between `at` and `end`. */
export class Reader {
  readonly b: Uint8Array
  at: number
  readonly end: number

  constructor(b: Uint8Array, at = 0, end = b.length) {
    this.b = b
    this.at = at
    this.end = end
  }

  /** How many bytes are not read yet. */
  left(): number { return this.end - this.at }

  /** True once every byte is read. */
  done(): boolean { return this.at === this.end }

  /** The next `n` bytes, as a view of the same memory (no copy). */
  take(n: number): Uint8Array {
    if (!(n <= this.end - this.at)) throw new Refused('PastEnd')
    const v = this.b.subarray(this.at, this.at + n)
    this.at += n
    return v
  }

  u8(): number {
    if (this.at >= this.end) throw new Refused('PastEnd')
    return this.b[this.at++] as number
  }

  u16(): number {
    if (this.end - this.at < 2) throw new Refused('PastEnd')
    const b = this.b, i = this.at
    this.at = i + 2
    return (b[i] as number) | ((b[i + 1] as number) << 8)
  }

  u32(): number {
    if (this.end - this.at < 4) throw new Refused('PastEnd')
    const b = this.b, i = this.at
    this.at = i + 4
    return ((b[i] as number) | ((b[i + 1] as number) << 8) | ((b[i + 2] as number) << 16)) + (b[i + 3] as number) * 0x1000000
  }

  u64(): bigint {
    if (this.end - this.at < 8) throw new Refused('PastEnd')
    const lo = this.u32(), hi = this.u32()
    return (BigInt(hi) << 32n) | BigInt(lo)
  }

  /** A u64 as a number, or Infinity when it is 2^53 or more: for a bound its caller checks. */
  u64OrBig(): number {
    if (this.end - this.at < 8) throw new Refused('PastEnd')
    const lo = this.u32(), hi = this.u32()
    return hi >= 0x200000 ? Infinity : hi * 0x100000000 + lo
  }

  /**
   * Checks the varint at the front for its legal form and gives how many bytes it takes, or
   * throws: PastEnd when the bytes end inside it, BigVarint when it says 2^64 or more, and
   * LongVarint when a shorter form says the same number. Moves nothing.
   */
  private varintSpan(): number {
    const b = this.b
    for (let i = this.at, shift = 0; ; i++, shift += 7) {
      if (i >= this.end) throw new Refused('PastEnd')
      const x = b[i] as number
      // The tenth byte holds bit 63 only, and ends the number.
      if (shift === 63 && x > 1) throw new Refused('BigVarint')
      if (x < 0x80) {
        // A last byte of zero adds nothing: the form one byte shorter says the same number.
        if (x === 0 && shift > 0) throw new Refused('LongVarint')
        return i + 1 - this.at
      }
    }
  }

  /** A varint as a number. It refuses UnsafeNumber at 2^53 or more, after its form. */
  varint(): number {
    const { at } = this
    const first = at < this.end ? (this.b[at] as number) : 0x80
    if (first < 0x80) { this.at++; return first }
    const v = this.varintOrBig()
    if (v < SAFE_END) return v
    this.at = at
    throw new Refused('UnsafeNumber')
  }

  /** A varint as a number, or Infinity when it is 2^53 or more: for a bound its caller checks. */
  varintOrBig(): number {
    const b = this.b
    const first = this.at < this.end ? (b[this.at] as number) : 0x80
    if (first < 0x80) { this.at++; return first }
    const n = this.varintSpan()
    let v = 0
    for (let k = n - 1; k >= 0; k--) v = v * 128 + ((b[this.at + k] as number) & 0x7f)
    this.at += n
    return n > 8 || v >= SAFE_END ? Infinity : v
  }

  /** A varint as a bigint, exact to 2^64 - 1. */
  varintBig(): bigint {
    const n = this.varintSpan()
    let v = 0n
    for (let k = n - 1; k >= 0; k--) v = (v << 7n) | BigInt((this.b[this.at + k] as number) & 0x7f)
    this.at += n
    return v
  }

  /** An int: a varint through zigzag, as a number. It refuses UnsafeNumber past 2^53 in size. */
  int(): number {
    const z = this.varint()
    return z % 2 === 0 ? z / 2 : -(z + 1) / 2
  }
}

const EMPTY = new Uint8Array(0)

/** A growing buffer that fields are appended to. */
export class Writer {
  b: Uint8Array
  n = 0

  constructor(room = 256) { this.b = room > 0 ? new Uint8Array(room) : EMPTY }

  /** Makes room for `k` more bytes. */
  room(k: number): void {
    if (this.n + k <= this.b.length) return
    let size = Math.max(64, this.b.length * 2)
    while (size < this.n + k) size *= 2
    const next = new Uint8Array(size)
    next.set(this.b.subarray(0, this.n))
    this.b = next
  }

  /** The bytes written so far, as a view of the buffer. */
  bytes(): Uint8Array { return this.b.subarray(0, this.n) }

  /** The bytes written so far, copied out. */
  copy(): Uint8Array { return this.b.slice(0, this.n) }

  /** Forgets what was written, keeping the buffer. */
  clear(): void { this.n = 0 }

  u8(v: number): void {
    this.room(1)
    this.b[this.n++] = v
  }

  u16(v: number): void {
    this.room(2)
    const b = this.b, i = this.n
    b[i] = v & 0xff; b[i + 1] = (v >>> 8) & 0xff
    this.n = i + 2
  }

  u32(v: number): void {
    this.room(4)
    const b = this.b, i = this.n
    b[i] = v & 0xff; b[i + 1] = (v >>> 8) & 0xff; b[i + 2] = (v >>> 16) & 0xff; b[i + 3] = (v >>> 24) & 0xff
    this.n = i + 4
  }

  u64(v: bigint): void {
    this.u32(Number(v & 0xffffffffn))
    this.u32(Number((v >> 32n) & 0xffffffffn))
  }

  /** A u64 of a whole number from 0 below 2^53. */
  u64n(v: number): void {
    this.u32(v % 0x100000000)
    this.u32(Math.floor(v / 0x100000000))
  }

  /** A varint of a whole number from 0 below 2^53. */
  varint(v: number): void {
    this.room(8)
    const b = this.b
    let i = this.n
    if (v < 0x80000000) {
      while (v >= 0x80) { b[i++] = (v & 0x7f) | 0x80; v >>>= 7 }
      b[i++] = v
    } else {
      while (v >= 0x80) { b[i++] = (v % 128) | 0x80; v = Math.floor(v / 128) }
      b[i++] = v
    }
    this.n = i
  }

  /** A varint of a whole number below 2^64. */
  varintBig(v: bigint): void {
    this.room(10)
    const b = this.b
    let i = this.n
    while (v >= 0x80n) { b[i++] = Number(v & 0x7fn) | 0x80; v >>= 7n }
    b[i++] = Number(v)
    this.n = i
  }

  /**
   * A varint of a whole number from 0 below 2^53 at `i`, inside what is written, in exactly
   * varintLen(v) bytes the caller kept for it. It moves nothing and grows nothing.
   */
  varintAt(i: number, v: number): void {
    const b = this.b
    while (v >= 0x80) { b[i++] = (v % 128) | 0x80; v = Math.floor(v / 128) }
    b[i] = v
  }

  /** An int through zigzag, for a whole number whose size is below 2^52. */
  int(v: number): void { this.varint(v >= 0 ? v * 2 : -v * 2 - 1) }

  /** Bytes as they are, with no length. */
  raw(src: Uint8Array): void {
    this.room(src.length)
    this.b.set(src, this.n)
    this.n += src.length
  }
}

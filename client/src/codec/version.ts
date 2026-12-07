// A version (SHAPES 3.1, 3.2): a place in one slot's order, as a position in bytes (two
// varints, the epoch then the sequence), as a number below 2^63, and as text users read.
//
// The split is SHAPES 3.2's draft, question 7's: 16 bits of epoch above 47 of sequence. A
// position's two numbers must fit it, an epoch checked first, so no position is read that no
// version can say. The number is epoch × 2^47 + sequence: a JavaScript number holds it
// exactly only below epoch 64, so `versionNumber` refuses UnsafeNumber past that (the
// client page's 2.9; question 7).
//
// The text is a length character, then the number's base-32 digits with no leading zero, in
// Crockford's alphabet (0-9 and A-Z without I, L, O and U), most significant first; the
// length character is the count of digits as one digit of the same alphabet. So a shorter
// text is a smaller number and `<` on the text keeps the order (E-56: `38S9`). It is read
// strictly: one text for one version, and anything else is refused by name.
import { Reader, Writer, Refused } from './num.ts'

export const SEQ_BITS = 47
export const EPOCH_MAX = 0xffff
export const SEQ_MAX = 2 ** SEQ_BITS - 1

/** A version's two parts. */
export interface Parts { epoch: number, seq: number }

/** Checks a version's two parts against the split: an epoch first, then the sequence. */
export const checkParts = (epoch: number, seq: number): void => {
  if (!(epoch >= 0 && epoch <= EPOCH_MAX && Number.isInteger(epoch))) throw new Refused('EpochTooBig')
  if (!(seq >= 0 && seq <= SEQ_MAX && Number.isInteger(seq))) throw new Refused('SeqTooBig')
}

/** A position: the epoch, then the sequence, each a varint. */
export const putPosition = (w: Writer, epoch: number, seq: number): void => {
  checkParts(epoch, seq)
  w.varint(epoch)
  w.varint(seq)
}

/** A position, read strictly into `out`. */
export const readPosition = (r: Reader, out: Parts = { epoch: 0, seq: 0 }): Parts => {
  const at = r.at
  try {
    const epoch = r.varintOrBig()
    const seq = r.varintOrBig()
    checkParts(epoch, seq)
    out.epoch = epoch
    out.seq = seq
    return out
  } catch (e) {
    r.at = at
    throw e
  }
}

/** A version as a number, epoch × 2^47 + sequence, exact only below epoch 64. */
export const versionNumber = (epoch: number, seq: number): number => {
  checkParts(epoch, seq)
  if (epoch >= 64) throw new Refused('UnsafeNumber', 'a version past epoch 63 is not a number')
  return epoch * 2 ** SEQ_BITS + seq
}

/** A version number's two parts. */
export const partsOf = (v: number, out: Parts = { epoch: 0, seq: 0 }): Parts => {
  if (!(v >= 0 && v < 2 ** 53 && Number.isInteger(v))) throw new Refused('UnsafeNumber')
  out.epoch = Math.floor(v / 2 ** SEQ_BITS)
  out.seq = v - out.epoch * 2 ** SEQ_BITS
  return out
}

const ALPHABET = '0123456789ABCDEFGHJKMNPQRSTVWXYZ'
const DIGIT = new Int8Array(128).fill(-1)
for (let i = 0; i < 32; i++) DIGIT[ALPHABET.charCodeAt(i)] = i
/** Each digit's UTF-16 unit. */
const UNIT: number[] = Array.from(ALPHABET, (c) => c.charCodeAt(0))
const fromUnits = String.fromCharCode

const LOW_DIGITS = 9 // 45 bits, below 2^53
const LOW = 2 ** (5 * LOW_DIGITS)
const LOW_SPLIT = 2 ** 25 // the low nine digits as four over five

/** How many digits a whole number below 2^32 takes, at least one. */
const digitsOf = (x: number): number => (x === 0 ? 1 : Math.ceil((32 - Math.clz32(x)) / 5))

/** The digit of `x` that stands `at` places from its end. */
const d = (x: number, at: number): number => UNIT[(x >>> (5 * at)) & 31] as number

/** A text of five digits at most: its length digit, then the digits of `b`, below 2^25. */
const shortText = (b: number): string => {
  const n = digitsOf(b)
  switch (n) {
    case 1: return fromUnits(UNIT[1] as number, d(b, 0))
    case 2: return fromUnits(UNIT[2] as number, d(b, 1), d(b, 0))
    case 3: return fromUnits(UNIT[3] as number, d(b, 2), d(b, 1), d(b, 0))
    case 4: return fromUnits(UNIT[4] as number, d(b, 3), d(b, 2), d(b, 1), d(b, 0))
    default: return fromUnits(UNIT[5] as number, d(b, 4), d(b, 3), d(b, 2), d(b, 1), d(b, 0))
  }
}

/** A text of six to nine digits: its length digit, the digits of `a`, then five of `b`. */
const midText = (a: number, b: number): string => {
  switch (digitsOf(a)) {
    case 1: return fromUnits(UNIT[6] as number, d(a, 0), d(b, 4), d(b, 3), d(b, 2), d(b, 1), d(b, 0))
    case 2: return fromUnits(UNIT[7] as number, d(a, 1), d(a, 0), d(b, 4), d(b, 3), d(b, 2), d(b, 1), d(b, 0))
    case 3: return fromUnits(UNIT[8] as number, d(a, 2), d(a, 1), d(a, 0), d(b, 4), d(b, 3), d(b, 2), d(b, 1), d(b, 0))
    default: return fromUnits(UNIT[9] as number, d(a, 3), d(a, 2), d(a, 1), d(a, 0), d(b, 4), d(b, 3), d(b, 2), d(b, 1), d(b, 0))
  }
}

// The length digit and the digits above the low nine, made once for each value they take and
// kept in 256 places by that value's low bits: a slot's epoch changes seldom, and a client with
// a few groups meets a few epochs in turn, so their texts share them.
const HEAD_HIGH = new Int32Array(256).fill(-1)
const HEADS: string[] = new Array<string>(256).fill('')

/**
 * A version's text. The number is split into its low 45 bits, nine digits, and the 18 above
 * them. The nine are four over five, each run a whole number on 32 bits, made in one step from
 * their units: joining short strings cost the most (E-62's bench, client/bench/).
 */
export const versionText = (epoch: number, seq: number): string => {
  checkParts(epoch, seq)
  const high = epoch * 4 + Math.floor(seq / LOW)
  const low = seq % LOW
  const a = Math.floor(low / LOW_SPLIT) // the top four of the nine, 20 bits
  const b = low % LOW_SPLIT // the last five, 25 bits
  if (high === 0) return a === 0 ? shortText(b) : midText(a, b)
  const at = high & 255
  let head = HEADS[at] as string
  if (HEAD_HIGH[at] !== high) {
    let h = ''
    for (let x = high; x > 0; x >>>= 5) h = (ALPHABET[x & 31] as string) + h
    head = (ALPHABET[h.length + LOW_DIGITS] as string) + h
    HEAD_HIGH[at] = high
    HEADS[at] = head
  }
  return head + fromUnits(d(a, 3), d(a, 2), d(a, 1), d(a, 0), d(b, 4), d(b, 3), d(b, 2), d(b, 1), d(b, 0))
}

/**
 * A version's text, read strictly into `out`: BadVersionText for a text that is not one
 * version's one text, and NumberTooBig for a number of 2^63 or more.
 */
export const readVersionText = (t: string, out: Parts = { epoch: 0, seq: 0 }): Parts => {
  const n = t.length - 1
  const first = t.charCodeAt(0)
  if (!(n >= 1 && n <= 13 && first < 128 && DIGIT[first] === n)) throw new Refused('BadVersionText')
  let low = 0, high = 0
  for (let i = 1; i <= n; i++) {
    const c = t.charCodeAt(i)
    const d = c < 128 ? (DIGIT[c] as number) : -1
    if (d < 0 || (i === 1 && d === 0 && n > 1)) throw new Refused('BadVersionText')
    if (n - i < LOW_DIGITS) low = low * 32 + d
    else high = high * 32 + d
  }
  if (high >= 2 ** 18) throw new Refused('NumberTooBig')
  out.epoch = Math.floor(high / 4)
  out.seq = (high % 4) * LOW + low
  return out
}

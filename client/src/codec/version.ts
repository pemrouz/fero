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

const LOW_DIGITS = 9 // 45 bits, below 2^53
const LOW = 2 ** (5 * LOW_DIGITS)

/** A version's text. */
export const versionText = (epoch: number, seq: number): string => {
  checkParts(epoch, seq)
  // The 63-bit number as two parts: its low 45 bits, then the 18 above them.
  let low = seq % LOW
  let high = epoch * 4 + Math.floor(seq / LOW)
  let digits = ''
  if (high === 0) {
    do { digits = ALPHABET[low % 32] + digits; low = Math.floor(low / 32) } while (low > 0)
  } else {
    for (let i = 0; i < LOW_DIGITS; i++) { digits = ALPHABET[low % 32] + digits; low = Math.floor(low / 32) }
    while (high > 0) { digits = ALPHABET[high % 32] + digits; high = Math.floor(high / 32) }
  }
  return ALPHABET[digits.length] + digits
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

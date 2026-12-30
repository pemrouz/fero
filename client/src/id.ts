// A new id (spec/METHODS.md pick 12): 16 bytes, 48 bits of the time in milliseconds and then 80
// random ones. Its text is those bits in Crockford's base 32, the highest first, 26 letters and
// digits, so texts sort by the millisecond their ids were made in, and two of one millisecond in
// no order. The time and the bytes are world.ts's, so a seed makes the same ids twice (`world.2`).
import { now, randomBytes } from './world.ts'

/** A new id's 16 bytes. */
export const idBytes = (): Uint8Array => {
  const b = randomBytes(16)
  for (let i = 0, ms = now(); i < 6; i++) b[i] = ms / 256 ** (5 - i)
  return b
}

const LETTERS = '0123456789ABCDEFGHJKMNPQRSTVWXYZ'

/** An id's text: two zero bits and then its 128, five to a letter. */
export const idText = (id: Uint8Array): string => {
  let text = '', left = 0, bits = 2
  for (const b of id) {
    left = left << 8 | b
    for (bits += 8; bits >= 5;) text += LETTERS[left >>> (bits -= 5) & 31]
  }
  return text
}

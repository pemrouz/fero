// A partition's slot (SHAPES 2): FNV-1a 64 over the partition step's payload, with no tag
// and no length (a text's UTF-8, a number's varint), and its low 12 bits, for 4,096 slots.
// The client routes by it, so it must be the server's slot to the bit (route-smart.1).
//
// The low 12 bits of FNV-1a 64 depend only on the low bits of its state: a product's low k
// bits come from its factors' low k bits alone, and a XOR with a byte touches the low 8. So
// the hash runs on the state's low 32 bits with Math.imul and no bigint, and gives the same
// slot as the 64-bit hash (the test checks it against a bigint FNV on many keys).
import { Refused, SAFE_END } from './num.ts'

export const SLOTS = 4096
export const SLOT_MASK = SLOTS - 1

const START = 0x84222325 // the low 32 bits of 0xcbf29ce484222325
const PRIME = 0x1b3 // the low 32 bits of 0x100000001b3

const mix = (h: number, byte: number): number => Math.imul(h ^ byte, PRIME)

/** The slot of a payload's bytes. */
export const slotOfBytes = (b: Uint8Array, from = 0, to = b.length): number => {
  let h = START
  for (let i = from; i < to; i++) h = mix(h, b[i] as number)
  return h & SLOT_MASK
}

/** The slot of a text partition: FNV over its UTF-8, made as it goes. A lone surrogate is refused. */
export const slotOfText = (s: string): number => {
  let h = START
  for (let i = 0; i < s.length; i++) {
    let c = s.charCodeAt(i)
    if (c < 0x80) { h = mix(h, c); continue }
    if (c < 0x800) { h = mix(mix(h, 0xc0 | (c >> 6)), 0x80 | (c & 0x3f)); continue }
    if (c >= 0xd800 && c <= 0xdbff) {
      const d = s.charCodeAt(i + 1)
      if (!(d >= 0xdc00 && d <= 0xdfff)) throw new Refused('NotUtf8', 'a lone surrogate')
      c = 0x10000 + ((c - 0xd800) << 10) + (d - 0xdc00)
      i++
      h = mix(mix(mix(mix(h, 0xf0 | (c >> 18)), 0x80 | ((c >> 12) & 0x3f)), 0x80 | ((c >> 6) & 0x3f)), 0x80 | (c & 0x3f))
      continue
    }
    if (c >= 0xdc00 && c <= 0xdfff) throw new Refused('NotUtf8', 'a lone surrogate')
    h = mix(mix(mix(h, 0xe0 | (c >> 12)), 0x80 | ((c >> 6) & 0x3f)), 0x80 | (c & 0x3f))
  }
  return h & SLOT_MASK
}

/**
 * The slot of a number partition, a whole number from 0 below 2^53: FNV over its varint. Any
 * other number is no step, so it has no slot: BadStep, or StepTooBig at 2^53 or past it.
 */
export const slotOfNumber = (n: number): number => {
  if (!(typeof n === 'number' && Number.isInteger(n) && n >= 0)) throw new Refused('BadStep', `a step of ${n}`)
  if (n >= SAFE_END) throw new Refused('StepTooBig')
  let h = START
  while (n >= 0x80) { h = mix(h, (n % 128) | 0x80); n = Math.floor(n / 128) }
  return mix(h, n) & SLOT_MASK
}

/** The slot of a step: a text's or a number's. */
export const slotOfStep = (step: string | number): number => (typeof step === 'string' ? slotOfText(step) : slotOfNumber(step))

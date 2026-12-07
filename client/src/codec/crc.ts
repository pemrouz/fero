// CRC-32/IEEE (SHAPES 1, 5.3, 7.1): the reflected polynomial 0xedb88320, starting at all ones
// and ending with all bits flipped. Slice-by-8, as wire's crc.rs, its eight tables made once at
// load. The check value of "123456789" is 0xcbf43926. wire's `combine`, which joins two CRCs
// without reading the bytes again, serves a server's fan-out, so the client leaves it out
// (client DESIGN 3.3, C3's picks).

const T = new Int32Array(256 * 8)
for (let n = 0; n < 256; n++) {
  let c = n
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1
  T[n] = c
}
for (let n = 0; n < 256; n++) {
  let c = T[n] as number
  for (let t = 1; t < 8; t++) {
    c = (T[c & 0xff] as number) ^ (c >>> 8)
    T[t * 256 + n] = c
  }
}

/** The CRC of `b[from..to]`, as an unsigned number. */
export const crc32 = (b: Uint8Array, from = 0, to = b.length): number => crcUpdate(0, b, from, to)

/**
 * A CRC carried on over more bytes: given `crc`, the CRC of some bytes, the CRC of those bytes
 * then `b[from..to]`. A frame's checksum covers its header's first eight bytes and then its
 * messages (SHAPES 7.1 field 5), with the checksum's own four bytes between them left out.
 */
export const crcUpdate = (crc: number, b: Uint8Array, from = 0, to = b.length): number => {
  let c = ~crc
  let i = from
  for (; i + 8 <= to; i += 8) {
    const lo = c ^ ((b[i] as number) | ((b[i + 1] as number) << 8) | ((b[i + 2] as number) << 16) | ((b[i + 3] as number) << 24))
    c = (T[0x700 + (lo & 0xff)] as number) ^ (T[0x600 + ((lo >>> 8) & 0xff)] as number)
      ^ (T[0x500 + ((lo >>> 16) & 0xff)] as number) ^ (T[0x400 + (lo >>> 24)] as number)
      ^ (T[0x300 + (b[i + 4] as number)] as number) ^ (T[0x200 + (b[i + 5] as number)] as number)
      ^ (T[0x100 + (b[i + 6] as number)] as number) ^ (T[b[i + 7] as number] as number)
  }
  for (; i < to; i++) c = (T[(c ^ (b[i] as number)) & 0xff] as number) ^ (c >>> 8)
  return ~c >>> 0
}

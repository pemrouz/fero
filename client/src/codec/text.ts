// Runs of bytes and text (SHAPES 1): a varint length, then the bytes. Text is UTF-8, read
// strictly, and a leading U+FEFF is text, never dropped. The twin of wire's text.rs.
import { Reader, Writer, Refused } from './num.ts'

const strict = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true })

/** A run of bytes, as a view of the reader's memory. */
export const readBytes = (r: Reader): Uint8Array => {
  const at = r.at
  try {
    const n = r.varint()
    return r.take(n)
  } catch (e) {
    r.at = at
    if (e instanceof Refused && e.why === 'UnsafeNumber') throw new Refused('PastEnd')
    throw e
  }
}

/**
 * UTF-8 bytes as text, strictly: bytes that are not UTF-8 are refused NotUtf8. Up to 4 ASCII
 * bytes are put together here, which is quicker than the decoder; past that the decoder is
 * quicker, and its text is flat, where V8 keeps a text built by `+=` past 12 characters as a
 * chain of pieces (288 bytes kept for 20 characters, against 40).
 */
export const utf8 = (b: Uint8Array): string => {
  const n = b.length
  if (n <= 4) {
    let s = ''
    for (let i = 0; i < n; i++) {
      const c = b[i] as number
      if (c >= 0x80) return decode(b)
      s += String.fromCharCode(c)
    }
    return s
  }
  return decode(b)
}

const decode = (b: Uint8Array): string => {
  try {
    return strict.decode(b)
  } catch {
    throw new Refused('NotUtf8')
  }
}

/** A text. */
export const readText = (r: Reader): string => {
  const at = r.at
  const b = readBytes(r)
  try {
    return utf8(b)
  } catch (e) {
    r.at = at
    throw e
  }
}

/**
 * How many bytes `s` takes in UTF-8. A lone surrogate has no UTF-8 form, so it is refused
 * NotUtf8: it could not arrive unchanged.
 */
export const utf8Len = (s: string): number => {
  let n = s.length
  for (let i = 0; i < s.length; i++) {
    const c = s.charCodeAt(i)
    if (c < 0x80) continue
    if (c < 0x800) { n += 1; continue }
    if (c >= 0xd800 && c <= 0xdbff) {
      const d = s.charCodeAt(i + 1)
      if (!(d >= 0xdc00 && d <= 0xdfff)) throw new Refused('NotUtf8', 'a lone surrogate')
      n += 2
      i++
      continue
    }
    if (c >= 0xdc00 && c <= 0xdfff) throw new Refused('NotUtf8', 'a lone surrogate')
    n += 2
  }
  return n
}

/** Puts `s`'s UTF-8, `len` bytes as utf8Len gave, into the writer with no length. */
export const putUtf8 = (w: Writer, s: string, len: number): void => {
  w.room(len)
  const b = w.b
  let j = w.n
  for (let i = 0; i < s.length; i++) {
    let c = s.charCodeAt(i)
    if (c < 0x80) { b[j++] = c; continue }
    if (c < 0x800) { b[j++] = 0xc0 | (c >> 6); b[j++] = 0x80 | (c & 0x3f); continue }
    if (c >= 0xd800 && c <= 0xdbff) {
      c = 0x10000 + ((c - 0xd800) << 10) + (s.charCodeAt(++i) - 0xdc00)
      b[j++] = 0xf0 | (c >> 18); b[j++] = 0x80 | ((c >> 12) & 0x3f); b[j++] = 0x80 | ((c >> 6) & 0x3f); b[j++] = 0x80 | (c & 0x3f)
      continue
    }
    b[j++] = 0xe0 | (c >> 12); b[j++] = 0x80 | ((c >> 6) & 0x3f); b[j++] = 0x80 | (c & 0x3f)
  }
  w.n = j
}

/** A run of bytes: its length, then the bytes. */
export const putBytes = (w: Writer, b: Uint8Array): void => {
  w.varint(b.length)
  w.raw(b)
}

/** A text: its UTF-8 length, then its UTF-8. Anything but a string is refused Unencodable. */
export const putText = (w: Writer, s: string): void => {
  if (typeof s !== 'string') throw new Refused('Unencodable', `a text that is a ${typeof s}`)
  const len = utf8Len(s)
  w.varint(len)
  putUtf8(w, s, len)
}

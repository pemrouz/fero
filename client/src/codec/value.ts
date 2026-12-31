// A value (SHAPES 4): one tag byte, then what the tag says. The twin of wire's value.rs.
//
// | Tag | Name | Bytes after the tag |
// |---|---|---|
// | 1 | null | none |
// | 2 | undefined | none |
// | 3, 4 | false, true | none |
// | 5 | int | a varint through zigzag: a whole number of i32, never -0 |
// | 6 | float | 8 bytes, IEEE 754, least significant byte first: a NaN only as 0x7FF8000000000000 |
// | 7 | text | text |
// | 8 | object | a varint count, then each key as text and its value, in the order JavaScript gives the keys |
// | 9 | array | a varint count, then each value |
// | 10 | bytes | bytes |
//
// **Writing** a JavaScript value. Only what arrives unchanged has a form (API 7, 8): null,
// undefined, booleans, numbers, strings, a Uint8Array, and arrays and plain objects of these,
// at most 60 deep. A number is an int when it is a whole number of i32 other than -0; any other
// number is a float (tag 6), -0, the infinities and the numbers past i32 among them, and a NaN
// is put in its one form, 0x7FF8000000000000, whatever bits the engine holds it in (SHAPES 4).
// Anything else is refused Unencodable, by name and with what it was: a bigint, a symbol, a function,
// an object of another kind (a date, a map, a set, another typed array or a Buffer, a class's instance), an
// array with a hole, and a text with a lone surrogate (NotUtf8); but a write's answer goes as a plain
// object of its fields (`PLAIN`), so a method may give one back. An object is its own enumerable
// string keys, as Object.keys gives them, each value read once; as in JSON, a symbol key, a
// field that does not enumerate and an array's named fields are not part of a value, and are
// left out. A Proxy cannot be told apart from what it stands for here: the lens is refused where
// it is issued (client DESIGN 2.3). The API's `unencodable` (API 7, 8) is any refusal of this
// writer: Unencodable, TooDeep or NotUtf8.
//
// **Reading** is strict, one legal form, as wire's: tag 0, which is never a value (BadTag); a
// tag past the base set, 11 and up, whose body reads as bytes do (MustUnderstand: such a tag is
// followed by a varint length of its body so a reader could step over it, but every value tag
// must be understood, SHAPES 11.2 and 11.11, and this reader knows none; a length or body that
// does not read is refused as a bytes read refuses it); a
// float that holds a whole number of i32 other than -0, whose one form is tag 5's (IntAsFloat);
// a NaN in other bits than 0x7FF8000000000000 (OtherNan); an int past i32 (IntTooBig); an object that names a key twice
// (DuplicateKey: the first 16 keys at once, past 16 at the object's end, as wire finds them);
// more than 60 objects and arrays one inside another (TooDeep); and as every read does, a
// varint not in its shortest form, text that is not UTF-8 and bytes that end too soon. A key
// named `__proto__` comes back as the object's own field. Bytes come back as a copy, never a
// view of the frame.
import { Reader, Writer, Refused } from './num.ts'
import { readBytes, readText, putBytes, putText } from './text.ts'

export const NULL = 1
export const UNDEFINED = 2
export const FALSE = 3
export const TRUE = 4
export const INT = 5
export const FLOAT = 6
export const TEXT = 7
export const OBJECT = 8
export const ARRAY = 9
export const BYTES = 10
/** The first tag past the base set (SHAPES 11.2): a varint length of its body follows. */
export const PAST_BASE = 11

/** At most this many objects and arrays one inside another (SHAPES 1). */
export const DEPTH_MAX = 60

const INT_MIN = -(2 ** 31)
const INT_MAX = 2 ** 31 - 1
/** Past this many keys an object's keys are checked for a repeat at its end, as wire does. */
const FEW_KEYS = 16

/** The method of a class of fero's own that app code may give back, a write's answer: the plain object that goes in its place. */
export const PLAIN = Symbol('fero.plain')

/** What a value of another kind is, for a refusal's text, with no name a lint reads as a clock. */
const kindName = (v: object): string => Object.prototype.toString.call(v).slice(8, -1)

/** Whether a number is an int in bytes: a whole number of i32 other than -0. */
export const isInt = (n: number): boolean => Number.isInteger(n) && n >= INT_MIN && n <= INT_MAX && !(n === 0 && 1 / n < 0)

/** A NaN's one form's high word: 0x7FF8000000000000 is the quiet NaN, its sign clear, no payload. */
const NAN_HIGH = 0x7ff80000
/** The float's 8 bytes, read and written through one view. */
const F64 = new DataView(new ArrayBuffer(8))

/** Puts a float's 8 bytes, least significant first; a NaN in its one form, whatever bits it came in. */
const putFloat = (w: Writer, n: number): void => {
  if (Number.isNaN(n)) {
    w.u32(0)
    w.u32(NAN_HIGH)
    return
  }
  F64.setFloat64(0, n, true)
  w.u32(F64.getUint32(0, true))
  w.u32(F64.getUint32(4, true))
}

/**
 * A float's 8 bytes, read in their one legal form (SHAPES 4), as wire's `float_form` reads the
 * bits: a NaN only as 0x7FF8000000000000 (OtherNan), and no whole number of i32 but -0, whose
 * one form is tag 5's (IntAsFloat). The infinities, -0 and the subnormals are legal as they are.
 */
const readFloat = (r: Reader): number => {
  const lo = r.u32()
  const hi = r.u32()
  if ((hi & 0x7ff00000) === 0x7ff00000 && ((hi & 0xfffff) !== 0 || lo !== 0)) {
    if (hi === NAN_HIGH && lo === 0) return NaN
    throw new Refused('OtherNan')
  }
  F64.setUint32(0, lo, true)
  F64.setUint32(4, hi, true)
  const n = F64.getFloat64(0, true)
  if (isInt(n)) throw new Refused('IntAsFloat')
  return n
}

/** Puts a value, `around` objects and arrays deep. */
const put = (w: Writer, v: unknown, around: number): void => {
  switch (typeof v) {
    case 'string':
      w.u8(TEXT)
      putText(w, v)
      return
    case 'number':
      if (isInt(v)) {
        w.u8(INT)
        w.int(v)
      } else {
        w.u8(FLOAT)
        putFloat(w, v)
      }
      return
    case 'boolean':
      w.u8(v ? TRUE : FALSE)
      return
    case 'undefined':
      w.u8(UNDEFINED)
      return
    case 'object': {
      if (v === null) { w.u8(NULL); return }
      const proto: unknown = Object.getPrototypeOf(v)
      if (proto === Uint8Array.prototype) {
        w.u8(BYTES)
        putBytes(w, v as Uint8Array)
        return
      }
      if (proto === Array.prototype) {
        if (around >= DEPTH_MAX) throw new Refused('TooDeep')
        const a = v as unknown[]
        const n = a.length
        w.u8(ARRAY)
        w.varint(n)
        for (let i = 0; i < n; i++) {
          const item = a[i]
          if (item === undefined && !(i in a)) throw new Refused('Unencodable', `an array with a hole at ${i}`)
          put(w, item, around + 1)
        }
        return
      }
      if (proto === Object.prototype || proto === null) {
        if (around >= DEPTH_MAX) throw new Refused('TooDeep')
        const o = v as Record<string, unknown>
        const keys = Object.keys(o)
        w.u8(OBJECT)
        w.varint(keys.length)
        for (const k of keys) {
          putText(w, k)
          put(w, o[k], around + 1)
        }
        return
      }
      const plain = (v as { [PLAIN]?: () => unknown })[PLAIN]
      if (plain === undefined) throw new Refused('Unencodable', `a ${kindName(v)}`)
      put(w, plain.call(v), around)
      return
    }
    default:
      throw new Refused('Unencodable', `a ${typeof v}`)
  }
}

/** Puts a JavaScript value. A refusal leaves the writer as it was. */
export const putValue = (w: Writer, v: unknown): void => {
  const n = w.n
  try {
    put(w, v, 0)
  } catch (e) {
    w.n = n
    throw e
  }
}

/** Gets a value strictly, `around` objects and arrays deep. */
const get = (r: Reader, around: number): unknown => {
  const tag = r.u8()
  switch (tag) {
    case NULL: return null
    case UNDEFINED: return undefined
    case FALSE: return false
    case TRUE: return true
    case INT: {
      const z = r.varintOrBig()
      if (z > 0xffffffff) throw new Refused('IntTooBig')
      return z % 2 === 0 ? z / 2 : -(z + 1) / 2
    }
    case TEXT: return readText(r)
    case BYTES: return readBytes(r).slice()
    case OBJECT: {
      if (around >= DEPTH_MAX) throw new Refused('TooDeep')
      const count = r.varintOrBig()
      const o: Record<string, unknown> = {}
      const keys: string[] = []
      for (let i = 0; i < count; i++) {
        const k = readText(r)
        if (i < FEW_KEYS && keys.includes(k)) throw new Refused('DuplicateKey')
        keys.push(k)
        const v = get(r, around + 1)
        if (k === '__proto__') Object.defineProperty(o, k, { value: v, writable: true, enumerable: true, configurable: true })
        else o[k] = v
      }
      if (keys.length > FEW_KEYS && new Set(keys).size !== keys.length) throw new Refused('DuplicateKey')
      return o
    }
    case ARRAY: {
      if (around >= DEPTH_MAX) throw new Refused('TooDeep')
      const count = r.varintOrBig()
      const a: unknown[] = []
      for (let i = 0; i < count; i++) a.push(get(r, around + 1))
      return a
    }
    case FLOAT: return readFloat(r)
    default:
      if (tag < PAST_BASE) throw new Refused('BadTag')
      // Read as bytes are, so a body that does not fit is refused as bytes that end too soon.
      readBytes(r)
      throw new Refused('MustUnderstand', `value tag ${tag}`)
  }
}

/** A value, read strictly, as a JavaScript value. A refused read leaves the reader where it was. */
export const readValue = (r: Reader): unknown => {
  const at = r.at
  try {
    return get(r, 0)
  } catch (e) {
    r.at = at
    throw e
  }
}

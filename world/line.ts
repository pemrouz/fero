// The line over the WASM build, in bytes (server/DESIGN.md 2.6, its step S1). Each call's input
// becomes the bytes SHAPES 10.1 draws for it ("The calls' inputs in bytes"), which are also the
// body the tape records for it (SHAPES 10.4: kinds 8, 11 to 15 and 19), and goes to one step
// that takes a call in bytes: the WASM build's, once Node is in it (S3, S4).
//
// A call whose input cannot be written in 10.1's bytes is refused here, before it is an input,
// so the tape holds only calls its reader reads (spec/RECORDER.md 7.2 item 4). Keys and field
// paths come already as SHAPES 5.1's bytes; this side checks only that each names at least one
// step. Their full read is Rust's, before Node takes the call (R3).
import type { FieldList, Line, ReadQuery } from '../server/line.ts'

/** Each call's tape kind (SHAPES 11.10). Close shares open's: its first byte says which. */
export const KIND = { handIn: 8, take: 11, listen: 12, read: 13, open: 14, drainTape: 15, sub: 19 } as const

/**
 * One line call in bytes: its tape kind, its input in 10.1's bytes, and the caller's buffer it
 * may fill (take, drain, read). Gives the call's result.
 */
export type LineStep = (kind: number, input: Uint8Array, buf: Uint8Array | null) => number

/** The forms of a read (SHAPES 10.1 call 6). */
const FORM = { key: 1, number: 2, pass: 3, count: 4, marks: 5 } as const

/** SHAPES 7.2: the verbs a local subscription carries. */
const SUB = 0x30, END = 0x33

const refuse = (why: string): never => { throw new Error(`fero: a line call refused: ${why}`) }

/** Bytes written in order, as SHAPES 1 draws its fields. */
class Out {
  private b: number[] = []
  u8(n: number): this { this.b.push(n); return this }
  /** A little-endian u32. */
  u32(n: number): this {
    if (!Number.isInteger(n) || n < 0 || n > 0xffffffff) refuse(`${n} is no u32`)
    for (let k = 0; k < 4; k++) this.b.push((n >>> (8 * k)) & 0xff)
    return this
  }
  /** A little-endian u64, from a number below 2^53. */
  u64(n: number): this {
    if (!Number.isSafeInteger(n) || n < 0) refuse(`${n} is no u64 a JavaScript number holds`)
    for (let k = 0, v = n; k < 8; k++, v = Math.floor(v / 256)) this.b.push(v % 256)
    return this
  }
  /** A varint in its shortest form (SHAPES 1), from a number below 2^53. */
  varint(n: number): this {
    if (!Number.isSafeInteger(n) || n < 0) refuse(`${n} is no varint a JavaScript number holds`)
    while (n >= 0x80) { this.b.push((n % 0x80) | 0x80); n = Math.floor(n / 0x80) }
    this.b.push(n)
    return this
  }
  raw(bytes: Uint8Array): this { for (const x of bytes) this.b.push(x); return this }
  /** A text (SHAPES 1): its UTF-8 length, a varint, then its bytes. */
  text(s: string): this {
    const bytes = new TextEncoder().encode(s)
    // A lone surrogate has no UTF-8: the encoder would write U+FFFD in its place.
    if (new TextDecoder().decode(bytes) !== s) refuse('a name that is not well-formed text')
    return this.varint(bytes.length).raw(bytes)
  }
  done(): Uint8Array { return Uint8Array.from(this.b) }
}

/** A row key or a field path must name at least one step: its first byte, the count, is not 0. */
const steps = (what: string, list: Uint8Array): Uint8Array => {
  if (list.length === 0 || list[0] === 0) refuse(`a ${what} of no step`)
  return list
}

/** Call 2's and 5's input: the buffer's size. */
export const roomInput = (room: number): Uint8Array => new Out().varint(room).done()

/** Call 3's input: the link, 0, then one SUB or END message, whole by its length. */
export const subInput = (message: Uint8Array): Uint8Array => {
  const verb = message[0]
  if (verb !== SUB && verb !== END) refuse('a local subscription is a SUB or an END')
  const len = message.length >= 6 ? new DataView(message.buffer, message.byteOffset + 2, 4).getUint32(0, true) : -1
  if (len !== message.length - 6) refuse('a message not as long as its length says')
  return new Out().u32(0).raw(message).done()
}

/** Call 6's input. */
export const readInput = (res: number, q: ReadQuery, room: number): Uint8Array => {
  const out = new Out().varint(res).varint(room).u8(FORM[q.form])
  switch (q.form) {
    case 'key':
      out.varint(q.keys.length)
      for (const k of q.keys) out.raw(steps('row key', k))
      break
    case 'number':
      out.varint(q.numbers.length)
      for (const n of q.numbers) out.varint(n)
      break
    case 'pass':
      out.varint(q.cursor)
      if (q.partition === null) out.u8(0)
      else out.u8(1).raw(steps('partition key', q.partition))
      break
    case 'count':
      break
    case 'marks':
      if (!(q.name >= 0 && q.name < 2 ** 51)) refuse(`a name part of ${q.name}, not 51 bits`)
      out.u64(q.name)
      break
  }
  return out.done()
}

/** Call 7's input. */
export const listenInput = (res: number, on: boolean, fields: FieldList | null): Uint8Array => {
  if (fields !== null && fields.length === 0) refuse('no field: the whole row is null')
  if (!on && fields !== null) refuse('fields while nothing listens')
  const out = new Out().varint(res).u8(on ? 1 : 0).varint(fields?.length ?? 0)
  for (const f of fields ?? []) out.raw(steps('field path', f))
  return out.done()
}

/** Call 8's input to open: 1, the name, the options as a value. */
export const openInput = (name: string, opts: Uint8Array): Uint8Array => {
  if (opts.length === 0) refuse('options that hold no value')
  return new Out().u8(1).text(name).raw(opts).done()
}

/** Call 8's input to close: 2, the resource number. */
export const closeInput = (res: number): Uint8Array => new Out().u8(2).varint(res).done()

/** Call 1's input: the buffer's first `len` bytes, whole (SHAPES 10.2). */
export const handInInput = (buf: Uint8Array, len: number): Uint8Array => {
  if (!Number.isInteger(len) || len < 0 || len > buf.length) refuse(`a length of ${len} past the buffer's ${buf.length}`)
  return buf.subarray(0, len)
}

/** The line over a step that takes each call in bytes. */
export const lineOver = (step: LineStep): Line => ({
  handIn: (buf, len) => step(KIND.handIn, handInInput(buf, len), null),
  take: buf => step(KIND.take, roomInput(buf.length), buf),
  sub: message => step(KIND.sub, subInput(message), null),
  drainTape: buf => step(KIND.drainTape, roomInput(buf.length), buf),
  read: (res, q, buf) => step(KIND.read, readInput(res, q, buf.length), buf),
  listen: (res, on, fields) => { step(KIND.listen, listenInput(res, on, fields), null) },
  open: (name, opts) => step(KIND.open, openInput(name, opts), null),
  close: res => { step(KIND.open, closeInput(res), null) },
})

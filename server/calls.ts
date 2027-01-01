// The line's calls in bytes (SHAPES 10.1, "The calls' inputs in bytes"; spec/SHELL.md 2.8).
// Each call's input becomes the bytes 10.1 draws for it, which are also the body the tape
// records for it (SHAPES 10.4: kinds 8, 11 to 16, 19, 22 and 28), and goes to one step that takes a
// call in bytes: the native addon's on a live server, the WASM build's in the test world
// (world/line.ts, which reads each input again as the tape's reader does first).
//
// A call whose input cannot be written in 10.1's bytes is refused here, before it is an input,
// so the tape holds only calls its reader reads (spec/RECORDER.md 2.1). Keys, field
// paths and options come already in bytes; each is read here whole and strictly with the
// client's codec, one by one, so a key cannot run into the next.
import type { FieldList, Line, ReadQuery } from './line.ts'
import { Reader, Refused, Writer } from '../client/src/codec/num.ts'
import { END, SUB } from '../client/src/codec/frame.ts'
import { readSteps } from '../client/src/codec/change.ts'
import { readValue } from '../client/src/codec/value.ts'

/** Each call's tape kind (SHAPES 11.10). Close shares open's: its first byte says which. */
export const KIND = { handIn: 8, take: 11, listen: 12, read: 13, open: 14, drainTape: 15, health: 16, sub: 19, fresh: 22, step: 28 } as const

/**
 * One line call in bytes: its tape kind, its input in 10.1's bytes, and the caller's buffer it
 * may fill (take, drain, read, health). Gives the call's result.
 */
export type LineStep = (kind: number, input: Uint8Array, buf: Uint8Array | null) => number

/** The forms of a read (SHAPES 10.1 call 6). */
const FORM = { key: 1, number: 2, pass: 3, count: 4, marks: 5 } as const

const refuse = (why: string): never => { throw new Error(`fero: a line call refused: ${why}`) }

/**
 * The one buffer every input is written in. An input is a view of it, good until the next call's is
 * written: a step takes it, or copies it, before it returns (the addon copies; the test world's
 * line, which keeps inputs, copies too; spec/SHELL.md 2.15).
 */
const into = new Writer()

/** Bytes written in order, as SHAPES 1 draws its fields, each number checked first. */
class Out {
  constructor() { into.clear() }
  u8(n: number): this {
    if (!Number.isInteger(n) || n < 0 || n > 0xff) refuse(`${n} is no byte`)
    into.u8(n)
    return this
  }
  /** A little-endian u32. */
  u32(n: number): this {
    if (!Number.isInteger(n) || n < 0 || n > 0xffffffff) refuse(`${n} is no u32`)
    into.u32(n)
    return this
  }
  /** A little-endian u64, from a number below 2^53. */
  u64(n: number): this {
    if (!Number.isSafeInteger(n) || n < 0) refuse(`${n} is no u64 a JavaScript number holds`)
    into.u64n(n)
    return this
  }
  /** A varint in its shortest form (SHAPES 1), from a number below 2^53. */
  varint(n: number): this {
    if (!Number.isSafeInteger(n) || n < 0) refuse(`${n} is no varint a JavaScript number holds`)
    into.varint(n)
    return this
  }
  raw(bytes: Uint8Array): this { into.raw(bytes); return this }
  /** A text (SHAPES 1): its UTF-8 length, a varint, then its bytes. */
  text(s: string): this {
    const bytes = new TextEncoder().encode(s)
    // A lone surrogate has no UTF-8: the encoder would write U+FFFD in its place. A leading
    // U+FEFF is text (SHAPES 1), so the decoder keeps it.
    if (new TextDecoder('utf-8', { ignoreBOM: true }).decode(bytes) !== s) refuse('a name that is not well-formed text')
    return this.varint(bytes.length).raw(bytes)
  }
  /** The bytes written, a view of the one buffer. */
  done(): Uint8Array { return into.bytes() }
}

/** Reads `bytes` whole by `read` with the client's codec, or refuses the call, saying what and why. */
const one = (what: string, bytes: Uint8Array, read: (r: Reader) => unknown): Uint8Array => {
  const r = new Reader(bytes)
  let why: string | null = null
  try {
    read(r)
    if (!r.done()) why = 'Trailing'
  } catch (e) {
    if (!(e instanceof Refused)) throw e
    why = e.why
  }
  if (why !== null) refuse(`a ${what} that does not read (${why === 'EmptyKey' ? 'no step' : why})`)
  return bytes
}

/** A row key or a field path: one SHAPES 5.1 list of one step at least, and nothing after. */
const steps = (what: string, list: Uint8Array): Uint8Array => one(what, list, r => {
  if (readSteps(r).length === 0) throw new Refused('EmptyKey')
})

/** Call 2's, 4's and 5's input: the buffer's size. */
export const roomInput = (room: number): Uint8Array => new Out().varint(room).done()

/** Call 3's input: the link, 0, then one SUB or END message, whole by its length. */
export const subInput = (message: Uint8Array): Uint8Array => {
  const verb = message[0]
  if (verb !== SUB && verb !== END) refuse('a local subscription is a SUB or an END')
  if (message.length < 6) refuse('a message shorter than its head')
  const len = new DataView(message.buffer, message.byteOffset + 2, 4).getUint32(0, true)
  if (len !== message.length - 6) refuse('a message not as long as its length says')
  return new Out().u32(0).raw(message).done()
}

/** Call 6's input. */
export const readInput = (res: number, q: ReadQuery, room: number): Uint8Array => {
  if (!Object.hasOwn(FORM, q.form)) refuse(`a read of no form, ${String(q.form)}`)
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
  return new Out().u8(1).text(name).raw(one('value of options', opts, r => readValue(r))).done()
}

/** Call 8's input to close: 2, or 3 where its table was removed (kind 17); then the resource number. */
export const closeInput = (res: number, dropped: boolean): Uint8Array => new Out().u8(dropped ? 3 : 2).varint(res).done()

/** Call 9's input: the resource number (server/DESIGN.md 2.13). */
export const freshInput = (res: number): Uint8Array => new Out().varint(res).done()

/** Call 10's input: the resource number, the group, the buffer's size, then the questions (SHAPES 10.2). */
export const stepInput = (res: number, group: number, questions: Uint8Array, room: number): Uint8Array =>
  new Out().varint(res).u8(group & 0xff).u8(group >> 8).varint(room).raw(questions).done()

/** Call 1's input: the buffer's first `len` bytes, whole (SHAPES 10.2), a view of the caller's. */
export const handInInput = (buf: Uint8Array, len: number): Uint8Array => {
  if (!Number.isInteger(len) || len < 0 || len > buf.length) refuse(`a length of ${len} past the buffer's ${buf.length}`)
  return buf.subarray(0, len)
}

/** The line over a step that takes each call in bytes. */
export const lineOver = (step: LineStep): Line => ({
  handIn: (buf, len) => step(KIND.handIn, handInInput(buf, len), null),
  take: buf => step(KIND.take, roomInput(buf.length), buf),
  sub: body => step(KIND.sub, subInput(body), null),
  health: buf => step(KIND.health, roomInput(buf.length), buf),
  drainTape: buf => step(KIND.drainTape, roomInput(buf.length), buf),
  read: (res, q, buf) => step(KIND.read, readInput(res, q, buf.length), buf),
  listen: (res, on, fields) => { step(KIND.listen, listenInput(res, on, fields), null) },
  open: (name, opts) => step(KIND.open, openInput(name, opts), null),
  close: (res, dropped) => { step(KIND.open, closeInput(res, dropped), null) },
  fresh: res => step(KIND.fresh, freshInput(res), null),
  step: (res, group, questions, buf) => step(KIND.step, stepInput(res, group, questions, buf.length), buf),
})

// A strict reader of the bytes a line call holds, as wire reads them (crates/wire: num.rs,
// text.rs, value.rs, change.rs, tape/): SHAPES 1's numbers and text, a value (SHAPES 4), a
// list of key steps (SHAPES 5.1), and the body of each tape event a line call makes (SHAPES
// 10.1's inputs, 10.4's events: kinds 8, 11 to 16, 19, 22 and 28).
//
// The test world's line reads each call through it before the call is an input, so the tape
// holds only events its own reader reads (spec/RECORDER.md 2.1). It refuses by the name
// wire refuses by ("PastEnd"; "Field(EmptyKey)" for a part of an event), and the test holds it
// to wire's golden files, so the two readers say the same of the same bytes.

/** A read that wire refuses, with the name it refuses by. */
export class Refused extends Error {
  readonly why: string
  constructor(why: string) { super(`refused: ${why}`); this.why = why }
}

const no = (why: string): never => { throw new Refused(why) }

/** SHAPES 1: a value nests at most 60 deep. */
const DEPTH_MAX = 60
/**
 * An object's first 16 keys are compared as each is read; a later key that names one again is
 * found when the object ends, as wire does (value.rs, `fields`), so an error inside a later
 * value is the one named.
 */
const FEW_KEYS = 16
/** SHAPES 5.1: a number step is below 2^53. */
const STEP_MAX = 2n ** 53n - 1n
/** The largest zigzag form of an `i32`. */
const INT_MAX = 2n ** 32n - 1n
/** SHAPES 4: the one legal form of a NaN, the quiet NaN with its sign clear and no payload. */
const NAN = 0x7ff8000000000000n

/**
 * SHAPES 4: a float in its one legal form, from its 8 bytes. It reads the float by its value,
 * where wire reads its bits (value.rs, `float_form`), so the golden files hold two ways to one
 * answer: a NaN only in the bits `NAN`, else `OtherNan`; a whole number of `i32` other than -0,
 * whose one form is tag 5, `IntAsFloat`; every other float, -0, the infinities and the
 * subnormals among them, as it stands.
 */
const float = (b: Uint8Array): void => {
  const view = new DataView(b.buffer, b.byteOffset, 8)
  const v = view.getFloat64(0, true)
  if (Number.isNaN(v)) { if (view.getBigUint64(0, true) !== NAN) no('OtherNan'); return }
  if (Number.isInteger(v) && v >= -(2 ** 31) && v <= 2 ** 31 - 1 && !Object.is(v, -0)) no('IntAsFloat')
}
const utf8 = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true })

/** Bytes read from the front; a refusal says why, by wire's name. */
export class Reader {
  at = 0
  readonly b: Uint8Array
  constructor(b: Uint8Array) { this.b = b }
  left(): number { return this.b.length - this.at }
  done(): boolean { return this.at === this.b.length }

  u8(): number {
    const x = this.b[this.at]
    if (x === undefined) return no('PastEnd')
    this.at++
    return x
  }

  take(n: bigint): Uint8Array {
    if (n > BigInt(this.left())) no('PastEnd')
    const out = this.b.subarray(this.at, this.at + Number(n))
    this.at += Number(n)
    return out
  }

  /** A little-endian `u32`. */
  u16(): number { return Number(this.le(2)) }
  u32(): number { return Number(this.le(4)) }
  /** A little-endian `u64`. */
  u64(): bigint { return this.le(8) }

  private le(n: number): bigint {
    const b = this.take(BigInt(n))
    let v = 0n
    for (let k = n - 1; k >= 0; k--) v = (v << 8n) | BigInt(b[k] ?? 0)
    return v
  }

  /** A `varint`, in its shortest form only, below 2^64. */
  varint(): bigint {
    let v = 0n
    for (let shift = 0n; ; shift += 7n) {
      const b = this.u8()
      // The tenth byte holds bit 63 only, and ends the number.
      if (shift === 63n && b > 1) no('BigVarint')
      v |= BigInt(b & 0x7f) << shift
      if (b < 0x80) {
        // A last byte of zero, after the first, adds nothing: a shorter form says the same.
        if (b === 0 && shift > 0n) no('LongVarint')
        return v
      }
    }
  }

  /** `bytes`: a `varint` length, then that many bytes. */
  bytes(): Uint8Array { return this.take(this.varint()) }

  /** `text`: as `bytes`, and UTF-8. A leading U+FEFF is text, never dropped. */
  text(): string {
    const b = this.bytes()
    try { return utf8.decode(b) } catch { return no('NotUtf8') }
  }

  /** One value, read strictly (SHAPES 4), inside `around` objects and arrays. */
  value(around = 0): void {
    const tag = this.u8()
    switch (tag) {
      case 1: case 2: case 3: case 4: return
      case 5: if (this.varint() > INT_MAX) no('IntTooBig'); return
      case 6: float(this.take(8n)); return
      case 7: this.text(); return
      case 10: this.bytes(); return
      case 8: case 9: {
        if (around >= DEPTH_MAX) no('TooDeep')
        const count = this.varint()
        const keys = new Set<string>()
        let twice = false
        for (let k = 0n; k < count; k++) {
          if (tag === 8) {
            const key = this.text()
            if (keys.has(key)) { if (keys.size < FEW_KEYS) no('DuplicateKey'); twice = true }
            keys.add(key)
          }
          this.value(around + 1)
        }
        if (twice) no('DuplicateKey')
        return
      }
      case 0: no('BadTag')
      // A tag past the base set (SHAPES 11.2) is followed by a `bytes`, read
      // as one (LongVarint, PastEnd); when it reads, the value is one this
      // reader must understand and does not.
      default: this.bytes(); no('MustUnderstand')
    }
  }

  /** One step of a key (SHAPES 5.1): tag 1 and a text, or tag 2 and a number below 2^53. */
  step(): void {
    const tag = this.u8()
    if (tag === 1) this.text()
    else if (tag === 2) { if (this.varint() > STEP_MAX) no('StepTooBig') } else no('BadStep')
  }

  /** One list of steps: its count, then that many. Gives the count. */
  steps(): bigint {
    const count = this.varint()
    for (let k = 0n; k < count; k++) this.step()
    return count
  }

  /** A row-key list: one step at least. */
  rowKey(): void {
    const at = this.at
    if (this.varint() === 0n) no('EmptyKey')
    this.at = at
    this.steps()
  }
}

/** A part of an event refused: wire's tape reader names it `Field(<why>)`. */
const field = <T>(f: () => T): T => {
  try { return f() } catch (e) { throw e instanceof Refused ? new Refused(`Field(${e.why})`) : e }
}

/** A refusal of the event's own (wire's `tape::Bad`), never inside `field`. */
const bad = (why: string): never => { throw new Refused(why) }

const hex = (b: Uint8Array): string => [...b].map(x => x.toString(16).padStart(2, '0')).join('')

/** A line call's event, as wire's golden files write it. */
export type CallEvent = Record<string, string | boolean>

/** SHAPES 7.2: the verbs a local subscription carries, and a message's head. */
const SUB = 0x30, END = 0x33, MESSAGE_HEAD = 6

/**
 * Reads the body of a tape event of a line call's kind, whole and strictly, as wire's
 * `tape_event` reads it. Gives the event as wire's golden files write it; throws `Refused`.
 */
export const readCall = (kind: number, body: Uint8Array): CallEvent => {
  const r = new Reader(body)
  const n = (): string => String(field(() => r.varint()))
  const flag = (): boolean => {
    const f = field(() => r.u8())
    return f === 1 ? true : f === 0 ? false : bad('Flag')
  }
  const rest = (): string => hex(r.take(BigInt(r.left())))
  let e: CallEvent
  switch (kind) {
    case 8: e = { kind: 'hand-in', buffer: rest() }; break
    case 11: e = { kind: 'take', room: n() }; break
    case 15: e = { kind: 'drain', room: n() }; break
    case 16: e = { kind: 'health', room: n() }; break
    case 12: {
      const resource = n()
      const on = flag()
      const from = r.at
      const count = field(() => r.varint())
      if (count > 0n && !on) bad('Fields')
      for (let k = 0n; k < count; k++) {
        const at = r.at
        if (field(() => r.varint()) === 0n) bad('Fields')
        r.at = at
        field(() => r.steps())
      }
      e = { kind: 'listen', resource, on, fields: hex(body.subarray(from, r.at)) }
      break
    }
    case 13: {
      const resource = n(), room = n()
      const form = field(() => r.u8())
      const from = r.at
      switch (form) {
        case 1: { const c = field(() => r.varint()); for (let k = 0n; k < c; k++) field(() => r.rowKey()); break }
        case 2: { const c = field(() => r.varint()); for (let k = 0n; k < c; k++) field(() => r.varint()); break }
        case 3: field(() => r.varint()); if (flag()) field(() => r.rowKey()); break
        case 4: break
        case 5: if (field(() => r.u64()) >> 51n !== 0n) bad('TooBig'); break
        default: bad('Form')
      }
      e = { kind: 'read', resource, room, form: String(form), operands: hex(body.subarray(from, r.at)) }
      break
    }
    case 14: {
      const code = field(() => r.u8())
      if (code === 1) {
        const name = field(() => r.text())
        const from = r.at
        field(() => r.value())
        e = { kind: 'open', name, options: hex(body.subarray(from, r.at)) }
      } else if (code === 2 || code === 3) e = { kind: 'close', resource: n(), dropped: code === 3 }
      else return bad('OpenCode')
      break
    }
    case 19: {
      const link = String(field(() => r.u32()))
      const message = r.take(BigInt(r.left()))
      const [verb] = message
      if ((verb !== SUB && verb !== END) || message.length < MESSAGE_HEAD) bad('NotOneMessage')
      const len = new DataView(message.buffer, message.byteOffset + 2, 4).getUint32(0, true)
      if (message.length !== len + MESSAGE_HEAD) bad('NotOneMessage')
      e = { kind: 'sub', link, message: hex(message) }
      break
    }
    case 22: e = { kind: 'fresh', resource: n() }; break
    // The questions themselves are the call's to read, not the tape's, as with a hand-in.
    case 28: e = { kind: 'step', resource: n(), group: String(field(() => r.u16())), room: n(), asks: hex(r.take(BigInt(r.left()))) }; break
    default: return bad('Kind')
  }
  if (!r.done()) bad('Trailing')
  return e
}

/** Reads `bytes` as exactly one thing, by `read`; gives wire's refusal name, or null. */
export const whole = (bytes: Uint8Array, read: (r: Reader) => unknown): string | null => {
  const r = new Reader(bytes)
  try { read(r) } catch (e) { if (e instanceof Refused) return e.why; throw e }
  return r.done() ? null : 'Trailing'
}

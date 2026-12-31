// Small helpers for the codec's tests: hex both ways, a refusal by name, a message there and back, a
// fixed generator.
import assert from 'node:assert/strict'
import { Reader, Writer, Refused, type Why } from '../src/codec/num.ts'
import { readMessage } from '../src/codec/frame.ts'

export const hex = (b: Uint8Array): string => Array.from(b, (x) => x.toString(16).padStart(2, '0')).join('')
export const bytes = (s: string): Uint8Array => Uint8Array.from(s.match(/../g) ?? [], (x) => parseInt(x, 16))

/** Asserts `f` throws a refusal named `why`. */
export const refuses = (f: () => unknown, why: Why, what = ''): void => {
  assert.throws(f, (e: unknown) => e instanceof Refused && e.why === why, `${what} not refused ${why}`)
}

/** Asserts reading `b` with `read` is refused `why` and leaves the reader where it was. */
export const readRefuses = (b: Uint8Array, read: (r: Reader) => unknown, why: Why): void => {
  const r = new Reader(b)
  refuses(() => read(r), why, hex(b))
  assert.equal(r.at, 0, `${hex(b)}: a refused read moved the reader`)
}

/**
 * Good golden files that hold a whole number the client keeps as a JavaScript number, at 2^53 or
 * more: the client refuses them `UnsafeNumber`, its own name, both ways, once every check `wire`
 * makes has passed (client DESIGN 3.3). A client never reads an `ASK`; its scripted server does.
 */
export const PAST_SAFE: ReadonlySet<string> = new Set(['msg-ask-write-call-id-max'])

/** A small, fixed generator for test inputs. */
export const lcg = (seed: number) => () => (seed = (Math.imul(seed, 1103515245) + 12345) >>> 0)

/** What `f` writes, copied out of a writer of `room` bytes to start. */
export const write = (f: (w: Writer) => void, room = 0): Uint8Array => {
  const w = new Writer(room)
  f(w)
  return w.copy()
}

/** Writes a message with `put`, then reads it back whole with `read`. */
export const again = <T>(put: (w: Writer, v: T) => void, read: (flags: number, body: Uint8Array) => T, v: T): T => {
  const r = new Reader(write((w) => put(w, v)))
  const m = readMessage(r)
  assert.ok(r.done(), 'bytes after the message')
  return read(m.flags, m.body)
}

/** Asserts `put` refuses `v` as `why` and leaves the writer as it was. */
export const putRefuses = <T>(put: (w: Writer, v: T) => void, v: T, why: Why, what = ''): void => {
  const w = new Writer()
  w.raw(bytes('aabb'))
  refuses(() => put(w, v), why, what)
  assert.equal(hex(w.bytes()), 'aabb', `${what}: a refused write left bytes`)
}

/** The slot of a payload's bytes by the page (SHAPES 2): FNV-1a in 64 bits, its low 12. The twin of codec/slot.ts, which keeps 32. */
export const slotOfBytes = (b: Uint8Array): number => {
  let h = 0xcbf29ce484222325n
  for (const x of b) h = ((h ^ BigInt(x)) * 0x100000001b3n) & 0xffffffffffffffffn
  return Number(h & 0xfffn)
}

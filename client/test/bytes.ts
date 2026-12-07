// Small helpers for the codec's tests: hex both ways, a refusal by name, a fixed generator.
import assert from 'node:assert/strict'
import { Reader, Writer, Refused, type Why } from '../src/codec/num.ts'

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

/** A small, fixed generator for test inputs. */
/**
 * Good golden files that hold a whole number the client keeps as a JavaScript number, at 2^53 or
 * more: the client refuses them `UnsafeNumber`, its own name, both ways, once every check `wire`
 * makes has passed (client DESIGN 3.3 pick 5). A client never reads an `ASK`; its scripted server does.
 */
export const PAST_SAFE: ReadonlySet<string> = new Set(['msg-ask-write-call-id-max'])

export const lcg = (seed: number) => () => (seed = (Math.imul(seed, 1103515245) + 12345) >>> 0)

/** What `f` writes, copied out of a writer of `room` bytes to start. */
export const write = (f: (w: Writer) => void, room = 0): Uint8Array => {
  const w = new Writer(room)
  f(w)
  return w.copy()
}

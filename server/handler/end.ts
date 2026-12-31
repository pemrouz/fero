// How a call ends (server/DESIGN.md 2.9; SHAPES 10.2): the code and the value its handler's end goes
// down with, a root call's (run.ts) or a step's (step.ts).
//
// A value ends it with code 0. A FeroError of a code SHAPES 11.7 names but `threw` or `unknown` ends
// it by that code. Any other throw, an `unknown` let through among them (V5-55), and a value the codec
// cannot encode, end it `threw` (`methods.10`). A FeroError's reason is the one it carries, so a
// nested call's `threw` keeps its callee's words one level up; else its message.
import { rule } from '../../client/src/rule.ts'
import { FeroError } from '../../client/src/error.ts'
import { BAD_PATH, DONE, NO_SUCH_METHOD, THREW, UNKNOWN, codeNumber } from '../../client/src/codec/code.ts'
import { Writer } from '../../client/src/codec/num.ts'
import { putValue } from '../../client/src/codec/value.ts'

/** How a handler ended: its value, its throw, or a refusal the main thread made in its stead. */
export type End = { kind: 'value', value: unknown } | { kind: 'error', error: unknown } | { kind: 'refuse', code: number, reason: string }

/** An end as it goes down: 0 and the value's bytes, or a code and its reason's. */
export interface Ended { readonly code: number, readonly value: Uint8Array }

/** A value's bytes, or why the codec cannot encode it. */
const encode = (v: unknown): Uint8Array | string => {
  try {
    const w = new Writer(64)
    putValue(w, v)
    return w.copy()
  } catch (e) {
    return e instanceof Error ? e.message : 'a value the codec cannot encode'
  }
}

/**
 * A reason's bytes, always a value: a kernel stops on an end it cannot read. Half a character,
 * as a cut text ends in, has no bytes, so U+FFFD stands for it; a message app code set to what
 * has no form is empty.
 */
const text = (s: unknown): Uint8Array => {
  const b = encode(typeof s === 'string' ? s.replace(/\p{Surrogate}/gu, '\ufffd') : s)
  return typeof b === 'string' ? encode('') as Uint8Array : b
}

/** A throw's reason. Reading it may run app code, which may throw. */
export const reasonOf = (e: unknown): string => {
  try {
    if (e instanceof FeroError && typeof e.reason === 'string') return e.reason
    return e instanceof Error ? e.message : String(e)
  } catch {
    return `(${typeof e})`
  }
}

/** `end`, as it goes down. */
export const endedAs = (end: End): Ended => {
  if (end.kind === 'refuse') return { code: end.code, value: text(end.reason) }
  if (end.kind === 'value') {
    const v = encode(end.value)
    // No form: the call ran, and `threw` says that its value did not go.
    return typeof v === 'string' ? { code: THREW, value: text(`the return value: ${v}`) } : { code: DONE, value: v }
  }
  const e = end.error
  const code = e instanceof FeroError ? codeNumber(e.code) : -1
  // An `unknown` let through, a write's or a nested call's, is no code of the call's own: the call
  // ran, so it ends `threw` as any other throw (V5-55). Off, it ends `unknown`.
  if (!(e instanceof FeroError) || code <= 0 || code === THREW || !rule('methods.10', () => code !== UNKNOWN, true)) return { code: THREW, value: text(reasonOf(e)) }
  // A `no-such-method` made here names no methods, which are what its answer's reason holds; and a
  // `bad-path` let through no place, since this handler was called where it is: its own words go.
  // An error that says no more than its code, as a check's plain no, hands down no reason.
  return { code, value: text(code === BAD_PATH ? e.message : e.reason ?? (code === NO_SUCH_METHOD || e.message === `fero: ${e.code} (${e.outcome})` ? '' : e.message)) }
}

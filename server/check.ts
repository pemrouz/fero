// The app's check of a resource's writes (spec/RULES.md): a function its open gives as `check`, called
// with each row a write changes, as the write would leave it and as it is. `true` takes the write, a
// text refuses it `rule` with that reason, and a throw refuses it `rule-threw`.
//
// Writes come up as looks (SHAPES 10.3, kind 16), those of one partition's slot in the order they
// came. A look is answered in the turn that took it, by one word (10.2): how many of its writes the
// check takes, from the first, and the refusal of the one it does not, with the row's key. Nothing of it is kept. A
// method's writes are checked in its step instead, at its end (handler/step.ts).
import { rule } from '../client/src/rule.ts'
import { RULE, RULE_THREW } from '../client/src/codec/code.ts'
import { readSteps } from '../client/src/codec/change.ts'
import { Reader, Writer } from '../client/src/codec/num.ts'
import { putText } from '../client/src/codec/text.ts'
import { readValue } from '../client/src/codec/value.ts'
import { freeze } from '../client/src/data.ts'
import { FeroError, refused } from '../client/src/error.ts'
import type { Printer } from '../client/src/fault.ts'
import { isFn } from '../client/src/lens.ts'
import { reasonOf } from './handler/end.ts'

/** A check, as app code gives it: `next` is undefined for a remove, `now` for a row not there. */
export type Check = (next: unknown, now: unknown) => unknown

/** Why a check does not take a write. */
export interface Refusal { readonly code: number, readonly reason: string }

/** A server's check: none when not given, or a FeroError. */
export const checkOf = (name: string, given: unknown): Check | null | FeroError =>
  given === undefined ? null : isFn(given) ? given as Check
    : refused('config', name, { detail: 'check that is not a function', hint: 'Give check as a function: check: (next, now) => next.left >= 0 || \'too few left\'.' })

/** Whether `check` takes the change of a row from `now` to `next`: null, or its refusal. A throw is one line of the fault printer too: it is the server's mistake, and the writer's to hear. */
export const refusalBy = (check: Check, next: unknown, now: unknown, name: string, print: Printer): Refusal | null => {
  try {
    const got = check(next, now)
    if (got === true) return null
    // Off, the write a check turned down goes on.
    if (got === false || typeof got === 'string') return rule('leader-code.2', () => ({ code: RULE, reason: got === false ? '' : got }), null)
    if (got instanceof Promise) got.catch(() => {})
    throw new TypeError(`it gave ${got instanceof Promise ? 'a promise, and is not awaited' : typeof got}: true takes the write, and a text refuses it`)
  } catch (e) {
    print(`the check of ${name}`, e)
    // Off, a check that throws takes the write.
    return rule('leader-code.1', () => ({ code: RULE_THREW, reason: reasonOf(e) }), null)
  }
}

/** One item of a look: the writes of a slot of resource `number`, or a part of them. */
export interface Look { readonly number: number, readonly slot: number, readonly look: number, readonly more: boolean, readonly part: Uint8Array }

/** A row in a look (SHAPES 10.3). */
const GONE = 0, IS = 2, LAST = 3

export class Looks {
  /** The parts of each look whose last is not in, copied: the next take fills their room again. */
  readonly #parts = new Map<string, Uint8Array[]>()

  /** Takes an item. Gives the look whole once its last part is in, else null. */
  whole(l: Look): Uint8Array | null {
    const key = `${l.number}:${l.slot}`, had = this.#parts.get(key)
    if (had === undefined && !l.more) return l.part
    const parts = [...(had ?? []), l.part.slice()]
    this.#parts.set(key, parts)
    if (l.more) return null
    this.#parts.delete(key)
    const w = new Writer(parts.reduce((n, p) => n + p.length, 0))
    for (const p of parts) w.raw(p)
    return w.bytes()
  }
}

/** The word on look `l`, all it says in `said`: its writes checked in order, to the first `check` refuses. */
export const wordOn = (l: Look, said: Uint8Array, check: Check, name: string, print: Printer): Uint8Array => {
  const r = new Reader(said)
  let taken = 0, no: Refusal | null = null, last: unknown, from = 0, to = 0
  const row = (): unknown => {
    const kind = r.u8()
    if (kind !== GONE && kind !== IS && kind !== LAST) throw new Error(`fero: a look with a row of kind ${kind}`)
    return kind === LAST ? last : kind === IS ? freeze(readValue(r)) : undefined
  }
  /** Whether another row of the write follows, its key read: at `from`, up to `to`. */
  const more = (): boolean => {
    from = r.at
    const any = readSteps(r).length > 0
    to = r.at
    return any
  }
  while (no === null && !r.done()) {
    while (no === null && more()) {
      const now = row()
      last = row()
      no = refusalBy(check, last, now, name, print)
    }
    if (no === null) taken++
  }
  const w = new Writer(32)
  w.varint(l.number)
  w.u16(l.slot)
  w.varint(l.look)
  w.varint(taken)
  w.u8(no === null ? 0 : no.code)
  // Half a character, as a cut text ends in, has no bytes: U+FFFD stands for it.
  if (no !== null) {
    w.raw(said.subarray(from, to))
    putText(w, no.reason.replace(/\p{Surrogate}/gu, '\ufffd'))
  }
  return w.copy()
}

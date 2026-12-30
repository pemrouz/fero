// One method call (client DESIGN 2.6): one ASK of kind 2 with the path (field 12) and the
// method and argument (field 18). A call on a path goes to the leader of its slot, numbered in
// the session's stream like a write; a call on the root lens goes to any linked server, with
// the session in field 5 and 0 in fields 6, 7 and 10 (`methods.1`). With slice 1's empty method
// table every name is sent, and a wrong one comes back `no-such-method`.
//
// A call goes again only after an answer that it was not taken (`gap`, `retry`, `no-leader`,
// `moved`). `unknown`, or a lost link after a copy left, is final: its number is a hole and it
// is not sent again (`stream-numbers.14`). `skipped` reads as done. Its deadline is 10 s from
// when it was made: past it, `timeout`, outcome `refused` if no copy left and `unknown` once one
// did, its cause the code of its last answer (`error-shape.3`; V5-49 item 1).
//
// A call's options, its second argument (API 3.8: `{ once }`, `{ retry }`), are not built yet:
// each is refused `bad-arg` where the call is issued, and nothing is sent (2.11). Taken and
// dropped, a `once` name would let a call the user asked to run at most once run twice.
import { rule } from './rule.ts'
import { Refused } from './codec/num.ts'
import { type AskBody, encodeAskCall } from './codec/ask.ts'
import { type Attempt } from './attempt.ts'
import { codeName } from './codec/code.ts'
import { FeroError, NEVER_LEFT, refused } from './error.ts'
import { type Key, keyAtIssue, noKey } from './key.ts'
import { pastCap, stepBytes } from './size.ts'
import { type Tally } from './write.ts'

/** What a call's `bad-path` from its server names (`call-path.1`; spec/METHODS.md pick 1). */
export const MISPLACED = { detail: 'a method called where its server does not declare it', hint: 'Call it where it is declared: a function on the root, { at: \'row\', run } on a row.' }

/** A call's deadline, from when it was made (`error-shape.3`). No later copy moves it. */
export const CALL_MS = 10_000

/** Where a call's copy goes: a path call to its slot's leader, a root call to any linked server. */
export const callTarget = (path: boolean, leader: () => string, any: () => string): string =>
  // Off, a path call goes to any server.
  path && rule('methods.1', () => true, false) ? leader() : any()

/** Whether a call's `unknown` is final, its number a hole (`stream-numbers.14`); else it goes again. */
export const unknownIsFinal = (): boolean =>
  // Off, the call is sent again, and its number is no hole.
  rule('stream-numbers.14', () => true, false)

/**
 * A call's options at issue (2.11): none (`undefined`), or an object with no key, since none is
 * built yet. Any key (`once`, `retry` or another) is `bad-arg`, and so is a second argument that
 * is not an object. Gives null, or the refusal.
 */
const callOpts = (resource: string, key: readonly string[], opts: unknown): FeroError | null => {
  if (opts === undefined) return null
  if (opts === null || typeof opts !== 'object') {
    return refused('bad-arg', resource, { key, detail: 'call options that are not an object', hint: 'Call the method with its argument alone: its options are not built yet.' })
  }
  const k = Object.keys(opts)[0]
  return k === undefined ? null : refused('bad-arg', resource, { key, detail: `the call option ${k}`, hint: `Leave ${k} out of the call: it is not built yet.` })
}

/** A call's method and argument, encoded once (`write-surface.2`), or a FeroError at issue. */
const encodeCall = (resource: string, key: readonly string[], steps: number, method: string, arg: unknown, tally: Tally): AskBody | FeroError => {
  try {
    tally.encodes++
    const body = encodeAskCall({ method, arg })
    // The path rides the head (field 12), so it counts with the method and argument.
    if (pastCap(resource, steps, body.bytes.length)) return refused('too-large', resource, { key, detail: `a call of ${body.bytes.length} bytes and a path of ${steps}, past one frame with its head` })
    return body
  } catch (e) {
    if (!(e instanceof Refused)) throw e
    return refused('unencodable', resource, { key, detail: e.message })
  }
}

/**
 * A call's checks at issue (2.6): its path, as a write's key is checked; its method's name, text
 * and not empty, whichever way it was called (`methods.4`); its options; and that the codec can
 * put its steps. Gives its key, and its method and argument encoded once.
 */
export const callAtIssue = (resource: string, steps: readonly unknown[], method: unknown, arg: unknown, opts: unknown, tally: Tally): { key: Key, body: AskBody } | FeroError => {
  const key = steps.length === 0 ? noKey() : keyAtIssue(resource, steps, { type: 'remove', value: undefined })
  if (key instanceof FeroError) return key
  if (typeof method !== 'string' || method === '') return refused('bad-arg', resource, { key: key.text, detail: `a method's name that is ${method === '' ? 'empty' : 'not text'}`, hint: 'Give the method\'s name as text: call(\'sell\', arg).' })
  const bad = callOpts(resource, key.text, opts)
  if (bad !== null) return bad
  // A step the codec cannot put (one with no UTF-8 form) is refused here, never thrown.
  let bytes: number
  try {
    bytes = stepBytes(key.rows, key.path)
  } catch (e) {
    if (!(e instanceof Refused)) throw e
    return refused('unencodable', resource, { key: key.text, detail: e.message })
  }
  const body = encodeCall(resource, key.text, bytes, method, arg, tally)
  return body instanceof FeroError ? body : { key, body }
}

/**
 * What a call whose deadline passed rejects with (`error-shape.3`): `timeout`, outcome `refused`
 * if no copy left and `unknown` once one did, its cause the code of the call's last answer, or
 * `unknown` when none came. Its number is a hole either way (2.4).
 */
export const pastDeadline = (a: Attempt): FeroError => {
  const base = { resource: a.resource, key: a.key, attempt: a.name }
  // Off, as before the rule came to slice 1: a call that never left is refused `timeout` with no
  // cause, and one that left is `unknown`.
  const on = rule('error-shape.3', () => true, false)
  // No copy left, so no answer came: the cause is `unknown` (V5-49 item 1).
  const cause = a.last === null ? 'unknown' : (codeName(a.last) ?? 'unknown')
  if (!a.left) return refused('timeout', a.resource, { ...base, ...(on ? { cause } : {}), hint: NEVER_LEFT, detail: 'no copy left the client' })
  const detail = 'no definite answer by the call\'s deadline'
  if (!on) return new FeroError({ ...base, code: 'unknown', outcome: 'unknown', detail })
  return new FeroError({ ...base, code: 'timeout', outcome: 'unknown', cause, detail })
}

// One method call (client DESIGN 2.6): one ASK of kind 2 with the path (field 12) and the
// method and argument (field 18). A call on a path goes to the leader of its slot, numbered in
// the session's stream like a write; a call on the root lens goes to any linked server, with
// the session in field 5 and 0 in fields 6, 7 and 10 (`methods.1`). A client knows no method: every
// name is sent, and a wrong one comes back `no-such-method`, with the names there are.
//
// A call goes again only after an answer that it was not taken (`gap`, `retry`, `no-leader`,
// `moved`). `unknown`, or a lost link after a copy left, is final: its number is a hole and it
// is not sent again (`stream-numbers.14`), unless the call was made with `retry: true`: then it is
// asked anew, with a new number (`methods.11`, `.13`). `skipped` reads as done. Its deadline is
// its `timeout`, 10 s when none is given, from when it was made: past it, `timeout`, outcome
// `refused` if no copy left and `unknown` once one did, its cause the code of its last answer
// (`error-shape.3`; V5-49 item 1).
//
// A call's options, its second argument, are `timeout` and `retry` (spec/METHODS.md pick 4).
// `once` is refused `bad-arg` where the call is issued, and nothing is sent (2.11): taken and
// dropped, it would let a call the user asked to run at most once run twice.
import { rule } from './rule.ts'
import { Refused } from './codec/num.ts'
import { type AskBody, encodeAskCall } from './codec/ask.ts'
import { type Attempt } from './attempt.ts'
import { BAD_PATH, CONFLICT, RULE_TIMEOUT, THREW, codeName } from './codec/code.ts'
import { type ErrorParts, FeroError, NEVER_LEFT, refused } from './error.ts'
import { type Held, type Key, isRoom, keyAtIssue, noKey } from './key.ts'
import { pastCap, stepBytes } from './size.ts'
import { isPlainObject, optionsOf } from './lens.ts'
import { TIMEOUT_MOST, durationMs, named } from './duration.ts'
import { type Tally } from './write.ts'
import { holdsOp } from './change.ts'
import { op } from './op.ts'

const on = (what: string, how: string): Partial<ErrorParts> => ({ detail: `a method that is called on ${what}`, hint: `Call it there: ${how}.` })
/** What a `bad-path` says, by the place its server gives as the reason: where the method is called (`call-path.1`; spec/METHODS.md pick 1). */
const PLACES: Readonly<Record<string, Partial<ErrorParts>>> = { root: on('the whole resource', 'data.name(arg)'), row: on('a row', 'data[key].name(arg)'), partition: on('a partition', 'data[partition].name(arg)') }

const ALONE = 'It acts alone on its row, so nothing it wrote was kept.'
/** What a refusal says of a method called on a row: it acts alone there, so none of its writes landed (`method-steps.3`). */
const LEFT_NONE: Readonly<Record<number, Partial<ErrorParts>>> = {
  [THREW]: { hint: `The method threw; read its reason. ${ALONE}` },
  [CONFLICT]: { hint: `Other writes came first each time it ran, or an if of its own did not hold; read its reason. Writes made by methods on the rows wait their turn. ${ALONE}` },
  [RULE_TIMEOUT]: { hint: 'A method called on a row waits for nothing outside it: do that work before the call, or in a method called on the root.' },
}

/** What a call's refusal says beside its code and its reason; `alone`, that it was refused on a row. */
export const callWords = (code: number, reason: string | null, alone: boolean): Partial<ErrorParts> =>
  (code === BAD_PATH ? PLACES[reason ?? ''] : alone ? LEFT_NONE[code] : code === CONFLICT ? { hint: 'A write the method waited for was refused; read its reason. What it wrote before that stays.' } : undefined) ?? {}

/** A call's deadline with no `timeout`, from when it was made (`error-shape.3`). No later copy moves it. */
export const CALL_MS = 10_000

/** What a call was given (spec/METHODS.md pick 4): its deadline, in whole milliseconds from its making, and whether it is asked anew once lost. */
export interface CallOpts { readonly timeout: number, readonly retry: boolean }

/** A call with no options. */
const PLAIN: CallOpts = Object.freeze({ timeout: CALL_MS, retry: false })
const OPTIONS = ['timeout', 'retry']

/** Where a call's copy goes: a path call to its slot's leader, a root call to any linked server. */
export const callTarget = (path: boolean, leader: () => string, any: () => string): string =>
  // Off, a path call goes to any server.
  path && rule('methods.1', () => true, false) ? leader() : any()

/** Whether a call's `unknown` is final, its number a hole (`stream-numbers.14`); else it goes again. */
export const unknownIsFinal = (): boolean =>
  // Off, the call is sent again, and its number is no hole.
  rule('stream-numbers.14', () => true, false)

/** Whether a call made with `retry` is asked anew once its server or its link is lost (`methods.11`). Off, it ends `unknown`. */
export const asksAnew = (a: Attempt): boolean => a.retry && rule('methods.11', () => true, false)

/** Whether a call asked anew takes a new number (`methods.13`). Off, the lost number is sent again. */
export const newNumber = (): boolean => rule('methods.13', () => true, false)

/**
 * A call's options at issue (spec/METHODS.md pick 4): nothing, or a plain object of `timeout`, a
 * Duration from 1 ms to 24 h, and `retry: true`, each `undefined` or its one form. Anything else
 * is `bad-arg`, `once` too, which is not built yet.
 */
const callOpts = (resource: string, key: readonly string[], opts: unknown): CallOpts | FeroError => {
  if (opts === undefined) return PLAIN
  const bad = (detail: string, hint = 'A call takes timeout: a Duration from 1 ms to 24 h, such as \'5s\', and retry: true, after its argument.'): FeroError =>
    refused('bad-arg', resource, { key, detail, hint })
  if (!isPlainObject(opts)) return bad('call options that are not a plain object')
  const given = optionsOf(opts, OPTIONS)
  if (typeof given === 'string') return bad(`the call option ${given}`, given === 'once' ? 'Leave once out of the call: it is not built yet.' : undefined)
  if (given['retry'] !== undefined && given['retry'] !== true) return bad('a retry that is not true', 'Pass retry: true, or leave it out.')
  const timeout = given['timeout'] === undefined ? CALL_MS : durationMs(given['timeout'], TIMEOUT_MOST)
  return timeout === null ? bad(named('timeout', given['timeout'])) : { timeout, retry: given['retry'] === true }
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
    if (!holdsOp(arg)) return refused('unencodable', resource, { key, detail: e.message })
    // A word of `op`'s called on a lens reads as a method of the app's.
    const hint = Object.hasOwn(op, method) ? `${method}() on a lens calls a method of your app. Give set the op: set(op.${method}(...)), or several for one row as items of f.batch([...]).`
      : 'Pass the method plain data, and let it write the op.'
    return refused('bad-arg', resource, { key, detail: 'an op in a method\'s argument', hint })
  }
}

/**
 * A call's checks at issue (2.6): its path, as a write's key is checked; its method's name, text
 * and not empty, whichever way it was called (`methods.4`); its options; and that the codec can
 * put its steps. Gives its key, its options, and its method and argument encoded once.
 */
export const callAtIssue = (on: Held, steps: readonly unknown[], method: unknown, arg: unknown, opts: unknown, tally: Tally): CallOpts & { key: Key, body: AskBody, method: string } | FeroError => {
  const resource = on.name
  // A room takes a method, as a row does (spec/METHODS.md).
  const key = steps.length === 0 ? noKey() : keyAtIssue(isRoom(on, steps) ? { name: resource, depth: 1 } : on, steps, { type: 'remove', value: undefined })
  if (key instanceof FeroError) return key
  if (typeof method !== 'string' || method === '') return refused('bad-arg', resource, { key: key.text, detail: `a method's name that is ${method === '' ? 'empty' : 'not text'}`, hint: 'Give the method\'s name as text: call(\'sell\', arg).' })
  const given = callOpts(resource, key.text, opts)
  if (given instanceof FeroError) return given
  // A step the codec cannot put (one with no UTF-8 form) is refused here, never thrown.
  let bytes: number
  try {
    bytes = stepBytes(key.rows, key.path)
  } catch (e) {
    if (!(e instanceof Refused)) throw e
    return refused('unencodable', resource, { key: key.text, detail: e.message })
  }
  const body = encodeCall(resource, key.text, bytes, method, arg, tally)
  return body instanceof FeroError ? body : { key, body, method, ...given }
}

/** What a write past its `timeout` says once a copy left: unlike a call, it is still asked (spec/SURFACE.md 5.10 pick 12). */
const STILL_ASKED = 'It may still commit: fero goes on asking until it has the answer. To learn it: await f.cluster.writes.lookup(e.attempt).'

/**
 * What a call whose deadline passed, or a write whose `timeout` did, rejects with
 * (`error-shape.3`): `timeout`, outcome `refused` if no copy left and `unknown` once one did, its
 * cause the code of its last answer, or `unknown` when none came. A call's number is a hole
 * either way (2.4). A batch's names no key: none of its writes was refused.
 */
export const pastDeadline = (a: Attempt): FeroError => {
  const base = { resource: a.resource, key: a.items === undefined ? a.key : undefined, attempt: a.name }
  // Off, as before the rule came to slice 1: a call that never left is refused `timeout` with no
  // cause, and one that left is `unknown`.
  const on = rule('error-shape.3', () => true, false)
  // No copy left, so no answer came: the cause is `unknown` (V5-49 item 1).
  const cause = a.last === null ? 'unknown' : (codeName(a.last) ?? 'unknown')
  if (!a.left) return refused('timeout', a.resource, { ...base, ...(on ? { cause } : {}), hint: NEVER_LEFT, detail: 'no copy left the client' })
  const detail = a.kind === 'call' ? 'no definite answer by the call\'s deadline' : 'no answer within the write\'s timeout'
  if (!on) return new FeroError({ ...base, code: 'unknown', outcome: 'unknown', detail })
  return new FeroError({ ...base, code: 'timeout', outcome: 'unknown', cause, detail, ...(a.kind === 'call' ? {} : { hint: STILL_ASKED }) })
}

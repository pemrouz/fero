// One method call (client DESIGN 2.6): one ASK of kind 2 with the path (field 12) and the
// method and argument (field 18). A call on a path goes to the leader of its slot, numbered in
// the session's stream like a write; a call on the root lens goes to any linked server, with
// the session in field 5 and 0 in fields 6, 7 and 10 (`methods.1`). With slice 1's empty method
// table every name is sent, and a wrong one comes back `no-such-method`.
//
// A call goes again only after an answer that it was not taken (`gap`, `retry`, `no-leader`,
// `moved`; pick 7). `unknown`, or a lost link after a copy left, is final: its number is a hole
// and it is not sent again (`stream-numbers.14`). `skipped` reads as done. Its deadline is 10 s
// from when it was made (pick 8): past it, `timeout`, outcome `refused`, if no copy left; if
// one did, card 0011 question 1's answer (owner.ts).
import { rule } from './rule.ts'
import { Refused } from './codec/num.ts'
import { type AskBody, encodeAskCall } from './codec/ask.ts'
import { callDeadline } from './owner.ts'
import { type Attempt } from './session.ts'
import { FeroError, codeName, refused } from './error.ts'
import { type Tally, pastCap } from './write.ts'

/** A call's deadline, from when it was made (pick 8; E15). */
export const CALL_MS = 10_000

/** Where a call's copy goes: a path call to its slot's leader, a root call to any linked server. */
export const callTarget = (path: boolean, leader: () => string, any: () => string): string =>
  // Off, a path call goes to any server.
  path && rule('methods.1', () => true, false) ? leader() : any()

/** Whether a call's `unknown` is final, its number a hole (`stream-numbers.14`); else it goes again. */
export const unknownIsFinal = (): boolean =>
  // Off, the call is sent again, and its number is no hole.
  rule('stream-numbers.14', () => true, false)

/** A call's method and argument, encoded once (`write-surface.2`), or a FeroError at issue. */
export const encodeCall = (resource: string, key: readonly string[], steps: number, method: string, arg: unknown, tally: Tally): AskBody | FeroError => {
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
 * What a call whose deadline passed rejects with. No copy left: `timeout`, outcome `refused`.
 * A copy left: card 0011 question 1's answer, `unknown` (A) or `timeout` with outcome `unknown`
 * and the last answer's code as its cause (B); until the owner answers, its OwnerQuestion.
 */
export const pastDeadline = (a: Attempt): Error => {
  const base = { resource: a.resource, key: a.key, attempt: { stream: a.stream.id, slot: a.slot, number: a.number, call: a.call } }
  if (!a.left) return refused('timeout', a.resource, { ...base, detail: 'no copy left the client' })
  try {
    if (callDeadline() === 'unknown') return new FeroError({ ...base, code: 'unknown', outcome: 'unknown', detail: 'no definite answer by the call\'s deadline' })
    const cause = a.last === null ? 'unknown' : (codeName(a.last) ?? 'unknown')
    return new FeroError({ ...base, code: 'timeout', outcome: 'unknown', cause, detail: 'no definite answer by the call\'s deadline' })
  } catch (e) {
    return e as Error
  }
}

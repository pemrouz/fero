// Errors (client DESIGN 2.3 step 6; API 8): every failure an app sees is a FeroError, with a
// code, an outcome and a hint that names the next call to make (`error-shape.1`).
//
// The code is one of SHAPES 11.7's 77 names. A refusal on the wire is its number (an ANSWER's
// field 3); this file names it. The outcome says whether the attempt may have committed:
// `refused`, no and never; `unknown`, maybe. It is `refused` but for block 90's codes once a
// copy left the client (the caller says which). A code of block 140 is fero's own (`no-leader`,
// `moved`, `retry`, `gap`...): the client acts on it by itself, and it never reaches app code
// but as a `timeout`'s cause (M-inside; client DESIGN 2.3).
//
// An attempt's text (the `attempt` field of a FeroError and an Ack) is its stream id in 16 hex
// digits, a dash, then its call id (SHAPES 2; client DESIGN 2.6, V5-49 item 2).
import { codeName, codeNumber } from './codec/code.ts'
import { rule } from './rule.ts'

/** What names one attempt: the stream it rides and its call id, from 1 in the stream's life (SHAPES 7.5 field 19). */
export interface AttemptName { stream: bigint, call: number }

/** A stream's 8 bytes as 16 hex digits. */
export const streamHex = (stream: bigint): string => stream.toString(16).padStart(16, '0')

/** An attempt's text: the stream in hex, a dash, the call id (SHAPES 2). */
export const attemptText = (a: AttemptName): string => `${streamHex(a.stream)}-${a.call}`

/** A refusal code's name (SHAPES 11.7). */
export type Code = string

/** Whether the attempt may have committed. */
export type Outcome = 'refused' | 'unknown'

/** One line per code the client meets in slice 1, naming the next call. Others take their block's. */
const HINTS: Readonly<Record<string, string>> = {
  'invalid-key': 'Use another key: an empty step and the names Object.prototype has cannot be stored.',
  'unencodable': 'Write plain data: null, booleans, numbers, text, arrays, bytes and plain objects, at most 60 deep; a bigint, a date or a map has no form.',
  'bad-path': 'Write a row or a field of one; the root takes no write.',
  'bad-arg': 'Leave the option or argument out: it is not built yet.',
  'bad-position': 'Pass a version as fero gave it, its text, such as ack.version.',
  'too-large': 'Write less in one write: it must fit one frame.',
  'no-rows': 'Publish with set() of a whole row, with no if, op, ttl or while: a resource opened with rows: false keeps no rows.',
  'room-too-large': 'Write a smaller room: a room write must fit one batch.',
  'no-such-method': 'Call a method the resource declares.',
  'conflict': 'Read the row, then write again with if: { version } of what you read.',
  'lapsed': 'Write again: its session lapsed before a server took it, so it never landed.',
  'absent-row': 'Write the whole row first.',
  'absent-path': 'Write the missing parent first, as an object, or with this field in it.',
  'rule': 'The check of this resource said no. The reason is the text it returned: false gives none.',
  'rule-threw': 'The check of this resource has a mistake: its server printed where.',
  'threw': 'The method threw; read its reason. Writes it made before the throw stay.',
  'closed': 'Open the resource again to write: this handle is closed.',
  'dir-held': 'Stop the server that holds the dir, or give this one a dir of its own.',
  'dir-version': 'Another version of fero wrote it. Go on with that version, or start with no rows: fero run --as <name>, or in a new dir.',
  'wrong-cluster': 'Check the name and the hosts: the server holds another resource of that name, or none.',
  'wrong-project': 'Check the project and the hosts: the server serves another project.',
}

/**
 * The hint of a `timeout` whose attempt never left the client: it did not commit, so the look at
 * the row is not needed. Its two paths, a call's deadline and a write never sent, pass it; a
 * `timeout` a server answers keeps its code's hint.
 */
export const NEVER_LEFT = 'It never left the client, so it did not commit: check that a server can be reached, then try again.'

/** What ends because `fero.drop()` removed its table (spec/DROP.md 3): `closed`, as at the app's own close(), and a hint that says so. */
export const removed = (resource: string, more: Partial<ErrorParts> = {}): FeroError =>
  new FeroError({ code: 'closed', outcome: 'refused', resource, detail: 'its table was removed', hint: `The table was removed by fero.drop(), and its rows with it. Open ${resource} again for a new, empty one.`, ...more })

/** The hint of a code: its own line, or its block's. */
export const hintOf = (code: Code): string => {
  const own = HINTS[code]
  if (own !== undefined) return own
  const n = codeNumber(code)
  if (n >= 1 && n < 50) return 'Fix the call: sent again, it fails the same way.'
  if (n >= 50 && n < 70) return 'The state said no: read the row and decide.'
  if (n >= 70 && n < 90) return 'Slow down, and try again after retryAfter.'
  if (n >= 90 && n < 100) return 'Look at the row to learn whether the attempt committed; fero did not send it again.'
  if (n >= 100 && n < 120) return 'The read or the link ended: open it again.'
  if (n >= 120 && n < 140) return 'Fix the open.'
  return 'fero acts on this code by itself.'
}

/** What a FeroError carries. `attempt` names the attempt, shown as its text. */
export interface ErrorParts {
  code: Code
  outcome: Outcome
  resource: string
  key?: readonly string[]
  attempt?: AttemptName | null
  retryAfter?: number
  /** The version the leader holds, as its text (SHAPES 3.2). */
  current?: string
  reason?: string
  cause?: Code
  path?: readonly PropertyKey[]
  hint?: string
  detail?: string
  /** On a log read's `expired`: the earliest place the log keeps, as a cursor's text (spec/LOG.md pick 3). */
  earliest?: string
}

/** Every failure fero gives app code (`error-shape.1`; API 8). */
export class FeroError extends Error {
  readonly code: Code
  /** Did it commit? 'refused': no, and it never will. 'unknown': it may have. */
  readonly outcome: Outcome
  readonly resource: string
  readonly key?: readonly string[]
  readonly retryAfter?: number
  /** The version the leader holds, as its text (SHAPES 3.2), on `conflict` and `fenced`. */
  readonly current?: string
  readonly reason?: string
  readonly cause?: Code
  readonly path?: readonly PropertyKey[]
  /** On a log read's `expired`: the earliest place the log keeps, a cursor to read from. */
  readonly earliest?: string
  /** One line: the call to make next. */
  readonly hint: string
  readonly #attempt: AttemptName | null

  constructor(p: ErrorParts) {
    // The app's own words, a check's or what its method threw, are what a log should show. A
    // reason that is this error's message already, thrown on a server, stands as it is, and one
    // the hint says, a list of methods, is not said twice.
    const head = `fero: ${p.code} (${p.outcome})`, why = p.detail ?? (p.reason === undefined || p.hint?.includes(p.reason) === true ? '' : p.reason)
    super(why === '' ? head : why.startsWith(head) ? why : `${head}: ${why}`)
    this.name = 'FeroError'
    this.code = p.code
    this.outcome = p.outcome
    this.resource = p.resource
    if (p.key !== undefined) this.key = p.key
    if (p.retryAfter !== undefined) this.retryAfter = p.retryAfter
    if (p.current !== undefined) this.current = p.current
    if (p.reason !== undefined) this.reason = p.reason
    if (p.cause !== undefined) this.cause = p.cause
    if (p.path !== undefined) this.path = p.path
    if (p.earliest !== undefined) this.earliest = p.earliest
    this.hint = p.hint ?? hintOf(p.code)
    this.#attempt = p.attempt ?? null
  }

  /** The attempt's text, or undefined when it was refused before it was an attempt. */
  get attempt(): string | undefined {
    return this.#attempt === null ? undefined : attemptText(this.#attempt)
  }
}

/** The wire's refusal as app code sees it: a FeroError with its code's name, outcome and hint. */
export const fromWire = (n: number, p: Omit<ErrorParts, 'code'>): Error =>
  // Off, the wire's number passes through as it came, with no name, outcome or hint.
  rule('error-shape.1', () => true, false)
    ? new FeroError({ ...p, code: codeName(n) ?? `code ${n}` })
    : Object.assign(new Error(`fero: code ${n}`), { code: n })

/** A refusal made in the client: at issue, or by its own clock. */
export const refused = (code: Code, resource: string, more: Omit<ErrorParts, 'code' | 'outcome' | 'resource'> = {}): FeroError =>
  new FeroError({ ...more, code, outcome: 'refused', resource })

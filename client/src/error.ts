// Errors (client DESIGN 2.3 step 6; API 8): every failure an app sees is a FeroError, with a
// code, an outcome and a hint that names the next call to make (`error-shape.1`).
//
// The code is one of SHAPES 11.7's 77 names. A refusal on the wire is its number (an ANSWER's
// field 3); this file names it. The outcome says whether the attempt may have committed:
// `refused`, no and never; `unknown`, maybe. It is `refused` but for block 90's codes once a
// copy left the client (the caller says which). A code of block 140 is fero's own (`no-leader`,
// `moved`, `retry`, `gap`...): the client acts on it by itself, and it never reaches app code
// but as a `timeout`'s cause (M-inside; client DESIGN 2.12 pick 17).
//
// An attempt's text (the `attempt` field of a FeroError and an Ack) is its stream id in 16 hex
// digits, a dash, then its call id (SHAPES 2; client DESIGN 2.6, V5-49 item 2).
import { rule } from './rule.ts'

/** What names one attempt: the stream it rides and its call id, from 1 in the stream's life (SHAPES 7.5 field 19). */
export interface AttemptName { stream: bigint, call: number }

/** A stream's 8 bytes as 16 hex digits. */
export const streamHex = (stream: bigint): string => stream.toString(16).padStart(16, '0')

/** An attempt's text: the stream in hex, a dash, the call id (SHAPES 2). */
export const attemptText = (a: AttemptName): string => `${streamHex(a.stream)}-${a.call}`

/** SHAPES 11.7's names, by number. */
const NAMES: Readonly<Record<number, string>> = {
  1: 'invalid-key', 2: 'unencodable', 3: 'bad-key', 4: 'bad-path', 5: 'bad-shape', 6: 'bad-name', 7: 'bad-arg',
  8: 'field-ttl', 9: 'bad-target', 10: 'bad-position', 11: 'too-large', 12: 'room-too-large', 13: 'cross-partition',
  14: 'no-rows', 15: 'absent-row', 16: 'absent-path', 17: 'sparse-hole', 18: 'schema', 19: 'invalid', 20: 'methods-only',
  21: 'forbidden', 22: 'no-such-method', 23: 'derived', 24: 'too-many-outputs', 25: 'stale-client', 26: 'no-undo',
  50: 'conflict', 51: 'fenced', 52: 'rule', 53: 'rule-threw', 54: 'rule-timeout', 55: 'call-diverged', 56: 'threw',
  57: 'locked', 58: 'limited', 59: 'no-answerer', 60: 'lapsed',
  70: 'read-only', 71: 'disk-full', 72: 'backpressure', 73: 'too-many-views', 74: 'too-many-keys', 75: 'busy',
  90: 'timeout', 91: 'unknown', 92: 'destroyed', 93: 'restored',
  100: 'not-held', 101: 'not-ready', 102: 'ended', 103: 'aborted', 104: 'expired', 105: 'bad-cursor', 106: 'redeployed',
  107: 'view-too-big', 108: 'scan-lost', 109: 'schema-changed',
  120: 'config', 121: 'config-differs', 122: 'dir-held', 123: 'wrong-project', 124: 'wrong-cluster', 125: 'bucket-collision',
  126: 'no-server-here', 127: 'unbound', 128: 'admin-only', 129: 'dir-condemned', 130: 'group-tainted', 131: 'dir-version',
  132: 'journal-unreadable',
  140: 'no-leader', 141: 'moved', 142: 'retry', 143: 'end', 144: 'gap', 145: 'stale-attempt', 146: 'empty',
}

/** A refusal code's name (SHAPES 11.7). */
export type Code = string

/** The numbers of the codes the client acts on. */
export const DONE = 0
export const CONFLICT = 50
export const ABSENT_ROW = 15
export const BAD_KEY = 3
export const BAD_SHAPE = 5
export const SPARSE_HOLE = 17
export const TIMEOUT = 90
export const UNKNOWN = 91
export const WRONG_CLUSTER = 124
export const NO_LEADER = 140
export const MOVED = 141
export const RETRY = 142
export const END = 143
export const GAP = 144
export const STALE_ATTEMPT = 145
export const EMPTY = 146

/** A code's name, or null for a number 11.7 does not name. */
export const codeName = (n: number): Code | null => NAMES[n] ?? null

const NUMBERS: ReadonlyMap<string, number> = new Map(Object.entries(NAMES).map(([n, name]) => [name, Number(n)]))

/** A code's number, or -1 for a name 11.7 does not hold. */
export const codeNumber = (code: Code): number => NUMBERS.get(code) ?? -1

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
  'room-too-large': 'Write a smaller room: a room write must fit one batch.',
  'no-such-method': 'Call a method the resource declares.',
  'conflict': 'Read the row, then write again with if: { version } of what you read.',
  'lapsed': 'Write again: its session lapsed before a server took it, so it never landed.',
  'absent-row': 'Write the whole row first.',
  'threw': 'The method threw; read its reason. Writes it made before the throw stay.',
  'timeout': 'Look at the row to learn whether the attempt committed; fero did not send it again.',
  'unknown': 'Look at the row to learn whether the attempt committed; fero did not send it again.',
  'destroyed': 'Open the resource again to write: this handle is destroyed.',
  'config': 'Fix the open\'s options: a client takes hosts and server: false.',
  'wrong-cluster': 'Check the name and the hosts: the server holds another resource of that name, or none.',
  'wrong-project': 'Check the project and the hosts: the server serves another project.',
}

/**
 * The hint of a `timeout` whose attempt never left the client: it did not commit, so the look at
 * the row is not needed. Its two paths, a call's deadline and a write never sent, pass it; a
 * `timeout` a server answers keeps its code's hint.
 */
export const NEVER_LEFT = 'It never left the client, so it did not commit: check that a server can be reached, then try again.'

/** The hint of a code: its own line, or its block's. */
export const hintOf = (code: Code): string => {
  const own = HINTS[code]
  if (own !== undefined) return own
  const n = codeNumber(code)
  if (n >= 1 && n < 50) return 'Fix the call: sent again, it fails the same way.'
  if (n >= 50 && n < 70) return 'The state said no: read the row and decide.'
  if (n >= 70 && n < 90) return 'Slow down, and try again after retryAfter.'
  if (n >= 90 && n < 100) return 'Look at the row to learn whether the attempt committed.'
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
  /** One line: the call to make next. */
  readonly hint: string
  readonly #attempt: AttemptName | null

  constructor(p: ErrorParts) {
    super(`fero: ${p.code} (${p.outcome})${p.detail === undefined ? '' : `: ${p.detail}`}`)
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

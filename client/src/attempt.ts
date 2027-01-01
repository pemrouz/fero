// One attempt (client DESIGN 2.4): what the client keeps of a write, a bare mark or a call from its
// issue to its end, the numbers each of its copies carries, and the rows of 2.4's table that are a
// stream's. attempts.ts drives it; the routing is route.ts's.
import { rule } from './rule.ts'
import { type AskBody, type AskNumbers } from './codec/ask.ts'
import { type Step } from './codec/change.ts'
import { METHODS_ONLY, TOO_LARGE } from './codec/code.ts'
import { type AttemptName, type FeroError } from './error.ts'
import { type Stream } from './stream.ts'

/** What an attempt is: a write, a deriver's bare mark, or a call. */
export type AttemptKind = 'write' | 'mark' | 'call'

/**
 * Where an attempt stands: made; waiting in the queue's line, its number not kept yet (`line`;
 * spec/SURFACE.md 5.19 pick 12); waiting for its session's register to be `done` (`lease`; 5.17
 * pick 2); waiting for its group's grant (`grant`; 5.19 pick 8); waiting for its link to come up;
 * a copy out; to go again at `at`; or ended.
 */
export type AttemptState = 'new' | 'line' | 'lease' | 'grant' | 'wait' | 'out' | 'again' | 'done'

/**
 * A group's grant (spec/SURFACE.md 5.19 picks 7 and 8): the most writes the client keeps out
 * there, the last a server handed; the writes that hold a place, from their first copy to their
 * end; and the attempts that wait for one, in the order they came.
 */
export interface Grant { most: number, out: number, readonly waiting: Attempt[] }

/**
 * One attempt (client DESIGN, Words): one write, bare mark or call, encoded once at issue and
 * sent as copies. The fields its routing and links need are its own. Its stream, number, call id,
 * life and name are fixed at issue, but for a tied write with no copy sent when its session moved
 * on, and each attempt behind it in its slot: it goes under the new session instead
 * (spec/SURFACE.md 5.17 pick 2; `Attempts.moved`).
 */
export interface Attempt {
  readonly kind: AttemptKind
  stream: Stream
  /** The slot of its partition (a bare mark's output slot); null for a root call. */
  readonly slot: number | null
  /** Its number in the stream; 0 for a root call. */
  number: bigint
  /** Its call id: the stream's count of its attempts in this life, from 1 (SHAPES 7.5 field 19). */
  call: number
  /** The stream's life it was made in. */
  life: number
  /** Bit 6: a deriver's marked write, or a bare mark. */
  readonly marked: boolean
  /** The item or the call's method and argument, encoded once (`write-surface.2`). */
  readonly body: AskBody
  /** A call's path (SHAPES 7.5 field 12): its row key, then its field path. Empty for a write. */
  readonly rows: readonly Step[]
  readonly path: readonly Step[]
  /** The key app code named, for its Ack and FeroError; a batch's first item's. */
  readonly key: readonly string[]
  /**
   * A batch's items' keys, in its order, one `Ack` each (spec/SURFACE.md 5.8 pick 2); absent on
   * any other attempt. A refused batch's FeroError names its refused item's (5.8 pick 12).
   */
  readonly items?: readonly (readonly string[])[] | undefined
  /** What names it in an Ack and a FeroError (SHAPES 2). */
  name: AttemptName
  /** The resource's name. */
  readonly resource: string
  /** The handle that issued it, if one did: its close() answers it (`open.6`). */
  readonly holder: object | null
  /** On the client's clock, when a call ends with no definite answer, and a write no copy of which left. */
  readonly until: number
  /** Whether `until` is its caller's `timeout`, and its handle waits still: past it a write's handle ends though a copy left. */
  timed: boolean
  /** Whether it is a call made with `retry`: lost with its server or its link, it is asked anew (`methods.11`). */
  readonly retry: boolean
  /**
   * Its encoded bytes while it waits in the client's queue of app writes (`write-surface.12`);
   * -1 when it does not count there, or waits no more.
   */
  queued: number
  /** The grant of its group it holds a place under, or waits for in `grant`; null for none. */
  place: Grant | null
  /** Copies put on a link; the latest is `copies - 1`. */
  copies: number
  state: AttemptState
  /** When an attempt in 'again' goes, or when a write's copy out goes again with no answer. */
  at: number
  /** The link it waits on, in 'wait': a copy is put only on a link that is up. */
  wait: number | null
  /** Whether any copy left the client (a link's frame took it), an ask before it of its call too. */
  left: boolean
  /** Whether the latest copy was answered that it was not taken (`retry`, `no-leader`, `moved`, `gap`). */
  clear: boolean
  /** Whether a copy before the latest, or a lost ask of its call, may have been taken: no answer said it was not. */
  unsure: boolean
  /** The servers that refused it `wrong-cluster`, as no table of theirs, made at the first: once each has, it ends (`Routes.refused`). */
  refused: Set<string> | null
  /** The code of its last answer, for question 1's (B). */
  last: number | null
  /** A root call's turn through its resource's seeds while no link is up: each lost link turns it (2.4, "Routing"). */
  turn: number
  /** The server a root call goes to next, as a server that lost the table said (spec/DISK.md 2.6); null for any. */
  where: string | null
  /** While it holds true, the attempt waits to go: a log reader not open yet (`changes.1`). */
  held?: (() => boolean) | null
  /** A deriver's write whose `from` was a log entry: that entry's reader (`srchi-marks.13`). */
  reader?: unknown
  /** A call's method, for `f.cluster.writes`. */
  readonly method?: string | undefined
  /** What its caller was told while nobody could say how it ends, its answer still to come: a write's past its `timeout`. */
  told: FeroError | null
  /** Ends its handle. */
  readonly end: (ok: boolean, value: unknown) => void
}

/** A copy's stream and numbers (SHAPES 7.5 fields 5, 6, 7 and 10), as they stand when it is put. */
export const numbersOf = (a: Attempt): AskNumbers => {
  const s = a.stream
  if (a.slot === null) return { stream: s.id, number: 0, floor: 0, before: 0 }
  const floor = s.floor(a.resource, a.slot, a.number)
  const before = s.before(a.resource, a.slot, a.number)
  if (s.mark) return { mark: true, stream: s.id, number: a.number, floor, before }
  return { stream: s.id, number: Number(a.number), floor: Number(floor), before: Number(before) }
}

/** Whether an answer names the attempt's latest copy, the only one taken (`client-sessions.1`). */
export const isLatest = (copy: number, a: Attempt): boolean =>
  // Off, any copy's answer is taken.
  rule('client-sessions.1', () => copy === a.copies - 1, true)

/**
 * Whether a refusal adds no record on any copy (the server page's 2.5): a not-now code (70 to
 * 89), which the leader gives before it reads the stream table, and `methods-only`, which any
 * server gives before it looks for a leader (`write-surface.14`). Not `bad-shape`: since V5-50
 * the kernel answers it for a field write below bytes (`shape-rule.3`) and logs it on a resend,
 * as any final refusal (`client-sessions.7`), so it reads as `conflict` does.
 */
export const neverLogged = (code: number): boolean => (code >= 70 && code < 90) || code === METHODS_ONLY

/**
 * Whether a refusal on `copy` was left out of the log, so its number is a hole: a first send's
 * refusal (`client-sessions.7`'s writer half); and on any copy a refusal never logged, or a call's
 * `too-large`, whose record no batch can hold (spec/SHELL.md 2.6). Any other refusal on a later
 * copy is logged. A deriver's stream passes over no hole (`Stream.settle`), so it needs no word on
 * the refusals a marked write is logged with on every copy (`srchi-marks.6`).
 */
export const leftOut = (copy: number, a: Attempt, code: number): boolean =>
  // Off, no refusal leaves a hole.
  rule('client-sessions.7', () => copy === 0 || neverLogged(code) || (a.kind === 'call' && code === TOO_LARGE), false)

/** Whether `b` is before `a` in its stream, resource and slot, so no leader takes `a` until it took `b`, or `b` is a hole. */
export const before = (b: Attempt, a: Attempt): boolean =>
  b.number < a.number && b.stream === a.stream && b.resource === a.resource && b.slot === a.slot

/**
 * On `gap` for `a`, the attempts that go again with it, in order (`stream-numbers.6`'s writer
 * half): every lower open write or bare mark of its stream, its resource and its slot, whether
 * its copy is out or it waits to go again. A call whose copy is out is not sent again: a leader
 * may have taken it. `open` is the client's open attempts, in the order made.
 */
export const gapAgain = (a: Attempt, open: readonly Attempt[]): Attempt[] =>
  // Off, only the refused attempt goes again.
  rule('stream-numbers.6', () => open.filter((b) => before(b, a) && (b.state === 'again' || (b.state === 'out' && b.kind !== 'call'))), [])

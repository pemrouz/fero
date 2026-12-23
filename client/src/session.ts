// A writer's stream (client DESIGN 2.4): a session's, or one whose caller names its id and
// numbers (a deriver's reader, bit 63 set; client DESIGN 2.4). The stream id with the slot of
// the ask's partition names one stream (SHAPES 7.5 field 5) in one resource: each resource has
// its own groups and their own stream tables (the server page's 2.4; the kernel's streams.rs),
// so two resources that share a session share its id and nothing else. A stream here keeps its
// numbers per resource and slot.
//
// Per resource and slot a stream keeps the last number it made, its open numbers (made, with no final
// answer yet), and the made numbers a later number before may name: those at or above the
// lowest open one, and the highest one below it. A hole, a number that will never be in the
// log, is taken out of that list, so no later ask names it as its number before and meets
// `gap` for ever (`stream-numbers.2`). Each copy works its numbers out again: the number
// before (field 10) and the floor (field 7), since a number can become a hole between copies.
//
// Numbers are bigints here, so one code holds a session's (made here, from 1) and a caller's,
// which may be marks past 2^53 (client DESIGN 3.3). A plain stream's go out as
// JavaScript numbers (`numbersOf`).
//
// This file knows no link: it gives each copy's numbers and reads the rows of 2.4's table that
// are a stream's, so a server's own asks can take the same code down the line (the server
// page's S5a). The routing is attempts.ts's and route.ts's.
import { rule } from './rule.ts'
import { randomBytes } from './world.ts'
import { type AskBody, type AskNumbers } from './codec/ask.ts'
import { type Step } from './codec/change.ts'
import { isMarkStream } from './codec/record.ts'
import { ABSENT_ROW, BAD_KEY, BAD_SHAPE, CONFLICT, SPARSE_HOLE } from './codec/code.ts'
import { type AttemptName, type FeroError, streamHex } from './error.ts'

/** Per resource and slot: what a stream keeps. Each list rises. */
interface Slot { last: bigint, open: bigint[], made: bigint[] }

/**
 * Puts `n` into a rising list. Numbers are made rising (`take`, and `give`, which refuses one not
 * past the last), so `n` goes at the end, pushed, where the search from the end would stop; any
 * other goes in where it belongs (spec/SURFACE.md 5.12, item 3: a splice made a new array each
 * call).
 */
const add = (list: bigint[], n: bigint): void => {
  let i = list.length
  if (i === 0 || (list[i - 1] as bigint) <= n) {
    list.push(n)
    return
  }
  while (i > 0 && (list[i - 1] as bigint) > n) i--
  list.splice(i, 0, n)
}

/** Takes one `n` out of a list, if there. */
const drop = (list: bigint[], n: bigint): void => {
  const i = list.indexOf(n)
  if (i >= 0) list.splice(i, 1)
}

/** Refuses a stream id that is not 8 bytes, as a bigint (SHAPES 7.5 field 5). */
const checkId = (id: bigint): void => {
  if (!(typeof id === 'bigint' && id >= 0n && id < 1n << 64n)) throw new RangeError('fero: a stream id is 8 bytes, a bigint')
}

/** A writer's stream: a session's, or a caller-supplied one. */
export class Stream {
  /** The stream's 8 bytes (SHAPES 7.5 field 5). */
  id: bigint
  /** Whether its numbers are a deriver's marks: bit 63 of its id. Read at every write, so kept. */
  mark: boolean
  /** Whether its caller gives its numbers (2.4, "A stream the caller gives"); else this stream makes them, from 1. */
  readonly given: boolean
  /** Its count of its attempts in this life: each attempt's call id (SHAPES 2, 7.5 field 19). */
  calls = 0
  /** Its count of lives: an attempt of an older life is ended, never sent under the new id. */
  life = 0
  /** Told at each new life: the client ends the old life's open attempts. */
  onLife: (() => void) | null = null
  /** Asked before a new life takes `next` as its id: the client refuses an id one of its streams holds. */
  onId: ((next: bigint) => void) | null = null
  /** Per resource, per slot. */
  #slots = new Map<string, Map<number, Slot>>()
  /** Per resource and slot, the last number of the life before this one. */
  #prior = new Map<string, Map<number, bigint>>()

  constructor(id: bigint, given: boolean) {
    checkId(id)
    this.id = id
    this.mark = isMarkStream(id)
    this.given = given
  }

  #slot(res: string, slot: number): Slot {
    let slots = this.#slots.get(res)
    if (slots === undefined) {
      slots = new Map()
      this.#slots.set(res, slots)
    }
    let s = slots.get(slot)
    if (s === undefined) {
      s = { last: 0n, open: [], made: [] }
      slots.set(slot, s)
    }
    return s
  }

  /** A session's next number in resource `res`'s `slot`, taken at issue, rising in the order made (`stream-numbers.1`). */
  take(res: string, slot: number): bigint {
    const s = this.#slot(res, slot)
    // Off, the last number is used again.
    const n = rule('stream-numbers.1', () => s.last + 1n, s.last)
    s.last = n
    add(s.open, n)
    add(s.made, n)
    return n
  }

  /** A caller's number in resource `res`'s `slot`: it must rise past every number this life made there. */
  give(res: string, slot: number, n: bigint): void {
    const s = this.#slot(res, slot)
    if (!(typeof n === 'bigint' && n > 0n && n < 1n << 64n)) throw new RangeError('fero: a caller\'s number is a bigint from 1 below 2^64')
    // A plain stream's numbers go out as JavaScript numbers (client DESIGN 3.3), so one at 2^53
    // or past it could never be put: refused here, never in a drain.
    if (!this.mark && n >= 1n << 53n) throw new RangeError('fero: a caller\'s number on a plain stream is below 2^53')
    if (n <= s.last) throw new RangeError(`fero: a caller's number must rise in its slot: ${n} after ${s.last}`)
    s.last = n
    add(s.open, n)
    add(s.made, n)
  }

  /**
   * The number before `n` in resource `res`'s `slot` (SHAPES 7.5 field 10): the highest number
   * this life made below it that is not a hole, else 0, as at a life's first ask to the slot.
   */
  before(res: string, slot: number, n: bigint): bigint {
    const s = this.#slot(res, slot)
    // Off, the number less 1, holes and skips ignored.
    return rule('stream-numbers.2', () => {
      let b: bigint | null = null
      for (const m of s.made) {
        if (m >= n) break
        b = m
      }
      // Off, a new life names its old life's last number in the slot.
      return b ?? rule('stream-numbers.3', () => 0n, this.#prior.get(res)?.get(slot) ?? 0n)
    }, n - 1n)
  }

  /** The floor of `n` in resource `res`'s `slot` (SHAPES 7.5 field 7): the lowest open number, so at most `n`. */
  floor(res: string, slot: number, n: bigint): bigint {
    const s = this.#slot(res, slot)
    // Off, the floor is the ask's own number.
    return rule('stream-numbers.9', () => {
      const low = s.open[0]
      return low !== undefined && low < n ? low : n
    }, n)
  }

  /** `n` in resource `res`'s `slot` takes its final answer; a hole when it will never be in the log. */
  settle(res: string, slot: number, n: bigint, hole: boolean): void {
    const s = this.#slot(res, slot)
    drop(s.open, n)
    if (hole) drop(s.made, n)
    // Keep the made numbers at or above the lowest open one, and the highest below it.
    const low = s.open[0]
    let i = 0
    while (i < s.made.length && (low === undefined || (s.made[i] as bigint) < low)) i++
    if (i > 1) s.made.splice(0, i - 1)
  }

  /** The open numbers of resource `res`'s `slot`, lowest first. */
  open(res: string, slot: number): readonly bigint[] { return this.#slot(res, slot).open }

  /**
   * A new life under a new id: its numbers are forgotten, and each slot's first ask names 0
   * before it (`stream-numbers.3`). The old life's open attempts end `unknown` (2.4): none goes
   * out under the new id, where its number could be one the new life gives again. A caller's
   * stream may keep its id, as a deriver's does in every life (2.15): its count of
   * attempts then goes on, so no two attempts of the id share a text (SHAPES 2).
   */
  newLife(id: bigint): void {
    checkId(id)
    const same = id === this.id
    if (same && !this.given) throw new RangeError('fero: a session\'s new life takes a new id')
    this.onId?.(id)
    this.#prior.clear()
    for (const [res, slots] of this.#slots) this.#prior.set(res, new Map([...slots].map(([slot, s]) => [slot, s.last])))
    this.#slots.clear()
    this.id = id
    this.mark = isMarkStream(id)
    if (!same) this.calls = 0
    this.life++
    this.onLife?.()
  }
}

/** The id the last session took in this heap, which every process of a world shares. */
let lastId: bigint | null = null

/** 8 bytes from the world's ids, bit 63 cleared, which marks a deriver's stream (SHAPES question 5). */
const freshId = (): bigint => {
  const b = randomBytes(8)
  b[7] = (b[7] as number) & 0x7f
  let id = 0n
  for (let i = 7; i >= 0; i--) id = (id << 8n) | BigInt(b[i] as number)
  return id
}

/** A new session's id: new for each life of a process (`client-sessions.2`). */
export const sessionId = (): bigint => {
  // Off, the last life's id is kept.
  const fresh = rule('client-sessions.2', () => true, false)
  const id = fresh || lastId === null ? freshId() : lastId
  lastId = id
  return id
}

/**
 * A client's streams: the session now, the past sessions with an attempt still open, and those its
 * callers name. One id is held by one stream at a time, so no two attempts of the client share an
 * attempt's text, the stream and the call id (SHAPES 2; V5-49 item 2).
 */
export class Streams {
  readonly #ids = new Set<bigint>()
  /** Its own streams, whose ids `#ids` keeps apart: an attempt rides only one of them. */
  readonly #mine = new WeakSet<Stream>()
  readonly #onLife: () => void
  /** Past sessions, each let go once no attempt of it is open (2.7). */
  #past: Stream[] = []
  /** The session now: a lapse gives a new one (2.7). */
  session: Stream

  /** `onLife` is told at each new life of a stream: the old life's open attempts end. */
  constructor(onLife: () => void) {
    this.#onLife = onLife
    this.session = this.add(new Stream(sessionId(), false))
  }

  /** How many ids are held apart, past sessions not yet let go among them. */
  get size(): number { return this.#ids.size }

  /** Whether `s` is one of them. */
  has(s: Stream): boolean { return this.#mine.has(s) }

  /** Takes `s` as one of them. */
  add(s: Stream): Stream {
    if (this.#ids.has(s.id)) throw new RangeError(`fero: stream ${streamHex(s.id)} is held by another stream of this client`)
    this.#ids.add(s.id)
    this.#mine.add(s)
    s.onId = (next) => {
      if (next === s.id) return
      if (this.#ids.has(next)) throw new RangeError(`fero: stream ${streamHex(next)} is held by a stream of this client; a new life takes a new id`)
      this.#ids.delete(s.id)
      this.#ids.add(next)
    }
    s.onLife = this.#onLife
    return s
  }

  /**
   * A new session, which every later attempt takes. The old stream stays, with its id, numbers
   * and holes, while an attempt of it is open, and is let go after (2.7). Gives the old.
   */
  renew(): Stream {
    const old = this.session
    this.session = this.add(new Stream(sessionId(), false))
    this.#past.push(old)
    return old
  }

  /** Lets go each past session that no open attempt rides. */
  letGo(rides: (s: Stream) => boolean): void {
    if (this.#past.length === 0) return
    this.#past = this.#past.filter((s) => {
      if (rides(s)) return true
      this.#ids.delete(s.id)
      return false
    })
  }
}

/** What an attempt is: a write, a deriver's bare mark, or a call. */
export type AttemptKind = 'write' | 'mark' | 'call'

/**
 * Where an attempt stands: made; waiting for its link to come up; a copy out; to go again at
 * `at`; or ended.
 */
export type AttemptState = 'new' | 'wait' | 'out' | 'again' | 'done'

/**
 * One attempt (client DESIGN, Words): one write, bare mark or call, encoded once at issue and
 * sent as copies. attempts.ts drives it; the fields its routing and links need are its own.
 */
export interface Attempt {
  readonly kind: AttemptKind
  readonly stream: Stream
  /** The slot of its partition (a bare mark's output slot); null for a root call. */
  readonly slot: number | null
  /** Its number in the stream; 0 for a root call. */
  readonly number: bigint
  /** Its call id: the stream's count of its attempts in this life, from 1 (SHAPES 7.5 field 19). */
  readonly call: number
  /** The stream's life it was made in. */
  readonly life: number
  /** Bit 6: a deriver's marked write, or a bare mark. */
  readonly marked: boolean
  /** The item or the call's method and argument, encoded once (`write-surface.2`). */
  readonly body: AskBody
  /** Encodes `body` from what was issued: called again only by `write-surface.2`'s off form. */
  readonly encode: () => AskBody | FeroError
  /** A call's path (SHAPES 7.5 field 12): its row key, then its field path. Empty for a write. */
  readonly rows: readonly Step[]
  readonly path: readonly Step[]
  /** The key app code named, for its Ack and FeroError; a batch's first item's. */
  readonly key: readonly string[]
  /**
   * A batch's items' keys, in its order, one `Ack` each (spec/SURFACE.md 5.8 pick 2); absent on
   * any other attempt. A batch's FeroError names no key (7.3 item 15).
   */
  readonly items?: readonly (readonly string[])[] | undefined
  /** What names it in an Ack and a FeroError, fixed at issue (SHAPES 2). */
  readonly name: AttemptName
  /** The resource's name. */
  readonly resource: string
  /** The handle that issued it, if one did: its destroy() answers it (`open.6`). */
  readonly holder: object | null
  /** When it was made, on the client's clock. */
  readonly made: number
  /**
   * Its encoded bytes while it waits in the client's queue of app writes (`write-surface.12`);
   * -1 when it does not count there, or waits no more.
   */
  queued: number
  /** Copies put on a link; the latest is `copies - 1`. */
  copies: number
  state: AttemptState
  /** When an attempt in 'again' goes, or when a write's copy out goes again with no answer. */
  at: number
  /** The link it waits on, in 'wait': a copy is put only on a link that is up. */
  wait: number | null
  /** Whether any copy left the client (a link's frame took it). */
  left: boolean
  /** Whether the latest copy was answered that it was not taken (`retry`, `no-leader`, `moved`, `gap`). */
  clear: boolean
  /** Whether a copy before the latest left and may have been taken: no answer said it was not. */
  unsure: boolean
  /** The code of its last answer, for question 1's (B). */
  last: number | null
  /** A root call's turn through its resource's seeds while no link is up: each lost link turns it (2.4, "Routing"). */
  turn: number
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
 * 89), which the leader gives before it reads the stream table. Not `bad-shape`: since V5-50
 * the kernel answers it for a field write below bytes (`shape-rule.3`) and logs it on a resend,
 * as any final refusal (`client-sessions.7`), so it reads as `conflict` does.
 */
export const neverLogged = (code: number): boolean => code >= 70 && code < 90

/**
 * Whether a refusal on `copy` was left out of the log, so its number is a hole: a first send's
 * refusal (`client-sessions.7`'s writer half), but a marked write's refusal on the row, `conflict`,
 * `absent-row` or a shape check's `bad-shape` (`shape-rule.3`; since V5-59 also `shape-rule.2`'s),
 * `bad-key` or `sparse-hole` (`shape-rule.2`, V5-59), which is logged on every copy
 * (`srchi-marks.6`); and on any copy a refusal never logged. Any other
 * refusal on a later copy is logged.
 */
export const leftOut = (copy: number, a: Attempt, code: number): boolean =>
  // Off, no refusal leaves a hole.
  rule('client-sessions.7', () => (copy === 0 && !(a.marked && onTheRow(code))) || neverLogged(code), false)

/** The refusals the kernel logs for a marked write on every copy (`srchi-marks.6`): on the row, or a shape check's. */
const onTheRow = (code: number): boolean =>
  code === CONFLICT || code === ABSENT_ROW || code === BAD_SHAPE || code === BAD_KEY || code === SPARSE_HOLE

/**
 * On `gap` for `a`, the attempts that go again with it, in order (`stream-numbers.6`'s writer
 * half): every lower open write or bare mark of its stream, its resource and its slot, whether
 * its copy is out or it waits to go again. A call whose copy is out is not sent again: a leader
 * may have taken it. `open` is the client's open attempts, in the order made.
 */
export const gapAgain = (a: Attempt, open: readonly Attempt[]): Attempt[] =>
  // Off, only the refused attempt goes again.
  rule('stream-numbers.6', () => open.filter((b) => b !== a && b.stream === a.stream && b.resource === a.resource && b.slot === a.slot
    && b.number < a.number && (b.state === 'again' || (b.state === 'out' && b.kind !== 'call'))), [])

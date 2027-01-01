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
// `gap` for ever (`stream-numbers.2`); a deriver's stays in (`settle`). Each copy works its numbers
// out again: the number before (field 10) and the floor (field 7), since a number can become a
// hole between copies.
//
// Numbers are bigints here, so one code holds a session's (made here, from 1) and a caller's,
// which may be marks past 2^53 (client DESIGN 3.3). A plain stream's go out as
// JavaScript numbers (`numbersOf`, attempt.ts).
//
// This file knows no link and no attempt, so a server's own asks take the same code down the line
// (the server page's 2.9).
import { rule } from './rule.ts'
import { randomBytes } from './world.ts'
import { type SlotAt } from './codec/cursor.ts'
import { sameBytes } from './codec/num.ts'
import { isMarkStream } from './codec/record.ts'
import { streamHex } from './error.ts'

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
  /** The session that took over at this one's lapse (2.7); null for the session now, and any other stream. */
  after: Stream | null = null
  /** Told at each new life: the client ends the old life's open attempts. */
  onLife: (() => void) | null = null
  /** Asked before a new life takes `next` as its id: the client refuses an id one of its streams holds. */
  onId: ((next: bigint) => void) | null = null
  /**
   * Told as each of its attempts ends, by a handler's run (spec/METHODS.md pick 20): where it wrote,
   * null where it may have written more than its answer says; and whether it was a call.
   */
  onWrote: ((places: readonly SlotAt[] | null, call: boolean) => void) | null = null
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

  /**
   * A caller's number in resource `res`'s `slot`: it must rise past every number this life made
   * there. Not `kept`, it is checked and none below it can be given, but it is not made yet: a
   * write that waits in the queue's line keeps it as it leaves (spec/SURFACE.md 5.19 pick 12).
   */
  give(res: string, slot: number, n: bigint, kept = true): void {
    const s = this.#slot(res, slot)
    if (!(typeof n === 'bigint' && n > 0n && n < 1n << 64n)) throw new RangeError('fero: a caller\'s number is a bigint from 1 below 2^64')
    // A plain stream's numbers go out as JavaScript numbers (client DESIGN 3.3), so one at 2^53
    // or past it could never be put: refused here, never in a drain.
    if (!this.mark && n >= 1n << 53n) throw new RangeError('fero: a caller\'s number on a plain stream is below 2^53')
    if (n <= s.last) throw new RangeError(`fero: a caller's number must rise in its slot: ${n} after ${s.last}`)
    s.last = n
    if (kept) this.keep(res, slot, n)
  }

  /** A number given before, made now. */
  keep(res: string, slot: number, n: bigint): void {
    const s = this.#slot(res, slot)
    add(s.open, n)
    add(s.made, n)
  }

  /**
   * The number before `n` in resource `res`'s `slot` (SHAPES 7.5 field 10): the highest number
   * this life made below it that is not a hole (a deriver's, hole or not), else 0, as at a life's
   * first ask to the slot.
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

  /**
   * `n` in resource `res`'s `slot` takes its final answer; a hole when it will never be in the log.
   * A deriver's next life makes the write again under the same number, so its later writes go on
   * naming the hole and none lands past it, which would make the write a repeat (`stream-numbers.2`).
   */
  settle(res: string, slot: number, n: bigint, hole: boolean): void {
    const s = this.#slot(res, slot)
    drop(s.open, n)
    if (hole && !this.mark) drop(s.made, n)
    // Keep the made numbers at or above the lowest open one, and the highest below it.
    const low = s.open[0]
    let i = 0
    while (i < s.made.length && (low === undefined || (s.made[i] as bigint) < low)) i++
    if (i > 1) s.made.splice(0, i - 1)
  }

  /**
   * The name `res` is another table's now (spec/DROP.md 3), whose log has no number of this stream:
   * each slot's first ask there names 0 before it, as a new life's does. An open number keeps.
   */
  anew(res: string): void { for (const s of this.#slots.get(res)?.values() ?? []) s.made = [...s.open] }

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
export const freshStreamId = (): bigint => {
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
  const id = fresh || lastId === null ? freshStreamId() : lastId
  lastId = id
  return id
}

/**
 * A client's streams: the session now, the past ones with an attempt still open, and those its
 * callers name. One id is held by one stream at a time, so no two attempts of the client share an
 * attempt's text, the stream and the call id (SHAPES 2; V5-49 item 2).
 */
export class Streams {
  readonly #ids = new Set<bigint>()
  /** Its own streams, whose ids `#ids` keeps apart: an attempt rides only one of them. */
  readonly #mine = new Set<Stream>()
  /** The id each name's table had when it was last learned: another is another table (spec/DROP.md 3). */
  readonly #tables = new Map<string, Uint8Array>()
  readonly #onLife: () => void
  /** Past sessions, and streams their callers ended, each let go once no attempt of it is open (2.7). */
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

  /** The table of `name` is the one of `id`: where it was another, no stream has a number there yet. */
  table(name: string, id: Uint8Array): void {
    const had = this.#tables.get(name)
    if (had !== undefined && (had === id || sameBytes(had, id))) return
    this.#tables.set(name, id)
    if (had !== undefined) for (const s of this.#mine) s.anew(name)
  }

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
    old.after = this.session
    this.#past.push(old)
    return old
  }

  /** No later ask rides `s`: it is let go once no open attempt does. */
  over(s: Stream): void { this.#past.push(s) }

  /** Lets go each past stream that no open attempt rides. */
  letGo(rides: (s: Stream) => boolean): void {
    if (this.#past.length === 0) return
    this.#past = this.#past.filter((s) => {
      if (rides(s)) return true
      this.#ids.delete(s.id)
      this.#mine.delete(s)
      return false
    })
  }
}

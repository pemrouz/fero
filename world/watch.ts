// The frames a world client sends and is handed, read apart from the client's own read, for
// M-flow and M-time (client DESIGN 5.1). The endpoint hands the watch each frame on the client's
// own links: what the client sends after its step's drain, and what the world hands it before the
// client reads it. The watch reads each with the client's codec and keeps, per link and sub
// number, each `SUB` and `END` the client sends and each `SNAP`, `DELTA` and `END` it is handed. A
// frame it cannot read is a fault of its own; the client reads the same bytes and faults first on
// one it cannot read, so a fault here is the two reads parting.
//
// It also keeps three things of the client's writes:
// - each lease write, a write of its stream's own row in `#sessions`: the tick it was made, its
//   first copy's tick and the answer the client took, for M-lease;
// - every other write's answers, each with its tick and whether it came to the copy that was then
//   the write's latest, for `taken`;
// - each call's trips, for CL7: every `ASK` of a call the client sends, by its stream and call id
//   (field 19), and the first `ANSWER` handed to any of them, matched by link and ask number; and
//   whether a link that held a copy with no answer went down before that first answer.
import { ANSWER, ASK, DELTA, END, SNAP, SUB, readFrame } from '../client/src/codec/frame.ts'
import { BACKPRESSURE, DONE, FENCED, MOVED, RETRY } from '../client/src/codec/code.ts'
import { PARTITION, type Row, type Run, WHOLE, readDelta, readEnd, readSnap, readSub } from '../client/src/codec/flow.ts'
import { readAsk } from '../client/src/codec/ask.ts'
import { readDropAsk } from '../client/test/server-half.ts'
import { readAnswer } from '../client/src/codec/answer.ts'
import { type Parts, putPosition } from '../client/src/codec/version.ts'
import { putSteps } from '../client/src/codec/change.ts'
import { putValue } from '../client/src/codec/value.ts'
import { Writer, sameBytes } from '../client/src/codec/num.ts'
import { SLOTS, slotOfText } from '../client/src/codec/slot.ts'
import { type EntryAt, type Place, type SlotAt } from '../client/src/codec/cursor.ts'
import { ZERO, past } from '../client/src/positions.ts'

/** A picture, its parts joined: its rows, its place, the slots its last part names, and how many `SNAP`s carried it. */
export interface Picture {
  readonly rows: readonly Row[]
  readonly place: Place | null
  readonly slots: readonly SlotAt[]
  readonly at: number
  readonly parts: number
  /** How many `SUB`s the client had sent as its last part came: a later one is the client's with the picture in hand. */
  readonly subs: number
  /** Whether it was behind what the client had been handed of a slot it covers, so that the client need not take it. */
  readonly behind: boolean
}

/** One subscription as the frames show it. */
export interface Subscription {
  readonly process: number
  readonly link: number
  readonly sub: number
  readonly resource: Uint8Array
  readonly group: number
  readonly selector: number
  readonly mode: number
  /** A partition's or a one-time read's key, as the fold names a row: a partition, or one row of a room. */
  readonly key: string | null
  /** The place it carried, or null for none. */
  readonly cursor: Place | null
  readonly at: number
  /** Its pictures, in order; a subscription has one at most, but the frames are what they are. */
  readonly pictures: Picture[]
  /** Rows of a picture whose last part has not come. */
  parts: Row[] | null
  /** How many parts of that picture have come. */
  partsSeen: number
  /** Its runs, in order, each with the tick it came and whether a picture came before it. */
  readonly runs: { run: Run, at: number, afterPicture: boolean }[]
  /** Its end: the server's `END`, the client's own, or the link's loss. */
  end: { by: 'server' | 'client' | 'link', code: number, at: number } | null
  /** A message for it after its end, or one the watch cannot place: a fault. */
  fault: string | null
}

/** One call's trips as the frames show them (CL7). */
export interface CallTrips {
  readonly stream: bigint
  /** Its call id in its stream's life (field 19). */
  readonly call: number
  /** Whether it is a call on a row's path, not on the root. */
  readonly path: boolean
  /**
   * Each `ASK` copy the client sent: its link, its ask number there and the tick; and the
   * server its link goes to and the one the client's routes named for it as it went.
   */
  readonly copies: { link: number, ask: number, at: number, to: string | null, target: string | null }[]
  /** The first `ANSWER` handed to any of its copies: its code and tick. */
  first: { code: number, at: number } | null
  /** Whether a link that held a copy with no answer went down before the first answer. */
  lost: boolean
}

/** One lease write as the frames show it: a write to its stream's own lease row. */
export interface LeaseTrip {
  readonly stream: bigint
  readonly number: number
  /** Its first copy's tick. */
  readonly at: number
  /** Its latest copy: its link and ask number. */
  last: string
  /**
   * The answer the client took: the first handed to the copy that was then its latest whose code
   * ends a write (below block 140's, which send it again; `client-sessions.1` drops an older
   * copy's). The first answer to any copy is often an early copy's `no-leader`.
   */
  taken: { code: number, at: number } | null
}

/** SHAPES 11.7's block 140, whose codes send a write again rather than end it. */
const AGAIN_FROM = 140

/** A write as the frames show it: its latest copy, and each answer handed to any copy. */
export interface WriteTrip {
  readonly resource: Uint8Array
  /** Its row's one step, as text. */
  readonly row: string
  readonly stream: bigint
  readonly number: number
  /** Its latest copy: its link and ask number. */
  last: string
  /** Each answer to one of its copies: its code, its tick, and whether that copy was then the latest. */
  readonly answers: { code: number, at: number, latest: boolean }[]
}

/** A write's key among the watch's writes: its resource id and row, its stream in 16 hex digits and its number. */
export const writeTripKey = (resource: Uint8Array, row: string, stream: bigint, number: number | bigint): string =>
  `${[...resource].map((b) => b.toString(16).padStart(2, '0')).join('')}/${row}/${leaseTripKey(stream, number)}`

/** A lease write's key among the watch's lease writes: its stream in 16 hex digits, a dash, its number. */
export const leaseTripKey = (stream: bigint, number: number | bigint): string => `${stream.toString(16).padStart(16, '0')}-${String(number)}`

/**
 * Whether a call's first answer ends it at once in a still world: `done`, or a code of SHAPES
 * 11.7's blocks 1 and 50, which the client never sends again. Block 140's go again. Block 70's
 * (not now) and 90's (`unknown`) end a call too, but a busy server or a lost leader is not a still
 * world, so such a call is left out of the still ones on purpose. A call the client ended at its
 * deadline, whose answer came later, reads as still: that cannot make a false red, since a call is
 * never sent again on a timer.
 */
export const finalCode = (code: number): boolean => code < 70

/** Whether a call was still: its first answer ended it, and no link lost a copy of it first. */
export const isStill = (t: CallTrips): boolean => t.first !== null && finalCode(t.first.code) && !t.lost

/** A message's place: its group's entry on a whole's, or its row's slot; null where it names none. */
const placeOf = (group: number, at: EntryAt | null | undefined, slots: readonly SlotAt[]): Place | null => (at ? [{ group, ...at }] : slots[0] ?? null)

/** A call's key among the watch's calls: its stream in 16 hex digits, a dash, its call id. */
export const callKey = (stream: bigint, call: number): string => `${stream.toString(16).padStart(16, '0')}-${call}`

/** One client's watch. */
export class Watch {
  readonly process: number
  readonly #now: () => number
  readonly #idOf: (name: string) => Uint8Array | null
  /** Every subscription, in the order its `SUB` was sent. */
  readonly subs: Subscription[] = []
  /** The subscriptions open, by link and sub number. */
  readonly #open = new Map<string, Subscription>()
  /** The first frame the watch could not read. */
  fault: string | null = null
  /**
   * In a directory world, `directory`'s (1) (spec/HEAL.md 5.1): each check's answer names the id
   * the world founded its resource with. `found` is its first red; `#checks` each ask with a
   * check not answered yet, by link and ask number, and its name.
   */
  finds = false
  found: string | null = null
  readonly #checks = new Map<string, string>()
  /** Each call's trips, by its stream (16 hex digits) and call id. */
  readonly calls = new Map<string, CallTrips>()
  /** The copies of calls with no answer yet, by link and ask number. */
  readonly #asks = new Map<string, CallTrips>()
  /** Each lease write, by its stream (16 hex digits) and number. */
  readonly leases = new Map<string, LeaseTrip>()
  /** The copies of lease writes with no answer yet, by link and ask number. */
  readonly #leaseAsks = new Map<string, LeaseTrip>()
  /** Each link's server, as the client dialed it. */
  readonly addresses = new Map<number, string>()
  /** Each link the client lost, with the tick, in order. */
  readonly downs: { link: number, at: number }[] = []
  /** How many servers a group has in this world: M-move reads a move as possible only with two or more. */
  members = 0
  /**
   * `flow`'s part cap in this world, in bytes: a picture's part holds at most that many bytes of
   * rows, as `flow` counts them; and the most bytes a row of a picture held here.
   */
  partCap = PART_CAP
  rowMost = 0
  /**
   * Each time the app ended its last link on a selection of `resource`, the whole (null) or a
   * partition: a new selection starts after it. `subs` is how many `SUB`s the client had sent by then, which
   * orders the end among them: the app ends a link and connects it again in one tick.
   */
  readonly appEnds: { resource: string, key: string | null, at: number, subs: number }[] = []

  /** The app ended its last link on `resource`'s whole (null) or on its partition `key`. */
  appEnded(resource: string, key: string | null): void { this.appEnds.push({ resource, key, at: this.#now(), subs: this.subs.length }) }
  /** For each call open as the turn's drain began, where its routes named its copy to go, by its key. */
  targets: ReadonlyMap<string, string> = new Map()
  /** Every other write but a marked one, by `writeTripKey`: numbers are a resource's slot's, so the resource and row join them. */
  readonly writes = new Map<string, WriteTrip>()
  /** The copies of those writes with no answer yet, by link and ask number. */
  readonly #writeAsks = new Map<string, WriteTrip>()
  /** Each lease write's first tick among the client's open attempts, by stream and number. */
  readonly leasesMade = new Map<string, { stream: bigint, at: number }>()

  /** `idOf` gives the id the world's store holds for a name, null before one is created. */
  constructor(process: number, now: () => number, idOf: (name: string) => Uint8Array | null = () => null) {
    this.process = process
    this.#now = now
    this.#idOf = idOf
  }

  /** A lease write among the client's open attempts after one of its steps: its first tick is when it was made. */
  leaseMade(stream: bigint, number: number | bigint): void {
    const id = leaseTripKey(stream, number)
    if (!this.leasesMade.has(id)) this.leasesMade.set(id, { stream, at: this.#now() })
  }

  /** The highest position handed to the client in each slot of a resource, as the client reads them (`positions.2`). */
  readonly #seen = new Map<string, Map<number, Parts>>()
  /** What each ask with no answer yet is of: its resource, and the slot of the row it names, if any. */
  readonly #of = new Map<string, { resource: Uint8Array, slot: number | null }>()

  /** What the client was handed of `resource`, by slot. */
  #handedOf(resource: Uint8Array): Map<number, Parts> {
    const id = resource.join('.')
    let at = this.#seen.get(id)
    if (at === undefined) this.#seen.set(id, at = new Map())
    return at
  }

  /** The client is handed `slots` of `resource`. */
  #see(resource: Uint8Array, slots: readonly SlotAt[]): void {
    const had = this.#handedOf(resource)
    for (const s of slots) if (past(s.at, had.get(s.slot) ?? ZERO)) had.set(s.slot, s.at)
  }

  /** Whether a picture of `sub` at `place`, whose slots left out hold nothing, is behind what the client was handed. */
  #behind(sub: Subscription, place: readonly SlotAt[]): boolean {
    const covers = (slot: number): boolean => sub.key === null ? (slot >= SLOTS / 2 ? 1 : 0) === sub.group : slot === slotOfText(sub.key)
    const named = new Map(place.map((s) => [s.slot, s.at]))
    return [...this.#handedOf(sub.resource)].some(([slot, at]) => covers(slot) && past(at, named.get(slot) ?? ZERO))
  }

  /** A frame the client sends on `link`. */
  sent(link: number, bytes: Uint8Array): void {
    const f = this.#read(link, bytes, 'sent')
    if (f === null) return
    for (const m of f.messages) this.#guard(link, 'sent', () => this.#sentOne(link, m))
  }

  #sentOne(link: number, m: { verb: number, flags: number, body: Uint8Array }): void {
    if (m.verb === ASK) {
      // An ask to drop a table names no stream and no row: drop.ts holds what comes of it.
      if (readDropAsk(m.body) !== null) return
      const a = readAsk(m.flags, m.body)
      if (this.finds && a.check !== null) this.#checks.set(`${link}/${a.ask}`, a.check.name)
      const key = a.item?.kind === 'write' ? a.item.write.change.rows : []
      const row0 = a.item?.kind === 'write' ? key[0] : a.rows[0]
      this.#of.set(`${link}/${a.ask}`, { resource: a.resource, slot: row0 === undefined ? null : slotOfText(String(row0)) })
      if (a.numbers.mark !== true && key.length === 1 && key[0] === a.numbers.stream.toString(16).padStart(16, '0')) {
        // A write of the stream's own lease row: the client's register or renew.
        const id = leaseTripKey(a.numbers.stream, a.numbers.number)
        let t = this.leases.get(id)
        if (t === undefined) {
          t = { stream: a.numbers.stream, number: a.numbers.number, at: this.#now(), last: '', taken: null }
          this.leases.set(id, t)
        }
        t.last = `${link}/${a.ask}`
        this.#leaseAsks.set(t.last, t)
        return
      }
      if (a.item?.kind === 'write' && a.numbers.mark !== true) {
        const row = String(key[0])
        const id = writeTripKey(a.resource, row, a.numbers.stream, a.numbers.number)
        let t = this.writes.get(id)
        if (t === undefined) {
          t = { resource: a.resource, row, stream: a.numbers.stream, number: a.numbers.number, last: '', answers: [] }
          this.writes.set(id, t)
        }
        t.last = `${link}/${a.ask}`
        this.#writeAsks.set(t.last, t)
        return
      }
      if (a.kind !== 'call') return
      const id = callKey(a.numbers.stream, a.callId)
      let t = this.calls.get(id)
      if (t === undefined) {
        t = { stream: a.numbers.stream, call: a.callId, path: a.rows.length > 0, copies: [], first: null, lost: false }
        this.calls.set(id, t)
      }
      t.copies.push({ link, ask: a.ask, at: this.#now(), to: this.addresses.get(link) ?? null, target: this.targets.get(id) ?? null })
      this.#asks.set(`${link}/${a.ask}`, t)
    } else if (m.verb === SUB) {
      const s = readSub(m.flags, m.body)
      const id = `${link}/${s.sub}`
      const was = this.#open.get(id)
      if (was !== undefined) was.fault ??= `sub ${s.sub} on link ${link} named again by a SUB while it was open`
      const key = s.key === null ? null : s.key.join('/')
      const sub: Subscription = {
        process: this.process, link, sub: s.sub, resource: s.resource, group: s.group, selector: s.selector, mode: s.mode, key,
        cursor: placeOf(s.group, s.at, s.cursor), at: this.#now(), pictures: [], parts: null, partsSeen: 0, runs: [], end: null, fault: null,
      }
      this.subs.push(sub)
      this.#open.set(id, sub)
    } else if (m.verb === END) {
      const e = readEnd(m.flags, m.body)
      const sub = this.#open.get(`${link}/${e.sub}`)
      if (sub === undefined) return
      sub.end = { by: 'client', code: e.code, at: this.#now() }
      this.#open.delete(`${link}/${e.sub}`)
    }
  }

  /** A frame the world hands the client on `link`. */
  handed(link: number, bytes: Uint8Array): void {
    const f = this.#read(link, bytes, 'handed')
    if (f === null) return
    for (const m of f.messages) this.#guard(link, 'handed', () => this.#handedOne(link, m))
  }

  #handedOne(link: number, m: { verb: number, flags: number, body: Uint8Array }): void {
    if (m.verb === ANSWER) {
      const a = readAnswer(m.flags, m.body)
      const key = `${link}/${a.ask}`
      if (this.finds) this.#checked(key, a.check?.resource ?? null)
      const of = this.#of.get(key)
      this.#of.delete(key)
      if (of !== undefined) {
        const at = a.code === DONE ? a.version : a.code === FENCED ? null : a.current
        if (at !== null && of.slot !== null) this.#see(of.resource, [{ slot: of.slot, at }])
        this.#see(of.resource, a.places ?? [])
      }
      const l = this.#leaseAsks.get(key)
      if (l !== undefined) {
        this.#leaseAsks.delete(key)
        if (key === l.last && a.code < AGAIN_FROM) l.taken ??= { code: a.code, at: this.#now() }
        return
      }
      const w = this.#writeAsks.get(key)
      if (w !== undefined) {
        this.#writeAsks.delete(key)
        w.answers.push({ code: a.code, at: this.#now(), latest: key === w.last })
        return
      }
      const t = this.#asks.get(`${link}/${a.ask}`)
      // An answer to a write's copy or a hint's: not a call's.
      if (t === undefined) return
      this.#asks.delete(`${link}/${a.ask}`)
      t.first ??= { code: a.code, at: this.#now() }
      return
    }
    if (m.verb !== SNAP && m.verb !== DELTA && m.verb !== END) return
    let sub: Subscription | undefined
    if (m.verb === SNAP) {
      const s = readSnap(m.flags, m.body)
      sub = this.#sub(link, s.sub, 'SNAP')
      if (sub === undefined) return
      if (s.cut || s.piece !== null || s.head !== null) {
        sub.fault ??= 'a picture with a cut row, which the world\'s rows never need (SHAPES question 27)'
        return
      }
      if (s.first) {
        if (sub.parts !== null) sub.fault ??= 'a first part while a picture was still coming'
        sub.parts = []
        sub.partsSeen = 0
      } else if (sub.parts === null) {
        sub.fault ??= 'a later part of a picture with no first part'
        return
      }
      // The server's half of `subscribe.37` (client DESIGN 2.10, "Every message under the frame
      // cap" (2)): a part's rows keep under the part cap, but one row alone, which a cut would
      // make smaller only if its bytes are two or more (and the watch refuses a cut).
      const sizes = s.rows.map(rowBytes)
      const bytes = sizes.reduce((a, b) => a + b.row, 0)
      for (const z of sizes) this.rowMost = Math.max(this.rowMost, z.row)
      if (bytes > this.partCap && (s.rows.length > 1 || (sizes[0]?.value ?? 0) >= 2)) {
        sub.fault ??= `a picture's part of ${s.rows.length} rows in ${bytes} bytes, past the part cap of ${this.partCap}`
        return
      }
      sub.parts.push(...s.rows)
      sub.partsSeen++
      if (s.last) {
        const slots = s.place ?? []
        const behind = this.#behind(sub, slots)
        sub.pictures.push({ rows: sub.parts, place: placeOf(sub.group, s.at, slots), slots, at: this.#now(), parts: sub.partsSeen, subs: this.subs.length, behind })
        this.#see(sub.resource, slots)
        sub.parts = null
      }
    } else if (m.verb === DELTA) {
      const d = readDelta(m.flags, m.body)
      sub = this.#sub(link, d.sub, 'DELTA')
      if (sub === undefined) return
      if (sub.parts !== null) sub.fault ??= 'a DELTA inside a picture'
      for (const run of d.runs) sub.runs.push({ run, at: this.#now(), afterPicture: sub.pictures.length > 0 })
      this.#see(sub.resource, d.touched)
    } else {
      const e = readEnd(m.flags, m.body)
      sub = this.#open.get(`${link}/${e.sub}`)
      // An END for a sub the client ended itself, or never named: nothing to watch.
      if (sub === undefined) return
      sub.end = { by: 'server', code: e.code, at: this.#now() }
      this.#see(sub.resource, e.earliest ?? [])
      this.#open.delete(`${link}/${e.sub}`)
    }
  }

  /** The link ends: each subscription on it ends with it, and each call's copy on it with no answer is lost. */
  down(link: number): void {
    this.downs.push({ link, at: this.#now() })
    for (const id of this.#leaseAsks.keys()) if (id.startsWith(`${link}/`)) this.#leaseAsks.delete(id)
    for (const id of this.#writeAsks.keys()) if (id.startsWith(`${link}/`)) this.#writeAsks.delete(id)
    for (const id of this.#of.keys()) if (id.startsWith(`${link}/`)) this.#of.delete(id)
    for (const [id, t] of this.#asks) {
      if (!id.startsWith(`${link}/`)) continue
      if (t.first === null) t.lost = true
      this.#asks.delete(id)
    }
    for (const [id, sub] of this.#open) {
      if (sub.link !== link) continue
      sub.end = { by: 'link', code: 0, at: this.#now() }
      this.#open.delete(id)
    }
  }

  /** A subscription a picture or a run goes to; a fault of the watch when none is open. */
  #sub(link: number, sub: number, what: string): Subscription | undefined {
    const s = this.#open.get(`${link}/${sub}`)
    if (s === undefined) {
      // A run or part for a sub the client has just ended may still be on its way.
      const ended = this.subs.findLast((x) => x.link === link && x.sub === sub)
      if (ended === undefined || ended.end?.by !== 'client') this.fault ??= `a ${what} on link ${link} for sub ${sub}, which no SUB opened`
      return undefined
    }
    return s
  }

  /** An answer to ask `key`: its check's id, if it has one, is the world's for the name asked. */
  #checked(key: string, id: Uint8Array | null): void {
    const name = this.#checks.get(key)
    if (name === undefined) return
    this.#checks.delete(key)
    if (id === null) return
    const founded = this.#idOf(name)
    if (founded === null || !sameBytes(id, founded)) {
      this.found ??= `monitor: directory: (1) client ${this.process}: the check of ${name} on ${key} named another id than the world founded it with`
    }
  }

  /** One message's read: a refusal is the watch's fault. */
  #guard(link: number, how: string, go: () => void): void {
    try {
      go()
    } catch (e) {
      this.fault ??= `a message ${how} on link ${link} the watch cannot read: ${e instanceof Error ? e.message : String(e)}`
    }
  }

  #read(link: number, bytes: Uint8Array, how: string): ReturnType<typeof readFrame> | null {
    try {
      return readFrame(bytes)
    } catch (e) {
      this.fault ??= `a frame ${how} on link ${link} the watch cannot read: ${e instanceof Error ? e.message : String(e)}`
      return null
    }
  }
}

/**
 * Whether this client's hold of row `key` is away (on `churn`, `TakeAway`; the client page's 5.4):
 * the last `SUB` it sent that covers the row, a whole's of the row's group or the row's own, ended
 * by its link's loss or by a server's `END retry`, `backpressure` or `moved`, so the client sends
 * it again after `AGAIN_MS`, with its cursor. A resource has two groups in this world, split at
 * half the slots; only `orders` has links.
 */
export const awayOf = (w: Watch, key: string): boolean => {
  const group = slotOfText(key) >= SLOTS / 2 ? 1 : 0
  const s = w.subs.findLast((x) => (x.selector === WHOLE && x.group === group) || (x.selector === PARTITION && x.key === key))
  if (s === undefined || s.end === null) return false
  return s.end.by === 'link' || (s.end.by === 'server' && (s.end.code === RETRY || s.end.code === BACKPRESSURE || s.end.code === MOVED))
}

/**
 * The client's reach counts on a seed's frames (client DESIGN 5.5; 2.18): (a) an `END retry`,
 * where `subscribe.1`, `.2`, `.4`, `.5` and `.7` act; (b) a `SUB` with a cursor on another link
 * after an `END retry` of the same selection (`subscribe.18`, `.20`); (c) a partition's `SUB` with
 * a cursor after the client ended its whole of that group, the first since (`selection.5`); (b)'s
 * other link may be to the same server again, dialled anew; (d) a picture in more than one part
 * (`subscribe.37`); (e) an `END backpressure`.
 */
/** `flow`'s own part cap, `flow::PART_CAP`: 1 MiB. */
const PART_CAP = 1 << 20

/** A picture row's bytes as `flow` counts them against its part cap: its key, its version and its value as `bytes`; and the value's bytes alone. */
export const rowBytes = (r: Row): { row: number, value: number } => {
  const w = new Writer(64)
  putSteps(w, r.key)
  putPosition(w, r.version.epoch, r.version.seq)
  const head = w.n
  putValue(w, r.value)
  const value = w.n - head
  let len = 1
  for (let n = value; n >= 0x80; n = Math.floor(n / 0x80)) len++
  return { row: head + len + value, value }
}

export interface ClientReach { a: number, b: number, c: number, d: number, e: number }

export const clientReach = (watches: readonly Watch[]): ClientReach => {
  const r: ClientReach = { a: 0, b: 0, c: 0, d: 0, e: 0 }
  for (const w of watches) {
    const subs = w.subs
    for (const s of subs) {
      for (const p of s.pictures) if (p.parts > 1) r.d++
      if (s.end === null) continue
      if (s.end.by === 'server' && s.end.code === BACKPRESSURE) r.e++
      if (s.end.by === 'server' && s.end.code === RETRY) {
        r.a++
        const end = s.end.at
        const same = (x: Subscription): boolean => x.selector === s.selector && x.group === s.group && x.key === s.key && sameBytes(x.resource, s.resource)
        if (subs.some((x) => x !== s && x.at >= end && x.link !== s.link && same(x) && x.cursor !== null)) r.b++
      }
      // Only a whole its client ended: a link's loss or a server's END hands over too.
      if (s.selector === WHOLE && s.end.by === 'client') {
        const end = s.end.at
        const after = subs.find((x) => x.selector === PARTITION && x.group === s.group && x.resource.every((b, k) => b === s.resource[k]) && x.at >= end)
        if (after !== undefined && after.cursor !== null) r.c++
      }
    }
  }
  return r
}

/**
 * CL3's count of `SUB`s (client DESIGN 5.5), on one client's frames at the seed's end: one `SUB` a
 * group with no fault. No `SUB` of a whole while the client's whole of that group is open, and
 * none of a row while that whole is open and ready. A whole the client ended in the same turn no
 * longer holds it, so the frames of a turn are judged together: an end at the `SUB`'s tick frees
 * it. A whole is ready for a `SUB` when its picture came before the `SUB` was sent, in the same
 * tick too. Gives the first breach, or null.
 */
export const cl3Of = (w: Watch): string | null => {
  for (const [k, x] of w.subs.entries()) {
    for (const s of w.subs) {
      if (s === x || s.selector !== WHOLE || s.group !== x.group || s.mode !== x.mode || !s.resource.every((b, k) => b === x.resource[k])) continue
      if (s.at > x.at || (s.at === x.at && w.subs.indexOf(s) > k) || (s.end !== null && s.end.at <= x.at)) continue
      if (x.selector === WHOLE) return `a second SUB of a whole on link ${x.link}, sub ${x.sub}, while sub ${s.sub} on link ${s.link} is open`
      const ready = s.pictures[0]
      if (x.selector === PARTITION && ready !== undefined && ready.subs <= k) return `a SUB of row ${x.key} on link ${x.link}, sub ${x.sub}, inside the ready whole sub ${s.sub} on link ${s.link}`
    }
  }
  return null
}

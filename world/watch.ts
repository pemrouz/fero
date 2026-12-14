// The frames a world client sends and is handed, read apart from the client's own read, for
// M-flow and M-time (client DESIGN 2.16 picks 6 and 7). The endpoint hands the watch each frame
// on the client's own links: what the client sends after its step's drain, and what the world
// hands it before the client reads it. The watch reads each with the client's codec and keeps,
// per link and sub number, each `SUB` and `END` the client sends and each `SNAP`, `DELTA` and
// `END` it is handed. A frame it cannot read is a fault of its own; the client reads the same
// bytes and faults first on one it cannot read, so a fault here is the two reads parting.
import { DELTA, END, SNAP, SUB, readFrame } from '../client/src/codec/frame.ts'
import { type Row, type Run, readDelta, readEnd, readSnap, readSub } from '../client/src/codec/flow.ts'
import { type Parts } from '../client/src/codec/version.ts'
import { Place } from './history.ts'

/** A picture, its parts joined: its rows and its place. */
export interface Picture { readonly rows: readonly Row[], readonly place: Place, readonly at: number }

/** One subscription as the frames show it. */
export interface Subscription {
  readonly process: number
  readonly link: number
  readonly sub: number
  readonly resource: Uint8Array
  readonly group: number
  readonly selector: number
  readonly mode: number
  /** A partition's or a one-time read's key: its one step. */
  readonly key: string | null
  readonly cursor: Place
  readonly at: number
  /** Its pictures, in order; a subscription has one at most, but the frames are what they are. */
  readonly pictures: Picture[]
  /** Rows of a picture whose last part has not come. */
  parts: Row[] | null
  /** Its runs, in order, each with the tick it came and whether a picture came before it. */
  readonly runs: { run: Run, at: number, afterPicture: boolean }[]
  /** Its end: the server's `END`, the client's own, or the link's loss. */
  end: { by: 'server' | 'client' | 'link', code: number, at: number } | null
  /** A message for it after its end, or one the watch cannot place: a fault. */
  fault: string | null
}

const placeOf = (slots: readonly { slot: number, at: Parts }[]): Place => Place.of(slots)

/** One client's watch. */
export class Watch {
  readonly process: number
  readonly #now: () => number
  /** Every subscription, in the order its `SUB` was sent. */
  readonly subs: Subscription[] = []
  /** The subscriptions open, by link and sub number. */
  readonly #open = new Map<string, Subscription>()
  /** The first frame the watch could not read. */
  fault: string | null = null

  constructor(process: number, now: () => number) {
    this.process = process
    this.#now = now
  }

  /** A frame the client sends on `link`. */
  sent(link: number, bytes: Uint8Array): void {
    const f = this.#read(link, bytes, 'sent')
    if (f === null) return
    for (const m of f.messages) this.#guard(link, 'sent', () => this.#sentOne(link, m))
  }

  #sentOne(link: number, m: { verb: number, flags: number, body: Uint8Array }): void {
    if (m.verb === SUB) {
      const s = readSub(m.body)
      const id = `${link}/${s.sub}`
      const was = this.#open.get(id)
      if (was !== undefined) was.fault ??= `sub ${s.sub} on link ${link} named again by a SUB while it was open`
      const key = s.key === null ? null : String(s.key[0])
      const sub: Subscription = {
        process: this.process, link, sub: s.sub, resource: s.resource, group: s.group, selector: s.selector, mode: s.mode, key,
        cursor: placeOf(s.cursor), at: this.#now(), pictures: [], parts: null, runs: [], end: null, fault: null,
      }
      this.subs.push(sub)
      this.#open.set(id, sub)
    } else if (m.verb === END) {
      const e = readEnd(m.body)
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
      } else if (sub.parts === null) {
        sub.fault ??= 'a later part of a picture with no first part'
        return
      }
      sub.parts.push(...s.rows)
      if (s.last) {
        sub.pictures.push({ rows: sub.parts, place: placeOf(s.place ?? []), at: this.#now() })
        sub.parts = null
      }
    } else if (m.verb === DELTA) {
      const d = readDelta(m.body)
      sub = this.#sub(link, d.sub, 'DELTA')
      if (sub === undefined) return
      if (sub.parts !== null) sub.fault ??= 'a DELTA inside a picture'
      for (const run of d.runs) sub.runs.push({ run, at: this.#now(), afterPicture: sub.pictures.length > 0 })
    } else {
      const e = readEnd(m.body)
      sub = this.#open.get(`${link}/${e.sub}`)
      // An END for a sub the client ended itself, or never named: nothing to watch.
      if (sub === undefined) return
      sub.end = { by: 'server', code: e.code, at: this.#now() }
      this.#open.delete(`${link}/${e.sub}`)
    }
  }

  /** The link ends: each subscription on it ends with it. */
  down(link: number): void {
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

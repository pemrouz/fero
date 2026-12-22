// Selections (client DESIGN 2.8; 2.14 picks 5 to 11, 15 and 16): what a client holds live, and
// the subscriptions that feed it.
//
// A resource read here has one store (data.ts) and, at most, one whole-resource selection and
// one selection per partition (a row key, at depth 1). A whole is one `SUB` per group of the
// layout, selector 1, state mode (`selection.1`); a partition is one `SUB` of selector 2, or
// none while the whole's picture of its group is in (`selection.4`). Later `connect`s share a
// selection by a count (`hold.1`'s client half); the last `disconnect` sends `END` on each of
// its subscriptions (`subscribe.27`). A one-time read is a subscription too, selector 3.
//
// A subscription keeps its place per slot, its cursor, as the server's positions only
// (`selection.2`). A picture comes in parts, kept until the last, and goes in as one change:
// held rows of its slots that it lacks are removed, rows whose version differs are put, and
// its slots take its place (`subscribe.10` to `.13`, `.37`). A `DELTA`'s record at or below its
// slot's cursor is dropped (`selection.3`); on a whole link the next is taken and past it is a
// gap (`subscribe.14`); each taken record is folded once and its slot's cursor moves to it
// (`subscribe.15`, `.16`). `END retry`, `backpressure` and `moved`, a lost link and a gap send
// the subscription elsewhere with its cursor (`subscribe.18`, `.20`); other ends stop it with a
// named fault (pick 9). When the whole's picture of a group comes while a partition of it has
// its own `SUB`, the two hand over so no row goes back (pick 10); when the whole ends, a
// partition it covered subscribes again from the whole's place for its slot, or, not ready
// yet, for a fresh picture (`selection.5`).
import { rule } from './rule.ts'
import { Reader, Refused } from './codec/num.ts'
import { type Message, DELTA, END as END_VERB, SNAP } from './codec/frame.ts'
import { type Delta, type End, type Row, type Snap, BACKPRESSURE, ENDED, MOVED, ONE_READ, PARTITION, RETRY, STATE, WHOLE, putEnd, putSub, readDelta, readEnd, readSnap } from './codec/flow.ts'
import { type SlotAt } from './codec/cursor.ts'
import { type Step } from './codec/change.ts'
import { type LogRecord } from './codec/record.ts'
import { SLOTS, slotOfStep, slotOfText } from './codec/slot.ts'
import { type Parts, versionText } from './codec/version.ts'
import { readValue } from './codec/value.ts'
import { type Printer } from './fault.ts'
import { type Link as Wire } from './link.ts'
import { type Rt, type Store, freeze, store as newStore } from './data.ts'
import { Places, Positions, atOrPast, cursorText, past, slotsOf } from './positions.ts'
import { type Entry, type Folder, type FoldTally, type Taken, Unfoldable, adds, checkKey, commit, deliver, fold, perRun, pictureWrite, runWrite, storedAt, storedText, timeOf, versionNo } from './fold.ts'
import { type Callback, type Handle, type Holder, Link } from './connect.ts'
import { answersHere, everyRow, keepsRow, leafAt, notHeld, valueHere, withVersion } from './get.ts'
import { codeName, fromWire, refused } from './error.ts'
import { type Resource } from './client.ts'

/** A subscription sent away goes again this long after (pick 9: the wait C4's pick 5 gives a failed dial). */
export const AGAIN_MS = 200

const ZERO: Parts = { epoch: 0, seq: 0 }

/** What the client gives its selections. */
export interface Net {
  readonly now: number
  /** The session's id: it turns the order of a group's members (2.8). */
  readonly session: bigint
  readonly rt: Rt
  readonly tally: FoldTally
  /** The link to `address`, dialed if there is none. */
  linkTo(address: string): Wire
  /** Whether a link to `address` is up. */
  isUp(address: string): boolean
  /** A hint with `res`'s check on `link`, unless one is out there (2.2). */
  hint(res: Resource, link: Wire): void
  poke(): void
  /** A link's fault, or a named fault (link -1). */
  fault(link: number, e: unknown): void
  /** Where app code's throws go. */
  readonly print: Printer
  /** A selection's cursor moved or a selection ended: writes waiting on it may resolve (`subscribe.25`). */
  moved(res: string): void
}

/** A frame or message the client cannot take: its link closes (`links.3`'s client half). */
export class FlowFault extends Error {
  constructor(what: string) {
    super(`fero: ${what}`)
    this.name = 'FlowFault'
  }
}

/**
 * The code a one-time read that stops with no wire code of its own rejects with: 11.7's
 * `ended` (block 100, "a read threw, or a link ended"). For a must-understand item, what the app
 * is told is question 33's, the owner's; until it is answered, this named refusal keeps the case
 * out (2.14 pick 15's amendment; 7.3 item 5).
 */
export const READ_ENDED = 102

/**
 * A subscription that stops for good (pick 9): one named fault, and its handles told nothing.
 * `code` is the 11.7 code a one-time read rejects with (`error-shape.1`).
 */
export class Stopped extends Error {
  readonly code: number
  constructor(what: string, code = READ_ENDED) {
    super(`fero: a live link stopped: ${what}`)
    this.name = 'Stopped'
    this.code = code
  }
}

function fault(what: string): never { throw new FlowFault(what) }

/**
 * A row of a picture cut across parts (SHAPES question 27): its key and version, its whole
 * length, and its bytes so far, `n` of them, in a buffer that grows with them (2.10).
 */
interface Cut { readonly key: Step[], readonly version: Parts, readonly whole: number, bytes: Uint8Array, n: number }

/**
 * What a cut row's buffer starts at, at most: the buffer grows with the pieces, doubling, to its
 * whole length at most, so a head of a few bytes cannot make the client hold 64 MiB at once.
 */
const CUT_START = 1 << 16

/** A cut row's buffer, with room for `n` bytes: the same one, or one twice as big, to the whole length at most. */
const room = (c: Cut, n: number): Uint8Array => {
  if (n <= c.bytes.length) return c.bytes
  const b = new Uint8Array(Math.min(c.whole, Math.max(n, c.bytes.length * 2)))
  b.set(c.bytes.subarray(0, c.n))
  return b
}

/**
 * The row a part's leading piece completes, or null (2.10, "The reader's half of a cut row").
 * The checks across parts that `wire` leaves to the reader close the link: a piece with no row
 * cut before it, a cut with no piece after it, a middle piece that brings its row to its whole
 * length or past it, and a last piece that does not bring it there exactly. The joined bytes
 * are read as a whole row's are: exactly one value, a must-understand item as in any row.
 */
const join = (s: Sub, snap: Snap): Row | null => {
  const c = s.cutRow
  if (snap.piece === null) {
    if (c !== null) fault('a picture\'s row cut with no piece after it')
    return null
  }
  if (c === null) fault('a picture\'s piece with no row cut before it')
  // A piece alone, flagged cut with no row begun in its part: the row goes on past it.
  const middle = snap.cut && snap.head === null
  const n = c.n + snap.piece.length
  if (middle && n >= c.whole) fault('a picture\'s middle piece that brings its row to its whole length')
  if (!middle && n !== c.whole) fault(`a picture's last piece that brings its row to ${n} of ${c.whole} bytes`)
  c.bytes = room(c, n)
  c.bytes.set(snap.piece, c.n)
  c.n = n
  if (middle) return null
  s.cutRow = null
  const r = new Reader(c.bytes)
  const value = readValue(r)
  if (!r.done()) throw new Refused('Trailing', 'a cut row\'s bytes past its value')
  return { key: c.key, version: c.version, value }
}

type State = 'new' | 'wait' | 'out' | 'live' | 'again' | 'ended' | 'stopped'

/** One subscription of a selection to one group. The same object goes again under a new number. */
class Sub {
  readonly sel: Sel
  readonly group: number
  state: State = 'new'
  link: Wire | null = null
  /** Its number on its link, or -1. */
  no = -1
  /** It asked for a hint on the link it waits on. */
  asked = false
  /** When it goes again. */
  at = 0
  /** The link it waits on: dialing, or for its check. */
  waitOn: Wire | null = null
  /** The servers it left (`subscribe.18`). */
  readonly left = new Set<string>()
  /** Where `END moved` sent it. */
  next: string | null = null
  /** Its picture must come before any `DELTA`: it went with an empty cursor. */
  awaiting = false
  /** A picture's rows so far, from its first part. */
  parts: Row[] | null = null
  /** A row of the picture cut across parts, being joined: its head and its bytes so far. */
  cutRow: Cut | null = null
  /**
   * It goes with an empty cursor, for one fresh picture: again for a must-understand item, a
   * later connect's restart, or a partition not ready yet that the whole left. A must-understand
   * item in that picture stops it.
   */
  fresh = false
  /** Its last run's writer time. */
  lastTime: number | null = null
  /**
   * The number it held before its present one, on a link still up: its link keeps that entry
   * too, so a late frame for it finds this subscription (`subscribe.10`'s off form takes it so).
   * A link keeps no other number of it, and none once it ends (C5's review).
   */
  prev: { link: Wire, no: number } | null = null

  constructor(sel: Sel, group: number) {
    this.sel = sel
    this.group = group
  }

  /** Whether the frame `no` on `link` is this subscription's, as it stands. */
  names(link: Wire, no: number): boolean { return this.link === link && this.no === no && (this.state === 'out' || this.state === 'live') }
}

interface Base {
  readonly reads: Reads
  holds: number
  ready: boolean
  readonly links: Set<Link>
  /** Its count of commits: only `selection.2`'s off form reads it. */
  commits: number
  done: boolean
  readonly places: Places
  /**
   * Per slot, the floor it must reach before it is ready: the highest position this process had
   * seen there when its rows came, where they came from behind it (2.14 pick 7's amendment).
   */
  readonly need: Map<number, Parts>
}

/** A whole resource's selection. */
interface Whole extends Base {
  readonly kind: 'whole'
  readonly subs: Map<number, Sub>
  /** The groups whose picture is in. */
  readonly has: Set<number>
  /** The groups whose subscription stopped. */
  readonly stopped: Set<number>
  /** Its value: one live view of the store. */
  readonly view: object
}

/** A partition's selection. */
interface Part extends Base {
  readonly kind: 'part'
  readonly key: string
  readonly slot: number
  readonly group: number
  /** Its own subscription, or null while the whole covers it. */
  sub: Sub | null
}

/** A one-time read. */
interface Read {
  readonly kind: 'read'
  readonly reads: Reads
  readonly key: string
  readonly slot: number
  readonly path: readonly Step[]
  /** Whether it answers `{ value, version }` (`get.3`). */
  readonly version: boolean
  /**
   * Its floor past the positions seen: a `set(fn)`'s refusal's `current` (`write-surface.9`), or
   * null for none past them; false for no floor at all, that rule's off form.
   */
  readonly floor: Parts | null | false
  sub: Sub
  done: boolean
  readonly ok: (v: unknown) => void
  readonly err: (e: unknown) => void
}

type Sel = Whole | Part | Read

/** One resource's read side: its store, its positions and its selections. */
class Reads {
  readonly res: Resource
  readonly store: Store
  readonly folder: Folder
  readonly positions = new Positions()
  whole: Whole | null = null
  readonly parts = new Map<string, Part>()
  readonly onetime = new Set<Read>()
  /** Root `get()`s that wait for the ready whole to reach this process's floor in every slot. */
  readonly waiting: { ok: (v: unknown) => void, err: (e: unknown) => void }[] = []

  constructor(net: Net, res: Resource) {
    this.res = res
    const refused = (why: unknown): void => { net.fault(-1, why) }
    this.store = newStore(net.rt, refused)
    this.folder = { store: this.store, tally: net.tally, fault: refused }
  }

  get name(): string { return this.res.name }
}

/** The higher of two floors, either maybe missing. */
const higher = (a: Parts | undefined, b: Parts | null): Parts | undefined => (b === null || (a !== undefined && atOrPast(a, b)) ? a : b)

/**
 * A one-time read's cursor: its slot at the positions seen (`positions.2`), or at its own floor
 * where that is higher (`write-surface.9`); none with a floor of false.
 */
const readCursor = (r: Read): SlotAt[] => {
  if (r.floor === false) return []
  const seen = r.reads.positions.floor(r.slot)
  const at = higher(seen[0]?.at, r.floor)
  return at === undefined || at === seen[0]?.at ? seen : [{ slot: r.slot, at: { epoch: at.epoch, seq: at.seq } }]
}

/** One live view of a store: a key gives its row, frozen; its keys are the rows'. */
const viewOf = (store: Store): object => new Proxy(Object.create(null) as object, {
  get: (_t, k) => (typeof k === 'string' ? freeze(store.row(k)) : undefined),
  has: (_t, k) => typeof k === 'string' && store.row(k) !== undefined,
  ownKeys: () => store.keys(),
  getOwnPropertyDescriptor: (_t, k) => {
    if (typeof k !== 'string') return undefined
    const v = store.row(k)
    return v === undefined ? undefined : { value: freeze(v), enumerable: true, configurable: true, writable: false }
  },
  set: () => false,
  deleteProperty: () => false,
  defineProperty: () => false,
  setPrototypeOf: () => false,
})

/** A frame's sub number: its body's first varint. */
const subNumber = (body: Uint8Array): number => new Reader(body).varintOrBig()

/** A client's selections, over every resource it reads. */
export class Selections {
  readonly #reads = new Map<string, Reads>()
  /** Every subscription not ended. */
  readonly #all = new Set<Sub>()
  /** `END`s to send at the next drain. */
  #ends: { link: Wire, no: number }[] = []

  /** The read side of `res`, made at its first use. */
  #of(net: Net, res: Resource): Reads {
    let r = this.#reads.get(res.name)
    if (r === undefined || r.res !== res) {
      r = new Reads(net, res)
      this.#reads.set(res.name, r)
    }
    return r
  }

  // ---- connect (2.9; picks 5, 13 and 14) ----

  /** A link on `rows` (none: the root; one: a row) and `path` below it. */
  connect(net: Net, res: Resource, rows: readonly string[], path: readonly Step[], fn: Callback | null): Handle {
    const reads = this.#of(net, res)
    // Off, each connect makes a selection of its own, with its own SUBs.
    const share = rule('hold.1', () => true, false)
    let sel: Whole | Part
    if (rows.length === 0) {
      const had = reads.whole
      sel = share && had !== null && !had.done ? had : this.#newWhole(reads)
      if (sel === had) this.#restart(sel)
    } else {
      const key = rows[0] as string
      const had = reads.parts.get(key)
      sel = share && had !== undefined && !had.done ? had : this.#newPart(reads, key)
      if (sel === had) this.#restartPart(reads, sel)
    }
    sel.holds++
    const link = new Link(this.#holder(net, sel), path, fn)
    sel.links.add(link)
    if (sel.ready) link.due()
    net.poke()
    return link.handle
  }

  /**
   * A connect that shares a whole whose subscription of a group stopped takes that group again,
   * as one fresh picture (`hold.1`: a connect takes each group it lacks as one picture). The
   * group reads as lacking until its picture is in. What the handles already held were told of
   * the stop stays the owner's (7.3 item 5).
   */
  #restart(w: Whole): void {
    for (const g of [...w.stopped]) {
      const s = new Sub(w, g)
      s.fresh = true
      w.subs.set(g, s)
      this.#all.add(s)
      w.stopped.delete(g)
      w.has.delete(g)
    }
  }

  /**
   * The same for a partition whose own subscription stopped: one fresh picture, unless the whole
   * reads its group now, whose handover (pick 10) takes it over.
   */
  #restartPart(reads: Reads, p: Part): void {
    if (p.sub === null || p.sub.state !== 'stopped' || this.#covers(reads, p.group)) return
    this.#own(p).fresh = true
  }

  #newWhole(reads: Reads): Whole {
    const routes = reads.res.routes
    if (routes === null) throw new Error('fero: a selection before its resource\'s layout is known')
    const w: Whole = { kind: 'whole', reads, holds: 0, ready: false, links: new Set(), commits: 0, done: false, places: new Places(), need: new Map(), subs: new Map(), has: new Set(), stopped: new Set(), view: viewOf(reads.store) }
    reads.whole = w
    for (const g of routes.groups()) {
      const s = new Sub(w, g)
      w.subs.set(g, s)
      this.#all.add(s)
    }
    return w
  }

  /** Whether the whole's picture of group `g` is in, and its subscription goes on. */
  #covers(reads: Reads, g: number): boolean {
    const w = reads.whole
    return w !== null && !w.done && w.has.has(g) && !w.stopped.has(g)
  }

  #newPart(reads: Reads, key: string): Part {
    const routes = reads.res.routes
    if (routes === null) throw new Error('fero: a selection before its resource\'s layout is known')
    const slot = slotOfText(key)
    const group = routes.groupOf(slot)
    const p: Part = { kind: 'part', reads, key, slot, group, holds: 0, ready: false, links: new Set(), commits: 0, done: false, places: new Places(), need: new Map(), sub: null }
    reads.parts.set(key, p)
    // Inside a live whole, no SUB of its own (`selection.4`). Off, it sends its own.
    if (rule('selection.4', () => this.#covers(reads, group), false)) this.#coverReady(reads, p)
    else this.#own(p)
    return p
  }

  /**
   * A partition that reads the whole's rows is ready once the whole's place for its slot is at
   * the floor this process held when it began to read them; the whole's `DELTA`s carry every
   * record of the group, so it gets there (2.14 pick 7's amendment).
   */
  #coverReady(reads: Reads, p: Part): void {
    if (p.ready || p.done || p.sub !== null) return
    const at = reads.whole?.places.get(p.slot) ?? null
    const floor = p.need.get(p.slot) ?? reads.positions.at(p.slot)
    if (floor === undefined || (at !== null && atOrPast(at, floor))) {
      p.need.clear()
      this.#ready(p)
    } else {
      p.need.set(p.slot, floor)
    }
  }

  /** Each partition of group `g` that reads the whole's rows, ready once the whole is at its floor. */
  #coverAll(reads: Reads, g: number): void {
    for (const p of reads.parts.values()) if (p.group === g) this.#coverReady(reads, p)
  }

  /**
   * Who holds `key`'s row in `slot` here on purpose (2.14 picks 15 and 16): a partition's own
   * subscription, else the whole's for the group, if it has not stopped. `at` is its place there,
   * or null while its picture is pending; null when none holds it.
   */
  #holding(reads: Reads, key: string | null, slot: number): { at: Parts | null } | null {
    // A number step's text names no partition: its slot is not the text's.
    const p = key === null ? undefined : reads.parts.get(key)
    if (p !== undefined && p.slot === slot && !p.done && p.sub !== null && p.sub.state !== 'stopped') return { at: p.ready ? p.places.get(slot) : null }
    const w = reads.whole
    const g = reads.res.routes?.groupOf(slot)
    if (w === null || w.done || g === undefined || w.stopped.has(g)) return null
    return { at: w.has.has(g) ? w.places.get(slot) : null }
  }

  /** A partition's own subscription. */
  #own(p: Part): Sub {
    const s = new Sub(p, p.group)
    p.sub = s
    this.#all.add(s)
    return s
  }

  /** What a link asks of its selection. */
  #holder(net: Net, sel: Whole | Part): Holder {
    const store = sel.reads.store
    return {
      resource: sel.reads.name,
      ready: () => sel.ready,
      value: (path) => (sel.kind === 'whole' ? sel.view : valueHere(store, sel.key, path)),
      cursor: () => this.#cursorNow(sel)(),
      // A first commit's c.version: the row's at the picture, taken from the version column now.
      first: () => commit(net.tally, true, adds(store, sel.kind === 'whole' ? store.keys() : [sel.key]), undefined,
        sel.kind === 'part' ? storedAt(store, sel.key) : undefined, this.#cursorNow(sel)),
      drop: (link) => { this.#drop(net, sel, link) },
      print: net.print,
    }
  }

  /** The selection's place now, made into text when called. */
  #cursorNow(sel: Whole | Part): () => string {
    const res = sel.reads.res
    if (sel.kind === 'whole') {
      const copy = sel.places.copy()
      return () => cursorText(res.id, res.incarnation, slotsOf(copy))
    }
    const at = this.#partAt(sel)
    const slots: SlotAt[] = at === null ? [] : [{ slot: sel.slot, at }]
    return () => cursorText(res.id, res.incarnation, slots)
  }

  /** A partition's place: its own subscription's, or the whole's for its slot. */
  #partAt(p: Part): Parts | null {
    if (p.sub !== null) return p.places.get(p.slot)
    return p.reads.whole?.places.get(p.slot) ?? null
  }

  /** A link ended: at the selection's last, it ends (`subscribe.27`). */
  #drop(net: Net, sel: Whole | Part, link: Link): void {
    if (!sel.links.delete(link)) return
    sel.holds--
    // Off, the last disconnect sends no END and the selection stays.
    if (sel.holds <= 0) rule('subscribe.27', () => { this.#endSel(net, sel) })
    net.poke()
  }

  /** Ends a selection: `END` on each subscription, the rows no one holds removed, what it covered subscribed again. */
  #endSel(net: Net, sel: Whole | Part): void {
    if (sel.done) return
    sel.done = true
    const reads = sel.reads
    if (sel.kind === 'whole') {
      for (const s of sel.subs.values()) this.#unsub(s)
      if (reads.whole === sel) reads.whole = null
      this.#uncover(sel, null)
    } else {
      if (sel.sub !== null) this.#unsub(sel.sub)
      if (reads.parts.get(sel.key) === sel) reads.parts.delete(sel.key)
    }
    this.#prune(reads)
    this.#told(net, reads)
  }

  /**
   * Removes, as one change, the rows no selection holds (pick 3). A whole holds a group's rows
   * once its picture is in, still once its subscription there stopped, since its handles keep
   * their last value (pick 9), and while a later connect's fresh picture of the group is on its
   * way, which replaces them (pick 3's amendment after C5's recheck).
   */
  #prune(reads: Reads): void {
    const routes = reads.res.routes
    if (routes === null) return
    const w = reads.whole
    const holds = (g: number): boolean => w !== null && !w.done && (w.has.has(g) || w.subs.get(g)?.fresh === true)
    const gone = reads.store.keys().filter((k) => !reads.parts.has(k) && !holds(routes.groupOf(slotOfText(k))))
    if (gone.length > 0) fold(reads.folder, pictureWrite(gone, []))
  }

  /**
   * When the whole ends, or stops for group `g`, each partition it covered subscribes again from
   * the whole's place for its slot, its row kept (`selection.5`). One not ready yet waited for
   * the whole to reach its floor, which the whole will not do now, and only a picture makes a
   * partition ready: it takes one fresh picture instead. Either way the floor it held for the
   * whole's rows is let go, so a later handover reads the floor it holds then (C5's recheck).
   */
  #uncover(w: Whole, g: number | null): void {
    for (const p of w.reads.parts.values()) {
      if (p.done || p.sub !== null || (g !== null && p.group !== g)) continue
      const at = w.places.get(p.slot)
      // Off, it is left with no SUB.
      rule('selection.5', () => {
        p.need.clear()
        if (p.ready && at !== null) p.places.set(p.slot, at)
        const s = this.#own(p)
        if (!p.ready) s.fresh = true
      })
    }
  }

  /** Puts `END` on a subscription's link at the next drain, if it is out there, and ends it. */
  #unsub(s: Sub): void {
    this.#endMsg(s)
    s.state = 'ended'
    this.#all.delete(s)
    this.#unname(s)
    // A handle the app keeps after its disconnect reaches the subscription: its picture's rows so
    // far, and a half-joined row, go now.
    s.parts = null
    s.cutRow = null
  }

  /**
   * A subscription that ended for good: its links forget its numbers, so a link keeps no
   * subscription it no longer serves, nor the selection and store behind it. A late frame for
   * a number it forgot is told from one it never named by the link's count (C5's review).
   */
  #unname(s: Sub): void {
    if (s.link !== null && s.no >= 0 && s.link.subs.get(s.no) === s) s.link.subs.delete(s.no)
    if (s.prev !== null && s.prev.link.subs.get(s.prev.no) === s) s.prev.link.subs.delete(s.prev.no)
    s.prev = null
  }

  /**
   * A subscription leaves its number and goes on under another: its link keeps that number for
   * a late frame, and forgets the one before it; on a link that is down, it keeps none.
   */
  #leave(s: Sub): void {
    if (s.link !== null && s.no >= 0) {
      if (s.prev !== null && s.prev.link.subs.get(s.prev.no) === s) s.prev.link.subs.delete(s.prev.no)
      s.prev = null
      if (s.link.state === 'up') s.prev = { link: s.link, no: s.no }
      else if (s.link.subs.get(s.no) === s) s.link.subs.delete(s.no)
    }
    s.link = null
    s.no = -1
    s.parts = null
    s.cutRow = null
  }

  /** Puts `END` for the subscription's number, if it is out on a link that is up. */
  #endMsg(s: Sub): void {
    if (s.link !== null && s.link.state === 'up' && (s.state === 'out' || s.state === 'live')) this.#ends.push({ link: s.link, no: s.no })
  }

  // ---- get (pick 15) ----

  /**
   * A one-time read of `rows` at `path`; on the root, every row. With `version`, the row's version
   * beside the value (`get.3`). `floor`, a row's only: a position the answer must be at or past
   * beside the positions seen (a `set(fn)`'s, `write-surface.9`); false for none at all, the store
   * as it stands or a read with no cursor.
   */
  get(net: Net, res: Resource, rows: readonly string[], path: readonly Step[], version = false, floor: Parts | null | false = null): Promise<unknown> {
    const reads = this.#of(net, res)
    const routes = res.routes
    // An open resolves once the layout is learned (`open.2`), so only that rule's off form gets here.
    if (routes === null) return Promise.reject(refused('not-ready', res.name, { detail: 'get() before the resource\'s layout is known', hint: 'Wait for open() to resolve, then read.' }))
    if (rows.length === 0) {
      const now = this.#rootRead(reads)
      if (now === 'answer') return Promise.resolve(everyRow(reads.store))
      if (now !== 'wait') return Promise.reject(notHeld(res.name, now.stopped))
      return new Promise<unknown>((ok, err) => { reads.waiting.push({ ok, err }) })
    }
    const key = rows[0] as string
    const slot = slotOfText(key)
    // The store answers where a holder's picture is in and its place is at the floor this
    // process holds for the slot (M-mono); a stopped subscription holds nothing (C5's review).
    const h = this.#holding(reads, key, slot)
    const need = floor === false ? undefined : higher(reads.positions.at(slot), floor)
    const held = h !== null && h.at !== null && (need === undefined || atOrPast(h.at, need))
    if (answersHere(held)) {
      const store = reads.store
      // The row and its version from the version column, read in the same turn (5.5 pick 2).
      return Promise.resolve(version ? withVersion(store.row(key), path, storedText(store, key)) : valueHere(store, key, path))
    }
    // CL6's count (C9c's pick 3): a trip for a row held is one too many.
    if (held) net.tally.heldTrips++
    return new Promise<unknown>((ok, err) => {
      const read: Read = { kind: 'read', reads, key, slot, path, version, floor, sub: null as unknown as Sub, done: false, ok, err }
      read.sub = new Sub(read, routes.groupOf(slot))
      reads.onetime.add(read)
      this.#all.add(read.sub)
      net.poke()
    })
  }

  /** Whether a one-time read waits for its answer: a `get()` of a row, or of the root. */
  waiting(): boolean {
    for (const reads of this.#reads.values()) if (reads.onetime.size > 0 || reads.waiting.length > 0) return true
    return false
  }

  /** Whether a `connect()` link is open: held by a selection of any resource, not ended (spec/SHELL.md 2.12, "An open `connect()` holds its process until it ends"). */
  watching(): boolean {
    for (const reads of this.#reads.values()) {
      if (reads.whole !== null && reads.whole.links.size > 0) return true
      for (const p of reads.parts.values()) if (p.links.size > 0) return true
    }
    return false
  }

  // ---- Sending (pick 6) ----

  /** Whether a subscription is due to go. */
  due(now: number): boolean {
    if (this.#ends.length > 0) return true
    for (const s of this.#all) if (this.#isDue(s, now)) return true
    return false
  }

  #isDue(s: Sub, now: number): boolean {
    switch (s.state) {
      case 'new': return true
      case 'again': return s.at <= now
      // Its link is up, and the check was answered there or no hint was asked for yet.
      case 'wait': return s.waitOn !== null && s.waitOn.state === 'up' && (!s.asked || s.waitOn.known.has(s.sel.reads.name))
      default: return false
    }
  }

  /** The drain's part: each `END` waiting, then each subscription due, put on its link. */
  send(net: Net): void {
    for (const { link, no } of this.#ends) {
      if (link.state === 'up') link.message((w) => { putEnd(w, { sub: no, code: ENDED, where: null, earliest: null }) })
    }
    this.#ends = []
    for (const s of [...this.#all]) if (this.#isDue(s, net.now)) this.#go(net, s)
  }

  /** The copy a subscription goes to: its group's members turned by the session id, a linked one first, none it left. */
  #target(net: Net, s: Sub): string {
    const routes = s.sel.reads.res.routes
    const members = routes?.members(s.group) ?? []
    if (members.length === 0) fault(`the layout names group ${s.group} with no member`)
    const start = Number(net.session % BigInt(members.length))
    const order = [...members.slice(start), ...members.slice(0, start)]
    let free = order.filter((a) => !s.left.has(a))
    if (free.length === 0) {
      s.left.clear()
      free = order
    }
    return free.find((a) => net.isUp(a)) ?? (free[0] as string)
  }

  /** Puts a subscription's `SUB` on its link, or leaves it waiting on the link's dial or check. */
  #go(net: Net, s: Sub): void {
    const sel = s.sel
    const res = sel.reads.res
    if (res.routes === null) return
    const link = net.linkTo(s.next ?? this.#target(net, s))
    if (link.state !== 'up' || !link.known.has(res.name)) {
      // A SUB goes only where the resource's check was answered: a hint first (2.2).
      if (s.waitOn !== link) s.asked = false
      if (link.state === 'up' && !s.asked) {
        net.hint(res, link)
        s.asked = true
      }
      s.state = 'wait'
      s.waitOn = link
      return
    }
    const cursor = this.#cursorFor(s)
    const no = link.nextSub++
    link.subs.set(no, s)
    const selector = sel.kind === 'whole' ? WHOLE : sel.kind === 'part' ? PARTITION : ONE_READ
    link.message((w) => { putSub(w, { sub: no, resource: res.id, selector, mode: STATE, group: s.group, cursor, key: sel.kind === 'whole' ? null : [sel.key] }) })
    s.link = link
    s.no = no
    s.state = 'out'
    s.waitOn = null
    s.asked = false
    s.next = null
    s.awaiting = cursor.length === 0 || sel.kind === 'read'
    // A picture's parts were let go when it left its last number (#leave).
    s.lastTime = null
  }

  /** A `SUB`'s cursor: the selection's places in its group, the server's positions (`selection.2`); a read's floor. */
  #cursorFor(s: Sub): SlotAt[] {
    const sel = s.sel
    if (sel.kind === 'read') return readCursor(sel)
    if (s.fresh) return []
    const routes = sel.reads.res.routes
    const slots = sel.kind === 'whole' ? sel.places.slots().filter((x) => routes?.groupOf(x.slot) === s.group) : sel.places.slots()
    // Off, each slot's sequence is the client's own count of commits.
    const resume = rule('selection.2', () => slots, slots.map((x) => ({ slot: x.slot, at: { epoch: x.at.epoch, seq: sel.commits } })))
    // Off, it subscribes again with no cursor.
    return rule('subscribe.20', () => resume, [])
  }

  // ---- Reading (picks 7 to 9) ----

  /** A `SNAP`, `DELTA` or `END` on `link`. A throw closes the link. */
  message(net: Net, link: Wire, m: Message): void {
    const no = subNumber(m.body)
    const s = link.subs.get(no) as Sub | undefined
    if (s === undefined) {
      // A number the link named and forgot is a subscription this client ended: its frames in
      // flight may still come, and are dropped. One it never named is a fault.
      if (no < link.nextSub) return
      fault(`a frame for subscription ${no}, which this link never named`)
    }
    const sub = s as Sub
    if (!sub.names(link, no)) {
      // A frame for a subscription this client ended or sent elsewhere: dropped. Off, a picture
      // is taken by the subscription that took its place (`subscribe.10`).
      const live = sub.state === 'out' || sub.state === 'live'
      if (!(m.verb === SNAP && live && !rule('subscribe.10', () => true, false))) return
    }
    try {
      if (m.verb === SNAP) this.#snap(net, sub, readSnap(m.flags, m.body))
      else if (m.verb === DELTA) this.#delta(net, sub, readDelta(m.body))
      else this.#end(net, sub, readEnd(m.body))
    } catch (e) {
      if (e instanceof Refused && e.why === 'MustUnderstand' && m.verb !== END_VERB) this.#must(net, sub)
      else if (e instanceof Unfoldable) this.#stop(net, sub, new Stopped(e.message.replace(/^fero: /, '')))
      else throw e
    }
    // An END to send, or a subscription to send again at once, asks for a drain.
    if (this.due(net.now)) net.poke()
  }

  /** Whether `slot` is the subscription's: its group's by the layout, or its partition's. */
  #ofSub(s: Sub, slot: number): boolean {
    const sel = s.sel
    if (sel.kind !== 'whole') return slot === sel.slot
    return sel.reads.res.routes?.groupOf(slot) === s.group
  }

  #snap(net: Net, s: Sub, snap: Snap): void {
    if (s.state !== 'out') fault('a picture for a subscription that has its picture')
    if (snap.first) {
      if (s.parts !== null) fault('a picture\'s first part inside a picture')
      s.parts = []
      s.cutRow = null
    } else if (s.parts === null) {
      fault('a picture\'s part with no first part before it')
    }
    const parts = s.parts as Row[]
    const joined = join(s, snap)
    if (joined !== null) parts.push(joined)
    for (const r of snap.rows) parts.push(r)
    if (snap.head !== null) {
      const h = snap.head
      const bytes = new Uint8Array(Math.min(h.whole, Math.max(h.piece.length, CUT_START)))
      bytes.set(h.piece)
      s.cutRow = { key: h.key, version: h.version, whole: h.whole, bytes, n: h.piece.length }
    }
    // Off, each part goes in as it comes, a picture of its own.
    const whole = rule('subscribe.37', () => true, false)
    if (whole && !snap.last) return
    s.parts = snap.last ? null : []
    this.#picture(net, s, parts, snap.place)
  }

  /** A picture, whole: its checks, then the store as one change (picks 7 and 10). */
  #picture(net: Net, s: Sub, rows: readonly Row[], place: readonly SlotAt[] | null): void {
    const sel = s.sel
    const reads = sel.reads
    if (place !== null) {
      for (const x of place) if (!this.#ofSub(s, x.slot)) fault(`a picture's place names slot ${x.slot}, not its subscription's`)
      if (sel.kind !== 'whole' && place.length !== 1) fault('a partition\'s picture whose place is not its slot alone')
      reads.positions.seeAll(place)
    }
    const named = place === null ? null : new Map(place.map((x) => [x.slot, x.at]))
    const inPic = new Map<string, Row>()
    for (const r of rows) {
      checkKey(r.key, [])
      const k = r.key[0] as string
      if (sel.kind !== 'whole' && k !== sel.key) fault('a partition\'s picture holding another row')
      const slot = slotOfText(k)
      if (sel.kind === 'whole' && !(named === null ? this.#ofSub(s, slot) : named.has(slot))) fault(`a picture's row of slot ${slot}, which its place does not name`)
      inPic.set(k, r)
    }
    if (sel.kind === 'read') {
      this.#answer(net, s, sel, rows[0] ?? null)
      return
    }
    // A picture behind the floor this process holds, of a partition's own subscription or of a
    // selection that shows rows already, is not taken: it would show a row older than one seen
    // here. It goes again elsewhere, as on END retry. A whole not ready yet takes it, and is
    // ready once its DELTAs reach the floor (2.14 pick 7's amendment).
    if (place !== null && (sel.kind === 'part' || sel.ready) && this.#behind(reads, place)) {
      this.#again(net, s, null, true)
      return
    }
    const store = reads.store
    // The handover (pick 10): a partition with its own SUB that is ahead keeps its row.
    const skip = new Set<string>()
    if (sel.kind === 'whole') {
      for (const p of reads.parts.values()) {
        if (p.done || p.sub === null || p.group !== s.group) continue
        const mine = p.places.get(p.slot)
        const theirs = named?.get(p.slot)
        if (mine === null || (theirs !== undefined && atOrPast(theirs, mine))) this.#handOver(reads, p)
        else skip.add(p.key)
      }
    }
    const removes: string[] = []
    // Held rows of its slots that the picture lacks are removed (`subscribe.11`). Off, none is.
    if (rule('subscribe.11', () => true, false)) {
      for (const k of sel.kind === 'whole' ? store.keys() : [sel.key]) {
        if (inPic.has(k) || skip.has(k) || store.row(k) === undefined) continue
        const slot = slotOfText(k)
        if (sel.kind === 'part' || (named === null ? this.#ofSub(s, slot) : named.has(slot))) removes.push(k)
      }
    }
    // Rows whose version differs are put (`subscribe.12`).
    const puts: { key: string, version: Parts, value: unknown }[] = []
    for (const [k, r] of inPic) {
      if (skip.has(k)) continue
      if (store.row(k) === undefined || store.version(k) !== versionNo(r.version)) puts.push({ key: k, version: r.version, value: r.value })
    }
    const places: (Parts | undefined)[] = []
    const entries = fold(reads.folder, pictureWrite(removes, puts), places)
    // The slots take its place (`subscribe.13`). Off, the cursor is not set.
    if (place !== null) rule('subscribe.13', () => { for (const x of place) sel.places.set(x.slot, x.at) })
    if (place !== null) {
      s.state = 'live'
      s.fresh = false
      // A whole not ready yet waits in each slot where the picture is behind the floor.
      if (sel.kind === 'whole' && !sel.ready) {
        for (const x of place) {
          const floor = reads.positions.at(x.slot)
          if (floor !== undefined && past(floor, x.at)) sel.need.set(x.slot, floor)
          else sel.need.delete(x.slot)
        }
      }
    }
    this.#notify(net, reads, entries, places, undefined)
    // A callback may have ended the selection: nothing more is done for it (C5's review).
    if (sel.done) return
    if (sel.kind === 'whole' && place !== null) {
      sel.has.add(s.group)
      sel.stopped.delete(s.group)
      this.#readyWhole(sel)
      this.#coverAll(reads, s.group)
    } else if (sel.kind === 'part' && place !== null) {
      this.#ready(sel)
    }
    this.#told(net, reads)
  }

  /** Whether a picture's place is behind this process's floor in some slot. */
  #behind(reads: Reads, place: readonly SlotAt[]): boolean {
    for (const x of place) {
      const floor = reads.positions.at(x.slot)
      if (floor !== undefined && past(floor, x.at)) return true
    }
    return false
  }

  /**
   * A whole is ready once every group's picture is in, they cover every slot (`selection.1`)
   * and it is at the floor wherever a picture came from behind it. Off, at the first picture.
   */
  #readyWhole(w: Whole): void {
    if (w.ready) return
    const groups = w.reads.res.routes?.groups().length ?? 0
    if (rule('selection.1', () => w.has.size >= groups && w.places.count === SLOTS && w.need.size === 0, true)) this.#ready(w)
  }

  /**
   * A selection's cursor moved, it stopped or it ended: the root reads that wait are answered or
   * refused once `#rootRead` says so; then the writes are told.
   */
  #told(net: Net, reads: Reads): void {
    if (reads.waiting.length > 0) {
      const now = this.#rootRead(reads)
      if (now !== 'wait') {
        for (const x of reads.waiting.splice(0)) {
          if (now === 'answer') x.ok(everyRow(reads.store))
          else x.err(notHeld(reads.name, now.stopped))
        }
      }
    }
    net.moved(reads.name)
  }

  /**
   * What a root `get()` does now (M-mono). It answers once the ready whole's place in every slot
   * is at the floor this process holds, and waits while some slot is behind. It is refused
   * `not-held` with no ready whole, or where a slot behind the floor is a stopped group's, whose
   * place never moves, so the wait would never end (2.14 pick 15's recheck amendment).
   */
  #rootRead(reads: Reads): 'answer' | 'wait' | { stopped: number | null } {
    const w = reads.whole
    if (w === null || w.done || !w.ready) return { stopped: null }
    if (reads.positions.reached(w.places)) return 'answer'
    if (w.stopped.size > 0) {
      for (const slot of reads.positions.behind(w.places)) {
        const g = reads.res.routes?.groupOf(slot)
        if (g !== undefined && w.stopped.has(g)) return { stopped: g }
      }
    }
    return 'wait'
  }

  /** A selection is ready: each link's first call is queued. */
  #ready(sel: Whole | Part): void {
    if (sel.ready) return
    sel.ready = true
    for (const l of sel.links) l.due()
  }

  /**
   * The partition hands over to the whole: `END` on its own SUB, and it reads the whole's rows
   * (pick 10). If its own picture had not come, it is ready once the whole is at its floor.
   */
  #handOver(reads: Reads, p: Part): void {
    if (p.sub === null) return
    this.#unsub(p.sub)
    p.sub = null
    this.#coverReady(reads, p)
  }

  /** A one-time read's picture: its answer, and nothing kept (`get.1`). */
  #answer(net: Net, s: Sub, read: Read, row: Row | null): void {
    if (read.done) return
    if (keepsRow() && row !== null) fold(read.reads.folder, pictureWrite([], [{ key: read.key, version: row.version, value: row.value }]))
    read.done = true
    // Settled: the `END end` that follows it is dropped as a frame of an ended subscription.
    this.#readOver(s, read)
    // With `version`, the picture row's version as text (SNAP field 7; 5.5 pick 2).
    if (read.version) read.ok(row === null ? undefined : withVersion(row.value, read.path, versionText(row.version.epoch, row.version.seq)))
    else read.ok(row === null ? undefined : leafAt(freeze(row.value), read.path))
    this.#told(net, read.reads)
  }

  /** A record's slot (`positions.1`), checked against its subscription; -1 for a skipped record on a whole link. */
  #slotOf(s: Sub, rec: LogRecord): number {
    const sel = s.sel as Whole | Part
    const b = rec.body
    let slot: number
    if (b.kind === 'change' || b.kind === 'outcome') {
      const rows = b.kind === 'change' ? b.change.rows : b.rows
      if (rows.length === 0) fault('a record with no row')
      const step = rows[0] as Step
      if (sel.kind === 'part' && !(rows.length === 1 && step === sel.key)) fault('a record of another partition on a partition\'s link')
      slot = slotOfStep(step)
    } else if (b.kind === 'mark') {
      if (sel.kind === 'part') fault('a bare mark on a partition\'s link')
      slot = b.slot
    } else {
      // A record a reader may skip: on a partition's link its slot is the partition's (pick 8).
      if (sel.kind === 'whole') return -1
      slot = sel.slot
    }
    if (!this.#ofSub(s, slot)) fault(`a record of slot ${slot}, not its subscription's`)
    return slot
  }

  #delta(net: Net, s: Sub, d: Delta): void {
    const sel = s.sel
    if (sel.kind === 'read') fault('a DELTA on a one-time read')
    if (s.state === 'out') {
      if (s.awaiting || s.parts !== null) fault('a DELTA before its subscription\'s picture')
      // A subscription that went with a cursor is resumed with no picture.
      s.state = 'live'
    }
    if (s.state !== 'live') fault('a DELTA on a subscription that is not live')
    const live = sel as Whole | Part
    const reads = live.reads
    const listed = new Map<number, Parts>()
    for (const t of d.touched) {
      if (!this.#ofSub(s, t.slot)) fault(`a DELTA listing slot ${t.slot}, not its subscription's`)
      listed.set(t.slot, t.at)
    }
    reads.positions.seeAll(d.touched)
    // Every way out of the runs, a gap, a fresh picture and a fault among them, may come after a
    // run that folded a write's version: the writes waiting on this selection are told then too
    // (`subscribe.25`; C5's review).
    try {
      const part = live.kind === 'part'
      const each = perRun()
      const merged: Entry[] = []
      const mergedAt: (Parts | undefined)[] = []
      let time: number | undefined
      for (const run of d.runs) {
        time = timeOf(s.lastTime, run.timeStep)
        s.lastTime = time
        const moved = new Map<number, Parts>()
        let taken: Taken[] = []
        for (const rec of run.records) {
          const slot = this.#slotOf(s, rec)
          if (slot < 0) {
            this.#fresh(s)
            return
          }
          const top = listed.get(slot)
          if (top === undefined) return fault(`a record of slot ${slot}, which its DELTA does not list`)
          const v = { epoch: top.epoch, seq: rec.seq }
          const at = moved.get(slot) ?? live.places.get(slot) ?? ZERO
          if (!past(v, at)) {
            // At or below the cursor: applied already, dropped (`selection.3`). Off, applied again.
            if (rule('selection.3', () => true, false)) continue
          } else if (part) {
            if (past(v, top)) fault('a record past its slot\'s listed sequence')
          } else if (!(v.epoch === at.epoch && v.seq === at.seq + 1)) {
            // Past the next: a gap (`subscribe.14`). Off, it is taken all the same.
            if (rule('subscribe.14', () => true, false)) {
              this.#again(net, s, null, true)
              return
            }
          }
          moved.set(slot, v)
          if (rec.body.kind === 'change') taken.push({ change: rec.body.change, version: v })
        }
        if (live.kind === 'whole') taken = this.#owned(reads, taken)
        const places: (Parts | undefined)[] = []
        const entries = fold(reads.folder, runWrite(taken), places)
        this.#move(live, moved)
        if (each) {
          this.#notify(net, reads, entries, places, time)
          // A callback may have ended the selection, or the resource: its later runs are not
          // folded, and nothing more is done for it, so no row comes back after its rows were
          // removed and no partition is handed over to it (C5's review).
          if (s.state !== 'live') return
        } else {
          for (const e of entries) merged.push(e)
          for (const p of places) mergedAt.push(p)
        }
      }
      if (!each) {
        this.#notify(net, reads, merged, mergedAt, time)
        if (s.state !== 'live') return
      }
      if (part) {
        // A partition's cursor moves to its slot's listed sequence, the other partitions' records counted.
        const ahead = new Map<number, Parts>()
        for (const [slot, at] of listed) if (past(at, live.places.get(slot) ?? ZERO)) ahead.set(slot, at)
        this.#move(live, ahead)
      } else {
        for (const [slot, at] of listed) {
          if (past(at, live.places.get(slot) ?? ZERO)) {
            this.#again(net, s, null, true)
            return
          }
        }
        // A partition with its own SUB hands over once the whole has reached it (pick 10).
        for (const p of reads.parts.values()) {
          if (p.done || p.sub === null || p.group !== s.group) continue
          const mine = p.places.get(p.slot)
          const theirs = live.places.get(p.slot)
          if (mine === null || (theirs !== null && atOrPast(theirs, mine))) this.#handOver(reads, p)
        }
        // A whole that waits for the floor, and the partitions that read it, may be ready now.
        if (!live.ready) {
          for (const [slot, floor] of live.need) {
            const at = live.places.get(slot)
            if (at !== null && atOrPast(at, floor)) live.need.delete(slot)
          }
          this.#readyWhole(live)
        }
        this.#coverAll(reads, s.group)
      }
    } finally {
      this.#told(net, reads)
    }
  }

  /** Each slot's cursor moves to its last record taken (`subscribe.16`). Off, it stays. */
  #move(sel: Whole | Part, moved: ReadonlyMap<number, Parts>): void {
    rule('subscribe.16', () => { for (const [slot, v] of moved) sel.places.set(slot, v) })
  }

  /**
   * A whole's records of a partition with its own SUB (pick 10): one at or below the
   * partition's cursor was applied by it, and is dropped; one past it means the whole has
   * passed the partition, which hands over first.
   */
  #owned(reads: Reads, taken: Taken[]): Taken[] {
    if (reads.parts.size === 0) return taken
    return taken.filter((t) => {
      const k = t.change.rows[0]
      const p = typeof k === 'string' ? reads.parts.get(k) : undefined
      if (p === undefined || p.done || p.sub === null) return true
      const mine = p.places.get(p.slot)
      if (mine !== null && !past(t.version, mine)) return false
      this.#handOver(reads, p)
      return true
    })
  }

  /**
   * A selection's commit: the whole takes every entry, a partition its row's (pick 13). `places`
   * holds each entry's place, the place of its row's last change: a partition's `c.version`,
   * made from it when first read (`connect.9`; spec/SURFACE.md 5.5 pick 4). A whole's has none.
   */
  #notify(net: Net, reads: Reads, entries: readonly Entry[], places: readonly (Parts | undefined)[], time: number | undefined): void {
    if (entries.length === 0) return
    const w = reads.whole
    if (w !== null && w.ready && !w.done) {
      w.commits++
      deliver(net.tally, w.links, () => commit(net.tally, false, entries, time, undefined, this.#cursorNow(w)), net.print)
    }
    for (let i = 0; i < entries.length; i++) {
      const e = entries[i] as Entry
      const p = reads.parts.get(e.key)
      if (p === undefined || !p.ready || p.done) continue
      p.commits++
      deliver(net.tally, p.links, () => commit(net.tally, false, [e], time, places[i], this.#cursorNow(p)), net.print)
    }
  }

  #end(net: Net, s: Sub, e: End): void {
    const sel = s.sel
    if (e.earliest !== null) sel.reads.positions.seeAll(e.earliest)
    const elsewhere = e.code === RETRY || e.code === BACKPRESSURE || e.code === MOVED
    if (sel.kind === 'read') {
      if (sel.done) {
        this.#readOver(s, sel)
        return
      }
      // A one-time read that could not be answered there goes elsewhere; `end` before its picture too.
      if (elsewhere || e.code === ENDED) {
        this.#again(net, s, e.code === MOVED ? e.where : null, false)
        return
      }
      this.#readOver(s, sel)
      sel.err(fromWire(e.code, { outcome: 'refused', resource: sel.reads.name, key: [sel.key], detail: 'the one-time read' }))
      return
    }
    if (elsewhere) {
      this.#again(net, s, e.code === MOVED ? e.where : null, false)
      return
    }
    s.state = 'ended'
    this.#stop(net, s, new Stopped(`END ${codeName(e.code) ?? e.code}`))
  }

  #readOver(s: Sub, read: Read): void {
    s.state = 'ended'
    this.#all.delete(s)
    this.#unname(s)
    read.reads.onetime.delete(read)
  }

  /**
   * Sends the subscription elsewhere with its cursor (`subscribe.18`, `.20`): `where` if
   * `END moved` named one, else a member it did not leave, after `AGAIN_MS`.
   */
  #again(net: Net, s: Sub, where: string | null, end: boolean): void {
    if (end) this.#endMsg(s)
    const from = s.link?.address ?? s.waitOn?.address
    // Leave that server. Off, it may go back there.
    if (from !== undefined) rule('subscribe.18', () => { s.left.add(from) })
    s.next = where
    this.#leave(s)
    s.waitOn = null
    s.state = 'again'
    s.at = net.now + AGAIN_MS
  }

  /** A must-understand item (SHAPES 11.11 rule 4): again once, with an empty cursor; one in that picture stops it. */
  #must(net: Net, s: Sub): void {
    if (s.fresh && s.state === 'out') {
      this.#stop(net, s, new Stopped('a value or record this client must understand and does not, in a fresh picture'))
      return
    }
    this.#fresh(s)
  }

  /** Subscribes again at once, at the same server, with an empty cursor, for a fresh picture. */
  #fresh(s: Sub): void {
    this.#endMsg(s)
    s.next = s.link?.address ?? null
    s.fresh = true
    this.#leave(s)
    s.state = 'new'
  }

  /** Stops a subscription for good, with one named fault (pick 9). */
  #stop(net: Net, s: Sub, e: Stopped): void {
    if (s.state === 'stopped') return
    this.#endMsg(s)
    s.state = 'stopped'
    this.#all.delete(s)
    this.#unname(s)
    s.parts = null
    s.cutRow = null
    net.fault(-1, e)
    const sel = s.sel
    if (sel.kind === 'read') {
      sel.reads.onetime.delete(sel)
      // Every failure an app sees is a FeroError (`error-shape.1`): the stop's code, refused.
      if (!sel.done) {
        sel.err(fromWire(e.code, {
          outcome: 'refused', resource: sel.reads.name, key: [sel.key], detail: `the one-time read: ${e.message.replace(/^fero: a live link stopped: /, '')}`,
          ...(e.code === READ_ENDED ? { hint: 'The server holds a value or a key there that this client cannot read, so get() cannot answer it.' } : {}),
        }))
      }
    } else if (sel.kind === 'whole') {
      sel.stopped.add(s.group)
      this.#uncover(sel, s.group)
    }
    this.#told(net, sel.reads)
  }

  // ---- Links and the resource (picks 6, 9, 16 and 17) ----

  /** A link is lost: each subscription on it, or waiting on it, goes elsewhere. */
  lost(net: Net, link: Wire): void {
    this.#ends = this.#ends.filter((x) => x.link !== link)
    for (const s of this.#all) {
      if (s.waitOn === link || (s.link === link && (s.state === 'out' || s.state === 'live'))) this.#again(net, s, null, false)
    }
  }

  /**
   * The check on `link` for `res` was refused for good, with the wire's `code`: each
   * subscription waiting on it stops, and a one-time read rejects with that code.
   */
  refusedCheck(net: Net, res: Resource, link: Wire, code: number): void {
    for (const s of [...this.#all]) {
      if (s.state === 'wait' && s.waitOn === link && s.sel.reads.res === res) this.#stop(net, s, new Stopped(`its check on ${link.address}: ${codeName(code) ?? code}`, code))
    }
  }

  /**
   * Where a selection here holds `key`'s row in `slot` (pick 16): the place its holder has
   * reached there, `at` null while its picture is pending, which holds a write too (C5's
   * review); null when none holds it.
   */
  heldAt(res: string, slot: number, key: string | null): { at: Parts | null } | null {
    const reads = this.#reads.get(res)
    return reads === undefined ? null : this.#holding(reads, key, slot)
  }

  /** The resource ended: its links end as at their last disconnect, and its reads in flight are refused. */
  destroyed(net: Net, res: Resource): void {
    const reads = this.#reads.get(res.name)
    if (reads === undefined || reads.res !== res) return
    for (const p of [...reads.parts.values()]) for (const l of [...p.links]) l.end()
    if (reads.whole !== null) for (const l of [...reads.whole.links]) l.end()
    for (const read of [...reads.onetime]) {
      this.#endMsg(read.sub)
      this.#readOver(read.sub, read)
      read.err(refused('destroyed', res.name, { key: [read.key], detail: 'destroy() while a read was in flight' }))
    }
    for (const x of reads.waiting.splice(0)) x.err(refused('destroyed', res.name, { detail: 'destroy() while a read was in flight' }))
    this.#reads.delete(res.name)
  }

  /** The positions seen of `res`, made at its first use. */
  positions(net: Net, res: Resource): Positions { return this.#of(net, res).positions }

  /** How many subscriptions are not ended (for the tests). */
  get live(): number { return this.#all.size }

  /** The keys of the rows the store of `res` holds (for the tests). */
  held(res: string): string[] { return this.#reads.get(res)?.store.keys() ?? [] }
}

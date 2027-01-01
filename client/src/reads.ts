// One resource's read side (client DESIGN 2.8, 2.9): its store, the selections that hold its rows
// live, and what each frame of their subscriptions does.
//
// It has one store (data.ts) and, at most, one whole-resource selection and one selection per
// partition (a row's key, or in groups a room's). A whole is one `SUB` per group of the layout, selector 1,
// state mode (`selection.1`); a partition is one `SUB` of selector 2, or none while the whole's
// picture of its group is in (`selection.4`). Later `connect`s share a selection by a count
// (`hold.1`'s client half); the last `disconnect` sends `END` on each of its subscriptions
// (`subscribe.27`). A one-time read is a subscription too, selector 3.
//
// A selection keeps its place per slot, and a whole its groups' in their logs, its cursor, as the
// server's positions only (`selection.2`). A picture goes in as one change: held rows of its slots that it lacks are
// removed, rows whose version differs are put, and its slots take its place (`subscribe.10` to
// `.13`, `.37`). A `DELTA`'s record at or below its slot's place is dropped (`selection.3`); on a
// whole link the next is taken and past it is a gap (`subscribe.14`); each taken record is folded
// once and its slot's place moves to it (`subscribe.15`, `.16`). As the whole's picture of a
// group comes, each partition of it with a `SUB` of its own hands over, and one ahead of the
// picture leaves its row, so no row goes back; when the whole ends, a partition it covered
// subscribes again from its row's place, the whole's for its slot or where it was ahead, or, not
// ready yet, for a fresh picture (`selection.5`).
import { on, rule } from './rule.ts'
import { Refused } from './codec/num.ts'
import { type Message, DELTA, END, SNAP } from './codec/frame.ts'
import { BACKPRESSURE, ENDED, END_CODE, EXPIRED, MOVED, RETRY, codeName } from './codec/code.ts'
import { type Delta, type End, type Row, type Run, type Snap, readDelta, readEnd, readSnap } from './codec/flow.ts'
import { type EntryAt, type GroupAt, type SlotAt } from './codec/cursor.ts'
import { type Change, type Step } from './codec/change.ts'
import { type LogRecord } from './codec/record.ts'
import { slotOfStep, slotOfText } from './codec/slot.ts'
import { type Parts, versionText } from './codec/version.ts'
import { type RowKey, type Store, freeze, store as newStore } from './data.ts'
import { type Places, Positions, type WholeAt, ZERO, atOrPast, cursorText, past, placeIn, withGroup } from './positions.ts'
import { type Entry, type Folder, type Put, type Taken, Unfoldable, adds, checkKey, commit, deliver, fold, foldIn, partAt, perRun, pictureWrite, runWrite, storedAt, storedText, timeOf, versionNo } from './fold.ts'
import { type Callback, type LinkArgs, type LinkSource, LiveLink, says } from './connect.ts'
import { type Ends, type GetOpts, NAMED, PLAIN, answersHere, endsOf, everyRow, keepsRow, leafAt, namedStep, notHeld, rowsObject, valueHere, waitOf, withVersion } from './get.ts'
import { type FeroError, fromWire, refused } from './error.ts'
import { LinkFault } from './link.ts'
import { type Net } from './net.ts'
import { type Resource } from './opens.ts'
import { KeptRows } from './kept.ts'
import { Picture } from './picture.ts'
import { type Sub, type Subs } from './subs.ts'
import { View, shown } from './view.ts'

const NONE: ReadonlySet<string> = new Set()
const NOWHERE: ReadonlyMap<number, Parts> = new Map()
/** The rows of a whole that go in or out at once, where no one sees them go. */
const SOME = 1024
/** A picture's row, as a store takes it. */
const putOf = (r: Row): Put => ({ key: r.key as unknown as RowKey, version: versionNo(r.version), value: r.value })

/** A frame the client cannot take: its link closes (`links.3`'s client half). */
function fault(what: string): never { throw new LinkFault(what) }

/**
 * A subscription that stops for good, and its named fault. `code` is the 11.7 code a one-time
 * read and a link's `closed` reject with (`error-shape.1`; `connect.8`): `ended` when it has no
 * wire code of its own (V5-108). A name for a must-understand item is SHAPES question 33's.
 */
class Stopped extends Error {
  readonly code: number
  constructor(what: string, code = ENDED) {
    super(`fero: a live link stopped: ${what}`)
    this.name = 'Stopped'
    this.code = code
  }
}

interface Base {
  readonly reads: Reads
  holds: number
  /** While it lingers, its last link ended: the drop of the timer that ends it (`share.2`). */
  linger: (() => void) | null
  ready: boolean
  readonly links: Set<LiveLink>
  /** Its count of commits: only `selection.2`'s off form reads it. */
  commits: number
  done: boolean
  /** Its place per slot. */
  readonly places: Places
  /**
   * Per slot, the floor it must reach before it is ready: the highest position this process had
   * seen there when its rows came, where they came from behind it (2.8).
   */
  readonly need: Map<number, Parts>
}

/** A whole resource's selection. */
interface Whole extends Base, WholeAt {
  readonly kind: 'whole'
  readonly subs: Map<number, Sub>
  /** The groups whose picture is in. */
  readonly has: Set<number>
  /**
   * The rows that were ahead of its place as their partitions handed over, each with its own place:
   * the partition applied the records up to there, so none may put the row back (`positions.2`).
   */
  readonly left: Map<string, { readonly slot: number, readonly at: Parts }>
}

/** A partition's selection. */
interface Part extends Base {
  readonly kind: 'part'
  readonly key: string
  readonly slot: number
  /** Its slot's group; -1 while the layout is not known (`open.4`). */
  group: number
  /** Its own subscription, or null while the whole covers it. */
  sub: Sub | null
}

/** A one-time read. */
interface Read {
  readonly kind: 'read'
  readonly reads: Reads
  /** Its partition, which comes whole. */
  readonly key: string
  readonly slot: number
  /** What it reads there: a row, or in groups a room, its one step; and the path below. */
  readonly rows: readonly string[]
  readonly path: readonly Step[]
  /** Whether it answers `{ value, version }`, and whether its group's leader does (`get.3`). */
  readonly opts: GetOpts
  readonly ok: (v: unknown) => void
  readonly err: (e: unknown) => void
}

/** A link that is open, and its lens's path. */
export interface LinkAt { readonly path: readonly Step[], readonly link: LiveLink }

/** What a subscription serves: a selection, or a one-time read. */
export type Served = Whole | Part | Read

/** What a subscription of this file serves: a log reader's are log.ts's. */
const selOf = (s: Sub): Served => s.sel as Served

/** Entries by their room, each room's in their order, with the place of its last change among them. */
const byRoom = (entries: readonly Entry[], places: readonly (Parts | undefined)[]): Map<string, { own: Entry[], at: Parts | undefined }> => {
  const out = new Map<string, { own: Entry[], at: Parts | undefined }>()
  for (const [i, e] of entries.entries()) {
    const at = places[i]
    const room = out.get(e.partition)
    if (room === undefined) out.set(e.partition, { own: [e], at })
    else {
      room.own.push(e)
      if (at !== undefined && (room.at === undefined || past(at, room.at))) room.at = at
    }
  }
  return out
}

/** One resource's read side. */
export class Reads {
  readonly res: Resource
  readonly positions = new Positions()
  readonly #net: Net
  readonly #subs: Subs
  /** Made when first asked for: its rows are in groups or not by then, as the resource says. */
  #made: Folder | null = null
  #whole: Whole | null = null
  readonly #parts = new Map<string, Part>()
  /** The partitions that read the whole's rows and wait for it, so a `DELTA` looks at these alone. */
  readonly #behind = new Set<Part>()
  /** The one-time reads with no answer yet, each with its subscription. */
  readonly #onetime = new Map<Read, Sub>()
  /** Root `get()`s that wait for the ready whole to reach this process's floor in every slot. */
  readonly #waiting: { version: boolean, ok: (v: unknown) => void, err: (e: unknown) => void }[] = []
  /** The rows closed selections left, under a hold as a size (`share.3`). */
  readonly #kept = new KeptRows()

  constructor(net: Net, subs: Subs, res: Resource) {
    this.#net = net
    this.#subs = subs
    this.res = res
  }

  get #folder(): Folder {
    const fault = (why: unknown): void => { this.#net.fault(-1, why) }
    return this.#made ??= { store: newStore(this.#net.rt, this.res.depth === 2, fault), tally: this.#net.tally, fault }
  }
  get #store(): Store { return this.#folder.store }

  /** The layout is known, maybe only now (`open.4`): each partition has its group, and the whole its SUBs. */
  learned(): void {
    for (const p of this.#parts.values()) if (p.group < 0) p.group = this.#groupOf(p.slot)
    if (this.#whole?.subs.size === 0) this.#subscribe(this.#whole)
    this.#net.poke()
  }

  get name(): string { return this.res.name }

  /** The rows its store holds, each by its name there (for the tests). */
  keys(): string[] {
    const out: string[] = []
    const store = this.#made?.store
    store?.each((part, key) => { out.push(store.name(part, key)) })
    return out
  }

  /** Whether a one-time read waits for its answer: a `get()` of a row, or of the root. */
  get waiting(): boolean { return this.#onetime.size > 0 || this.#waiting.length > 0 }

  /** Whether a `connect()` link is open: held by a selection, not ended. */
  get watching(): boolean {
    if (this.#whole !== null && this.#whole.links.size > 0) return true
    for (const p of this.#parts.values()) if (p.links.size > 0) return true
    return false
  }

  /** Its `connect()` links that are open, for `f.cluster`. */
  * opened(): Generator<LinkAt> {
    if (this.#whole !== null) for (const link of this.#whole.links) yield { path: [], link }
    for (const p of this.#parts.values()) for (const link of p.links) yield { path: [p.key, ...link.path], link }
  }

  // ---- connect (2.9) ----

  /**
   * A link on `rows` (none: the root; one: a row, or in groups a room; two: a row of a room) and
   * `path` below it, ended by `ends`'s signal and until too.
   */
  connect(rows: readonly string[], path: readonly Step[], fn: Callback | null, ends?: LinkArgs): LiveLink {
    // Off, each connect makes a selection of its own, with its own SUBs.
    const share = rule('hold.1', () => true, false)
    let sel: Whole | Part, no: FeroError | null = null
    if (rows.length === 0) {
      const had = this.#whole
      if (share && had !== null && !had.done) sel = had
      else {
        no = this.#net.guard?.opens(this) ?? null
        sel = this.#newWhole()
      }
    } else {
      const key = rows[0] as string
      const had = this.#parts.get(key)
      sel = share && had !== undefined && !had.done ? had : this.#newPart(key)
    }
    sel.holds++
    // Inside its linger it is taken back, with no trip where it is at the floor.
    if (this.#unlinger(sel)) {
      this.#retake(sel)
      if (sel.kind === 'whole') this.#net.guard?.again(this)
    }
    // A row of a room is a place below its partition, as a field is.
    const link = new LiveLink(this.#source(sel), rows.length < 2 ? path : [...rows.slice(1), ...path], fn)
    sel.links.add(link)
    this.#net.pulse.beat()
    // Its ends first: one that has come ends it before its picture, held here or not (`connect.10`).
    if (ends !== undefined) link.listen(ends.signal, ends.until)
    if (no !== null) this.over(no)
    else if (sel.ready) link.due()
    this.#net.poke()
    return link
  }

  #newWhole(): Whole {
    const kept = this.#kept.take(null)
    const at = kept?.at as WholeAt | undefined
    const w: Whole = { kind: 'whole', reads: this, holds: 0, linger: null, ready: false, links: new Set(), commits: 0, done: false, places: at?.places ?? new Map(), cursor: at?.cursor ?? [], need: new Map(), subs: new Map(), has: new Set(), left: new Map() }
    this.#whole = w
    this.#subscribe(w)
    if (kept !== null) {
      // As at a picture ("The handover"): a partition ahead of their place keeps its own row, ready or not.
      const ahead = new Set<string>()
      for (const [g, s] of w.subs) {
        s.unsaid = true
        w.has.add(g)
        for (const k of this.#joined(w, g, w.places)) ahead.add(k)
      }
      this.#putBack(kept.rows.filter((r) => !ahead.has(r.key[0])))
      w.ready = true
      this.#retake(w)
    }
    return w
  }

  /**
   * Rows kept go back into the store, as one change no link is told: none shows them yet, but for
   * a row a partition holds at its version, which stays the object its links gave.
   */
  #putBack(rows: readonly Put[]): void { foldIn(this.#folder, pictureWrite([], rows.filter((r) => this.#differs(r)))) }

  /** Whether the store lacks a row, or has it at another version. */
  #differs({ key: [part, key], version }: Put): boolean { return this.#store.row(part, key) === undefined || this.#store.version(part, key) !== version }

  /** A whole's SUBs, one a group: none before the layout is known, which sends them (`open.4`). */
  #subscribe(w: Whole): void {
    for (const g of this.res.routes?.groups() ?? []) w.subs.set(g, this.#subs.open(w, g))
  }

  #groupOf(slot: number): number { return this.res.routes?.groupOf(slot) ?? -1 }

  #newPart(key: string): Part {
    const kept = this.#kept.take(key)
    const slot = slotOfText(key)
    const group = this.#groupOf(slot)
    const p: Part = { kind: 'part', reads: this, key, slot, group, holds: 0, linger: null, ready: false, links: new Set(), commits: 0, done: false, places: new Map(), need: new Map(), sub: null }
    this.#parts.set(key, p)
    // Inside a live whole, no SUB of its own (`selection.4`). Off, it sends its own.
    if (rule('selection.4', () => this.#covers(group), false)) this.#coverReady(p)
    else {
      p.sub = this.#subs.open(p, group)
      // Behind the floor the row is dropped, for a fresh picture (`#retake` says why).
      if (kept !== null && this.#floorPast({ slot, at: kept.at as Parts }) === null) {
        this.#putBack(kept.rows)
        p.sub.unsaid = true
        p.places.set(slot, kept.at as Parts)
        p.ready = true
      }
    }
    return p
  }

  /** What a link asks of its selection. */
  #source(sel: Whole | Part): LinkSource {
    const { tally, print } = this.#net
    const part = sel.kind === 'whole' ? undefined : sel.key
    return {
      resource: this.name,
      key: part === undefined ? [] : [part],
      ready: () => sel.ready,
      // Every row, or a room's, is the link's own view of them.
      value: (path, link) => (part === undefined || (path.length === 0 && this.#store.grouped)
        ? (link.view ??= new View(shown(this.#store, part))).proxy : valueHere(this.#store, part, path)),
      cursor: () => this.#cursorNow(sel),
      // A first commit's c.version: the row's at the picture, taken from the version column now.
      first: (path) => {
        const store = this.#store
        const row = store.grouped ? path[0] as string | undefined : undefined
        const at = part === undefined ? undefined : row === undefined ? partAt(store, part) : storedAt(store, part, row)
        return commit(tally, store.grouped, true, adds(store, part, row), undefined, at, this.#cursorNow(sel), null, this.name)
      },
      drop: (link) => { this.#drop(sel, link) },
      print,
      fault: (e) => { this.#net.fault(-1, e) },
    }
  }

  /** The selection's place now, made into text when called. */
  #cursorNow(sel: Whole | Part): () => string {
    const { res } = this
    const place = sel.kind === 'whole' ? sel.cursor : { slot: sel.slot, at: this.#placeOf(sel) ?? ZERO }
    return () => cursorText(res.id, res.incarnation, place)
  }

  // ---- Who holds a row (2.8, "The handover") ----

  /** Whether the whole's picture of group `g` is in: a stop ends the whole, so its subscription goes on. */
  #covers(g: number): boolean {
    const w = this.#whole
    return w !== null && !w.done && w.has.has(g)
  }

  /** The whole's place for a slot of group `g`: null before that group's picture, which names the slots something was written to alone. */
  #wholeAt(w: Whole, g: number, slot: number): Parts | null { return w.has.has(g) ? w.places.get(slot) ?? ZERO : null }

  /** A partition's place: its own, or while it reads the whole's rows, the whole's for its slot, or where its row is ahead of that. */
  #placeOf(p: Part, w = this.#whole): Parts | null {
    if (p.sub !== null || w === null) return p.places.get(p.slot) ?? null
    const at = this.#wholeAt(w, p.group, p.slot)
    const left = w.left.get(p.key)?.at
    return left !== undefined && (at === null || past(left, at)) ? left : at
  }

  /**
   * Who holds `key`'s row in `slot` here on purpose: a partition's own subscription, else the
   * whole's for the group. `at` is its place there, or null while its picture is pending; null
   * when none holds it. With `lingering`, a lingering selection holds it too: a write's `done`
   * waits for one as for a live one (`subscribe.25`), since a link made inside its linger shows
   * its rows (client DESIGN 2.3, 2.8). `by`: the subscription that brings its row.
   */
  holding(key: string, slot: number, lingering = false): { at: Parts | null, by: Sub | undefined } | null {
    // A number step's text names no partition: its slot is not the text's. A lingering
    // selection holds nothing on purpose (`share.2`), but a live partition reads a lingering
    // whole's rows.
    const p = this.#parts.get(key)
    const w = this.#whole
    const mine = p !== undefined && p.slot === slot && !p.done && (lingering || p.holds > 0)
    if (mine && (p.sub !== null || p.ready)) return { at: p.ready ? this.#placeOf(p) : null, by: p.sub ?? w?.subs.get(p.group) }
    const g = this.res.routes?.groupOf(slot)
    if (w === null || w.done || g === undefined || (w.holds === 0 && !mine && !lingering)) return null
    return { at: this.#wholeAt(w, g, slot), by: w.subs.get(g) }
  }

  /**
   * A selection taken back from its linger shows no row older than this process has seen, as a
   * new one's picture does (2.8): where it is behind the floor it is not ready until it gets
   * there. A whole waits as for its picture's floor (`need`): its `DELTA`s carry every record
   * of its groups. So does a partition that reads the whole's rows. A partition's own `SUB`
   * carries its row's records alone, and the floor may be another row's of its slot: it
   * takes a fresh picture, from its server where its `SUB` is out, else where it goes again to
   * (`Subs`, `#go`).
   */
  #retake(sel: Whole | Part): void {
    if (!sel.ready) return
    if (sel.kind === 'whole') {
      for (const [slot, floor] of this.positions.behind(sel.places)) sel.need.set(slot, floor)
      sel.ready = sel.need.size === 0
    } else if (sel.sub === null || this.#floorPast({ slot: sel.slot, at: sel.places.get(sel.slot) ?? ZERO }) !== null) {
      sel.ready = false
      if (sel.sub === null) this.#coverReady(sel)
      else if (sel.sub.on) this.#subs.refresh(sel.sub)
    }
  }

  /**
   * A partition that reads the whole's rows is ready once the whole's place for its slot is at
   * the floor this process held when it began to read them; the whole's `DELTA`s carry every
   * record of the group, so it gets there.
   */
  #coverReady(p: Part): void {
    this.#behind.delete(p)
    if (p.ready || p.done || p.sub !== null) return
    const at = this.#placeOf(p)
    const floor = p.need.get(p.slot) ?? this.positions.at(p.slot)
    if (floor === undefined || (at !== null && atOrPast(at, floor))) {
      p.need.clear()
      this.#ready(p)
    } else {
      p.need.set(p.slot, floor)
      this.#behind.add(p)
    }
  }

  /** Each partition of group `g` that waits for the whole, ready once the whole is at its floor. */
  #coverAll(g: number): void {
    for (const p of [...this.#behind]) if (p.group === g) this.#coverReady(p)
  }

  /**
   * The partition hands over to the whole: `END` on its own SUB, and it reads the whole's rows.
   * If its own picture had not come, it is ready once the whole is at its floor.
   */
  #handOver(p: Part): void {
    if (p.sub === null) return
    this.#subs.close(p.sub, 'ended', true)
    p.sub = null
    this.#coverReady(p)
  }

  /**
   * When the whole ends, each partition it covered subscribes again from the whole's place for
   * its slot, its row kept (`selection.5`). One not ready yet waited for the whole to reach its
   * floor, which the whole will not do now, and only a picture makes a partition ready: it takes
   * one fresh picture instead. Either way the floor it held for the whole's rows is let go, so a
   * later handover reads the floor it holds then.
   */
  #uncover(w: Whole): void {
    for (const p of this.#parts.values()) {
      if (p.done || p.sub !== null) continue
      const at = this.#placeOf(p, w)
      // Off, it is left with no SUB.
      rule('selection.5', () => {
        p.need.clear()
        if (p.ready && at !== null) p.places.set(p.slot, at)
        p.sub = this.#subs.open(p, p.group, !p.ready)
        // The whole's rows, so its server's word on them too, if it had not come.
        p.sub.unsaid = p.ready && w.subs.get(p.group)?.unsaid === true
      })
    }
  }

  // ---- A selection's end ----

  /** A link ended: at the selection's last, it lingers, then ends (`subscribe.27`). */
  #drop(sel: Whole | Part, link: LiveLink): void {
    if (!sel.links.delete(link)) return
    this.#net.pulse.beat()
    sel.holds--
    // Off, the last disconnect sends no END and the selection stays.
    if (sel.holds <= 0) rule('subscribe.27', () => { this.#linger(sel) })
    this.#net.poke()
  }

  /**
   * The selection's `END` goes `linger.ms` later, on the client's ticks, so a link made inside
   * that time takes it back with no trip (`share.2`; spec/READS.md pick 16); with 0, at once.
   * Off, at once. A root `get()` that waits is told now: the whole is held on purpose no more.
   */
  #linger(sel: Whole | Part): void {
    const ms = this.res.linger
    if (ms === 0 || !rule('share.2', on, false)) return this.#endSel(sel, true)
    sel.linger = this.#net.after(ms, () => { sel.linger = null; this.#endSel(sel, true); this.#net.poke() })
    this.#told()
  }

  /**
   * Drops a selection's linger, its timer with it: gives whether it lingered. A link made inside
   * the linger takes it back so, and a stop or the resource's end ends it at once.
   */
  #unlinger(sel: Whole | Part | null): sel is Whole | Part {
    if (sel?.linger == null) return false
    sel.linger()
    sel.linger = null
    return true
  }

  /**
   * Ends a selection: `END` on each subscription, the rows no one holds removed, what it covered
   * subscribed again. With `keeps`, a hold as a size may keep its rows.
   */
  #endSel(sel: Whole | Part, keeps = false): void {
    if (sel.done) return
    sel.done = true
    const most = keeps ? this.#most() : 0
    if (most > 0) rule('share.3', () => { this.#keep(sel, most) })
    if (sel.kind === 'whole') {
      for (const s of sel.subs.values()) this.#subs.close(s, 'ended', true)
      if (this.#whole === sel) this.#whole = null
      this.#net.guard?.ended(this)
      this.#uncover(sel)
    } else {
      if (sel.sub !== null) this.#subs.close(sel.sub, 'ended', true)
      if (this.#parts.get(sel.key) === sel) this.#parts.delete(sel.key)
    }
    this.#prune(sel)
    this.#told()
  }

  /** The whole ends with `why`, each link on it, as this process has no room for it (memory.ts): its rows go now, no linger over them. */
  over(why: FeroError): void {
    const sel = this.#whole
    if (sel === null) return
    if (says([...sel.links].filter((l) => l.fail(why)).length > 0)) this.#net.fault(-1, why)
    if (this.#unlinger(sel)) this.#endSel(sel)
    this.#told()
  }

  /** The pictures on their way into the whole. */
  #coming(): Picture[] { return [...this.#whole?.subs.values() ?? []].flatMap((s) => s.picture ?? []) }

  /** The most bytes its store asks for in one piece over its next `rows`, those on their way among them. */
  grows(rows: number): number { return this.#store.grows(this.#coming().reduce((n, p) => n + p.size, rows)) }

  /** The bytes its rows take, those on their way too. */
  weighs(): number { return this.#coming().reduce((n, p) => n + p.weighs, this.#store.weighs()) }

  /** Lets go of what no link uses, the selections that linger and the rows closed ones left: gives its bytes, a lingering row's not counted. */
  spare(): number {
    const bytes = this.#kept.bytes + (this.#whole?.linger == null ? 0 : this.weighs())
    for (const sel of [...this.#parts.values(), this.#whole]) if (this.#unlinger(sel)) this.#endSel(sel)
    this.#kept.fit(0)
    return bytes
  }

  /** The most bytes closed selections may keep: the largest size of the opens not closed, 0 with none. */
  #most(): number { return Math.max(0, ...[...this.res.holds].map((h) => h.size)) }

  /** What closed selections keep fits the sizes left, as an open closed. */
  fit(): void { this.#kept.fit(this.#most()) }

  /**
   * Keeps an ending selection's rows with their place, for the next link on it (`share.3`; client
   * DESIGN 2.8): not one that is not ready or that a stop ended, whose place is not its rows', nor
   * one of no row. One past `most` alone pushes none out. Its bytes are `data`'s a row, a whole's over the store, which holds its rows alone.
   */
  #keep(sel: Whole | Part, most: number): void {
    const whole = sel.kind === 'whole'
    const subs = whole ? [...sel.subs.values()] : sel.sub === null ? [] : [sel.sub]
    if (!sel.ready || subs.some((s) => s.over)) return
    const at = whole ? { places: sel.places, cursor: sel.cursor } : this.#placeOf(sel)
    const key = whole ? null : sel.key
    const store = this.#store
    const rows: Put[] = []
    store.each((part, k, value) => { rows.push({ key: store.key(part, k), version: store.version(part, k) as number, value }) }, key ?? undefined)
    const bytes = store.bytes(key) * rows.length
    if (at === null || rows.length === 0 || bytes > most) return
    this.#kept.put(key, { rows, at, bytes }, most)
  }

  /**
   * As `sel` ends, removes the rows of it no selection holds (2.9): a whole holds a group's rows once
   * its picture is in. They go SOME at a time: no link is left to see them go, and one change of
   * every row would need memory of its own, just where a whole may end for want of it.
   */
  #prune(sel: Whole | Part): void {
    const { routes } = this.res
    if (routes === null) return
    const w = this.#whole
    const holds = (g: number): boolean => w !== null && !w.done && w.has.has(g)
    const store = this.#store
    let gone: RowKey[] = []
    const go = (): void => { foldIn(this.#folder, pictureWrite(gone, [])); gone = [] }
    // A partition's end looks at its own rows alone, however many the store holds.
    for (const part of sel.kind === 'whole' ? store.parts() : [sel.key]) {
      if (this.#parts.has(part) || holds(routes.groupOf(slotOfText(part)))) continue
      const keys: string[] = []
      store.each((_p, key) => { keys.push(key) }, part)
      for (const key of keys) if (gone.push(store.key(part, key)) === SOME) go()
    }
    if (gone.length > 0) go()
  }

  /**
   * The resource ended: its reads in flight are refused, and its links end by the app's `close()`.
   * With `why`, its check was refused for good: each ends with that, one line for the links whose
   * `closed` no one reads (`connect.7`). With `over` false the resource goes on: it was asked as
   * rows of another shape than its log's (`resource-shape.1`), and only an open's hold stays.
   */
  end(why: FeroError | null, over = true): void {
    for (const [read, s] of [...this.#onetime]) {
      this.#subs.close(s, 'ended', true)
      this.#onetime.delete(read)
      read.err(why ?? refused('closed', this.name, { key: [...read.rows], detail: 'close() while a read was in flight' }))
    }
    for (const x of this.#waiting.splice(0)) x.err(why ?? refused('closed', this.name, { detail: 'close() while a read was in flight' }))
    // A stream has nothing to hold.
    const stay = over || why?.code === 'no-rows' ? [] : [...this.res.holds].map((h) => h.all)
    // No link comes back for what its selections keep, or would.
    if (over) this.res.holds.clear()
    this.fit()
    let unread = false
    // Each link ends, and then each selection that lingers, as its link's end left it.
    for (const sel of [...this.#parts.values(), this.#whole]) {
      for (const l of [...sel?.links ?? []]) if (why === null) l.end('close'); else if (!stay.includes(l) && l.fail(why)) unread = true
    }
    if (why !== null && says(unread)) this.#net.fault(-1, why)
    for (const sel of [...this.#parts.values(), this.#whole]) if (this.#unlinger(sel)) this.#endSel(sel)
    // No picture came before its first answer: no row is in it.
    if (!over) this.#made = null
  }

  // ---- get (2.9) ----

  /**
   * A one-time read of `rows` at `path`; on the root, every row, and in groups on a room, its rows
   * (spec/GROUPED.md section 2, 6; 9: a read of one row of it takes the room). With `version`, the row's version
   * beside the value (`get.3`); with `when`, a wait (`get.4`); a wait ends at its `signal` or its
   * `timeout` (spec/READS.md pick 7).
   */
  get(rows: readonly string[], path: readonly Step[], opts: GetOpts): Promise<unknown> {
    // Off, a when is not waited for: the value is read once.
    if (opts.when !== null && rule('get.4', on, false)) return this.#when(rows, path, opts.when, opts)
    const { version } = opts
    if (rows.length === 0) {
      const now = this.#rootRead()
      if (now === 'answer') return Promise.resolve(this.#rows(version))
      if (now === 'none') return Promise.reject(notHeld(this.name))
      return new Promise<unknown>((ok, err) => {
        const ends = this.#ends(opts, [], false, () => { this.#waiting.splice(this.#waiting.indexOf(x), 1) }, ok, err)
        const x = { version, ok: ends.ok, err: ends.err }
        this.#waiting.push(x)
      })
    }
    const [key, row] = rows as RowKey
    const slot = slotOfText(key)
    // The store answers where it holds the row at the floor; a fresh read never (`get.3`).
    const held = !opts.fresh && this.#holds(key, slot)
    if (answersHere(held)) {
      // The row and its version from the version column, read in the same turn (5.5 pick 2).
      const store = this.#store
      const v = version ? withVersion(store.row(key, row), path, storedText(store, key, row))
        : this.#isRoom(rows) ? everyRow(store, key) : valueHere(store, key, [...rows.slice(1), ...path])
      return v === NAMED ? Promise.reject(namedStep(this.name, [...rows, ...path])) : Promise.resolve(v)
    }
    // CL6's count: a trip for a row held is one too many.
    if (held) this.#net.tally.heldTrips++
    return new Promise<unknown>((ok, err) => {
      const ends = this.#ends(opts, [...rows, ...path], false, () => {
        const s = this.#onetime.get(read)
        if (s !== undefined) this.#subs.close(s, 'ended', true)
        this.#onetime.delete(read)
        this.#net.poke()
      }, ok, err)
      const read: Read = { kind: 'read', reads: this, key, slot, rows, path, opts, ok: ends.ok, err: ends.err }
      this.#onetime.set(read, this.#subs.open(read, this.#groupOf(slot)))
      this.#net.poke()
    })
  }

  /** Whether `rows` name a room, all of its rows: in groups, one step. */
  #isRoom(rows: readonly string[]): boolean { return rows.length === 1 && this.#store.grouped }

  /**
   * Whether a holder's picture of `key`'s row is in, its place at the floor this process holds for
   * the slot (M-mono), and its row not one kept that no server has said a word on yet (`share.3`).
   */
  #holds(key: string, slot = slotOfText(key)): boolean {
    const held = this.holding(key, slot)
    if (held === null || held.at === null || held.by?.unsaid === true) return false
    const floor = this.positions.at(slot)
    return floor === undefined || atOrPast(held.at, floor)
  }

  /** A wait's ends, on this client's clock (get.ts). */
  #ends<T>(opts: GetOpts, key: readonly Step[], when: boolean, drop: () => void, ok: (v: T) => void, err: (e: unknown) => void): Ends<T> {
    return endsOf(this.name, (ms, fire) => this.#net.after(ms, fire), opts, key, waitOf(when), drop, ok, err)
  }

  /**
   * `get({ when: test })` (`get.4`; spec/READS.md pick 8): a link on the lens, so it shares its
   * selection's `SUB`, whose callback calls the test where the state rule gives the lens a change
   * (pick 11), as a callback's call is made; where the link is behind the floor, or shows rows kept
   * with no word on them yet, on a plain `get()`'s answer in its place, so an older value never
   * passes (`positions.2`, `share.3`). The first truthy answer resolves with that value (of the
   * root's view, or a room's, its rows, once; an empty room's is undefined) and lets go; a throw rejects with it; an end of the link not its own, a close's,
   * rejects `closed`, or with the link's reason (a name into an array, `lens.6`).
   */
  #when(rows: readonly string[], path: readonly Step[], test: (v: unknown) => unknown, opts: GetOpts): Promise<unknown> {
    return new Promise<unknown>((ok, err) => {
      let h: LiveLink | null = null
      let done = false
      const ends = this.#ends(opts, [...rows, ...path], true, () => { done = true; h?.end('disconnect') }, ok, err)
      // The answer is made before the link lets go, which may prune the rows it held.
      const fin = (go: () => void): void => {
        if (done) return
        done = true
        go()
        h?.end('disconnect')
      }
      // A plain `get()`'s answer may come once it is done; the link's calls do not, since it has ended.
      const look = (v: unknown, now: () => unknown): void => {
        if (done) return
        let pass: unknown
        try {
          pass = test(v)
        } catch (e) {
          return fin(() => { ends.err(e) })
        }
        if (pass) fin(() => { ends.ok(now()) })
      }
      h = this.connect(rows, path, (v) => {
        const room = this.#isRoom(rows)
        if (rows.length === 0 ? this.#rootRead() === 'answer' : this.#holds(rows[0] as string)) {
          look(room && !this.#store.has(rows[0] as string) ? undefined : v, () => (rows.length === 0 || room ? everyRow(this.#store, rows[0]) : v))
        } else this.get(rows, path, PLAIN).then((x) => { look(x, () => x) }, (e: unknown) => { fin(() => { ends.err(e) }) })
      })
      h.closedPromise().then(
        () => { fin(() => { ends.err(refused('closed', this.name, { key: [...rows, ...path].map(String), detail: 'close() while get({ when }) waited' })) }) },
        (e: unknown) => { fin(() => { ends.err(e) }) },
      )
    })
  }

  /** A one-time read's picture: its answer, and nothing kept (`get.1`). */
  #answer(s: Sub, read: Read, rows: readonly Row[]): void {
    if (keepsRow()) fold(this.#folder, pictureWrite([], rows.map(putOf)))
    const { length } = read.rows
    const row = rows.find((r) => length < 2 || r.key[1] === read.rows[1])
    // Settled: the `END end` that follows it is dropped as a frame of an ended subscription.
    this.#subs.close(s, 'ended', false)
    this.#onetime.delete(read)
    // With `version`, the picture row's version as text (SNAP field 7; 5.5 pick 2).
    const v = row === undefined ? undefined
      : this.#isRoom(read.rows) ? rowsObject((put) => { for (const r of rows) put(r.key[1] as string, r.value) })
      : read.opts.version ? withVersion(row.value, read.path, versionText(row.version.epoch, row.version.seq)) : leafAt(freeze(row.value), read.path)
    if (v === NAMED) read.err(namedStep(this.name, [...read.rows, ...read.path]))
    else read.ok(v)
    this.#told()
  }

  /**
   * What a root `get()` does now. It answers once the ready whole's place in every slot is at the
   * floor this process holds (M-mono), and waits while some slot is behind, or some group's
   * picture has not come, as of a group that is down (`selection.6`; off, it answers from the
   * groups that came). With no whole held it is refused `not-held` (2.9): so too once the whole
   * ends, a stop's end among them.
   */
  #rootRead(): 'answer' | 'wait' | 'none' {
    const w = this.#whole
    if (w === null || w.done || w.holds === 0) return 'none'
    if (!w.ready) return rule('selection.6', () => 'wait', 'answer')
    // Rows kept wait for each group's word (`share.3`).
    for (const s of w.subs.values()) if (s.unsaid) return 'wait'
    return this.positions.behind(w.places).length === 0 ? 'answer' : 'wait'
  }

  /** The root's answer: every row, with `version` beside the whole's place, the text `c.cursor` gives (`get.3`). */
  #rows(version: boolean): unknown {
    const value = everyRow(this.#store)
    return version ? Object.freeze({ value, version: this.#cursorNow(this.#whole as Whole)() }) : value
  }

  /**
   * A selection's place moved, it stopped or it ended: the root reads that wait are answered or
   * refused once `#rootRead` says so; then the writes are told.
   */
  #told(): void {
    if (this.#waiting.length > 0) {
      const now = this.#rootRead()
      if (now !== 'wait') {
        for (const x of this.#waiting.splice(0)) {
          if (now === 'answer') x.ok(this.#rows(x.version))
          else x.err(notHeld(this.name))
        }
      }
    }
    this.#net.moved(this.name)
  }

  // ---- A subscription's frames ----

  /** A `SNAP`, `DELTA` or `END` for the subscription `s` of this resource. A throw closes its link. */
  frame(s: Sub, m: Message): void {
    try {
      if (m.verb === SNAP) this.#snap(s, readSnap(m.flags, m.body), m.body.length)
      else if (m.verb === DELTA) this.#delta(s, readDelta(m.flags, m.body))
      else this.#ended(s, readEnd(m.flags, m.body))
    } catch (e) {
      if (e instanceof Refused && e.why === 'MustUnderstand' && m.verb !== END) this.#must(s)
      else if (e instanceof Unfoldable) this.#stop(s, new Stopped(e.message.replace(/^fero: /, '')), true)
      else throw e
    }
  }

  /** A must-understand item (SHAPES 11.11 rule 4): again once, with an empty cursor; one in that picture stops it. */
  #must(s: Sub): void {
    if (s.fresh && s.state === 'out') this.#stop(s, new Stopped('a value or record this client must understand and does not, in a fresh picture'), true)
    else this.#subs.refresh(s)
  }

  // ---- A picture ----

  #snap(s: Sub, snap: Snap, bytes: number): void {
    // A live subscription takes a fresh picture on its own number, a skip's (spec/SURFACE.md
    // 5.19 pick 5), folded as any: one change a row. Off, only one that waits for its first.
    if (s.state !== 'out' && !(s.state === 'live' && rule('subscribe.34', () => true, false))) fault('a picture for a subscription that has its picture')
    if (snap.first) {
      if (s.picture !== null) fault('a picture\'s first part inside a picture')
      s.picture = new Picture()
    } else if (s.picture === null) {
      fault('a picture\'s part with no first part before it')
    }
    const picture = s.picture as Picture
    picture.take(snap, bytes)
    this.#net.tally.parts++
    // Off, each part goes in as it comes, a picture of its own.
    if (rule('subscribe.37', () => true, false) && !snap.last) return
    if (snap.last) s.picture = null
    this.#take(s, picture.rows(), snap.place, snap.at)
  }

  /**
   * The first picture of a whole that no one else here reads from, with no row of `s` held yet: its
   * rows go in SOME at a time and are let go of, as a second copy of every row
   * beside the first would need twice the memory. No one sees it half in, as nothing else runs until
   * all of it is. False where it is no such picture.
   */
  #load(s: Sub, sel: Whole, rows: readonly Row[]): boolean {
    if (sel.ready || this.#parts.size > 0) return false
    let held = false
    this.#store.each((k) => { held ||= s.covers(slotOfText(k)) })
    if (held) return false
    const left = rows as (Row | null)[]
    for (let at = 0; at < left.length; at += SOME) {
      foldIn(this.#folder, pictureWrite([], (left.slice(at, at + SOME) as Row[]).map(putOf)))
      left.fill(null, at, at + SOME)
    }
    return true
  }

  /** What a picture changes of the rows held, as one change: its entries, each one's place in `places`. */
  #change(s: Sub, sel: Whole | Part, rows: readonly Row[], named: ReadonlyMap<number, Parts> | null, places: (Parts | undefined)[]): Entry[] {
    const store = this.#store
    const inPic = new Map(rows.map((r) => { const p = putOf(r); return [store.name(p.key[0], p.key[1] ?? p.key[0]), p] }))
    const ahead = sel.kind === 'whole' ? this.#joined(sel, s.group, named ?? NOWHERE) : NONE
    const removes: RowKey[] = []
    // Held rows of its slots that the picture lacks are removed (`subscribe.11`). Off, none is.
    if (rule('subscribe.11', () => true, false)) {
      store.each((k, own) => {
        if (inPic.has(store.name(k, own)) || ahead.has(k)) return
        if (sel.kind === 'part' || s.covers(slotOfText(k))) removes.push(store.key(k, own))
      }, sel.kind === 'whole' ? undefined : sel.key)
    }
    // Rows whose version differs are put (`subscribe.12`).
    const puts = [...inPic.values()].filter((p) => !ahead.has(p.key[0]) && this.#differs(p))
    return fold(this.#folder, pictureWrite(removes, puts), places)
  }

  /** A picture, whole: its checks, then the store as one change. `entry`: a whole's place in its group's log, whose slots with nothing written `place` leaves out. */
  #take(s: Sub, rows: readonly Row[], place: readonly SlotAt[] | null, entry: EntryAt | null): void {
    const sel = selOf(s)
    if (place !== null) {
      if ((sel.kind === 'whole') !== (entry !== null)) fault('a picture\'s place of another selector')
      for (const x of place) if (!s.covers(x.slot)) fault(`a picture's place names slot ${x.slot}, not its subscription's`)
      if (sel.kind !== 'whole' && place.length !== 1) fault('a partition\'s picture whose place is not its slot alone')
      this.positions.seeAll(place)
    }
    const named = place === null ? null : new Map(place.map((x) => [x.slot, x.at]))
    const inPlace = (slot: number): boolean => (named === null ? s.covers(slot) : named.has(slot))
    for (const r of rows) {
      checkKey(this.#store, r.key, [])
      const k = r.key[0] as string
      if (sel.kind !== 'whole' && k !== sel.key) fault('a partition\'s picture holding another\'s row')
      const slot = slotOfText(k)
      if (sel.kind === 'whole' && !inPlace(slot)) fault(`a picture's row of slot ${slot}, which its place does not name`)
    }
    if (sel.kind === 'read') {
      this.#answer(s, sel, rows)
      return
    }
    const places: (Parts | undefined)[] = []
    let entries: Entry[] = []
    if (sel.kind === 'part' || named === null || !this.#load(s, sel, rows)) {
      // A picture behind the floor this process holds, of a partition's own subscription or of a
      // selection that shows rows already, is not taken: it would show a row older than one seen
      // here. It goes again elsewhere, as on END retry. A whole not ready yet takes it, and is
      // ready once its DELTAs reach the floor (2.8).
      if (named !== null && (sel.kind === 'part' || sel.ready) && this.positions.behind(named, s).length > 0) {
        this.#subs.again(s, null, true)
        return
      }
      entries = this.#change(s, sel, rows, named, places)
    }
    if (named !== null) {
      // The slots take its place, one it does not name none, and a whole's cursor its entry (`subscribe.13`). Off, they stay.
      rule('subscribe.13', () => {
        for (const slot of sel.places.keys()) if (!named.has(slot) && s.covers(slot)) sel.places.delete(slot)
        for (const [slot, at] of named) sel.places.set(slot, at)
        if (sel.kind === 'whole') sel.cursor = withGroup(sel.cursor, { group: s.group, ...entry as EntryAt })
      })
      s.state = 'live'
      s.fresh = false
      s.unsaid = false
      // Before any callback: one may disconnect or connect a partition of the group, and the whole
      // holds the group's rows from here on (`selection.4`).
      if (sel.kind === 'whole') sel.has.add(s.group)
      // A whole not ready yet waits in each slot where the picture is behind the floor.
      if (sel.kind === 'whole' && !sel.ready) {
        for (const slot of sel.need.keys()) if (s.covers(slot)) sel.need.delete(slot)
        for (const [slot, floor] of this.positions.behind(named, s)) sel.need.set(slot, floor)
      }
    }
    this.#notify(entries, places, undefined, null)
    // A callback may have ended the selection: nothing more is done for it.
    if (sel.done) return
    if (place !== null) {
      if (sel.kind === 'whole') {
        this.#readyWhole(sel)
        this.#coverAll(s.group)
      } else {
        this.#ready(sel)
      }
    }
    this.#told()
  }

  /** The floor this process holds for a slot, if it is past the place given; else null. */
  #floorPast(x: SlotAt): Parts | null {
    const floor = this.positions.at(x.slot)
    return floor !== undefined && past(floor, x.at) ? floor : null
  }

  /**
   * A whole is ready once every group's picture is in, so every slot's (`selection.1`),
   * and it is at the floor wherever a picture came from behind it. Off, at the first picture.
   */
  #readyWhole(w: Whole): void {
    if (w.ready) return
    const groups = this.res.routes?.groups().length ?? 0
    if (rule('selection.1', () => w.has.size >= groups && w.need.size === 0, true)) this.#ready(w)
  }

  /** A selection is ready: each link's first call is queued. */
  #ready(sel: Whole | Part): void {
    if (sel.ready) return
    sel.ready = true
    for (const l of sel.links) l.due()
  }

  // ---- A DELTA ----

  #delta(s: Sub, d: Delta): void {
    const sel = selOf(s)
    if (sel.kind === 'read') return fault('a DELTA on a one-time read')
    if (d.whole !== (sel.kind === 'whole')) fault('a DELTA of another selector')
    if (s.picture !== null || (s.state === 'out' && s.awaiting)) fault('a DELTA before its subscription\'s picture')
    // A subscription that went with a cursor is resumed with no picture.
    if (s.state === 'out') s.state = 'live'
    if (s.state !== 'live') fault('a DELTA on a subscription that is not live')
    // Of nothing: the server's word that no more is on its way.
    if (d.runs.length === 0) {
      s.unsaid = false
      this.#told()
      return
    }
    const listed = new Map<number, Parts>()
    for (const t of d.touched) {
      if (!s.covers(t.slot)) fault(`a DELTA listing slot ${t.slot}, not its subscription's`)
      listed.set(t.slot, t.at)
    }
    this.positions.seeAll(d.touched)
    // Every way out of the runs, a gap, a fresh picture and a fault among them, may come after a
    // run that folded a write's version: the writes waiting on this selection are told then too
    // (`subscribe.25`).
    try {
      if (this.#runs(s, sel, d.runs, listed)) this.#reached(s, sel, listed)
    } finally {
      this.#told()
    }
  }

  /** Folds a `DELTA`'s runs and tells the links. False when the subscription is not live after it. */
  #runs(s: Sub, sel: Whole | Part, runs: readonly Run[], listed: ReadonlyMap<number, Parts>): boolean {
    const each = perRun()
    const merged: Entry[] = []
    const mergedAt: (Parts | undefined)[] = []
    const mergedIn: Taken[] = []
    let time: number | undefined
    for (const run of runs) {
      time = timeOf(s.lastTime, run.timeStep)
      s.lastTime = time
      const moved = new Map<number, Parts>()
      let taken = this.#taken(s, sel, run, listed, moved)
      if (taken === null) return false
      if (sel.kind === 'whole') taken = this.#owned(sel, taken)
      const places: (Parts | undefined)[] = []
      const entries = fold(this.#folder, runWrite(this.#store, taken), places)
      this.#move(sel, moved, { group: s.group, index: run.index })
      if (each) {
        this.#notify(entries, places, time, taken)
        // A callback may have ended the selection, or the resource: its later runs are not
        // folded, and nothing more is done for it, so no row comes back after its rows were
        // removed and no partition is handed over to it.
        if (s.state !== 'live') return false
      } else {
        for (const e of entries) merged.push(e)
        for (const p of places) mergedAt.push(p)
        for (const t of taken) mergedIn.push(t)
      }
    }
    if (!each) this.#notify(merged, mergedAt, time, mergedIn)
    return s.state === 'live'
  }

  /**
   * The changes of a run past the selection's place, each slot's new place put in `moved`. Null
   * when the subscription goes again instead: at a gap, or at a record this client cannot place.
   */
  #taken(s: Sub, sel: Whole | Part, run: Run, listed: ReadonlyMap<number, Parts>, moved: Map<number, Parts>): Taken[] | null {
    const taken: Taken[] = []
    for (const rec of run.records) {
      const slot = this.#slotOf(s, sel, rec)
      if (slot < 0) {
        this.#subs.refresh(s)
        return null
      }
      const top = listed.get(slot)
      if (top === undefined) return fault(`a record of slot ${slot}, which its DELTA does not list`)
      const v = { epoch: top.epoch, seq: rec.seq }
      const at = moved.get(slot) ?? sel.places.get(slot) ?? ZERO
      if (!past(v, at)) {
        // At or below its place: applied already, dropped (`selection.3`). Off, applied again.
        if (rule('selection.3', () => true, false)) continue
      } else if (sel.kind === 'part') {
        if (past(v, top)) fault('a record past its slot\'s listed sequence')
      } else if (!(v.epoch === at.epoch && v.seq === at.seq + 1)) {
        // Past the next: a gap (`subscribe.14`). Off, it is taken all the same.
        if (rule('subscribe.14', () => true, false)) {
          this.#subs.again(s, null, true)
          return null
        }
      }
      moved.set(slot, v)
      if (rec.body.kind === 'change') taken.push({ change: rec.body.change, version: v })
    }
    return taken
  }

  /** A record's slot (`positions.1`), checked against its subscription; -1 for a skipped record on a whole link. */
  #slotOf(s: Sub, sel: Whole | Part, rec: LogRecord): number {
    const b = rec.body
    let slot: number
    if (b.kind === 'change' || b.kind === 'outcome') {
      const rows = b.kind === 'change' ? b.change.rows : b.rows
      if (rows.length === 0) fault('a record with no row')
      const step = rows[0] as Step
      // In groups, a row of its room, or the room a call was made on.
      if (sel.kind === 'part' && !(rows.length <= (this.#store.grouped ? 2 : 1) && step === sel.key)) fault('a record of another partition on a partition\'s link')
      slot = slotOfStep(step)
    } else if (b.kind === 'mark') {
      if (sel.kind === 'part') fault('a bare mark on a partition\'s link')
      slot = b.slot
    } else {
      // A record a reader may skip: on a partition's link its slot is the partition's.
      if (sel.kind === 'whole') return -1
      slot = sel.slot
    }
    if (!s.covers(slot)) fault(`a record of slot ${slot}, not its subscription's`)
    return slot
  }

  /** Each slot's place moves to its last record taken, and a whole's cursor to its run's entry, never back (`subscribe.16`). Off, they stay. */
  #move(sel: Whole | Part, moved: ReadonlyMap<number, Parts>, run: { group: number, index: number } | null): void {
    rule('subscribe.16', () => {
      for (const [slot, v] of moved) sel.places.set(slot, v)
      if (sel.kind !== 'whole' || run === null) return
      const had = placeIn(sel.cursor, run.group) as GroupAt | null
      if (had !== null && run.index > had.index) sel.cursor = withGroup(sel.cursor, { ...had, ...run })
    })
  }

  /** A `DELTA`'s runs are in: what its listed sequences say of the selection's place, and who is ready now. */
  #reached(s: Sub, sel: Whole | Part, listed: ReadonlyMap<number, Parts>): void {
    let behind = false
    for (const [slot, at] of listed) if (past(at, sel.places.get(slot) ?? ZERO)) behind = true
    if (sel.kind === 'part') {
      // Its `DELTA` lists its slot alone: its place moves there, the other partitions' records counted.
      if (behind) this.#move(sel, listed, null)
      return
    }
    if (behind) {
      this.#subs.again(s, null, true)
      return
    }
    // A whole that waits for the floor, and the partitions that read it, may be ready now.
    if (!sel.ready) {
      for (const [slot, floor] of sel.need) {
        if (atOrPast(sel.places.get(slot) ?? ZERO, floor)) sel.need.delete(slot)
      }
      this.#readyWhole(sel)
    }
    this.#coverAll(s.group)
  }

  /**
   * The whole's rows of group `g` are in, `at` their place per slot: each partition with a `SUB` of
   * its own hands over ("The handover"). Gives the keys of the rows ahead of `at`, which stay.
   */
  #joined(w: Whole, g: number, at: ReadonlyMap<number, Parts>): ReadonlySet<string> {
    for (const p of this.#parts.values()) {
      if (p.done || p.sub === null || p.group !== g) continue
      const mine = p.places.get(p.slot)
      if (mine !== undefined) w.left.set(p.key, { slot: p.slot, at: mine })
      this.#handOver(p)
    }
    for (const [key, x] of w.left) if (atOrPast(at.get(x.slot) ?? ZERO, x.at)) w.left.delete(key)
    return new Set([...w.left].filter(([, x]) => this.#groupOf(x.slot) === g).map(([key]) => key))
  }

  /** A whole's records past the rows ahead of it: one at or below such a row's place was applied by its partition. */
  #owned(w: Whole, taken: Taken[]): Taken[] {
    if (w.left.size === 0) return taken
    return taken.filter((t) => {
      const k = t.change.rows[0]
      const left = typeof k === 'string' ? w.left.get(k) : undefined
      return left === undefined || past(t.version, left.at)
    })
  }

  /**
   * A selection's commit: the whole takes every entry, a partition its row's, a room its rows'.
   * `places` holds each entry's place, the place of its row's last change: a partition's `c.version`, made from
   * it when first read (`connect.9`; spec/SURFACE.md 5.5 pick 4), a room's from the newest. A
   * whole's has none. `taken`:
   * the records that made it, its `c.recs()` (a partition's, its row's); null for a picture.
   */
  #notify(entries: readonly Entry[], places: readonly (Parts | undefined)[], time: number | undefined, taken: readonly Taken[] | null): void {
    if (entries.length === 0) return
    const { tally, print } = this.#net
    const { name } = this
    const { grouped } = this.#store
    const w = this.#whole
    const recs = taken === null ? null : (): Change[] => taken.map((t) => t.change)
    if (w !== null && w.ready && !w.done) {
      w.commits++
      deliver(tally, w.links, () => commit(tally, grouped, false, entries, time, undefined, this.#cursorNow(w), recs, name), print)
    }
    if (this.#parts.size === 0) return
    const tell = (key: string, own: readonly Entry[], at: Parts | undefined): void => {
      const p = this.#parts.get(key)
      if (p === undefined || !p.ready || p.done) return
      p.commits++
      const mine = recs === null ? null : (): Change[] => recs().filter((c) => c.rows[0] === key)
      deliver(tally, p.links, () => commit(tally, grouped, false, own, time, at, this.#cursorNow(p), mine, name), print, grouped)
    }
    if (grouped) for (const [key, { own, at }] of byRoom(entries, places)) tell(key, own, at)
    else for (const [i, e] of entries.entries()) tell(e.key, [e], places[i])
  }

  // ---- How a subscription ends ----

  #ended(s: Sub, e: End): void {
    const sel = selOf(s)
    if (e.earliest !== null) this.positions.seeAll(e.earliest)
    // Expired ends the reader: stopped below as any final end, a one-time read refused with its
    // code (`subscribe.22`). Off, it is passed over: the reader reads on and no one is told.
    if (!rule('subscribe.22', () => true, e.code !== EXPIRED)) return
    // A one-time read whose subscription ended before its picture goes elsewhere too.
    if (e.code === RETRY || e.code === BACKPRESSURE || e.code === MOVED || (sel.kind === 'read' && e.code === END_CODE)) {
      this.#subs.again(s, e.code === MOVED ? e.where : null, false)
    } else if (sel.kind === 'read') {
      this.#subs.close(s, 'ended', false)
      this.#onetime.delete(sel)
      sel.err(fromWire(e.code, { outcome: 'refused', resource: this.name, key: [sel.key], detail: 'the one-time read' }))
    } else {
      this.#stop(s, new Stopped(`END ${codeName(e.code) ?? e.code}`, e.code), false)
    }
  }

  /**
   * Stops a subscription for good. A one-time read is refused with the stop's code, beside its
   * named fault. A selection's links end with it: `closed`, and `ready` if its picture had not
   * come, reject with the code (`connect.8`), and the named fault is printed once where some link
   * never had `closed` read (`connect.7`). With its last link the selection ends: `END` on its
   * other subscriptions, the rows no one holds let go, what it covered subscribed again
   * (`subscribe.27`). `tell` as `Subs.close` has it.
   */
  #stop(s: Sub, e: Stopped, tell: boolean): void {
    if (s.over) return
    this.#subs.close(s, 'stopped', tell)
    const sel = selOf(s)
    // Every failure an app sees is a FeroError (`error-shape.1`): the stop's code, refused.
    const why = (what: string, so: string): Error => fromWire(e.code, {
      outcome: 'refused', resource: this.name, ...(sel.kind === 'whole' ? {} : { key: [sel.key] }), detail: `${what}: ${e.message.replace(/^fero: a live link stopped: /, '')}`,
      ...(e.code === ENDED ? { hint: `The server holds a value or a key there that this client cannot read, so ${so}.` } : {}),
    })
    if (sel.kind === 'read') {
      this.#net.fault(-1, e)
      if (this.#onetime.delete(sel)) sel.err(why('the one-time read', 'get() cannot answer it'))
    } else {
      const reason = why('the live link', 'a link cannot show it')
      // Each link ends, read or not.
      if (says([...sel.links].filter((l) => l.fail(reason)).length > 0)) this.#net.fault(-1, e)
      // A stopped selection does not linger.
      if (this.#unlinger(sel)) this.#endSel(sel)
    }
    this.#told()
  }

  /** The link of `s` is lost, or the one it waits on: it goes elsewhere. */
  lost(s: Sub): void {
    // A lost link is no answer: only the server's END says expired (`subscribe.21`). Off, the
    // client takes the loss for one.
    if (rule('subscribe.21', () => true, false)) this.#subs.again(s, null, false)
    else this.#ended(s, { sub: s.no, code: EXPIRED, where: null, earliest: [] })
  }

  /** The check that `s` waits for on the link to `address` was refused for good, with the wire's `code`. */
  checkRefused(s: Sub, address: string, code: number): void {
    this.#stop(s, new Stopped(`its check on ${address}: ${codeName(code) ?? code}`, code), true)
  }
}

// The log over a link, the client's half (client DESIGN 2.30; spec/LOG.md picks 9 to 13):
// `changes(opts)` on a lens reads the resource's log from a start to an end, an async iterable
// of entries.
//
// A reader opens at the call (`changes.1`): one `SUB` of selector 4 in mode 2 a group it covers,
// each followed by the sub's own window, its `credit` (pick 8). Each `SUB` is answered by a
// `SNAP` of no row, its place now; a start the server finds (a version, a count back, a time,
// `'earliest'` past a cut) by a second, its place. Where a group's part starts or ends at now,
// this process's later writes to the reader's selection in that group wait in the attempts
// until its first `SNAP` is in (`Logs.holdOf`, V5-104); a fixed start or end holds none. Then
// come `DELTA`s, whose records past the reader's place become entries, frozen, made once
// (`changes.2`; `positions.4`), and an `END end` at its end.
//
// What the loop has not taken waits here, an entry for each record and, behind each message's
// entries, its bytes: freed of the sub's credit once the loop has taken them all, so a slow loop
// pauses its own reader, and the client holds at most its window and one message. A retry sends
// the reader's place where it has one, else the start as given, a count back with now's place
// (`log-reader.5`'s client half). Below a row the reader keeps the lens's value, from the first
// `SNAP`'s row when it reads from now, else from the feed, and gives an entry only when that value
// changed (`log-reader.7`). A reader whose entry is a lined write's `from` waits for the line to be
// short before it gives another (`srchi-marks.13`).
import { rule } from './rule.ts'
import { type Stop, type When } from './world.ts'
import { Refused } from './codec/num.ts'
import { type Message, DELTA, MESSAGE_HEAD, SNAP } from './codec/frame.ts'
import { BACKPRESSURE, BAD_CURSOR, END_CODE, EXPIRED, MOVED, RETRY } from './codec/code.ts'
import { type Delta, type End, type LogRead, type Snap, type Start, type Until, putCredit, readDelta, readEnd, readSnap } from './codec/flow.ts'
import { type SlotAt } from './codec/cursor.ts'
import { type Change } from './codec/change.ts'
import { type Reason } from './codec/record.ts'
import { SLOTS, slotOfStep, slotOfText } from './codec/slot.ts'
import { type Parts, versionText } from './codec/version.ts'
import { store as newStore } from './data.ts'
import { Places, type Pos as Parsed, cursorOfOther, cursorText, logReadOf, past, posOf } from './positions.ts'
import { type Folder, type Rec, foldIn, pictureWrite, recOf, runWrite, timeOf } from './fold.ts'
import { valueHere } from './get.ts'
import { FeroError, fromWire, refused } from './error.ts'
import { LinkFault } from './link.ts'
import { type Net } from './net.ts'
import { type Resource } from './opens.ts'
import { Picture } from './picture.ts'
import { type Sub, type Subs } from './subs.ts'
import { READ, textMs } from './write.ts'

// ---- The types (API's `changes()`; pick 10's types half) ----

/** What a wrong form meets in the types: its text says what to write instead. */
export interface Steer<Msg extends string> { readonly 'fero: write this instead': Msg }
/** A version's text, as fero gives it. */
export type Version = string & { readonly __fero: 'version' }
/** A cursor's text, as fero gives it. */
export type Cursor = string & { readonly __fero: 'cursor' }
/** A size: a number and a binary unit, 1KB 1,024 bytes (V5-102). */
export type Size = `${number}${'B' | 'KB' | 'MB' | 'GB' | 'TB'}`
/** A place on any lens. */
export type Place = Cursor | When | 'earliest' | 'latest'
/** A position of a lens of one partition (`O`), or a wider one: a version or a count back names one partition. */
export type Pos<O extends boolean> = Place | (O extends true ? Version | number : Steer<'a version or a count back names one partition: on the root give a cursor or a time, new Date(...)'>)
/** A count back typed `number` is most often a time, and a positive one no count back (`position-args.2`). */
type Back<P> = P extends number ? (number extends P ? Steer<'a time is a Date; a count back is a literal such as -5'> : `${P}` extends `-${string}` ? P : Steer<'a count back is negative: -5 is 5 commits back'>) : P
type BackOpt<P, K extends string> = [Extract<P, number>] extends [never] ? unknown : { readonly [k in K]?: Back<P> }
/** What ends a reader when it closes: a Node socket, a `ws` socket, or a browser WebSocket. */
type Once = { once(ev: 'close', fn: () => void): unknown }
export type Closes = (Once & { readonly destroyed: boolean }) | (Once & { readonly readyState: number }) | { close(): void, readonly readyState: number, onclose: unknown }
/** `from` may be a promise of a cursor, awaited first: in `F`'s bound, since a promise beside `F` would leave `F` to its bound. */
export interface LogOpts<F, T> { from?: F, to?: T, credit?: Size, signal?: Stop, until?: Closes }
export type ChangesOpts<F, T> = LogOpts<F, T> & BackOpt<F, 'from'> & BackOpt<T, 'to'>
/**
 * One entry of the log (API 3.10): its record; `value` the whole row a whole-row record wrote,
 * else undefined (`changes.2`), and below a row the lens's value after it; `reason` on a remove
 * fero made.
 */
export interface Entry<Row = unknown> { readonly rec: Rec, readonly value?: Row, readonly partition: string, readonly version: Version, readonly time: number, readonly source: string, readonly reason?: Reason | 'erased' }
/** A reader: `cursor` the place after the last entry given, `closed` settled once it ends. */
export interface Changes<E = Entry> extends AsyncIterable<E> { readonly cursor: Cursor, readonly closed: Promise<void>, readonly disconnect: () => void }
/** `changes()` on a lens of one partition (`O` true) or a wider one. */
export type ChangesOf<O extends boolean, E = Entry> = <const F extends Pos<O> | Promise<Cursor> = 'latest', const T extends Pos<O> = 'latest'>(opts?: ChangesOpts<F, T>) => Changes<E>

// ---- Its options ----

/** `credit`'s units, binary (V5-102; owner's 7.3 item 36, answered as a lean): 1KB is 1,024 bytes. */
const UNITS: Readonly<Record<string, number>> = { B: 1, KB: 2 ** 10, MB: 2 ** 20, GB: 2 ** 30, TB: 2 ** 40 }
const SIZE = /(KB|MB|GB|TB|B)$/
const ARGS = 'changes() takes from, to, credit, signal and until.'
const ZERO: Parts = { epoch: 0, seq: 0 }
/** An entry's value at a row or wider: the whole row's a record wrote (`Reader.entry`). */
const WHOLE = Symbol('whole')

/** A reader's window in bytes: `credit` read as the type `Size` takes it, by `Number()`; 1 MiB unset, 64 KiB to 64 MiB. */
export const creditOf = (resource: string, v: unknown): number | FeroError => {
  if (v === undefined) return 2 ** 20
  const unit = typeof v === 'string' ? SIZE.exec(v) : null
  const n = unit === null ? null : textMs((v as string).slice(0, unit.index), UNITS[unit[1] as string] as number)
  if (n !== null && n >= 2 ** 16 && n <= 2 ** 26) return n
  return refused('bad-arg', resource, { detail: `a credit of ${typeof v === 'string' ? JSON.stringify(v.slice(0, 32)) : typeof v}`, hint: 'Give credit as a size from 64KB to 64MB, such as \'1MB\': 1KB is 1,024 bytes.' })
}

/** An `AbortSignal`, by its shape. */
const isSignal = (v: unknown): v is Stop => typeof (v as Stop | null)?.aborted === 'boolean' && typeof (v as Stop).addEventListener === 'function'

/** Whether `v` is a `Closes`: a Node or `ws` socket, listened to by `once`, or a browser WebSocket, by its events. */
const isCloses = (v: unknown): boolean => {
  const u = v as Record<string, unknown> | null
  return (typeof u?.once === 'function' && (typeof u.destroyed === 'boolean' || typeof u.readyState === 'number')) || (typeof u?.close === 'function' && typeof u.readyState === 'number')
}

/** Whether two values of a lens are one: the same value, or bytes of the same bytes. */
const same = (a: unknown, b: unknown): boolean =>
  Object.is(a, b) || (a instanceof Uint8Array && b instanceof Uint8Array && a.length === b.length && a.every((x, i) => x === b[i]))

/** A reader's plan at the call: its SUB body as given and the places its cursor names. */
type Plan = { cursor: SlotAt[], log: LogRead }

/** The checks of a start and an end once read: a cursor of another resource, or naming no place of the row, is `bad-cursor`. */
const planOf = (res: Resource, rows: string[], path: string[], from: Parsed | FeroError, to: Parsed | FeroError | null): Plan | FeroError => {
  if (from instanceof FeroError) return from
  if (to instanceof FeroError) return to
  for (const p of [from, to]) {
    const other = p === null ? null : cursorOfOther(p, res.id, res.name)
    if (other !== null) return other
    if (p?.kind === 'cursor' && rows.length === 1 && !p.cursor.slots.some((x) => x.slot === slotOfText(rows[0] as string))) {
      return refused('bad-cursor', res.name, { detail: 'a cursor that names no place of the row', hint: 'Pass a cursor this lens gave: it names no place of this row.' })
    }
  }
  return logReadOf(rows, path, from, to, res.name)
}

// ---- One group's part ----

/** An entry waiting for the loop, with the place it moves the reader's cursor to. */
interface Given { readonly entry: Entry, readonly slot: number, readonly at: Parts }
/** A message's bytes, freed of its sub's credit once the loop has taken the entries before them. */
interface Free { readonly part: LogPart, readonly sub: Sub, readonly no: number, readonly bytes: number, readonly place: readonly SlotAt[] }

/** One `SUB` of a reader: the reader of one group. It serves its subscription as a selection does (subs.ts). */
export class LogPart {
  readonly kind = 'log'
  readonly reader: Reader
  readonly group: number
  /** The row's slot, or -1 on the root. */
  readonly slot: number
  sub: Sub | null = null
  /** Its place per slot: what it has read, so a record at or below it is dropped. */
  readonly at = new Places()
  /** Now's place, from its first `SNAP`: fixed at the call. */
  now: SlotAt[] | null = null
  /** Its first `SNAP` came: the reader is open in its group. */
  open = false
  /** It starts or ends at now: until it is open, this process's later writes to its group wait (`changes.1`, V5-104). */
  holds = false
  ended = false
  /** Its cursor's place is known: a cursor's, the start's from its `SNAP`, or the log's start. */
  placed = false
  /** This `SUB`'s `SNAP`s so far, and how many its start brings. */
  snaps = 0
  expect = 1
  /** This `SUB` started at a version: its `bad-cursor` is `bad-position`. */
  version = false
  /** Below a row, this `SUB`'s first `SNAP` gave the lens's value. */
  fromSnap = false
  /** This `SUB`'s first `SNAP`: its place in the row's slot below a row, and the row. */
  first: { at: Parts | undefined, row: { version: Parts, value: unknown } | null } = { at: undefined, row: null }
  picture: Picture | null = null
  /** Bytes freed of its sub's credit, not sent yet. */
  owed = 0

  constructor(reader: Reader, group: number, slot: number) {
    this.reader = reader
    this.group = group
    this.slot = slot
  }

  get reads(): this { return this }
  get res(): Resource { return this.reader.res }
  get name(): string { return this.reader.res.name }

  covers(slot: number): boolean { return this.slot < 0 ? this.res.routes?.groupOf(slot) === this.group : slot === this.slot }

  /** Its `SUB`'s cursor and body: its place where it has one, else the start as given (pick 9, a retry). */
  body(): { cursor: SlotAt[], log: LogRead, credit: number } {
    const plan = this.reader.plan as Plan
    this.snaps = this.owed = 0
    this.picture = null
    const placed = this.at.count > 0
    const start: Start = placed ? { kind: 'place' } : plan.log.start
    const cursor = placed ? this.at.slots() : start.kind === 'back' && this.now !== null ? this.now : []
    this.expect = start.kind === 'place' ? 1 : 2
    this.version = start.kind === 'version'
    const until = plan.log.end
    const end: Until = until.kind !== 'place' ? until
      : { kind: 'place', place: until.place.length === 0 ? this.now ?? [] : until.place.filter((x) => this.covers(x.slot)) }
    return { cursor, log: { rows: plan.log.rows, path: plan.log.path, start, end }, credit: this.reader.credit }
  }

  /** A `SNAP`, `DELTA` or `END` on its subscription. A throw closes its link. */
  frame(s: Sub, m: Message): void {
    const bytes = MESSAGE_HEAD + m.body.length
    try {
      if (m.verb === SNAP) this.#snap(readSnap(m.flags, m.body), bytes)
      else if (m.verb === DELTA) this.#delta(s, readDelta(m.body), bytes)
      else this.#end(s, readEnd(m.body), bytes)
    } catch (e) {
      if (!(e instanceof Refused)) throw e
      this.reader.subs.close(s, 'stopped', true)
      this.reader.fail(refused('ended', this.name, { detail: `the log read: ${e.message}`, hint: 'The server holds a value or a key there that this client cannot read.' }))
    }
  }

  #snap(snap: Snap, bytes: number): void {
    if (snap.first === (this.picture !== null)) throw new LinkFault('a log reader\'s picture part out of order')
    const pic = (this.picture ??= new Picture())
    pic.take(snap)
    // A picture's part gives no entry: freed at once.
    this.owed += bytes
    if (!snap.last) return
    this.picture = null
    const place = snap.place ?? []
    if (place.some((x) => !this.covers(x.slot)) || ++this.snaps > this.expect) throw new LinkFault('a log reader\'s SNAP its start does not bring')
    const r = this.reader
    if (this.snaps === 1) {
      this.now ??= place
      // From now: its place is now's.
      if (this.expect === 1 && this.at.count === 0 && r.plan?.log.start.kind !== 'earliest') for (const x of place) this.at.set(x.slot, x.at)
      this.first = { at: place[0]?.at, row: pic.rows()[0] ?? null }
    } else {
      for (const x of place) this.at.set(x.slot, x.at)
    }
    // Below a row, a start at the first SNAP's place, from now or found there, has no feed before it: the
    // lens's value is that SNAP's row. Else the feed's records up to the start build it.
    if (r.deep) {
      const [mine, p] = [this.at.get(this.slot), this.first.at]
      this.fromSnap = mine !== null && p !== undefined && !past(p, mine) && !past(mine, p)
      if (this.snaps === 1 || this.fromSnap) r.seed(this.fromSnap ? this.first.row : null)
    }
    // A found start's place, `'earliest'`'s too: where a cut left it (pick 2).
    if (this.snaps === this.expect && (this.snaps === 2 || !this.placed)) r.place(this, this.at.slots())
    r.opened(this)
  }

  #delta(s: Sub, d: Delta, bytes: number): void {
    const r = this.reader
    if (this.snaps < this.expect || this.picture !== null) throw new LinkFault('a DELTA before a log reader\'s SNAP')
    const listed = new Map<number, Parts>()
    for (const t of d.touched) {
      if (!this.covers(t.slot)) throw new LinkFault(`a DELTA listing slot ${t.slot}, not its log reader's`)
      listed.set(t.slot, t.at)
    }
    for (const run of d.runs) {
      const time = timeOf(s.lastTime, run.timeStep)
      s.lastTime = time
      for (const rec of run.records) {
        const b = rec.body
        if (b.kind === 'skipped') continue
        const step = b.kind === 'change' ? b.change.rows[0] : b.kind === 'outcome' ? b.rows[0] : undefined
        if (r.key !== null && b.kind !== 'mark' && step !== r.key) throw new LinkFault('a record of another partition on a row\'s log reader')
        const slot = b.kind === 'mark' ? b.slot : slotOfStep(step ?? '')
        const top = listed.get(slot)
        if (top === undefined || !this.covers(slot)) throw new LinkFault(`a record of slot ${slot}, which its DELTA does not list`)
        // Each record its own version: its slot's epoch and its own sequence (`positions.4`). Off, the DELTA's listed one.
        const v = rule('positions.4', () => ({ epoch: top.epoch, seq: rec.seq }), top)
        if (!past(v, this.at.get(slot) ?? ZERO)) {
          // At or below its place: had, and dropped; below a row, from a place before now, folded into the lens's value.
          if (r.deep && !this.fromSnap && b.kind === 'change' && r.mine(b.change)) r.below(b.change, v, time, rec.reason, false)
          continue
        }
        this.at.set(slot, v)
        if (b.kind !== 'change' || !r.mine(b.change)) continue
        const c = b.change
        const e = r.deep ? r.below(c, v, time, rec.reason, true) : r.entry(c, v, time, rec.reason, WHOLE)
        if (e !== null) r.push({ entry: e, slot, at: v })
      }
    }
    // Its DELTA lists its slots at their last sequence: a row's reader counts the other rows' records there.
    for (const [slot, top] of listed) if (past(top, this.at.get(slot) ?? ZERO)) this.at.set(slot, top)
    r.push({ part: this, sub: s, no: s.no, bytes, place: d.touched })
    r.settle()
  }

  #end(s: Sub, e: End, bytes: number): void {
    const r = this.reader
    this.owed += bytes
    if (e.code === RETRY || e.code === BACKPRESSURE || e.code === MOVED) return r.subs.again(s, e.code === MOVED ? e.where : null, false)
    r.subs.close(s, 'ended', false)
    // `bad-cursor` after a version is `bad-position`: the client knows it sent one (pick 3).
    if (e.code === END_CODE) r.partEnded(this)
    else if (e.code === EXPIRED) r.fail(new FeroError({ code: 'expired', outcome: 'refused', resource: this.name, detail: 'the log read: its start is past what the log keeps', earliest: cursorText(this.res.id, this.res.incarnation, e.earliest ?? []), hint: 'Read again from e.earliest, the earliest place the log keeps.' }))
    else if (e.code === BAD_CURSOR && this.version) r.fail(refused('bad-position', this.name, { detail: 'the log read: a version of another partition, or past its last change', hint: 'Pass a version this partition gave, such as ack.version.' }))
    else r.fail(fromWire(e.code, { outcome: 'refused', resource: this.name, detail: 'the log read' }))
  }

  /** Its link is lost, or the one it waits on: it goes elsewhere with its cursor. */
  lost(s: Sub): void { this.reader.subs.again(s, null, false) }

  /** The check it waits for on `address` was refused for good. */
  checkRefused(s: Sub, address: string, code: number): void {
    this.reader.subs.close(s, 'stopped', true)
    this.reader.fail(fromWire(code, { outcome: 'refused', resource: this.name, detail: `the log read: its check on ${address}` }))
  }
}

// ---- A reader ----

type Want = { ok: (r: IteratorResult<Entry>) => void, err: (e: unknown) => void }

/** One `changes()`: its parts, what waits for its loop, its place, and how it ends. */
export class Reader implements Changes<Entry> {
  readonly #logs: Logs
  /** Its number in the client, on each of its entries: a write from one names it so, and an entry printed shows no more. */
  readonly id: number
  readonly res: Resource
  /** The row's key, or null on the root. */
  readonly key: string | null
  /** At depth 2, the row's in its partition: the partition's other rows' records are counted, not given. */
  readonly second: string | undefined
  /** Below a row: the lens's field path. */
  readonly path: string[]
  readonly deep: boolean
  /** Its window: the sub's credit, in bytes. */
  readonly credit: number
  plan: Plan | null = null
  readonly parts: LogPart[] = []
  readonly closed: Promise<void>
  #closes: { ok: () => void, err: (e: unknown) => void } | null = null
  readonly #buf: (Given | Free)[] = []
  #head = 0
  readonly #wants: Want[] = []
  /** Where the loop is: the place after the last entry given. */
  readonly #given = new Places()
  /** No more frames come: its parts ended, or it failed. */
  #ending = false
  #done = false
  #error: unknown = null
  /** Its wait for the line to be short, while a lined write came from its last entry. */
  #paused: Promise<void> | null = null
  #unlisten: (() => void) | null = null
  /** Below a row: the row, folded as a selection's is (fold.ts), and the lens's value. */
  #folder: Folder | null = null
  #value: unknown = undefined

  constructor(logs: Logs, res: Resource, rows: string[], path: string[], credit: number) {
    this.#logs = logs
    this.id = ++logs.made
    this.res = res
    this.key = rows[0] ?? null
    this.second = rows[1]
    this.path = path
    this.deep = path.length > 0
    this.credit = credit
    this.closed = new Promise<void>((ok, err) => { this.#closes = { ok, err } })
    // No one need read `closed`: its rejection is not left unhandled.
    this.closed.catch(() => {})
  }

  get subs(): Subs { return this.#logs.subs }
  readonly disconnect = (): void => { this.end() }

  /**
   * Whether it holds a write to `slot` made now (`changes.1`, V5-104): its part in the slot's group
   * starts or ends at now and its first `SNAP` is not in. A reader waiting for its promise holds them all.
   */
  holds(slot: number): boolean { return !this.#ending && !this.#done && this.covers(slot) && (this.plan === null || this.parts.some((p) => p.holds && !p.open && !p.ended && p.covers(slot))) }

  /** Whether `c` is of its selection's rows: at depth 2, of its row in the partition. */
  mine(c: Change): boolean { return this.second === undefined || c.rows[1] === this.second }

  /** Whether `slot` is its selection's. */
  covers(slot: number): boolean { return this.key === null || slot === slotOfText(this.key) }

  get cursor(): Cursor {
    if (!this.parts.every((p) => p.placed)) throw refused('not-ready', this.res.name, { detail: 'a reader\'s cursor before its start is placed', hint: 'Read cursor once the loop has an entry: before, the start\'s place is not known.' })
    return cursorText(this.res.id, this.res.incarnation, this.#given.slots()) as Cursor
  }

  /** Its `SUB`s go: one a group it covers, each from its cursor's places in it. */
  begin(plan: Plan): void {
    if (this.#done) return
    const routes = this.res.routes
    if (routes === null) return this.fail(refused('not-ready', this.res.name, { detail: 'changes() before the resource\'s layout is known', hint: 'Wait for open() to resolve, then read.' }))
    this.plan = plan
    const [slot, start, end] = [this.key === null ? -1 : slotOfText(this.key), plan.log.start.kind, plan.log.end]
    for (const g of slot < 0 ? routes.groups() : [routes.groupOf(slot)]) {
      const p = new LogPart(this, g, slot)
      for (const x of plan.cursor) if (p.covers(x.slot)) p.at.set(x.slot, x.at)
      // A cursor's place is its own; the log's start is each slot's first place, one slot standing for its group.
      // A group the cursor names no slot of starts at now, placed by its first SNAP.
      if (start === 'place' && p.at.count > 0) this.place(p, p.at.slots())
      else if (start === 'earliest') this.place(p, [{ slot: slot >= 0 ? slot : firstOf((x) => routes.groupOf(x), g), at: ZERO }])
      // Now, a start or an end there, is fixed only by the first `SNAP`: an end place naming none of the group's slots is now.
      p.holds = start === 'back' || (start === 'place' && !p.placed) || (end.kind === 'place' && !end.place.some((x) => p.covers(x.slot)))
      this.parts.push(p)
      p.sub = this.subs.open(p, g)
    }
    this.#logs.net.poke()
  }

  /** A part's cursor is placed at `slots`. */
  place(p: LogPart, slots: readonly SlotAt[]): void { p.placed = true; for (const x of slots) this.#given.set(x.slot, x.at) }

  /** A part's `SNAP` came: once the reader is open, the writes it held may go. */
  opened(p: LogPart): void {
    if (!p.open && (p.open = true) && p.holds) this.#logs.net.poke()
    this.settle()
  }

  /** A part's `END end` came: once every part's has, no frame comes. */
  partEnded(part: LogPart): void {
    part.ended = true
    if (this.parts.every((p) => p.ended)) this.#ending = true
    this.settle()
  }

  // ---- Entries ----

  /**
   * An entry of `c` of `value`, its record made here, once. At a row or wider (`WHOLE`) its value
   * is the whole row a whole-row record wrote, never looked up (`changes.2`); off, a field write's too.
   */
  entry(c: Change, v: Parts, time: number, reason: Reason | undefined, value: unknown): Entry {
    const rec = recOf(c)
    if (value === WHOLE) value = rule('changes.2', () => (c.path.length === 0 && c.type !== 'remove' ? rec.value : undefined), rec.value)
    const e = { rec, value, partition: c.rows[0] as string, version: versionText(v.epoch, v.seq) as Version, time, source: this.res.name, [READ]: this.id }
    return Object.freeze(reason === undefined ? e : { ...e, reason })
  }

  /** A row's whole value at the first `SNAP` (null: none), or none: the lens's value from there. */
  seed(row: { version: Parts, value: unknown } | null): void {
    const net = this.#logs.net, fault = (e: unknown): void => { net.fault(-1, e) }
    // Its own count: its lane() calls are no subscription's runs (CL3).
    const f = (this.#folder ??= { store: newStore(net.rt, fault, false), tally: { lanes: 0, runs: 0, commits: 0, delivered: 0, made: 0, heldTrips: 0, parts: 0, versions: 0 }, fault })
    const key = this.key as string
    foldIn(f, row !== null ? pictureWrite([], [{ key, version: row.version, value: row.value }]) : pictureWrite(f.store.row(key) === undefined ? [] : [key], []))
    this.#value = valueHere(f.store, key, this.path, false)
  }

  /**
   * Below a row (`log-reader.7`): a record beside the lens gives nothing; one on its path is folded
   * into the row, and with `give`, gives an entry of the lens's value after it: always at the lens,
   * below it when the value moved, above it for an object, or a value not the one before. Off, an
   * entry for each record on its path.
   */
  below(c: Change, v: Parts, time: number, reason: Reason | undefined, give: boolean): Entry | null {
    const n = Math.min(c.path.length, this.path.length)
    for (let i = 0; i < n; i++) if (c.path[i] !== this.path[i]) return null
    if (!rule('log-reader.7', () => true, false)) return give ? this.entry(c, v, time, reason, WHOLE) : null
    const f = this.#folder as Folder
    const was = this.#value
    // A feed from a place before now may begin at a write at or above the lens, on a row the store
    // does not hold (LOG.md pick 6): the row is a clean object there, as the plain fold makes it.
    if (c.path.length > 0 && f.store.row(this.key as string) === undefined) foldIn(f, pictureWrite([], [{ key: this.key as string, version: v, value: {} }]))
    foldIn(f, runWrite([{ change: c, version: v }]))
    const now = this.#value = valueHere(f.store, this.key as string, this.path, false)
    if (!give) return null
    const changed = c.path.length === this.path.length || (c.path.length > this.path.length ? !Object.is(was, now)
      : (typeof now === 'object' && now !== null && !ArrayBuffer.isView(now)) || !same(was, now))
    // Its record is made only for an entry.
    return changed ? this.entry(c, v, time, reason, now) : null
  }

  push(x: Given | Free): void { this.#buf.push(x) }

  // ---- The loop ----

  [Symbol.asyncIterator](): AsyncIterator<Entry> {
    return {
      next: () => new Promise<IteratorResult<Entry>>((ok, err) => { this.#wants.push({ ok, err }); this.settle() }),
      // `break` ends the reader.
      return: () => { this.end(); return Promise.resolve({ done: true, value: undefined }) },
    }
  }

  /** Gives what waits to the loop's `next()`s, and frees each message whose entries it took. */
  settle(): void {
    this.#frees()
    while (this.#wants.length > 0) {
      if (this.#done) {
        for (const w of this.#wants.splice(0)) {
          if (this.#error === null) w.ok({ done: true, value: undefined })
          else { w.err(this.#error); this.#error = null }
        }
        return
      }
      // A lined write came from its last entry: it gives no more until the line is short (`srchi-marks.13`). Off, it goes on.
      if (rule('srchi-marks.13', () => this.#logs.net.lined(this.id), false)) {
        this.#paused ??= this.#logs.net.whenShort().then(() => { this.#paused = null; this.settle() })
        return
      }
      const g = this.#buf[this.#head] as Given | undefined
      if (g === undefined) { if (!this.#ending) return; this.#finish(); continue }
      this.#take()
      this.#given.set(g.slot, g.at)
      ;(this.#wants.shift() as Want).ok({ value: g.entry, done: false })
      this.#frees()
    }
    if (this.#ending && this.#head === this.#buf.length) this.#finish()
  }

  #take(): void {
    if (++this.#head >= 1024 && this.#head * 2 >= this.#buf.length) { this.#buf.splice(0, this.#head); this.#head = 0 }
  }

  /** Each message at the head, its entries taken: its bytes freed of its sub's credit, and the cursor past it. */
  #frees(): void {
    for (let x = this.#buf[this.#head]; x !== undefined && 'part' in x; x = this.#buf[this.#head]) {
      this.#take()
      const p = x.part
      for (const t of x.place) if (past(t.at, this.#given.get(t.slot) ?? ZERO)) this.#given.set(t.slot, t.at)
      // A message of a sub it left frees nothing: that sub's credit went with it.
      if (p.sub !== x.sub || x.sub.no !== x.no || !x.sub.on) continue
      p.owed += x.bytes
      if (p.owed >= this.credit / 4) this.#logs.net.poke()
    }
  }

  /** No frame comes and the loop took all: it ends, with its error if it failed. */
  #finish(): void {
    if (this.#done) return
    this.#done = true
    this.#unlisten?.()
    this.#logs.remove(this)
    if (this.#error === null) this.#closes?.ok()
    else this.#closes?.err(this.#error)
    this.#logs.net.poke()
  }

  /** It fails: no more frames, and once the loop takes what waits, `next()` rejects with `e`. */
  fail(e: unknown): void {
    if (this.#ending || this.#done) return
    this.#error = e
    this.#ending = true
    for (const p of this.parts) if (p.sub !== null && !p.sub.over) this.subs.close(p.sub, 'ended', true)
    this.#logs.net.poke()
    this.settle()
  }

  /** It ends now (`disconnect()`, `break`, `signal`, `until`, the resource's close): its SUBs ended, what waits dropped. */
  end(): void {
    if (this.#done) return
    for (const p of this.parts) if (p.sub !== null && !p.sub.over) this.subs.close(p.sub, 'ended', true)
    this.#buf.length = 0
    this.#head = 0
    this.#ending = true
    this.#error = null
    this.#finish()
    this.settle()
  }

  /** It ends when `signal` aborts or `until` closes; at once if either has. */
  listen(signal: Stop | undefined, until: unknown): void {
    const stop = (): void => { this.end() }
    const drops: (() => void)[] = []
    this.#unlisten = () => { for (const d of drops) d() }
    if (signal !== undefined) {
      if (signal.aborted) return stop()
      signal.addEventListener('abort', stop)
      drops.push(() => { signal.removeEventListener('abort', stop) })
    }
    if (until === undefined) return
    // A socket that is closing or closed (`readyState` 2 or 3) ends it at once.
    const u = until as Record<string, ((ev: string, fn: () => void) => void) | undefined> & { destroyed?: boolean, readyState?: number }
    if (u.destroyed === true || (u.readyState ?? 0) >= 2) return stop()
    const [on, off] = typeof u.once === 'function' ? [u.once, u.off ?? u.removeListener] : [u.addEventListener, u.removeEventListener]
    on?.call(u, 'close', stop)
    drops.push(() => { off?.call(u, 'close', stop) })
  }
}

/** The first slot of group `g`: one slot at the log's start stands for its group in a cursor. */
const firstOf = (groupOf: (slot: number) => number, g: number): number => {
  for (let s = 0; s < SLOTS; s++) if (groupOf(s) === g) return s
  return 0
}

// ---- Every reader of a client ----

export class Logs {
  readonly net: Net
  readonly subs: Subs
  readonly #all = new Set<Reader>()
  /** Readers made: each one's number. */
  made = 0

  constructor(net: Net, subs: Subs) {
    this.net = net
    this.subs = subs
  }

  /**
   * `changes(opts)` on `rows` (none: the root) at `path`, its checks made at the call: a refusal
   * throws there, but one of a promise's cursor, which the loop's first `next()` and `closed` give.
   */
  open(res: Resource, rows: string[], path: string[], opts: unknown): Changes<Entry> {
    const name = res.name
    if (opts !== undefined && (opts === null || typeof opts !== 'object' || Array.isArray(opts))) throw refused('bad-arg', name, { detail: 'changes() options that are no object', hint: ARGS })
    const o = (opts ?? {}) as Record<string, unknown>
    for (const k of Object.keys(o)) if (!['from', 'to', 'credit', 'signal', 'until'].includes(k)) throw refused('bad-arg', name, { detail: `changes() option ${k}`, hint: ARGS })
    const credit = creditOf(name, o.credit)
    if (credit instanceof FeroError) throw credit
    if (o.signal !== undefined && !isSignal(o.signal)) throw refused('bad-arg', name, { detail: 'a signal that is no AbortSignal', hint: 'Pass signal as an AbortController\'s signal.' })
    if (o.until !== undefined && !isCloses(o.until)) throw refused('bad-arg', name, { detail: 'an until that closes no way fero knows', hint: 'Pass until as a socket: a Node socket, a ws socket or a WebSocket.' })
    const root = rows.length === 0
    const from = posOf(o.from === undefined ? 'latest' : o.from, root, name, 'from')
    const to = o.to === undefined ? null : posOf(o.to, root, name, 'to')
    const r = new Reader(this, res, rows, path, credit)
    if (from instanceof Promise || to instanceof Promise) {
      void Promise.all([from, to]).then(([f, t]) => {
        const plan = planOf(res, rows, path, f, t)
        if (plan instanceof FeroError) r.fail(plan)
        else r.begin(plan)
      }, (e: unknown) => { r.fail(e) })
    } else {
      const plan = planOf(res, rows, path, from, to)
      if (plan instanceof FeroError) throw plan
      r.begin(plan)
    }
    this.#all.add(r)
    r.listen(o.signal as Stop | undefined, o.until)
    return r
  }

  remove(r: Reader): void { this.#all.delete(r) }

  /**
   * What holds a write of `res` in `slot` made now (`changes.1`, V5-104): each reader of it whose
   * part in the slot's group starts or ends at now and is not open yet, until none is; null when none is.
   */
  holdOf(res: string, slot: number | null): (() => boolean) | null {
    let held: Reader[] | null = null
    if (slot !== null) for (const r of this.#all) if (r.res.name === res && r.holds(slot)) (held ??= []).push(r)
    return held === null ? null : () => (held as Reader[]).some((r) => r.holds(slot as number))
  }

  /** Whether a reader is open: it holds the process as a live link does. */
  get live(): boolean { return this.#all.size > 0 }

  /** Whether a free waits to go: a quarter of its window at least. */
  due(): boolean { return this.#owed().length > 0 }

  /** The drain's part: each sub's frees, a quarter of its window at least, put on its link. */
  send(): void {
    for (const p of this.#owed()) {
      const s = p.sub as Sub
      const n = p.owed
      p.owed = 0
      s.link?.message((w) => { putCredit(w, s.no, n) })
    }
  }

  /** The parts whose frees are a quarter of their window or more, their sub out on a link that is up. */
  #owed(): LogPart[] {
    const out: LogPart[] = []
    for (const r of this.#all) {
      for (const p of r.parts) {
        const s = p.sub
        if (s !== null && p.owed >= r.credit / 4 && s.on && s.link?.state === 'up') out.push(p)
      }
    }
    return out
  }

  /** The resource ended: each of its readers ends, as at a disconnect. */
  closed(res: Resource): void {
    for (const r of [...this.#all]) if (r.res === res) r.end()
  }
}

// The log over a link, the client's half (client DESIGN 2.30; spec/LOG.md picks 9 to 13): one read
// of a resource's log on a lens, from a start to an end, and its parts. Who reads it takes what
// its parts give: `changes(opts)`'s loop (changes.ts) or `past(pos)`'s fold (past.ts). logs.ts opens
// each read and keeps them.
//
// A read opens one `SUB` of selector 4 in mode 2 a group it covers, each followed by the sub's own
// window, its `credit` (pick 8). Each `SUB` is answered by a `SNAP` of no row, its place now; a
// start the server finds (a version, a count back, a time, `'earliest'` past a cut) by a second,
// its place. Where a group's part starts or ends at now, this process's later writes to the read's
// selection in that group wait in the attempts until its first `SNAP` is in (`Logs.holdOf`, V5-104);
// a fixed start or end holds none. Then come `DELTA`s, whose records past the part's place it gives
// on, each of its own version (`positions.4`), and an `END end` at its end.
//
// A row's part is at its slot's position; the root's at an entry of each group's log, and at how
// many of its records the loop took, where it stopped inside one (V5-110; spec/LOG.md "A whole
// resource's place"). The entry comes whole again, and those are dropped. A whole's place given to a
// row starts and ends it there, and its slot's place comes in a second `SNAP`. A retry sends the
// part's place where it has one, else the start as given, a count back with now's place
// (`log-reader.5`'s client half).
import { rule } from './rule.ts'
import { type Stop } from './world.ts'
import { Refused } from './codec/num.ts'
import { type Message, DELTA, MESSAGE_HEAD, SNAP } from './codec/frame.ts'
import { BACKPRESSURE, BAD_CURSOR, DROPPED, END_CODE, EXPIRED, MOVED, RETRY } from './codec/code.ts'
import { type Delta, type End, type LogRead as LogBody, type Snap, readDelta, readEnd, readSnap } from './codec/flow.ts'
import { type EntryAt, type GroupAt, type Place as At, type SlotAt } from './codec/cursor.ts'
import { type Change } from './codec/change.ts'
import { type Reason } from './codec/record.ts'
import { slotOfStep, slotOfText } from './codec/slot.ts'
import { type Parts } from './codec/version.ts'
import { type LogPlan, ZERO, cursorText, past, placeIn } from './positions.ts'
import { Unfoldable, timeOf } from './fold.ts'
import { FeroError, fromWire, refused } from './error.ts'
import { LinkFault } from './link.ts'
import { type Resource } from './opens.ts'
import { type Routes } from './route.ts'
import { Picture } from './picture.ts'
import { type Sub, type Subs } from './subs.ts'
import { type Target, listen } from './ends.ts'
import type { Logs } from './logs.ts'
import type { Entry } from './types.ts'

// ---- One group's part ----

/** Where a part is: its row's slot, or its group's log, on the root. */
export type Spot = SlotAt | GroupAt
/** An entry waiting for the loop, with the place it moves the reader's cursor to. */
export interface Given { readonly entry: Entry, readonly part: LogPart, at: Spot }
/** A message's bytes, freed of its sub's credit once the loop has taken the entries before them, and the place after it. */
export interface Free { readonly part: LogPart, readonly sub: Sub, readonly no: number, readonly bytes: number, readonly at: Spot }

/** One `SUB` of a read: its part in one group. It serves its subscription as a selection does (subs.ts). */
export class LogPart {
  readonly kind = 'log'
  readonly reader: LogRead
  readonly group: number
  /** The row's slot, or -1 on the root. */
  readonly slot: number
  sub: Sub | null = null
  /** The places its start and its end name, a cursor's; null for none. */
  readonly from: Spot | null
  readonly to: Spot | null
  /** Its place, what it has read, so a record at or below it is dropped; null until it is known: a cursor's, or the start's from its `SNAP`. */
  at: Spot | null
  /** The place after the last entry the loop took: its part of the reader's cursor. */
  given: Spot | null
  /** Now's place, from its first `SNAP`: fixed at the call. */
  now: Spot | null = null
  /** What this process had seen in its slots as its `SUB` went, which now may not be older than. */
  seen: SlotAt[] = []
  /** Its first `SNAP` came: the reader is open in its group. */
  open = false
  /** It starts or ends at now: until it is open, this process's later writes to its group wait (`changes.1`, V5-104). */
  holds = false
  ended = false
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

  constructor(reader: LogRead, group: number, slot: number, from: Spot | null, to: Spot | null) {
    this.reader = reader
    this.group = group
    this.slot = slot
    this.from = from
    this.to = to
    this.at = this.given = this.#owns(from) ? from : null
  }

  /** Whether a place is its own kind: a whole's is not a row's place, whose slot stands somewhere before it. */
  #owns(x: Spot | null): boolean { return x !== null && (this.slot < 0 || 'slot' in x) }

  get reads(): this { return this }
  get res(): Resource { return this.reader.res }
  get name(): string { return this.reader.res.name }

  covers(slot: number): boolean { return this.slot < 0 ? this.res.routes?.groupOf(slot) === this.group : slot === this.slot }

  /** Its `SUB`'s cursor and body: its place where it has one, else the start as given (pick 9, a retry), a count back with now's place. */
  body(): { cursor: SlotAt[], at: EntryAt | null, log: LogBody, credit: number, past: boolean } {
    const { rows, path, credit, plan, past } = this.reader
    this.at = this.reader.again(this)
    const { start, end } = plan as LogPlan
    this.snaps = this.owed = 0
    this.picture = null
    const from = this.at ?? this.from
    this.expect = (from === null ? start.kind === 'place' : this.#owns(from)) ? 1 : 2
    this.version = from === null && start.kind === 'version'
    const beside = from ?? (start.kind === 'back' ? this.now : null)
    const to = this.to ?? this.now
    this.seen = this.reader.nows(this) ? this.reader.logs.seen(this.res).seen(this) : []
    // On the root, slots are what was seen: they stand where now does.
    const now = this.slot < 0 ? this.seen : []
    return {
      cursor: beside !== null ? 'slot' in beside ? [beside] : [] : start.kind === 'place' ? now : [],
      at: beside === null || 'slot' in beside ? null : beside,
      log: {
        rows, path, start: from === null ? start : { kind: 'place' },
        end: end.kind !== 'place' ? end : to === null ? { kind: 'place', place: now } : 'slot' in to ? { kind: 'place', place: [to] } : { kind: 'entry', at: to },
      },
      credit,
      past,
    }
  }

  /** A `SNAP`, `DELTA` or `END` on its subscription. A throw closes its link. */
  frame(s: Sub, m: Message): void {
    const bytes = MESSAGE_HEAD + m.body.length
    try {
      if (m.verb === SNAP) this.#snap(s, readSnap(m.flags, m.body), bytes)
      else if (m.verb === DELTA) this.#delta(s, readDelta(m.flags, m.body), bytes)
      else this.#end(s, readEnd(m.flags, m.body), bytes)
    } catch (e) {
      if (!(e instanceof Refused || e instanceof Unfoldable)) throw e
      this.reader.subs.close(s, 'stopped', true)
      this.reader.fail(refused('ended', this.name, { detail: `the log read: ${e.message}`, hint: 'The server holds a value or a key there that this client cannot read.' }))
    }
  }

  #snap(s: Sub, snap: Snap, bytes: number): void {
    if (snap.first === (this.picture !== null)) throw new LinkFault('a log reader\'s picture part out of order')
    const pic = (this.picture ??= new Picture())
    pic.take(snap, bytes)
    // A picture's part gives no entry: freed at once.
    this.owed += bytes
    if (!snap.last) return
    this.picture = null
    const slots = snap.place ?? [], root = this.slot < 0
    const place = root ? snap.at && { group: this.group, ...snap.at } : slots[0]
    if (!place || root === (snap.at === null) || slots.some((x) => !this.covers(x.slot)) || ++this.snaps > this.expect) throw new LinkFault('a log reader\'s SNAP its start does not bring')
    const r = this.reader
    if (this.snaps === 1) {
      // This copy lags what this process has seen. The root's server says so itself.
      if (!root && this.seen.some((x) => past(x.at, (place as SlotAt).at))) return r.subs.again(s, null, true)
      this.now ??= place
      this.first = { at: slots[0]?.at, row: pic.rows().find((x) => this.reader.second === undefined || x.key[1] === this.reader.second) ?? null }
    }
    // From now, its place is now's; a start found, `'earliest'`'s too, is where a cut left it (pick 2).
    if (this.snaps === 2 || (this.expect === 1 && this.at === null)) this.at = this.given = place
    // Below a row, a start at the first SNAP's place, from now or found there, has no feed before it: the
    // lens's value is that SNAP's row. Else the feed's records up to the start build it.
    if (r.deep) {
      const [mine, p] = [this.#slotAt(), this.first.at]
      this.fromSnap = this.at !== null && p !== undefined && !past(p, mine) && !past(mine, p)
      if (this.snaps === 1 || this.fromSnap) r.seed(this.fromSnap ? this.first.row : null)
    }
    r.opened(this)
  }

  /** Its row's position. */
  #slotAt(): Parts { return (this.at as SlotAt | null)?.at ?? ZERO }

  #delta(s: Sub, d: Delta, bytes: number): void {
    const r = this.reader, root = this.slot < 0
    if (this.snaps < this.expect || this.picture !== null) throw new LinkFault('a DELTA before a log reader\'s SNAP')
    if (d.whole !== root) throw new LinkFault('a DELTA of another selector on a log reader')
    const listed = new Map<number, Parts>()
    for (const t of d.touched) {
      if (!this.covers(t.slot)) throw new LinkFault(`a DELTA listing slot ${t.slot}, not its log reader's`)
      listed.set(t.slot, t.at)
    }
    for (const run of d.runs) {
      const time = timeOf(s.lastTime, run.timeStep)
      s.lastTime = time
      // The root's place before the run, and how far into the run's entry it is.
      const { epoch, index, count } = root ? this.at as GroupAt : { epoch: 0, index: 0, count: 0 }
      const had = !root || run.index > index ? 0 : run.index === index && count > 0 ? count : Infinity
      // From a time past every batch there was it began at now (`log-reader.4`): what came since stamped at or before it is no entry.
      const early = time <= r.after
      let n = 0
      let last: Given | null = null
      let [first, v] = [ZERO, ZERO]
      for (const rec of run.records) {
        const b = rec.body
        n++
        if (b.kind === 'skipped') continue
        const step = b.kind === 'change' ? b.change.rows[0] : b.kind === 'outcome' ? b.rows[0] : undefined
        if (r.key !== null && b.kind !== 'mark' && step !== r.key) throw new LinkFault('a record of another partition on a row\'s log reader')
        const slot = b.kind === 'mark' ? b.slot : slotOfStep(step ?? '')
        const top = listed.get(slot)
        if (top === undefined || !this.covers(slot)) throw new LinkFault(`a record of slot ${slot}, which its DELTA does not list`)
        // Each record its own version: its slot's epoch and its own sequence (`positions.4`). Off, the DELTA's listed one.
        v = rule('positions.4', () => ({ epoch: top.epoch, seq: rec.seq }), top)
        if (first === ZERO) first = v
        if (root ? n <= had : !past(v, this.#slotAt())) {
          // At or below its place: had, or in a feed that begins before its start.
          if (b.kind === 'change' && !this.fromSnap && r.mine(b.change)) r.before(b.change, v)
          continue
        }
        const at: Spot = root ? { group: this.group, epoch, index: run.index, count: n } : { slot, at: v }
        if (!root) this.at = at
        if (b.kind !== 'change' || !r.mine(b.change)) continue
        if (early) { r.before(b.change, v); continue }
        const e = r.gives(b.change, v, time, rec.reason)
        if (e !== null) r.push(last = { entry: e, part: this, at })
      }
      if (first !== ZERO) r.ran(first, v, time)
      if (n <= had) continue
      // The entry is read whole, once its last change is given: one place has one text.
      if (root) this.at = { group: this.group, epoch, index: run.index, count: 0 }
      if (root && last !== null) last.at = this.at as Spot
    }
    // A row's DELTA lists its slot at its last sequence: the other rows' records there are counted.
    const top = root ? undefined : d.touched[0]
    if (top !== undefined && past(top.at, this.#slotAt())) this.at = top
    r.push({ part: this, sub: s, no: s.no, bytes, at: this.at as Spot })
    r.settle()
  }

  #end(s: Sub, e: End, bytes: number): void {
    const r = this.reader
    this.owed += bytes
    if (e.code === RETRY || e.code === BACKPRESSURE || e.code === MOVED) return r.subs.again(s, e.code === MOVED ? e.where : null, false)
    r.subs.close(s, 'ended', false)
    // Its table is being removed: all that reads it ends, at the next drain.
    if (e.code === DROPPED) return r.logs.net.dropped(this.res)
    // `bad-cursor` after a version is `bad-position`: the client knows it sent one (pick 3).
    if (e.code === END_CODE) r.partEnded(this)
    else if (e.code === EXPIRED) r.fail(new FeroError({ code: 'expired', outcome: 'refused', resource: this.name, detail: 'the log read: its start is past what the log keeps', earliest: cursorText(this.res.id, this.res.incarnation, r.earliest(this, e.at ? { group: this.group, ...e.at } : e.earliest?.[0] as SlotAt)), hint: 'Read again from e.earliest, the earliest place the log keeps.' }))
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

// ---- A read ----

/** One read of a resource's log on a lens: its parts, its plan, and how it ends. */
export abstract class LogRead {
  readonly logs: Logs
  readonly res: Resource
  /** The lens's row key, of no step on the root; its first step is the partition's. */
  readonly rows: string[]
  readonly key: string | null
  /** At depth 2, the row's in its partition: the partition's other rows' records are counted, not given. */
  readonly second: string | undefined
  /** Below a row: the lens's field path. */
  readonly path: string[]
  /** A past's (`past-reader.1`): its feed begins at its row's whole value, and its end of none is its start. */
  readonly past: boolean
  /** Below a row, a read that takes the lens's value from the first `SNAP`'s row. */
  readonly deep: boolean
  /** Its window: the sub's credit, in bytes. */
  readonly credit: number
  plan: LogPlan | null = null
  /** The time it starts after, in ms since 1970; -1 for any other start. */
  after = -1
  readonly parts: LogPart[] = []
  /** No more frames come: its parts ended, or it failed. */
  protected ending = false
  protected done = false
  protected error: unknown = null
  #unlisten: (() => void) | null = null

  constructor(logs: Logs, res: Resource, rows: string[], path: string[], credit: number, past: boolean) {
    this.logs = logs
    this.res = res
    this.rows = rows
    this.key = rows[0] ?? null
    this.second = rows[1]
    this.path = path
    this.past = past
    this.deep = !past && path.length > 0
    this.credit = credit
  }

  get subs(): Subs { return this.logs.subs }

  /**
   * Whether it holds a write to `slot` made now (`changes.1`, V5-104): its part in the slot's group
   * starts or ends at now and its first `SNAP` is not in. A reader waiting for its promise holds them all.
   */
  holds(slot: number): boolean { return !this.ending && !this.done && this.covers(slot) && (this.plan === null || this.parts.some((p) => p.holds && !p.open && !p.ended && p.covers(slot))) }

  /** Whether `c` is of its selection's rows: at depth 2, of its row in the partition. */
  mine(c: Change): boolean { return this.second === undefined || c.rows[1] === this.second }

  /** Whether `slot` is its selection's. */
  covers(slot: number): boolean { return this.key === null || slot === slotOfText(this.key) }

  /**
   * The earliest place the log keeps, from `part`'s. A whole resource's has the other groups' too, where the loop is
   * once it took what waits, or where each began if it gives none (`placed`): a group with none is at its log's start,
   * or left out, at now, where the read began there.
   */
  earliest(part: LogPart, at: Spot): At {
    if ('slot' in at) return at
    const start = this.plan?.start.kind === 'place' ? null : { epoch: 0, index: 0, count: 0 }
    const all = this.placed
    return this.parts.flatMap((p) => (p === part ? at : (all ? p.at : p.given) as GroupAt | null ?? (start && { group: p.group, ...start })) ?? [])
  }

  /** Its `SUB`s go: one a group it covers, each from its cursor's places in it. */
  begin(plan: LogPlan): void {
    if (this.done) return
    const routes = this.res.routes as Routes
    this.plan = plan
    if (plan.start.kind === 'time') this.after = plan.start.ms
    const [slot, start, end] = [this.key === null ? -1 : slotOfText(this.key), plan.start.kind, plan.end.kind]
    for (const g of slot < 0 ? routes.groups() : [routes.groupOf(slot)]) {
      // A cursor's place is its own. Any other start is placed by the `SNAP` that names it; `'earliest'`'s too, since
      // a cut made before the open may have taken the log's start. A group the cursor does not name starts at now.
      const p = new LogPart(this, g, slot, placeIn(plan.from, g), placeIn(plan.to, g))
      // Now, a start or an end there, is fixed only by the first `SNAP`: an end place that does not name the group is now.
      p.holds = start === 'back' || (start === 'place' && p.from === null) || (end === 'place' && p.to === null)
      this.parts.push(p)
      p.sub = this.subs.open(p, g)
    }
    this.logs.net.poke()
  }

  /** Whether each part's start is known: no entry is given before, so a loop's `cursor` has a place in every group (pick 9). */
  get placed(): boolean { return this.parts.length > 0 && this.parts.every((p) => p.given !== null) }

  /** A part's `SNAP` came: once the reader is open, the writes it held may go. */
  opened(p: LogPart): void {
    if (!p.open && (p.open = true) && p.holds) this.logs.net.poke()
    this.settle()
  }

  /** A part's `END end` came: once every part's has, no frame comes. */
  partEnded(part: LogPart): void {
    part.ended = true
    if (this.parts.every((p) => p.ended)) this.ending = true
    this.settle()
  }

  /** It fails: no more frames, and once the loop takes what waits, `next()` rejects with `e`. */
  fail(e: unknown): void {
    if (this.ending || this.done) return
    this.error = e
    this.stop()
    this.logs.net.poke()
    this.settle()
  }

  /** No more frames: its `SUB`s ended. */
  protected stop(): void {
    this.ending = true
    for (const p of this.parts) if (p.sub !== null && !p.sub.over) this.subs.close(p.sub, 'ended', true)
  }

  /** It is over. */
  protected over(): void {
    this.done = true
    this.#unlisten?.()
    this.logs.remove(this)
    this.logs.net.poke()
  }

  /** It ends when `signal` aborts or `until` closes, at once if either has (ends.ts, spec/READS.md pick 12). */
  listen(signal: Stop | null, until: Target | null): void {
    this.#unlisten = listen(signal, until, () => { this.end() })
  }

  // ---- What its reader does ----

  /** `p`'s `SUB` goes, or goes again: the place it reads on from, null for its start as given. */
  again(p: LogPart): Spot | null { return p.at }
  /** Whether `p`'s next `SUB` asks where now is. */
  nows(p: LogPart): boolean { return p.holds && p.now === null }
  /** A run's records are all given, its first's place and its last's in its slot, and its time. */
  ran(_first: Parts, _last: Parts, _time: number): void {}

  /** A record of its selection at or below its start, of a feed that begins before it. */
  abstract before(c: Change, v: Parts): void
  /** A record of its selection past its place: the entry it gives a loop, if any. */
  abstract gives(c: Change, v: Parts, time: number, reason: Reason | undefined): Entry | null
  /** Below a row (`deep`), the lens's value is that of its first `SNAP`'s row, or is the feed's to build. */
  abstract seed(row: { version: Parts, value: unknown } | null): void
  abstract push(x: Given | Free): void
  /** What came is looked at: a message's, a part's `SNAP` or `END`, or its failure. */
  abstract settle(): void
  /** It ends now (`disconnect()`, `break`, `signal`, `until`, the resource's close): its SUBs ended, what waits dropped. */
  abstract end(): void
}

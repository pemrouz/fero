// The `log` configuration's readers (spec/LOG.md, "The world"): each client's `changes()` readers
// on `orders`, drawn from a stream of their own, and `log-exact`, the monitor that holds each one's
// entries to the committed log (`past-reader.5`'s law, for `changes()`).
import { type Opened } from '../client/src/index.ts'
import { FeroError } from '../client/src/error.ts'
import { slotOfText } from '../client/src/codec/slot.ts'
import { readVersionText } from '../client/src/codec/version.ts'
import { type Draw } from './app.ts'
import { type GroupAt, type Place, type SlotAt } from '../client/src/codec/cursor.ts'
import { type WriteOp, placeOfCursor } from './history.ts'
import { type Fold, type PlaceLike, type Rec, withField } from './log.ts'
import { MonitorRed, groupOf } from './monitor.ts'
import { type Cut, PARTS } from './wasm.ts'

const FIELD = 'n'
/** The most readers a client holds open at once. */
const OPEN_MOST = 4

type Start = { kind: 'latest' | 'earliest' } | { kind: 'cursor' | 'version', text: string } | { kind: 'back', n: number } | { kind: 'time', ms: number }
type End = { kind: 'none' | 'latest' } | { kind: 'cursor' | 'version', text: string } | { kind: 'time', ms: number }
interface Got { slot: number, seq: number, row: string, value: unknown }
type Loop = { next(): Promise<IteratorResult<{ partition: string, version: string, time: number, value?: unknown }>> }
/** A reader's part in a group, as client/src/log.ts keeps it: its place read, now's place, and its last `SUB`'s first `SNAP`. */
interface Part {
  readonly group: number
  readonly now: SlotAt | GroupAt | null
  readonly at: SlotAt | GroupAt | null
  readonly first: { readonly at: { seq: number } | undefined }
}
type Reading = { readonly cursor: string, disconnect(): void, readonly parts?: readonly Part[] } & AsyncIterable<unknown>

/** One reader of the world's, across its opens again from its cursor: its lens, start, end and entries. */
export interface Read {
  readonly client: number
  readonly row: string | null
  readonly deep: boolean
  readonly start: Start
  readonly end: End
  /** The tick it was opened at. */
  readonly opened: number
  /** Each group's first `SNAP` place, at the first open. */
  readonly now: Map<number, Place>
  readonly got: Got[]
  cursor: string | null
  /** The cursor it was first opened again from. */
  resumed: string | null
  /** `open`, `done`, or the code it failed with. */
  state: string
  pausedTo: number
  window: number | string
  reader: Reading | null
  loop: Loop | null
  waiting: boolean
  /** The tick it ended at. */
  ended: number
  /** Each group's last `SUB`'s first `SNAP`, and whether one came before it: its `SUB` went again. */
  readonly firsts: Map<number, Part['first']>
  resent: boolean
  /** Below a row, now's sequence there as its start was placed: at the start's place, that `SNAP`'s row was its value. */
  placed: number | null
}

/** A part's place as a place of its own. */
const placeOf = (at: SlotAt | GroupAt): Place => ('slot' in at ? at : [at])

/** A cut of a group's log, the world's tick it was made at, and the first batch it kept, known at the seed's end. */
export interface Cutting extends Cut { readonly tick: number, readonly kept: number }

/** What a reader has at its open. */
const FRESH = (): Pick<Read, 'now' | 'got' | 'cursor' | 'resumed' | 'state' | 'reader' | 'loop' | 'waiting' | 'ended' | 'firsts' | 'resent' | 'placed'> =>
  ({ now: new Map(), got: [], cursor: null, resumed: null, state: 'open', reader: null, loop: null, waiting: false, ended: Infinity, firsts: new Map(), resent: false, placed: null })

/** A client's readers, drawn at its ticks. */
export class Readers {
  readonly reads: Read[] = []
  /** Client 0's: the tick its world cuts `orders`' log at, once, and the cuts made. */
  readonly cutAt: number
  cutOwed: boolean
  readonly cuts: Omit<Cutting, 'kept'>[] = []
  readonly #draw: Draw
  readonly #client: number
  readonly #handle: () => Opened | undefined
  readonly #cursors: string[] = []
  /** The last place inside a batch a reader of the whole resource stopped at, and the row of the record before it. */
  #inside: { readonly row: string, readonly text: string } | null = null
  readonly #versions = new Map<string, string[]>()
  readonly #times: number[] = []
  #tick = 0

  constructor(client: number, handle: () => Opened | undefined, draw: Draw) {
    this.#client = client
    this.#handle = handle
    this.#draw = draw
    this.cutAt = 200 + draw.below(1200)
    this.cutOwed = client === 0
  }

  /** Whether a reader waits for its next entry: the runner then lets the client's promises run. */
  started(): boolean { return this.reads.some((r) => r.waiting) }

  /** A client tick: a reader opened, paused, or closed and opened again, each drawn. */
  tick(tick: number, now: number, healing: boolean): void {
    this.#tick = tick
    const d = this.#draw
    const f = this.#handle()
    if (f === undefined) return
    const open = this.reads.filter((r) => r.state === 'open')
    if (!healing && open.length < OPEN_MOST && d.chance(40)) this.#open(f, now)
    for (const r of open) {
      this.#place(r)
      if (r.pausedTo <= tick && d.chance(30)) r.pausedTo = tick + 20 + d.below(280)
      else if (r.reader !== null && r.cursor !== null && d.chance(10)) {
        // Closed and opened again from its cursor: one reader to the monitor.
        r.reader.disconnect()
        r.waiting = false
        r.resumed ??= r.cursor
        this.#go(f, r, { kind: 'cursor', text: r.cursor }, r.end)
      }
      this.#pull(r)
    }
  }

  #open(f: Opened, now: number): void {
    const d = this.#draw
    const lens = d.below(3)
    const pick = <T>(xs: readonly T[]): T | undefined => xs.length === 0 ? undefined : xs[d.below(xs.length)]
    // Half the time a row read before, and half of such a row's starts at a version of it: a seed
    // opens some 7 readers, so left to the draws below one start in 30 was at a version.
    // Now and then a row from a whole's place inside a batch, just past the row's own record: what a place's count is for.
    const inside = lens !== 0 && this.#inside !== null && d.chance(300) ? this.#inside : null
    const row = lens === 0 ? null : inside?.row ?? (d.chance(500) ? pick([...this.#versions.keys()]) : undefined) ?? PARTS[d.below(PARTS.length)] as string
    const versions = row === null ? [] : this.#versions.get(row) ?? []
    const back = (): number => -(1 + d.below(8))
    const at = (): number => (pick(this.#times) ?? now) - 2 + d.below(5)
    // A cursor of the lens: a whole resource's anywhere, a row's on a row of its slot (`bad-cursor` else).
    const slot = row === null ? null : slotOfText(row)
    const c = pick(this.#cursors.filter((t) => { const p = placeOfCursor(t); return !('slot' in p) || p.slot === slot }))
    const v = pick(versions)
    let start: Start
    if (inside !== null) start = { kind: 'cursor', text: inside.text }
    else switch (v !== undefined && d.chance(500) ? 4 : d.below(row === null ? 4 : 6)) {
      case 0: start = { kind: 'earliest' }; break
      case 1: start = c === undefined ? { kind: 'latest' } : { kind: 'cursor', text: c }; break
      case 2: start = { kind: 'time', ms: d.chance(500) ? at() : now - d.below(3000) }; break
      case 4: start = v === undefined ? { kind: 'back', n: back() } : { kind: 'version', text: v }; break
      case 5: start = { kind: 'back', n: back() }; break
      default: start = { kind: 'latest' }
    }
    const e = d.below(8)
    const end: End = e === 0 ? { kind: 'latest' } : e < 4 ? { kind: 'none' } : e === 4 && c !== undefined ? { kind: 'cursor', text: c }
      : e === 5 && v !== undefined ? { kind: 'version', text: v } : e >= 6 ? { kind: 'time', ms: now + d.below(3000) } : { kind: 'none' }
    const window = d.chance(250) ? (['64KB', '256KB', '1MB'][d.below(3)] as string) : d.below((65536 >> d.below(17)) + 1)
    const r: Read = { client: this.#client, row, deep: lens === 2, start, end, opened: this.#tick, pausedTo: 0, window, ...FRESH() }
    this.reads.push(r)
    this.#go(f, r, start, end)
  }

  /** A reader made from `start` to `end` at `r`'s lens; its window set before its `SUB` goes. */
  #go(f: Opened, r: Read, start: Start, end: End): void {
    const pos = (p: Start | End): unknown => 'text' in p ? p.text : 'ms' in p ? new Date(p.ms) : 'n' in p ? p.n : p.kind
    const opts: Record<string, unknown> = { from: pos(start) }
    if (end.kind !== 'none') opts.to = pos(end)
    if (typeof r.window === 'string') opts.credit = r.window
    const root = f.data as unknown as Record<string, Record<string, unknown>> & { changes(o: unknown): Reading }
    const at = (r.row === null ? root : r.deep ? (root[r.row] as Record<string, unknown>)[FIELD] : root[r.row]) as { changes(o: unknown): Reading }
    try {
      r.reader = at.changes(opts)
    } catch (e) {
      this.#end(r, e)
      return
    }
    // Under the API's floor of 64 KB (V5-102): the world's own reach, before the drain sends the SUB.
    if (typeof r.window === 'number') (r.reader as unknown as { credit: number }).credit = r.window
    r.loop = r.reader[Symbol.asyncIterator]() as unknown as Loop
  }

  /** Its next entry asked for, unless it is paused or one is asked; each entry taken asks the next. */
  #pull(r: Read): void {
    const loop = r.loop
    if (loop === null || r.waiting || r.state !== 'open' || r.pausedTo > this.#tick) return
    r.waiting = true
    loop.next().then((x) => {
      // An entry given just before the reader was closed and opened again is read: the cursor it opened from is past it.
      const left = r.loop !== loop
      if (left && x.done === true) return
      if (!left) r.waiting = false
      if (x.done === true) {
        this.#place(r)
        r.state = 'done'
        r.ended = this.#tick
        return
      }
      const e = x.value
      const got = { slot: slotOfText(e.partition), seq: readVersionText(e.version).seq, row: e.partition, value: e.value }
      r.got.push(got)
      const vs = this.#versions.get(e.partition)
      if (vs === undefined) this.#versions.set(e.partition, [e.version])
      else if (vs.length < 16) vs.push(e.version)
      if (this.#times.length < 64) this.#times.push(e.time)
      if (left) return
      this.#place(r)
      // `log-exact`: an entry comes with a cursor to save.
      if (r.cursor === null) return this.#end(r, 'at an entry with no cursor')
      // Now and then it stops at an entry till the next tick, where it may be opened again: inside a batch too.
      if (!this.#draw.chance(50)) return this.#pull(r)
      const at = r.row !== null || r.cursor === null ? [] : placeOfCursor(r.cursor)
      if (r.cursor !== null && !('slot' in at) && at.some((g) => g.count > 0)) this.#inside = { row: e.partition, text: r.cursor }
    }, (e: unknown) => {
      if (r.loop !== loop) return
      r.waiting = false
      this.#place(r)
      this.#end(r, e)
      // One that ends `expired` is read again from the earliest place the log keeps.
      const f = this.#handle()
      const earliest = e instanceof FeroError ? (e as unknown as { earliest?: string }).earliest : undefined
      if (r.state === 'expired' && f !== undefined && earliest !== undefined) {
        const again: Read = { ...r, start: { kind: 'cursor', text: earliest }, opened: this.#tick, ...FRESH() }
        this.reads.push(again)
        this.#go(f, again, again.start, again.end)
      }
    })
  }

  #end(r: Read, e: unknown): void {
    r.state = e instanceof FeroError ? e.code : String(e)
    r.ended = this.#tick
  }

  /** Its cursor and its groups' first places, once known, and whether a `SUB` of its own went again. */
  #place(r: Read): void {
    const reader = r.reader
    if (reader === null) return
    try {
      r.cursor = reader.cursor
      if (this.#cursors.length < 32) this.#cursors.push(r.cursor)
    } catch { /* not placed yet */ }
    for (const p of reader.parts ?? []) {
      if (p.first.at !== undefined) {
        const was = r.firsts.get(p.group)
        r.resent ||= was !== undefined && was !== p.first
        r.firsts.set(p.group, p.first)
      }
      if (r.deep && p.at !== null) r.placed ??= p.first.at?.seq ?? 0
      if (p.now === null || r.now.has(p.group)) continue
      r.now.set(p.group, placeOf(p.now))
    }
  }

  /**
   * Whether a reader still open and not paused is below its first SNAP's place in a group of its lens.
   */
  behind(fold: Fold): boolean {
    return this.reads.some((r) => {
      if (r.state !== 'open' || r.reader === null || this.paused(r)) return false
      const at = r.cursor === null ? null : fold.placed(placeOfCursor(r.cursor))
      const slot = r.row === null ? null : slotOfText(r.row)
      return [...r.now].some(([g, now]) => slotsOf(fold, g, slot).some((sl) => (at?.get(sl)?.seq ?? 0) < (fold.placed(now).get(sl)?.seq ?? 0)))
    })
  }

  /** At the seed's end: each reader's last cursor. */
  last(): void { for (const r of this.reads) this.#place(r) }

  /** Whether a reader is in a pause at the last tick. */
  paused(r: Read): boolean { return r.pausedTo > this.#tick }
}

/** Whether two values read the same. */
const same = (a: unknown, b: unknown): boolean => JSON.stringify(a) === JSON.stringify(b)

/** The slots a reader of `slot`, or of every row, reads in group `g`: those with a record. */
const slotsOf = (fold: Fold, g: number, slot: number | null): number[] => [...fold.bySlot].filter(([sl, list]) => list[0]?.group === g && (slot === null || sl === slot)).map(([sl]) => sl)

/** The first entry of group `g`'s log past a whole resource's place, or null where it is none, or names no such group. */
const nextOf = (at: Place | null, g: number): number | null => {
  const e = at === null || 'slot' in at ? undefined : at.find((x) => x.group === g)
  return e === undefined ? null : e.index + (e.count === 0 ? 1 : 0)
}

/** A record's place in the lens: whether it gives an entry, so a count back counts its commit, and the entry's value. */
interface OnLens { rec: Rec, gives: boolean, value: unknown }

/** A group's records on `r`'s lens, in log order, folded as world/log.ts folds them. */
const onLens = (r: Read, records: readonly Rec[]): OnLens[] => {
  const out: OnLens[] = []
  let row: unknown
  for (const rec of records) {
    if (rec.kind !== 'change' || (r.row !== null && rec.row !== r.row)) continue
    if (!r.deep) {
      out.push({ rec, gives: true, value: rec.path.length === 0 ? rec.value : undefined })
      continue
    }
    const lensOf = (v: unknown): unknown => typeof v === 'object' && v !== null ? (v as Record<string, unknown>)[FIELD] : undefined
    const was = lensOf(row)
    row = rec.path.length === 0 ? rec.value : withField(row, rec.path, rec.value)
    const now = lensOf(row)
    // `log-reader.7`: an entry at the lens always; from above, an object, or a value not the one before. A count back
    // counts the commits that give one (`.8`, LOG.md pick 6).
    const at = rec.path.length === 1 && rec.path[0] === FIELD
    if (rec.path.length > 0 && !at) continue
    const object = typeof now === 'object' && now !== null
    out.push({ rec, gives: at || object || !same(was, now), value: now })
  }
  return out
}

/** `log-exact` over the seed's readers (spec/LOG.md, "The world"), whose client made `writes`: red at the first that fails. */
export const logExact = (reads: readonly Read[], fold: Fold, cuts: readonly Cutting[], writes: readonly WriteOp[], paused: (r: Read) => boolean): void => {
  for (const [k, r] of reads.entries()) {
    const red = check(r, fold, cuts, paused(r)) ?? stale(r, fold, writes)
    if (red !== null) throw new MonitorRed('log-exact', r.client, null, `reader ${k} (${r.row ?? 'root'}${r.deep ? `.${FIELD}` : ''} from ${JSON.stringify(r.start)} to ${JSON.stringify(r.end)}, window ${r.window}): ${red}`)
  }
}

/** Whether a cursor names group `g`. */
const names = (text: string, g: number): boolean => { const at = placeOfCursor(text); return 'slot' in at ? groupOf(at.slot) === g : at.some((x) => x.group === g) }

/** Now as its reader has it in group `g`, which ends one at now: one closed and opened again from its cursor ends at a later now than its first. */
const nowOf = (r: Read, g: number): Place | undefined => { const p = r.reader?.parts?.find((x) => x.group === g); return p?.now ? placeOf(p.now) : undefined }

/** Now's floor (LOG.md pick 9): where it starts or ends at now in a group, that place holds each write there its client was told `done` before it opened. */
const stale = (r: Read, fold: Fold, writes: readonly WriteOp[]): string | null => {
  const isNow = (p: Start | End, g: number): boolean => p.kind === 'latest' || p.kind === 'back' || (p.kind === 'cursor' && !names(p.text, g))
  for (const [g, first] of r.now) {
    const place = isNow(r.start, g) ? first : isNow(r.end, g) ? nowOf(r, g) : undefined
    if (place === undefined) continue
    const now = fold.placed(place)
    for (const w of writes) {
      if (w.answer?.done !== true || (w.answered as number) >= r.opened || groupOf(w.slot) !== g || (r.row !== null && w.slot !== slotOfText(r.row))) continue
      const had = now.get(w.slot)?.seq ?? 0
      if (had < w.answer.version.seq) return `group ${g}: opened at tick ${r.opened} with now at slot ${w.slot} sequence ${had}, and its client was told ${w.answer.version.seq} at ${w.answered}`
    }
  }
  return null
}

/** `check` in one group's log, its reader from the cut's places or not: red, or null. */
const inGroup = (r: Read, fold: Fold, log: Fold['logs'][number], slots: ReadonlySet<number>, cuts: readonly Cutting[], cut: Cutting | undefined, fromCut: boolean, paused: boolean, f: Flags): string | null => {
  const cursor: PlaceLike | null = r.cursor === null ? null : fold.placed(placeOfCursor(r.cursor))
  const slot = r.row === null ? null : slotOfText(r.row)
  const all = log.records
  const pastCut = (x: Rec): boolean => x.seq > (cut?.at.get(x.slot) ?? 0)
  // Past the cut below a row, folded from none, but from its first `SNAP`'s row where now was the cut's place (LOG.md pick 2).
  const lens = onLens(r, fromCut && (r.placed ?? 0) > (cut?.at.get(slot ?? -1) ?? 0) ? all.filter(pastCut) : all)
  const nowAt = r.now.get(log.group)
  const now = nowAt === undefined ? undefined : fold.placed(nowAt)
  const atOrBelow = (place: (s: number) => number | undefined) => (x: Rec): boolean => x.seq <= (place(x.slot) ?? 0)
  const nowSeq = (s: number): number | undefined => now?.get(s)?.seq
  // The start: a record test, or the first batch it reads from.
  let from: (x: Rec) => boolean
  let first = 0
  const s = r.start
  const startAt = s.kind === 'cursor' ? placeOfCursor(s.text) : null
  const after = s.kind === 'time' ? all.find((x) => x.time > s.ms) : undefined
  if (s.kind === 'latest' || s.kind === 'cursor') {
    // A cursor that does not name the group starts it at now, as an empty cursor joins (client/DESIGN.md).
    const c = startAt === null ? null : fold.placed(startAt)
    const latest = c === null || startAt === null || ('slot' in startAt ? groupOf(startAt.slot) !== log.group : !startAt.some((x) => x.group === log.group))
    if (latest && now === undefined) { if (r.got.some((g) => slots.has(g.slot))) return `entries of group ${log.group} before its first SNAP's place is known`; return null }
    from = (x) => x.seq > ((latest ? nowSeq(x.slot) : c.get(x.slot)?.seq) ?? 0)
  } else {
    if (s.kind === 'version') {
      const v = readVersionText(s.text)
      const holds = all.find((x) => x.slot === slot && x.seq === v.seq)
      if (holds === undefined) return `no record holds its start's version ${s.text}`
      first = holds.batch
    } else if (s.kind === 'time') {
      first = after?.batch ?? Infinity
    } else if (s.kind === 'back') {
      if (now === undefined) return null
      const reached = [...new Set(lens.filter((x) => x.gives && atOrBelow(nowSeq)(x.rec)).map((x) => x.rec.batch))]
      first = reached.length >= -s.n ? reached[reached.length + s.n] as number : 0
    }
    const b = first
    // Opened again from a cursor at now, before its time's first batch came, it reads on from there whatever the stamps.
    const on = s.kind === 'time' && r.resumed !== null ? fold.placed(placeOfCursor(r.resumed)) : null
    from = fromCut ? pastCut : (x) => x.batch >= b || (on !== null && x.seq > (on.get(x.slot)?.seq ?? 0))
  }
  // Below a row, from a place before now, the feed begins at the last record of the row before the start that
  // gives the lens's whole value (LOG.md pick 6), at or below a cursor's place: where the reader starts for a cut.
  const placed = startAt === null ? undefined : fold.placed(startAt).get(slot ?? -1)?.seq
  // A whole resource's place on a row is walked back to wherever it is.
  const next = nextOf(startAt, log.group)
  const walks = r.deep && (s.kind === 'back' || s.kind === 'version' || s.kind === 'time' || next !== null || (placed !== undefined && placed < (nowSeq(slot ?? -1) ?? 0)))
  const upTo = (x: Rec): boolean => placed !== undefined ? x.seq <= placed : x.batch < first
  const wholeAt = (below: (x: Rec) => boolean): number => all.filter((x) => x.row === r.row && x.kind === 'change' && below(x) && (x.path.length === 0 || (x.path.length === 1 && x.path[0] === FIELD))).at(-1)?.seq ?? 0
  const whole = walks ? wholeAt(upTo) : Infinity
  // Where it may end `expired` (LOG.md, "The world"; V5-105): after a cut, by what the cut took of the slots it reads.
  const part = r.reader?.parts?.find((p) => p.group === log.group)
  for (const c of cuts.filter((x) => x.group === log.group && x.tick <= r.ended)) {
    // A time: `flow` cannot tell whether the cut took a batch stamped after it, where the first kept is.
    const late = s.kind === 'time' && (log.times[Math.min(c.kept, log.times.length - 1)] ?? 0) > s.ms
    // The place it had read, once it had one: a batch of a slot it reads, past it, went with the cut; on the root, the entry after it.
    const readTo = part === undefined || part.at === null ? null : placeOf(part.at)
    const had = readTo === null ? null : fold.placed(readTo)
    f.expirable ||= had !== null && all.some((x) => (slot === null || x.slot === slot) && x.batch < c.kept && x.seq > (had.get(x.slot)?.seq ?? 0))
    f.expirable ||= (nextOf(readTo, log.group) ?? Infinity) <= c.index
    // A whole resource's place, its next entry gone: on a row, where the cut names its slot.
    f.expirable ||= next !== null && next <= c.index && (slot === null || c.at.has(slot))
    for (const [cs, cq] of c.at) {
      if (slot !== null && cs !== slot) continue
      // Its start, or below a row the whole value its feed begins at.
      const firstHere = all.find((x) => x.slot === cs && from(x))
      const start = (firstHere?.seq ?? Infinity) - 1
      // Below a row, sent again from the place it had read, before a later now: the walk's whole value.
      const read = had?.get(cs)?.seq ?? 0
      const walked = r.deep && r.resent && read < (part?.first.at?.seq ?? 0) ? wholeAt((x) => x.seq <= read) : Infinity
      f.expirable ||= late || start < cq || whole <= cq
      f.walked ||= walked <= cq
    }
  }
  // The end: the first batch it reads that is past it (`flow`'s `past_end`).
  const e = r.end
  const endAt = e.kind === 'cursor' ? placeOfCursor(e.text) : null
  // One that does not name the group, or is no place of the row's, ends at now, as the client sends it.
  const named = endAt !== null && ('slot' in endAt ? endAt.slot === slot : endAt.some((x) => x.group === log.group))
  const endPlace = named ? endAt : e.kind === 'none' ? null : nowOf(r, log.group) ?? null
  const endNext = nextOf(endPlace, log.group)
  const pastEnd = (batch: readonly Rec[]): boolean => {
    if (e.kind === 'time') return (batch[0]?.time ?? 0) > e.ms
    if (e.kind === 'version') {
      const q = readVersionText(e.text).seq
      const of = batch.filter((x) => x.slot === slot)
      return of.length > 0 && of.every((x) => x.seq > q)
    }
    if (endPlace === null) return false
    // Before the first entry past a whole's place, one read in part among them; before a row's first change past its slot's.
    if (endNext !== null) return (batch[0]?.index ?? 0) >= endNext
    const q = fold.placed(endPlace).get(slot ?? -1)?.seq
    return batch.some((x) => x.kind === 'change' && x.slot === slot && q !== undefined && x.seq > q)
  }
  let endBatch = Infinity
  const firstRead = all.find(from)?.batch ?? Infinity
  if (e.kind !== 'none') {
    const batches = new Map<number, Rec[]>()
    for (const x of all) if (x.batch >= firstRead) batches.set(x.batch, [...batches.get(x.batch) ?? [], x])
    for (const [b, batch] of batches) if (pastEnd(batch)) { endBatch = b; break }
  }
  // A reader whose cursor was never known, as one that ends before each group is placed, read a prefix of them.
  const got = r.got.filter((g) => slots.has(g.slot))
  const wanted = lens.filter((x) => x.gives && from(x.rec) && x.rec.batch < endBatch)
  const want = cursor === null ? wanted.slice(0, got.length) : wanted.filter((x) => x.rec.seq <= (cursor.get(x.rec.slot)?.seq ?? 0))
  for (let k = 0; k < Math.max(want.length, got.length); k++) {
    const w = want[k]
    const g = got[k]
    if (w === undefined) return `group ${log.group}: entry ${k}, slot ${g?.slot} sequence ${g?.seq}, past what the log holds from its start to its end and its cursor (${want.length} records)`
    if (g === undefined) return `group ${log.group}: ${got.length} entries, where the log holds ${want.length}: the first missed is slot ${w.rec.slot} sequence ${w.rec.seq} (row ${w.rec.row})`
    if (g.slot !== w.rec.slot || g.seq !== w.rec.seq) return `group ${log.group}: entry ${k} is slot ${g.slot} sequence ${g.seq}, where the log has slot ${w.rec.slot} sequence ${w.rec.seq} (row ${w.rec.row})`
    if (!same(g.value, w.value)) return `group ${log.group}: entry ${k} (slot ${g.slot} sequence ${g.seq}) gave ${JSON.stringify(g.value)}, the plain fold ${JSON.stringify(w.value)}`
  }
  // One still open has read up to the place it opened at, unless it is paused.
  if (r.state === 'open' && !paused && now !== undefined && endBatch === Infinity) {
    for (const ns of slotsOf(fold, log.group, slot)) {
      const nq = nowSeq(ns) ?? 0
      if ((cursor?.get(ns)?.seq ?? 0) < nq) return `group ${log.group}: still open at the seed's end, its cursor at slot ${ns} sequence ${cursor?.get(ns)?.seq ?? 0}, below its first SNAP's ${nq}`
    }
  }
  return null
}

/** What a group's check found that the reader's end is judged by: whether it may end `expired`, below a row by the walk of a `SUB` sent again too. */
interface Flags { expirable: boolean, walked: boolean }

const check = (r: Read, fold: Fold, cuts: readonly Cutting[], paused: boolean): string | null => {
  if (r.state !== 'open' && r.state !== 'done' && r.state !== 'expired') return `it ended ${r.state}`
  const slot = r.row === null ? null : slotOfText(r.row)
  const f: Flags = { expirable: false, walked: false }
  for (const log of fold.logs) {
    const slots = new Set(log.records.map((x) => x.slot))
    if (slot !== null && !slots.has(slot)) {
      if (r.got.length > 0 && !fold.logs.some((l) => l.records.some((x) => x.slot === slot))) return `an entry of slot ${slot}, which no record holds`
      continue
    }
    // From `'earliest'` the reader reads all that the log keeps (LOG.md pick 6): past the cut's place in each slot where
    // it read the log once cut, folded from there below a row, or from the log's first batch where it read it before
    // the cut or the ring still held it (a cut takes the log's entries, not the ring's). One opened after the cut is
    // `expired` only by the walk of a `SUB` sent again (V5-105 item 7); one opened before it may be, as before.
    const cut = cuts.filter((c) => c.group === log.group).at(-1)
    const reads = r.start.kind === 'earliest' && cut !== undefined ? [false, true] : [false]
    const late = r.start.kind === 'earliest' && cut !== undefined && r.opened > cut.tick
    const reds: string[] = []
    for (const fromCut of reads) {
      const g: Flags = { expirable: false, walked: false }
      const red = inGroup(r, fold, log, slots, cuts, cut, fromCut, paused, g)
      if (red !== null) { reds.push(red); continue }
      f.expirable ||= g.walked || (g.expirable && !late)
      break
    }
    if (reds.length === reads.length) return reds.join('; from the cut: ')
  }
  if (r.state === 'expired' && !f.expirable) return `it ended expired at tick ${r.ended}, where no cut of the log took what it read or looked for`
  return null
}

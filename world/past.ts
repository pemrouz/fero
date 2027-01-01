// The pasts of `past` (spec/PAST.md 3, its frame): each client asks what a row, a room or a field was
// and keeps all that the value gives. At the seed's end `past-exact` works each one out again from
// the plain fold of the log, batch by batch, and holds the two to each other.
import type { Commit as Told } from '../client/src/fold.ts'
import type { Past } from '../client/src/past.ts'
import { slotOfText } from '../client/src/codec/slot.ts'
import { readVersionText } from '../client/src/codec/version.ts'
import type { App, Draw } from './app.ts'
import { placeOfCursor } from './history.ts'
import { JUDGED, type JudgeCounts, type Judges } from './judge.ts'
import { type Fold, type Rec } from './log.ts'
import { MonitorRed, same } from './monitor.ts'
import { HALLS, KEYS, ROOMS, type Rooms, given, text } from './rooms.ts'
import { PARTS } from './wasm.ts'

/** The most pasts a client has out at once, and the versions and cursors of a partition it remembers. */
const OUT_MOST = 3, KNOWN_MOST = 32
/** More steps back than any log here has commits. */
const STEPS_MOST = 1000

/** A position as it was drawn. A version and a cursor are text. */
type At = { readonly is: 'latest' | 'earliest' } | { readonly is: 'back', readonly n: number } | { readonly is: 'time', readonly ms: number } | { readonly is: 'version' | 'cursor', readonly text: string }
const FROM = ['latest', 'earliest', 'back', 'time', 'version', 'cursor'] as const
const TO = ['latest', 'time', 'version', 'cursor'] as const

/** One commit of a walk, as plain values. */
interface Step { readonly value: unknown, readonly version: string, readonly cursor: string, readonly time: number, readonly recs: number, readonly diff: readonly { readonly key: string, readonly row: unknown, readonly prev: unknown }[] }
/** A value of it: what was there, the commit that made it, and its place. */
interface Value { readonly value: unknown, readonly version: string | undefined, readonly cursor: string }

/** One past: what it was asked, and what it gave. */
export interface Asked {
  readonly process: number
  readonly resource: string
  /** The partition, and its row where it is a room's. */
  readonly part: string
  readonly row: string | null
  readonly path: readonly string[]
  readonly from: At
  readonly to: At | null
  /** The last version the client had been told in the partition, or shown there by a link, as it asked. */
  readonly floor: number
  got: { readonly at: Value, readonly walk: readonly Step[], readonly back: readonly Value[], readonly past: boolean } | null
}

const seqOf = (at: At): number => ('text' in at ? readVersionText(at.text).seq : 0)
const inGroups = (resource: string): boolean => resource !== 'orders'
const isRoom = (a: Asked): boolean => inGroups(a.resource) && a.row === null
const say = (at: At | null): string => (at === null ? 'nowhere' : at.is === 'back' ? String(-at.n) : at.is === 'time' ? `time ${at.ms}` : 'text' in at ? `${at.is} ${at.text}` : at.is)

/** The value as plain rows, read while the past holds it. */
const valueOf = (a: Asked, p: Past): Value => ({ value: given(p.value, isRoom(a) ? 1 : 0), version: p.version, cursor: p.cursor })

/** A client's pasts, drawn at its ticks. */
export class Pasts {
  readonly asked: Asked[] = []
  readonly #app: App
  readonly #process: number
  readonly #draw: Draw
  readonly #judges: Judges
  readonly #rooms: Rooms
  #out = 0
  /** The version of each room it was last told, as it last looked. */
  readonly #heard = new Map<string, string | undefined>()
  readonly #known = new Map<string, { readonly version: string, readonly cursor: string }[]>()

  constructor(app: App, process: number, draw: Draw, judges: Judges, rooms: Rooms) {
    this.#app = app
    this.#process = process
    this.#draw = draw
    this.#judges = judges
    this.#rooms = rooms
  }

  /** Whether an answer may have left a reaction to run: the runner then lets the client's promises run. */
  started(): boolean { return this.#out > 0 }

  /** What the heal still waits for, or null. */
  unsettled(): string | null { return this.#out === 0 ? null : `${this.#out} pasts not answered` }

  /** A client tick before the heal, at the world's time `now`. */
  tick(now: number): void {
    const d = this.#draw
    // A room just told a write of its own, which the server asked may not hold yet.
    const news = JUDGED.find((part) => this.#judges.last(part) !== this.#heard.get(part))
    if (news !== undefined) this.#heard.set(news, this.#judges.last(news))
    const soon = news !== undefined && d.chance(300)
    if (!(soon || d.chance(60)) || this.#out >= OUT_MOST) return
    const pick = <T>(xs: readonly T[]): T => xs[d.below(xs.length)] as T
    const resource = soon ? ROOMS : pick<string>(['orders', ROOMS, ROOMS, HALLS])
    const level = inGroups(resource) ? d.below(3) : 1
    const part = soon ? news : pick(inGroups(resource) ? JUDGED : PARTS)
    const row = inGroups(resource) && level > 0 ? pick(KEYS) : null
    const path = level < 2 ? [] : pick(resource === HALLS ? [['v'], ['saw']] : [['n'], ['t'], ['list'], ['in'], ['in', 'n']])
    const told = resource === ROOMS ? this.#judges.last(part) : undefined
    const known = this.#known.get(`${resource} ${part}`) ?? []
    const at = <K extends At['is']>(is: K): At => {
      switch (is) {
        case 'back': return { is, n: 1 + d.below(6) } as At
        case 'time': return { is, ms: now - d.below(4000) + 200 } as At
        case 'version': {
          const v = told !== undefined && d.chance(250) ? told : known.length === 0 ? told : pick(known).version
          return v === undefined ? { is: 'latest' } : { is, text: v } as At
        }
        case 'cursor': return known.length === 0 ? { is: 'latest' } : { is, text: pick(known).cursor } as At
        default: return { is } as At
      }
    }
    const from = at(pick(FROM)), to = d.chance(500) ? null : at(pick(TO))
    const data = this.#app.handleOf(resource)?.data as Record<string, any> | undefined
    if (data === undefined) return
    const a: Asked = { process: this.#process, resource, part, row, path, from, to, floor: Math.max(told === undefined ? 0 : readVersionText(told).seq, this.#rooms.shown(resource, part)), got: null }
    const lens = [...(row === null ? [] : [row]), ...path].reduce((l, k) => l[k], data[part])
    const pos = (x: At): unknown => (x.is === 'back' ? -x.n : x.is === 'time' ? new Date(x.ms) : 'text' in x ? x.text : x.is)
    this.asked.push(a)
    this.#out++
    lens.past(pos(from), to === null ? undefined : { to: pos(to) }).then((p: Past) => {
      this.#out--
      this.#take(a, p)
    }, (e: unknown) => {
      this.#out--
      this.#app.fault ??= `monitor: past-exact: client ${this.#process}: ${nameOf(a)} was refused: ${String(e)}`
    })
  }

  #take(a: Asked, p: Past): void {
    const walk = [...p].map(([value, c]: readonly [unknown, Told]): Step => ({
      value: given(value, isRoom(a) ? 1 : 0), version: c.version as string, cursor: c.cursor, time: c.time as number, recs: c.recs().length,
      diff: c.diff.map((e) => ({ key: e.key, row: e.row, prev: e.prev })),
    }))
    const back: Value[] = []
    for (let q = p.step(-1); q !== undefined && back.length < STEPS_MOST; q = p.step(-1 - back.length)) back.push(valueOf(a, q))
    a.got = { at: valueOf(a, p), walk, back, past: p.step(walk.length + 1) !== undefined }
    const key = `${a.resource} ${a.part}`, known = this.#known.get(key) ?? []
    this.#known.set(key, known)
    for (const { version, cursor } of walk) {
      if (known.length < KNOWN_MOST) known.push({ version, cursor })
      else known[this.#draw.below(KNOWN_MOST)] = { version, cursor }
    }
  }
}

const nameOf = (a: Asked): string => `a past of ${[a.resource, a.part, ...(a.row === null ? [] : [a.row]), ...a.path].join('.')} from ${say(a.from)} to ${say(a.to)}`

// ---- `past-exact` ----

/** The records of one batch in a partition's slot. */
interface Batch { readonly recs: readonly Rec[], readonly last: number, readonly time: number }

/** A lens on the log: its partition's batches, those of them that gave it a change, and its value after the first `n`. */
class Plain {
  readonly batches: Batch[] = []
  /** The batches that hold a change of its rows, that gave it a change, and that set or removed its row whole. */
  readonly touched: number[] = []
  readonly gave: number[] = []
  readonly whole: number[] = []
  readonly #fold: Fold
  readonly #a: Asked

  constructor(fold: Fold, a: Asked) {
    this.#fold = fold
    this.#a = a
    const by = new Map<number, Rec[]>()
    for (const r of fold.bySlot.get(slotOfText(a.part)) ?? []) by.set(r.batch, [...by.get(r.batch) ?? [], r])
    for (const recs of by.values()) this.batches.push({ recs, last: (recs.at(-1) as Rec).seq, time: (recs[0] as Rec).time })
    for (const [k, { recs }] of this.batches.entries()) {
      const mine = recs.filter((r) => this.holds(r))
      if (mine.length > 0) this.touched.push(k)
      if (mine.some((r) => this.#gives(r))) this.gave.push(k)
      if (mine.some((r) => r.path.length === 0)) this.whole.push(k)
    }
  }

  get #name(): string { return this.#a.row === null ? this.#a.part : `${this.#a.part}/${this.#a.row}` }
  /** Whether a record is a change of a row of the lens. */
  holds(r: Rec): boolean { return r.kind === 'change' && (isRoom(this.#a) ? r.rows[0] === this.#a.part : r.row === this.#name) }

  #at(row: string, seq: number): unknown { return this.#fold.rowAt(row, { epoch: 0, seq })?.value }
  #field(v: unknown): unknown { return this.#a.path.reduce<unknown>((x, k) => (typeof x === 'object' && x !== null ? (x as Record<string, unknown>)[k] : undefined), v) }

  /** Whether `changes()` gives the lens an entry of this record: of a row or a room each; of a field one at it always, one below it if it did something, one from above if it is an object there or another value (`log-reader.7`). */
  #gives(r: Rec): boolean {
    const { path } = this.#a, n = Math.min(path.length, r.path.length)
    if (path.length === 0) return true
    if (r.path.slice(0, n).some((k, i) => k !== path[i])) return false
    if (r.path.length === path.length) return true
    const was = this.#field(this.#at(r.row as string, r.seq - 1)), now = this.#field(this.#at(r.row as string, r.seq))
    return r.path.length > path.length ? was !== now : (typeof now === 'object' && now !== null) || !same(was, now)
  }

  /** The place after the first `n` batches. */
  place(n: number): number { return this.batches[n - 1]?.last ?? 0 }
  /** A row after the first `n`. */
  row(name: string, n: number): unknown { return this.#at(name, this.place(n)) }
  /** The lens's value after the first `n`. */
  value(n: number): unknown {
    if (!isRoom(this.#a)) return this.#field(this.row(this.#name, n))
    const rows = [...this.#fold.rows.keys()].filter((k) => k.startsWith(`${this.#a.part}/`)).map((k) => [k.slice(this.#a.part.length + 1), this.row(k, n)] as const).filter(([, v]) => v !== undefined)
    return rows.length === 0 ? undefined : new Map(rows)
  }

  /** How many batches lie before a position, where the first `now` are all there is; -1 if the position is none of theirs yet. */
  before(at: At, now: number): number {
    switch (at.is) {
      case 'latest': return now
      case 'earliest': return 0
      case 'back': return this.gave.filter((k) => k < now).at(-at.n) ?? 0
      case 'time': return Math.min(now, this.batches.filter((b) => b.time <= at.ms).length)
      case 'version': {
        const seq = seqOf(at), k = this.batches.findIndex((b) => b.last >= seq)
        return seq === 0 ? 0 : k < now ? k : -1
      }
      default: {
        const p = placeOfCursor(at.text)
        if (!('slot' in p)) throw new Error('a past\'s cursor is a row\'s place')
        const k = this.batches.filter((b) => b.last <= p.at.seq).length
        return k <= now ? k : -1
      }
    }
  }

  /** What is wrong with what a past gave, were the first `now` batches all there is, or null. */
  red(now: number): string | null {
    const a = this.#a, got = a.got as NonNullable<Asked['got']>
    // A version names its commit, and the one before any write the log's start.
    const on = (p: At): number => (p.is === 'version' && seqOf(p) > 0 ? 1 : 0)
    const start = this.before(a.from, now), one = on(a.from)
    const to = a.to === null ? 0 : this.before(a.to, now) + on(a.to)
    if (start < 0 || to < 0) return 'a place this now does not hold'
    const asked = start + one, end = Math.max(asked, to)
    const version = (k: number | undefined): number | undefined => (k === undefined ? undefined : this.batches[k]?.recs.filter((r) => this.holds(r)).at(-1)?.seq)
    const wrong = (what: string, v: { readonly value: unknown, readonly version: string | undefined, readonly cursor: string }, n: number, made: number | undefined, place: number): string | null => {
      if (text(v.value) !== text(this.value(n))) return `${what} is ${text(v.value)}, where the log has ${text(this.value(n))}`
      const seq = v.version === undefined ? undefined : readVersionText(v.version).seq
      if (seq !== version(made)) return `${what} is of version ${seq ?? 'none'}, where the log has ${version(made) ?? 'none'}`
      const p = placeOfCursor(v.cursor)
      return 'slot' in p && p.at.seq === place ? null : `${what} has its cursor at ${v.cursor}, where the log has sequence ${place}`
    }
    // The walk.
    const walk = this.gave.filter((k) => k >= start && k < end)
    if (walk.length !== got.walk.length) return `it walks ${got.walk.length} commits, where the log has ${walk.length}`
    for (const [i, k] of walk.entries()) {
      const s = got.walk[i] as Step, { recs, last, time } = this.batches[k] as Batch
      const red = wrong(`commit ${i + 1} of its walk`, s, k + 1, k, last)
      if (red !== null) return red
      const mine = recs.filter((r) => this.holds(r)), rows = new Map(mine.map((r) => [r.rows.at(-1) as string, r.row as string]))
      if (s.time !== time || s.recs !== mine.length) return `commit ${i + 1} of its walk holds ${s.recs} records of time ${s.time}, where the log has ${mine.length} of ${time}`
      for (const [key, row] of rows) {
        const e = s.diff.find((x) => x.key === key), prev = this.row(row, k), now = this.row(row, k + 1)
        if (e === undefined ? !same(prev, now) : !same(e.prev, prev) || !same(e.row, now)) return `commit ${i + 1} of its walk did ${text(e?.prev)} to ${text(e?.row)} on ${key}, where the log did ${text(prev)} to ${text(now)}`
      }
      if (s.diff.some((e) => !rows.has(e.key))) return `commit ${i + 1} of its walk changed a row the log's did not`
    }
    if (got.past) return 'it steps on past its end'
    // The steps back: to the log's start for a room, and else to the commit that set or removed the row
    // whole, whose own change is not known.
    const whole = isRoom(a) ? 0 : this.whole.filter((k) => k < start).at(-1) ?? 0
    const opens = isRoom(a) ? undefined : this.touched.find((k) => k >= whole && k < start)
    const back = this.touched.filter((k) => k >= whole && k < asked && (k === opens || this.gave.includes(k))).reverse()
    const red = wrong('its value', got.at, asked, back[0], this.place(asked))
    if (red !== null) return red
    const steps = back.length - (opens === undefined ? 0 : 1)
    if (got.back.length !== steps) return `it steps back ${got.back.length} times, where the log has ${steps}`
    for (const [i, v] of got.back.entries()) {
      const made = back[i + 1]
      const red = wrong(`step ${-i - 1}`, v, back[i] as number, made, made === undefined ? 0 : this.place(made + 1))
      if (red !== null) return red
    }
    return null
  }
}

/** What `past` must meet in 200 seeds beside what `grouped` must (spec/PAST.md 3). */
export const PAST_MUST: readonly string[] = [
  ...['a row', 'a room', 'a row of a room', 'a field'].flatMap((l) => [...FROM.map((f) => `${l} from ${f}`), ...['nowhere', ...TO].map((t) => `${l} to ${t}`)]),
  'walks of several', 'walks of none', 'steps back over a remove', 'pasts sent again',
]

/** `past-exact` over a client's pasts, for which it sent `subs` `SUB`s: red at the first that no now makes right. */
export const pastExact = (folds: ReadonlyMap<string, Fold>, asked: readonly Asked[], subs: number, counts: JudgeCounts): void => {
  const add = (what: string): void => { counts[what] = (counts[what] ?? 0) + 1 }
  for (const a of asked) {
    const red = (why: string): never => { throw new MonitorRed('past-exact', a.process, null, `${nameOf(a)}: ${why}`) }
    if (a.got === null) return red('no answer after the heal')
    const on = new Plain(folds.get(a.resource) as Fold, a)
    const least = a.floor === 0 ? 0 : on.batches.findIndex((b) => b.last >= a.floor) + 1
    let why: string | null = 'the log never held the version it was told'
    for (let now = on.batches.length; now >= least && why !== null; now--) {
      const w = on.red(now)
      // Told of the newest now that could have been asked about.
      if (w === null || why.startsWith('the log never') || why.startsWith('a place')) why = w
    }
    if (why !== null) red(`${why}; told of sequence ${a.floor} before it`)
    const lens = a.path.length > 0 ? 'a field' : !inGroups(a.resource) ? 'a row' : isRoom(a) ? 'a room' : 'a row of a room'
    add(`${lens} from ${a.from.is}`)
    add(`${lens} to ${a.to?.is ?? 'nowhere'}`)
    if (a.got.walk.length !== 1) add(a.got.walk.length === 0 ? 'walks of none' : 'walks of several')
    if ([a.got.at, ...a.got.back].some((v) => v.value === undefined && v.version !== undefined)) add('steps back over a remove')
  }
  if (subs > asked.length) add('pasts sent again')
}

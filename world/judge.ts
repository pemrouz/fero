// The judged writes of `judge` (spec/SURFACE.md 5.1) and the plain model that holds them. Each
// client writes to four rows of `orders` that nothing else writes: sets, removes, ops, merges,
// pushes, touches and batches, of a row or a field, with guards, locks, ttls and ties. On
// `grouped` (spec/GROUPED.md 4) they are four rooms of `rooms`, some written whole. Both are
// partitions here, a plain row the one row `''` of its own.
//
// `log-end`, at the seed's end, reads each partition's log from its start: every write there is one
// a client made, once, and is what the model, which works on plain JavaScript rows, makes of it on
// the rows right before it; and every answer told is the model's. `ttl` holds the times: an end is
// its length after the writer time, fero removes a row only past its end, and no batch leaves one
// past it. `tied` holds the rows tied to a session: each comes once its session is registered,
// goes for it only once its lease is gone, and is gone by the end.
import { type Opened } from '../client/src/index.ts'
import { type Client } from '../client/src/client.ts'
import { FeroError } from '../client/src/error.ts'
import { type Ack } from '../client/src/handle.ts'
import { op } from '../client/src/op.ts'
import { Reader } from '../client/src/codec/num.ts'
import { MORE_TIE, lockOf } from '../client/src/codec/record.ts'
import { slotOfText } from '../client/src/codec/slot.ts'
import { type Parts, readVersionText } from '../client/src/codec/version.ts'
import { codeName } from '../client/src/codec/code.ts'
import type { Draw } from './app.ts'
import { type ConfigName, inRooms } from './wasm.ts'
import { type Fold, type Rec, past } from './log.ts'
import { type Lease } from './lapse.ts'
import { lengthOf } from '../client/test/server-half.ts'
import { MonitorRed, insideFault, same, show } from './monitor.ts'

/** The partitions, two in each group: rows of `orders`, rooms of `rooms`. */
export const JUDGED: readonly string[] = ['j0', 'j1', 'j4', 'j5']
interface On { readonly resource: string, readonly rows: readonly string[] }
/** What a configuration's judged writes go to, and the rows of each partition there; null on one that makes none. */
export const judgedOn = (config: ConfigName): On | null =>
  config === 'judge' || config === 'derive-rows' ? { resource: 'orders', rows: [''] } : inRooms(config) ? { resource: 'rooms', rows: ['a', 'b', 'j0'] } : null
/** The most writes a client has out at once. */
const OUT_MOST = 4

/** A guard as an app writes it. */
type Cond = { readonly version: string } | { readonly absent: true } | { readonly present: true } | { readonly expired: true } | { readonly equals: unknown } | { readonly lock: { readonly name: string, readonly token: string } }

/** One write as it was drawn, a batch's item too: `x` a set's value, a merge's fields, a push's items, an op's operand, the rows of a `room` write, none for its remove. */
export interface Want {
  readonly row: string
  readonly path: readonly string[]
  readonly verb: 'set' | 'remove' | 'touch' | 'merge' | 'push' | 'incr' | 'max' | 'min' | 'now' | 'room'
  readonly x?: unknown
  readonly min?: number
  readonly max?: number
  readonly cond?: Cond
  readonly ttl?: number
  readonly while?: 'session'
}

/** One ask of an app's: a write, or a batch of them on one partition. */
export interface Judged {
  readonly process: number
  readonly part: string
  readonly wants: readonly Want[]
  /** Its attempt's, which a tied write not sent yet changes with its session (5.17 pick 2). */
  readonly stream: bigint
  readonly number: bigint
  readonly invoked: number
  /** The highest version of the partition the client had been told, as it asked. */
  readonly floor: Parts | null
  answered: number | null
  /** Whether a copy before the one answered may have been taken: then the answer is a kept one, told again. */
  again: boolean
  answer: { readonly acks: readonly Ack[] } | { readonly code: string, readonly outcome: string, readonly current: string | undefined } | null
}

// ---- The plain model ------------------------------------------------------------------------

/** A row at the log end: its value, `undefined` when it is not there, its last version, its end and the ttl it came from, and the session it is tied to. */
export interface Row { readonly value: unknown, readonly seq: number, readonly end: number | null, readonly length: number | null, readonly tie?: bigint | null }
const NONE: Row = { value: undefined, seq: 0, end: null, length: null, tie: null }
/** Each lock's fence, the highest token taken. */
type Fences = ReadonlyMap<string, number>
/** A partition at the log end: its rows that were ever there, its last version and its fences. */
interface Part { readonly rows: ReadonlyMap<string, Row>, readonly seq: number, readonly fences: Fences }

/** A record a write makes: the value at a path of a row, `undefined` for a remove, whether the row's end goes with it, and whether it ties the row. */
export interface Made { readonly row: string, readonly path: readonly string[], readonly value: unknown, readonly length: number | null, readonly tied?: true }
/** What the model makes of a write: the records, the value each row it names is left with, and its result; or its refusal. */
export type Took = { readonly made: readonly Made[], readonly left: ReadonlyMap<string, unknown>, readonly result?: unknown } | { readonly no: string }

type Obj = Record<string, unknown>
const isObj = (v: unknown): v is Obj => typeof v === 'object' && v !== null && !Array.isArray(v)

/** The value at `path`, `undefined` where nothing is. */
const at = (v: unknown, path: readonly string[]): unknown => path.reduce<unknown>((x, k) => (isObj(x) || Array.isArray(x) ? (x as Obj)[k] : undefined), v)

/** `v` with `x` at `path`, or with nothing there; the parents are objects, which the shape was held to. */
const put = (v: unknown, path: readonly string[], x: unknown): unknown => {
  const [k, ...rest] = path
  if (k === undefined) return x
  if (!isObj(v)) return v
  const { [k]: was, ...others } = v
  if (rest.length > 0) return k in v ? { ...v, [k]: put(was, rest, x) } : v
  return x === undefined ? others : { ...v, [k]: x }
}

/** Why a field write cannot go where its path says, or null: each parent must be an object that is there. */
const shape = (v: unknown, path: readonly string[]): string | null => {
  for (let n = 0; n < path.length; n++) {
    const parent = at(v, path.slice(0, n))
    if (parent === undefined) return 'absent-path'
    if (!isObj(parent)) return 'bad-shape'
  }
  return null
}

/** The lock a write names and its token, or null. */
const lockIn = (w: Want): { readonly name: string, readonly token: number } | null => (w.cond !== undefined && 'lock' in w.cond ? { name: w.cond.lock.name, token: readVersionText(w.cond.lock.token).seq } : null)
/** The fences once `w` was taken. */
const raised = (fences: Fences, w: Want): Fences => {
  const lock = lockIn(w)
  return lock === null ? fences : new Map(fences).set(lock.name, lock.token)
}

/** What a write of session `by` does to the rows `on`, judged at `time`: its lock first, then the shape, the guard and its work. */
export const took = (on: ReadonlyMap<string, Row>, w: Want, time: number, by = 0n, fences: Fences = new Map()): Took => {
  const lock = lockIn(w)
  if (lock !== null && lock.token < (fences.get(lock.name) ?? 0)) return { no: 'fenced' }
  if (w.verb === 'room') {
    // Each row given is set, then each held and not given goes, in an order of fero's own.
    const given = new Map(Object.entries(w.x ?? {}))
    const gone = [...on].flatMap(([k, r]) => (r.value !== undefined && !given.has(k) ? [[k, undefined] as const] : []))
    const all: (readonly [string, unknown])[] = [...given, ...gone.sort(([a], [b]) => (a < b ? -1 : 1))]
    return { made: all.map(([row, value]) => ({ row, path: [], value, length: null })), left: new Map(all) }
  }
  const row = on.get(w.row) ?? NONE
  const { value } = row
  const here = value !== undefined, field = w.path.length > 0
  if (field && w.verb !== 'remove') {
    if (!here) return { no: 'absent-row' }
    const bad = shape(value, w.path)
    if (bad !== null) return { no: bad }
  }
  const now = at(value, w.path)
  const c = w.cond
  const passes = c === undefined || 'lock' in c ||
    ('version' in c ? readVersionText(c.version).seq === row.seq
      : 'absent' in c ? now === undefined
        : 'present' in c ? now !== undefined
          : 'expired' in c ? !here || (row.end !== null && row.end < time)
            : same(now, c.equals))
  if (!passes) return { no: 'conflict' }
  const left = (v: unknown): ReadonlyMap<string, unknown> => new Map([[w.row, v]])
  const one = (x: unknown, result?: unknown, length: number | null = field ? null : w.ttl ?? null, tied = w.while !== undefined): Took =>
    ({ made: [{ row: w.row, path: w.path, value: x, length, ...(tied ? { tied } : {}) }], left: left(put(value, w.path, x)), ...(result === undefined ? {} : { result }) })
  switch (w.verb) {
    case 'set': return one(w.x)
    case 'remove': return here ? one(undefined) : { made: [], left: new Map() }
    case 'touch': {
      if (!here) return { no: 'absent-row' }
      const length = w.ttl ?? row.length
      return length === null ? { no: 'bad-arg' } : one(value, undefined, length, row.tie === by)
    }
    case 'merge': {
      if (!here) return one(w.x)
      if (!isObj(value)) return { no: 'conflict' }
      const fields = Object.entries(w.x as Obj)
      return { made: fields.map(([k, x]) => ({ row: w.row, path: [k], value: x, length: null })), left: left({ ...value, ...w.x as Obj }) }
    }
    case 'push': {
      const items = w.x as unknown[]
      if (now === undefined) return one(items, items.length)
      if (!Array.isArray(now)) return { no: 'conflict' }
      const made = items.map((x, k) => ({ row: w.row, path: [...w.path, String(now.length + k)], value: x, length: null }))
      const all = [...now, ...items]
      return { made, left: left(put(value, w.path, all)), result: all.length }
    }
    case 'now': return one(time + (w.x as number), time + (w.x as number))
    default: {
      if (now !== undefined && typeof now !== 'number') return { no: 'conflict' }
      const x = w.x as number
      const got = now === undefined ? x : w.verb === 'incr' ? now + x : w.verb === 'max' ? Math.max(now, x) : Math.min(now, x)
      if (got < (w.min ?? -Infinity) || got > (w.max ?? Infinity)) return { no: 'conflict' }
      return one(got, got)
    }
  }
}

// ---- The app's half -------------------------------------------------------------------------

/** What a run's judged writes came to (reach.ts): asks by how they ended, each verb taken, each guard passed and failed, each refusal's code. */
export type JudgeCounts = Record<string, number>
const add = (into: JudgeCounts, k: string, n = 1): void => { into[k] = (into[k] ?? 0) + n }

/** What a run of 200 seeds must have met (spec/SURFACE.md 5.1, "`judge`'s frame"). */
export const JUDGE_MUST: readonly string[] = [
  ...['set', 'remove', 'touch', 'merge', 'push', 'incr', 'max', 'min', 'now'].flatMap((v) => [`${v} taken`, `${v} refused`]),
  ...['version', 'absent', 'present', 'equals', 'expired', 'lock'].flatMap((c) => [`${c} passed`, `${c} failed`]),
  'batches taken', 'batches refused', 'expired', 'results told again', 'tied', 'ties touched', 'gone with their session',
]
/** And on `grouped`: a room set and emptied, over rows there and with none, and a batch of several rows. */
export const ROOMS_MUST: readonly string[] = [...JUDGE_MUST, 'room taken', 'rooms replaced', 'rooms emptied', 'rooms empty before', 'batches of several rows']

/** A write's value as `f.set` takes it. */
const valueOf = (w: Want): unknown => {
  const x = w.x as number
  switch (w.verb) {
    case 'incr': return op.incr(x, w.min === undefined && w.max === undefined ? undefined : { ...(w.min === undefined ? {} : { min: w.min }), ...(w.max === undefined ? {} : { max: w.max }) })
    case 'max': return op.max(x)
    case 'min': return op.min(x)
    case 'now': return op.now(x)
    case 'push': return op.push(...w.x as unknown[])
    case 'merge': return op.merge(w.x as object)
    default: return w.x
  }
}
const optsOf = (w: Want): { if?: Cond, ttl?: number, while?: 'session' } =>
  ({ ...(w.cond === undefined ? {} : { if: w.cond }), ...(w.ttl === undefined ? {} : { ttl: w.ttl }), ...(w.while === undefined ? {} : { while: w.while }) })

/** A client's judged writes, drawn at its ticks. */
export class Judges {
  readonly asks: Judged[] = []
  readonly #app: { fault: string | null }
  readonly #client: Client
  readonly #process: number
  readonly #draw: Draw
  #out = 0
  /** Each row's versions told, the last at the end, and under its partition's name all of it. */
  readonly #told = new Map<string, string[]>()
  /** The resource they go to, and the rows of each partition. */
  readonly resource: string
  readonly #rows: readonly string[]
  /** The partitions it writes to. */
  readonly #parts: readonly string[]

  constructor(app: { fault: string | null }, client: Client, process: number, draw: Draw, { resource, rows }: On, parts: readonly string[]) {
    this.#app = app
    this.#client = client
    this.#process = process
    this.#draw = draw
    this.resource = resource
    this.#rows = rows
    this.#parts = parts
  }

  /** The last version of a partition told. */
  last(part: string): string | undefined { return this.#told.get(part)?.at(-1) }
  /** Its parts, for a read's floor. */
  told(part: string): Parts | null {
    const v = this.last(part)
    return v === undefined ? null : readVersionText(v)
  }

  /** Whether an ask waits for its answer: the runner then lets the client's promises run. */
  started(): boolean { return this.#out > 0 }

  /** What the heal still waits for, or null. */
  unsettled(): string | null { return this.#out === 0 ? null : `${this.#out} judged writes not answered` }

  /** A client tick before the heal, at `tick`, with the resource's handle. */
  tick(f: Opened, tick: () => number): void {
    const d = this.#draw
    if (!d.chance(300) || this.#out >= OUT_MOST) return
    const part = this.#parts[d.below(this.#parts.length)] as string
    const row = (): string => (this.#rows.length === 1 ? '' : this.#rows[d.below(this.#rows.length)] as string)
    if (this.#rows.length > 1 && d.chance(167)) {
      const given = this.#rows.filter(() => d.chance(500)).map((k) => [k, rowDrawn(d)])
      return this.#ask(f, part, [{ row: '', path: [], verb: 'room', ...(d.chance(333) ? {} : { x: Object.fromEntries(given) }) }], tick)
    }
    const items = d.chance(200) ? 2 + d.below(3) : 1
    const wants = Array.from({ length: items }, () => this.#want(d, part, row(), items > 1))
    // A row removed or run out is soon set again, so most writes find one: half the asks begin so.
    if (d.chance(500)) wants[0] = { row: row(), path: [], verb: 'set', x: rowDrawn(d), ...lifeDrawn(d) }
    this.#ask(f, part, wants, tick)
  }

  /** One write drawn. A touch is no batch's item, so one drawn there is a remove. */
  #want(d: Draw, part: string, row: string, many: boolean): Want {
    const path = PATHS[d.below(PATHS.length)] as readonly string[]
    const whole = path.length === 0
    const num = d.below(5)
    const verb = VERBS[d.below(VERBS.length)] as Want['verb']
    const guard = d.chance(333) ? this.#cond(d, `${part}/${row}`, path) : d.chance(500) ? this.#lock(d, part) : undefined
    const cond = guard === undefined ? {} : { cond: guard }
    const life = whole ? lifeDrawn(d) : {}
    switch (verb) {
      case 'set': return { row, path, verb, x: whole ? rowDrawn(d) : fieldDrawn(d, path), ...cond, ...life }
      case 'touch': return many ? { row, path, verb: 'remove', ...cond } : { row, path: [], verb, ...cond, ...(d.chance(500) ? { ttl: 20 + d.below(381) } : {}) }
      case 'remove': return { row, path, verb, ...cond }
      case 'merge': return { row, path: [], verb, x: { n: num, ...(d.chance(500) ? { t: 'b' } : {}) }, ...cond }
      case 'push': return { row, path, verb, x: Array.from({ length: 1 + d.below(3) }, () => d.below(5)), ...cond }
      case 'incr': return { row, path, verb, x: num - 2, ...(d.chance(500) ? { min: 0 } : {}), ...(d.chance(300) ? { max: 3 } : {}), ...cond, ...life }
      default: return { row, path, verb, x: num, ...cond, ...life }
    }
  }

  /** A lock under a version told of the partition, old or new; none before the first. */
  #lock(d: Draw, part: string): Cond | undefined {
    const told = this.#told.get(part)
    return told && { lock: { name: d.chance(800) ? 'a' : 'b', token: told[d.below(told.length)] as string } }
  }

  #cond(d: Draw, row: string, path: readonly string[]): Cond {
    const told = this.#told.get(row)
    switch (d.below(5)) {
      case 0: return { absent: true }
      case 1: return { present: true }
      case 2: return { expired: true }
      case 3: return { equals: path.length === 0 ? rowDrawn(d) : fieldDrawn(d, path) }
      default: return told === undefined ? { present: true } : { version: told[d.chance(200) ? Math.max(told.length - 2, 0) : told.length - 1] as string }
    }
  }

  #ask(f: Opened, part: string, wants: readonly Want[], tick: () => number): void {
    const keyOf = (w: Want): string[] => [part, ...(w.row === '' ? [] : [w.row]), ...w.path]
    const send = (w: Want): PromiseLike<Ack> => {
      const key = keyOf(w), opts = optsOf(w)
      if (w.verb === 'room') {
        const room = (f.data as Record<string, { set(rows: unknown): PromiseLike<Ack>, remove(): PromiseLike<Ack> }>)[part] as { set(rows: unknown): PromiseLike<Ack>, remove(): PromiseLike<Ack> }
        return w.x === undefined ? room.remove() : room.set(w.x)
      }
      return w.verb === 'remove' ? f.remove(key, opts) : w.verb === 'touch' ? f.touch(key, opts) : f.set(key, valueOf(w), opts)
    }
    const item = (w: Want): object => ({ key: keyOf(w), ...(w.verb === 'remove' ? { remove: true } : { value: valueOf(w) }), ...optsOf(w) })
    const one = wants.length === 1 ? wants[0] : undefined
    const before = this.#client.open.at(-1)
    const handle = one === undefined ? f.batch(wants.map(item) as never) : send(one).then((a) => [a])
    const a = this.#client.open.at(-1)
    if (a === undefined || a === before) {
      this.#app.fault ??= `world: a judged write to ${part} was refused at issue: ${JSON.stringify(wants)}`
      handle.then(undefined, () => {})
      return
    }
    const ask: Judged = {
      process: this.#process, part, wants, get stream() { return a.stream.id }, get number() { return a.number }, invoked: tick(),
      floor: this.told(part), answered: null, again: false, answer: null,
    }
    this.asks.push(ask)
    this.#out++
    handle.then((acks) => {
      this.#over(ask, tick(), a.unsure)
      ask.answer = { acks }
      wants.forEach((w, k) => { this.#tell(part, w, acks[k]?.version) })
    }, (e: unknown) => {
      this.#over(ask, tick(), a.unsure)
      const fe = e instanceof FeroError ? e : null
      this.#app.fault ??= insideFault(this.#process, { isFeroError: fe !== null, code: fe?.code, outcome: fe?.outcome, hint: fe?.hint, text: String(e) }, `a judged write to ${part}`)
      if (fe === null) return
      ask.answer = { code: fe.code, outcome: fe.outcome, current: fe.current }
      // A fence is a token, which may be another row's version.
      if (fe.code !== 'fenced') this.#tell(part, this.#rows.length === 1 || wants.length === 1 ? wants[0] as Want : null, fe.current)
    })
  }

  #over(ask: Judged, tick: number, again: boolean): void {
    this.#out--
    ask.again = again
    ask.answered = tick
  }

  /** A version told of a partition, and of the row a write names. */
  #tell(part: string, w: Want | null, version: string | undefined): void {
    if (version === undefined) return
    for (const k of w === null || w.verb === 'room' ? [part] : [part, `${part}/${w.row}`]) {
      const list = this.#told.get(k)
      if (list === undefined) this.#told.set(k, [version])
      else if (past(readVersionText(version), readVersionText(list.at(-1) as string))) list.push(version)
    }
  }
}

/** The paths drawn: the row, its fields, a field's field, and two below what is missing or a text. */
const PATHS: readonly (readonly string[])[] = [[], [], [], ['n'], ['n'], ['t'], ['list'], ['list'], ['in'], ['in', 'n'], ['in', 'n'], ['gone', 'n'], ['t', 'n']]
const VERBS: readonly Want['verb'][] = ['set', 'set', 'set', 'remove', 'touch', 'merge', 'push', 'incr', 'incr', 'max', 'min', 'now']

/** A whole row's ttl, one in three, and its tie, one in two. */
const lifeDrawn = (d: Draw): { ttl?: number, while?: 'session' } => ({ ...(d.chance(333) ? { ttl: 20 + d.below(381) } : {}), ...(d.chance(500) ? { while: 'session' as const } : {}) })
/** A row drawn: an object of some of the fields, or now and then a number or an array. */
const rowDrawn = (d: Draw): unknown => {
  const kind = d.below(10)
  if (kind === 0) return d.below(5)
  if (kind === 1) return [d.below(5)]
  return Object.fromEntries(FIELDS.filter(() => d.chance(700)).map((k) => [k, fieldDrawn(d, [k])]))
}
const FIELDS = ['n', 't', 'list', 'in'] as const
/** A value for the field a path names. */
const fieldDrawn = (d: Draw, path: readonly string[]): unknown => {
  const k = path.at(-1)
  return k === 't' ? ['a', 'b'][d.below(2)] : k === 'list' ? Array.from({ length: d.below(3) }, () => d.below(5)) : k === 'in' ? (d.chance(700) ? { n: d.below(5) } : {}) : d.below(5)
}

// ---- `log-end`, `ttl` and `tied` ------------------------------------------------------------

/** The codes the judge refuses a judged write by. */
const NOS = new Set(['conflict', 'fenced', 'absent-row', 'absent-path', 'bad-shape', 'bad-arg'])

/** A record beside the write that made it, as the model gives one: `''` is the row of a partition that is one. */
const madeOf = (r: Rec): Made => ({ row: r.rows[1] ?? '', path: r.path, value: r.value, length: lengthOf(r.record), ...(((r.record.more[0] ?? 0) & MORE_TIE) === 0 ? {} : { tied: true }) })

/** The records of a slot, one write's together: a batch's items are one, and a step's, each in the slot leader's own stream, 0; what fero removes is each its own. */
export const writesOf = (recs: readonly Rec[]): Rec[][] => {
  const out: Rec[][] = []
  for (const r of recs) {
    const last = out.at(-1), of = last?.[0]
    if (of !== undefined && r.record.reason === undefined && of.record.reason === undefined && of.index === r.index && of.stream === r.stream && (r.stream === 0n || of.number === r.number)) last?.push(r)
    else out.push([r])
  }
  return out
}

/** The monitors over a seed: `fold` the resource's, `asks` every client's, `leases` each session's. */
export const judgedHold = (fold: Fold, asks: readonly Judged[], counts: JudgeCounts, leases: ReadonlyMap<bigint, Lease> = new Map()): void => {
  for (const a of asks) if (a.answer === null) throw new MonitorRed('log-end', a.process, a.invoked, `a judged write to ${a.part} had no answer after the heal`)
  for (const part of JUDGED) partHolds(fold, part, asks.filter((a) => a.part === part), counts, leases)
}

const valuesOf = (p: Part): Obj => Object.fromEntries([...p.rows].filter(([, r]) => r.value !== undefined).map(([k, r]) => [k, r.value]))

const partHolds = (fold: Fold, name: string, asks: readonly Judged[], counts: JudgeCounts, leases: ReadonlyMap<bigint, Lease>): void => {
  const recs = fold.bySlot.get(slotOfText(name)) ?? []
  const byId = new Map(asks.map((a) => [`${a.stream}/${a.number}`, a]))
  const landed = new Set<Judged>()
  let part: Part = { rows: new Map(), seq: 0, fences: new Map() }
  /** The partition after each write, the first before any. */
  const states: Part[] = [part]
  /** A row as it is from sequence `seq` on. */
  const sets = (row: string, to: Omit<Row, 'seq'>, seq: number): void => {
    part = { ...part, rows: new Map(part.rows).set(row, to.value === undefined ? { ...NONE, seq } : { ...to, seq }), seq }
  }
  const timesOf = (r: Rec): readonly number[] => (fold.logs.find((l) => l.group === r.group) as Fold['logs'][number]).times
  /** Every batch of the partition's group that began after its rows were as they are and before `upTo` left them: none may be past its end. */
  let since = 0
  const endHeld = (group: number, upTo: number): void => {
    const times = fold.logs.find((l) => l.group === group)?.times ?? []
    for (; since < upTo; since++) {
      const t = times[since] as number
      for (const [k, { end }] of part.rows) if (end !== null && end < t) throw new MonitorRed('ttl', null, null, `row ${name} ${k}, whose end is ${end}, is there after batch ${since} of group ${group}, of time ${t}`)
    }
  }
  for (const run of writesOf(recs)) {
    const r = run[0] as Rec
    const where = `row ${r.rows.join(' ')}, record ${r.at} of group ${r.group}, sequence ${r.seq}`
    const red = (why: string, by = 'log-end'): never => { throw new MonitorRed(by, null, null, `${where}: ${why}`) }
    if (r.rows[0] !== name) red(`a record of ${r.row ?? r.kind}, where the partition alone has the slot`)
    endHeld(r.group, r.batch)
    const early = timesOf(r)[r.batch - 1] ?? 0
    if (r.record.reason !== undefined) {
      const own = r.rows[1] ?? '', row = part.rows.get(own)
      const ttl = r.record.reason === 'ttl', gone = leases.get(row?.tie ?? 0n)?.gone
      if (!ttl && r.record.reason !== 'session') red(`fero removed it for ${r.record.reason}`, 'ttl')
      if (ttl && (row?.value === undefined || row.end === null || row.end >= r.time)) red(`fero removed it at ${r.time}, its end ${row?.end ?? 'none'}`, 'ttl')
      if (!ttl && (gone ?? Infinity) > r.time) red(`fero removed it for a session at ${r.time}, its own ${row?.tie?.toString(16) ?? 'none'}, whose lease went at ${gone ?? 'no time'}`, 'tied')
      sets(own, NONE, r.seq)
      states.push(part)
      add(counts, ttl ? 'expired' : 'gone with their session')
      continue
    }
    const ask = byId.get(`${r.stream}/${r.number}`)
    if (ask === undefined) return red(`a write of stream ${r.stream?.toString(16)}, number ${r.number}, which no client made`)
    if (r.refusal !== null) {
      const code = codeName(r.refusal) ?? String(r.refusal)
      // A session's lapse refuses it with no look at the row.
      if (code !== 'lapsed' && !refusedOn(part, ask, code, early, r.time)) red(`${text(ask)} refused ${code}, which the model does not give on ${show(valuesOf(part))}`)
      add(counts, 'refusals logged')
      continue
    }
    if (landed.has(ask)) red(`${text(ask)} lands again`)
    landed.add(ask)
    // The one time its items were judged at, by a record that says it: `now`'s, or an end's.
    const times = run.flatMap((x) => {
      const length = lengthOf(x.record)
      // The end is the tail's first field (SHAPES 5.2 field 12).
      return length === null ? [] : [Number(new Reader(x.record.tail).varintOrBig()) - length]
    })
    const time = times[0] ?? nowOf(part, ask, run) ?? r.time
    if (time < early || time > r.time || times.some((t) => t !== time)) red(`judged at ${times.join(', ') || time}, where its batch's time is ${r.time} and the one before's ${early}`, 'ttl')
    let used = 0
    ask.wants.forEach((w, k) => {
      const before = part.rows.get(w.row) ?? NONE, held = show(w.verb === 'room' ? valuesOf(part) : before.value)
      const got = took(part.rows, w, time, ask.stream, part.fences)
      if ('no' in got) return red(`${text(ask)} taken, where the model refuses item ${k + 1} ${got.no} on ${held} at sequence ${before.seq}`)
      const mine = run.slice(used, used + Math.max(got.made.length, 1))
      used += mine.length
      const last = mine.at(-1)
      if (last === undefined) return red(`${text(ask)} made ${run.length} records, too few for item ${k + 1}`)
      const nothing = got.made.length === 0
      const kept = mine.map(madeOf)
      // The first record of a write under a lock carries it, a remove of nothing's too.
      const lock = lockIn(w), kept0 = lockOf((mine[0] as Rec).record)
      if (!same(kept0 === null ? null : { name: kept0.name, token: kept0.token.seq }, lock) || mine.slice(1).some((x) => lockOf(x.record) !== null)) red(`${text(ask)} logged item ${k + 1} under the lock ${show(kept0)}`)
      if (kept.some((m) => m.tied) && r.time < (leases.get(ask.stream)?.from ?? Infinity)) red(`${text(ask)} ties it to session ${ask.stream.toString(16)}, whose register came ${leases.get(ask.stream)?.from ?? 'never'}`, 'tied')
      // A room write's removes come last, in an order of fero's own.
      if (w.verb === 'room') kept.sort((a, b) => (a.value !== undefined || b.value !== undefined ? 0 : a.row < b.row ? -1 : 1))
      if (nothing ? last.kind !== 'outcome' : !mine.every((x) => x.kind === 'change') || !same(kept, got.made)) {
        red(`${text(ask)} made ${show(mine.map((x) => (x.kind === 'change' ? madeOf(x) : x.kind)))} for item ${k + 1}, where the model makes ${show(got.made)} on ${held}`)
      }
      if (w.verb === 'room') {
        add(counts, Object.keys(valuesOf(part)).length === 0 ? 'rooms empty before' : w.x === undefined || got.made.every((m) => m.value === undefined) ? 'rooms emptied' : 'rooms replaced')
      }
      for (const [row, value] of got.left) {
        const was = part.rows.get(row) ?? NONE
        const first = got.made.find((m) => m.row === row) as Made, seq = (mine.findLast((x) => madeOf(x).row === row) as Rec).seq
        const length = first.path.length === 0 ? first.length : was.length
        const tie = first.path.length > 0 ? was.tie ?? null : first.tied === true ? ask.stream : null
        if (first.tied === true) add(counts, w.verb === 'touch' ? 'ties touched' : 'tied')
        sets(row, { value, length, end: first.path.length > 0 ? was.end : length === null ? null : time + length, tie }, seq)
        const folded = fold.rowAt((mine.find((x) => madeOf(x).row === row) as Rec).row as string, { epoch: 0, seq })?.value
        if (!same(folded, value)) red(`${text(ask)} leaves ${show(value)}, the fold of the log ${show(folded)}`)
      }
      part = { ...part, seq: nothing ? part.seq : last.seq, fences: raised(part.fences, w) }
      if (!nothing || lock !== null) states.push(part)
      // What the app was told of this item.
      const said = ask.answer !== null && 'acks' in ask.answer ? ask.answer.acks[k] : undefined
      if (said !== undefined) {
        // A remove of nothing is told the row's version as it stands; a room write, its record's.
        const seq = nothing && w.verb !== 'room' ? before.seq : last.seq
        const at = said.version === undefined ? null : readVersionText(said.version)
        if (at === null ? !nothing : at.epoch !== 0 || at.seq !== seq) red(`${text(ask)} told item ${k + 1} is at ${said.version ?? 'no version'}, not at sequence ${seq}`)
        if (ask.again && got.result !== undefined) add(counts, 'results told again')
        if (!same(said.value, got.result)) red(`${text(ask)} told item ${k + 1} gave ${show(said.value)}, where the model gives ${show(got.result)}`)
      }
      add(counts, `${w.verb} taken`)
      if (w.cond !== undefined) add(counts, `${Object.keys(w.cond)[0]} passed`)
    })
    if (used !== run.length) red(`${text(ask)} made ${run.length} records, the model ${used}`)
    if (ask.answer !== null && 'code' in ask.answer && ask.answer.outcome === 'refused') red(`${text(ask)} was told refused, ${ask.answer.code}`)
    if (ask.answer !== null && 'acks' in ask.answer && ask.answer.acks.length !== ask.wants.length) red(`${text(ask)} told of ${ask.answer.acks.length} items`)
    if (ask.wants.length > 1) add(counts, 'batches taken')
    if (new Set(ask.wants.map((w) => w.row)).size > 1) add(counts, 'batches of several rows')
  }
  const own = recs[0]?.group
  if (own !== undefined) endHeld(own, fold.logs.find((l) => l.group === own)?.times.length ?? 0)
  for (const [k, { tie }] of part.rows) {
    const gone = leases.get(tie ?? 0n)?.gone ?? null
    if (gone !== null) throw new MonitorRed('tied', null, null, `row ${name} ${k} is there at the end, tied to session ${tie?.toString(16)}, whose lease went at ${gone}`)
  }
  for (const a of asks) told(name, a, landed.has(a), states, counts)
}

/** An ask's answer that the log has no write for. */
const told = (name: string, a: Judged, landed: boolean, states: readonly Part[], counts: JudgeCounts): void => {
  const red = (why: string): never => { throw new MonitorRed('log-end', a.process, a.answered, `partition ${name}: ${text(a)} ${why}`) }
  const said = a.answer
  if (said === null || landed) return
  if ('acks' in said) return red('was told done, and the log does not hold it')
  if (said.outcome !== 'refused') return add(counts, 'unknown')
  if (!NOS.has(said.code)) return add(counts, `told ${said.code}`)
  // The rows it may have been judged on: those with one at the version its `conflict` names, or a fence at its `fenced`'s, or each since the last version told.
  const floor = said.current === undefined ? a.floor?.seq ?? 0 : readVersionText(said.current).seq
  const at = (s: Part, w: Want): number | undefined => (said.code === 'fenced' ? s.fences.get(lockIn(w)?.name ?? '') ?? 0 : (s.rows.get(w.row) ?? NONE).seq)
  const on = said.current === undefined ? states.filter((s, k) => s.seq >= floor || (states[k + 1]?.seq ?? Infinity) > floor) : states.filter((s) => a.wants.some((w) => at(s, w) === floor))
  if (!on.some((s) => refusedOn(s, a, said.code, 0, Number.MAX_SAFE_INTEGER))) red(`was told ${said.code}${said.current === undefined ? '' : ` at sequence ${floor}`}, which the model gives on no row ${said.current === undefined ? `since sequence ${floor}` : 'there'}: ${show(on.map(valuesOf))}`)
  add(counts, said.code)
  const one = a.wants[0] as Want
  if (a.wants.length > 1) return add(counts, 'batches refused')
  add(counts, `${one.verb} refused`)
  if (one.cond !== undefined && said.code === ('lock' in one.cond ? 'fenced' : 'conflict')) add(counts, `${Object.keys(one.cond)[0]} failed`)
}

/** The code an ask is refused by on `part`, judged at `time`, or null: the first item the model refuses, each on what the ones before leave. */
const refusedAt = (part: Part, { wants, stream }: Judged, time: number): string | null => {
  const on = new Map(part.rows)
  let { fences } = part
  for (const w of wants) {
    const got = took(on, w, time, stream, fences)
    if ('no' in got) return got.no
    fences = raised(fences, w)
    const was = on.get(w.row) ?? NONE, first = got.made[0]
    // A version no guard names: the item's own, not in the log.
    if (first !== undefined) on.set(w.row, { ...was, value: got.left.get(w.row), seq: Infinity, ...(first.path.length === 0 ? { length: first.length, end: null } : {}) })
  }
  return null
}

/** Whether the model refuses an ask on `part` by `code`, judged at some time from `from` to `to`: the time alone says whether the row is past its end. */
const refusedOn = (part: Part, ask: Judged, code: string, from: number, to: number): boolean =>
  refusedAt(part, ask, from) === code || refusedAt(part, ask, to) === code

/** The time a `now` among an ask's items says it was judged at, by its own record, or null. Its place is after the records the model makes of the items before it. */
const nowOf = (part: Part, { wants, stream }: Judged, run: readonly Rec[]): number | null => {
  const on = new Map(part.rows)
  let used = 0
  for (const { cond: _, ...w } of wants) {
    if (w.verb === 'now') return Number(run[used]?.value) - (w.x as number)
    const got = took(on, w, 0, stream)
    if ('no' in got) return null
    used += Math.max(got.made.length, 1)
    for (const [k, value] of got.left) on.set(k, { ...(on.get(k) ?? NONE), value })
  }
  return null
}

const text = (a: Judged): string => `client ${a.process}'s ${JSON.stringify(a.wants.length === 1 ? a.wants[0] : a.wants)}`

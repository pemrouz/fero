// The judged writes of `judge` (spec/SURFACE.md 5.1) and the plain model that holds them. Each
// client writes to four rows of `orders` that nothing else writes: sets, removes, ops, merges,
// pushes, touches and batches, of a row or a field, with guards and ttls.
//
// `log-end`, at the seed's end, reads each row's log from its start: every write there is one a
// client made, once, and is what the model, which works on plain JavaScript rows, makes of it on
// the row right before it; and every answer told is the model's. `ttl` holds the times: an end is
// its length after the writer time, fero removes a row only past its end, and no batch leaves one
// past it.
import { type Opened } from '../client/src/index.ts'
import { type Client } from '../client/src/client.ts'
import { FeroError } from '../client/src/error.ts'
import { type Ack } from '../client/src/handle.ts'
import { op } from '../client/src/op.ts'
import { Reader } from '../client/src/codec/num.ts'
import { lengthOf } from '../client/src/codec/record.ts'
import { slotOfText } from '../client/src/codec/slot.ts'
import { type Parts, readVersionText } from '../client/src/codec/version.ts'
import { codeName } from '../client/src/codec/code.ts'
import type { Draw } from './app.ts'
import { type Fold, type Rec, past } from './log.ts'
import { MonitorRed, insideFault, same, show } from './monitor.ts'

/** The rows, two in each group, of `orders`. */
export const JUDGED: readonly string[] = ['j0', 'j1', 'j4', 'j5']
export const JUDGED_ON = 'orders'
/** The most writes a client has out at once. */
const OUT_MOST = 4

/** A guard as an app writes it. */
type Cond = { readonly version: string } | { readonly absent: true } | { readonly present: true } | { readonly expired: true } | { readonly equals: unknown }

/** One write as it was drawn, a batch's item too: `x` a set's value, a merge's fields, a push's items, an op's operand. */
export interface Want {
  readonly path: readonly string[]
  readonly verb: 'set' | 'remove' | 'touch' | 'merge' | 'push' | 'incr' | 'max' | 'min' | 'now'
  readonly x?: unknown
  readonly min?: number
  readonly max?: number
  readonly cond?: Cond
  readonly ttl?: number
}

/** One ask of an app's: a write, or a batch of them on one row. */
export interface Judged {
  readonly process: number
  readonly row: string
  readonly wants: readonly Want[]
  readonly stream: bigint
  readonly number: bigint
  readonly invoked: number
  /** The highest version of the row the client had been told, as it asked. */
  readonly floor: Parts | null
  answered: number | null
  /** Whether a copy before the one answered may have been taken: then the answer is a kept one, told again. */
  again: boolean
  answer: { readonly acks: readonly Ack[] } | { readonly code: string, readonly outcome: string, readonly current: string | undefined } | null
}

// ---- The plain model ------------------------------------------------------------------------

/** A row at the log end: its value, `undefined` when it is not there, its last version, its end and the ttl it came from. */
export interface Row { readonly value: unknown, readonly seq: number, readonly end: number | null, readonly length: number | null }
const NONE: Row = { value: undefined, seq: 0, end: null, length: null }

/** A record a write makes: the value at a path, `undefined` for a remove, and whether the row's end goes with it. */
export interface Made { readonly path: readonly string[], readonly value: unknown, readonly length: number | null }
/** What the model makes of a write: the records, the value it leaves and its result; or its refusal. */
export type Took = { readonly made: readonly Made[], readonly value: unknown, readonly result?: unknown } | { readonly no: string }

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

/** What a write does to `row`, judged at `time`: the shape first, then the guard, then its work. */
export const took = (row: Row, w: Want, time: number): Took => {
  const { value } = row
  const here = value !== undefined, field = w.path.length > 0
  if (field && w.verb !== 'remove') {
    if (!here) return { no: 'absent-row' }
    const bad = shape(value, w.path)
    if (bad !== null) return { no: bad }
  }
  const now = at(value, w.path)
  const c = w.cond
  const passes = c === undefined ||
    ('version' in c ? readVersionText(c.version).seq === row.seq
      : 'absent' in c ? now === undefined
        : 'present' in c ? now !== undefined
          : 'expired' in c ? !here || (row.end !== null && row.end < time)
            : same(now, c.equals))
  if (!passes) return { no: 'conflict' }
  const one = (x: unknown, result?: unknown, length: number | null = field ? null : w.ttl ?? null): Took =>
    ({ made: [{ path: w.path, value: x, length }], value: put(value, w.path, x), ...(result === undefined ? {} : { result }) })
  switch (w.verb) {
    case 'set': return one(w.x)
    case 'remove': return here ? one(undefined) : { made: [], value }
    case 'touch': {
      if (!here) return { no: 'absent-row' }
      const length = w.ttl ?? row.length
      return length === null ? { no: 'bad-arg' } : one(value, undefined, length)
    }
    case 'merge': {
      if (!here) return one(w.x)
      if (!isObj(value)) return { no: 'conflict' }
      const fields = Object.entries(w.x as Obj)
      return { made: fields.map(([k, x]) => ({ path: [k], value: x, length: null })), value: { ...value, ...w.x as Obj } }
    }
    case 'push': {
      const items = w.x as unknown[]
      if (now === undefined) return one(items, items.length)
      if (!Array.isArray(now)) return { no: 'conflict' }
      const made = items.map((x, k) => ({ path: [...w.path, String(now.length + k)], value: x, length: null }))
      const all = [...now, ...items]
      return { made, value: put(value, w.path, all), result: all.length }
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
  ...['version', 'absent', 'present', 'equals', 'expired'].flatMap((c) => [`${c} passed`, `${c} failed`]),
  'batches taken', 'batches refused', 'expired', 'results told again',
]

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
const optsOf = (w: Want): { if?: Cond, ttl?: number } => ({ ...(w.cond === undefined ? {} : { if: w.cond }), ...(w.ttl === undefined ? {} : { ttl: w.ttl }) })

/** A client's judged writes, drawn at its ticks. */
export class Judges {
  readonly asks: Judged[] = []
  readonly #app: { fault: string | null }
  readonly #client: Client
  readonly #process: number
  readonly #draw: Draw
  #out = 0
  /** Each row's versions told, the last at the end. */
  readonly #told = new Map<string, string[]>()

  constructor(app: { fault: string | null }, client: Client, process: number, draw: Draw) {
    this.#app = app
    this.#client = client
    this.#process = process
    this.#draw = draw
  }

  /** Whether an ask waits for its answer: the runner then lets the client's promises run. */
  started(): boolean { return this.#out > 0 }

  /** What the heal still waits for, or null. */
  unsettled(): string | null { return this.#out === 0 ? null : `${this.#out} judged writes not answered` }

  /** A client tick before the heal, at `tick`, with the resource's handle. */
  tick(f: Opened, tick: () => number): void {
    const d = this.#draw
    if (!d.chance(300) || this.#out >= OUT_MOST) return
    const row = JUDGED[d.below(JUDGED.length)] as string
    const items = d.chance(200) ? 2 + d.below(3) : 1
    const wants = Array.from({ length: items }, () => this.#want(d, row, items > 1))
    // A row removed or run out is soon set again, so most writes find one: half the asks begin so.
    if (d.chance(500)) wants[0] = { path: [], verb: 'set', x: rowDrawn(d), ...(d.chance(333) ? { ttl: 20 + d.below(381) } : {}) }
    this.#ask(f, row, wants, tick)
  }

  /** One write drawn. A touch is no batch's item, so one drawn there is a remove. */
  #want(d: Draw, row: string, many: boolean): Want {
    const path = PATHS[d.below(PATHS.length)] as readonly string[]
    const whole = path.length === 0
    const num = d.below(5)
    const verb = VERBS[d.below(VERBS.length)] as Want['verb']
    const cond = d.chance(333) ? { cond: this.#cond(d, row, path) } : {}
    const ttl = whole && d.chance(333) ? { ttl: 20 + d.below(381) } : {}
    switch (verb) {
      case 'set': return { path, verb, x: whole ? rowDrawn(d) : fieldDrawn(d, path), ...cond, ...ttl }
      case 'touch': return many ? { path, verb: 'remove', ...cond } : { path: [], verb, ...cond, ...(d.chance(500) ? { ttl: 20 + d.below(381) } : {}) }
      case 'remove': return { path, verb, ...cond }
      case 'merge': return { path: [], verb, x: { n: num, ...(d.chance(500) ? { t: 'b' } : {}) }, ...cond }
      case 'push': return { path, verb, x: Array.from({ length: 1 + d.below(3) }, () => d.below(5)), ...cond }
      case 'incr': return { path, verb, x: num - 2, ...(d.chance(500) ? { min: 0 } : {}), ...(d.chance(300) ? { max: 3 } : {}), ...cond, ...ttl }
      default: return { path, verb, x: num, ...cond, ...ttl }
    }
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

  #ask(f: Opened, row: string, wants: readonly Want[], tick: () => number): void {
    const send = (w: Want): PromiseLike<Ack> => {
      const key = [row, ...w.path], opts = optsOf(w)
      return w.verb === 'remove' ? f.remove(key, opts) : w.verb === 'touch' ? f.touch([row], opts) : f.set(key, valueOf(w), opts)
    }
    const item = (w: Want): object => ({ key: [row, ...w.path], ...(w.verb === 'remove' ? { remove: true } : { value: valueOf(w) }), ...optsOf(w) })
    const one = wants.length === 1 ? wants[0] : undefined
    const before = this.#client.open.at(-1)
    const handle = one === undefined ? f.batch(wants.map(item) as never) : send(one).then((a) => [a])
    const a = this.#client.open.at(-1)
    if (a === undefined || a === before) {
      this.#app.fault ??= `world: a judged write to ${row} was refused at issue: ${JSON.stringify(wants)}`
      handle.then(undefined, () => {})
      return
    }
    const floor = this.#told.get(row)?.at(-1)
    const ask: Judged = {
      process: this.#process, row, wants, stream: a.stream.id, number: a.number, invoked: tick(),
      floor: floor === undefined ? null : readVersionText(floor), answered: null, again: false, answer: null,
    }
    this.asks.push(ask)
    this.#out++
    handle.then((acks) => {
      this.#over(ask, tick(), a.unsure)
      ask.answer = { acks }
      const last = acks.at(-1)?.version
      if (last !== undefined) this.#tell(row, last)
    }, (e: unknown) => {
      this.#over(ask, tick(), a.unsure)
      const fe = e instanceof FeroError ? e : null
      this.#app.fault ??= insideFault(this.#process, { isFeroError: fe !== null, code: fe?.code, outcome: fe?.outcome, hint: fe?.hint, text: String(e) }, `a judged write to ${row}`)
      if (fe === null) return
      ask.answer = { code: fe.code, outcome: fe.outcome, current: fe.current }
      if (fe.current !== undefined) this.#tell(row, fe.current)
    })
  }

  #over(ask: Judged, tick: number, again: boolean): void {
    this.#out--
    ask.again = again
    ask.answered = tick
  }

  #tell(row: string, version: string): void {
    const list = this.#told.get(row)
    if (list === undefined) this.#told.set(row, [version])
    else if (past(readVersionText(version), readVersionText(list.at(-1) as string))) list.push(version)
  }
}

/** The paths drawn: the row, its fields, a field's field, and two below what is missing or a text. */
const PATHS: readonly (readonly string[])[] = [[], [], [], ['n'], ['n'], ['t'], ['list'], ['list'], ['in'], ['in', 'n'], ['in', 'n'], ['gone', 'n'], ['t', 'n']]
const VERBS: readonly Want['verb'][] = ['set', 'set', 'set', 'remove', 'touch', 'merge', 'push', 'incr', 'incr', 'max', 'min', 'now']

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

// ---- `log-end` and `ttl` --------------------------------------------------------------------

/** The codes the judge refuses a judged write by. */
const NOS = new Set(['conflict', 'absent-row', 'absent-path', 'bad-shape', 'bad-arg'])

/** A record beside the write that made it, as the model gives one. */
const madeOf = (r: Rec): Made => ({ path: r.path, value: r.value, length: lengthOf(r.record) })

/** Both monitors over a seed: `fold` the resource's, `asks` every client's. */
export const judgedHold = (fold: Fold, asks: readonly Judged[], counts: JudgeCounts): void => {
  for (const a of asks) if (a.answer === null) throw new MonitorRed('log-end', a.process, a.invoked, `a judged write to ${a.row} had no answer after the heal`)
  for (const row of JUDGED) rowHolds(fold, row, asks.filter((a) => a.row === row), counts)
}

const rowHolds = (fold: Fold, name: string, asks: readonly Judged[], counts: JudgeCounts): void => {
  const recs = fold.bySlot.get(slotOfText(name)) ?? []
  const byId = new Map(asks.map((a) => [`${a.stream}/${a.number}`, a]))
  const landed = new Set<Judged>()
  /** The row after each write, the first before any. */
  const states: Row[] = [NONE]
  let row = NONE
  const timesOf = (r: Rec): readonly number[] => (fold.logs.find((l) => l.group === r.group) as Fold['logs'][number]).times
  /** Every batch of the row's group that began after the row was as it is and before `upTo` left it: none may be past its end. */
  let since = 0
  const endHeld = (group: number, upTo: number): void => {
    const times = fold.logs.find((l) => l.group === group)?.times ?? []
    for (; since < upTo; since++) {
      const t = times[since] as number
      if (row.end !== null && row.end < t) throw new MonitorRed('ttl', null, null, `row ${name}, whose end is ${row.end}, is there after batch ${since} of group ${group}, of time ${t}`)
    }
  }
  for (let i = 0; i < recs.length;) {
    const r = recs[i] as Rec
    const where = `row ${name}, record ${r.at} of group ${r.group}, sequence ${r.seq}`
    const red = (why: string, by = 'log-end'): never => { throw new MonitorRed(by, null, null, `${where}: ${why}`) }
    if (r.row !== name) red(`a record of ${r.row ?? r.kind}, where the row alone has the slot`)
    endHeld(r.group, r.batch)
    const early = timesOf(r)[r.batch - 1] ?? 0
    if (r.record.reason !== undefined) {
      if (r.record.reason !== 'ttl') red(`fero removed it for ${r.record.reason}`, 'ttl')
      if (row.value === undefined || row.end === null || row.end >= r.time) red(`fero removed it at ${r.time}, its end ${row.end ?? 'none'}`, 'ttl')
      row = { value: undefined, seq: r.seq, end: null, length: null }
      states.push(row)
      add(counts, 'expired')
      i++
      continue
    }
    // The records of one write.
    let to = i + 1
    while (to < recs.length && recs[to]?.stream === r.stream && recs[to]?.number === r.number && recs[to]?.index === r.index) to++
    const run = recs.slice(i, to)
    i = to
    const ask = byId.get(`${r.stream}/${r.number}`)
    if (ask === undefined) return red(`a write of stream ${r.stream?.toString(16)}, number ${r.number}, which no client made`)
    if (r.refusal !== null) {
      const code = codeName(r.refusal) ?? String(r.refusal)
      // A session's lapse refuses it with no look at the row.
      if (code !== 'lapsed' && !refusedOn(row, ask.wants, code, early, r.time)) red(`${text(ask)} refused ${code}, which the model does not give on ${show(row.value)}`)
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
    const time = times[0] ?? nowOf(run, ask) ?? r.time
    if (time < early || time > r.time || times.some((t) => t !== time)) red(`judged at ${times.join(', ') || time}, where its batch's time is ${r.time} and the one before's ${early}`, 'ttl')
    let used = 0
    ask.wants.forEach((w, k) => {
      const got = took(row, w, time)
      if ('no' in got) return red(`${text(ask)} taken, where the model refuses item ${k + 1} ${got.no} on ${show(row.value)} at sequence ${row.seq}`)
      const mine = run.slice(used, used + Math.max(got.made.length, 1))
      used += mine.length
      const last = mine.at(-1)
      if (last === undefined) return red(`${text(ask)} made ${run.length} records, too few for item ${k + 1}`)
      const nothing = got.made.length === 0
      if (nothing ? last.kind !== 'outcome' : !mine.every((x) => x.kind === 'change') || !same(mine.map(madeOf), got.made)) {
        red(`${text(ask)} made ${show(mine.map((x) => (x.kind === 'change' ? madeOf(x) : x.kind)))} for item ${k + 1}, where the model makes ${show(got.made)} on ${show(row.value)}`)
      }
      const before = row
      if (!nothing) {
        const whole = got.made[0]?.path.length === 0
        const length = whole ? got.made[0]?.length ?? null : row.length
        row = { value: got.value, seq: last.seq, length, end: whole ? (length === null ? null : time + length) : row.end }
        if (row.value === undefined) row = { ...row, end: null, length: null }
        states.push(row)
        const held = fold.rowAt(name, { epoch: 0, seq: last.seq })?.value
        if (!same(held, row.value)) red(`${text(ask)} leaves ${show(row.value)}, the fold of the log ${show(held)}`)
      }
      // What the app was told of this item.
      const said = ask.answer !== null && 'acks' in ask.answer ? ask.answer.acks[k] : undefined
      if (said !== undefined) {
        const seq = nothing ? before.seq : last.seq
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
  }
  const own = recs[0]?.group
  if (own !== undefined) endHeld(own, fold.logs.find((l) => l.group === own)?.times.length ?? 0)
  for (const a of asks) told(name, a, landed.has(a), states, counts)
}

/** An ask's answer that the log has no write for. */
const told = (name: string, a: Judged, landed: boolean, states: readonly Row[], counts: JudgeCounts): void => {
  const red = (why: string): never => { throw new MonitorRed('log-end', a.process, a.answered, `row ${name}: ${text(a)} ${why}`) }
  const said = a.answer
  if (said === null || landed) return
  if ('acks' in said) return red('was told done, and the log does not hold it')
  if (said.outcome !== 'refused') return add(counts, 'unknown')
  if (!NOS.has(said.code)) return add(counts, `told ${said.code}`)
  // The rows it may have been judged on: the one its `conflict` names, or each since the last version told.
  const floor = said.current === undefined ? a.floor?.seq ?? 0 : readVersionText(said.current).seq
  const on = said.current === undefined ? states.filter((s, k) => s.seq >= floor || (states[k + 1]?.seq ?? Infinity) > floor) : states.filter((s) => s.seq === floor)
  if (!on.some((s) => refusedOn(s, a.wants, said.code, 0, Number.MAX_SAFE_INTEGER))) red(`was told ${said.code}${said.current === undefined ? '' : ` at sequence ${floor}`}, which the model gives on no row ${said.current === undefined ? `since sequence ${floor}` : 'there'}: ${show(on.map((s) => s.value))}`)
  add(counts, said.code)
  const one = a.wants[0] as Want
  if (a.wants.length > 1) return add(counts, 'batches refused')
  add(counts, `${one.verb} refused`)
  if (one.cond !== undefined && said.code === 'conflict') add(counts, `${Object.keys(one.cond)[0]} failed`)
}

/** The code an ask is refused by on `row`, judged at `time`, or null: the first item the model refuses, each on what the ones before leave. */
const refusedAt = (row: Row, wants: readonly Want[], time: number): string | null => {
  let on = row
  for (const w of wants) {
    const got = took(on, w, time)
    if ('no' in got) return got.no
    // A version no guard names: the item's own, not in the log.
    if (got.made.length > 0) on = { ...on, value: got.value, seq: Infinity, ...(got.made[0]?.path.length === 0 ? { length: got.made[0].length, end: null } : {}) }
  }
  return null
}

/** Whether the model refuses an ask on `row` by `code`, judged at some time from `from` to `to`: the time alone says whether the row is past its end. */
const refusedOn = (row: Row, wants: readonly Want[], code: string, from: number, to: number): boolean =>
  refusedAt(row, wants, from) === code || refusedAt(row, wants, to) === code

/** The time a `now` among an ask's items says it was judged at, by its record, or null. */
const nowOf = (run: readonly Rec[], ask: Judged): number | null => {
  const k = ask.wants.findIndex((w) => w.verb === 'now')
  const r = k < 0 ? undefined : run.find((x) => x.kind === 'change' && typeof x.value === 'number' && x.value > 1e12)
  return r === undefined ? null : (r.value as number) - ((ask.wants[k] as Want).x as number)
}

const text = (a: Judged): string => `client ${a.process}'s ${JSON.stringify(a.wants.length === 1 ? a.wants[0] : a.wants)}`

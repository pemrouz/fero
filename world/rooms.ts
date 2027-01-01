// The two resources in groups of `grouped` (spec/GROUPED.md 4). Each client links rows, rooms and
// the whole of each, reads rooms and rows once, and calls the methods each server life gives
// `halls`; the judged writes of `rooms` are judge.ts's. At the seed's end `alone`, `room-live` and
// `room-read` hold all of it to the log, room by room, each as it was after one whole write.
import { partsOf, readVersionText } from '../client/src/codec/version.ts'
import { slotOfText } from '../client/src/codec/slot.ts'
import type { Client } from '../client/src/client.ts'
import { FeroError } from '../client/src/error.ts'
import type { App, Draw } from './app.ts'
import { JUDGED, type JudgeCounts, type Judges, writesOf } from './judge.ts'
import type { Fold, Rec } from './log.ts'
import { MonitorRed, insideFault, same, show } from './monitor.ts'

export const HALLS = 'halls'
export const ROOMS = 'rooms'
/** The rows of a room or a hall that the links, the reads and `turn` draw from. */
export const KEYS: readonly string[] = ['a', 'b', 'c']
/** The most reads and calls a client has out at once, and the most links open. */
const READS_MOST = 3, CALLS_MOST = 2, LINKS_MOST = 4

type Rows = ReadonlyMap<string, unknown>
/** A row a method wrote: its call's number, and the numbers of the rows the call read. */
interface Wrote { readonly v: number, readonly saw: unknown }

/** The numbers of a hall's rows, by their keys in text order. */
const numbers = (rows: Iterable<readonly [string, unknown]>): unknown => [...rows].map(([k, r]) => [k, (r as Wrote).v]).sort(([a], [b]) => ((a as string) < (b as string) ? -1 : 1))
const seen = (rows: object | undefined): unknown => numbers(Object.entries(rows ?? {}))

interface At {
  get(): PromiseLike<any>
  set(v: unknown): PromiseLike<unknown>
  remove(): PromiseLike<unknown>
  [row: string]: any
}
/** The methods each server life gives `halls`. Each reads, then writes what it read, and is told it. */
export const HALL_METHODS = {
  fill: { at: 'partition', run: async (v: number, { at }: { at: At }) => {
    const row: Wrote = { v, saw: seen(await at.get()) }
    await at.set(v % 2 === 0 ? { a: row, b: row } : { b: row, c: row })
    return { saw: row.saw, left: seen(await at.get()) }
  } },
  empty: { at: 'partition', run: async (_: number, { at }: { at: At }) => {
    const saw = seen(await at.get())
    await at.remove()
    return { saw, left: seen(await at.get()) }
  } },
  swap: { at: 'partition', run: async (v: number, { at }: { at: At }) => {
    const saw = seen(await at.get())
    await at['a'].set({ v, saw })
    await at['b'].remove()
    return { saw, left: seen(await at.get()) }
  } },
  turn: { at: 'row', run: async (v: number, { at }: { at: At }) => {
    const saw = (await at.get())?.v ?? null
    await at.set({ v, saw })
    return { saw, left: (await at.get()).v }
  } },
} as const
type Method = keyof typeof HALL_METHODS
const METHODS = Object.keys(HALL_METHODS) as Method[]

/** What a method makes of a hall, worked out apart from its code, and what it tells of it. */
const made = (c: Called, before: Rows): { readonly rows: Rows, readonly saw: unknown, readonly left: unknown } => {
  if (c.method === 'turn') {
    const saw = (before.get(c.row) as Wrote | undefined)?.v ?? null
    return { rows: new Map(before).set(c.row, { v: c.v, saw }), saw, left: c.v }
  }
  const saw = numbers(before), row: Wrote = { v: c.v, saw }
  const rows = new Map(c.method === 'swap' ? before : [])
  if (c.method === 'fill') for (const k of c.v % 2 === 0 ? ['a', 'b'] : ['b', 'c']) rows.set(k, row)
  if (c.method === 'swap') {
    rows.set('a', row)
    rows.delete('b')
  }
  return { rows, saw, left: numbers(rows) }
}

/** A call of a method, its number `v` no other call's. */
interface Called {
  readonly process: number
  readonly method: Method
  readonly hall: string
  readonly row: string
  readonly v: number
  readonly stream: bigint
  answered: number | null
  answer: { readonly saw: unknown, readonly left: unknown } | { readonly code: string, readonly outcome: string } | null
}

/** A one-time read's answer: a room's rows, or the one row it asked; `floor` the last version the client was told `done` in the room as it asked. */
interface Got {
  readonly process: number
  readonly resource: string
  readonly room: string
  readonly row: string | null
  readonly floor: number
  readonly value: unknown
  readonly version: string | undefined
}

/** A commit as either side's link is handed it: a client's entry says `type` and its version as text, a server's `op` and a number. */
interface Told {
  readonly first: boolean
  readonly diff: readonly { readonly type?: string, readonly op?: string, readonly key: unknown, readonly partition: unknown, readonly row?: unknown, readonly prev?: unknown, readonly version?: string | number | undefined }[]
}

/** A link's rows as its calls gave them, and each room it showed changed, for `room-live`. */
export class Mirror {
  readonly who: string
  readonly resource: string
  /** What it is on: a room and a row in it, a room, or the whole. */
  readonly room: string | null
  readonly row: string | null
  readonly rooms = new Map<string, Map<string, unknown>>()
  /** Each room a call changed: its rows then, and the sequence each changed one was told at, if it was. */
  readonly shown: { readonly room: string, readonly rows: Rows, readonly told: ReadonlyMap<string, number | undefined> }[] = []
  calls = 0
  /** Whether its link is still open. */
  open = true

  constructor(who: string, resource: string, room: string | null, row: string | null) {
    this.who = who
    this.resource = resource
    this.room = room
    this.row = row
  }

  get on(): string { return `${this.who}: a link on ${[this.resource, this.room, this.row].filter((x) => x !== null).join('.')}` }

  /** One call of the link; what is wrong with it, or null. */
  take(value: unknown, c: Told): string | null {
    if (c.first !== (this.calls++ === 0)) return `${this.on}: call ${this.calls} says first ${c.first}`
    const changed = new Map<string, Map<string, number | undefined>>()
    for (const e of c.diff) {
      const [room, key, kind] = [String(e.partition), String(e.key), e.type ?? e.op]
      const rows = this.rooms.get(room) ?? new Map<string, unknown>()
      const had = rows.get(key)
      if (kind !== (e.row === undefined ? 'remove' : had === undefined ? 'add' : 'update') || (kind === 'remove' && had === undefined) || !same(had, e.prev)) {
        return `${this.on}: an entry ${show(e)} where it showed ${show(had)}`
      }
      if (e.row === undefined) rows.delete(key)
      else rows.set(key, e.row)
      if (rows.size === 0) this.rooms.delete(room)
      else this.rooms.set(room, rows)
      changed.set(room, (changed.get(room) ?? new Map<string, number | undefined>()).set(key, e.version === undefined ? undefined : typeof e.version === 'number' ? partsOf(e.version).seq : readVersionText(e.version).seq))
    }
    for (const [room, told] of changed) this.shown.push({ room, rows: new Map(this.rooms.get(room)), told })
    const held = this.room === null ? this.rooms : this.row === null ? this.rooms.get(this.room) : this.rooms.get(this.room)?.get(this.row)
    return text(held) === text(value) ? null : `${this.on}: its diffs make ${text(held)}, and it was given ${text(value)}`
  }
}

/** Rows, rooms of rows or one row as text, the keys in text order. */
export const text = (x: unknown): string => {
  if (x instanceof Map) return x.size === 0 ? 'none' : `{${[...x].map(([k, v]) => `${k}: ${text(v)}`).sort().join(', ')}}`
  return x === undefined ? 'none' : show(x)
}
/** What a read or a link gave of a room or of the whole, as `text` writes its maps. */
export const given = (x: unknown, deep: number): unknown => (x === undefined || deep === 0 ? x : new Map(Object.entries(x as object).map(([k, v]) => [k, given(v, deep - 1)])))

interface Link { disconnect(): void }
interface Lens {
  connect(fn: (value: unknown, c: Told) => void): Link
  readonly [step: string]: any
}

/** A client's links, reads and calls on the two, drawn at its ticks. */
export class Rooms {
  readonly mirrors: Mirror[] = []
  readonly got: Got[] = []
  readonly calls: Called[] = []
  readonly #app: App
  readonly #client: Client
  readonly #process: number
  readonly #draw: Draw
  readonly #judges: Judges
  readonly #links = new Map<Mirror, Link>()
  #reading = 0
  #calling = 0
  #v = 0

  constructor(app: App, client: Client, process: number, draw: Draw, judges: Judges) {
    this.#app = app
    this.#client = client
    this.#process = process
    this.#draw = draw
    this.#judges = judges
  }

  /** Whether an answer may have left a reaction to run: the runner then lets the client's promises run. */
  started(): boolean { return this.#reading > 0 || this.#calling > 0 || this.#links.size > 0 }

  /** The last version a link has shown in a room: a past's floor. */
  shown(resource: string, room: string): number {
    return Math.max(0, ...this.mirrors.filter((m) => m.resource === resource).flatMap((m) => m.shown.filter((s) => s.room === room).flatMap((s) => [...s.told.values()].map((seq) => seq ?? 0))))
  }

  /** What the heal still waits for, or null. */
  unsettled(): string | null {
    if (this.#reading > 0) return `${this.#reading} reads of rooms not answered`
    if (this.#calling > 0) return `${this.#calling} calls of ${HALLS}' methods not ended`
    for (const m of this.#links.keys()) if (m.calls === 0) return `${m.on} with no first call`
    return null
  }

  /** A client tick before the heal: a link made or ended, a read and a call, each drawn; `tick` reads the world's tick. */
  tick(tick: () => number): void {
    const d = this.#draw
    if (d.chance(80)) this.#link(d)
    if (d.chance(150) && this.#reading < READS_MOST) this.#read(d)
    if (d.chance(150) && this.#calling < CALLS_MOST) this.#call(d, tick)
  }

  /** A resource drawn, a room and a row of it, and its lens once it is open. */
  #where(d: Draw): { resource: string, room: string, row: string, data: Lens | undefined } {
    const resource = d.chance(667) ? ROOMS : HALLS
    return { resource, room: JUDGED[d.below(JUDGED.length)] as string, row: KEYS[d.below(KEYS.length)] as string, data: this.#app.handleOf(resource)?.data as Lens | undefined }
  }

  #link(d: Draw): void {
    const { resource, room, row, data } = this.#where(d)
    const level = d.below(3)
    if (data === undefined) return
    if (this.#links.size === LINKS_MOST || (this.#links.size > 0 && d.chance(333))) {
      const [m, link] = [...this.#links][d.below(this.#links.size)] as [Mirror, Link]
      this.#links.delete(m)
      m.open = false
      link.disconnect()
      // A room's links share the room's selection.
      if (![...this.#links.keys()].some((x) => x.resource === m.resource && x.room === m.room)) this.#app.onEnd?.(m.resource, m.room)
      return
    }
    const m = new Mirror(`client ${this.#process}`, resource, level === 0 ? null : room, level === 2 ? row : null)
    this.mirrors.push(m)
    const lens = (level === 0 ? data : level === 1 ? data[room] : data[room][row]) as Lens
    this.#links.set(m, lens.connect((value, c) => {
      const red = m.open ? m.take(given(value, 2 - level), c) : `${m.on} called after its end`
      if (red !== null) this.#app.fault ??= `monitor: room-live: ${red}`
    }))
  }

  #read(d: Draw): void {
    const { resource, room, row, data } = this.#where(d)
    const one = d.chance(500)
    if (data === undefined) return
    const floor = (resource === ROOMS ? this.#judges.told(room)?.seq : undefined) ?? 0
    this.#reading++
    const told = (value: unknown, version?: string): void => {
      this.#reading--
      this.got.push({ process: this.#process, resource, room, row: one ? row : null, floor, value: given(value, one ? 0 : 1), version })
    }
    // A room has no one version to ask for.
    const read: PromiseLike<void> = one
      ? data[room][row].get({ version: true }).then((g: { value: unknown, version: string } | undefined) => { told(g?.value, g?.version) })
      : data[room].get().then(told)
    read.then(undefined, (e: unknown) => {
      this.#reading--
      this.#refused(e, `a read of ${resource} ${room}`)
    })
  }

  #call(d: Draw, tick: () => number): void {
    const data = this.#app.handleOf(HALLS)?.data as Lens | undefined
    const method = METHODS[d.below(METHODS.length)] as Method
    const hall = JUDGED[d.below(JUDGED.length)] as string, row = KEYS[d.below(KEYS.length)] as string
    if (data === undefined) return
    const v = this.#process * 1_000_000 + ++this.#v
    const before = this.#client.open.at(-1)
    const handle = (method === 'turn' ? data[hall][row] : data[hall])[method](v) as PromiseLike<{ saw: unknown, left: unknown }>
    const made = this.#client.open.at(-1)
    if (made === undefined || made === before) {
      this.#app.fault ??= `world: a call of ${method} on ${HALLS} ${hall} was refused at issue`
      handle.then(undefined, () => {})
      return
    }
    const c: Called = { process: this.#process, method, hall, row, v, stream: made.stream.id, answered: null, answer: null }
    this.calls.push(c)
    this.#calling++
    const over = (): void => {
      this.#calling--
      c.answered = tick()
    }
    handle.then((answer) => {
      over()
      c.answer = answer
    }, (e: unknown) => {
      over()
      const fe = this.#refused(e, `${method} on ${HALLS} ${hall}`)
      if (fe !== null) c.answer = { code: fe.code, outcome: fe.outcome }
    })
  }

  /** A read or a call refused: with a code a good ask may meet, the FeroError. */
  #refused(e: unknown, what: string): FeroError | null {
    const fe = e instanceof FeroError ? e : null
    if (fe !== null && ['bad-arg', 'bad-path', 'bad-shape', 'config', 'no-such-method', 'threw'].includes(fe.code)) this.#app.fault ??= `world: client ${this.#process}: ${what} was refused ${fe.code}: ${fe.message}`
    this.#app.fault ??= insideFault(this.#process, { isFeroError: fe !== null, code: fe?.code, outcome: fe?.outcome, hint: fe?.hint, text: String(e) }, what)
    return fe
  }
}

/** A room right after one whole write of its log: its rows, the write's records and the sequence of the last, 0 before any. */
interface State { readonly rows: Rows, readonly seq: number, readonly by: readonly Rec[] }

const statesOf = (fold: Fold, room: string): readonly State[] => {
  const out: State[] = [{ rows: new Map(), seq: 0, by: [] }]
  for (const by of writesOf(fold.bySlot.get(slotOfText(room)) ?? [])) {
    if (!by.some((r) => r.kind === 'change')) continue
    const rows = new Map((out.at(-1) as State).rows)
    for (const r of by) {
      const value = fold.rowAt(r.row as string, { epoch: 0, seq: r.seq })?.value
      if (value === undefined) rows.delete(r.rows[1] as string)
      else rows.set(r.rows[1] as string, value)
    }
    out.push({ rows, seq: (by.at(-1) as Rec).seq, by })
  }
  return out
}

/** What `grouped` must meet in 200 seeds beside the judged writes. */
export const ROOM_MUST: readonly string[] = [
  ...METHODS.map((m) => `${m} alone`), 'calls that read rows', 'links on the whole', 'links on a room', 'links on a row', 'links of a server', 'rooms shown', 'links still open',
  'rooms read', 'rooms read empty', 'rows read', 'rows read absent',
]

/** What a client did, for the monitors. */
export type Hands = Pick<Rooms, 'mirrors' | 'got' | 'calls'>

/** The first link still open that does not show the log's end, in words, or null: the heal waits until there is none. */
export const roomLate = (mirrors: readonly Mirror[], folds: ReadonlyMap<string, Fold>): string | null => {
  for (const m of mirrors) {
    if (!m.open) continue
    const end = new Map<string, unknown>()
    for (const [name, versions] of (folds.get(m.resource) as Fold).rows) {
      const value = versions.at(-1)?.value
      const [room, row] = name.split('/') as [string, string]
      if (value !== undefined && (m.room ?? room) === room && (m.row ?? row) === row) end.set(room, ((end.get(room) ?? new Map<string, unknown>()) as Map<string, unknown>).set(row, value))
    }
    if (text(m.rooms) !== text(end)) return `${m.on} ends with ${text(m.rooms)}, where the log leaves ${text(end)}`
  }
  return null
}

/** The three monitors over a seed: every client's `Rooms`, and the links of every server life. */
export const roomsHold = (folds: ReadonlyMap<string, Fold>, clients: readonly Hands[], servers: readonly Mirror[], counts: JudgeCounts): void => {
  const add = (what: string): void => { counts[what] = (counts[what] ?? 0) + 1 }
  const states = new Map([ROOMS, HALLS].flatMap((name) => JUDGED.map((room) => [`${name} ${room}`, statesOf(folds.get(name) as Fold, room)] as const)))
  alone(states, clients.flatMap((c) => c.calls), add)
  const mirrors = [...clients.flatMap((c) => c.mirrors), ...servers]
  const late = roomLate(mirrors, folds)
  if (late !== null) throw new MonitorRed('room-live', null, null, late)
  for (const m of mirrors) {
    add(m.who.startsWith('server') ? 'links of a server' : m.room === null ? 'links on the whole' : m.row === null ? 'links on a room' : 'links on a row')
    live(m, folds.get(m.resource) as Fold, states, add)
  }
  for (const g of clients.flatMap((c) => c.got)) {
    const of = states.get(`${g.resource} ${g.room}`) as readonly State[]
    const at = g.version === undefined ? null : readVersionText(g.version).seq
    const held = (s: State): unknown => (g.row === null ? s.rows : s.rows.get(g.row))
    if (!of.some((s, k) => (of[k + 1]?.seq ?? Infinity) > g.floor && (at === null || s.seq >= at) && text(held(s)) === text(g.value))) {
      throw new MonitorRed('room-read', g.process, null, `a get() of ${g.resource} ${g.room}${g.row === null ? '' : ` ${g.row}`} gave ${text(g.value)} at ${g.version ?? 'no version'}, told done at sequence ${g.floor} there before it, and its log never left that`)
    }
    add(`${g.row === null ? 'rooms read' : 'rows read'}${g.value !== undefined ? '' : g.row === null ? ' empty' : ' absent'}`)
  }
}

const alone = (states: ReadonlyMap<string, readonly State[]>, calls: readonly Called[], add: (what: string) => void): void => {
  const landed = new Set<Called>()
  /** The call a step's records are of: by the number its rows hold, or with none, an `empty` that was told these rows, or told nothing. */
  const callOf = (hall: string, by: readonly Rec[], before: Rows): Called | undefined => {
    const v = by.map((r) => (r.value as Wrote | undefined)?.v).find((x) => x !== undefined)
    if (v !== undefined) return calls.find((c) => c.v === v)
    const empties = calls.filter((c) => c.method === 'empty' && c.hall === hall && !landed.has(c))
    return empties.find((c) => c.answer !== null && 'saw' in c.answer && same(c.answer.saw, numbers(before))) ?? empties.find((c) => c.answer === null || ('code' in c.answer && c.answer.outcome === 'unknown'))
  }
  for (const hall of JUDGED) {
    const of = states.get(`${HALLS} ${hall}`) as readonly State[]
    of.forEach(({ rows, by, seq }, k) => {
      if (k === 0) return
      const before = (of[k - 1] as State).rows
      const c = callOf(hall, by, before)
      const red = (why: string): never => { throw new MonitorRed('alone', c?.process ?? null, null, `hall ${hall}, sequence ${seq}: ${why}`) }
      if (c === undefined || c.hall !== hall) return red(`a step that made ${text(rows)} of ${text(before)}, which no call there asked for`)
      const what = `${c.method}(${c.v})${c.method === 'turn' ? ` on ${c.row}` : ''}`
      if (landed.has(c)) red(`${what} lands again`)
      landed.add(c)
      const want = made(c, before)
      if (text(rows) !== text(want.rows)) red(`${what} left ${text(rows)}, where alone on ${text(before)} it leaves ${text(want.rows)}`)
      if (c.answer !== null && 'code' in c.answer) {
        if (c.answer.outcome === 'refused') red(`${what} was told refused, ${c.answer.code}`)
      } else if (c.answer !== null && (!same(c.answer.saw, want.saw) || !same(c.answer.left, want.left))) red(`${what} told ${show(c.answer)}, where alone it reads ${show(want.saw)} and leaves ${show(want.left)}`)
      add(`${c.method} alone`)
      if (before.size > 0) add('calls that read rows')
    })
  }
  for (const c of calls) {
    // `empty` of a hall with no rows writes nothing.
    if (landed.has(c) || c.answer === null || 'code' in c.answer || (c.method === 'empty' && same(c.answer.saw, []))) continue
    throw new MonitorRed('alone', c.process, null, `hall ${c.hall}: ${c.method}(${c.v}) was told done, and the log does not hold it`)
  }
}

const live = (m: Mirror, fold: Fold, states: ReadonlyMap<string, readonly State[]>, add: (what: string) => void): void => {
  const red = (why: string): never => { throw new MonitorRed('room-live', null, null, `${m.on}: ${why}`) }
  const own = (rows: Rows): unknown => (m.row === null ? rows : rows.get(m.row))
  const from = new Map<string, number>()
  for (const { room, rows, told } of m.shown) {
    const of = states.get(`${m.resource} ${room}`)
    if (of === undefined) return red(`showed ${room}, which nothing writes`)
    const top = Math.max(0, ...[...told.values()].map((seq) => seq ?? 0))
    const k = of.findIndex((s, i) => i >= (from.get(room) ?? 0) && s.seq >= top && text(own(s.rows)) === text(own(rows)))
    if (k < 0) return red(`showed ${room} as ${text(own(rows))} at sequence ${top}, which no whole write left there since what it showed before`)
    from.set(room, k)
    // A row's version is its own last record's, as that state has it.
    for (const [row, seq] of told) {
      const at = fold.rowAt(`${room}/${row}`, { epoch: 0, seq: (of[k] as State).seq })
      if (seq !== undefined && seq !== at?.seq) red(`showed ${room}.${row} at sequence ${seq}, where the log has it at ${at?.seq ?? 'none'}`)
    }
    add('rooms shown')
  }
  if (m.open) add('links still open')
}

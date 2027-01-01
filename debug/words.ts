// What the words of `fero debug` answer (debug/DESIGN.md 2.2), as plain values that go out as JSON:
// the command draws its text from them, and the studio its pictures. They are made of what the
// folders say (source.ts): the lines an ask left are one entry, and so is an ask that left none.
import { setTimeout as sleep } from 'node:timers/promises'
import { isDeepStrictEqual } from 'node:util'
import type { AskWrite, Guard } from '../client/src/codec/ask.ts'
import type { Step } from '../client/src/codec/change.ts'
import type { Outcome } from '../client/src/codec/record.ts'
import { readVersionText, versionText } from '../client/src/codec/version.ts'
import { depthOf } from '../client/src/shape.ts'
import { fromOf } from './again.ts'
import { type Kept, type Ran, keptOf, ranOf } from './calls.ts'
import type { RowWas } from './fork.ts'
import type { Found } from './front.ts'
import { isFree, turnedDown } from './judge.ts'
import { NotHere, type Place, begins, byMethod, keyOf } from './log.ts'
import { type Asked, type Asking, type Came, Servers } from './source.ts'
import { type Name, type Word, apart } from './tape.ts'
import { type Called, type Change, DONE, type End, type Made as Asks, type Op, type Read, type Try, askedFor, endOf, opOf, stepsOf, textOf } from './tries.ts'

export { NotHere }

/** One thing asked of a table, and all it left: a call, a write, or a row fero itself took away. */
export interface Entry extends End {
  /** Its name, the same each time it is listed. */
  readonly at: string
  /** Milliseconds since 1970. */
  readonly time: number
  readonly table: string
  /** The row, or the room, it was asked on; no step for a call on the whole table, and for a batch over rows of several rooms. */
  readonly row: readonly Step[]
  /** Who asked: a client; the server's own code, or a method of its; a deriver; fero itself. Null where no recording says. */
  readonly by: 'client' | 'server' | 'method' | 'deriver' | 'fero' | null
  /** The entry of the call in whose run it was asked. */
  readonly within: string | null
  /** The call, its method null where no recording names it; null for a write. */
  readonly call: Called | null
  /** The operation a write asked for; null for a batch, whose changes each have their own. */
  readonly op: Op | null
  /** The condition a write was under, as its writer gave it. */
  readonly if: unknown
  readonly changes: readonly Change[]
  /** `gone`: no recording says what came of it, or its server was over before it ended. Null: it has not ended. */
  readonly end: 'done' | 'refused' | 'gone' | null
  /** The row's version it left; null where it changed nothing. */
  readonly version: string | null
}

export interface List {
  /** The oldest first. */
  readonly entries: readonly Entry[]
  /** The time the recordings go back to, null with none: who asked before it is not known, and what changed nothing then is not listed. */
  readonly recorded: number | null
}

/** Which entries are asked for. */
export interface Which {
  /** One table, or every one the app opened: fero's own, whose names begin with `#`, are only listed by name. */
  readonly table?: string
  readonly row?: readonly Step[]
  /** Each of these is in the entry: its method, its row, a value, how it ended or why. */
  readonly words?: readonly string[]
  readonly last?: number
}

/** One step of an entry's story: by cause, its time by the clock of `server`, which is an address. */
export type Happened = { readonly server: string | null, readonly time: number | null } & (
  /** It came from its client, or from the server's own code; `copy` 1 and on was sent again. */
  | { readonly what: 'asked', readonly from: 'client' | 'server', readonly copy: number }
  /** To `server`, which leads the row, by the server `from`. */
  | { readonly what: 'passed on', readonly from: string | null, readonly copy: number }
  /** A method on a row ran once; on a clash `moved` is what changed what it had read. */
  | { readonly what: 'try', readonly n: number, readonly moved: readonly string[] } & Try
  | { readonly what: 'made' } & Asks
  | { readonly what: 'ended' } & End
  | { readonly what: 'logged', readonly term: number }
  /** That server has it on its own disk too. */
  | { readonly what: 'copied' }
  /** The server that passed it on had its answer. */
  | { readonly what: 'told' } & Pick<End, 'code' | 'reason'>)

export interface Story {
  readonly entry: Entry
  readonly steps: readonly Happened[]
  /** Of a call whose tries are not here: the files of when it began, which have gone, or room for all it was told. Null with nothing lacking. */
  readonly lacks: 'start' | 'room' | null
}

export interface Row {
  readonly at: string
  readonly table: string
  readonly row: readonly Step[]
  /** The row as the entry left it, and as it found it; undefined where there was none. */
  readonly value: unknown
  readonly before: unknown
  readonly version: string | null
  /** For each of its fields, the entry that gave it the value it has. */
  readonly fields: Readonly<Record<string, string>>
}

/** How often a watch looks for what is new, in ms: a server hands its recording on that often. */
const LOOK = 200
/** How long ago a call may have come that a watch sees end, in ms. */
const BEFORE = 60_000
/** How long after an ask came what it did is surely in its server's files, in ms: one with no line by then is `gone`. */
const SOON = 1000
/** How long after a call came the line of what it changed may take to be there, in ms, once the recording has that it is done: a busy disk is later with it. */
const LINE = 10_000
/** Codes from here on are fero's own (SHAPES 11.7): the client asks again and the app does not hear. */
const OWN = 140
/** How much of its methods' names a server says on a `methods-only`, in characters. */
const NAMES = 1000

/** A guard, as its writer gave it. */
const conditionOf = (g: Guard): unknown => {
  switch (g.kind) {
    case 'none': return null
    case 'version': return { version: textOf(g.version) }
    case 'equals': return { equals: g.value }
    case 'lock': return { lock: g.name }
    default: return { [g.kind]: true }
  }
}

const writesOf = (a: Came | undefined): AskWrite[] =>
  a === undefined || a.said.item === null ? [] : [a.said.item, ...a.said.more ?? []].flatMap((i) => (i.kind === 'write' ? [i.write] : []))

/** What the check said no to, a little after it was asked, on the rows of this ask's writes. */
const wordsOn = (servers: Servers, { name, came }: Asking): Word[] => came.flatMap((a) => {
  const rows = writesOf(a).map((w) => w.change.rows)
  return rows.length === 0 ? [] : servers.words(a, name.table, name.slot as number, SOON).filter((w) => rows.some((r) => isDeepStrictEqual(r, w.key)))
})

/** What an ask says of itself: who sent it, and what it asked. */
const saidBy = (servers: Servers, { name, came }: Asking): Pick<Entry, 'by' | 'within' | 'call' | 'op' | 'if'> => {
  const a = came.find((x) => x.from !== 'server') ?? came[0], [write, ...more] = writesOf(a)
  const run = a?.from === 'own' ? servers.runOf(a, name.table) : null
  const one = write !== undefined && more.length === 0 ? write : null
  return {
    by: a === undefined || a.from === 'server' ? null : a.said.numbers.mark === true ? 'deriver' : a.from === 'client' ? 'client' : run === null ? 'server' : 'method',
    within: run === null ? null : nameless(run),
    call: a === undefined || a.said.call === null ? null : { method: a.said.call.method, arg: a.said.call.arg },
    op: one === null ? null : opOf(one),
    if: one === null ? null : conditionOf(one.guard),
  }
}

const placed = ({ table, group, index, k }: Place): string => `${table}/${group}/${index}.${k}`
/** The name of an entry with no line in the log. */
const nameless = ({ table, slot, stream, number }: Name): string => `${table}/-/${slot ?? '-'}.${stream.toString(36)}.${number}`
/** A line's place, by the entry's name; null for one with none. */
const placeOf = (at: string): Place | null => {
  const m = /^(.*)\/(\d+)\/(\d+)\.(\d+)$/.exec(at)
  return m === null ? null : { table: m[1] as string, group: Number(m[2]), index: Number(m[3]), k: Number(m[4]) }
}

/** A table was asked for that these folders do not have; `tables` are those they do. */
export class NoTable extends NotHere {
  readonly tables: readonly string[]
  constructor(table: string, tables: readonly string[]) {
    super(`there is no ${table} here${tables.length === 0 ? '' : `: there is ${tables.join(', ')}`}`)
    this.tables = tables
  }
}

/** An entry, with what it was made of, and whether nothing more will be known of it. */
interface Made { readonly entry: Entry, readonly asking: Asking | null, readonly lines: readonly Asked[], readonly settled: boolean }

/** Whether what came at `time` was so long before the files were read, at `now`, that they have all there is of it. */
const isLate = (time: number, now: number, after = SOON): boolean => time < now - after

/** A line is there before the recording of who asked, and each thread hands its own on: what is not late is settled only once all that says is there. */
const madeOf = (entry: Entry, asking: Asking | null, lines: readonly Asked[], late: boolean): Made => {
  const { end, by, call } = entry
  return { entry, asking, lines, settled: end !== null && (late || by === 'fero' || by === 'method' || by === 'client' && (call === null || call.method !== null)) }
}

const isObject = (v: unknown): v is Readonly<Record<string, unknown>> => typeof v === 'object' && v !== null && !Array.isArray(v) && !(v instanceof Uint8Array)

/** The steps all of `rows` begin with. */
const common = (rows: readonly (readonly Step[])[]): readonly Step[] => {
  const [first = [], ...rest] = rows, n = first.findIndex((s, i) => rest.some((r) => r[i] !== s))
  return n < 0 ? first : first.slice(0, n)
}

/** What of `logged` and `loose`, each in order, stands where: one that left no line between the two of its slot that it came between, and there by its time. */
const inOrder = (logged: readonly Made[], loose: readonly Made[]): Made[] => {
  /** Where each slot's are in `logged`, and how many of them came before the last of `loose` looked at. */
  const slots = new Map<string, { readonly all: number[], by: number }>()
  const slotOf = ({ entry, asking }: Made): { readonly all: number[], by: number } => {
    const key = `${entry.table} ${asking?.name.slot}`, has = slots.get(key) ?? { all: [], by: 0 }
    slots.set(key, has)
    return has
  }
  for (const [i, m] of logged.entries()) slotOf(m).all.push(i)
  const before = (a: Made, b: Made): boolean => {
    const [x] = a.asking?.came ?? [], [y] = b.asking?.came ?? []
    return ((x === undefined || y === undefined ? null : apart(x.order, y.order)) ?? a.entry.time - b.entry.time) <= 0
  }
  const at = new Map<number, Made[]>()
  let n = 0
  for (const x of loose) {
    const slot = slotOf(x), { all } = slot
    while (slot.by < all.length && before(logged[all[slot.by] as number] as Made, x)) slot.by++
    while (n < logged.length && (logged[n] as Made).entry.time <= x.entry.time) n++
    const place = Math.min(Math.max(n, (all[slot.by - 1] ?? -1) + 1), all[slot.by] ?? logged.length)
    at.set(place, [...at.get(place) ?? [], x])
  }
  return [...logged, null].flatMap((m, i) => [...at.get(i) ?? [], ...m === null ? [] : [m]])
}

/** The entry of an ask that left `lines` in the log. */
const logged = (servers: Servers, lines: readonly [Asked, ...Asked[]], now: number): Made => {
  const [first] = lines, { name, came } = first, asking = name === null ? null : { name, came: [...came] }
  const changes: Change[] = [], outcomes: Outcome[] = []
  for (const { record } of lines) {
    const b = record.body
    if (b.kind === 'change') changes.push({ row: b.change.rows, type: b.change.type, path: b.change.path, value: b.change.value, op: null, version: versionText(0, record.seq) })
    if (b.kind === 'outcome') outcomes.push(b.outcome)
  }
  const said = saidBy(servers, asking ?? { name: { table: first.table, stream: 0n, number: 0, slot: null }, came: [] })
  const byFero = first.record.reason ?? null, taken = outcomes.some((o) => o.kind === 'call-taken'), refusal = outcomes.find((o) => o.kind === 'refusal')
  const call = said.call ?? (taken || byFero === null && byMethod(first.record) ? { method: null, arg: undefined } : null)
  const ended = call === null ? null : servers.ended(came)
  // The line that says a call was taken is there before the one of what it changed.
  const awaits = ended?.code === 0 && ended.wrote && changes.length === 0 && !outcomes.some((o) => o.kind === 'nothing'), late = isLate(first.time, now, awaits ? LINE : SOON)
  // The log keeps the code of a write that was refused when it was sent again, and the check's word is beside it if it was alone.
  const why = new Set(asking === null || refusal === undefined ? [] : wordsOn(servers, asking).filter((w) => w.code === refusal.code).map((w) => w.reason))
  const how = ended !== null ? endOf(ended.code, ended.value) : refusal !== undefined ? endOf(refusal.code, why.size === 1 ? [...why][0] : null) : { ...DONE, reason: byFero }
  return madeOf({
    ...said, ...how, call, at: placed(first), time: first.time, table: first.table,
    by: byFero === null ? said.by : 'fero',
    row: taken ? keyOf(first.record) : common(lines.map((l) => keyOf(l.record))),
    changes: changes.length > 0 || call !== null ? changes : askedFor(writesOf(came[0])),
    end: how.code !== null ? 'refused' : call === null || ended !== null && (late || !awaits) || changes.length > 0 && late ? 'done' : late && !servers.isUp(came) ? 'gone' : null,
    version: changes.at(-1)?.version ?? null,
  }, asking, lines, late)
}

/** The entry of an ask that left nothing in the log: `refused` where a recording says why. */
const unlogged = (servers: Servers, asking: Asking, refused: End | null, now: number): Made => {
  const { name, came } = asking, a = came.find((x) => x.from !== 'server') ?? came[0] as Came
  const ended = servers.ended(came), writes = askedFor(writesOf(a))
  // A call on a row leaves a line, whose place is its name: it is waited for.
  const late = isLate(a.time, now, ended?.code === 0 && ended.wrote ? LINE : SOON)
  const end = ended !== null && (late || a.said.rows.length === 0) ? endOf(ended.code, ended.value) : refused, how = end ?? DONE
  return madeOf({
    ...saidBy(servers, asking), ...how, at: nameless(name), time: a.time, table: name.table,
    row: a.said.call === null ? common(writes.map((c) => c.row)) : a.said.rows,
    changes: writes, version: null,
    end: how.code !== null ? 'refused' : end !== null ? 'done' : late && (a.said.call === null || !servers.isUp(came)) ? 'gone' : null,
  }, asking, [], late)
}

/** Why each of `asks`, which left no line, was refused: by what the server that passed it on was told, by the table's methods, by the check's word, or by the row as it was. */
const refusals = (servers: Servers, asks: readonly Asking[], now: number): Map<Asking, End> => {
  const out = new Map<Asking, End>(), used = new Set<string>(), judged = new Map<string, Asking[]>()
  const checked = (x: Asking): void => {
    const word = wordsOn(servers, x).find((w) => !used.has(w.id))
    if (word === undefined) return
    used.add(word.id)
    out.set(x, endOf(word.code, word.reason))
  }
  for (const x of asks) {
    const told = servers.heard(x.came).find((h) => h.what === 'told' && h.code !== 0 && h.code < OWN), client = x.came.find((a) => a.from === 'client')
    if (told?.what === 'told') out.set(x, endOf(told.code, told.reason))
    if (told !== undefined || x.came[0]?.said.call !== null) continue
    // The server a client's write comes to refuses it itself where the table has methods (`write-surface.14`).
    const methods = client === undefined ? null : servers.methodsOf(client, x.name.table)
    if (methods !== null) out.set(x, { ...DONE, code: 'methods-only', reason: methods.slice(0, NAMES) })
    else if (writesOf(x.came[0]).every(isFree)) checked(x)
    // All it may have gone by is there a little later.
    else if (isLate(x.came[0].time, now)) judged.set(x.name.table, [...judged.get(x.name.table) ?? [], x])
  }
  // The check is asked of what the leader would take, so a word of its that is left is of a write the row did not stop.
  for (const [table, all] of judged) {
    const was = servers.histories(table, all.flatMap((x) => writesOf(x.came[0]).map((w) => w.change.rows)))
    const rest = all.filter((x) => {
      const code = turnedDown(writesOf(x.came[0]), (key) => servers.then(x.came, was.get(JSON.stringify(key)) ?? []))
      if (code !== null) out.set(x, { ...DONE, code })
      return code === null
    })
    rest.forEach(checked)
  }
  return out
}

/** Whether an entry is about `row`: it was asked on it, or on a part of its room and changed it. */
const about = (e: Entry, row: readonly Step[]): boolean => begins(e.row, row) || e.changes.some((c) => begins(c.row, row))

/** What a word is looked for in: the entry's own names and values, never its fields' names. */
const heldBy = (e: Entry): string => {
  const words: string[] = []
  const walk = (x: unknown): void => {
    if (typeof x === 'object' && x !== null && !(x instanceof Uint8Array)) for (const [k, v] of Object.entries(x)) { if (!Array.isArray(x)) words.push(k); walk(v) }
    else if (x !== undefined && x !== null) words.push(String(x))
  }
  for (const x of [e.table, e.row, e.by, e.call?.method, e.call?.arg, e.op?.name, e.op?.value, e.end, e.code, e.reason, e.returned]) walk(x)
  for (const c of e.changes) for (const x of [c.type, c.row, c.path, c.value, c.op?.name, c.op?.value]) walk(x)
  return words.join('\n').toLowerCase()
}

/** A debugger on servers' folders, stopped or running. */
export class Folders {
  readonly #servers: Servers
  /** The entries given out with no line, by their names: where each is in a recording is not in its name. */
  readonly #loose = new Map<string, Made>()
  /** When the folders were last read. */
  #read = 0

  constructor(roots: readonly string[]) {
    this.#servers = new Servers(roots)
    this.more()
  }

  /** Reads what is new since the last look. */
  more(): void {
    this.#read = Date.now()
    this.#servers.more()
  }

  list(which: Which = {}): List {
    const { last } = which, fits = this.#fits(which)
    let made: Made[]
    for (let size = last === undefined ? undefined : 2 * last + 8; ; size = (size as number) * 4) {
      const { all, whole } = this.#made(which, size === undefined ? {} : { last: size })
      made = all.filter(fits)
      if (last === undefined) break
      const cut = made.slice(-last)
      // A call's first line, which names its entry, may be before the lines looked at.
      if (whole || made.length > last && !cut.some(({ lines: [l] }) => l !== undefined && l.name !== null && byMethod(l.record))) {
        made = cut
        break
      }
    }
    return { entries: made.map((m) => m.entry), recorded: this.#servers.recorded }
  }

  /** Whether an entry has the words asked for; throws for a table that is not here. */
  #fits({ table, words = [] }: Which): (m: Made) => boolean {
    const has = this.#servers.tables, want = words.map((w) => w.toLowerCase())
    if (table !== undefined && !has.includes(table)) throw new NoTable(table, has.filter((t) => !t.startsWith('#')))
    const { recorded } = this.#servers
    // Of a call from before the recordings the log has only that one was taken, apart from what it changed.
    const isBare = ({ entry: e, asking }: Made): boolean => e.end === 'gone' && e.call?.method === null && asking?.came.length === 0 && e.time < (recorded ?? Infinity)
    return (m) => !isBare(m) && (want.length === 0 || want.every((w) => heldBy(m.entry).includes(w)))
  }

  /** The entries, in order, of the lines in `span`, or of all; with `loose`, and of what came since the first of them and left none. `whole` when there are no lines before. */
  #made({ table, row }: Which, span: { readonly last?: number, readonly since?: number } = {}, loose = true): { all: Made[], whole: boolean } {
    // What a call on a room did to a row of it is found by the call's own line, which names the room.
    const ask = { ...(table === undefined ? {} : { table }), ...(row === undefined || row.length === 0 ? {} : { row: row.slice(0, 1) }) }
    const lines = this.#servers.lines({ ...ask, ...span }), whole = span.since === undefined && lines.length < (span.last ?? Infinity)
    const kinds = new Map<string, [Asked, ...Asked[]]>(), names = new Set<string>()
    for (const l of lines) {
      if (l.record.body.kind === 'mark' || table === undefined && l.table.startsWith('#')) continue
      const key = l.name === null ? placed(l) : nameless(l.name), has = kinds.get(key)
      if (l.name !== null) names.add(key)
      if (has === undefined) kinds.set(key, [l])
      else has.push(l)
    }
    const made = [...kinds.values()].map((ls) => logged(this.#servers, ls, this.#read))
    const all = loose ? inOrder(made, this.#unlogged(span.since ?? (whole ? 0 : (lines[0] as Asked).time), names, ask)) : made
    return { all: row === undefined ? all : all.filter(({ entry }) => about(entry, row)), whole }
  }

  /** The entries of what came since then and is none of `names`, which are in the log. */
  #unlogged(since: number, names: ReadonlySet<string>, { table, row }: Which): Made[] {
    const rows = (a: Came): (readonly Step[])[] => (a.said.call === null ? writesOf(a).map((w) => w.change.rows) : [a.said.rows])
    const asks = this.#servers.asks(since, table)
      .filter(({ name, came: [a] }) => !names.has(nameless(name)) && (table !== undefined || !name.table.startsWith('#')) && (a as Came).said.numbers.mark !== true && (row === undefined || rows(a as Came).some((r) => begins(r, row))))
      .sort((a, b) => (a.came[0] as Came).time - (b.came[0] as Came).time)
    const why = refusals(this.#servers, asks, this.#read), made = asks.map((x) => unlogged(this.#servers, x, why.get(x) ?? null, this.#read))
    for (const x of made) this.#loose.set(x.entry.at, x)
    return made
  }

  /** The entry named `at`. */
  #find(at: string): Made {
    const place = placeOf(at), had = this.#loose.get(at)
    if (had?.settled === true) return had
    // One with no line then may have one now, and is known by its ask's name still.
    const found = place === null
      ? this.#made({ table: at.slice(0, at.lastIndexOf('/-/')) }, had === undefined ? {} : { since: had.entry.time - SOON }).all.find(({ asking }) => asking !== null && nameless(asking.name) === at)
      : this.#made({ table: place.table, row: this.#servers.keyAt(place).slice(0, 1) }, {}, false).all.find((m) => m.entry.at === at)
    if (found === undefined) throw new NotHere(`there is no entry ${at} in these folders`)
    return found
  }

  /** A row the entry changed, or saw: the last that is under `of`, if that is given. */
  row(at: string, of: readonly Step[] = []): Row {
    const { entry: { table }, lines } = this.#find(at), on = lines.filter((l) => begins(keyOf(l.record), of)), last = on.findLast((l) => l.record.body.kind === 'change') ?? on[0]
    if (last === undefined) throw new NotHere(`${at} left nothing in the log${lines.length === 0 ? '' : ` of ${of.join(' ')}`}, so no row is as it left it`)
    const key = keyOf(last.record), { row } = this.#servers.row(last), fields: Record<string, string> = {}
    const first = lines.find(({ record: r }) => r.body.kind === 'change' && isDeepStrictEqual(keyOf(r), key)) ?? last
    const changes = this.#made({ table, row: key }, {}, false).all
      .flatMap((m) => m.lines.filter(({ record: r }) => r.body.kind === 'change' && isDeepStrictEqual(keyOf(r), key)).map((line) => ({ line, by: m.entry.at })))
      .filter(({ line: l }) => l.index < last.index || l.index === last.index && l.k <= last.k)
      .sort((a, b) => a.line.index - b.line.index || a.line.k - b.line.k)
    const left = new Set(isObject(row) ? Object.keys(row) : [])
    for (const { line, by } of [...changes].reverse()) {
      if (left.size === 0) break
      const was = this.#servers.row(line), now = was.row as Readonly<Record<string, unknown>>, then = isObject(was.prev) ? was.prev : {}
      for (const f of left) if (!(f in then) || !isDeepStrictEqual(then[f], now[f])) { fields[f] = by; left.delete(f) }
    }
    const newest = changes.at(-1)
    return { at, table, row: key, value: row, before: this.#servers.row(first).prev, version: newest === undefined || row === undefined ? null : versionText(0, newest.line.record.seq), fields }
  }

  /** What became of an entry, step by step. */
  show(at: string): Story {
    const { entry, asking, lines } = this.#find(at), line = lines.findLast((l) => l.record.body.kind === 'change') ?? lines[0]
    const came = asking?.came ?? [], heard = line === undefined ? this.#servers.heard(came) : this.#servers.story(line)
    const steps: Happened[] = [], after: Happened[] = [], ran = asking === null || entry.call === null ? null : this.#servers.found(asking.name, came)
    const where = heard.find((h) => h.what === 'ended')?.server ?? heard.findLast((h) => h.what === 'asked' || h.what === 'passed on')?.server ?? null
    for (const h of heard) {
      const { server, time } = h
      if (h.what === 'asked') steps.push({ ...h, from: h.from === 'own' ? 'server' : h.from })
      else if (h.what === 'told') { const { code, reason } = endOf(h.code, h.reason); after.push({ what: 'told', server, time, code, reason }) }
      else if (h.what !== 'ended') steps.push(h)
      else {
        if (ran !== null && 'call' in ran) steps.push(...stepsOf(ran.call, where, (t, next) => this.#moved(entry, t, next)))
        steps.push({ what: 'ended', server, time, ...endOf(h.code, h.value) })
      }
    }
    return { entry, steps: [...steps, ...after], lacks: ran !== null && 'lacks' in ran ? ran.lacks : null }
  }

  /** The entries that changed a row between two tries that read it. */
  #moved({ table, row }: Entry, t: Try, next: Try | undefined): string[] {
    if (t.end !== 'clash' || next === undefined) return []
    const seqOf = (r: Read | undefined): number => (typeof r?.version === 'string' ? readVersionText(r.version).seq : 0)
    const spans = next.reads.map((now) => ({ key: now.row, from: seqOf(t.reads.find((r) => isDeepStrictEqual(r.row, now.row))), to: seqOf(now) })).filter((x) => x.from < x.to)
    return this.#made({ table, row: row.slice(0, 1) }, {}, false).all
      .filter((m) => m.lines.some(({ record: r }) => spans.some((x) => r.body.kind === 'change' && r.seq > x.from && r.seq <= x.to && isDeepStrictEqual(keyOf(r), x.key))))
      .map((m) => m.entry.at)
  }

  /** The call of an entry, as it ran. */
  #ran(at: string): { entry: Entry } & Extract<Found, { call: unknown }> {
    const { entry, asking } = this.#find(at), found = asking === null || entry.call === null ? null : this.#servers.found(asking.name, asking.came)
    if (entry.call === null) throw new NotHere(`${at} is a write: only a call runs again`)
    if (found === null || 'lacks' in found) throw new NotHere(`the recording does not have all of ${at}: ${found?.lacks === 'start' ? 'its files of when the call began have gone' : found?.lacks === 'room' ? 'the call was told more than it has room for' : 'no server here ran it'}`)
    return { entry, ...found }
  }

  /** The rows under `key` as an entry found them: one that it, or what it asked, changed is as it was right before; another as the log had it when the entry came. Null where the log does not go back to them. */
  #before({ at, table, time }: Entry, key: readonly Step[]): RowWas[] | null {
    const rows = this.#servers.rowsAt(table, key, time), was = new Map(rows?.map((r) => [JSON.stringify(r[0]), r])), mine = new Set<string>()
    if (rows === null) return null
    for (const { entry, lines } of this.#made({ table, row: key }, {}, false).all) if (entry.at === at || entry.within === at) for (const l of lines) {
      const of = keyOf(l.record), name = JSON.stringify(of)
      if (l.record.body.kind !== 'change' || !begins(of, key) || mine.has(name)) continue
      mine.add(name)
      const { prev } = this.#servers.row(l)
      if (prev === undefined) was.delete(name)
      else was.set(name, [of, prev])
    }
    return [...was.values()]
  }

  /** Runs the call again with what the app's `file` gives its table now. A row that it goes by now and did not read then is given it as it was. */
  async run(at: string, file: string): Promise<Ran> {
    const { entry, ...found } = this.#ran(at), depth = depthOf(found.call.rows)
    return ranOf(found.call, fromOf(found), file, (key) => this.#before(entry, key.slice(0, depth)))
  }

  /** The call as a file keeps it, each value under a name in `hide` hidden. `file` is the app's, with the code the call ran with. */
  async save(at: string, file: string, hide: readonly string[] = []): Promise<Kept> { return keptOf(fromOf(this.#ran(at)), file, hide) }

  /** Each entry that ends from now on, once it has, until `stop`. */
  async * watch(which: Omit<Which, 'last'>, stop: AbortSignal): AsyncGenerator<Entry> {
    const fits = this.#fits(which)
    for (let since = Date.now() - BEFORE, given: ReadonlySet<string> | null = null; !stop.aborted;) {
      this.more()
      const ended = new Set<string>(), fresh: Entry[] = []
      // A line may be there to read a little after its time.
      let from = Date.now() - 2 * SOON
      for (const m of this.#made(which, { since }).all) {
        const { entry, asking } = m, name = asking === null ? entry.at : nameless(asking.name)
        if (m.settled) ended.add(name)
        else from = Math.min(from, entry.time)
        if (ended.has(name) && given !== null && !given.has(name) && fits(m)) fresh.push(entry)
      }
      [since, given] = [Math.max(since, from), ended]
      yield* fresh
      await sleep(LOOK, undefined, { signal: stop }).catch(() => {})
    }
  }

  close(): void { this.#servers.close() }
}

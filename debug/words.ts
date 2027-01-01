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
import type { Found } from './front.ts'
import { type Place, begins, byMethod, keyOf } from './log.ts'
import { type Asked, type Asking, type Came, Servers } from './source.ts'
import type { Name } from './tape.ts'
import { type Called, type Change, DONE, type End, type Made as Asks, type Read, type Try, askedFor, endOf, stepsOf, textOf } from './tries.ts'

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
  /** The operation a write asked for, where it did not say the value itself: `incr`, 2. */
  readonly op: { readonly name: string, readonly value: unknown } | null
  /** The condition a write was under, as its writer gave it. */
  readonly if: unknown
  readonly changes: readonly Change[]
  /** `gone`: it left nothing in the log, and no recording says why. Null: it has not ended. */
  readonly end: 'done' | 'refused' | 'gone' | null
  /** The row's version it left; null where it changed nothing. */
  readonly version: string | null
}

export interface List {
  /** The oldest first. */
  readonly entries: readonly Entry[]
  /** The time the recordings go back to, null with none: who asked before it is not known, and what was refused then is not listed. */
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
  /** The row right after the entry and right before it; undefined where there was none. */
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
/** Codes from here on are fero's own (SHAPES 11.7): the client asks again and the app does not hear. */
const OWN = 140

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

/** What an ask says of itself: who sent it, and what it asked. */
const saidBy = (servers: Servers, { name, came }: Asking): Pick<Entry, 'by' | 'within' | 'call' | 'op' | 'if'> => {
  const a = came.find((x) => x.from !== 'server') ?? came[0], [write, ...more] = writesOf(a)
  const run = a?.from === 'own' ? servers.runOf(a, name.table) : null
  const one = write !== undefined && more.length === 0 ? write : null
  return {
    by: a === undefined || a.from === 'server' ? null : a.said.numbers.mark === true ? 'deriver' : a.from === 'client' ? 'client' : run === null ? 'server' : 'method',
    within: run === null ? null : nameless(run),
    call: a === undefined || a.said.call === null ? null : { method: a.said.call.method, arg: a.said.call.arg },
    op: one?.op === undefined ? null : { name: one.op.kind === 'bounded' || one.op.kind === 'add' ? 'incr' : one.op.kind, value: one.change.value },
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
export class NoTable extends Error {
  readonly tables: readonly string[]
  constructor(table: string, tables: readonly string[]) {
    super(`there is no ${table} here${tables.length === 0 ? '' : `: there is ${tables.join(', ')}`}`)
    this.tables = tables
  }
}

/** An entry, with what it was made of. */
interface Made { readonly entry: Entry, readonly asking: Asking | null, readonly lines: readonly Asked[] }

/** Whether what came at `time` was so long ago that each server's files have all there is of it. */
const isLate = (time: number): boolean => time < Date.now() - SOON

/** Whether nothing more will be known of an entry: a line is there before the recording of who asked, and each thread hands its own on. */
const settled = ({ end, by, call, time }: Entry): boolean => end !== null && (isLate(time) || by === 'fero' || by === 'method' || by === 'client' && (call === null || call.method !== null))

const isObject = (v: unknown): v is Readonly<Record<string, unknown>> => typeof v === 'object' && v !== null && !Array.isArray(v) && !(v instanceof Uint8Array)

/** The steps all of `rows` begin with. */
const common = (rows: readonly (readonly Step[])[]): readonly Step[] => {
  const [first = [], ...rest] = rows, n = first.findIndex((s, i) => rest.some((r) => r[i] !== s))
  return n < 0 ? first : first.slice(0, n)
}

/** The entry of an ask that left `lines` in the log. */
const logged = (servers: Servers, lines: readonly [Asked, ...Asked[]]): Made => {
  const [first] = lines, { name, came } = first, asking = name === null ? null : { name, came: [...came] }
  const changes: Change[] = [], outcomes: Outcome[] = []
  for (const { record } of lines) {
    const b = record.body
    if (b.kind === 'change') changes.push({ row: b.change.rows, type: b.change.type, path: b.change.path, value: b.change.value, version: versionText(0, record.seq) })
    if (b.kind === 'outcome') outcomes.push(b.outcome)
  }
  const said = saidBy(servers, asking ?? { name: { table: first.table, stream: 0n, number: 0, slot: null }, came: [] })
  const byFero = first.record.reason ?? null, taken = outcomes.some((o) => o.kind === 'call-taken'), refusal = outcomes.find((o) => o.kind === 'refusal')
  const call = said.call ?? (taken || byFero === null && byMethod(first.record) ? { method: null, arg: undefined } : null)
  const ended = call === null ? null : servers.ended(came)
  const how = ended !== null ? endOf(ended.code, ended.value) : refusal !== undefined ? endOf(refusal.code, null) : { ...DONE, reason: byFero }
  return {
    asking, lines,
    entry: {
      ...said, ...how, call, at: placed(first), time: first.time, table: first.table,
      by: byFero === null ? said.by : 'fero',
      row: taken ? keyOf(first.record) : common(lines.map((l) => keyOf(l.record))),
      changes: changes.length > 0 || call !== null ? changes : askedFor(writesOf(came[0])),
      end: how.code !== null ? 'refused' : call === null || ended !== null || changes.length > 0 && isLate(first.time) ? 'done' : came.length === 0 && isLate(first.time) ? 'gone' : null,
      version: changes.at(-1)?.version ?? null,
    },
  }
}

/** The entry of an ask that left nothing in the log: `refused` where a recording says why. */
const unlogged = (servers: Servers, asking: Asking, refused: End | null): Made => {
  const { name, came } = asking, a = came.find((x) => x.from !== 'server') ?? came[0] as Came
  const ended = servers.ended(came), writes = askedFor(writesOf(a)), late = isLate(a.time)
  // A call on a row leaves a line, whose place is its name: it is waited for.
  const end = ended !== null && (late || a.said.rows.length === 0) ? endOf(ended.code, ended.value) : refused, how = end ?? DONE
  return {
    asking, lines: [],
    entry: {
      ...saidBy(servers, asking), ...how, at: nameless(name), time: a.time, table: name.table,
      row: a.said.call === null ? common(writes.map((c) => c.row)) : a.said.rows,
      changes: writes, version: null,
      end: how.code !== null ? 'refused' : end !== null ? 'done' : late ? 'gone' : null,
    },
  }
}

/** Why each of `asks`, which left no line, was refused, where a recording says: what the server that passed it on was told, or the check's word. */
const refusals = (servers: Servers, asks: readonly Asking[]): Map<Asking, End> => {
  const out = new Map<Asking, End>(), used = new Set<string>()
  const writes = asks.filter(({ came }) => came[0]?.said.call === null)
  for (const x of asks) {
    const told = servers.heard(x.came).find((h) => h.what === 'told' && h.code !== 0 && h.code < OWN)
    if (told?.what === 'told') out.set(x, endOf(told.code, told.reason))
  }
  // A condition that fails is judged before the check is asked, so a check's word is first of a write with none.
  for (const free of [true, false]) for (const x of writes) {
    if (out.has(x) || (writesOf(x.came[0]).every((w) => w.guard.kind === 'none')) !== free) continue
    for (const a of x.came) {
      const rows = writesOf(a).map((w) => w.change.rows)
      const word = servers.words(a, x.name.slot as number, SOON).find((w) => rows.some((r) => isDeepStrictEqual(r, w.key)) && !used.has(w.id))
      if (word === undefined) continue
      used.add(word.id)
      out.set(x, endOf(word.code, word.reason))
      break
    }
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
  for (const c of e.changes) for (const x of [c.type, c.row, c.path, c.value]) walk(x)
  return words.join('\n').toLowerCase()
}

/** A debugger on servers' folders, stopped or running. */
export class Folders {
  readonly #servers: Servers
  /** The entries given out with no line, by their names: where each is in a recording is not in its name. */
  readonly #loose = new Map<string, Made>()

  constructor(roots: readonly string[]) {
    this.#servers = new Servers(roots)
    this.more()
  }

  /** Reads what is new since the last look. */
  more(): void { this.#servers.more() }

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
    return ({ entry }) => want.length === 0 || want.every((w) => heldBy(entry).includes(w))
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
    const made = [...kinds.values()].map((ls) => logged(this.#servers, ls)), all: Made[] = []
    // Beside the log's own order they stand where their servers' clocks put them.
    let n = 0
    for (const x of loose ? this.#unlogged(span.since ?? (whole ? 0 : (lines[0] as Asked).time), names, ask) : []) {
      while (n < made.length && (made[n] as Made).entry.time <= x.entry.time) all.push(made[n++] as Made)
      all.push(x)
    }
    while (n < made.length) all.push(made[n++] as Made)
    return { all: row === undefined ? all : all.filter(({ entry }) => about(entry, row)), whole }
  }

  /** The entries of what came since then and is none of `names`, which are in the log. */
  #unlogged(since: number, names: ReadonlySet<string>, { table, row }: Which): Made[] {
    const rows = (a: Came): (readonly Step[])[] => (a.said.call === null ? writesOf(a).map((w) => w.change.rows) : [a.said.rows])
    const asks = this.#servers.asks(since, table)
      .filter(({ name, came: [a] }) => !names.has(nameless(name)) && (table !== undefined || !name.table.startsWith('#')) && (a as Came).said.numbers.mark !== true && (row === undefined || rows(a as Came).some((r) => begins(r, row))))
      .sort((a, b) => (a.came[0] as Came).time - (b.came[0] as Came).time)
    const why = refusals(this.#servers, asks), made = asks.map((x) => unlogged(this.#servers, x, why.get(x) ?? null))
    for (const x of made) this.#loose.set(x.entry.at, x)
    return made
  }

  /** The entry named `at`. */
  #find(at: string): Made {
    const place = placeOf(at), key = place === null ? [] : this.#servers.keyAt(place)
    const found = place === null
      ? this.#loose.get(at) ?? this.#made({ table: at.slice(0, at.lastIndexOf('/-/')) }).all.find((m) => m.entry.at === at)
      : this.#made({ table: place.table, row: key.slice(0, 1) }, {}, false).all.find((m) => m.entry.at === at)
    if (found === undefined) throw new Error(`there is no entry ${at} in these folders`)
    return found
  }

  row(at: string): Row {
    const { entry: { table }, lines } = this.#find(at), last = lines.findLast((l) => l.record.body.kind === 'change') ?? lines[0]
    if (last === undefined) throw new Error(`${at} left nothing in the log, so no row is as it left it`)
    const key = keyOf(last.record), { row, prev } = this.#servers.row(last), fields: Record<string, string> = {}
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
    return { at, table, row: key, value: row, before: prev, version: newest === undefined || row === undefined ? null : versionText(0, newest.line.record.seq), fields }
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
    if (entry.call === null) throw new Error(`${at} is a write: only a call runs again`)
    if (found === null || 'lacks' in found) throw new Error(`the recording does not have all of ${at}: ${found?.lacks === 'start' ? 'its files of when the call began have gone' : found?.lacks === 'room' ? 'the call was told more than it has room for' : 'no server here ran it'}`)
    return { entry, ...found }
  }

  /** Runs the call again with what the app's `file` gives its table now. A row that it reads now and did not then is given it as the log had it when the call came. */
  async run(at: string, file: string): Promise<Ran> {
    const { entry: { table, time }, ...found } = this.#ran(at), depth = depthOf(found.call.rows)
    return ranOf(found.call, fromOf(found), file, (key) => this.#servers.rowsAt(table, key.slice(0, depth), time))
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
        if (settled(entry)) ended.add(name)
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

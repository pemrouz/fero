// What a debugger asks of servers' folders (debug/DESIGN.md 2.2): the lines of their log with who
// asked for each, what came and left no line, one ask's story, and a row as it was. All of them are
// reads, and the servers, if they run, do not know.
import type { Step } from '../client/src/codec/change.ts'
import type { LogRecord } from '../client/src/codec/record.ts'
import { slotOfStep } from '../client/src/codec/slot.ts'
import { Folder, peerOf } from './disk.ts'
import type { Found } from './front.ts'
import { type Ask, type Line, Log, NotHere, type Place, type RowAt, type Was, byMethod, keyOf, removesRow } from './log.ts'
import { type Arrival, type Ended, type Name, Recording, type Word, type Writer, apart, namesOf } from './tape.ts'

/** A line; what names the ask that made it; that ask's copies that came; and who asked: the first of them. None, and null, where no recording says. */
export interface Asked extends Line { readonly name: Name | null, readonly came: readonly Came[], readonly asked: Arrival | null }

/** One server's folder, and the recording in it. */
interface Server { readonly folder: Folder, readonly recording: Recording }
/** A copy of an ask, and the folder of the server it came to. */
export interface Came extends Arrival { readonly at: Server }

/** An ask by its copies that came, the first made first. */
export interface Asking { readonly name: Name, readonly came: Came[] }

/**
 * One step of an ask's story, by cause and never by comparing two servers' clocks: `time` is by
 * `server`'s own, and null where nothing there says when. `server` is its address, or its folder
 * where its settings are not there, and null where none given is the one.
 */
export type Happened =
  /** A copy of it came to a server from its own code or a client: 0 the first, then each resend. */
  | { readonly what: 'asked', readonly server: string, readonly time: number, readonly from: 'own' | 'client', readonly copy: number }
  /** That server passed the copy on to the one it took for the leader; where no folder shows the copy it came from, `from` is null. */
  | { readonly what: 'passed on', readonly server: string, readonly time: number, readonly from: string | null, readonly copy: number }
  /** And was told this, its code 0 for done. */
  | { readonly what: 'told', readonly server: string, readonly time: number, readonly code: number, readonly reason: string | null }
  /** The method it calls ended there: its code is 0 and `value` what it returned, or why it refused. */
  | { readonly what: 'ended', readonly server: string, readonly time: number, readonly code: number, readonly value: unknown }
  /** The leader put it in the log. */
  | { readonly what: 'logged', readonly server: string | null, readonly time: number, readonly term: number }
  /** A server wrote it on its own disk, from a leader's frame, maybe a later leader's; `time` is null where its recording does not say. */
  | { readonly what: 'copied', readonly server: string, readonly time: number | null }

/** The name a record shares with each copy of the ask that made it; null for one this version steps over. */
const nameOf = (table: string, { body }: LogRecord, key: readonly Step[]): Name | null =>
  body.kind === 'skipped' ? null : { table, stream: body.numbers.stream, number: body.numbers.number, slot: body.kind === 'mark' ? body.slot : slotOfStep(key[0] as Step) }

/** What the clocks of two servers of one folder may differ by, each its thread's last tick, in ms: less than any client waits to send a write again. */
const SKEW = 500

/** The folders of one cluster's servers, or some of them, stopped or running. One folder may be of several servers of one computer. */
export class Servers {
  readonly #servers: readonly Server[]
  readonly #log: Log
  /** What methods wrote to one row in one tick: their lines' places, and their calls. */
  readonly #ticks = new Map<string, { places: string[], calls: Writer[] }>()

  constructor(roots: readonly string[]) {
    this.#servers = roots.map((r) => {
      const folder = new Folder(r)
      return { folder, recording: new Recording(r, (id) => folder.tableOf(id)) }
    })
    this.#log = new Log(this.#servers.map((s) => s.folder))
  }

  /** Reads what is new since the last look. */
  more(): void {
    this.#log.more()
    this.#ticks.clear()
    for (const s of this.#servers) s.recording.more()
  }

  /** The tables found, by name. */
  get tables(): string[] { return [...new Set(this.#servers.flatMap((s) => s.folder.copies.map((c) => c.table)))].sort() }

  /** The time all the recordings go back to; null where one of the folders has none. */
  get recorded(): number | null {
    const from = Math.max(...this.#servers.map((s) => s.recording.from))
    return from === Infinity ? null : from
  }

  lines(ask: Ask = {}): Asked[] {
    return this.#log.lines(ask).map((l) => {
      const name = this.#askOf(l), came = this.came(name, l.time)
      return { ...l, name, came, asked: came.find((a) => a.from !== 'server') ?? null }
    })
  }

  row(at: Place): RowAt { return this.#log.row(at) }

  /** The rows of `table` under `key` as the lines taken by `time` left them; null where the folders do not go back to them. */
  rowsAt(table: string, key: readonly Step[], time: number): (readonly [readonly Step[], unknown])[] | null {
    try {
      return this.#log.rowsAt(table, key, time)
    } catch (e) {
      if (e instanceof NotHere) return null
      throw e
    }
  }

  /** The key a line is about. */
  keyAt(at: Place): readonly Step[] { return this.#log.keyAt(at) }

  /** Each write and call of `table`, or of any, that came from `since` on, one for each slot it is of. */
  asks(since: number, table?: string): Asking[] {
    const all = new Map<string, Asking>()
    for (const at of this.#servers) for (const { table: of, arrival } of at.recording.asks(since)) {
      if (table !== undefined && of !== table) continue
      for (const name of namesOf(of, arrival.said)) {
        const key = `${of} ${name.slot} ${name.stream} ${name.number}`
        const has = all.get(key) ?? { name, came: [] }
        has.came.push({ ...arrival, at })
        all.set(key, has)
      }
    }
    for (const { came } of all.values()) came.sort((a, b) => a.copy - b.copy)
    return [...all.values()]
  }

  /** Each copy of the ask `name`, on every recording about `time`, the first made first. */
  came(name: Name | null, time: number): Came[] {
    if (name === null) return []
    return this.#servers.flatMap((at) => at.recording.arrivals(name, time).map((a) => ({ ...a, at }))).sort((a, b) => a.copy - b.copy)
  }

  /** What the folders show of an ask, from who asked to how it ended. */
  heard(came: readonly Came[]): Happened[] {
    const out: Happened[] = []
    const passed = new Set(came.filter((x) => x.from === 'server'))
    for (const a of came) {
      if (a.from === 'server') continue
      out.push({ what: 'asked', server: a.server, time: a.time, from: a.from, copy: a.copy })
      for (const f of passed) {
        if (f.copy !== a.copy || f.peer !== a.at.folder.id) continue
        passed.delete(f)
        out.push({ what: 'passed on', server: f.server, time: f.time, from: a.server, copy: f.copy })
        const told = a.at.recording.told(a, f.at.folder.id, f.ask)
        if (told !== null) out.push({ what: 'told', server: a.server, ...told })
      }
    }
    for (const f of passed) out.push({ what: 'passed on', server: f.server, time: f.time, from: null, copy: f.copy })
    for (const a of came) {
      const end = this.#ended(a)
      if (end !== null) out.push({ what: 'ended', server: a.server, ...end })
    }
    return out
  }

  /** What the folders show of a line, from the call that asked for it to the disks that hold it. */
  story(line: Line): Happened[] {
    const came = this.came(this.#askOf(line), line.time), out = this.heard(came)
    const rows = this.#servers.flatMap(({ folder, recording }) => {
      const copy = folder.copies.find((c) => c.table === line.table && c.group === line.group && c.first > 0 && c.first <= line.index && line.index <= c.last)
      if (copy === undefined) return []
      const from = recording.copied({ resource: folder.idOf(line.table) as string, group: line.group, index: line.index, term: line.term }, line.time)
      // In no frame, of a server that voted for itself in the term: then it was the leader itself.
      const own = from === null && copy.votes.get(line.term) === peerOf(folder.id) && recording.past(line.time)
      return [{ folder, recording, from, own }]
    })
    const led = rows.find((r) => r.from?.term === line.term)?.from?.peer ?? rows.find((r) => r.own)?.folder.id
    const leader = this.#servers.find((s) => s.folder.id === led)
    // Of several servers of one folder it is the one that took the ask: where its method ended, else where its last copy came by then, and was not passed on from.
    const near = came.filter((a) => a.at === leader && a.time <= line.time + SKEW)
    const last = near.find((a) => this.#ended(a) !== null) ?? near.findLast((a) => a.from === 'server' || !near.some((f) => f.from === 'server' && f.copy === a.copy))
    out.push({ what: 'logged', server: leader === undefined ? null : last === undefined ? leader.recording.serverAt(line.time) : last.server, time: line.time, term: line.term })
    for (const { folder, recording, from } of rows) if (folder.id !== led) out.push({ what: 'copied', server: recording.serverAt(line.time) ?? folder.root, time: from?.time ?? null })
    return out
  }

  #ended(a: Came): Ended | null { return a.at.recording.ended(a) }

  /** How the call of these copies ended; null where no recording says. */
  ended(came: readonly Came[]): Ended | null { return came.map((a) => this.#ended(a)).findLast((e) => e !== null) ?? null }

  /** What the check of `table` said no to where `a` came, in `slot`, in the first `within` ms. */
  words(a: Came, table: string, slot: number, within: number): Word[] { return a.at.recording.words(a, table, slot, within) }

  /** The names of the methods `table` had where `a` came; null for none. */
  methodsOf(a: Came, table: string): string | null { return a.at.recording.methodsOf(a, table) }

  /** Whether a server that one of these came to still runs. */
  isUp(came: readonly Came[]): boolean { return came.some((a) => a.at.folder.isUp(a.start)) }

  /** Each state of the rows of `keys`, by the key's JSON; of none where the folders do not go back to their first lines. */
  histories(table: string, keys: readonly (readonly Step[])[]): Map<string, Was[]> { return this.#log.histories(table, keys) }

  /** Of all the states of a row, those it may have been in when the leader judged the ask `came`: one, where its recording says which ask was before which. */
  then(came: readonly Came[], all: readonly Was[]): Was[] {
    const last = came.at(-1) as Came, a = came.findLast((c) => c.from === 'server' && c.copy === last.copy) ?? last
    const from = all.findLastIndex((s) => this.#isBefore(s, a) === true)
    return all.slice(Math.max(0, from)).filter((s, i) => i === 0 || this.#isBefore(s, a) === null)
  }

  /** Whether the row was so before `a` was judged; null where nothing here says. A line is made a little after its ask came, so times do not tell two that are near. */
  #isBefore({ line }: Was, a: Came): boolean | null {
    if (line === null || line.time < a.time - SKEW) return true
    if (line.time > a.time + SKEW) return false
    const orders = byMethod(line.record) ? [this.#callOf(line)?.order] : this.came(this.#askOf(line), line.time).map((c) => c.order)
    const by = orders.flatMap((o) => (o === undefined ? [] : apart(o, a.order) ?? []))
    return by.length === 0 ? null : by.every((d) => d < 0) ? true : by.every((d) => d > 0) ? false : null
  }

  /** The call on the whole of `table` in whose run `a` was asked; null for none. */
  runOf(a: Came, table: string): Name | null {
    const run = a.at.recording.runOf(a)
    return run === null ? null : namesOf(table, run)[0] as Name
  }

  /** The call of a method that wrote a line, as it ran; null where none did, or no folder here is of the server it ran on. */
  call(line: Line): Found | null {
    const name = this.#askOf(line)
    return name === null ? null : this.found(name, this.came(name, line.time))
  }

  /** The call `name`, as it ran, by its copies. */
  found(name: Name, came: readonly Came[]): Found | null {
    let lacks: Found | null = null
    for (const a of came) {
      const found = a.at.recording.call(a, name.stream)
      if (found !== null && 'call' in found) return found
      lacks ??= found
    }
    return lacks
  }

  /**
   * The call whose method on a row wrote a line; null for a row its `ttl` took, and where its
   * leader's recording is not here. Of several calls that wrote the row in one tick it is the one in
   * the line's place, if each write left a line; else which it was is not known, and not guessed.
   */
  #callOf(line: Line): Writer | null {
    const key = keyOf(line.record), removes = removesRow(line.record)
    const tick = `${line.table} ${JSON.stringify(key)} ${removes} ${line.time}`
    const { places, calls } = this.#ticks.get(tick) ?? { places: this.#log.among(line), calls: this.#servers.flatMap((s) => s.recording.callsOf({ table: line.table, key, removes }, line.time)) }
    this.#ticks.set(tick, { places, calls })
    if (calls.length === places.length) return calls[places.indexOf(`${line.index}.${line.k}`)] ?? null
    return new Set(calls.map(({ name: c }) => `${c.stream}/${c.number}`)).size === 1 ? calls[0] as Writer : null
  }

  /** What names the ask that made a line. */
  #askOf(line: Line): Name | null { return byMethod(line.record) ? this.#callOf(line)?.name ?? null : nameOf(line.table, line.record, keyOf(line.record)) }

  close(): void { for (const s of this.#servers) s.folder.close() }
}

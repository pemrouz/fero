// What a debugger asks of servers' folders (debug/DESIGN.md 2.2): the lines of their log with who
// asked for each, one line's story, and a row as it was. All of them are reads, and the servers, if
// they run, do not know.
import type { Step } from '../client/src/codec/change.ts'
import type { LogRecord } from '../client/src/codec/record.ts'
import { slotOfStep } from '../client/src/codec/slot.ts'
import { Folder, peerOf } from './disk.ts'
import type { Found } from './front.ts'
import { type Ask, type Line, Log, type Place, type RowAt, byMethod, keyOf, removesRow } from './log.ts'
import { type Arrival, type Name, Recording } from './tape.ts'

/** A line, and who asked for it: its first copy; null where no recording has one. */
export interface Asked extends Line { readonly asked: Arrival | null }

/** One server's folder, and the recording in it. */
interface Server { readonly folder: Folder, readonly recording: Recording }
/** A copy of an ask, and the server it came to. */
interface Came extends Arrival { readonly at: Server }

/**
 * One step of a line's story, by cause and never by comparing two servers' clocks: `time` is by
 * `server`'s own, and null where nothing there says when. `server` is a folder, and null where none
 * given is the one.
 */
export type Happened =
  /** A copy of it came to a server from its own code or a client: 0 the first, then each resend. */
  | { readonly what: 'asked', readonly server: string, readonly time: number, readonly from: 'own' | 'client', readonly copy: number }
  /** That server passed the copy on to the one it took for the leader; where no folder shows the copy it came from, `from` is null. */
  | { readonly what: 'passed on', readonly server: string, readonly time: number, readonly from: string | null, readonly copy: number }
  /** And was told this, its code 0 for done. */
  | { readonly what: 'told', readonly server: string, readonly time: number, readonly code: number }
  /** The method it calls ended at the row's leader: its code is 0 and `value` what it returned, or why it refused. */
  | { readonly what: 'ended', readonly server: string, readonly time: number, readonly code: number, readonly value: unknown }
  /** The leader put it in the log. */
  | { readonly what: 'logged', readonly server: string | null, readonly time: number, readonly term: number }
  /** A server wrote it on its own disk, from a leader's frame, maybe a later leader's; `time` is null where its recording does not say. */
  | { readonly what: 'copied', readonly server: string, readonly time: number | null }

/** The name a record shares with each copy of the ask that made it; null for one this version steps over. */
const nameOf = (table: string, { body }: LogRecord, key: readonly Step[]): Name | null =>
  body.kind === 'skipped' ? null : { table, stream: body.numbers.stream, number: body.numbers.number, slot: body.kind === 'mark' ? body.slot : slotOfStep(key[0] as Step) }

/** The folders of one cluster's servers, or some of them, stopped or running. */
export class Servers {
  readonly #servers: readonly Server[]
  readonly #log: Log
  /** What methods wrote to one row in one tick: their lines' places, and their calls. */
  readonly #ticks = new Map<string, { places: string[], calls: Name[] }>()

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

  lines(ask: Ask = {}): Asked[] {
    return this.#log.lines(ask).map((l) => ({ ...l, asked: this.#arrivals(this.#askOf(l), l).find((a) => a.from !== 'server') ?? null }))
  }

  row(at: Place): RowAt { return this.#log.row(at) }

  /** What the folders show of a line, from the call that asked for it to the disks that hold it. */
  story(line: Line): Happened[] {
    const came = this.#arrivals(this.#askOf(line), line)
    const out: Happened[] = []
    const passed = new Set(came.filter((x) => x.from === 'server'))
    for (const a of came) {
      if (a.from === 'server') continue
      out.push({ what: 'asked', server: a.at.folder.root, time: a.time, from: a.from, copy: a.copy })
      for (const f of passed) {
        if (f.copy !== a.copy || f.peer !== a.at.folder.id) continue
        passed.delete(f)
        out.push({ what: 'passed on', server: f.at.folder.root, time: f.time, from: a.at.folder.root, copy: f.copy })
        const told = a.at.recording.told(a, f.at.folder.id, f.ask)
        if (told !== null) out.push({ what: 'told', server: a.at.folder.root, ...told })
      }
    }
    for (const f of passed) out.push({ what: 'passed on', server: f.at.folder.root, time: f.time, from: null, copy: f.copy })
    for (const a of came) {
      const end = a.at.recording.ended(a)
      if (end !== null) out.push({ what: 'ended', server: a.at.folder.root, ...end })
    }
    const rows = this.#servers.flatMap(({ folder, recording }) => {
      const copy = folder.copies.find((c) => c.table === line.table && c.group === line.group && c.first > 0 && c.first <= line.index && line.index <= c.last)
      if (copy === undefined) return []
      const from = recording.copied({ resource: folder.idOf(line.table) as string, group: line.group, index: line.index, term: line.term }, line.time)
      // In no frame, of a server that voted for itself in the term: then it was the leader itself.
      const own = from === null && copy.votes.get(line.term) === peerOf(folder.id) && recording.past(line.time)
      return [{ folder, from, own }]
    })
    const leader = rows.find((r) => r.from?.term === line.term)?.from?.peer ?? rows.find((r) => r.own)?.folder.id
    out.push({ what: 'logged', server: this.#servers.find((s) => s.folder.id === leader)?.folder.root ?? null, time: line.time, term: line.term })
    for (const r of rows) if (r.folder.id !== leader) out.push({ what: 'copied', server: r.folder.root, time: r.from?.time ?? null })
    return out
  }

  /** The call of a method that wrote a line, as it ran; null where none did, or no folder here is of the server it ran on. */
  call(line: Line): Found | null {
    const name = this.#askOf(line)
    let lacks: Found | null = null
    for (const a of this.#arrivals(name, line)) {
      const found = a.at.recording.call(a, (name as Name).stream)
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
  #callOf(line: Line): Name | null {
    const key = keyOf(line.record), removes = removesRow(line.record)
    const tick = `${line.table} ${JSON.stringify(key)} ${removes} ${line.time}`
    const { places, calls } = this.#ticks.get(tick) ?? { places: this.#log.among(line), calls: this.#servers.flatMap((s) => s.recording.callsOf({ table: line.table, key, removes }, line.time)) }
    this.#ticks.set(tick, { places, calls })
    if (calls.length === places.length) return calls[places.indexOf(`${line.index}.${line.k}`)] ?? null
    return new Set(calls.map((c) => `${c.stream}/${c.number}`)).size === 1 ? calls[0] as Name : null
  }

  /** What names the ask that made a line. */
  #askOf(line: Line): Name | null { return byMethod(line.record) ? this.#callOf(line) : nameOf(line.table, line.record, keyOf(line.record)) }

  /** Each copy of the ask that made a line, on every recording, the first made first. */
  #arrivals(name: Name | null, line: Line): Came[] {
    if (name === null) return []
    return this.#servers.flatMap((at) => at.recording.arrivals(name, line.time).map((a) => ({ ...a, at }))).sort((a, b) => a.copy - b.copy)
  }

  close(): void { for (const s of this.#servers) s.folder.close() }
}

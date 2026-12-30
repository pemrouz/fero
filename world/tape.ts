// The recorder's side of the full-stack world's runner (spec/RECORDER.md 5.1).
//
// The runner reads each server life's tapes out of the WASM build, one a kernel thread
// (spec/SHELL.md 2.15), through `full_tape` at the next life's start, and every life's at the
// seed's end, and each server's stand-in journal through `full_journal`. After `finish` every
// seed meets two checks, `tape-calls` first:
//   - `tape-calls`: the line calls the runner made, by server and life, are the tape's call
//     events (kinds 8, 11 to 15 and 19), or under `group` the front's records of them (kind 24),
//     in order, byte for byte; it walks the events as they stand, so a call that is missing is
//     named before the strict read finds the digest wrong;
//   - `tape-read`: each server's tapes and journal read whole and strictly, by sim's own check
//     (crates/sim/src/full_trace.rs) through `full_trace`.
// A third check runs on every seed, last (spec/RECORDER.md 2.7):
//   - `replay`: each server's tapes, fed to a fresh Node through `full_replay`, must replay the
//     same, life by life; a fault where the run had none is red too, and the instance is made
//     fresh.
// After a trap the trace is read as it stood through the trap table, with no call. A seed's trace
// is written to a folder (`<config>-<seed>/s<k>/tape-<life>-<thread>`, `ids-<life>`, the id files
// the life's front was made with, and `journal-<life>-<first chain>`, `seed.txt`, `run.txt`, what
// its Node was made with, and
// `history.jsonl`, the seed's history) and read back from one, and `firstDifference` names where
// two traces part. With `--every off` the tapes record
// nothing, and none of this runs.
import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import path from 'node:path'
import { Reader, sameBytes as same } from '../client/src/codec/num.ts'
import { KIND } from '../server/calls.ts'
import { CONFIGS, type ConfigName, ROOT, type ReplayAt, type RunInfo, type Sim, THREADS, TRAP_THREADS, type Threads, shares } from './wasm.ts'

/** SHAPES 6.2's header: the first bytes of a tape and of a journal segment. */
export const HEADER = 36
/** A journal segment's bytes before its first row: the header, the first chain number, the reserve byte (SHAPES 6.6). */
const SEGMENT_HEAD = HEADER + 9
/** A journal row's head (SHAPES 6.3); its body's length is the u32 at its byte 4. */
const ROW_HEAD = 40
/** SHAPES 6.2's magic's first byte, which no row's kind is. */
const MAGIC_0 = 0xf5
/**
 * The tape's event kinds the world's tools read (SHAPES 11.10): the line's calls, as the line names
 * them; a frame, taken whole or in part; the effects digest and a seal held, which are no inputs; a
 * hand-off between a life's threads; and the front's record of a line call, where a life has several.
 */
export const TAPE = { ...KIND, frame: 1, tick: 3, boot: 6, linkUp: 9, linkDown: 10, digest: 17, hand: 23, called: 24, part: 25, held: 27 } as const
/** Whether an event of kind `kind` is an input: neither a digest nor a seal held (SHAPES 10.4). */
export const isInput = (kind: number): boolean => kind !== TAPE.digest && kind !== TAPE.held
/** The kinds of the line's calls but a read of health, which the world's main threads never make and no line view holds. */
export const CALL_KINDS: ReadonlySet<number> = new Set(Object.values(KIND).filter((k) => k !== KIND.health))
/** The form of a hand-off that gathers a thread for a take. */
const GATHER = 12
/** Form 25 of kind 23: a take made ahead is taken. */
const TAKEN = 25
/** A line call's tape kind, by its call number (SHAPES 10.1), as the front's record names it. */
const CALL_OF: Readonly<Record<number, number>> = { 1: KIND.handIn, 2: KIND.take, 3: KIND.sub, 4: KIND.health, 5: KIND.drainTape, 6: KIND.read, 7: KIND.listen, 8: KIND.open, 9: KIND.fresh }
/** The trap table's row: four u64 a kernel thread (RECORDER 2.5). */
const TRAP_ROW = 4

/**
 * One server's trace: each life's tapes, life 1 first, one a kernel thread in thread order (the one
 * tape of a life under `one`), and its stand-in journal.
 */
export interface ServerTrace {
  tapes: Uint8Array[][]
  /** Each life's id files its front was made with, as text (`Sim.ids`); a life with none here held none. */
  ids?: string[]
  journal: Uint8Array
}

/**
 * A seed's trace: one entry a server, in server order, what its Node was made with, and
 * the seed's history as `--history` writes it (spec/RECORDER.md 2.10).
 */
export type SeedTrace = ServerTrace[] & { run?: RunInfo, history?: string }

/** One line call as the runner made it: its tape kind and its input's bytes. */
export interface Call { kind: number, body: Uint8Array }

/** What the trace reads counted, for RC3's line. */
export interface TapeCounts {
  seeds: number, calls: number, callEvents: number, events: number, tapeBytes: number
  rows: number, pointers: number, journalBytes: number
  /** The tapes replayed, their inputs, and the time the replays took, in ms. */
  replays: number, replayInputs: number, replayMs: number
}

const concat = (parts: readonly Uint8Array[]): Uint8Array => {
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0))
  let at = 0
  for (const p of parts) {
    out.set(p, at)
    at += p.length
  }
  return out
}

/** A varint at `at` (SHAPES 1): its value and its end, or null when the bytes end inside it. */
const varintAt = (b: Uint8Array, at: number): { v: number, end: number } | null => {
  let v = 0
  for (let k = 0, scale = 1; k < 10; k++, scale *= 128) {
    const x = b[at + k]
    if (x === undefined) return null
    v += (x & 0x7f) * scale
    if (x < 0x80) return { v, end: at + k + 1 }
  }
  return null
}

/** One event of a tape: its kind, its body, and its bytes whole. */
interface Ev { kind: number, body: Uint8Array, bytes: Uint8Array }

/**
 * A tape's events after its header, each a kind byte, a varint length and the body (SHAPES
 * 10.4). Bytes that end inside an event are its last event, whole as they stand: the strict
 * read is `tape-read`'s, and this walk also serves a trace that check found red.
 */
export const events = (tape: Uint8Array): Ev[] => {
  const out: Ev[] = []
  let at = HEADER
  while (at < tape.length) {
    const kind = tape[at] as number
    const len = varintAt(tape, at + 1)
    const end = len === null ? tape.length : Math.min(tape.length, len.end + len.v)
    out.push({ kind, body: tape.subarray(len === null ? end : len.end, end), bytes: tape.subarray(at, end) })
    at = end
  }
  return out
}

/** One record of a life's line view (`full_replay_views`): the call's kind, its input's number, what it gave, and the bytes a take or a read gave. */
export interface LineRecord { readonly kind: number, readonly input: number, readonly line: number, readonly bytes: Uint8Array | null }

/** A line view's records, one by one, each one's bytes a view of it. */
export function* lineView(view: Uint8Array): Generator<LineRecord> {
  const dv = new DataView(view.buffer, view.byteOffset, view.byteLength)
  for (let at = 0; at < view.length;) {
    const kind = view[at] as number
    const input = dv.getUint32(at + 1, true)
    const line = Number(dv.getBigUint64(at + 5, true))
    at += 13
    const gave = kind === TAPE.take || kind === TAPE.read ? line : null
    yield { kind, input, line, bytes: gave === null ? null : view.subarray(at, at + gave) }
    at += gave ?? 0
  }
}

/** One entry of a hand-in (SHAPES 10.2): its local link, its verb, flags and body, and its message's bytes. */
export interface Entry { readonly link: number, readonly verb: number, readonly flags: number, readonly body: Uint8Array, readonly message: Uint8Array }

/** A hand-in's entries, one by one, as the tape holds them; items.ts reads them strictly. */
export function* entriesOf(handIn: Uint8Array): Generator<Entry> {
  const r = new Reader(handIn)
  while (!r.done()) {
    const link = r.u32()
    const at = r.at
    const verb = r.u8()
    const flags = r.u8()
    const body = r.take(r.u32())
    yield { link, verb, flags, body, message: handIn.subarray(at, r.at) }
  }
}

/** A journal's segments, one a life: each with the life its header names, its first chain number and its bytes. */
export const segments = (journal: Uint8Array): { life: bigint, first: bigint, bytes: Uint8Array }[] => {
  const out: { life: bigint, first: bigint, bytes: Uint8Array }[] = []
  const v = new DataView(journal.buffer, journal.byteOffset, journal.length)
  let at = 0
  while (at < journal.length) {
    const from = at
    if (at + SEGMENT_HEAD > journal.length) {
      out.push({ life: 0n, first: 0n, bytes: journal.subarray(from) })
      break
    }
    const life = v.getBigUint64(at + 8, true), first = v.getBigUint64(at + HEADER, true)
    at += SEGMENT_HEAD
    while (at < journal.length && journal[at] !== MAGIC_0) {
      at = at + ROW_HEAD > journal.length ? journal.length : Math.min(journal.length, at + ROW_HEAD + v.getUint32(at + 4, true))
    }
    out.push({ life, first, bytes: journal.subarray(from, at) })
  }
  return out
}

/** A fault in a replay, by its place on the tape. */
export const faultText = (at: ReplayAt, text: string): string =>
  `fault at life ${at.life}${at.thread === 0 ? '' : ` thread ${at.thread}`} input ${at.input} (event ${at.event}, kind ${at.kind}): ${text}`

/** What a replay gave; or how it differs, in words, with a fault's panic apart, null when it did not fault. */
export type Replay<T> = { readonly same: T } | { readonly differs: string, readonly panic: string | null }

/**
 * Runs one of the module's replays (`Sim.replay`, `replayViews`, `replaySent`). A fault traps the
 * instance, which is then made fresh, with the rule `run` names switched off again, so the caller
 * may go on.
 */
export const replayed = <T>(sim: Sim, run: RunInfo, f: () => T | string): Replay<T> => {
  const cell = sim.replayCell()
  try {
    const r = f()
    return typeof r === 'string' ? { differs: r, panic: null } : { same: r }
  } catch (e) {
    const panic = sim.panicText()
    if (panic === '') throw e
    const differs = faultText(sim.replayAt(cell), panic)
    sim.fresh()
    sim.ruleOff(run.ruleOff)
    return { differs, panic }
  }
}

/** Replays one server's tapes, life 1 first: `same (<n> inputs, <l> lives)`, the first difference (`life <l>: differs at ...`), or a fault. */
export const replayServer = (sim: Sim, run: RunInfo, server: number, t: ServerTrace): { same: boolean, text: string, inputs: number } => {
  const r = replayed(sim, run, () => sim.replay(run, server, 1, t.tapes.length, layout(t)))
  return 'same' in r ? { same: true, text: `same (${r.same} inputs, ${t.tapes.length} lives)`, inputs: r.same } : { same: false, text: r.differs, inputs: 0 }
}

/** `run.txt`'s one line: `config <c> seed <n> every <n|off> ring-cap <n|none> rule-off <id|none> rot <server|none> threads <one|group>`. */
export const runText = (r: RunInfo): string =>
  `config ${r.config} seed ${r.seed} every ${r.every ?? 'off'} ring-cap ${r.ringCap ?? 'none'} rule-off ${r.ruleOff ?? 'none'} rot ${r.rot ?? 'none'} threads ${r.threads}`

/** `run.txt` read back; a line not of that form throws, naming it. One that names no `threads` ran as `one`. */
export const readRun = (text: string): RunInfo => {
  const m = /^config (\S+) seed (\d+) every (\d+|off) ring-cap (\d+|none) rule-off (\S+) rot (\d+|none)(?: threads (\S+))?$/.exec(text.trim())
  const threads = m?.[7] ?? 'one'
  if (m === null || !(CONFIGS as readonly string[]).includes(m[1] as string) || !(THREADS as readonly string[]).includes(threads)) throw new Error(`run.txt does not read: ${text.trim()}`)
  const num = (v: string): number | null => (v === 'none' || v === 'off' ? null : Number(v))
  return { config: m[1] as ConfigName, seed: BigInt(m[2] as string), every: num(m[3] as string), ringCap: num(m[4] as string), ruleOff: m[5] === 'none' ? null : m[5] as string, rot: num(m[6] as string), threads: threads as Threads }
}

/** FNV-1a 64 over bytes, from `h`. */
const fnv = (h: bigint, bytes: Uint8Array): bigint => {
  for (const b of bytes) h = ((h ^ BigInt(b)) * 0x100000001b3n) & 0xffffffffffffffffn
  return h
}
const FNV_OFFSET = 0xcbf29ce484222325n

const u32 = (v: number): Uint8Array => {
  const n = new Uint8Array(4)
  new DataView(n.buffer).setUint32(0, v, true)
  return n
}

/**
 * A replay's and `tape-read`'s input: each life a u32 count of tapes, each tape a u32 length and its
 * bytes, then the life's ids, a u32 length and their text; then the journal.
 */
export const layout = (t: ServerTrace): Uint8Array => {
  const parts: Uint8Array[] = []
  for (const [l, life] of t.tapes.entries()) {
    parts.push(u32(life.length))
    for (const tape of life) parts.push(u32(tape.length), tape)
    const ids = new TextEncoder().encode(t.ids?.[l] ?? '-')
    parts.push(u32(ids.length), ids)
  }
  parts.push(t.journal)
  return concat(parts)
}

/** The recorder's side of one runner: one seed at a time. */
export class Recorder {
  /** The tapes' digest spacing, or null when they record nothing. */
  readonly every: number | null
  /** The trap table's address in the instance the seed runs in. */
  #table = 0
  /** Each server's tapes as read, by life and kernel thread, in the pieces each read gave. */
  #pieces: Uint8Array[][][][] = []
  /** Each server's line calls, by life. */
  #calls: Call[][][] = []
  /** Each server's lives' ids, read at each life's start. */
  #ids: string[][] = []
  /** Each server's life now; 0 before its first. */
  #lives: number[] = []
  /** The seed's trace, once read at its end; null before. */
  trace: SeedTrace | null = null
  /** The seed's trace digest once green: its servers' digests folded, 16 hex digits. */
  digest = ''
  readonly counts: TapeCounts = { seeds: 0, calls: 0, callEvents: 0, events: 0, tapeBytes: 0, rows: 0, pointers: 0, journalBytes: 0, replays: 0, replayInputs: 0, replayMs: 0 }
  /** What the seed's Node was made with, as the instance's dials stood at its start. */
  #run: RunInfo | null = null

  constructor(every: number | null) { this.every = every }

  /** A seed begun, on `servers` servers. */
  begin(sim: Sim, servers: number): void {
    this.trace = null
    this.digest = ''
    this.#pieces = Array.from({ length: servers }, () => [])
    this.#calls = Array.from({ length: servers }, () => [])
    this.#ids = Array.from({ length: servers }, () => [])
    this.#lives = new Array<number>(servers).fill(0)
    this.#run = sim.run()
    if (this.every !== null) this.#table = sim.tapes()
  }

  /** The trace with what its Node was made with. */
  #withRun(t: ServerTrace[]): SeedTrace {
    return this.#run === null ? t : Object.assign(t, { run: this.#run })
  }

  /** A server's life began: the lives before it are read through `full_tape`. */
  start(sim: Sim, server: number, life: number): void {
    if (this.every === null) return
    for (let l = 1; l < life; l++) this.#read(sim, server, l)
    this.#lives[server] = life
    const pieces = this.#pieces[server] as Uint8Array[][][], calls = this.#calls[server] as Call[][]
    while (pieces.length < life) pieces.push([])
    while (calls.length < life) calls.push([])
    const ids = this.#ids[server] as string[]
    while (ids.length < life) ids.push(sim.ids(server, ids.length + 1))
  }

  /** A line call that reached Node, in the server's life now. */
  call(server: number, kind: number, body: Uint8Array): void {
    if (this.every === null) return
    this.#calls[server]?.[(this.#lives[server] ?? 0) - 1]?.push({ kind, body: body.slice() })
  }

  /** A server's line calls this seed, by life. */
  calls(server: number): readonly (readonly Call[])[] { return this.#calls[server] ?? [] }

  #read(sim: Sim, server: number, life: number): void {
    const into = this.#pieces[server]?.[life - 1]
    for (let k = 0; k < sim.lifeThreads(server, life); k++) {
      const t = sim.tape(server, life, k)
      if (into === undefined) continue
      const pieces = into[k] ??= []
      if (t.length > 0) pieces.push(t)
    }
  }

  /** Every tape read to its end, and each journal whole. */
  #readAll(sim: Sim): SeedTrace {
    return this.#withRun(this.#lives.map((life, s) => {
      for (let l = 1; l <= life; l++) this.#read(sim, s, l)
      return { tapes: (this.#pieces[s] ?? []).map((l) => l.map(concat)), ids: this.#ids[s] ?? [], journal: life === 0 ? new Uint8Array(0) : sim.journal(s) }
    }))
  }

  /**
   * The seed's end, after `finish`: the trace read, then `tape-calls` and `tape-read` on each
   * server, then `replay` on each. Gives the first red text, or null.
   */
  end(sim: Sim): string | null {
    if (this.every === null) return null
    const trace = this.#readAll(sim)
    this.trace = trace
    const { threads, config } = sim.run()
    let h = FNV_OFFSET
    const c = this.counts
    c.seeds++
    for (const [s, t] of trace.entries()) {
      if (t.tapes.length === 0) continue
      const red = tapeCalls(s, t.tapes, this.#calls[s] ?? [], c, threads, shares(config))
      if (red !== null) return red
      const r = sim.trace(s, t.tapes.length, this.every, threads, layout(t))
      if (typeof r === 'string') return `monitor: tape-read: server ${s} ${r}`
      const d = new Uint8Array(8)
      new DataView(d.buffer).setBigUint64(0, r.digest, true)
      h = fnv(h, d)
      c.rows += r.rows
      c.pointers += r.pointers
      c.journalBytes += t.journal.length
      for (const tape of t.tapes.flat()) c.tapeBytes += tape.length
    }
    this.digest = h.toString(16).padStart(16, '0')
    // `replay`: each server's tapes, fed to a fresh Node, replay the same. On a shared root a
    // restore's rows are of other servers' logs too, which a server's trace does not hold.
    const run = this.#run
    if (run === null || shares(config)) return null
    const t0 = performance.now(), before = c.replayInputs
    try {
      for (const [s, t] of trace.entries()) {
        if (t.tapes.length === 0) continue
        const r = replayServer(sim, run, s, t)
        if (!r.same) return `monitor: replay: server ${s} ${r.text}`
        c.replays += t.tapes.flat().length
        c.replayInputs += r.inputs
      }
    } finally {
      c.replayMs += performance.now() - t0
    }
    // Every step of every Node was replayed, so no thread's tape was left unread.
    const replayed = c.replayInputs - before, steps = sim.count(13)
    return replayed === steps ? null : `monitor: replay: ${replayed} inputs replayed of the ${steps} the Nodes took`
  }

  /**
   * A red seed's trace as it stands, or null with tapes that record nothing. Read at the end
   * already when a check of the end was red; else through the calls; and after a trap, which
   * leaves the instance spent, through the trap table: each kernel thread's tape of each server's
   * last life, with one more event when its room is not empty (the step under way's record), and
   * the server's journal by its first row's fourth word. The lives before were read at each start.
   */
  redTrace(sim: Sim, trapped: boolean): SeedTrace | null {
    if (this.every === null) return null
    if (this.trace !== null) return this.trace
    if (!trapped) return this.#readAll(sim)
    const mem = new Uint8Array(sim.x.memory.buffer)
    return this.#withRun(this.#lives.map((life, s): ServerTrace => {
      if (life === 0) return { tapes: [], journal: new Uint8Array(0) }
      const threads: Uint8Array[] = []
      let cell = 0
      for (let k = 0; k < TRAP_THREADS; k++) {
        const row = new BigUint64Array(sim.x.memory.buffer, this.#table + 8 * TRAP_ROW * (s * TRAP_THREADS + k), TRAP_ROW)
        // A thread the life made none of has a row of zeros.
        if (row[3] === 0n) break
        const at = Number(row[0]), before = Number(row[1]), room = Number(row[2])
        cell = Number(row[3])
        let last: Uint8Array = mem.slice(at, at + before)
        if (room > before && mem[at + before] !== 0) {
          const len = varintAt(mem, at + before + 1)
          if (len !== null && len.end + len.v <= at + room) last = concat([last, mem.slice(at + before, len.end + len.v)])
        }
        threads.push(last)
      }
      const tapes = (this.#pieces[s] ?? []).slice(0, life - 1).map((l) => l.map(concat))
      tapes.push(threads)
      const j = new BigUint64Array(sim.x.memory.buffer, cell, 2)
      const from = Number(j[0])
      return { tapes, ids: this.#ids[s] ?? [], journal: mem.slice(from, from + Number(j[1])) }
    }))
  }
}

/**
 * A front's record of a line call (kind 24): the call it holds, its tape kind and its input, and
 * the threads a take gathered, which its record ends with, a count and as many numbers, each above
 * the one before. A record not of that form gives null.
 */
const recordOf = (body: Uint8Array): { call: Call, threads: number[] } | null => {
  const kind = CALL_OF[body[0] ?? 0]
  if (kind === undefined) return null
  if (kind !== TAPE.take) return { call: { kind, body: body.subarray(1) }, threads: [] }
  const room = varintAt(body, 1)
  const count = room === null ? null : varintAt(body, room.end)
  if (room === null || count === null) return null
  const threads: number[] = []
  let at = count.end
  for (let k = 0; k < count.v; k++) {
    const t = varintAt(body, at)
    if (t === null || t.v <= (threads.at(-1) ?? -1)) return null
    threads.push(t.v)
    at = t.end
  }
  return at === body.length ? { call: { kind, body: body.subarray(1, room.end) }, threads } : null
}

/** The call a front's record holds, or null. */
export const calledOf = (body: Uint8Array): Call | null => recordOf(body)?.call ?? null

/**
 * `tape-calls` on one server: each life's call events, in order, are the calls made in it, the
 * same count and each the same kind and body, byte for byte. Under `group` they are the front's
 * records (kind 24), on its tape alone: thread 0's (spec/SHELL.md 2.15);
 * and the takes that name a thread are as many as the gathers (kind 23, form 12) on its tape.
 * On a `shared` root the world itself opens a lost table's name again (spec/DISK.md 5.1), an open
 * the main thread made before in the life: it is passed over.
 * Gives the red text, or null; counts the events, the call events and the calls into `c`.
 */
export const tapeCalls = (server: number, tapes: readonly (readonly Uint8Array[])[], calls: readonly (readonly Call[])[], c: TapeCounts, threads: Threads, shared = false): string | null => {
  for (const [k, life] of tapes.entries()) {
    const made = calls[k] ?? []
    const red = (what: string): string => `monitor: tape-calls: server ${server} life ${k + 1}: ${what}`
    if (threads === 'one' && life.length !== 1) return red(`${life.length} tapes under one`)
    // Each thread's gathers, less the takes that name it; and whether its
    // last gather waits for its form 25, a take made ahead that no take
    // may have taken (spec/ROWSTORE.md part 2).
    const gathers = life.map(() => 0)
    const ahead = life.map(() => false)
    const hand = (t: number, ev: { kind: number, body: Uint8Array }): void => {
      if (ev.kind !== TAPE.hand || (ev.body[0] !== GATHER && ev.body[0] !== TAKEN)) return
      if (ev.body[0] === GATHER) gathers[t] = (gathers[t] as number) + 1
      ahead[t] = ev.body[0] === GATHER
    }
    for (const [t, tape] of life.entries()) {
      if (t === 0) continue
      for (const [e, ev] of events(tape).entries()) {
        c.events++
        hand(t, ev)
        if (ev.kind === TAPE.called) return red(`thread ${t}: event ${e}, a line call's record, which is the front's alone`)
      }
    }
    let n = 0
    for (const [e, ev] of events(life[0] ?? new Uint8Array(0)).entries()) {
      c.events++
      if (threads !== 'one') hand(0, ev)
      if (threads === 'one' ? !CALL_KINDS.has(ev.kind) : ev.kind !== TAPE.called) continue
      c.callEvents++
      const record = threads === 'one' ? { call: ev, threads: [] } : recordOf(ev.body)
      if (record === null) return red(`event ${e}, a record of ${ev.body.length} bytes that holds no line call`)
      for (const t of record.threads) {
        if (t >= gathers.length) return red(`event ${e}, a take that names thread ${t} of ${gathers.length}`)
        gathers[t] = (gathers[t] as number) - 1
      }
      const held = record.call
      const call = made[n]
      const again = shared && held.kind === KIND.open && (call === undefined || !same(call.body, held.body))
      if (again && made.slice(0, n).some((m) => m.kind === KIND.open && same(m.body, held.body))) continue
      if (call === undefined) return red(`event ${e}, a call of kind ${held.kind}, after the ${n} calls made`)
      if (call.kind !== held.kind || !same(call.body, held.body)) {
        return red(`call ${n}, of kind ${call.kind} and ${call.body.length} bytes, is event ${e}, of kind ${held.kind} and ${held.body.length} bytes`)
      }
      n++
    }
    const missing = made[n]
    if (missing !== undefined) return red(`${made.length} calls made and ${n} on the tape: call ${n}, of kind ${missing.kind}, is not there`)
    c.calls += made.length
    for (const [t, more] of gathers.entries()) {
      if (more === 1 && ahead[t] === true) continue
      if (more !== 0) return red(`thread ${t}: ${Math.abs(more)} ${more > 0 ? 'gathers no take names' : 'takes name a gather it has not'}`)
    }
  }
  return null
}

/** RC3's line, on the error stream: a configuration's trace counts a seed, beside the drain line. */
export const tapeLine = (config: string, c: TapeCounts): string => {
  const per = (k: keyof TapeCounts): string => (c.seeds === 0 ? '0' : (c[k] / c.seeds).toFixed(1))
  return `tape ${config}: ${c.seeds} seeds read; a seed: line calls ${per('calls')}, call events ${per('callEvents')}, ` +
    `tape events ${per('events')} (${per('tapeBytes')} bytes), journal rows ${per('rows')} (${per('journalBytes')} bytes), pointers ${per('pointers')}\n` +
    `replay ${config}: a seed: ${per('replays')} tapes, ${per('replayInputs')} inputs, ${per('replayMs')} ms (provisional)\n`
}

/** Writes a seed's trace into `<dir>/<config>-<seed>`, made afresh; gives that folder. */
export const writeTrace = (dir: string, config: string, seed: number, text: string, trace: SeedTrace | null): string => {
  const at = path.resolve(dir, `${config}-${seed}`)
  rmSync(at, { recursive: true, force: true })
  mkdirSync(at, { recursive: true })
  writeFileSync(path.join(at, 'seed.txt'), `${text}\n`)
  if (trace?.run !== undefined) writeFileSync(path.join(at, 'run.txt'), `${runText(trace.run)}\n`)
  if (trace?.history !== undefined) writeFileSync(path.join(at, HISTORY), trace.history)
  for (const [k, t] of (trace ?? []).entries()) {
    const s = path.join(at, `s${k}`)
    mkdirSync(s)
    for (const [l, life] of t.tapes.entries()) for (const [thread, tape] of life.entries()) writeFileSync(path.join(s, `tape-${l + 1}-${thread}`), tape)
    for (const [l, ids] of (t.ids ?? []).entries()) writeFileSync(path.join(s, `ids-${l + 1}`), `${ids}\n`)
    for (const [l, seg] of segments(t.journal).entries()) writeFileSync(path.join(s, `journal-${l + 1}-${seg.first}`), seg.bytes)
  }
  return at
}

/** A trace folder's history file: the seed's history as JSON lines. */
export const HISTORY = 'history.jsonl'

/** A seed's trace read back from its folder, as `writeTrace` wrote it; its `seed.txt`, and its `run.txt` and history when it has them. */
export const readTrace = (at: string): { text: string, trace: SeedTrace } => {
  const text = readFileSync(path.join(at, 'seed.txt'), 'utf8').trimEnd()
  const runFile = path.join(at, 'run.txt')
  const run = existsSync(runFile) ? readRun(readFileSync(runFile, 'utf8')) : undefined
  const servers = readdirSync(at).filter((f) => /^s\d+$/.test(f)).sort((a, b) => Number(a.slice(1)) - Number(b.slice(1)))
  const trace = servers.map((dir): ServerTrace => {
    const files = readdirSync(path.join(at, dir))
    const read = (re: RegExp): { life: number, second: number, bytes: Uint8Array }[] => files
      .map((f) => ({ f, m: re.exec(f) }))
      .filter((x): x is { f: string, m: RegExpExecArray } => x.m !== null)
      .map((x) => ({ life: Number(x.m[1]), second: Number(x.m[2]), bytes: new Uint8Array(readFileSync(path.join(at, dir, x.f))) }))
      .sort((a, b) => a.life - b.life || a.second - b.second)
    const tapes: Uint8Array[][] = []
    for (const t of read(/^tape-(\d+)-(\d+)$/)) (tapes[t.life - 1] ??= []).push(t.bytes)
    const ids: string[] = []
    for (const f of files) {
      const m = /^ids-(\d+)$/.exec(f)
      if (m !== null) ids[Number(m[1]) - 1] = readFileSync(path.join(at, dir, f), 'utf8').trim()
    }
    return { tapes: Array.from(tapes, (l) => l ?? []), ids: Array.from(ids, (x) => x ?? '-'), journal: concat(read(/^journal-(\d+)-(\d+)$/).map((x) => x.bytes)) }
  })
  const historyFile = path.join(at, HISTORY)
  const history = existsSync(historyFile) ? readFileSync(historyFile, 'utf8') : undefined
  return { text, trace: Object.assign(trace, run === undefined ? {} : { run }, history === undefined ? {} : { history }) }
}

/**
 * Where two traces of one seed first part: `server <k> life <l> event <n> kind <x>`, events
 * counted from 0 after the header and the kind the first trace's (the second's when the first
 * has no event there), with ` thread <t>` after the life on a tape of a kernel thread but the
 * first; `server <k> life <l> header`; `server <k> journal byte <n>`; or `the tapes and journals
 * are alike`.
 */
export const firstDifference = (a: SeedTrace, b: SeedTrace): string => {
  for (let k = 0; k < Math.max(a.length, b.length); k++) {
    const x = a[k] ?? { tapes: [], journal: new Uint8Array(0) }, y = b[k] ?? { tapes: [], journal: new Uint8Array(0) }
    for (let l = 0; l < Math.max(x.tapes.length, y.tapes.length); l++) {
      const lx = x.tapes[l] ?? [], ly = y.tapes[l] ?? []
      for (let t = 0; t < Math.max(lx.length, ly.length); t++) {
        const tx = lx[t] ?? new Uint8Array(0), ty = ly[t] ?? new Uint8Array(0)
        if (same(tx, ty)) continue
        const where = `server ${k} life ${l + 1}${t === 0 ? '' : ` thread ${t}`}`
        if (!same(tx.subarray(0, HEADER), ty.subarray(0, HEADER))) return `${where} header`
        const ex = events(tx), ey = events(ty)
        for (let n = 0; n < Math.max(ex.length, ey.length); n++) {
          const p = ex[n], q = ey[n]
          if (p !== undefined && q !== undefined && same(p.bytes, q.bytes)) continue
          return `${where} event ${n} kind ${(p ?? q)?.kind ?? 0}`
        }
      }
    }
    const jx = x.journal, jy = y.journal
    if (!same(jx, jy)) {
      let n = 0
      while (n < jx.length && n < jy.length && jx[n] === jy[n]) n++
      return `server ${k} journal byte ${n}`
    }
  }
  return 'the tapes and journals are alike'
}

/**
 * A red seed's trace kept: written to `keep`, or else to `target/world/` in the repo. Gives the
 * line for the error stream that says where, or why there is none.
 */
export const keepTrace = (keep: string | null, config: string, seed: number, text: string, trace: SeedTrace | string | null): string => {
  if (trace === null) return 'no trace: the tapes record nothing (--every off)\n'
  if (typeof trace === 'string') return `no trace: it could not be read: ${trace}\n`
  return `trace: ${writeTrace(keep ?? path.join(ROOT, 'target', 'world'), config, seed, text, trace)}\n`
}

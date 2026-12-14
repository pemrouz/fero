// The recorder's side of the full-stack world's runner (spec/RECORDER.md 5.1, as built at R4).
//
// The runner reads each server life's tape out of the WASM build through `full_tape` at the
// next life's start, and every life's at the seed's end, and each server's stand-in journal
// through `full_journal`. After `finish` every seed meets two checks, `tape-calls` first:
//   - `tape-calls`: the line calls the runner made, by server and life, are the tape's call
//     events (kinds 8, 11 to 15 and 19), in order, byte for byte; it walks the events as they
//     stand, so a call that is missing is named before the strict read finds the digest wrong;
//   - `tape-read`: each server's tapes and journal read whole and strictly, by sim's own check
//     (crates/sim/src/full_trace.rs) through `full_trace`.
// After a trap the trace is read as it stood through the trap table, with no call. A seed's trace
// is written to a folder (`<config>-<seed>/s<k>/tape-<life>-0` and `journal-<life>-<first
// chain>`, and `seed.txt`) and read back from one, and `firstDifference` names where two traces
// part. With `--every off` the tapes record nothing, and none of this runs.
import { mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import path from 'node:path'
import { ROOT, type Sim } from './wasm.ts'

/** SHAPES 6.2's header: the first bytes of a tape and of a journal segment. */
export const HEADER = 36
/** A journal segment's bytes before its first row: the header, the first chain number, the reserve byte (SHAPES 6.6). */
const SEGMENT_HEAD = HEADER + 9
/** A journal row's head (SHAPES 6.3); its body's length is the u32 at its byte 4. */
const ROW_HEAD = 40
/** SHAPES 6.2's magic's first byte, which no row's kind is. */
const MAGIC_0 = 0xf5
/** The tape kinds of the line's calls (SHAPES 11.10). */
export const CALL_KINDS: ReadonlySet<number> = new Set([8, 11, 12, 13, 14, 15, 19])
/** The trap table's row: four u64 a server (RECORDER 2.5, as built at R4). */
const TRAP_ROW = 4

/** One server's trace: each life's tape, life 1 first, and its stand-in journal. */
export interface ServerTrace { tapes: Uint8Array[], journal: Uint8Array }
/** A seed's trace: one entry a server, in server order. */
export type SeedTrace = ServerTrace[]

/** One line call as the runner made it: its tape kind and its input's bytes. */
export interface Call { kind: number, body: Uint8Array }

/** What the trace reads counted, for RC3's line. */
export interface TapeCounts {
  seeds: number, calls: number, callEvents: number, events: number, tapeBytes: number
  rows: number, pointers: number, journalBytes: number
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

const same = (a: Uint8Array, b: Uint8Array): boolean => a.length === b.length && a.every((x, k) => x === b[k])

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

/** FNV-1a 64 over bytes, from `h`. */
const fnv = (h: bigint, bytes: Uint8Array): bigint => {
  for (const b of bytes) h = ((h ^ BigInt(b)) * 0x100000001b3n) & 0xffffffffffffffffn
  return h
}
const FNV_OFFSET = 0xcbf29ce484222325n

/** `tape-read`'s input: each tape a u32 length then its bytes, then the journal. */
const layout = (t: ServerTrace): Uint8Array => {
  const parts: Uint8Array[] = []
  for (const tape of t.tapes) {
    const n = new Uint8Array(4)
    new DataView(n.buffer).setUint32(0, tape.length, true)
    parts.push(n, tape)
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
  /** Each server's tapes as read, by life, in the pieces each read gave. */
  #pieces: Uint8Array[][][] = []
  /** Each server's line calls, by life. */
  #calls: Call[][][] = []
  /** Each server's life now; 0 before its first. */
  #lives: number[] = []
  /** The seed's trace, once read at its end; null before. */
  trace: SeedTrace | null = null
  /** The seed's trace digest once green: its servers' digests folded, 16 hex digits. */
  digest = ''
  readonly counts: TapeCounts = { seeds: 0, calls: 0, callEvents: 0, events: 0, tapeBytes: 0, rows: 0, pointers: 0, journalBytes: 0 }

  constructor(every: number | null) { this.every = every }

  /** A seed begun, on `servers` servers. */
  begin(sim: Sim, servers: number): void {
    this.trace = null
    this.digest = ''
    this.#pieces = Array.from({ length: servers }, () => [])
    this.#calls = Array.from({ length: servers }, () => [])
    this.#lives = new Array<number>(servers).fill(0)
    if (this.every !== null) this.#table = sim.tapes()
  }

  /** A server's life began: the lives before it are read through `full_tape`. */
  start(sim: Sim, server: number, life: number): void {
    if (this.every === null) return
    for (let l = 1; l < life; l++) this.#read(sim, server, l)
    this.#lives[server] = life
    const pieces = this.#pieces[server] as Uint8Array[][], calls = this.#calls[server] as Call[][]
    while (pieces.length < life) pieces.push([])
    while (calls.length < life) calls.push([])
  }

  /** A line call that reached Node, in the server's life now. */
  call(server: number, kind: number, body: Uint8Array): void {
    if (this.every === null) return
    this.#calls[server]?.[(this.#lives[server] ?? 0) - 1]?.push({ kind, body: body.slice() })
  }

  /** A server's line calls this seed, by life. */
  calls(server: number): readonly (readonly Call[])[] { return this.#calls[server] ?? [] }

  #read(sim: Sim, server: number, life: number): void {
    const t = sim.tape(server, life)
    if (t.length > 0) this.#pieces[server]?.[life - 1]?.push(t)
  }

  /** Every tape read to its end, and each journal whole. */
  #readAll(sim: Sim): SeedTrace {
    return this.#lives.map((life, s) => {
      for (let l = 1; l <= life; l++) this.#read(sim, s, l)
      return { tapes: (this.#pieces[s] ?? []).map(concat), journal: life === 0 ? new Uint8Array(0) : sim.journal(s) }
    })
  }

  /**
   * The seed's end, after `finish`: the trace read, then `tape-calls` and `tape-read` on each
   * server. Gives the first red text, or null.
   */
  end(sim: Sim): string | null {
    if (this.every === null) return null
    const trace = this.#readAll(sim)
    this.trace = trace
    let h = FNV_OFFSET
    const c = this.counts
    c.seeds++
    for (const [s, t] of trace.entries()) {
      if (t.tapes.length === 0) continue
      const red = tapeCalls(s, t.tapes, this.#calls[s] ?? [], c)
      if (red !== null) return red
      const r = sim.trace(s, t.tapes.length, this.every, layout(t))
      if (typeof r === 'string') return `monitor: tape-read: server ${s} ${r}`
      const d = new Uint8Array(8)
      new DataView(d.buffer).setBigUint64(0, r.digest, true)
      h = fnv(h, d)
      c.rows += r.rows
      c.pointers += r.pointers
      c.journalBytes += t.journal.length
      for (const tape of t.tapes) c.tapeBytes += tape.length
    }
    this.digest = h.toString(16).padStart(16, '0')
    return null
  }

  /**
   * A red seed's trace as it stands, or null with tapes that record nothing. Read at the end
   * already when a check of the end was red; else through the calls; and after a trap, which
   * leaves the instance spent, through the trap table: each server's last tape, with one more
   * event when its room is not empty (the step under way's record), and its journal by the
   * table's fourth word. The lives before were read at each start.
   */
  redTrace(sim: Sim, trapped: boolean): SeedTrace | null {
    if (this.every === null) return null
    if (this.trace !== null) return this.trace
    if (!trapped) return this.#readAll(sim)
    const mem = new Uint8Array(sim.x.memory.buffer)
    return this.#lives.map((life, s): ServerTrace => {
      if (life === 0) return { tapes: [], journal: new Uint8Array(0) }
      const row = new BigUint64Array(sim.x.memory.buffer, this.#table + 8 * TRAP_ROW * s, TRAP_ROW)
      const at = Number(row[0]), before = Number(row[1]), room = Number(row[2]), cell = Number(row[3])
      let last: Uint8Array = mem.slice(at, at + before)
      if (room > before && mem[at + before] !== 0) {
        const len = varintAt(mem, at + before + 1)
        if (len !== null && len.end + len.v <= at + room) last = concat([last, mem.slice(at + before, len.end + len.v)])
      }
      const tapes = (this.#pieces[s] ?? []).slice(0, life - 1).map(concat)
      tapes.push(last)
      const j = new BigUint64Array(sim.x.memory.buffer, cell, 2)
      const from = Number(j[0])
      return { tapes, journal: mem.slice(from, from + Number(j[1])) }
    })
  }
}

/**
 * `tape-calls` on one server: each life's call events, in order, are the calls made in it, the
 * same count and each the same kind and body, byte for byte. Gives the red text, or null; counts
 * the events, the call events and the calls into `c`.
 */
export const tapeCalls = (server: number, tapes: readonly Uint8Array[], calls: readonly (readonly Call[])[], c: TapeCounts): string | null => {
  for (const [k, tape] of tapes.entries()) {
    const made = calls[k] ?? []
    const red = (what: string): string => `monitor: tape-calls: server ${server} life ${k + 1}: ${what}`
    let n = 0
    for (const [e, ev] of events(tape).entries()) {
      c.events++
      if (!CALL_KINDS.has(ev.kind)) continue
      c.callEvents++
      const call = made[n]
      if (call === undefined) return red(`event ${e}, a call of kind ${ev.kind}, after the ${n} calls made`)
      if (call.kind !== ev.kind || !same(call.body, ev.body)) {
        return red(`call ${n}, of kind ${call.kind} and ${call.body.length} bytes, is event ${e}, of kind ${ev.kind} and ${ev.body.length} bytes`)
      }
      n++
    }
    const missing = made[n]
    if (missing !== undefined) return red(`${made.length} calls made and ${n} on the tape: call ${n}, of kind ${missing.kind}, is not there`)
    c.calls += made.length
  }
  return null
}

/** RC3's line, on the error stream: a configuration's trace counts a seed, beside the drain line. */
export const tapeLine = (config: string, c: TapeCounts, before: TapeCounts): string => {
  const n = c.seeds - before.seeds
  const per = (k: keyof TapeCounts): string => (n === 0 ? '0' : ((c[k] - before[k]) / n).toFixed(1))
  return `tape ${config}: ${n} seeds read; a seed: line calls ${per('calls')}, call events ${per('callEvents')}, ` +
    `tape events ${per('events')} (${per('tapeBytes')} bytes), journal rows ${per('rows')} (${per('journalBytes')} bytes), pointers ${per('pointers')}\n`
}

/** Writes a seed's trace into `<dir>/<config>-<seed>`, made afresh; gives that folder. */
export const writeTrace = (dir: string, config: string, seed: number, text: string, trace: SeedTrace | null): string => {
  const at = path.resolve(dir, `${config}-${seed}`)
  rmSync(at, { recursive: true, force: true })
  mkdirSync(at, { recursive: true })
  writeFileSync(path.join(at, 'seed.txt'), `${text}\n`)
  for (const [k, t] of (trace ?? []).entries()) {
    const s = path.join(at, `s${k}`)
    mkdirSync(s)
    for (const [l, tape] of t.tapes.entries()) writeFileSync(path.join(s, `tape-${l + 1}-0`), tape)
    for (const [l, seg] of segments(t.journal).entries()) writeFileSync(path.join(s, `journal-${l + 1}-${seg.first}`), seg.bytes)
  }
  return at
}

/** A seed's trace read back from its folder, as `writeTrace` wrote it; and its `seed.txt`. */
export const readTrace = (at: string): { text: string, trace: SeedTrace } => {
  const text = readFileSync(path.join(at, 'seed.txt'), 'utf8').trimEnd()
  const servers = readdirSync(at).filter((f) => /^s\d+$/.test(f)).sort((a, b) => Number(a.slice(1)) - Number(b.slice(1)))
  const trace = servers.map((dir): ServerTrace => {
    const files = readdirSync(path.join(at, dir))
    const byLife = (re: RegExp): Uint8Array[] => files
      .map((f) => ({ f, m: re.exec(f) }))
      .filter((x): x is { f: string, m: RegExpExecArray } => x.m !== null)
      .sort((a, b) => Number(a.m[1]) - Number(b.m[1]))
      .map((x) => new Uint8Array(readFileSync(path.join(at, dir, x.f))))
    return { tapes: byLife(/^tape-(\d+)-0$/), journal: concat(byLife(/^journal-(\d+)-\d+$/)) }
  })
  return { text, trace }
}

/**
 * Where two traces of one seed first part: `server <k> life <l> event <n> kind <x>`, events
 * counted from 0 after the header and the kind the first trace's (the second's when the first
 * has no event there); `server <k> life <l> header`; `server <k> journal byte <n>`; or `the
 * tapes and journals are alike`.
 */
export const firstDifference = (a: SeedTrace, b: SeedTrace): string => {
  for (let k = 0; k < Math.max(a.length, b.length); k++) {
    const x = a[k] ?? { tapes: [], journal: new Uint8Array(0) }, y = b[k] ?? { tapes: [], journal: new Uint8Array(0) }
    for (let l = 0; l < Math.max(x.tapes.length, y.tapes.length); l++) {
      const tx = x.tapes[l] ?? new Uint8Array(0), ty = y.tapes[l] ?? new Uint8Array(0)
      if (same(tx, ty)) continue
      if (!same(tx.subarray(0, HEADER), ty.subarray(0, HEADER))) return `server ${k} life ${l + 1} header`
      const ex = events(tx), ey = events(ty)
      for (let n = 0; n < Math.max(ex.length, ey.length); n++) {
        const p = ex[n], q = ey[n]
        if (p !== undefined && q !== undefined && same(p.bytes, q.bytes)) continue
        return `server ${k} life ${l + 1} event ${n} kind ${(p ?? q)?.kind ?? 0}`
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

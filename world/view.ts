// The viewer and TEST-08's check (spec/RECORDER.md 2.10, as built at R7): one write followed
// through a kept trace, hop by hop, each hop found by an identity and never by time.
//
// It reads a trace folder (its tapes, journals, run.txt and the seed's history) and replays each
// server life twice through the WASM build: `full_replay_sent` gives the frames Node handed out
// and the batches it proposed, the effects no trace stores, and `full_replay_lines` (R9's) what
// each line call gave the main thread. The hops: the call (the client's `invoke` line, or the
// hand-in of a server's own ask); each copy of its ask arriving (a frame on a client's link, a
// forward on a member's link, or the hand-in); each batch proposed that holds it (sealed); the
// leader's own entry at its index; each copy's commit and apply of that index (read from the sent
// view: what Node's copies did, since no tape holds a Raft fact under `Inside`, spec/SHELL.md 5.1); the
// `ANSWER` on its latest copy's link to that copy's ask number, then the history's `ok`; each
// other client's `DELTA` (or picture) and callback; and, where a deriver runs, its take, its
// marked write, that write's record and its answer. A write is named by its resource, stream,
// slot and number; a link within its server's life, since link numbers start again at each life.
// A hop's time is the server's clock as its tape last told it (the last Tick before the event).
//
//   node world/view.ts <trace> [--write <c>:<n> | --write s<k>:<n>] [--html <file>]
//       prints one write's hops; with no --write the first client write answered `done`, else
//       the first own write answered `done`. --html writes the same lines as one plain page.
//   node world/view.ts --check <trace>...
//       TEST-08's check on each trace: every write answered `done` found once and in time order.
//       A client write is held to the trace's own count (each `ok` line of its history must be
//       followed); an own write has no such count in a kept trace, so it is held to the runner's
//       count only by the test, in process (RECORDER 2.10, "Changed after review").
//       Ends `ok view: <n> traces, <w> writes`, with `, <k> sealed on a lost tape end` when a real
//       run's write passed by spec/DEBUGGER.md 4's rule 1, else `FAIL view <trace>: <text>`.
//   node world/view.ts --real <folder> [--write <k>/<E>/<link>:<n> | --write s<k>:<n>] [--html <file>]
//   node world/view.ts --check --real <folder>...
//       The same on a real run's dirs (spec/SHELL.md 2.9, "TEST-08's viewer on real dirs"), made
//       ready by `io`'s example `trace`, which replays each life native and writes its two views.
//       A real run has no world: no history and no deriver's hops, so a write is followed from its
//       ask's arrival to the `DELTA` leaving (RECORDER 2.10), a client's write named by the link
//       its first copy came on; across servers the check's order is bounded by the next Tick.
import { existsSync, readFileSync, readdirSync, writeFileSync } from 'node:fs'
import path from 'node:path'
import { readBatch } from '../client/src/codec/batch.ts'
import { type Answer, readAnswer } from '../client/src/codec/answer.ts'
import { type Ask, readAsk } from '../client/src/codec/ask.ts'
import { ANSWER, ASK, DELTA, HEAD, MESSAGE_HEAD, type Message, REPAIRED, SNAP, SUB, VOTE, readFrame } from '../client/src/codec/frame.ts'
import { PARTITION, WHOLE, readDelta, readSnap, readSub } from '../client/src/codec/flow.ts'
import { readHello } from '../client/src/codec/link.ts'
import { Reader } from '../client/src/codec/num.ts'
import { type LogRecord } from '../client/src/codec/record.ts'
import { slotOfStep } from '../client/src/codec/slot.ts'
import { type Parts, readVersionText } from '../client/src/codec/version.ts'
import { type SeedTrace, events, layout, oneTape, panicText, readTrace } from './tape.ts'
import { CONFIG, ROOT, type RunInfo, START_MS, Sim, loadModule, modulePath } from './wasm.ts'

/** The tape's kinds the viewer reads (SHAPES 11.10). */
const FRAME = 1, TICK = 3, HAND_IN = 8, LINK_UP = 9, TAKE = 11, DIGEST = 17
/** A take's items (SHAPES 10.3): committed batches, answers. */
const BATCHES = 1, ANSWERS = 9
/**
 * A sent view's records (`sim::replay::replay_sent`). Under `Inside` (spec/SHELL.md 5.1, as built at
 * H4c) no tape holds a Raft fact: the replay gives what the copies did instead, each its fact's
 * name: a leader's own entry (`Appended`), a commit index risen, an entry with a batch applied.
 */
const SENT_FRAME = 1, SENT_BATCH = 2, SENT_APPENDED = 3, SENT_COMMITTED = 4, SENT_APPLY = 5
/** A local link inside Node has bit 31 set (server/DESIGN.md 2.10), so it is never a socket's. */
export const LOCAL = 2 ** 31
/** A deriver reader's stream, bit 63 (SHAPES 5.2 field 5); its source slot is in bits 0 to 11. */
const MARK = 1n << 63n
/**
 * A committed record's epoch. A record in a batch holds none (SHAPES question 8) and in slice 1
 * every slot's epoch is 0 (`row-version.1`), so it is set here and nowhere else; each other
 * place that names a position is held to it.
 */
const EPOCH = 0
/** Where a resource's two groups split its slots (server/DESIGN.md 2.4). */
const SPLIT = 2048

/** Where something is on a server's tape: its server, life, input (from 1), event (from 0) and world time. */
export interface At { readonly s: number, readonly l: number, readonly n: number, readonly e: number, readonly t: number }

/** A copy of an ask arriving: on a client's link, a member's link (a forward), or a hand-in (an own ask, its link local). */
export interface Arrival extends At { readonly link: number, readonly via: 'client' | 'member' | 'hand-in', readonly ask: number, readonly copy: number, id: string, resource: string, readonly name: string | null, readonly key: string, readonly mark: boolean }

/** An answer handed out: an `ANSWER` frame on a link, or a kind 9 item to a local link. */
export interface Answered extends At { readonly link: number, readonly ask: number, readonly code: number, readonly version: Parts | null }

/** A batch proposed (sealed), or applied, with its bytes as a key. */
export interface Batch extends At { readonly group: string, readonly key: string, readonly index: number }

/** A Raft fact naming an index of a group. */
export interface Fact extends At { readonly group: string, readonly index: number }

/** A record of a batch, at its position. */
export interface Placed { readonly group: string, readonly index: number, readonly slot: number, readonly epoch: number, readonly seq: number, readonly key: string, readonly resource: string }

/** A `DELTA` record or a picture's row, sent on a link to a sub. */
export interface Carried extends At { readonly link: number, readonly sub: number, readonly slot: number, readonly epoch: number, readonly seq: number, readonly resource: string }

/** A `SUB` that arrived on a client's link. */
export interface Subscription extends At { readonly link: number, readonly sub: number, readonly resource: string, readonly selector: number, readonly group: number, readonly slot: number | null }

/** One history line as the client page's 5.2 writes it. */
export interface Line { process: number, type: string, f?: string, key?: string, value?: unknown, version?: string | null, stream?: string | null, slot?: number | null, number?: string | null, at: number, positions?: { slot: number, epoch: number, seq: number }[] }

/** A write: a client's, from its `invoke` line, or a server's own ask. */
export interface Write {
  readonly id: string
  readonly stream: bigint
  readonly slot: number
  readonly number: string
  /** `client <endpoint>`, or `server <k>` for an own write. */
  readonly who: string
  readonly process: number | null
  readonly label: string
  readonly invoked: number
  /** The history's answer: `done` at a version, another end, or none; null for an own write. */
  readonly told: Line | null
  /** An own write of a life's lease, to `#sessions` (since the server's S5b); absent for a client's. */
  readonly lease?: boolean
  /** A real run's client write: the link its first copy came on, `<server>/<life>/<link>`; absent in a world's trace. */
  readonly link?: string
}

/**
 * One server life as the viewer reads it: its number (a world life's from 1, a real life's its
 * epoch), its tape, and its two views, each its bytes or why it has none; or why the life has
 * neither.
 */
export interface LifeIn { readonly l: number, readonly tape: Uint8Array, readonly views: () => string | { sent: Uint8Array | string, lines: Uint8Array | string } }

/**
 * What a trace is read from: a world's kept trace, replayed by the WASM build (`run` and its
 * history), or a real run's folder from `io`'s example `trace` (spec/SHELL.md 2.9, "TEST-08's
 * viewer on real dirs"), whose views were replayed native.
 */
export interface Source { readonly run: RunInfo | null, readonly history: string | undefined, readonly servers: readonly (readonly LifeIn[])[] }

/** `APPEND` (SHAPES 7.4) and its bytes before its entries' count: the common four and three more fields. */
const APPEND = 0x12, APPEND_FIELDS = 66

/**
 * A frame's messages, read strictly by the client's reader; a member link's frame that holds Node's
 * own Raft verbs (under `Inside`, spec/SHELL.md 5.1, as built at H4c), which the client's reader
 * does not read, gives its other messages, each walked by its head. A frame in its pointer form
 * (`pointed`: R12, kind 1's form since H4c) has each `APPEND`'s batches left out, so an `APPEND` is
 * walked by its entries, each a term and a type, since its length counts the batches.
 */
const messagesOf = (frame: Uint8Array, pointed = false): Message[] => {
  const v = new DataView(frame.buffer, frame.byteOffset, frame.length)
  const out: Message[] = []
  let raft = pointed
  for (let at = HEAD; at + MESSAGE_HEAD <= frame.length;) {
    const verb = frame[at] as number, len = v.getUint32(at + 2, true)
    if (pointed && verb === APPEND) {
      const r = new Reader(frame, at + MESSAGE_HEAD + APPEND_FIELDS)
      for (let k = r.varint(); k > 0; k--) r.take(9)
      at = r.at
      continue
    }
    if (verb >= VOTE && verb <= REPAIRED) raft = true
    else out.push({ verb, flags: frame[at + 1] as number, body: frame.subarray(at + MESSAGE_HEAD, at + MESSAGE_HEAD + len) })
    at += MESSAGE_HEAD + len
  }
  return raft ? out : readFrame(frame).messages
}

/**
 * A frame event's body (SHAPES 10.4, kind 1): its link, and its frame; in the pointer form (the
 * link's bit 31 set, since H4c), the link with the bit clear, and the frame after the list of rows,
 * its batches left out.
 */
const frameEvent = (body: Uint8Array): { link: number, frame: Uint8Array, pointed: boolean } => {
  const r = new Reader(body)
  const link = r.u32()
  if (link < LOCAL) return { link, frame: body.subarray(4), pointed: false }
  const count = r.varint()
  r.take(8)
  for (let k = 1; k < count; k++) r.varint()
  return { link: link - LOCAL, frame: body.subarray(r.at), pointed: true }
}

export const hex = (b: Uint8Array): string => Array.from(b, (x) => x.toString(16).padStart(2, '0')).join('')
export const hex16 = (n: bigint): string => n.toString(16).padStart(16, '0')
/** A write's identity: its resource's id, its stream, its slot and its number (a stream is a resource's). */
export const idOf = (resource: string, stream: bigint, slot: number, number: number | bigint): string => `${resource}/${hex16(stream)}/${slot}/${number}`
/** Whether position `q` is at or past `p`: the epoch first, then the sequence. */
const atOrPast = (q: { epoch: number, seq: number }, p: { epoch: number, seq: number }): boolean => q.epoch > p.epoch || (q.epoch === p.epoch && q.seq >= p.seq)
export const pos = (p: { slot: number, seq: number } | null | undefined): string => (p === null || p === undefined ? '-' : `${p.slot}:${p.seq}`)
const firstBy = <T extends { t: number }>(xs: readonly T[]): T | undefined => xs.reduce<T | undefined>((a, x) => (a === undefined || x.t < a.t ? x : a), undefined)
const push = <K, V>(m: Map<K, V[]>, k: K, v: V): void => {
  const xs = m.get(k)
  if (xs === undefined) m.set(k, [v])
  else xs.push(v)
}

/** A record's write id and slot, for a change or a mark of resource `resource`; null for any other. */
const recordId = (resource: string, r: LogRecord): { id: string, slot: number } | null => {
  const b = r.body
  if (b.kind === 'change') {
    const slot = slotOfStep(b.change.rows[0] as string | number)
    return { id: idOf(resource, b.numbers.stream, slot, b.numbers.number), slot }
  }
  if (b.kind === 'mark') return { id: idOf(resource, b.numbers.stream, b.slot, b.numbers.number), slot: b.slot }
  return null
}

export const ZERO = '0'.repeat(32)

/**
 * Hop 7's join: an answer is to a copy when it went out in the copy's server life, on its link,
 * to its ask number (RECORDER 5.3, RP10: never by the ask number alone).
 */
export const joins = (a: Answered, c: Arrival): boolean => a.s === c.s && a.l === c.l && a.link === c.link && a.ask === c.ask

/** All a trace holds, read once: the inputs from the tapes, the effects from the replays. */
export class Trace {
  readonly folder: string
  /** A world's run; null for a real run's folder. */
  readonly run: RunInfo | null
  /** A real run's: followed from the ask's arrival to the `DELTA` leaving (RECORDER 2.10). */
  readonly real: boolean
  readonly servers: number
  readonly lines: Line[] | null
  readonly arrivals = new Map<string, Arrival[]>()
  /** Own writes, by server, in tape order, each once by its first copy. */
  readonly own: Arrival[][] = []
  readonly seals = new Map<string, Batch[]>()
  readonly applies = new Map<string, Batch[]>()
  readonly appended: Fact[] = []
  readonly commits: Fact[] = []
  readonly placed = new Map<string, Placed[]>()
  readonly answers: Answered[] = []
  readonly carried = new Map<string, Carried[]>()
  readonly pictures: Carried[] = []
  readonly subs: Subscription[] = []
  /** Each `DELTA` and picture part sent, by the sub it names, to find its `SUB` again. */
  readonly heard: { at: At, link: number, sub: number, verb: 'DELTA' | 'SNAP' }[] = []
  /** Each link's client stream, by `<server>/<life>/<link>`. */
  readonly sessions = new Map<string, string>()
  /** Each take's committed batches, by server: the batch keys of its kind 1 items. */
  readonly takes: { at: At, keys: Set<string> }[][] = []
  /** Each resource's name by its id, and its id by its name: from asks that carry both, and hints' answers. */
  readonly names = new Map<string, string>()
  readonly ids = new Map<string, string>()
  /** Each ask that carried a resource's name, by `<server>/<life>/<link>/<ask>`, for its answer's id. */
  readonly #named = new Map<string, string>()
  /** Why a life gave no effects: a replay that differs or faults. */
  readonly gaps: string[] = []
  /**
   * Each server life's inputs: its event, its time, and the time of the first Tick at or after it
   * (a real run's bound for the order across servers; in a world's, its time).
   */
  readonly #inputs = new Map<string, { e: number, t: number, u: number }[]>()
  /** Each link's role from its `HELLO`, by `<server>/<life>/<link>`. */
  readonly roles = new Map<string, string>()
  /** Each member link's peer, its `HELLO`'s member id (hex), by `<server>/<life>/<link>`. */
  readonly members = new Map<string, string>()
  /** The wall clock's milliseconds that time 0 stands for: the world's start, or a real run's earliest Tick. */
  readonly #base: number

  constructor(folder: string, src: Source) {
    this.folder = folder
    this.run = src.run
    this.real = src.run === null
    this.servers = src.servers.length
    this.lines = src.history === undefined ? null : src.history.split('\n').filter((x) => x !== '').map((x) => JSON.parse(x) as Line)
    this.#base = this.real ? Math.min(...src.servers.flat().map((x) => firstTick(x.tape))) : START_MS
    if (!Number.isFinite(this.#base)) this.#base = 0
    const raw: Arrival[] = []
    for (const [s, lives] of src.servers.entries()) {
      this.own[s] = []
      this.takes[s] = []
      for (const x of lives) this.#life(s, x.l, x.tape, raw)
      for (const x of lives) this.#effects(s, x.l, x.views())
    }
    for (const [id, name] of this.names) this.ids.set(name, id)
    // Each copy named by its resource's id: a first contact's ask carries its name alone.
    // An own write is named by its first hand-in, wherever its forwards were read first: a server
    // read before its own can hold a forward of it.
    const own = new Set<string>()
    for (const a of raw) {
      a.resource = a.resource !== ZERO ? a.resource : (a.name === null ? undefined : this.ids.get(a.name)) ?? ZERO
      a.id = `${a.resource}/${a.key}`
      push(this.arrivals, a.id, a)
      if (a.via === 'hand-in' && !a.mark && !own.has(a.id)) {
        own.add(a.id)
        this.own[a.s]?.push(a)
      }
    }
  }

  /** The time of input `n` of a server life. */
  at(s: number, l: number, n: number): At {
    const x = this.#inputs.get(`${s}/${l}`)?.[n - 1]
    return { s, l, n, e: x?.e ?? -1, t: x?.t ?? -1 }
  }

  /**
   * The latest time a hop can have happened at: in a real run, the time of the first Tick at or
   * after it on its tape (none, no bound), read by its input, since its own time is the last Tick's
   * before it; in a world's, its time (spec/SHELL.md 2.9, "TEST-08's viewer on real dirs", pick 5).
   */
  upper(a: At): number {
    return this.real ? (this.#inputs.get(`${a.s}/${a.l}`)?.[a.n - 1]?.u ?? a.t) : a.t
  }

  /** One life's tape: its links, arrivals, subs and own asks. */
  #life(s: number, l: number, tape: Uint8Array, raw: Arrival[]): void {
    const evs = events(tape)
    const first = evs.find((ev) => ev.kind === TICK)
    let t = first === undefined ? 0 : this.#tick(first.body)
    const inputs: { e: number, t: number, u: number }[] = []
    this.#inputs.set(`${s}/${l}`, inputs)
    const roles = new Map<number, string>()
    for (const [e, ev] of evs.entries()) {
      if (ev.kind === DIGEST) continue
      if (ev.kind === TICK) t = this.#tick(ev.body)
      inputs.push({ e, t, u: ev.kind === TICK || !this.real ? t : Infinity })
      const at: At = { s, l, n: inputs.length, e, t }
      const r = new Reader(ev.body)
      try {
        if (ev.kind === LINK_UP) {
          const link = r.u32()
          const h = readHello(ev.body.subarray(4))
          roles.set(link, h.role)
          this.roles.set(`${s}/${l}/${link}`, h.role)
          if (h.role === 'member') this.members.set(`${s}/${l}/${link}`, hex(h.member))
        } else if (ev.kind === FRAME) {
          const { link, frame, pointed } = frameEvent(ev.body)
          const via = roles.get(link) === 'client' ? 'client' : 'member'
          for (const m of messagesOf(frame, pointed)) {
            if (m.verb === ASK) this.#ask(at, link, via, readAsk(m.flags, m.body), raw)
            else if (m.verb === SUB) {
              const sb = readSub(m.body)
              const key = sb.key?.[0]
              this.subs.push({ ...at, link, sub: sb.sub, resource: hex(sb.resource), selector: sb.selector, group: sb.group, slot: key === undefined ? null : slotOfStep(key) })
            }
          }
        } else if (ev.kind === HAND_IN) {
          while (!r.done()) {
            const link = r.u32()
            const verb = r.u8()
            const flags = r.u8()
            const body = r.take(r.u32())
            if (verb === ASK) this.#ask(at, link + LOCAL, 'hand-in', readAsk(flags, body), raw)
          }
        }
      } catch {
        // A frame that does not read, a scripted bad one among them, is passed over (2.10, R7's picks).
      }
    }
    // A real run's bound: each input's next Tick, read back from the end.
    let next = Infinity
    for (let k = inputs.length - 1; k >= 0; k--) {
      const x = inputs[k] as { e: number, t: number, u: number }
      if (x.u !== Infinity) next = x.u
      else x.u = next
    }
  }

  /** A Tick's time: its wall clock's milliseconds less the base. */
  #tick(body: Uint8Array): number {
    return tickMs(body) - this.#base
  }

  #ask(at: At, link: number, via: Arrival['via'], a: Ask, raw: Arrival[]): void {
    const stream = hex16(a.numbers.stream)
    if (via === 'client' && !this.sessions.has(`${at.s}/${at.l}/${link}`)) this.sessions.set(`${at.s}/${at.l}/${link}`, stream)
    const resource = hex(a.resource)
    const name = a.check?.name ?? null
    if (name !== null && resource !== ZERO) this.names.set(resource, name)
    if (name !== null) this.#named.set(`${at.s}/${at.l}/${link}/${a.ask}`, name)
    if (a.kind !== 'write' || a.item === null) return
    const slot = a.item.kind === 'write' ? slotOfStep(a.item.write.change.rows[0] as string | number) : a.item.slot
    const key = `${stream}/${slot}/${a.numbers.number}`
    raw.push({ ...at, link, via, ask: a.ask, copy: a.copy, id: '', resource, name, key, mark: a.numbers.mark === true })
  }

  #apply(at: At, group: string, index: number, bytes: Uint8Array | undefined): void {
    if (bytes === undefined) return
    const key = Buffer.from(bytes).toString('base64')
    const gk = `${group}/${index}`
    const known = this.applies.has(gk) && (this.applies.get(gk) as Batch[]).some((b) => b.key === key)
    push(this.applies, gk, { ...at, group, key, index })
    if (known) return
    const b = readBatch(bytes)
    const resource = hex(b.head.resource)
    for (const rec of b.records) {
      const r = recordId(resource, rec)
      if (r !== null) push(this.placed, r.id, { group, index, slot: r.slot, epoch: EPOCH, seq: rec.seq, key, resource })
    }
  }

  /** One life's effects, from its two views: frames and batches handed out, and its takes. */
  #effects(s: number, l: number, v: ReturnType<LifeIn['views']>): void {
    if (typeof v === 'string') {
      this.gaps.push(`server ${s} life ${l}: ${v}`)
      return
    }
    if (typeof v.sent === 'string') this.gaps.push(`server ${s} life ${l}: ${v.sent}`)
    else this.#sent(s, l, v.sent)
    if (typeof v.lines === 'string') this.gaps.push(`server ${s} life ${l}: ${v.lines}`)
    else this.#lines(s, l, v.lines)
  }

  #sent(s: number, l: number, v: Uint8Array): void {
    const dv = new DataView(v.buffer, v.byteOffset, v.byteLength)
    for (let i = 0; i < v.length;) {
      const kind = v[i] as number
      const at = this.at(s, l, dv.getUint32(i + 1, true))
      if (kind === SENT_FRAME) {
        const link = dv.getUint32(i + 5, true)
        const len = dv.getUint32(i + 9, true)
        this.#frame(at, link, v.subarray(i + 13, i + 13 + len))
        i += 13 + len
      } else if (kind === SENT_BATCH) {
        const group = `${hex(v.subarray(i + 5, i + 21))}:${dv.getUint16(i + 21, true)}`
        const len = dv.getUint32(i + 23, true)
        const bytes = v.subarray(i + 27, i + 27 + len)
        const key = Buffer.from(bytes).toString('base64')
        const b = readBatch(bytes)
        for (const rec of b.records) {
          const r = recordId(hex(b.head.resource), rec)
          if (r !== null) push(this.seals, r.id, { ...at, group, key, index: 0 })
        }
        i += 27 + len
      } else if (kind === SENT_APPENDED || kind === SENT_COMMITTED || kind === SENT_APPLY) {
        const group = `${hex(v.subarray(i + 5, i + 21))}:${dv.getUint16(i + 21, true)}`
        const index = Number(dv.getBigUint64(i + 23, true))
        if (kind === SENT_APPENDED) this.appended.push({ ...at, group, index })
        else if (kind === SENT_COMMITTED) this.commits.push({ ...at, group, index })
        if (kind !== SENT_APPLY) {
          i += 31
          continue
        }
        const len = dv.getUint32(i + 31, true)
        this.#apply(at, group, index, v.subarray(i + 35, i + 35 + len))
        i += 35 + len
      } else throw new Error(`view: a sent view's record of kind ${kind}`)
    }
  }

  #frame(at: At, link: number, bytes: Uint8Array): void {
    for (const m of messagesOf(bytes)) {
      if (m.verb === ANSWER) {
        const a = readAnswer(m.flags, m.body)
        this.answers.push(answered(at, link, a))
        // A hint's answer gives the id of the resource its ask named (SHAPES 7.5 field 12).
        const name = this.#named.get(`${at.s}/${at.l}/${link}/${a.ask}`)
        if (a.check !== null && name !== undefined) this.names.set(hex(a.check.resource), name)
      } else if (m.verb === DELTA) {
        const d = readDelta(m.body)
        this.heard.push({ at, link, sub: d.sub, verb: 'DELTA' })
        const sb = this.subOf(at, link, d.sub)
        for (const run of d.runs) {
          for (const rec of run.records) {
            const r = recordId(sb?.resource ?? ZERO, rec)
            // The epoch is the one the frame's `touched` names for the slot; a slot it does not name has none.
            if (r !== null) push(this.carried, r.id, { ...at, link, sub: d.sub, slot: r.slot, epoch: d.touched.find((x) => x.slot === r.slot)?.at.epoch ?? -1, seq: rec.seq, resource: sb?.resource ?? ZERO })
          }
        }
      } else if (m.verb === SNAP) {
        const p = readSnap(m.flags, m.body)
        this.heard.push({ at, link, sub: p.sub, verb: 'SNAP' })
        const resource = this.subOf(at, link, p.sub)?.resource ?? ZERO
        for (const row of p.rows) this.pictures.push({ ...at, link, sub: p.sub, slot: slotOfStep(row.key[0] as string | number), epoch: row.version.epoch, seq: row.version.seq, resource })
      }
    }
  }

  /** The `SUB` a `DELTA` or `SNAP` answers: the last on its link, in its life, with its sub number, before it. */
  subOf(at: At, link: number, sub: number): Subscription | undefined {
    let found: Subscription | undefined
    for (const sb of this.subs) if (sb.s === at.s && sb.l === at.l && sb.link === link && sb.sub === sub && sb.n <= at.n) found = sb
    return found
  }

  /** A `DELTA` or picture part whose `SUB` is not found: one the viewer would otherwise pass over quietly. */
  orphans(): string[] {
    return this.heard.filter((h) => this.subOf(h.at, h.link, h.sub) === undefined).map((h) => `a ${h.verb} on server ${h.at.s} life ${h.at.l} link ${h.link} to sub ${h.sub} has no SUB before it on that link`)
  }

  #lines(s: number, l: number, v: Uint8Array): void {
    const dv = new DataView(v.buffer, v.byteOffset, v.byteLength)
    for (let i = 0; i < v.length;) {
      const kind = v[i] as number
      const at = this.at(s, l, dv.getUint32(i + 1, true))
      const line = Number(dv.getBigUint64(i + 5, true))
      i += 13
      if (kind !== TAKE && kind !== 13) continue
      const body = v.subarray(i, i + line)
      i += line
      if (kind !== TAKE) continue
      const keys = new Set<string>()
      const r = new Reader(body)
      while (!r.done()) {
        const item = r.u8()
        const b = new Reader(r.take(r.u32()))
        if (item === BATCHES) {
          b.varint()
          b.take(18)
          while (!b.done()) {
            const len = new DataView(b.b.buffer, b.b.byteOffset + b.at, 4).getUint32(0, true)
            keys.add(Buffer.from(b.take(len)).toString('base64'))
          }
        } else if (item === ANSWERS) {
          const link = b.u32() + LOCAL
          b.varint()
          b.varint()
          b.u8()
          const flags = b.u8()
          this.answers.push(answered(at, link, readAnswer(flags, b.take(b.u32()))))
        }
      }
      if (keys.size > 0) this.takes[s]?.push({ at, keys })
    }
  }

  /** The writes: each client's from the history, in order, then each server's own. */
  writes(): Write[] {
    const out: Write[] = []
    const ends = new Map<string, Line>()
    // A history line's attempt: its process, its resource (the key's first part), stream, slot and number.
    const attempt = (x: Line): string => `${x.process}/${(x.key ?? '').split('/')[0]}/${x.stream}/${x.slot}/${x.number}`
    for (const x of this.lines ?? []) if (x.type !== 'invoke' && x.type !== 'commit' && x.stream !== null && x.stream !== undefined) ends.set(attempt(x), x)
    const count = new Map<number, number>()
    for (const x of this.lines ?? []) {
      if (x.type !== 'invoke' || (x.f !== 'write' && x.f !== 'cas') || x.stream === null || x.stream === undefined) continue
      const n = (count.get(x.process) ?? 0) + 1
      count.set(x.process, n)
      const resource = this.ids.get((x.key ?? '').split('/')[0] ?? '') ?? ZERO
      out.push({ id: `${resource}/${x.stream}/${x.slot}/${x.number}`, stream: BigInt(`0x${x.stream}`), slot: x.slot as number, number: x.number as string, who: `client ${x.process}`, process: x.process, label: `client ${x.process}'s write ${n}, ${x.f} ${x.key} = ${JSON.stringify(x.value)}`, invoked: x.at, told: ends.get(attempt(x)) ?? null })
    }
    // A real run's client writes: each by the link its first copy came on, in its order there.
    if (this.real) {
      const first = new Map<string, Arrival>()
      for (const xs of this.arrivals.values()) {
        // Its first copy: the lowest copy number, then the earliest.
        const a = xs.filter((x) => x.via === 'client').sort((x, y) => x.copy - y.copy || x.t - y.t || x.s - y.s || x.l - y.l || x.n - y.n)[0]
        if (a !== undefined) first.set(a.id, a)
      }
      const count = new Map<string, number>()
      for (const a of [...first.values()].sort((x, y) => x.s - y.s || x.l - y.l || x.link - y.link || x.n - y.n || x.e - y.e)) {
        const link = `${a.s}/${a.l}/${a.link}`
        const n = (count.get(link) ?? 0) + 1
        count.set(link, n)
        const [, stream, slot, number] = a.id.split('/') as [string, string, string, string]
        const name = this.names.get(a.resource) ?? a.name ?? a.resource
        out.push({ id: a.id, stream: BigInt(`0x${stream}`), slot: Number(slot), number, who: `server ${a.s} life ${a.l} link ${a.link}`, process: null, label: `server ${a.s} life ${a.l} link ${a.link}'s write ${n}, to ${name}`, invoked: a.t, told: null, link })
      }
    }
    for (const [s, own] of this.own.entries()) {
      for (const [k, a] of own.entries()) {
        const [, stream, slot, number] = a.id.split('/') as [string, string, string, string]
        const name = this.names.get(a.resource) ?? a.name ?? a.resource
        out.push({ id: a.id, stream: BigInt(`0x${stream}`), slot: Number(slot), number, who: `server ${s}`, process: null, label: `server ${s}'s own write ${k + 1}, to ${name}`, invoked: a.t, told: null, lease: name === '#sessions' })
      }
    }
    return out
  }
}

/** A Tick's wall clock in milliseconds (SHAPES 10.4: the steady clock's nanoseconds, then this). */
const tickMs = (body: Uint8Array): number => Number(new DataView(body.buffer, body.byteOffset + 8, 8).getBigUint64(0, true))

/** A tape's first Tick's wall clock in milliseconds; none, Infinity. */
const firstTick = (tape: Uint8Array): number => {
  const t = events(tape).find((ev) => ev.kind === TICK)
  return t === undefined ? Infinity : tickMs(t.body)
}

const answered = (at: At, link: number, a: Answer): Answered => ({ ...at, link, ask: a.ask, code: a.code, version: a.version })

/** What a write came to: every hop found, for the lines and for TEST-08's check. */
export interface Path {
  readonly w: Write
  readonly arrivals: Arrival[]
  /** The copy the answer goes to: its highest copy number, on a client's link or a hand-in. */
  readonly latest: Arrival | null
  readonly seals: Batch[]
  /** The committed record, each index once. */
  readonly placed: Placed[]
  readonly applies: Batch[]
  readonly appended: Fact | null
  readonly commits: Fact[]
  readonly answers: Answered[]
  /** Each forward and the answer to it. */
  readonly forwards: { a: Arrival, answers: Answered[] }[]
  readonly carried: Carried[]
  /** Hop 8: each other client (a world's by its process, a real run's by its link) with a `SUB` on the slot. */
  readonly second: { who: string, why: string | null, sub: Subscription | null, hit: Carried | null, picture: boolean, callback: Line | null }[]
  readonly deriver: string[] | Hop[]
}

/** One line of the viewer: world time, process, what happened, position. */
export interface Hop { readonly t: number | null, readonly who: string, readonly what: string, readonly pos: string }

/** Follows one write through the trace. */
export const follow = (tr: Trace, w: Write): Path => {
  const arrivals = [...(tr.arrivals.get(w.id) ?? [])].sort((a, b) => a.t - b.t || a.s - b.s)
  const direct = arrivals.filter((a) => a.via !== 'member')
  const top = Math.max(-1, ...direct.map((a) => a.copy))
  const latest = direct.find((a) => a.copy === top) ?? null
  const placed = [...new Map((tr.placed.get(w.id) ?? []).map((p) => [`${p.group}/${p.index}`, p])).values()]
  const p = placed[0]
  const applies = p === undefined ? [] : (tr.applies.get(`${p.group}/${p.index}`) ?? [])
  const seals = (tr.seals.get(w.id) ?? []).map((b) => (p !== undefined && b.key === p.key ? { ...b, index: p.index } : b))
  const sealed = seals.find((b) => p !== undefined && b.key === p.key)
  const appended = sealed === undefined ? null : tr.appended.find((f) => f.s === sealed.s && f.l === sealed.l && f.group === sealed.group && f.index === sealed.index) ?? null
  const commits: Fact[] = []
  if (p !== undefined) {
    for (const a of applies) {
      if (commits.some((c) => c.s === a.s && c.l === a.l)) continue
      // A commit and its apply come in one input.
      const c = tr.commits.find((f) => f.s === a.s && f.l === a.l && f.group === p.group && f.index >= p.index && f.n <= a.n)
      if (c !== undefined) commits.push(c)
    }
  }
  const answers = latest === null ? [] : tr.answers.filter((x) => joins(x, latest))
  const forwards = arrivals.filter((a) => a.via === 'member').map((a) => ({ a, answers: tr.answers.filter((x) => joins(x, a)) }))
  const carried = tr.carried.get(w.id) ?? []
  return { w, arrivals, latest, seals, placed, applies, appended, commits, answers, forwards, carried, second: tr.real ? secondReal(tr, arrivals, p) : second(tr, w, p), deriver: tr.real ? [] : deriver(tr, w, p) }
}

/** Hop 8: each client but the writer, its `SUB` on the slot, the `DELTA` or picture that holds the write, its callback. */
const second = (tr: Trace, w: Write, p: Placed | undefined): Path['second'] => {
  if (tr.lines === null) return []
  const processes = new Map<string, number>()
  for (const x of tr.lines) if (x.type === 'invoke' && typeof x.stream === 'string') processes.set(x.stream, x.process)
  const out: Path['second'] = []
  for (const process of new Set(processes.values())) {
    if (process === w.process) continue
    const of = (sb: Subscription): boolean => processes.get(tr.sessions.get(`${sb.s}/${sb.l}/${sb.link}`) ?? '') === process && sb.selector !== 3
    const mine = tr.subs.filter(of)
    const covers = p === undefined ? [] : mine.filter((sb) => covering(sb, p))
    if (p === undefined || covers.length === 0) {
      out.push({ who: `client ${process}`, why: p === undefined ? 'the write has no record' : 'no SUB of the resource on the slot', sub: null, hit: null, picture: false, callback: null })
      continue
    }
    const found = held(tr, w.id, p, covers)
    const resources = new Set(mine.map((sb) => sb.resource))
    const callback = resources.size > 1 ? null : tr.lines.find((x) => x.type === 'commit' && x.process === process && (x.positions ?? []).some((q) => q.slot === p.slot && atOrPast(q, p))) ?? null
    out.push({ who: `client ${process}`, why: resources.size > 1 ? 'its callbacks cannot be told apart: a commit line names no resource' : null, sub: found?.sub ?? covers[0] ?? null, hit: found?.hit ?? null, picture: found?.picture ?? false, callback })
  }
  return out
}

/** Of `SUB`s that cover the record at `p`, the first `DELTA` or picture that holds write `id`. */
const held = (tr: Trace, id: string, p: Placed, covers: readonly Subscription[]): { sub: Subscription, hit: Carried, picture: boolean } | null => {
  let found: { sub: Subscription, hit: Carried, picture: boolean } | null = null
  for (const sb of covers) {
    const on = (c: Carried): boolean => c.s === sb.s && c.l === sb.l && c.link === sb.link && c.sub === sb.sub
    const d = firstBy(tr.carried.get(id)?.filter(on) ?? [])
    const pic = firstBy(tr.pictures.filter((c) => on(c) && c.slot === p.slot && atOrPast(c, p)))
    const hit = d !== undefined && (pic === undefined || d.t <= pic.t) ? { hit: d, picture: false } : pic !== undefined ? { hit: pic, picture: true } : null
    if (hit !== null && (found === null || hit.hit.t < found.hit.t)) found = { sub: sb, ...hit }
  }
  return found
}

/** Whether `SUB` `sb` covers the record at `p`: its resource, and its group or its partition. */
const covering = (sb: Subscription, p: Placed): boolean => sb.resource === p.resource && ((sb.selector === WHOLE && sb.group === (p.slot < SPLIT ? 0 : 1)) || (sb.selector === PARTITION && sb.slot === p.slot))

/**
 * Hop 8 on a real run (spec/SHELL.md 2.9, "TEST-08's viewer on real dirs", pick 3): each client
 * link of any server life, but the links the write's copies came on, with a `SUB` that covers its
 * slot, and the `DELTA` or picture that holds the write there. A real run has no callback.
 */
const secondReal = (tr: Trace, arrivals: readonly Arrival[], p: Placed | undefined): Path['second'] => {
  if (p === undefined) return []
  const mine = new Set(arrivals.filter((a) => a.via === 'client').map((a) => `${a.s}/${a.l}/${a.link}`))
  const links = new Map<string, Subscription[]>()
  for (const sb of tr.subs) {
    const k = `${sb.s}/${sb.l}/${sb.link}`
    if (sb.selector !== 3 && tr.roles.get(k) === 'client' && !mine.has(k) && covering(sb, p)) push(links, k, sb)
  }
  return [...links].map(([k, covers]) => {
    const found = held(tr, arrivals[0]?.id ?? '', p, covers)
    const [s, l, link] = k.split('/')
    return { who: `server ${s} life ${l} link ${link}`, why: null, sub: found?.sub ?? covers[0] ?? null, hit: found?.hit ?? null, picture: found?.picture ?? false, callback: null }
  })
}

/** Hop 9: the deriver's take of the write's batch, its marked write, that write's record and its answer. */
const deriver = (tr: Trace, w: Write, p: Placed | undefined): string[] | Hop[] => {
  const run = tr.run as RunInfo
  const ds = CONFIG[run.config].derivers
  if (ds.length === 0) return [`no deriver: ${run.config} runs none`]
  const name = p === undefined ? null : tr.names.get(p.resource) ?? null
  if (p === undefined) return ['the write has no record']
  if (name !== 'orders') return [`the write is to ${name ?? p.resource}, not the deriver's source`]
  const hops: Hop[] = []
  for (const d of ds) {
    const take = (tr.takes[d] ?? []).find((x) => x.keys.has(p.key))
    hops.push(take === undefined ? { t: null, who: `server ${d}`, what: 'the deriver takes it: none', pos: '-' } : { t: take.at.t, who: `server ${d} life ${take.at.l}`, what: `the deriver takes its batch (a kind 1 item, input ${take.at.n})`, pos: pos(p) })
    const marks = [...tr.arrivals.values()].flat().filter((a) => a.s === d && a.via === 'hand-in' && markOf(a.id, p))
    const mark = firstBy(marks)
    if (mark === undefined) {
      hops.push({ t: null, who: `server ${d}`, what: 'its marked write: none', pos: '-' })
      continue
    }
    hops.push({ t: mark.t, who: `server ${d} life ${mark.l}`, what: `its marked write goes down: ask ${mark.ask} copy ${mark.copy}, mark ${mark.id.split('/')[3]} (${marks.length} sends)`, pos: '-' })
    const rec = tr.placed.get(mark.id)?.[0]
    const applied = rec === undefined ? undefined : firstBy(tr.applies.get(`${rec.group}/${rec.index}`) ?? [])
    hops.push(rec === undefined || applied === undefined ? { t: null, who: '-', what: 'its record: none', pos: '-' } : { t: applied.t, who: `server ${applied.s} life ${applied.l}`, what: `its record in ${tr.names.get(rec.resource) ?? rec.resource}, group ${rec.group.split(':')[1]} index ${rec.index}, first applied here`, pos: pos(rec) })
    const answer = firstBy(tr.answers.filter((x) => marks.some((m) => joins(x, m)) && x.code === 0))
    hops.push(answer === undefined ? { t: null, who: `server ${d}`, what: 'its answer: none done', pos: '-' } : { t: answer.t, who: `server ${d} life ${answer.l}`, what: 'its answer: done (a kind 9 item)', pos: pos(answer.version === null ? null : { slot: rec?.slot ?? 0, seq: answer.version.seq }) })
  }
  return hops
}

/** Whether an own ask's id is a deriver's marked write for the record at `p` (`srchi-marks.9`). */
const markOf = (id: string, p: Placed): boolean => {
  const [, stream, , number] = id.split('/') as [string, string, string, string]
  const s = BigInt(`0x${stream}`)
  const n = BigInt(number)
  return (s & MARK) !== 0n && Number(s & 0xfffn) === p.slot && n >= BigInt(p.seq) * 256n && n < BigInt(p.seq + 1) * 256n
}

const versionOf = (x: Line | null): Parts | null => (x === null || x.type !== 'ok' || typeof x.version !== 'string' ? null : readVersionText(x.version))

/** The lines of one write's path, in 2.10's order. */
export const hops = (tr: Trace, path: Path): Hop[] => {
  const { w } = path
  const p = path.placed[0]
  const out: Hop[] = []
  const where = (a: At): string => `server ${a.s} life ${a.l}`
  // A real run has no call line: it begins at the ask's arrival (RECORDER 2.10).
  if (!tr.real) out.push({ t: w.invoked, who: w.who, what: w.process === null ? 'the call: an own ask in a hand-in' : 'the call (its invoke line)', pos: '-' })
  for (const a of path.arrivals) {
    const how = a.via === 'client' ? `arrives on link ${a.link} (a client's)` : a.via === 'member' ? `forwarded on link ${a.link} (a member's)` : 'goes down in a hand-in'
    out.push({ t: a.t, who: where(a), what: `the ask ${how}: ask ${a.ask}, copy ${a.copy}, input ${a.n}`, pos: '-' })
  }
  if (path.arrivals.length === 0) out.push({ t: null, who: '-', what: 'the ask arrives: none', pos: '-' })
  for (const b of path.seals) out.push({ t: b.t, who: where(b), what: `judged and sealed in a batch of group ${b.group.split(':')[1]}${p !== undefined && b.key === p.key ? `, committed at index ${p.index}` : ': no copy applied it'}`, pos: p !== undefined && b.key === p.key ? pos(p) : '-' })
  if (path.seals.length === 0) out.push({ t: null, who: '-', what: 'judged and sealed: none', pos: '-' })
  const a = path.appended
  out.push(a === null ? { t: null, who: '-', what: 'on the leader\'s disk: none', pos: '-' } : { t: a.t, who: where(a), what: `on the leader's disk: appended at index ${a.index}`, pos: pos(p) })
  const first = new Map<number, Batch>()
  for (const x of path.applies) if (!first.has(x.s)) first.set(x.s, x)
  for (const [s, x] of [...first].sort((m, n) => m[1].t - n[1].t || m[0] - n[0])) {
    const c = path.commits.find((f) => f.s === s && f.l === x.l)
    if (c !== undefined) out.push({ t: c.t, who: where(c), what: `committed: a commit fact at index ${c.index}`, pos: pos(p) })
    const again = path.applies.filter((y) => y.s === s).length - 1
    out.push({ t: x.t, who: where(x), what: `folded: applied at index ${x.index}${again > 0 ? ` (and ${again} more times in later lives)` : ''}`, pos: pos(p) })
  }
  if (path.applies.length === 0) out.push({ t: null, who: '-', what: 'committed and folded: none', pos: '-' })
  for (const f of path.forwards) for (const x of f.answers) out.push({ t: x.t, who: where(x), what: `the leader answers the forward on link ${x.link}: code ${x.code}`, pos: pos(x.version === null ? null : { slot: w.slot, seq: x.version.seq }) })
  for (const x of path.answers) out.push({ t: x.t, who: where(x), what: `the answer: ${x.link >= LOCAL ? `a kind 9 item on local link ${x.link - LOCAL}` : `an ANSWER on link ${x.link}`} to ask ${x.ask}, code ${x.code}`, pos: pos(x.version === null ? null : { slot: w.slot, seq: x.version.seq }) })
  if (path.answers.length === 0) out.push({ t: null, who: '-', what: 'the answer: none', pos: '-' })
  if (w.process !== null) {
    const v = versionOf(w.told)
    out.push(tr.lines === null ? { t: null, who: w.who, what: 'no history in the trace (the Rust stand-in clients)', pos: '-' } : w.told === null ? { t: null, who: w.who, what: 'told: none', pos: '-' } : { t: w.told.at, who: w.who, what: `told ${w.told.type}${w.told.type === 'ok' ? '' : ` ${String(w.told.value)}`} (its history line)`, pos: pos(v === null ? null : { slot: w.slot, seq: v.seq }) })
  }
  if (tr.real) {
    if (path.second.length === 0) out.push({ t: null, who: '-', what: 'the second client: no client link but the writer\'s has a SUB of the resource on the slot', pos: '-' })
  } else if (tr.lines === null) out.push({ t: null, who: '-', what: 'the second client: no history in the trace (the Rust stand-in clients)', pos: '-' })
  else if (path.second.length === 0 || path.second.every((x) => x.sub === null)) out.push({ t: null, who: '-', what: 'the second client: no client but the writer has a SUB of the resource on the slot', pos: '-' })
  for (const x of path.second) {
    if (x.sub === null) continue
    const sb = x.sub
    out.push(x.hit === null ? { t: null, who: x.who, what: `its SUB ${sb.sub} on server ${sb.s} life ${sb.l} link ${sb.link}: no DELTA or picture holds it`, pos: '-' } : { t: x.hit.t, who: where(x.hit), what: `${x.picture ? 'a picture' : 'a DELTA'} ${tr.real ? 'leaves' : `to ${x.who}`} on link ${x.hit.link}, sub ${x.hit.sub}`, pos: pos(x.hit) })
    if (tr.real) continue
    if (x.why !== null) out.push({ t: null, who: x.who, what: x.why, pos: '-' })
    else out.push(x.callback === null ? { t: null, who: x.who, what: 'its callback: none', pos: '-' } : { t: x.callback.at, who: x.who, what: 'its callback (a commit line)', pos: pos(x.callback.positions?.find((q) => q.slot === w.slot)) })
  }
  for (const d of path.deriver) out.push(typeof d === 'string' ? { t: null, who: '-', what: d, pos: '-' } : d)
  return out
}

/** The viewer's text: a head line, then a line a hop. */
export const text = (tr: Trace, path: Path): string[] => {
  const { w } = path
  const said = tr.run === null ? `a real run of ${tr.servers} servers, from the ask's arrival to the DELTA leaving` : `config ${tr.run.config} seed ${tr.run.seed}`
  const head = [`view ${tr.folder}: ${said}`, `the write: ${w.label}, attempt ${hex16(w.stream)} slot ${w.slot} number ${w.number}`]
  for (const g of tr.gaps) head.push(`gap: ${g}`)
  return [...head, ...hops(tr, path).map((h) => {
    const t = h.t === null ? '     -' : String(h.t).padStart(6)
    const d = h.t === null ? '    -' : `+${h.t - w.invoked}`.padStart(5)
    return `${t} ms ${d} ms  ${h.who.padEnd(16)}  ${h.what}  ${h.pos}`
  })]
}

/** The same lines as one plain page: HTML-escaped, its style inline, no script, no outside file. */
export const page = (lines: readonly string[]): string => {
  const esc = (s: string): string => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;')
  return `<!DOCTYPE html>\n<html><head><meta charset="utf-8"><title>${esc(lines[0] ?? 'view')}</title>\n<style>body{font:14px monospace;margin:2em}pre{white-space:pre}</style></head>\n<body><pre>\n${lines.map(esc).join('\n')}\n</pre></body></html>\n`
}

/** A batch's term, from its bytes as the trace keys them. */
export const termOf = (key: string): number => Number(readBatch(new Uint8Array(Buffer.from(key, 'base64'))).head.term)

/** For each group and term, the lives that sealed a batch of it (spec/DEBUGGER.md 4, rule 1). */
const sealers = new WeakMap<Trace, Map<string, Set<string>>>()
export const sealersOf = (tr: Trace): Map<string, Set<string>> => {
  let m = sealers.get(tr)
  if (m !== undefined) return m
  m = new Map()
  for (const bs of tr.seals.values()) {
    for (const b of bs) {
      const gt = `${b.group}/${termOf(b.key)}`
      if (!m.has(gt)) m.set(gt, new Set())
      m.get(gt)?.add(`${b.s}/${b.l}`)
    }
  }
  sealers.set(tr, m)
  return m
}

/** For each life and group, the highest index at which a batch it sealed was committed. */
const tops = new WeakMap<Trace, Map<string, number>>()
const topsOf = (tr: Trace): Map<string, number> => {
  let m = tops.get(tr)
  if (m !== undefined) return m
  const at = new Map<string, number>()
  for (const bs of tr.applies.values()) for (const b of bs) at.set(`${b.group}|${b.key}`, Math.max(b.index, at.get(`${b.group}|${b.key}`) ?? -1))
  m = new Map()
  for (const bs of tr.seals.values()) {
    for (const b of bs) {
      const i = at.get(`${b.group}|${b.key}`)
      const k = `${b.s}/${b.l}/${b.group}`
      if (i !== undefined && i > (m.get(k) ?? -1)) m.set(k, i)
    }
  }
  tops.set(tr, m)
  return m
}

/** A committed write's seal lost with the end of its term's leader's tape (spec/DEBUGGER.md 4, rule 1). */
export interface SealLost { readonly s: number, readonly l: number, readonly group: string, readonly term: number }

/**
 * Rule 1: no tape holds the committed batch's seal; one life sealed another batch of its group in
 * its term, so led it; and that life's tape holds no seal of the group committed at a later index,
 * since a leader seals in index order. Else null.
 */
export const sealLost = (tr: Trace, path: Path): SealLost | null => {
  const p = path.placed[0]
  if (p === undefined || path.seals.some((b) => b.key === p.key)) return null
  const term = termOf(p.key)
  const led = [...(sealersOf(tr).get(`${p.group}/${term}`) ?? [])]
  if (led.length !== 1) return null
  const [s, l] = (led[0] as string).split('/').map(Number) as [number, number]
  if ((topsOf(tr).get(`${s}/${l}/${p.group}`) ?? -1) > p.index) return null
  return { s, l, group: p.group, term }
}

/** What TEST-08's check counts over a trace, so it cannot pass by reading nothing. */
export interface Counts { done: number, own: number, lease: number, forwards: number, shared: number, delta: number, lost: number }

/**
 * TEST-08's check on one write answered `done` (2.10, as built at R7): its input, its sealed
 * batch, its record, its answer, each once, and its hops in time order. Gives the first check
 * it fails, or null.
 */
export const check = (tr: Trace, path: Path): string | null => {
  const { w } = path
  const p = path.placed[0]
  const red = (what: string): string => `${w.label}: ${what}`
  const latest = path.latest
  if (latest === null) return red('its input: no copy arrived')
  const latestCopies = path.arrivals.filter((a) => a.via !== 'member' && a.copy === latest.copy)
  if (latestCopies.length !== 1) return red(`its input: its latest copy, ${latest.copy}, arrived ${latestCopies.length} times`)
  // On a real run, a seal a hard kill's lost buffer held passes by rule 1 alone (spec/DEBUGGER.md 4).
  const lost = tr.real ? sealLost(tr, path) : null
  if (path.seals.length === 0 && lost === null) return red('its ask: no batch proposed holds it')
  if (p === undefined) return red('its record: none committed')
  const committed = path.seals.filter((b) => b.key === p.key)
  if (lost === null && committed.length !== 1) return red(`its ask: ${committed.length} of its sealed batches are the one committed`)
  if (lost !== null && path.appended !== null) return red(`on the leader's disk: an appended fact on server ${path.appended.s} life ${path.appended.l}, but no seal on any tape`)
  if (lost !== null && path.applies.some((x) => x.s === lost.s && x.l === lost.l)) return red(`its record: applied on server ${lost.s} life ${lost.l}, whose tape lost its seal`)
  if (path.placed.length !== 1) return red(`its record: ${path.placed.length} committed, at ${path.placed.map(pos).join(', ')}`)
  if (path.applies.some((b) => b.key !== p.key)) return red(`its record: index ${p.index} of group ${p.group} holds other bytes on another copy`)
  const off = path.carried.find((c) => c.seq !== p.seq || c.epoch !== p.epoch)
  if (off !== undefined) return red(`its record: a DELTA on server ${off.s} life ${off.l} link ${off.link} carries it at ${pos(off)} epoch ${off.epoch}, not ${pos(p)} epoch ${p.epoch}`)
  if (path.answers.length !== 1) return red(`its answer: ${path.answers.length} found to ask ${latest.ask} on link ${latest.link} of server ${latest.s} life ${latest.l}`)
  const answer = path.answers[0] as Answered
  if (answer.code !== 0) return red(`its answer: code ${answer.code}, not done`)
  if (answer.version?.seq !== p.seq || answer.version.epoch !== p.epoch) return red(`its answer: version ${answer.version === null ? 'none' : `${answer.version.epoch}.${answer.version.seq}`}, not its record's ${p.epoch}.${p.seq} (${pos(p)})`)
  const told = versionOf(w.told)
  if (w.process !== null && (told?.seq !== p.seq || told.epoch !== p.epoch)) return red(`its history line: version ${told === null ? 'none' : `${told.epoch}.${told.seq}`}, not its record's ${p.epoch}.${p.seq} (${pos(p)})`)
  // In time order: across servers, a real run's hop by the first Tick after it (pick 5).
  const order = (what: string, a: number, b: number): string | null => (a <= b ? null : red(`out of time order: ${what} (${a} ms after ${b} ms)`))
  const before = (what: string, a: At, b: At): string | null => order(what, a.t, tr.upper(b))
  const firstArrival = path.arrivals[0] as Arrival
  // With its seal lost, the hops that follow the seal on the lost tape are not checked against it.
  const seal = committed[0]
  const firstApplies = new Map<number, Batch>()
  for (const x of path.applies) if (!firstApplies.has(x.s)) firstApplies.set(x.s, x)
  const checks: (string | null)[] = [
    tr.real ? null : order('the call before its first arrival', w.invoked, firstArrival.t),
    seal === undefined ? null : path.arrivals.some((a) => a.s === seal.s && a.l === seal.l && a.n <= seal.n) ? null : red(`out of time order: no copy arrived on server ${seal.s} life ${seal.l} before its seal`),
    seal === undefined ? null : path.appended === null ? red('on the leader\'s disk: no appended fact for its index on the sealing server') : before('its seal before the leader\'s appended', seal, path.appended),
    ...(seal === undefined ? [] : [...firstApplies.values()].map((x) => before(`its seal before server ${x.s}'s apply`, seal, x))),
    before('its latest copy before its answer', latest, answer),
    seal === undefined ? null : before('its seal before its answer', seal, answer),
    w.told === null ? null : order('its answer before its history line', answer.t, w.told.at),
    ...path.carried.map((c) => (path.applies.some((x) => x.s === c.s && x.l === c.l && x.n <= c.n) ? null : red(`out of time order: a DELTA on server ${c.s} life ${c.l} before that life applied it`))),
    ...path.second.map((x) => (x.hit === null || x.callback === null ? null : order(`${x.who}'s ${x.picture ? 'picture' : 'DELTA'} before its callback`, x.hit.t, x.callback.at))),
  ]
  return checks.find((c) => c !== null) ?? null
}

/** Whether a write was answered `done`: a client's by its history, an own write by its latest copy's answer. */
export const isDone = (tr: Trace, path: Path): boolean => (path.w.process === null ? path.answers.some((a) => a.code === 0) : path.w.told?.type === 'ok')

/** TEST-08's check over one trace: the first red, and the counts. */
export const checkTrace = (tr: Trace): { red: string | null, counts: Counts } => {
  const counts: Counts = { done: 0, own: 0, lease: 0, forwards: 0, shared: 0, delta: 0, lost: 0 }
  if (!tr.real && tr.lines === null) return { red: `view ${tr.folder}: no history in the trace`, counts }
  if (tr.gaps.length > 0) return { red: `view ${tr.folder}: ${tr.gaps[0]}`, counts }
  // A DELTA or picture whose SUB is not found is red, not passed over with resource 0.
  const orphan = tr.orphans()[0]
  if (orphan !== undefined) return { red: `view ${tr.folder}: its DELTA's SUB: ${orphan}`, counts }
  for (const w of tr.writes()) {
    const path = follow(tr, w)
    if (!isDone(tr, path)) continue
    counts.done++
    if (w.process === null && w.link === undefined) counts.own++
    if (w.lease === true) counts.lease++
    if (path.forwards.length > 0) counts.forwards++
    const l = path.latest
    if (l !== null && tr.answers.some((a) => a.s === l.s && a.l === l.l && a.ask === l.ask && a.link !== l.link)) counts.shared++
    if (path.second.some((x) => x.hit !== null && !x.picture)) counts.delta++
    const red = check(tr, path)
    if (red !== null) return { red: `view ${tr.folder}: ${red}`, counts }
    if (tr.real && sealLost(tr, path) !== null) counts.lost++
  }
  // The trace's own count: each client write its history shows answered `ok` is one followed. A
  // real run has no history: its test holds the count to the writers' own (pick 6).
  if (tr.lines === null) return { red: null, counts }
  const told = tr.lines.filter((x) => x.type === 'ok' && (x.f === 'write' || x.f === 'cas') && typeof x.stream === 'string').length
  if (told !== counts.done - counts.own) return { red: `view ${tr.folder}: its history count: ${told} client writes answered done in the history, ${counts.done - counts.own} followed`, counts }
  return { red: null, counts }
}

/** Picks the write `--write` names, or the default. */
export const pick = (tr: Trace, which: string | null): Write => {
  const ws = tr.writes()
  if (which === null) {
    const done = ws.filter((w) => w.process !== null && w.told?.type === 'ok').sort((a, b) => (a.told?.at ?? 0) - (b.told?.at ?? 0))[0]
    const linked = ws.filter((w) => w.link !== undefined).find((w) => isDone(tr, follow(tr, w)))
    const own = ws.find((w) => w.process === null && w.link === undefined && isDone(tr, follow(tr, w)))
    const w = done ?? linked ?? own
    if (w === undefined) throw new Error(`view ${tr.folder}: no write answered done`)
    return w
  }
  const r = /^(\d+)\/(\d+)\/(\d+):(\d+)$/.exec(which)
  if (r !== null) {
    const who = `server ${r[1]} life ${r[2]} link ${r[3]}`
    const w = ws.filter((x) => x.who === who)[Number(r[4]) - 1]
    if (w === undefined) throw new Error(`view ${tr.folder}: ${who} has no write ${r[4]}`)
    return w
  }
  const m = /^(s?)(\d+):(\d+)$/.exec(which)
  if (m === null) throw new Error('--write is <client endpoint>:<n>, s<server>:<n>, or on a real run <server>/<life>/<link>:<n>, n from 1')
  const who = `${m[1] === 's' ? 'server' : 'client'} ${m[2]}`
  const w = ws.filter((x) => x.who === who)[Number(m[3]) - 1]
  if (w === undefined) throw new Error(`view ${tr.folder}: ${who} has no write ${m[3]}`)
  return w
}

/** A world's kept trace as the viewer's source: each life's views replayed by the WASM build. */
export const worldSource = (sim: Sim, folder: string, trace: SeedTrace): Source => {
  const run = trace.run
  if (run === undefined) throw new Error(`view ${folder}: the trace has no run.txt`)
  // The viewer follows a write over one tape a life; a life of several kernel threads has one a
  // thread (spec/SHELL.md 2.15, HT3's pick 17: they are read together at HT6).
  if (run.threads !== 'one') throw new Error(`view ${folder}: a trace of --threads ${run.threads} holds a tape a kernel thread, which the viewer does not read yet; keep one with --threads one`)
  const replay = (f: () => Uint8Array | string): Uint8Array | string => {
    let v: Uint8Array | string
    try {
      v = f()
    } catch (e) {
      const text = panicText(sim)
      if (text === '') throw e
      sim.fresh()
      sim.ruleOff(run.ruleOff)
      return `the replay faults: ${text}`
    }
    return typeof v === 'string' ? `the replay ${v}` : v
  }
  const servers = [...trace.entries()].map(([s, st]) => st.tapes.map(oneTape).map((tape, k): LifeIn => ({
    l: k + 1,
    tape,
    views: () => {
      const bytes = layout({ tapes: [[tape]], journal: st.journal })
      return { sent: replay(() => sim.replaySent(run, s, k + 1, 0, bytes)), lines: replay(() => sim.replayLines(run, s, k + 1, bytes)) }
    },
  })))
  return { run, history: trace.history, servers }
}

/** A trace folder read whole. */
export const readFolder = (sim: Sim, folder: string): Trace => new Trace(folder, worldSource(sim, folder, readTrace(folder).trace))

/**
 * A real run's folder, as `io`'s example `trace` writes it (spec/SHELL.md 2.9, "TEST-08's viewer
 * on real dirs", pick 1): a folder `s<k>` a server and in it, a life by its epoch, `<E>.tape`,
 * `<E>.sent` and `<E>.lines`, or `<E>.gap` for a life that gave no views.
 */
export const readReal = (folder: string): Trace => {
  const servers: LifeIn[][] = []
  for (const name of readdirSync(folder)) {
    const m = /^s(\d+)$/.exec(name)
    if (m === null) continue
    const dir = path.join(folder, name)
    const epochs = readdirSync(dir).map((f) => /^(\d+)\.tape$/.exec(f)?.[1]).filter((x) => x !== undefined).map(Number).sort((a, b) => a - b)
    const file = (l: number, ext: string): Uint8Array => new Uint8Array(readFileSync(path.join(dir, `${l}.${ext}`)))
    servers[Number(m[1])] = epochs.map((l) => ({
      l,
      tape: file(l, 'tape'),
      views: () => (existsSync(path.join(dir, `${l}.gap`)) ? readFileSync(path.join(dir, `${l}.gap`), 'utf8') : { sent: file(l, 'sent'), lines: file(l, 'lines') }),
    }))
  }
  if (servers.length === 0) throw new Error(`view ${folder}: no server folder (s<k>) in it; make it with io's example trace`)
  return new Trace(folder, { run: null, history: undefined, servers: Array.from(servers, (x) => x ?? []) })
}

export const main = (argv: readonly string[]): number => {
  // The WASM build is loaded only for a world's trace: a real run's views are on disk.
  let sim: Sim | null = null
  const real = argv.includes('--real')
  const args = argv.filter((a) => a !== '--real')
  const read = (f: string): Trace => (real ? readReal(f) : readFolder((sim ??= new Sim(loadModule(modulePath()))), f))
  if (args[0] === '--check') {
    const folders = args.slice(1)
    if (folders.length === 0) {
      console.log('world/view.ts: --check names trace folders')
      return 2
    }
    let writes = 0, lost = 0
    for (const f of folders) {
      const r = checkTrace(read(f))
      if (r.red !== null) {
        console.log(`FAIL ${r.red}`)
        return 1
      }
      console.log(`view ${f}: ${r.counts.done} writes done (${r.counts.own} own), each found once and in time order; ${r.counts.forwards} forwarded, ${r.counts.shared} with an ask number another link carried, ${r.counts.delta} in another client's DELTA${r.counts.lost === 0 ? '' : `; ${r.counts.lost} sealed on a lost tape end`}`)
      writes += r.counts.done
      lost += r.counts.lost
    }
    console.log(`ok view: ${folders.length} traces, ${writes} writes${lost === 0 ? '' : `, ${lost} sealed on a lost tape end`}`)
    return 0
  }
  let folder: string | null = null, which: string | null = null, html: string | null = null
  for (let k = 0; k < args.length; k++) {
    const a = args[k]
    if (a === '--write' || a === '--html') {
      const v = args[++k]
      if (v === undefined) {
        console.log(`world/view.ts: ${a} needs a value`)
        return 2
      }
      if (a === '--write') which = v
      else html = v
    } else if (folder === null && a !== undefined) folder = a
    else {
      console.log(`world/view.ts: what is ${a}?`)
      return 2
    }
  }
  if (folder === null) {
    console.log('world/view.ts <trace> [--write <c>:<n> | --write s<k>:<n>] [--html <file>], or --check <trace>...')
    console.log('with --real, <trace> is a real run\'s folder from io\'s example trace, and --write also takes <server>/<life>/<link>:<n>')
    console.log('--check holds each client write the history shows done to the trace\'s own count; own writes are held to the runner\'s count only in the test')
    return 2
  }
  const tr = read(folder)
  const lines = text(tr, follow(tr, pick(tr, which)))
  for (const l of lines) console.log(l)
  if (html !== null) writeFileSync(html, page(lines))
  return 0
}

if (process.argv[1] !== undefined && path.resolve(process.argv[1]) === path.resolve(ROOT, 'world', 'view.ts')) {
  process.exitCode = main(process.argv.slice(2))
}

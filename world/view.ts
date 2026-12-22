// The viewer and TEST-08's check (spec/RECORDER.md 2.10, as built at R7): one write followed
// through a kept trace, hop by hop, each hop found by an identity and never by time.
//
// It reads a trace folder (its tapes, journals, run.txt and the seed's history) and replays each
// server life once through the WASM build: `full_replay_views` gives, for each of its kernel
// threads, the frames Node handed out, the batches it proposed and the hand-offs it made, the
// effects no trace stores, and for the life what each line call gave the main thread. The hops: the
// call (the client's `invoke` line, or the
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
// A life may have run several kernel threads, each with a tape of its own (spec/SHELL.md 2.15, "As
// built at HT6: the picks"). A place is then a server, a life, a thread and an input: two inputs are
// put in order by their numbers only on one thread's tape, and across tapes by their times. An
// ask of a frame that several threads took in part is read where the thread's list names it, and
// what crossed from one thread to another is held to have gone out and come in (`Trace.threads`).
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
import { readText } from '../client/src/codec/text.ts'
import { type Parts, readVersionText } from '../client/src/codec/version.ts'
import { type SeedTrace, events, layout, panicText, readTrace } from './tape.ts'
import { CONFIG, ROOT, type RunInfo, START_MS, Sim, loadModule, modulePath } from './wasm.ts'

/** The tape's kinds the viewer reads (SHAPES 11.10). */
const FRAME = 1, TICK = 3, HAND_IN = 8, LINK_UP = 9, LINK_DOWN = 10, TAKE = 11, DIGEST = 17, HAND = 23, PART = 25
/** The inputs between two digests of a real tape (`io::server::DIGEST_EVERY`). */
const DIGEST_EVERY = 1024n
/** A take's items (SHAPES 10.3): committed batches, answers. */
const BATCHES = 1, ANSWERS = 9
/**
 * A sent view's records (`sim::replay::replay_sent`). Under `Inside` (spec/SHELL.md 5.1, as built at
 * H4c) no tape holds a Raft fact: the replay gives what the copies did instead, each its fact's
 * name: a leader's own entry (`Appended`), a commit index risen, an entry with a batch applied.
 */
const SENT_FRAME = 1, SENT_BATCH = 2, SENT_APPENDED = 3, SENT_COMMITTED = 4, SENT_APPLY = 5
/** Since HT6, a hand-off the thread made, and where it goes: `io` (0), a group's thread (1), every thread but a resource's two (2). */
const SENT_HAND = 6, TO_GROUP = 1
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

/** Where something is on a server's tapes: its server, life, kernel thread, input (from 1), event (from 0) and world time. */
export interface At { readonly s: number, readonly l: number, readonly k: number, readonly n: number, readonly e: number, readonly t: number }

/**
 * A copy of an ask arriving: on a client's link, a member's link (a forward), or a hand-in (an own
 * ask, its link local). `makes` is how many records it makes when it is done: one for a write, one
 * an item for a batch, and null where the rows say (a merge, a room write; spec/SURFACE.md 5.9).
 */
export interface Arrival extends At { readonly link: number, readonly via: 'client' | 'member' | 'hand-in', readonly ask: number, readonly copy: number, id: string, resource: string, readonly name: string | null, readonly key: string, readonly mark: boolean, readonly makes: number | null }

/** An answer handed out: an `ANSWER` frame on a link, or a kind 9 item to a local link. */
export interface Answered extends At { readonly link: number, readonly ask: number, readonly code: number, readonly version: Parts | null }

/** A batch proposed (sealed), or applied, with its bytes as a key and its term. */
export interface Batch extends At { readonly group: string, readonly key: string, readonly term: number, readonly index: number }

/** A Raft fact naming an index of a group. */
export interface Fact extends At { readonly group: string, readonly index: number }

/**
 * A write's records in one batch: the sequence of each (`seqs`), and its position, its last one's,
 * which its answer names; but for a last one that is a remove of nothing (`nothing`), whose answer
 * names the row's version as it stood (`judged-writes.4`). `twice` is the first row or field two of
 * its records name, null for none; `rows` the rows they name, by name (`rowName`), and `part` their
 * partition, null for a bare mark.
 */
export interface Placed { readonly group: string, readonly index: number, readonly slot: number, readonly epoch: number, readonly seq: number, readonly seqs: readonly number[], readonly nothing: boolean, readonly twice: string | null, readonly rows: readonly string[], readonly part: string | null, readonly key: string, readonly resource: string }

/** A `DELTA` record sent on a link to a sub; or a picture so sent, at its last part and its place on one slot. */
export interface Carried extends At { readonly link: number, readonly sub: number, readonly slot: number, readonly epoch: number, readonly seq: number, readonly resource: string }

/** A picture whole, from its first part to its last, where it stands (RECORDER 2.10, "A picture holds a write by its place"): its place by slot, and its rows' versions by name. */
interface Picture extends At { readonly link: number, readonly sub: number, readonly resource: string, readonly of: Subscription | undefined, readonly place: ReadonlyMap<number, Parts>, readonly rows: ReadonlyMap<string, Parts> }

/** A `SUB` that arrived on a client's link; `part` is a partition's own step, by name, null for the whole. */
export interface Subscription extends At { readonly link: number, readonly sub: number, readonly resource: string, readonly selector: number, readonly group: number, readonly slot: number | null, readonly part: string | null }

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

/** One kernel thread of a life: its number and its tape. */
export interface ThreadIn { readonly k: number, readonly tape: Uint8Array }

/**
 * A life's views: each thread's sent view, in the threads' order, or why it has none; the life's
 * line view, or why; and `end`, why the line view stops before the front's tape does (a hard kill
 * lost a tape's end; spec/SHELL.md 2.15, "As built at HT6: the picks", 4), or null.
 */
export interface Views { readonly sent: readonly (Uint8Array | string)[], readonly lines: Uint8Array | string, readonly end: string | null }

/**
 * One server life as the viewer reads it: its number (a world life's from 1, a real life's its
 * epoch), its threads, whether groups of several resources share them (spec/SHARED.md), and its views.
 */
export interface LifeIn { readonly l: number, readonly threads: readonly ThreadIn[], readonly shared: boolean, readonly views: () => Views }

/**
 * What a trace is read from: a world's kept trace, replayed by the WASM build (`run` and its
 * history), or a real run's folder from `io`'s example `trace` (spec/SHELL.md 2.9, "TEST-08's
 * viewer on real dirs"), whose views were replayed native.
 */
export interface Source { readonly run: RunInfo | null, readonly history: string | undefined, readonly servers: readonly (readonly LifeIn[])[] }

/** `APPEND` (SHAPES 7.4), its bytes before its entries' count (the common four and three more fields), and its flag of a context after them. */
const APPEND = 0x12, APPEND_FIELDS = 66, APPEND_CONTEXT = 1 << 4

/** A message of a frame received: whether the thread takes it, and its place in the frame. */
export interface Taken extends Message { readonly mine: boolean, readonly place: number }

/**
 * A frame's messages, read strictly by the client's reader; a member link's frame that holds Node's
 * own Raft verbs (under `Inside`, spec/SHELL.md 5.1, as built at H4c), which the client's reader
 * does not read, gives its other messages, each walked by its head. A frame in its pointer form
 * (`pointed`: R12, kind 1's form since H4c) has each `APPEND`'s batches left out, so an `APPEND` is
 * walked by its entries, each a term and a type, and its context if it has one, since its length
 * counts the batches. A frame taken in part (`list`: kind 25, spec/SHELL.md 2.15) gives every
 * message, each marked with whether the thread takes it; its pointer form left out the batches of
 * the `APPEND`s on its list alone.
 */
export const messagesOf = (frame: Uint8Array, pointed = false, list: ReadonlySet<number> | null = null): Taken[] => {
  const v = new DataView(frame.buffer, frame.byteOffset, frame.length)
  const out: Taken[] = []
  let raft = pointed || list !== null
  for (let at = HEAD, place = 0; at + MESSAGE_HEAD <= frame.length; place++) {
    const verb = frame[at] as number, flags = frame[at + 1] as number, len = v.getUint32(at + 2, true)
    const mine = list === null || list.has(place)
    if (pointed && mine && verb === APPEND) {
      const r = new Reader(frame, at + MESSAGE_HEAD + APPEND_FIELDS)
      for (let k = r.varint(); k > 0; k--) r.take(9)
      if ((flags & APPEND_CONTEXT) !== 0) r.take(r.varint())
      at = r.at
      continue
    }
    if (verb >= VOTE && verb <= REPAIRED) raft = true
    else out.push({ verb, flags, body: frame.subarray(at + MESSAGE_HEAD, at + MESSAGE_HEAD + len), mine, place })
    at += MESSAGE_HEAD + len
  }
  // A frame of no Raft verb, taken whole, is read strictly too: a bad one throws.
  if (!raft) readFrame(frame)
  return out
}

/**
 * A frame event's body (SHAPES 10.4): its link and its frame. Kind 1, a frame taken whole; in its
 * pointer form (the link's bit 31 set, since H4c), the link with the bit clear, and the frame after
 * the list of rows, its batches left out. Kind 25 (`part`), a frame taken in part: the list of its
 * messages' places comes after the link, before the list of rows.
 */
const frameEvent = (body: Uint8Array, part: boolean): { link: number, frame: Uint8Array, pointed: boolean, list: ReadonlySet<number> | null } => {
  const r = new Reader(body)
  const at = r.u32()
  const pointed = at >= LOCAL
  let list: Set<number> | null = null
  if (part) {
    list = new Set()
    for (let k = r.varint(); k > 0; k--) list.add(r.varint())
  }
  if (pointed) {
    const count = r.varint()
    r.take(8)
    for (let k = 1; k < count; k++) r.varint()
  }
  return { link: pointed ? at - LOCAL : at, frame: body.subarray(r.at), pointed, list }
}

export const hex = (b: Uint8Array): string => Buffer.from(b.buffer, b.byteOffset, b.length).toString('hex')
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

/** A record's write id and slot, for a change, a write done that changed nothing (its one record) or a mark of resource `resource`; null for any other. */
const recordId = (resource: string, r: LogRecord): { id: string, slot: number } | null => {
  const b = r.body
  if (b.kind === 'outcome' && b.outcome.kind === 'nothing') {
    const slot = slotOfStep(b.rows[0] as string | number)
    return { id: idOf(resource, b.numbers.stream, slot, b.numbers.number), slot }
  }
  if (b.kind === 'change') {
    const slot = slotOfStep(b.change.rows[0] as string | number)
    return { id: idOf(resource, b.numbers.stream, slot, b.numbers.number), slot }
  }
  if (b.kind === 'mark') return { id: idOf(resource, b.numbers.stream, b.slot, b.numbers.number), slot: b.slot }
  return null
}

/** A change record of a batch, as it leaves its row: a whole set, a whole remove, or a field's change. */
interface Change { readonly row: string, readonly seq: number, readonly does: 'set' | 'remove' | 'field' }

/** A batch as the trace keeps it: its bytes as a key, its resource and term, its writes, each its id, slot and its records' sequences, the last apart, and its change records in order. */
interface Read { readonly key: string, readonly resource: string, readonly term: number, readonly writes: readonly { id: string, slot: number, seq: number, seqs: readonly number[], nothing: boolean, twice: string | null, rows: readonly string[], part: string | null }[], readonly changes: readonly Change[] }

/** A row's name: its key's steps, each as JSON writes it, so the number 1 and the text "1" are two rows. */
const rowName = (steps: readonly (string | number)[]): string => steps.map((x) => JSON.stringify(x)).join('.')

/** The row a change or an outcome record names; none for a mark. */
const rowOf = (r: LogRecord): readonly (string | number)[] => (r.body.kind === 'change' ? r.body.change.rows : r.body.kind === 'outcome' ? r.body.rows : [])

/** The row and field a change or an outcome record names, in words. */
const named = (r: LogRecord): string => rowName(r.body.kind === 'change' ? [...r.body.change.rows, ...r.body.change.path] : rowOf(r))

/** Bytes in base64, with no copy of them made first. */
const base64 = (b: Uint8Array): string => Buffer.from(b.buffer, b.byteOffset, b.length).toString('base64')

export const ZERO = '0'.repeat(32)

/**
 * Hop 7's join: an answer is to a copy when it went out in the copy's server life, on its link,
 * to its ask number (RECORDER 5.3, RP10: never by the ask number alone). A link's ask numbers are
 * its own on every kernel thread of the life, so the key names no thread.
 */
const joinKey = (x: { readonly s: number, readonly l: number, readonly link: number, readonly ask: number }): string => `${x.s}/${x.l}/${x.link}/${x.ask}`
export const joins = (a: Answered, c: Arrival): boolean => joinKey(a) === joinKey(c)

/** A place's server, life and, when it is not thread 0, kernel thread, in words. */
export const whereOf = (a: { readonly s: number, readonly l: number, readonly k: number }): string => `server ${a.s} life ${a.l}${a.k === 0 ? '' : ` thread ${a.k}`}`

/** A sub on a link of one thread: `<server>/<life>/<thread>/<link>/<sub>`. */
const subKey = (a: { readonly s: number, readonly l: number, readonly k: number }, link: number, sub: number): string => `${a.s}/${a.l}/${a.k}/${link}/${sub}`

/** The hand-offs a thread takes from another (tape kind 23): 1, 2, 5, 6, 8, and 7 when it says applied. `io` makes the rest itself: 3, 4, 7 with never applied, and 9 to 12. */
const fromThread = (body: Uint8Array): boolean => {
  const form = body[0] ?? 0
  return form === 1 || form === 2 || form === 5 || form === 6 || form === 8 || (form === 7 && body[body.length - 1] === 1)
}

/** The most milliseconds a hand-off is on its way: a world's, up to 3 ticks (`full_threads.rs`, `carry`); a real one is on its receiver's queue at once. */
const CARRIED = 3

/** One input of a thread: its event, its time, and the time of the first Tick at or after it (its bound; `upper`). */
interface Input { readonly e: number, readonly t: number, u: number }

/** What one server life's threads handed each other, and its link's frames taken in part, until they are paired (`Trace.threads`). */
interface LifeOf {
  readonly s: number
  readonly l: number
  readonly threads: readonly number[]
  readonly shared: boolean
  /** The threads whose tapes lost their ends to a hard kill (`cutEnds`); a world's lose none. */
  readonly lost: ReadonlySet<number>
  /** The thread each group's open went to (form 10), by `<resource number>/<group>`. */
  readonly route: Map<string, number>
  /** The same by the resource's name, `<name>/<group>`, and the numbers its opens had and those closed. */
  readonly named: Map<string, number>
  readonly numbers: Map<string, number[]>
  readonly closed: Set<number>
  /** The highest number of the asks each thread took of a link and a peer's thread (`askKey`), and the lowest of a resource's among them, by its name or id. */
  readonly highest: Map<string, number>
  readonly lowest: Map<string, number>
  /** Each link whose end a thread took, by `<thread>/<link>`. */
  readonly downs: Set<string>
  /** Each thread's Ticks, in order, and the input of the first group it was given (form 10). */
  readonly ticks: Map<number, At[]>
  readonly first: Map<number, At>
  readonly sent: { at: At, to: number, resource: number, group: number, body: Uint8Array }[]
  readonly took: { at: At, body: Uint8Array }[]
  /** Each frame with an ask that a thread took in part, by what makes it that frame: the asks of its places, and the places on each thread's lists. */
  readonly parts: Map<string, { link: number, asks: Map<number, Ask>, took: Map<number, Set<number>[]> }>
}

/** What `Trace.threads` found: the first thing red, or null, and what it paired. */
export interface Threads { readonly red: string | null, readonly hands: number, readonly parts: number }

/** All a trace holds, read once: the inputs from the tapes, the effects from the replays. */
export class Trace {
  readonly folder: string
  /** A world's run; null for a real run's folder. */
  readonly run: RunInfo | null
  /** A real run's: followed from the ask's arrival to the `DELTA` leaving (RECORDER 2.10). */
  readonly real: boolean
  readonly servers: number
  /** Whether some life ran several kernel threads. */
  readonly several: boolean
  readonly lines: Line[] | null
  readonly arrivals = new Map<string, Arrival[]>()
  /** Own writes, by server, in their lives' order and then their ask numbers', each once by its first copy. */
  readonly own: Arrival[][] = []
  readonly seals = new Map<string, Batch[]>()
  readonly applies = new Map<string, Batch[]>()
  readonly appended: Fact[] = []
  readonly commits: Fact[] = []
  readonly placed = new Map<string, Placed[]>()
  readonly answers: Answered[] = []
  readonly carried = new Map<string, Carried[]>()
  /** Each `SUB` that arrived on a client's link, by its thread, its link and its sub number, in the tape's order (`subKey`). */
  readonly subs = new Map<string, Subscription[]>()
  /** Each `DELTA` and picture part sent, by the sub it names, to find its `SUB` again. */
  readonly heard: { at: At, link: number, sub: number, verb: 'DELTA' | 'SNAP' }[] = []
  /** Each link's client streams, by `<server>/<life>/<link>`, in the order read. */
  readonly sessions = new Map<string, Set<string>>()
  /** Each server's takes by the batches they held: a batch's first (kind 1 items). */
  readonly takes: Map<string, At>[] = []
  /** Each resource's name by its id, and its id by its name: from asks that carry both, and hints' answers. */
  readonly names = new Map<string, string>()
  readonly ids = new Map<string, string>()
  /** Each ask that carried a resource's name, by `<server>/<life>/<link>/<ask>`, for its answer's id. */
  readonly #named = new Map<string, string>()
  /** Why a thread or a life gave no effects: a replay that differs or faults. */
  readonly gaps: string[] = []
  /** Each life whose line view stops before the front's tape does, and why (spec/SHELL.md 2.15, "As built at HT6: the picks", 4). */
  readonly ends: string[] = []
  /** Each thread's inputs, by `<server>/<life>/<thread>`. */
  readonly #inputs = new Map<string, Input[]>()
  /** Each link's role from its `HELLO`, by `<server>/<life>/<link>`. */
  readonly roles = new Map<string, string>()
  /** Each member link's peer, its `HELLO`'s member id (hex), by `<server>/<life>/<link>`. */
  readonly members = new Map<string, string>()
  /** The wall clock's milliseconds that time 0 stands for: the world's start, or a real run's earliest Tick. */
  readonly #base: number
  // The keys a write's hops are found by (spec/SHELL.md 2.15, "As built at HT6: the picks", 12), so
  // no write's path reads the trace again.
  /** The answers to one ask number of one link (`joinKey`). */
  readonly #answersTo = new Map<string, Answered[]>()
  /** The links of a server life that carried an answer to one ask number, by `<server>/<life>/<ask>`. */
  readonly #answered = new Map<string, Set<number>>()
  readonly #appendedAt = new Map<string, Fact[]>()
  /** Each copy's commit facts that raised its commit index, so both their inputs and their indexes rise. */
  readonly #raised = new Map<string, Fact[]>()
  /** Whole pictures, by their sub (`subKey`). */
  readonly #pictures = new Map<string, Picture[]>()
  /** The rows so far of a picture whose last part has not been read, by its sub. */
  readonly #drawing = new Map<string, Map<string, Parts>>()
  /** Each row's committed change records, and how each leaves it: at a sequence, or not there. */
  #rowLog: Map<string, { seq: number, at: number | null }[]> | null = null
  /** Marked own writes, by their server, their source's slot and the sequence they mark (`srchi-marks.9`). */
  readonly #marks = new Map<string, Arrival[]>()
  readonly #batches = new Map<string, Read>()
  readonly #lives: LifeOf[] = []
  #threads: Threads | null = null
  #subsOf: Map<string, Subscription[]> | null = null
  #processes: Map<number, Map<string, Subscription[]>> | null = null

  constructor(folder: string, src: Source) {
    this.folder = folder
    this.run = src.run
    this.real = src.run === null
    this.servers = src.servers.length
    this.several = src.servers.some((lives) => lives.some((x) => x.threads.length > 1))
    this.lines = src.history === undefined ? null : src.history.split('\n').filter((x) => x !== '').map((x) => JSON.parse(x) as Line)
    const read = src.servers.map((lives) => lives.map((x) => ({ x, threads: x.threads.map((t) => ({ k: t.k, evs: events(t.tape) })) })))
    this.#base = this.real ? Math.min(...read.flat().flatMap((x) => x.threads).map((t) => firstTick(t.evs))) : START_MS
    if (!Number.isFinite(this.#base)) this.#base = 0
    const raw: Arrival[] = []
    for (const [s, lives] of read.entries()) {
      this.own[s] = []
      this.takes[s] = new Map()
      const of = lives.map(({ x, threads }): LifeOf => ({
        s, l: x.l,
        threads: threads.map((t) => t.k),
        shared: x.shared,
        lost: this.real ? cutEnds(threads) : new Set(),
        route: new Map(), named: new Map(), numbers: new Map(), closed: new Set(), highest: new Map(), lowest: new Map(), downs: new Set(), ticks: new Map(), first: new Map(), sent: [], took: [], parts: new Map(),
      }))
      this.#lives.push(...of)
      for (const [i, { threads }] of lives.entries()) for (const t of threads) this.#life(of[i] as LifeOf, t.k, t.evs, raw)
      for (const [i, { x }] of lives.entries()) this.#effects(of[i] as LifeOf, x.views())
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
      if (a.via !== 'hand-in') continue
      const [stream, , number] = a.key.split('/') as [string, string, string]
      const from = BigInt(`0x${stream}`)
      if ((from & MARK) !== 0n) push(this.#marks, `${a.s}/${Number(from & 0xfffn)}/${BigInt(number) >> 8n}`, a)
      if (!a.mark && !own.has(a.id)) {
        own.add(a.id)
        this.own[a.s]?.push(a)
      }
    }
    // A life's threads have no one order of inputs, so its own writes come by ask number, which the
    // line gives in the order they were made.
    for (const xs of this.own) xs.sort((a, b) => a.l - b.l || a.link - b.link || a.ask - b.ask)
  }

  /** The time of input `n` of a thread. */
  at(s: number, l: number, k: number, n: number): At { return placeOf(s, l, k, n, this.#inputs.get(`${s}/${l}/${k}`)) }

  /**
   * The latest time a hop can have happened at: in a real run, the time of the first Tick at or
   * after it on its tape (none, no bound), read by its input, since its own time is the last Tick's
   * before it; in a world's, its time: every thread of a server is stepped its Tick in one tick,
   * and what goes to another tape takes a tick or goes after them (spec/SHELL.md 2.9, "TEST-08's
   * viewer on real dirs", pick 5; 2.15, "As built at HT6: the picks", 5).
   */
  upper(a: At): number {
    return this.real ? (this.#inputs.get(`${a.s}/${a.l}/${a.k}`)?.[a.n - 1]?.u ?? a.t) : a.t
  }

  /** One thread's tape: its links, arrivals, subs, own asks and hand-offs taken. */
  #life(of: LifeOf, k: number, evs: ReturnType<typeof events>, raw: Arrival[]): void {
    const { s, l } = of
    const first = evs.find((ev) => ev.kind === TICK)
    let t = first === undefined ? 0 : this.#tick(first.body)
    const inputs: Input[] = []
    this.#inputs.set(`${s}/${l}/${k}`, inputs)
    const roles = new Map<number, string>()
    const ticks: At[] = []
    of.ticks.set(k, ticks)
    for (const [e, ev] of evs.entries()) {
      if (ev.kind === DIGEST) continue
      if (ev.kind === TICK) t = this.#tick(ev.body)
      inputs.push({ e, t, u: ev.kind === TICK || !this.real ? t : Infinity })
      if (ev.kind === TICK) ticks.push({ s, l, k, n: inputs.length, e, t })
      if (ev.kind !== LINK_UP && ev.kind !== LINK_DOWN && ev.kind !== FRAME && ev.kind !== PART && ev.kind !== HAND_IN && ev.kind !== HAND) continue
      const at: At = { s, l, k, n: inputs.length, e, t }
      const r = new Reader(ev.body)
      try {
        if (ev.kind === LINK_UP) {
          const link = r.u32()
          const h = readHello(ev.body.subarray(4))
          roles.set(link, h.role)
          this.roles.set(`${s}/${l}/${link}`, h.role)
          if (h.role === 'member') this.members.set(`${s}/${l}/${link}`, hex(h.member))
        } else if (ev.kind === LINK_DOWN) of.downs.add(`${k}/${r.u32()}`)
        else if (ev.kind === FRAME || ev.kind === PART) {
          const { link, frame, pointed, list } = frameEvent(ev.body, ev.kind === PART)
          const via = roles.get(link) === 'client' ? 'client' : 'member'
          const asks: { place: number, a: Ask, mine: boolean }[] = []
          for (const m of messagesOf(frame, pointed, list)) {
            if (m.verb === ASK) {
              const a = readAsk(m.flags, m.body)
              asks.push({ place: m.place, a, mine: m.mine })
              if (m.mine) {
                this.#ask(at, link, via, a, raw)
                if (this.real) tookAsk(of, k, link, a)
              }
            } else if (m.verb === SUB && m.mine) {
              const sb = readSub(m.body)
              const key = sb.key?.[0]
              push(this.subs, subKey(at, link, sb.sub), { ...at, link, sub: sb.sub, resource: hex(sb.resource), selector: sb.selector, group: sb.group, slot: key === undefined ? null : slotOfStep(key), part: key === undefined ? null : rowName([key]) })
            }
          }
          if (list !== null && asks.length > 0) partOf(of, k, link, frame, asks, list)
        } else if (ev.kind === HAND_IN) {
          while (!r.done()) {
            const link = r.u32()
            const verb = r.u8()
            const flags = r.u8()
            const body = r.take(r.u32())
            if (verb === ASK) this.#ask(at, link + LOCAL, 'hand-in', readAsk(flags, body), raw)
          }
        } else {
          of.took.push({ at, body: ev.body })
          // A group's open (form 10, 1) names the thread its group is on; a close (2) its resource's number.
          if (r.u8() === 10) {
            const opens = r.u8() === 1
            const number = r.varint()
            if (opens) {
              const group = r.u16()
              const name = readText(r)
              if (!of.first.has(k)) of.first.set(k, at)
              of.route.set(`${number}/${group}`, k)
              of.named.set(`${name}/${group}`, k)
              push(of.numbers, name, number)
            } else of.closed.add(number)
          }
        }
      } catch {
        // A frame that does not read, a scripted bad one among them, is passed over (2.10, R7's picks).
      }
    }
    // Each input's bound, its next Tick, read back from the end.
    let next = Infinity
    for (let i = inputs.length - 1; i >= 0; i--) {
      const x = inputs[i] as Input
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
    if (via === 'client') {
      const on = `${at.s}/${at.l}/${link}`
      const streams = this.sessions.get(on)
      if (streams === undefined) this.sessions.set(on, new Set([stream]))
      else streams.add(stream)
    }
    const resource = hex(a.resource)
    const name = a.check?.name ?? null
    if (name !== null && resource !== ZERO) this.names.set(resource, name)
    if (name !== null) this.#named.set(`${at.s}/${at.l}/${link}/${a.ask}`, name)
    if (a.kind !== 'write' || a.item === null) return
    const slot = a.item.kind === 'write' ? slotOfStep(a.item.write.change.rows[0] as string | number) : a.item.slot
    const key = `${stream}/${slot}/${a.numbers.number}`
    const w = a.item.kind === 'write' ? a.item.write : null
    const makes = w?.room === true || w?.op?.kind === 'merge' ? null : 1 + (a.more?.length ?? 0)
    raw.push({ ...at, link, via, ask: a.ask, copy: a.copy, id: '', resource, name, key, mark: a.numbers.mark === true, makes })
  }

  /** A batch read, once whichever copies sealed or applied it. */
  #batch(bytes: Uint8Array): Read {
    const key = base64(bytes)
    const had = this.#batches.get(key)
    if (had !== undefined) return had
    const b = readBatch(bytes)
    const resource = hex(b.head.resource)
    // A client's batch, a merge or a room write is one write of several records, each with its number.
    const writes = new Map<string, { id: string, slot: number, seq: number, seqs: number[], nothing: boolean, twice: string | null, rows: string[], part: string | null, first: LogRecord, names: Set<string> | null }>()
    const changes: Change[] = []
    for (const rec of b.records) {
      const steps = rowOf(rec)
      const row = steps.length === 0 ? null : rowName(steps)
      if (rec.body.kind === 'change' && row !== null) changes.push({ row, seq: rec.seq, does: rec.body.change.path.length > 0 ? 'field' : rec.body.change.type === 'remove' ? 'remove' : 'set' })
      const r = recordId(resource, rec)
      if (r === null) continue
      const w = writes.get(r.id)
      const nothing = rec.body.kind === 'outcome'
      if (w === undefined) writes.set(r.id, { id: r.id, slot: r.slot, seq: rec.seq, seqs: [rec.seq], nothing, twice: null, rows: row === null ? [] : [row], part: row === null ? null : rowName(steps.slice(0, 1)), first: rec, names: null })
      else {
        const name = named(rec)
        w.names ??= new Set([named(w.first)])
        if (w.names.has(name)) w.twice ??= name
        w.names.add(name)
        if (row !== null && !w.rows.includes(row)) w.rows.push(row)
        w.seqs.push(rec.seq)
        w.seq = rec.seq
        w.nothing = nothing
      }
    }
    const read: Read = { key, resource, term: Number(b.head.term), writes: [...writes.values()].map(({ first: _f, names: _n, ...w }) => w), changes }
    this.#batches.set(key, read)
    return read
  }

  #apply(at: At, group: string, index: number, bytes: Uint8Array): void {
    const { key, resource, term, writes } = this.#batch(bytes)
    const gk = `${group}/${index}`
    const known = this.applies.get(gk)?.some((b) => b.key === key) === true
    push(this.applies, gk, { ...at, group, key, term, index })
    if (known) return
    for (const w of writes) push(this.placed, w.id, { group, index, slot: w.slot, epoch: EPOCH, seq: w.seq, seqs: w.seqs, nothing: w.nothing, twice: w.twice, rows: w.rows, part: w.part, key, resource })
  }

  /** One life's effects: each thread's frames, batches and hand-offs, and the life's takes. */
  #effects(of: LifeOf, v: Views): void {
    for (const [i, k] of of.threads.entries()) {
      const sent = v.sent[i] ?? 'no sent view'
      if (typeof sent === 'string') this.gaps.push(`${whereOf({ s: of.s, l: of.l, k })}: ${sent}`)
      else this.#sent(of, k, sent)
    }
    if (typeof v.lines === 'string') this.gaps.push(`server ${of.s} life ${of.l}: ${v.lines}`)
    else this.#lines(of.s, of.l, v.lines)
    if (v.end !== null) this.ends.push(`server ${of.s} life ${of.l}: ${v.end}`)
  }

  #sent(of: LifeOf, k: number, v: Uint8Array): void {
    const { s, l } = of
    const inputs = this.#inputs.get(`${s}/${l}/${k}`)
    const dv = new DataView(v.buffer, v.byteOffset, v.byteLength)
    for (let i = 0; i < v.length;) {
      const kind = v[i] as number
      const at = placeOf(s, l, k, dv.getUint32(i + 1, true), inputs)
      if (kind === SENT_FRAME) {
        const link = dv.getUint32(i + 5, true)
        const len = dv.getUint32(i + 9, true)
        this.#frame(at, link, v.subarray(i + 13, i + 13 + len))
        i += 13 + len
      } else if (kind === SENT_BATCH) {
        const group = `${hex(v.subarray(i + 5, i + 21))}:${dv.getUint16(i + 21, true)}`
        const len = dv.getUint32(i + 23, true)
        const { key, term, writes } = this.#batch(v.subarray(i + 27, i + 27 + len))
        for (const w of writes) push(this.seals, w.id, { ...at, group, key, term, index: 0 })
        i += 27 + len
      } else if (kind === SENT_APPENDED || kind === SENT_COMMITTED || kind === SENT_APPLY) {
        const group = `${hex(v.subarray(i + 5, i + 21))}:${dv.getUint16(i + 21, true)}`
        const index = Number(dv.getBigUint64(i + 23, true))
        i += 31
        if (kind === SENT_APPLY) {
          const len = dv.getUint32(i, true)
          this.#apply(at, group, index, v.subarray(i + 4, i + 4 + len))
          i += 4 + len
          continue
        }
        const f: Fact = { ...at, group, index }
        if (kind === SENT_APPENDED) {
          this.appended.push(f)
          push(this.#appendedAt, `${s}/${l}/${k}/${group}/${index}`, f)
          continue
        }
        this.commits.push(f)
        const on = `${s}/${l}/${k}/${group}`
        const raised = this.#raised.get(on)
        if (raised === undefined) this.#raised.set(on, [f])
        else if ((raised.at(-1) as Fact).index < index) raised.push(f)
      } else if (kind === SENT_HAND) {
        const len = dv.getUint32(i + 16, true)
        of.sent.push({ at, to: v[i + 5] as number, resource: Number(dv.getBigUint64(i + 6, true)), group: dv.getUint16(i + 14, true), body: v.subarray(i + 20, i + 20 + len) })
        i += 20 + len
      } else throw new Error(`view: a sent view's record of kind ${kind}`)
    }
  }

  #answer(a: Answered): void {
    this.answers.push(a)
    push(this.#answersTo, joinKey(a), a)
    const key = `${a.s}/${a.l}/${a.ask}`
    const links = this.#answered.get(key)
    if (links === undefined) this.#answered.set(key, new Set([a.link]))
    else links.add(a.link)
  }

  #frame(at: At, link: number, bytes: Uint8Array): void {
    for (const m of messagesOf(bytes)) {
      if (m.verb === ANSWER) {
        const a = readAnswer(m.flags, m.body)
        this.#answer(answered(at, link, a))
        // A hint's answer gives the id of the resource its ask named (SHAPES 7.5 field 12).
        const name = a.check === null ? undefined : this.#named.get(`${at.s}/${at.l}/${link}/${a.ask}`)
        if (a.check !== null && name !== undefined) this.names.set(hex(a.check.resource), name)
      } else if (m.verb === DELTA) {
        const d = readDelta(m.body)
        this.heard.push({ at, link, sub: d.sub, verb: 'DELTA' })
        const resource = this.subOf(at, link, d.sub)?.resource ?? ZERO
        for (const run of d.runs) {
          for (const rec of run.records) {
            const r = recordId(resource, rec)
            // The epoch is the one the frame's `touched` names for the slot; a slot it does not name has none.
            if (r !== null) push(this.carried, r.id, { ...at, link, sub: d.sub, slot: r.slot, epoch: d.touched.find((x) => x.slot === r.slot)?.at.epoch ?? -1, seq: rec.seq, resource })
          }
        }
      } else if (m.verb === SNAP) {
        const p = readSnap(m.flags, m.body)
        this.heard.push({ at, link, sub: p.sub, verb: 'SNAP' })
        const resource = this.subOf(at, link, p.sub)?.resource ?? ZERO
        const on = subKey(at, link, p.sub)
        // A part with no first part before it is of no picture.
        const rows = p.first ? new Map<string, Parts>() : this.#drawing.get(on)
        if (rows === undefined) continue
        for (const row of p.rows) rows.set(rowName(row.key), row.version)
        if (p.head !== null) rows.set(rowName(p.head.key), p.head.version)
        if (!p.last) this.#drawing.set(on, rows)
        else {
          this.#drawing.delete(on)
          push(this.#pictures, on, { ...at, link, sub: p.sub, resource, of: this.subOf(at, link, p.sub), place: new Map((p.place ?? []).map((x) => [x.slot, x.at])), rows })
        }
      }
    }
  }

  /** The `SUB` a `DELTA` or `SNAP` answers: the last on its link, on its thread, with its sub number, before it. */
  subOf(at: At, link: number, sub: number): Subscription | undefined {
    return this.subs.get(subKey(at, link, sub))?.findLast((sb) => sb.n <= at.n)
  }

  /** A `DELTA` or picture part whose `SUB` is not found: one the viewer would otherwise pass over quietly. */
  orphans(): string[] {
    return this.heard.filter((h) => this.subOf(h.at, h.link, h.sub) === undefined).map((h) => `a ${h.verb} on ${whereOf(h.at)} link ${h.link} to sub ${h.sub} has no SUB before it on that link`)
  }

  #lines(s: number, l: number, v: Uint8Array): void {
    const dv = new DataView(v.buffer, v.byteOffset, v.byteLength)
    for (let i = 0; i < v.length;) {
      const kind = v[i] as number
      const at = this.at(s, l, 0, dv.getUint32(i + 1, true))
      const line = Number(dv.getBigUint64(i + 5, true))
      i += 13
      if (kind !== TAKE && kind !== 13) continue
      const body = v.subarray(i, i + line)
      i += line
      if (kind !== TAKE) continue
      const r = new Reader(body)
      while (!r.done()) {
        const item = r.u8()
        const b = new Reader(r.take(r.u32()))
        if (item === BATCHES) {
          b.varint()
          b.take(18)
          while (!b.done()) {
            const len = new DataView(b.b.buffer, b.b.byteOffset + b.at, 4).getUint32(0, true)
            const key = base64(b.take(len))
            if (this.takes[s]?.has(key) === false) this.takes[s]?.set(key, at)
          }
        } else if (item === ANSWERS) {
          const link = b.u32() + LOCAL
          b.varint()
          b.varint()
          b.u8()
          const flags = b.u8()
          this.#answer(answered(at, link, readAnswer(flags, b.take(b.u32()))))
        }
      }
    }
  }

  /** The answers to one copy of an ask. */
  answersTo(c: Arrival): readonly Answered[] { return this.#answersTo.get(joinKey(c)) ?? [] }

  /** Whether another link of the copy's server life carried an answer to the same ask number (RP10's ground). */
  shared(c: Arrival): boolean {
    const links = this.#answered.get(`${c.s}/${c.l}/${c.ask}`)
    return links !== undefined && links.size > (links.has(c.link) ? 1 : 0)
  }

  /** The leader's own entry of a batch at `index`: the first on its thread at or after its seal, else the first there. */
  appendedOf(seal: Batch): Fact | null {
    const fs = this.#appendedAt.get(`${seal.s}/${seal.l}/${seal.k}/${seal.group}/${seal.index}`) ?? []
    return fs.find((f) => f.n >= seal.n) ?? fs[0] ?? null
  }

  /** The commit that covered an entry a copy applied: the first of its thread to reach the entry's index, no later than the apply. */
  commitOf(a: Batch): Fact | null {
    const fs = this.#raised.get(`${a.s}/${a.l}/${a.k}/${a.group}`) ?? []
    let lo = 0, hi = fs.length
    while (lo < hi) {
      const mid = (lo + hi) >> 1
      if ((fs[mid] as Fact).index < a.index) lo = mid + 1
      else hi = mid
    }
    const f = fs[lo]
    return f !== undefined && f.n <= a.n ? f : null
  }

  /** The first picture sent to `SUB` `sb` that holds the write at `p`: its place names the slot at or past it. */
  pictureOf(sb: Subscription, p: Placed): Picture | undefined {
    return firstBy((this.#pictures.get(subKey(sb, sb.link, sb.sub)) ?? []).filter((c) => {
      // A sub number used again, for this resource or another, is another `SUB`.
      const at = c.of?.n === sb.n ? c.place.get(p.slot) : undefined
      return at !== undefined && atOrPast(at, p)
    }))
  }

  /** How the committed records up to sequence `seq` of its slot leave row `row`: at the sequence of its last change, or null, not there. */
  rowAt(resource: string, row: string, seq: number): number | null {
    if (this.#rowLog === null) {
      this.#rowLog = new Map()
      const all = new Map<string, Change[]>()
      for (const [b] of this.applies.values()) {
        const read = b === undefined ? undefined : this.#batches.get(b.key)
        for (const c of read?.changes ?? []) push(all, `${read?.resource}/${c.row}`, c)
      }
      for (const [k, cs] of all) {
        let at: number | null = null
        // A field's change on a row that is not there makes no row (the kernel's fold).
        this.#rowLog.set(k, cs.sort((x, y) => x.seq - y.seq).map((c) => ({ seq: c.seq, at: at = c.does === 'set' || (c.does === 'field' && at !== null) ? c.seq : null })))
      }
    }
    const log = this.#rowLog.get(`${resource}/${row}`) ?? []
    let lo = 0, hi = log.length
    while (lo < hi) {
      const mid = (lo + hi) >> 1
      if ((log[mid] as { seq: number }).seq <= seq) lo = mid + 1
      else hi = mid
    }
    return log[lo - 1]?.at ?? null
  }

  /** A deriver's marked writes on server `s` for the record at `p` (`srchi-marks.9`): its source's slot, and its sequence in the number. */
  marksOf(s: number, p: Placed): readonly Arrival[] { return this.#marks.get(`${s}/${p.slot}/${p.seq}`) ?? [] }

  /** Every `SUB` of a resource, in the order read. */
  subsOf(resource: string): readonly Subscription[] {
    if (this.#subsOf === null) {
      this.#subsOf = new Map()
      for (const subs of this.subs.values()) for (const sb of subs) push(this.#subsOf, sb.resource, sb)
    }
    return this.#subsOf.get(resource) ?? []
  }

  /** Each client process of the history, with its `SUB`s in state mode by resource: a link's process is the one whose stream the link carried. */
  processes(): ReadonlyMap<number, ReadonlyMap<string, readonly Subscription[]>> {
    if (this.#processes !== null) return this.#processes
    const of = new Map<string, number>()
    for (const x of this.lines ?? []) if (x.type === 'invoke' && typeof x.stream === 'string') of.set(x.stream, x.process)
    const out = new Map<number, Map<string, Subscription[]>>()
    for (const p of of.values()) if (!out.has(p)) out.set(p, new Map())
    const link = new Map<string, number>()
    for (const [on, streams] of this.sessions) {
      const known = [...streams].find((x) => of.has(x))
      if (known !== undefined) link.set(on, of.get(known) as number)
    }
    for (const subs of this.subs.values()) {
      for (const sb of subs) {
        const p = link.get(`${sb.s}/${sb.l}/${sb.link}`)
        if (p !== undefined && sb.selector !== 3) push(out.get(p) as Map<string, Subscription[]>, sb.resource, sb)
      }
    }
    this.#processes = out
    return out
  }

  /**
   * What several kernel threads of a life had between them (spec/SHELL.md 2.15, "As built at HT6:
   * the picks", 6 and 7). Each ask of a client's or a member's frame taken in part is on exactly one
   * thread's list. Each hand-off a thread took from another is one that thread sent: the n-th of a
   * form and body at a thread with the n-th of them sent to it; and none sent to a group's thread
   * was passed over, never taken with a later one of the same sender's taken there. A tape's end
   * lost to a hard kill may hold the other side: such an ask, or a hand-off with no sender, passes
   * only when a thread it can have been on lost its tape's end, and nothing later of the same order
   * is on that tape (`#pastEnd`, `senders`).
   */
  threads(): Threads {
    if (this.#threads !== null) return this.#threads
    let red: string | null = null, hands = 0, parts = 0
    const found = (what: string): void => { red ??= what }
    for (const of of this.#lives) {
      const where = (k: number): string => whereOf({ s: of.s, l: of.l, k })
      for (const { link, asks, took } of of.parts.values()) {
        for (let n = 0; n < Math.max(...[...took.values()].map((x) => x.length)); n++) {
          parts++
          for (const [place, a] of asks) {
            const { ask } = a
            const on = [...took].filter(([, lists]) => lists[n]?.has(place) === true).map(([k]) => k)
            if (on.length === 0) {
              const past = this.#pastEnd(of, link, a, (k) => took.get(k)?.[n] !== undefined)
              const why = this.real && past.length > 0 ? `; ${where(past[0] as number)}'s tape holds nothing of the link after it: a clean stop whose wait ran out can leave the thread's part unread` : ''
              if (!past.some((k) => of.lost.has(k))) found(`a frame taken in part: ask ${ask} on link ${link} of server ${of.s} life ${of.l} is on no thread's list${why}`)
            }
            if (on.length > 1) found(`a frame taken in part: ask ${ask} on link ${link} of server ${of.s} life ${of.l} is on the lists of threads ${on.join(' and ')}`)
          }
        }
      }
      // Each send at each thread it goes to, by its bytes; and each sender's to a group's thread, in order.
      const to = new Map<string, { from: number, i: number, lane: string }[]>()
      const lanes = new Map<string, { at: At, form: number, all: boolean, taken: boolean }[]>()
      const give = (x: LifeOf['sent'][number], k: number, all: boolean): void => {
        const lane = `${x.at.k}/${k}`
        push(lanes, lane, { at: x.at, form: x.body[0] ?? 0, all, taken: false })
        push(to, handKey(k, x.body), { from: x.at.k, i: (lanes.get(lane)?.length ?? 1) - 1, lane })
      }
      for (const x of of.sent) {
        const group = of.route.get(`${x.resource}/${x.group}`)
        if (x.to === TO_GROUP) {
          if (group !== undefined) give(x, group, false)
        } else if (x.to > TO_GROUP) {
          // A lapse's: to each thread but `#sessions`' two; on threads that hold other resources'
          // groups too, to each but the sender (spec/SHARED.md pick 8).
          const but = of.shared ? [x.at.k] : [0, 1].map((g) => of.route.get(`${x.resource}/${g}`))
          for (const k of of.threads) if (!but.includes(k)) give(x, k, true)
        }
      }
      const count = new Map<string, number>()
      // Each taken with no sender on the tapes; and each thread's last taken from each other, by its input.
      const unsent: { at: At, body: Uint8Array }[] = []
      const last = new Map<string, number>()
      for (const { at, body } of of.took) {
        if (!fromThread(body)) continue
        const key = handKey(at.k, body)
        const n = count.get(key) ?? 0
        count.set(key, n + 1)
        const x = to.get(key)?.[n]
        if (x === undefined) {
          unsent.push({ at, body })
          continue
        }
        hands++
        last.set(`${at.k}/${x.from}`, at.n)
        ;((lanes.get(x.lane) as NonNullable<ReturnType<typeof lanes.get>>)[x.i] as { taken: boolean }).taken = true
      }
      for (const { at, body } of unsent) {
        const lost = senders(of, body).some((k) => k !== at.k && of.lost.has(k) && (last.get(`${at.k}/${k}`) ?? 0) < at.n)
        if (!lost) found(`a hand-off of form ${body[0]}: ${where(at.k)} took it at input ${at.n}, and no thread sent it`)
      }
      for (const [lane, sent] of lanes) {
        const [from, k] = lane.split('/').map(Number) as [number, number]
        const first = sent.findIndex((x) => x.taken)
        const last = sent.findLastIndex((x) => x.taken)
        // One to every thread goes to those the sender knows: a thread it handed something to before, or one it has had two Ticks to hear of since.
        const owed = sent.filter((x, i) => !x.taken && (!x.all || (first >= 0 && i > first) || this.#knew(of, from, k, x.at)))
        const passed = owed.find((x) => sent.indexOf(x) < last)
        if (passed !== undefined) found(`a hand-off of form ${passed.form}: ${where(passed.at.k)} sent it to thread ${k} at input ${passed.at.n}, which never took it and took a later one`)
        const left = owed.find((x) => this.#past(of, k, this.#next(of, x.at) + CARRIED))
        if (left !== undefined) found(`a hand-off of form ${left.form}: ${where(left.at.k)} sent it to thread ${k} at input ${left.at.n}, which never took it and stepped on`)
      }
    }
    this.#threads = { red, hands, parts }
    return this.#threads
  }

  /**
   * Whether a thread's tape goes on past what it was handed by time `t`: a thread takes all it was
   * handed before a pass in that pass, and its Tick ends one, so by its second Tick after.
   */
  #past(of: LifeOf, k: number, t: number, n = Infinity): boolean {
    const ticks = of.ticks.get(k) ?? []
    let lo = 0, hi = ticks.length
    while (lo < hi) {
      const mid = (lo + hi) >> 1
      if ((ticks[mid] as At).t <= t) lo = mid + 1
      else hi = mid
    }
    const second = ticks[lo + 1]
    return second !== undefined && second.n < n
  }

  /** The time by which what a step handed on was given: its thread's next Tick after it; none, no bound. */
  #next(of: LifeOf, at: At): number {
    const ticks = of.ticks.get(at.k) ?? []
    let lo = 0, hi = ticks.length
    while (lo < hi) {
      const mid = (lo + hi) >> 1
      if ((ticks[mid] as At).n <= at.n) lo = mid + 1
      else hi = mid
    }
    return ticks[lo]?.t ?? Infinity
  }

  /**
   * Whether thread `from` knew thread `k` when it sent at `at`: `io` tells a life's threads of a
   * new one before it gives the new one its first group. The front holds none.
   */
  #knew(of: LifeOf, from: number, k: number, at: At): boolean {
    const first = of.first.get(k)
    return first !== undefined && this.#past(of, from, this.#next(of, first), at.n)
  }

  /**
   * The threads a link's ask that is on no thread's list can have been on whose tapes hold nothing
   * of the link after it: the ask is past their ends, or was dropped. Its threads are its group's
   * (form 10 names it), and the front, which takes an ask for a resource not open: not once an ask with a
   * lower number for the same open was on the group's thread. A link's ask numbers rise, for each of
   * a member's threads, and each thread takes a link's frames in order and its end last, so a tape
   * with a higher one, with its own part of the same frame (`holds`) or with the link's down is past it.
   */
  #pastEnd(of: LifeOf, link: number, a: Ask, holds: (k: number) => boolean): number[] {
    const name = a.check?.name ?? this.names.get(hex(a.resource))
    const mine = name === undefined ? undefined : of.named.get(`${name}/${groupOf(a)}`)
    const ends = (k: number): boolean => !holds(k) && !of.downs.has(`${k}/${link}`) && (of.highest.get(askKey(k, link, a.ask)) ?? -1) < a.ask
    if (name === undefined || mine === undefined) return of.threads.filter(ends)
    const before = [name, hex(a.resource)].some((x) => (of.lowest.get(`${askKey(mine, link, a.ask)}/${x}`) ?? Infinity) < a.ask)
    const open = before && (of.numbers.get(name) ?? []).every((n) => !of.closed.has(n))
    return (open || mine === 0 ? [mine] : [mine, 0]).filter(ends)
  }

  /** Whether the tape of a server life's thread lost its end to a hard kill. */
  lostEnd(a: { readonly s: number, readonly l: number, readonly k: number }): boolean {
    return this.#lives.some((of) => of.s === a.s && of.l === a.l && of.lost.has(a.k))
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
    // A real run's client writes: each by the link its first copy came on, in its order there, which
    // is its ask number's: a link's ask numbers rise, whichever threads took them.
    if (this.real) {
      const first = new Map<string, Arrival>()
      for (const xs of this.arrivals.values()) {
        // Its first copy: the lowest copy number, then the earliest.
        const a = xs.filter((x) => x.via === 'client').sort((x, y) => x.copy - y.copy || x.t - y.t || x.s - y.s || x.l - y.l || x.k - y.k || x.n - y.n)[0]
        if (a !== undefined) first.set(a.id, a)
      }
      const count = new Map<string, number>()
      for (const a of [...first.values()].sort((x, y) => x.s - y.s || x.l - y.l || x.link - y.link || x.ask - y.ask)) {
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

/** Input `n` of a thread as a place, its event and time read from the thread's inputs. */
const placeOf = (s: number, l: number, k: number, n: number, inputs: readonly Input[] | undefined): At => {
  const x = inputs?.[n - 1]
  return { s, l, k, n, e: x?.e ?? -1, t: x?.t ?? -1 }
}

/** A hand-off at the thread it goes to: the thread and the hand-off's bytes. */
const handKey = (k: number, body: Uint8Array): string => `${k}|${Buffer.from(body.buffer, body.byteOffset, body.length).toString('latin1')}`

/**
 * One thread's part of a frame with asks, kept with the other threads' parts of it. They are one
 * frame when the head (its length and checksum among it) and the asks are the same: a pointer form
 * leaves out other batches on each thread, so the rest may differ. A `SUB` inside it whose number
 * another thread holds cuts the frame there (form 9 goes first), so one thread may take it in
 * two parts, the second's places all past the first's; a frame sent again starts at its own first.
 */
const partOf = (of: LifeOf, k: number, link: number, frame: Uint8Array, asks: readonly { place: number, a: Ask }[], list: ReadonlySet<number>): void => {
  const key = `${link}|${hex(frame.subarray(0, HEAD))}|${asks.map((x) => x.a.ask).join()}`
  let p = of.parts.get(key)
  if (p === undefined) of.parts.set(key, p = { link, asks: new Map(asks.map((x) => [x.place, x.a])), took: new Map() })
  const last = p.took.get(k)?.at(-1)
  if (last !== undefined && last.size > 0 && list.size > 0 && Math.min(...list) > Math.max(...last)) for (const x of list) last.add(x)
  else push(p.took, k, new Set(list))
}

/** One order of ask numbers a thread sees: a link's, for each thread of the peer its numbers carry in their high bits (spec/SHELL.md 2.15 item 10; a client's carry 0). */
const askKey = (k: number, link: number, ask: number): string => `${k}/${link}/${Math.floor(ask / 2 ** 40)}`

/** An ask on its thread's list, kept for `#pastEnd`. */
const tookAsk = (of: LifeOf, k: number, link: number, a: Ask): void => {
  const key = askKey(k, link, a.ask)
  if ((of.highest.get(key) ?? -1) < a.ask) of.highest.set(key, a.ask)
  const low = `${key}/${a.check?.name ?? hex(a.resource)}`
  if ((of.lowest.get(low) ?? Infinity) > a.ask) of.lowest.set(low, a.ask)
}

/** The group whose thread an ask goes to, as the router sends it: its slot's, and a resource's first with none (a hint, a root call). */
const groupOf = (a: Ask): number => {
  const step = a.item?.kind === 'write' ? a.item.write.change.rows[0] : a.kind === 'call' ? a.rows[0] : undefined
  const slot = a.item?.kind === 'mark' ? a.item.slot : step === undefined ? 0 : slotOfStep(step as string | number)
  return slot >= SPLIT ? 1 : 0
}

/**
 * The threads that can have sent a hand-off (spec/SHELL.md 2.15 item 3): a leader known (form 1),
 * the group's it names; a half of an open or of a fresh point (5, 6), group 1's; kind 10 gone (8),
 * group 0's; a lapse's (2, 7), either of `#sessions`' two. A group whose open is on no tape names
 * no thread, and then any can.
 */
const senders = (of: LifeOf, body: Uint8Array): readonly number[] => {
  const r = new Reader(body)
  const form = r.u8()
  const number = r.varint()
  // Form 1 names its group by the resource's id and its number.
  if (form === 1) r.take(16)
  const groups = form === 1 ? [r.u16()] : form === 5 || form === 6 ? [1] : form === 8 ? [0] : [0, 1]
  const on = groups.map((g) => of.route.get(`${number}/${g}`))
  return on.includes(undefined) ? of.threads : on as number[]
}

/**
 * The threads of a real life whose tapes lost their ends. A clean stop ends each tape with a digest
 * (RECORDER 2.4), so a tape without one lost its end. A kill cuts every tape, and one may end by
 * chance behind a digest its steps put at their fixed spacing: beside a tape cut so, it lost its
 * end too. The spacing is one for the life, the count of the first of a tape's several digests, and
 * the shell's where no tape holds two; a digest off it is the clean stop's own.
 */
const cutEnds = (threads: readonly { readonly k: number, readonly evs: ReturnType<typeof events> }[]): Set<number> => {
  const steps = (body: Uint8Array): bigint => new DataView(body.buffer, body.byteOffset, 8).getBigUint64(0, true)
  const cut = threads.filter((t) => t.evs.at(-1)?.kind !== DIGEST)
  if (cut.length === 0) return new Set()
  const digests = threads.map((t) => t.evs.filter((ev) => ev.kind === DIGEST).map((ev) => steps(ev.body)))
  const every = digests.find((d) => d.length > 1)?.[0] ?? DIGEST_EVERY
  const spaced = threads.filter((t, i) => t.evs.at(-1)?.kind === DIGEST && (digests[i]?.at(-1) as bigint) % every === 0n)
  return new Set([...cut, ...spaced].map((t) => t.k))
}

/** A Tick's wall clock in milliseconds (SHAPES 10.4: the steady clock's nanoseconds, then this). */
const tickMs = (body: Uint8Array): number => Number(new DataView(body.buffer, body.byteOffset + 8, 8).getBigUint64(0, true))

/** A tape's first Tick's wall clock in milliseconds; none, Infinity. */
const firstTick = (evs: ReturnType<typeof events>): number => {
  const t = evs.find((ev) => ev.kind === TICK)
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
  readonly second: { who: string, why: string | null, sub: Subscription | null, hit: Carried | null, picture: boolean, wrong: string | null, callback: Line | null }[]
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
  const appended = sealed === undefined ? null : tr.appendedOf(sealed)
  const commits: Fact[] = []
  if (p !== undefined) {
    for (const a of applies) {
      if (commits.some((c) => c.s === a.s && c.l === a.l)) continue
      // A commit and its apply come in one input.
      const c = tr.commitOf(a)
      if (c !== null) commits.push(c)
    }
  }
  const answers = latest === null ? [] : [...tr.answersTo(latest)]
  const forwards = arrivals.filter((a) => a.via === 'member').map((a) => ({ a, answers: [...tr.answersTo(a)] }))
  const carried = tr.carried.get(w.id) ?? []
  return { w, arrivals, latest, seals, placed, applies, appended, commits, answers, forwards, carried, second: tr.real ? secondReal(tr, arrivals, p) : second(tr, w, p), deriver: tr.real ? [] : deriver(tr, w, p) }
}

/** Hop 8: each client but the writer, its `SUB` on the slot, the `DELTA` or picture that holds the write, its callback. */
const second = (tr: Trace, w: Write, p: Placed | undefined): Path['second'] => {
  if (tr.lines === null) return []
  const out: Path['second'] = []
  for (const [process, resources] of tr.processes()) {
    if (process === w.process) continue
    const covers = p === undefined ? [] : (resources.get(p.resource) ?? []).filter((sb) => covering(sb, p))
    if (p === undefined || covers.length === 0) {
      out.push({ who: `client ${process}`, why: p === undefined ? 'the write has no record' : 'no SUB of the resource on the slot', sub: null, hit: null, picture: false, wrong: null, callback: null })
      continue
    }
    const found = held(tr, w.id, p, covers)
    const callback = resources.size > 1 ? null : tr.lines.find((x) => x.type === 'commit' && x.process === process && (x.positions ?? []).some((q) => q.slot === p.slot && atOrPast(q, p))) ?? null
    out.push({ who: `client ${process}`, why: resources.size > 1 ? 'its callbacks cannot be told apart: a commit line names no resource' : null, sub: found?.sub ?? covers[0] ?? null, hit: found?.hit ?? null, picture: found?.picture ?? false, wrong: found?.wrong ?? null, callback })
  }
  return out
}

/** What a `SUB` was sent that holds a write: a `DELTA`, or a picture and what it says of the write's rows that the log does not. */
interface Held { readonly sub: Subscription, readonly hit: Carried, readonly picture: boolean, readonly wrong: string | null }

/** What picture `c` holds of the rows the write at `p` named that the committed records up to its place do not say; null when nothing. */
const wrongIn = (tr: Trace, p: Placed, c: Picture): string | null => {
  const place = c.place.get(p.slot) as Parts
  for (const row of p.rows) {
    const [has, log] = [c.rows.get(row), tr.rowAt(p.resource, row, place.seq)]
    if (log === null ? has === undefined : has?.seq === log && has.epoch === EPOCH) continue
    return `one on ${whereOf(c)} link ${c.link}, sub ${c.sub}, at ${p.slot}:${place.seq}, holds ${has === undefined ? `no row ${row}` : `row ${row} at ${has.epoch}.${has.seq}`}, and the log has it ${log === null ? 'removed' : `at ${EPOCH}.${log}`}`
  }
  return null
}

/** Of `SUB`s that cover the record at `p`, the first `DELTA` or picture that holds write `id`. */
const held = (tr: Trace, id: string, p: Placed, covers: readonly Subscription[]): Held | null => {
  let found: Held | null = null
  for (const sb of covers) {
    const on = (c: Carried): boolean => c.s === sb.s && c.l === sb.l && c.k === sb.k && c.link === sb.link && c.sub === sb.sub
    const d = firstBy(tr.carried.get(id)?.filter(on) ?? [])
    const pic = tr.pictureOf(sb, p)
    const hit = d !== undefined && (pic === undefined || d.t <= pic.t)
      ? { hit: d, picture: false, wrong: null }
      : pic !== undefined ? { hit: { s: pic.s, l: pic.l, k: pic.k, n: pic.n, e: pic.e, t: pic.t, link: pic.link, sub: pic.sub, slot: p.slot, ...pic.place.get(p.slot) as Parts, resource: pic.resource }, picture: true, wrong: wrongIn(tr, p, pic) } : null
    if (hit !== null && (found === null || hit.hit.t < found.hit.t)) found = { sub: sb, ...hit }
  }
  return found
}

/** Whether `SUB` `sb` covers the record at `p`: its resource, and its group or its own partition, not another's on the same slot. */
const covering = (sb: Subscription, p: Placed): boolean => sb.resource === p.resource && ((sb.selector === WHOLE && sb.group === (p.slot < SPLIT ? 0 : 1)) || (sb.selector === PARTITION && sb.part === p.part))

/**
 * Hop 8 on a real run (spec/SHELL.md 2.9, "TEST-08's viewer on real dirs", pick 3): each client
 * link of any server life, but the links the write's copies came on, with a `SUB` that covers its
 * slot, and the `DELTA` or picture that holds the write there. A real run has no callback.
 */
const secondReal = (tr: Trace, arrivals: readonly Arrival[], p: Placed | undefined): Path['second'] => {
  if (p === undefined) return []
  const mine = new Set(arrivals.filter((a) => a.via === 'client').map((a) => `${a.s}/${a.l}/${a.link}`))
  const links = new Map<string, Subscription[]>()
  for (const sb of tr.subsOf(p.resource)) {
    const k = `${sb.s}/${sb.l}/${sb.link}`
    if (sb.selector !== 3 && tr.roles.get(k) === 'client' && !mine.has(k) && covering(sb, p)) push(links, k, sb)
  }
  return [...links].map(([k, covers]) => {
    const found = held(tr, arrivals[0]?.id ?? '', p, covers)
    const [s, l, link] = k.split('/')
    return { who: `server ${s} life ${l} link ${link}`, why: null, sub: found?.sub ?? covers[0] ?? null, hit: found?.hit ?? null, picture: found?.picture ?? false, wrong: found?.wrong ?? null, callback: null }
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
    const take = tr.takes[d]?.get(p.key)
    hops.push(take === undefined ? { t: null, who: `server ${d}`, what: 'the deriver takes it: none', pos: '-' } : { t: take.t, who: whereOf(take), what: `the deriver takes its batch (a kind 1 item, input ${take.n})`, pos: pos(p) })
    const marks = tr.marksOf(d, p)
    const mark = firstBy(marks)
    if (mark === undefined) {
      hops.push({ t: null, who: `server ${d}`, what: 'its marked write: none', pos: '-' })
      continue
    }
    hops.push({ t: mark.t, who: whereOf(mark), what: `its marked write goes down: ask ${mark.ask} copy ${mark.copy}, mark ${mark.id.split('/')[3]} (${marks.length} sends)`, pos: '-' })
    const rec = tr.placed.get(mark.id)?.[0]
    const applied = rec === undefined ? undefined : firstBy(tr.applies.get(`${rec.group}/${rec.index}`) ?? [])
    hops.push(rec === undefined || applied === undefined ? { t: null, who: '-', what: 'its record: none', pos: '-' } : { t: applied.t, who: whereOf(applied), what: `its record in ${tr.names.get(rec.resource) ?? rec.resource}, group ${rec.group.split(':')[1]} index ${rec.index}, first applied here`, pos: pos(rec) })
    const answer = firstBy(marks.flatMap((m) => tr.answersTo(m)).filter((x) => x.code === 0))
    hops.push(answer === undefined ? { t: null, who: `server ${d}`, what: 'its answer: none done', pos: '-' } : { t: answer.t, who: whereOf(answer), what: 'its answer: done (a kind 9 item)', pos: pos(answer.version === null ? null : { slot: rec?.slot ?? 0, seq: answer.version.seq }) })
  }
  return hops
}

const versionOf = (x: Line | null): Parts | null => (x === null || x.type !== 'ok' || typeof x.version !== 'string' ? null : readVersionText(x.version))

/** The lines of one write's path, in 2.10's order. */
export const hops = (tr: Trace, path: Path): Hop[] => {
  const { w } = path
  const p = path.placed[0]
  const out: Hop[] = []
  const where = whereOf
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
  for (const e of tr.ends) head.push(`a lost end: ${e}`)
  // A place on a thread that is not thread 0 is longer to say.
  const wide = tr.several ? 24 : 16
  return [...head, ...hops(tr, path).map((h) => {
    const t = h.t === null ? '     -' : String(h.t).padStart(6)
    const d = h.t === null ? '    -' : `+${h.t - w.invoked}`.padStart(5)
    return `${t} ms ${d} ms  ${h.who.padEnd(wide)}  ${h.what}  ${h.pos}`
  })]
}

/** The same lines as one plain page: HTML-escaped, its style inline, no script, no outside file. */
export const page = (lines: readonly string[]): string => {
  const esc = (s: string): string => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;')
  return `<!DOCTYPE html>\n<html><head><meta charset="utf-8"><title>${esc(lines[0] ?? 'view')}</title>\n<style>body{font:14px monospace;margin:2em}pre{white-space:pre}</style></head>\n<body><pre>\n${lines.map(esc).join('\n')}\n</pre></body></html>\n`
}

/** For each group and term, the threads that sealed a batch of it, each `<server>/<life>/<thread>` (spec/DEBUGGER.md 4, rule 1). */
const sealers = new WeakMap<Trace, Map<string, Set<string>>>()
export const sealersOf = (tr: Trace): Map<string, Set<string>> => {
  let m = sealers.get(tr)
  if (m !== undefined) return m
  m = new Map()
  for (const bs of tr.seals.values()) {
    for (const b of bs) {
      const gt = `${b.group}/${b.term}`
      if (!m.has(gt)) m.set(gt, new Set())
      m.get(gt)?.add(`${b.s}/${b.l}/${b.k}`)
    }
  }
  sealers.set(tr, m)
  return m
}

/** For each thread and group, the highest index at which a batch it sealed was committed. */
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
      const k = `${b.s}/${b.l}/${b.k}/${b.group}`
      if (i !== undefined && i > (m.get(k) ?? -1)) m.set(k, i)
    }
  }
  tops.set(tr, m)
  return m
}

/** A committed write's seal lost with the end of its term's leader's tape (spec/DEBUGGER.md 4, rule 1). */
export interface SealLost { readonly s: number, readonly l: number, readonly k: number, readonly group: string, readonly term: number }

/**
 * Rule 1: no tape holds the committed batch's seal; one life sealed another batch of its group in
 * its term, so led it; and the tape of that life's thread, the group's, holds no seal of the group
 * committed at a later index, since a leader seals in index order; and, on a real run, that tape
 * lost its end. Else null.
 */
export const sealLost = (tr: Trace, path: Path): SealLost | null => {
  const p = path.placed[0]
  if (p === undefined || path.seals.some((b) => b.key === p.key)) return null
  const term = tr.applies.get(`${p.group}/${p.index}`)?.find((b) => b.key === p.key)?.term
  const led = [...(sealersOf(tr).get(`${p.group}/${term}`) ?? [])]
  if (term === undefined || led.length !== 1) return null
  const [s, l, k] = (led[0] as string).split('/').map(Number) as [number, number, number]
  if ((topsOf(tr).get(`${s}/${l}/${k}/${p.group}`) ?? -1) > p.index) return null
  if (tr.real && !tr.lostEnd({ s, l, k })) return null
  return { s, l, k, group: p.group, term }
}

/** What TEST-08's check counts over a trace, so it cannot pass by reading nothing. */
export interface Counts { done: number, own: number, lease: number, forwards: number, shared: number, delta: number, lost: number, hands: number, parts: number }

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
  if (lost !== null && path.appended !== null) return red(`on the leader's disk: an appended fact on ${whereOf(path.appended)}, but no seal on any tape`)
  if (lost !== null && path.applies.some((x) => x.s === lost.s && x.l === lost.l)) return red(`its record: applied on ${whereOf(lost)}, whose tape lost its seal`)
  if (path.placed.length !== 1) return red(`its record: ${path.placed.length} committed, at ${path.placed.map(pos).join(', ')}`)
  if (latest.makes !== null && p.seqs.length !== latest.makes) return red(`its record: ${p.seqs.length} in one batch, the last at ${pos(p)}, and its ask makes ${latest.makes}`)
  if (p.seqs.some((q, i) => i > 0 && q !== (p.seqs[i - 1] as number) + 1)) return red(`its records: at ${p.seqs.map((q) => `${p.slot}:${q}`).join(', ')}, not one after another`)
  // A merge or a room write writes each field or row once: one named twice is an ask judged twice.
  if (latest.makes === null && p.twice !== null) return red(`its records: two of its ${p.seqs.length} name ${p.twice}`)
  if (path.applies.some((b) => b.key !== p.key)) return red(`its record: index ${p.index} of group ${p.group} holds other bytes on another copy`)
  const off = path.carried.find((c) => !p.seqs.includes(c.seq) || c.epoch !== p.epoch)
  if (off !== undefined) return red(`its record: a DELTA on ${whereOf(off)} link ${off.link} carries it at ${pos(off)} epoch ${off.epoch}, not ${pos(p)} epoch ${p.epoch}`)
  if (path.answers.length !== 1) return red(`its answer: ${path.answers.length} found to ask ${latest.ask} on link ${latest.link} of ${whereOf(latest)}`)
  const answer = path.answers[0] as Answered
  // A copy's ask and its `ANSWER` are one thread's; an own ask's answer is in the main thread's take, thread 0's.
  if (answer.k !== (latest.link >= LOCAL ? 0 : latest.k)) return red(`its answer: on ${whereOf(answer)}, but its latest copy came to ${whereOf(latest)}`)
  if (answer.code !== 0) return red(`its answer: code ${answer.code}, not done`)
  // A remove of nothing is told the row's version as it stood; a room write that changed nothing, its record's (spec/SURFACE.md 5.9).
  const stood = p.nothing && latest.makes !== null
  const names = (v: Parts | null | undefined): boolean => v !== null && v !== undefined && v.epoch === p.epoch && (stood ? v.seq < p.seq : v.seq === p.seq)
  if (!names(answer.version)) return red(`its answer: version ${answer.version === null ? 'none' : `${answer.version.epoch}.${answer.version.seq}`}, not its record's ${p.epoch}.${p.seq} (${pos(p)})`)
  const told = versionOf(w.told)
  if (w.process !== null && !names(told)) return red(`its history line: version ${told === null ? 'none' : `${told.epoch}.${told.seq}`}, not its record's ${p.epoch}.${p.seq} (${pos(p)})`)
  // Where a picture holds it, its rows are there as the log has them at the picture's place.
  const wrong = path.second.find((x) => x.wrong !== null)?.wrong ?? null
  if (wrong !== null) return red(`its picture: ${wrong}`)
  // In time order: in a real run, a hop by the first Tick after it (`upper`).
  const order = (what: string, a: number, b: number): string | null => (a <= b ? null : red(`out of time order: ${what} (${a} ms after ${b} ms)`))
  const before = (what: string, a: At, b: At): string | null => order(what, a.t, tr.upper(b))
  const firstArrival = path.arrivals[0] as Arrival
  // With its seal lost, the hops that follow the seal on the lost tape are not checked against it.
  const seal = committed[0]
  const firstApplies = new Map<number, Batch>()
  for (const x of path.applies) if (!firstApplies.has(x.s)) firstApplies.set(x.s, x)
  const checks: (string | null)[] = [
    tr.real ? null : order('the call before its first arrival', w.invoked, tr.upper(firstArrival)),
    seal === undefined ? null : path.arrivals.some((a) => a.s === seal.s && a.l === seal.l && a.k === seal.k && a.n <= seal.n) ? null : red(`out of time order: no copy arrived on ${whereOf(seal)} before its seal`),
    seal === undefined ? null : path.appended === null ? red('on the leader\'s disk: no appended fact for its index on the sealing server') : before('its seal before the leader\'s appended', seal, path.appended),
    ...(seal === undefined ? [] : [...firstApplies.values()].map((x) => before(`its seal before server ${x.s}'s apply`, seal, x))),
    before('its latest copy before its answer', latest, answer),
    seal === undefined ? null : before('its seal before its answer', seal, answer),
    w.told === null ? null : order('its answer before its history line', answer.t, w.told.at),
    ...path.carried.map((c) => (path.applies.some((x) => x.s === c.s && x.l === c.l && x.k === c.k && x.n <= c.n) ? null : red(`out of time order: a DELTA on ${whereOf(c)} before that ${tr.several ? 'thread' : 'life'} applied it`))),
    ...path.second.map((x) => (x.hit === null || x.callback === null ? null : order(`${x.who}'s ${x.picture ? 'picture' : 'DELTA'} before its callback`, x.hit.t, x.callback.at))),
  ]
  return checks.find((c) => c !== null) ?? null
}

/** Whether a write was answered `done`: a client's by its history, an own write by its latest copy's answer. */
export const isDone = (tr: Trace, path: Path): boolean => (path.w.process === null ? path.answers.some((a) => a.code === 0) : path.w.told?.type === 'ok')

/** TEST-08's check over one trace: the first red, and the counts. */
export const checkTrace = (tr: Trace): { red: string | null, counts: Counts } => {
  const counts: Counts = { done: 0, own: 0, lease: 0, forwards: 0, shared: 0, delta: 0, lost: 0, hands: 0, parts: 0 }
  if (!tr.real && tr.lines === null) return { red: `view ${tr.folder}: no history in the trace`, counts }
  if (tr.gaps.length > 0) return { red: `view ${tr.folder}: ${tr.gaps[0]}`, counts }
  // A DELTA or picture whose SUB is not found is red, not passed over with resource 0.
  const orphan = tr.orphans()[0]
  if (orphan !== undefined) return { red: `view ${tr.folder}: its DELTA's SUB: ${orphan}`, counts }
  // What the threads of a life had between them: a hand-off or an ask lost there is red, whatever the writes say.
  const between = tr.threads()
  counts.hands = between.hands
  counts.parts = between.parts
  if (between.red !== null) return { red: `view ${tr.folder}: ${between.red}`, counts }
  for (const w of tr.writes()) {
    const path = follow(tr, w)
    if (!isDone(tr, path)) continue
    counts.done++
    if (w.process === null && w.link === undefined) counts.own++
    if (w.lease === true) counts.lease++
    if (path.forwards.length > 0) counts.forwards++
    const l = path.latest
    if (l !== null && tr.shared(l)) counts.shared++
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
  const replay = <T>(f: () => T | string): T | string => {
    let v: T | string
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
  const servers = [...trace.entries()].map(([s, st]) => st.tapes.map((tapes, i): LifeIn => ({
    l: i + 1,
    threads: tapes.map((tape, k) => ({ k, tape })),
    shared: run.threads !== 'one' && run.threads !== 'group',
    views: () => {
      const all = replay(() => sim.replayViews(run, s, i + 1, tapes.length, layout({ tapes: [tapes], journal: st.journal })))
      if (typeof all !== 'string') return { ...all, end: null }
      // A thread that does not replay the same leaves the others their views, and the life no line view.
      return { sent: tapes.map((tape, k) => replay(() => sim.replaySent(run, s, i + 1, k, layout({ tapes: [[tape]], journal: st.journal })))), lines: all, end: null }
    },
  })))
  return { run, history: trace.history, servers }
}

/** A trace folder read whole. */
export const readFolder = (sim: Sim, folder: string): Trace => new Trace(folder, worldSource(sim, folder, readTrace(folder).trace))

/**
 * A real run's folder, as `io`'s example `trace` writes it (spec/SHELL.md 2.15, "As built at HT6:
 * the picks", 2): a folder `s<k>` a server; in it, a kernel thread by its life's epoch and its
 * number, `<E>-<k>.tape` and `<E>-<k>.sent`, or `<E>-<k>.gap` for one that gave no view; and a life
 * by its epoch, `<E>.lines`, or `<E>.gap`, `<E>.end` when its line view stops early, and
 * `<E>.threads`, how its groups sat on its threads (pick 15).
 */
export const readReal = (folder: string): Trace => {
  const servers: LifeIn[][] = []
  for (const name of readdirSync(folder)) {
    const m = /^s(\d+)$/.exec(name)
    if (m !== null) servers[Number(m[1])] = realLives(path.join(folder, name)).map(({ l, ks }) => {
      const at = (file: string): string => path.join(folder, name, file)
      const bytes = (file: string): Uint8Array => new Uint8Array(readFileSync(at(file)))
      const said = (file: string): string | null => (existsSync(at(file)) ? readFileSync(at(file), 'utf8').trim() : null)
      return {
        l,
        threads: ks.map((k) => ({ k, tape: bytes(`${l}-${k}.tape`) })),
        shared: settingOf(at(`${l}.threads`)).startsWith('shared '),
        views: () => ({ sent: ks.map((k) => said(`${l}-${k}.gap`) ?? bytes(`${l}-${k}.sent`)), lines: said(`${l}.gap`) ?? bytes(`${l}.lines`), end: said(`${l}.end`) }),
      }
    })
  }
  if (servers.length === 0) throw new Error(`view ${folder}: no server folder (s<k>) in it; make it with io's example trace`)
  return new Trace(folder, { run: null, history: undefined, servers: Array.from(servers, (x) => x ?? []) })
}

/** How a real life's groups sat on its threads, as its node records name it: `one`, `group` or `shared <T>`. */
const settingOf = (file: string): string => {
  const text = existsSync(file) ? readFileSync(file, 'utf8').trim() : ''
  if (!/^(one|group|shared \d+)$/.test(text)) throw new Error(`view ${file}: ${text === '' ? 'it is not there' : `it says "${text}"`}; make the folder again with io's example trace`)
  return text
}

/** The lives in a real run's server folder, by their epochs, each with its threads' numbers. */
export const realLives = (dir: string): { l: number, ks: number[] }[] => {
  const of = new Map<number, number[]>()
  for (const file of readdirSync(dir)) {
    const m = /^(\d+)(?:-(\d+))?\.tape$/.exec(file)
    if (m === null) continue
    if (m[2] === undefined) throw new Error(`view ${dir}: ${file} has no thread's number in its name; make the folder again with io's example trace`)
    push(of, Number(m[1]), Number(m[2]))
  }
  return [...of].sort((a, b) => a[0] - b[0]).map(([l, ks]) => ({ l, ks: ks.sort((a, b) => a - b) }))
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
      console.log(`view ${f}: ${r.counts.done} writes done (${r.counts.own} own), each found once and in time order; ${r.counts.forwards} forwarded, ${r.counts.shared} with an ask number another link carried, ${r.counts.delta} in another client's DELTA${r.counts.hands === 0 ? '' : `; ${r.counts.hands} hand-offs paired, ${r.counts.parts} frames taken in part`}${r.counts.lost === 0 ? '' : `; ${r.counts.lost} sealed on a lost tape end`}`)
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

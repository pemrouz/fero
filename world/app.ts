// The app code a world client runs (server/DESIGN.md 2.1, "The app"): the Rust scripted client's
// writes, made through the product client's API. At its first tick it opens each resource of its
// configuration, its hosts the servers' addresses from its own index on; in a directory world it
// names none and finds them (spec/HEAL.md 5.1). Client 0 also connects to `orders` whole once its
// open resolves.
//
// **The draws**, each tick before the heal, each kind from a stream of its own, so none moves the
// client's own seeded bytes. A row or a call whose last write or call has not ended is skipped.
// - A write, with a chance of 300 in 1,000: a resource and one of six partitions drawn; a whole-row
//   set of an integer below 1,000; with a version guard on one in five, the last version known of
//   the row, or the one before on one in ten of those.
// - A row read, with a chance of 50 in 1,000, one at a time, each with the highest version of its
//   row the client had seen.
// - On `methods` (server/DESIGN.md 2.9), a call, with a chance of 100 in 1,000: one of `totals`' eight
//   methods with a value below 1,000, on `totals.<p>`, `p` one of the six partitions, but `fan` on
//   the root, with the partition its value names, v mod 6. The heal waits for every call to end.
//   `totals` is written through its methods alone: a write drawn for it is a call of `stamp`, but
//   for one in a hundred, a plain write (`#refused`). On `shared-root` (spec/DISK.md 5.1) too, where
//   half the calls drawn are `peek`, a handler's fresh read of a row.
// - On `churn` (client DESIGN 5.1), at each write drawn: with a chance of 150 in 1,000 a remove of
//   the row in place of its set; with a chance of 300 in 1,000 a write to a row whose last write is
//   not answered, in place of skipping it.
//
// **What `churn` does by design.** Client 0 holds row `p3` inside its whole once the whole has
// called, then, drawn, a second whole link ended at its first call, then, drawn, ends its whole
// (`#hold`); it also holds a second link on row `p3`. Client 1 ends its row link and makes it again
// now and then. And row `p3` is taken away once while client 0's hold of it is away (`TakeAway`;
// `subscribe.11`): from then no app writes it, and client 1 removes it.
//
// **`call-ends`** holds each call to what its method may give: its value, and the code and reason of
// a refusal. The checks are where the call is made (`#call`).
//
// **The history** (client DESIGN 5.1). For the client's monitors the app writes down each write and
// each call with its attempt's stream, slot and number, read from the client's open attempts as its
// handle is made, and its answer; client 0's callbacks, each with its rows, diff, time and place;
// and each row read. M-inside and M-ryw run here, at each reaction.
import { type Opened, open } from '../client/src/index.ts'
import type { OpenOptions } from '../client/src/types.ts'
import { type Client } from '../client/src/client.ts'
import { FeroError } from '../client/src/error.ts'
import { type Ack } from '../client/src/handle.ts'
import { type Writer } from '../client/src/codec/num.ts'
import { putSteps } from '../client/src/codec/change.ts'
import { putText } from '../client/src/codec/text.ts'
import { slotOfText } from '../client/src/codec/slot.ts'
import { type Parts, putPosition, readVersionText } from '../client/src/codec/version.ts'
import { seeded } from '../client/src/world.ts'
import { isCheck } from './checked.ts'
import { type Judges } from './judge.ts'
import { type History, type ReadOp, type WriteOp, placeOfCursor } from './history.ts'
import { GROUPED, past } from './log.ts'
import { type Final, MonitorRed, insideFault, rywFault } from './monitor.ts'
import { type Reads } from './reads.ts'
import { type Pasts } from './past.ts'
import { type Rooms } from './rooms.ts'
import { type StockClient } from './drop.ts'
import type { Wrote } from './server-app.ts'
import { PARTS } from './wasm.ts'

/** A seeded draw of whole numbers. */
export class Draw {
  readonly #fill: (into: Uint8Array) => void
  readonly #b = new Uint8Array(4)
  constructor(seed: bigint) { this.#fill = seeded(seed) }
  /** A number from 0 below `n`. */
  below(n: number): number {
    this.#fill(this.#b)
    const b = this.#b
    return (((b[0] as number) | ((b[1] as number) << 8) | ((b[2] as number) << 16) | ((b[3] as number) << 24)) >>> 0) % n
  }
  /** True `perMille` times in 1,000. */
  chance(perMille: number): boolean { return this.below(1000) < perMille }
}

/**
 * On `churn`, `orders` row `p3` taken away once a seed while client 0's hold of it is away (the
 * client page's 5.4), shared by the seed's two apps. `away` is client 0's endpoint's: its store
 * holds `p3`, and the last `SUB` it sent that covers `p3` ended by a lost link or a server's
 * `retry`, `backpressure` or `moved`.
 */
export class TakeAway {
  readonly away: () => boolean
  /** The apps of the seed, each asked whether a write of its to `p3` waits for its answer. */
  readonly apps: App[] = []
  /** From the first tick before the heal at which client 0's hold was away: no app writes `p3` again. */
  retired = false
  /** Whether client 1 made its remove of `p3`. */
  made = false
  constructor(away: () => boolean) { this.away = away }
}

/**
 * Whether the world's finish takes a write told `done` to a row at a version. The finish holds
 * each to a row held at the end at that version or later, which a remove breaks.
 */
export type Keep = (resource: string, row: string, v: Parts) => boolean

const after = (a: Parts, b: Parts): boolean => a.epoch > b.epoch || (a.epoch === b.epoch && a.seq > b.seq)

/**
 * The finish's rule for a seed's writes (`churn`): a
 * write to a row is taken when no remove sent to that row may have applied after it, so a row a
 * remove told `unknown` (or never answered) went to is left out, and else only writes above the
 * highest remove told `done`. A refused remove changes no row (F-02). F-02 and M-rows hold the
 * rows left out, from the log.
 */
export const keepOf = (history: History): Keep => {
  const done = new Map<string, Parts>()
  const open = new Set<string>()
  for (const o of history.writes) {
    if (o.value !== undefined || o.stream === null) continue
    const row = `${o.resource}/${o.row}`
    if (o.answer === null || (!o.answer.done && o.answer.outcome !== 'refused')) open.add(row)
    else if (o.answer.done) {
      const was = done.get(row)
      if (was === undefined || after(o.answer.version, was)) done.set(row, o.answer.version)
    }
  }
  return (resource, row, v) => {
    const key = `${resource}/${row}`
    if (open.has(key)) return false
    const r = done.get(key)
    return r === undefined || after(v, r)
  }
}

/** One write the app made, and what its handle told. */
interface Write {
  readonly resource: string
  readonly part: number
  /** The value set, or undefined for a remove: on `churn` a row `{ n }`, or a field write's `n`. */
  readonly value: unknown
  readonly handle: { readonly settled: boolean }
  /** Its answer, once its handle's reaction ran: the version of a `done`, or the error's code. */
  answer: { done: true, version: string } | { done: false, code: string } | null
  /** Its line in the history. */
  readonly op: WriteOp
}

/** The field a row holds on `churn`, which its field writes set. */
const FIELD = 'n'

/** The row of client 1's partition link on `orders`: `p3`, in group 0. */
export const PART_LINK = 'p3'

/** A link's value as rows: a whole link's object, or a partition's row, absent when undefined. */
const rowsOf = (part: string | null, value: unknown): Map<string, unknown> => {
  if (part !== null) return value === undefined ? new Map() : new Map([[part, value]])
  const rows = new Map<string, unknown>()
  for (const k of Object.keys(value as object)) rows.set(k, (value as Record<string, unknown>)[k])
  return rows
}

/** What the app reads of a link's handle. */
interface Link { readonly value: unknown, readonly cursor: string }

/** A commit as a callback is handed it (client/src/fold.ts's `Commit`). */
interface Commit {
  readonly first: boolean
  readonly time: number | undefined
  readonly cursor: string
  readonly diff: readonly { type: string, key: string, row: unknown, prev: unknown, version: string | undefined }[]
}

/** The methods a client calls on `methods`, and the resource. */
const METHODS: readonly string[] = ['stamp', 'twice', 'boom', 'add', 'spread', 'chain', 'fan', 'look', 'bump', 'race']
const ON_ROW: ReadonlySet<string> = new Set(['stamp', 'twice', 'boom', 'add'])
const CALLED = 'totals'

/** One call the app made, and whether its handle has ended and its answer been read. */
interface Called { readonly method: string, readonly part: number, readonly handle: { readonly settled: boolean }, read: boolean }

/**
 * What `still` writes (the recorder's page 5.4): `sets` whole-row sets of `orders`, one a tick, in
 * turn over the rows `r0` to `r<rows - 1>`, each a text of exactly `bytes` bytes.
 */
export interface Still { readonly sets: number, readonly rows: number, readonly bytes: number }

/** The key of `still`'s row `k`. */
const stillKey = (k: number): string => `r${k}`

/** The text of `still`'s set number `n` (from 0): `n`, a colon, and `x` to `bytes` bytes. */
export const stillText = (n: number, bytes: number): string => `${n}:`.padEnd(bytes, 'x').slice(0, bytes)

/** What a seed's writes came to, for the runner's counts. */
export interface Tally { writes: number, done: number, refused: number }

export class App {
  readonly #index: number
  readonly #process: number
  readonly #hosts: string[]
  readonly #resources: readonly string[]
  /** Those its own writes and reads go to: not one whose rows are in groups. */
  readonly #plain: readonly string[]
  readonly #draw: Draw
  /** The reads' own draws, so the writes keep theirs. */
  readonly #reads: Draw
  readonly #client: Client
  readonly #history: History
  /** The read waiting for its answer, if one is. */
  #reading: ReadOp | null = null
  /** Client 0's whole link on `orders`, once made. */
  #link: Link | null = null
  /**
   * Client 1's link on one partition of `orders`, row `p3` (`base`), once made: `flow`'s
   * partition subscription (selector 2) against the client, for M-flow (7.2 item 16).
   */
  #part: Link | null = null
  /** The highest version of each row the client has seen: a `done`'s, a `conflict`'s current, a callback entry's, and where a method it called says it wrote. */
  readonly #seen = new Map<string, Parts>()
  readonly #opened = new Map<string, Opened>()
  /** Opens made whose promise has not settled. */
  #opening = 0
  #asked = false
  readonly #writes: Write[] = []
  /** Each row's versions known: the last and the one before. */
  readonly #known = new Map<string, { last: string, before: string | null }>()
  /** An open that failed, or an answer the app cannot read: the seed is red. */
  fault: string | null = null

  /** Client 0's connect to `orders`: none yet, made and its first call not yet come, or called. */
  #connect: 'none' | 'made' | 'called' = 'none'
  /** Client 1's connect to its partition: none yet, made and its first call not yet come, or called. */
  #partConnect: 'none' | 'made' | 'called' = 'none'

  /** The calls' own draws, on `methods`; null elsewhere, so no other configuration draws them. */
  readonly #calling: Draw | null
  readonly #calls: Called[] = []

  /** The removes' and second writes' own draws, on `churn`; null elsewhere. */
  readonly #churn: Draw | null

  /** On `still`, what it writes and how many sets are made; null elsewhere. */
  readonly #still: Still | null
  #made = 0
  #next = 0
  /** On `still`, the rows with a set whose answer has not been read. */
  readonly #waiting = new Set<number>()

  /** On `churn`, row `p3` taken away (`TakeAway`), set by the endpoint; null elsewhere. */
  takeAway: TakeAway | null = null

  /** On `reads`, its fresh reads, waits and pairs of links (reads.ts), set by the endpoint; null elsewhere. */
  reads: Reads | null = null

  /** On `judge` and `grouped`, its judged writes (judge.ts); null elsewhere. */
  judges: Judges | null = null

  /** On `grouped`, its links, reads and calls in rooms (rooms.ts); null elsewhere. */
  rooms: Rooms | null = null
  /** On `past`, its pasts (past.ts); null elsewhere. */
  pasts: Pasts | null = null
  /** On `drop`, what it does to the table that goes (drop.ts); null elsewhere. */
  stock: StockClient | null = null

  /** On `dirhost`, client 1's: its opens wait until this says the host's machine is killed (spec/HEAL.md 5.1). */
  opensWhen: (() => boolean) | null = null

  constructor(index: number, process: number, servers: readonly string[], resources: readonly string[], draw: Draw, reads: Draw, client: Client, history: History, calls: Draw | null = null, churn: Draw | null = null, still: Still | null = null) {
    this.#still = still
    this.#calling = calls
    this.#churn = churn
    this.#index = index
    this.#process = process
    this.#hosts = servers.map((_, k) => servers[(index + k) % servers.length] as string)
    this.#resources = resources
    this.#plain = resources.filter((name) => !GROUPED.includes(name))
    this.#draw = draw
    this.#reads = reads
    this.#client = client
    this.#history = history
  }

  /** Set by the runner: in the heal, no write of the seed is told done yet, so the app writes on (2.1). */
  writeInHeal = false

  /** On `checked`, whose resources have a check (checked.ts), its removes' own draws; null elsewhere. */
  removes: Draw | null = null

  /** Whether `churn`'s link games run: not on `log`, whose writes alone are `churn`'s. */
  games = true

  /** Its opens' reading keys: on `churn`, the `linger.ms` its endpoint drew; none elsewhere. */
  keys: OpenOptions = {}

  /** A resource as its open gave it, once it has. */
  handleOf(name: string): Opened | undefined { return this.#opened.get(name) }

  /** Whether one of its writes was told `done`. */
  hasDone(): boolean {
    return this.#writes.some((x) => x.answer?.done === true)
  }

  /** The app's tick: its opens at the first, then a write drawn and a read drawn; in the heal no read, and a write only while `writeInHeal`. */
  tick(healing: boolean): void {
    if (!this.#asked) {
      if (this.opensWhen !== null && !this.opensWhen()) return
      this.#asked = true
      for (const name of this.#resources) this.#open(name)
    }
    if (this.#churn !== null && this.games && this.#index === 0) this.#hold(this.#churn)
    if (this.#churn !== null && this.games && this.#index === 1 && !healing) this.#cycle(this.#churn)
    if (this.takeAway !== null && !healing) this.#take(this.takeAway)
    if (!healing) this.reads?.tick()
    const judged = this.#opened.get(this.judges?.resource ?? '')
    if (!healing && judged !== undefined) this.judges?.tick(judged, () => this.#history.at)
    if (!healing) this.rooms?.tick(() => this.#history.at)
    if (this.#still !== null) {
      if (!healing) this.#write(healing)
      return
    }
    if (healing && !this.writeInHeal) return
    this.#write(healing)
    if (!healing) this.#read()
    if (!healing) this.#call()
  }

  /** The methods its calls draw from: `methods`' own, and on `shared-root` as many of `peek`, whose answer is a fresh read's. */
  methods = METHODS

  /** A call of one of `totals`' methods, with a chance of 100 in 1,000, on `methods` and `shared-root`. */
  #call(): void {
    const d = this.#calling
    if (d === null || !d.chance(100)) return
    this.#callOf(this.methods[d.below(this.methods.length)] as string, d.below(PARTS.length), d.below(1000))
  }

  /** The call `method(v)` on `totals`' partition `part`, unless one waits there. */
  #callOf(method: string, part: number, v: number): void {
    const f = this.#opened.get(CALLED)
    // A root call's row is the partition its value names.
    const root = !ON_ROW.has(method)
    const at = root ? v % PARTS.length : part
    if (f === undefined || this.#calls.some((c) => c.part === at && !c.read)) return
    const key = PARTS[at] as string
    type Call = (v: number) => PromiseLike<unknown> & { readonly settled: boolean }
    const on = (root ? f.data : (f.data as Record<string, unknown>)[key]) as Record<string, Call>
    const handle = (on[method] as Call)(v)
    const c: Called = { method, part: at, handle, read: false }
    this.#calls.push(c)
    const what = `${method}(${v}) on ${root ? CALLED : `${CALLED}.${key}`}`
    const where = `monitor: call-ends: client ${this.#process}: ${what}`
    const path = `${CALLED}.${key}`
    // Its attempt, made as the handle was: the last of the client's open attempts, unless the call
    // was refused at issue and made none.
    const slot = root ? null : slotOfText(key)
    const a = handle.settled ? undefined : this.#client.open.at(-1)
    // Two root calls may be open at once, so the attempt must be its stream's latest, too.
    if (!handle.settled && (a === undefined || a.kind !== 'call' || a.resource !== CALLED || a.slot !== slot || a.call !== a.stream.calls)) {
      this.fault ??= `world: the call ${what} has no open attempt of its own`
    }
    const op = this.#history.invokeCall({
      process: this.#process, resource: CALLED, row: root ? null : key, slot, method, arg: v,
      stream: a === undefined ? null : a.stream.id, number: a === undefined ? null : a.number, call: a === undefined ? null : a.call,
    })
    const peek = method === 'peek' ? this.#history.invokeRead({ process: this.#process, resource: CALLED, row: key, slot: slotOfText(key), floor: this.#history.told(CALLED, key), fresh: true }) : null
    handle.then((value) => {
      c.read = true
      this.#history.answerCall(op, { ok: true, value })
      if (peek !== null) {
        // A method's answer names no place it read, so the client's own reads are held to none (M-mono).
        const g = value as { value: unknown, version: string } | null
        this.peeked++
        this.#history.answerRead(peek, { ok: true, value: g?.value, ...(g === null ? {} : { version: g.version }) })
      } else if (method === 'boom') this.fault ??= `${where} told done`
      else if (method === 'spread') {
        const o = value as { at?: unknown, ended?: unknown } | null
        if (typeof o !== 'object' || o === null || o.at !== path || o.ended !== true || Object.keys(o).length !== 2) {
          this.fault ??= `${where} gave ${JSON.stringify(value)}, not { at: ${path}, ended: true }`
        }
      } else if (method === 'add' || method === 'race') {
        const o = value as { at?: unknown, was?: unknown, now?: unknown, time?: unknown, id?: unknown } | null
        if (o?.at !== path || o.now !== 2000 + ((o.was as number) + v) % 1000 || typeof o.time !== 'number' || typeof o.id !== 'string' || o.id.length !== 26) this.fault ??= `${where} gave ${JSON.stringify(value)}, not its own path, what it read, that with ${v} on it, a time and an id`
      } else if (method === 'look' || method === 'bump') {
        const o = value as { at?: unknown, moved?: unknown, now?: unknown, id?: unknown, wrote?: readonly Wrote[] } | null
        const looked = method === 'bump' || (typeof o?.moved === 'boolean' && typeof o.now === 'number' && typeof o.id === 'string' && o.id.length === 26)
        if (o?.at !== path || !looked || o.wrote?.length !== 2) this.fault ??= `${where} gave ${JSON.stringify(value)}, not its own path, the two rows it wrote${method === 'look' ? ', moved, now and id' : ''}`
        else {
          // M-mono holds its next reads to where the method wrote (spec/METHODS.md pick 20); one goes at once.
          // And `fresh-read` each fresh read begun from now on.
          for (const [row, version] of o.wrote) {
            this.saw(CALLED, row, version)
            this.#history.tell(CALLED, row, readVersionText(version))
          }
          this.#readRow(CALLED, (o.wrote[v % 2] as Wrote)[0])
        }
      } else if (value !== path) this.fault ??= `${where} gave ${JSON.stringify(value)}, not ${root ? `${path}, its value's partition` : 'its own path'}`
    }, (e: unknown) => {
      c.read = true
      if (!this.#inside(e, what)) return
      const fe = e as FeroError
      this.#history.answerCall(op, { ok: false, code: fe.code, outcome: fe.outcome, reason: fe.reason })
      if (peek !== null) this.#history.answerRead(peek, { ok: false, code: fe.code })
      // The scenario calls only methods the table holds, with whole numbers, none of which waits for
      // anything outside its row; and no step is beaten eight times (`method-steps.6`), though a
      // `bump`'s `set(fn)` may be: no other of these refusals is ever right here (2.9).
      // A check refuses a call only on `checked`, where `check-saw` reads its word.
      if (['no-such-method', 'bad-arg', 'rule-timeout'].includes(fe.code) || (fe.code === 'conflict' && method !== 'bump') || (this.removes === null && isCheck(fe))) this.fault ??= `${where} refused ${fe.code}`
      if (fe.code !== 'threw') return
      // A root call's handler that awaits a nested call or a write and lets its `unknown` through ends
      // its call `threw`, that error's message the reason (V5-55): `fan` awaits a nested `stamp`,
      // `look` and `bump` each of their writes, `race` a nested `add` and `pound`, and `chain` a nested `relay`, which awaits a nested `stamp`, so
      // `chain` may also let through the `threw` its `relay` ended with, which keeps `relay`'s
      // reason (2.9, "A nested call's reason, kept one level up"). `spread` awaits nothing, and a
      // step's writes are told no `unknown`.
      const why = typeof fe.reason === 'string' ? fe.reason : ''
      const passed = root && method !== 'spread' && why.startsWith('fero: unknown (unknown)')
      if (method === 'boom') {
        if (fe.reason !== 'boom') this.fault ??= `${where} told threw with the reason ${JSON.stringify(fe.reason)}, not boom`
      } else if (!passed) this.fault ??= `${where} told threw: ${fe.reason ?? ''}`
    })
  }

  /** The `peek`s answered: fresh reads made inside a handler. */
  peeked = 0

  /** The calls whose answer was read, for the drain line. */
  callsEnded(): number { return this.#calls.filter((c) => c.read).length }

  /** The next row of `still`'s turn with no set waiting for its answer, or -1 when every row waits. */
  #stillRow(st: Still): number {
    for (let k = 0; k < st.rows; k++) {
      const part = (this.#next + k) % st.rows
      if (!this.#waiting.has(part)) return part
    }
    return -1
  }

  /** The key of a write's row: `still`'s own rows, or one of the world's six partitions. */
  #key(part: number): string {
    return this.#still === null ? PARTS[part] as string : stillKey(part)
  }

  /** Whether `still` has made `sets` sets and every one has its answer. */
  allDone(sets: number): boolean { return this.#made >= sets && this.#waiting.size === 0 }

  /** How many sets `still` has made. */
  made(): number { return this.#made }

  /** A write, with a chance of 300 in 1,000; on `still` the next set, one a tick. */
  #write(healing: boolean): void {
    const still = this.#still
    let name: string
    let part: number
    if (still === null) {
      if (!this.#draw.chance(300)) return
      name = this.#plain[this.#draw.below(this.#plain.length)] as string
      part = this.#draw.below(PARTS.length)
      // On `churn`, row `p3` once taken away is not written again (`TakeAway`).
      if (this.takeAway?.retired === true && name === 'orders' && PARTS[part] === PART_LINK) return
      if (this.#calling !== null && name === CALLED && !this.#calling.chance(10)) {
        const v = this.#calling.below(1000)
        if (!healing) this.#callOf('stamp', part, v)
        return
      }
    } else {
      if (this.#made >= still.sets) return
      name = 'orders'
      part = this.#stillRow(still)
      if (part < 0) return
    }
    const f = this.#opened.get(name)
    if (f === undefined) return
    // On `churn` a row whose last write is not answered takes another now and then.
    if (still === null && this.#writes.some((w) => w.resource === name && w.part === part && !w.handle.settled) && !(this.#churn?.chance(300) ?? false)) return
    const remove = still === null && ((this.#churn ?? this.removes)?.chance(150) ?? false)
    const row = `${name}/${part}`
    let guard: string | null = null
    if (still === null && !remove && this.#draw.chance(200)) {
      const known = this.#known.get(row)
      guard = (this.#draw.chance(100) ? known?.before : known?.last) ?? null
    }
    const n = still !== null || remove ? undefined : this.#draw.below(1000)
    // On `churn` a row is an object, `{ n }`, and a write drawn from its own draws is a field
    // write of `n` alone; elsewhere a row is a number, as before. On `still` it is a text.
    const path = n !== undefined && (this.#churn?.chance(300) ?? false) ? [FIELD] : []
    const value = still !== null ? stillText(this.#made, still.bytes) : n === undefined || path.length > 0 || this.#churn === null ? n : { [FIELD]: n }
    if (still !== null) {
      this.#made++
      this.#next = (part + 1) % still.rows
      this.#waiting.add(part)
    }
    this.#send(f, name, part, value, path, guard)
  }

  /** A write's set or remove made, its attempt read, and its line and answer in the history. */
  #send(f: Opened, name: string, part: number, value: unknown, path: string[], guard: string | null): void {
    const key = this.#key(part)
    const row = `${name}/${part}`
    const opts = guard === null ? undefined : { if: { version: guard } }
    const handle = value === undefined ? f.remove([key]) : f.set([key, ...path], value, opts)
    // Its attempt, made as the handle was: the last of the client's open attempts, unless the
    // write was refused at issue and made none.
    const a = handle.settled ? undefined : this.#client.open.at(-1)
    if (!handle.settled && (a === undefined || a.kind !== 'write' || a.resource !== name || a.key[0] !== key)) {
      this.fault ??= `world: the write to ${name} row ${key} has no open attempt of its own`
    }
    const op = this.#history.invokeWrite({
      process: this.#process, resource: name, row: key, path, slot: slotOfText(key), value, guard,
      stream: a === undefined ? null : a.stream.id, number: a === undefined ? null : a.number,
    })
    const w: Write = { resource: name, part, value, handle, answer: null, op }
    this.#writes.push(w)
    handle.then((ack: Ack) => {
      this.#waiting.delete(part)
      if (ack.version === undefined) {
        this.fault ??= `a write to ${name} row ${key} told done with no version`
        return
      }
      const text = ack.version
      this.#refused(name, key, 'done')
      const v = readVersionText(text)
      w.answer = { done: true, version: text }
      this.#history.answerWrite(op, { done: true, version: v, text })
      this.#see(row, text)
      this.saw(name, key, text)
      this.#history.timed(() => this.#ryw(name, key, v))
    }, (e: unknown) => {
      this.#waiting.delete(part)
      if (!this.#inside(e, `a write to ${name} row ${key}`)) return
      const fe = e as FeroError
      w.answer = { done: false, code: fe.code }
      this.#refused(name, key, fe.code)
      this.#history.answerWrite(op, { done: false, code: fe.code, outcome: fe.outcome, reason: fe.reason })
      if (fe.code === 'conflict' && fe.current !== undefined) {
        this.#see(row, fe.current)
        this.saw(name, key, fe.current)
      }
    })
  }

  /** On `methods`, a plain write to `totals` ended `code`: `methods-only` (`write-surface.14`), or with no answer in time. */
  #refused(name: string, key: string, code: string): void {
    if (this.#calling === null || name !== CALLED || code === 'methods-only' || code === 'timeout' || code === 'unknown') return
    this.fault ??= `monitor: methods-only: client ${this.#process}: a plain write to ${name} row ${key} told ${code}`
  }

  /**
   * On `churn`, before the heal (`TakeAway`): from the first tick at which client 0's hold of row
   * `p3` is away, `p3` is retired; client 1 removes it once, at its first tick at which the hold is
   * away and no app's write to `p3` waits for its answer.
   */
  #take(t: TakeAway): void {
    const away = t.away()
    if (away) t.retired = true
    if (this.#index !== 1 || !away || t.made || t.apps.some((a) => a.waitsOn('orders', PART_LINK))) return
    const f = this.#opened.get('orders')
    if (f === undefined) return
    t.made = true
    this.#send(f, 'orders', PARTS.indexOf(PART_LINK), undefined, [], null)
  }

  /** Whether a write of this app's to row `key` of `name` waits for its answer. */
  waitsOn(name: string, key: string): boolean {
    return this.#writes.some((w) => w.resource === name && this.#key(w.part) === key && !w.handle.settled)
  }

  /** A read of a drawn row, with a chance of 50 in 1,000, while none waits. */
  #read(): void {
    if (this.#reading !== null || !this.#reads.chance(50)) return
    const name = this.#plain[this.#reads.below(this.#plain.length)] as string
    this.#readRow(name, PARTS[this.#reads.below(PARTS.length)] as string)
  }

  #readRow(name: string, key: string): void {
    const f = this.#opened.get(name)
    if (f === undefined || this.#reading !== null) return
    const op = this.#history.invokeRead({ process: this.#process, resource: name, row: key, slot: slotOfText(key), floor: this.seen(name, key) })
    this.#reading = op
    const lens = f.data as Record<string, { get(): Promise<unknown> }>
    ;(lens[key] as { get(): Promise<unknown> }).get().then((value) => {
      this.#reading = null
      this.#history.answerRead(op, { ok: true, value })
    }, (e: unknown) => {
      this.#reading = null
      if (!this.#inside(e, `a read of ${name} row ${key}`)) return
      this.#history.answerRead(op, { ok: false, code: (e as FeroError).code })
    })
  }

  /**
   * M-inside: a rejection the app reads is a FeroError, its code not of block 140, its outcome
   * `refused` or `unknown`, its hint a text that is not empty. Gives whether it is one.
   */
  #inside(e: unknown, what: string): boolean {
    const fe = e instanceof FeroError ? e : null
    const red = insideFault(this.#process, { isFeroError: fe !== null, code: fe?.code, outcome: fe?.outcome, hint: fe?.hint, text: String(e) }, what)
    if (red !== null) this.fault ??= red
    return fe !== null
  }

  /**
   * M-ryw: a write told `done` where a selection here holds its row finds that selection's place
   * at or past its version, and the cursor of the link app code holds over the row too (client
   * 0's whole link, or client 1's partition link on its row), as app code reads it: a whole
   * link's place at the seed's end, beside the log.
   */
  #ryw(name: string, key: string, v: Parts): void {
    const slot = slotOfText(key)
    const held = this.#client.reads.heldAt(name, slot, key)?.at ?? null
    const over = name !== 'orders' ? null : this.#index === 0 && !this.#wholeGone ? this.#link : key === PART_LINK ? this.#part : null
    // A link app code holds only once its first call has run: before its picture, `h.cursor` is
    // `not-ready` (`connect.2`), and another selection may already hold the row (a `get`'s read).
    const called = over === this.#link ? this.#connect === 'called' : this.#partConnect === 'called'
    if (held === null) return
    const done = { process: this.#process, resource: name, row: key, at: this.#history.at, version: v }
    let red = rywFault(done, 'the selection holding it', held)
    if (over !== null && called) {
      try {
        const place = placeOfCursor(over.cursor)
        if ('slot' in place) red ??= rywFault(done, 'the partition link\'s cursor', place.slot === slot ? place.at : undefined)
        else this.#history.dones.push({ ...done, place })
      } catch (e) {
        red ??= new MonitorRed('M-ryw', this.#process, null, `a held link's cursor does not read: ${e instanceof Error ? e.message : String(e)}`)
      }
    }
    if (red !== null) this.fault ??= red.message
  }

  /**
   * A callback of client 0's whole link or client 1's partition link: its rows, diff, time and
   * place, in the history.
   */
  #callback(name: string, part: string | null, value: unknown, c: Commit): void {
    const diff = c.diff.map((e) => ({ type: e.type, key: e.key, row: e.row, prev: e.prev, version: e.version }))
    this.#history.callback({ process: this.#process, resource: name, part, first: c.first, time: c.time, place: placeOfCursor(c.cursor), rows: rowsOf(part, value), diff })
    for (const e of c.diff) if (e.version !== undefined) this.saw(name, e.key, e.version)
  }

  /** Each link's last state, after the heal, for M-rows (2.16). */
  finals(): Final[] {
    const out: Final[] = []
    for (const [link, part] of [[this.#link, null], [this.#part, PART_LINK]] as const) {
      if (link === null) continue
      out.push({ process: this.#process, resource: 'orders', part, rows: rowsOf(part, link.value), place: placeOfCursor(link.cursor) })
    }
    return out
  }

  /** On `churn`, client 0's second whole link on `orders`: made, then disconnected once it has called. */
  #second: { link: Link, called: boolean } | 'done' | null = null
  /** On `churn`, whether client 0 disconnected its whole link, leaving its link on row `p3`. */
  #wholeGone = false
  /** Told when the app ends its last link on a selection of `orders`, the whole (null) or a row, so its next SUB starts it anew. */
  onEnd: ((resource: string, part: string | null) => void) | null = null
  /** On `churn`, client 0's second link on row `p3`, beside its first, so a run calls two links of one selection. */
  #twin: Link | null = null

  /**
   * On `churn`, client 0's links on `orders` (`orders`): once its
   * whole has called, a link on row `p3` inside it, which sends no SUB of its own (`selection.4`);
   * then, drawn, a second whole link, which sends none either and is disconnected at once
   * (`hold.1`); then, drawn, its first whole disconnected, so that row's link subscribes from the
   * whole's place (`selection.5`).
   */
  #hold(d: Draw): void {
    if (this.#connect !== 'called') return
    const f = this.#opened.get('orders') as Opened
    // A second link on row `p3` once the first has called: no SUB (`hold.1`), no draw.
    if (this.#partConnect === 'called' && this.#twin === null) {
      this.#twin = (f.data as Record<string, { connect(fn: (value: unknown, c: Commit) => void): Link }>)[PART_LINK]?.connect(() => {}) ?? null
    }
    if (this.#partConnect === 'none') this.#connectPart(f)
    else if (this.#partConnect !== 'called') return
    else if (this.#second === null) {
      if (!d.chance(50)) return
      const second: { link: Link, called: boolean } = { link: null as unknown as Link, called: false }
      second.link = (f.data as { connect(fn: (value: unknown, c: Commit) => void): Link }).connect(() => { second.called = true })
      this.#second = second
    } else if (this.#second !== 'done') {
      if (!this.#second.called) return
      ;(this.#second.link as unknown as { disconnect(): void }).disconnect()
      this.#second = 'done'
    } else if (!this.#wholeGone && this.#link !== null && d.chance(20)) {
      ;(this.#link as unknown as { disconnect(): void }).disconnect()
      this.onEnd?.('orders', null)
      this.#link = null
      this.#wholeGone = true
    }
  }

  /**
   * On `churn`, before the heal, client 1's row link on `p3`, once it has called, ended and made
   * again with a chance of 20 in 1,000 a tick, so more of its SUBs reach a server whose group is
   * not loaded yet or that cannot serve them yet.
   */
  #cycle(d: Draw): void {
    if (this.#partConnect !== 'called' || !d.chance(20)) return
    ;(this.#part as unknown as { disconnect(): void }).disconnect()
    this.onEnd?.('orders', PART_LINK)
    this.#part = null
    this.#connectPart(this.#opened.get('orders') as Opened)
  }

  /** The link on `orders` row `p3`: client 1's, and on `churn` client 0's inside its whole. */
  #connectPart(f: Opened): void {
    const row = (f.data as Record<string, { connect(fn: (value: unknown, c: Commit) => void): Link }>)[PART_LINK]
    this.#partConnect = 'made'
    this.#part = row?.connect((value, c) => {
      this.#partConnect = 'called'
      this.#history.timed(() => this.#callback('orders', PART_LINK, value, c))
    }) ?? null
  }

  #open(name: string): void {
    this.#opening++
    // With no servers given, it finds them through the world's directory (spec/HEAL.md 5.1).
    // Client 0 says that rows are in groups; client 1 learns it (spec/GROUPED.md 2.2).
    const rows = this.#index === 0 && GROUPED.includes(name) ? { rows: 'grouped' as const } : {}
    open(name, { ...this.keys, ...rows, ...(this.#hosts.length === 0 ? {} : { hosts: this.#hosts }) }).then((f) => {
      this.#opening--
      this.#opened.set(name, f)
      if (this.#still === null && this.#index === 0 && name === 'orders') {
        this.#connect = 'made'
        this.#link = (f.data as { connect(fn: (value: unknown, c: Commit) => void): Link }).connect((value, c) => {
          this.#connect = 'called'
          this.#history.timed(() => this.#callback(name, null, value, c))
        })
      } else if (this.#still === null && this.#index === 1 && name === 'orders') {
        this.#connectPart(f)
      }
    }, (e: unknown) => {
      this.#opening--
      // Through the directory, a refused open is `directory`'s (2) too (spec/HEAL.md 5.1).
      this.fault ??= `${this.#hosts.length === 0 ? 'monitor: directory: (2) ' : ''}the open of ${name} failed: ${e instanceof Error ? e.message : String(e)}`
    })
  }

  #see(row: string, version: string): void {
    const k = this.#known.get(row)
    if (k?.last === version) return
    this.#known.set(row, { last: version, before: k?.last ?? null })
  }

  /** The highest version of a row the client was handed, or null. */
  seen(name: string, key: string): Parts | null { return this.#seen.get(`${name}/${key}`) ?? null }

  /** A version of a row the client was handed, for M-mono's floor: the highest kept. */
  saw(name: string, key: string, version: string): void {
    const id = `${name}/${key}`
    const v = readVersionText(version)
    const seen = this.#seen.get(id)
    if (seen === undefined || past(v, seen)) this.#seen.set(id, v)
  }

  /**
   * Whether the last step may have left a reaction to run: an open, a write's answer, or a
   * connect's first call, which the client queues as a microtask once its picture is in.
   */
  started(): boolean {
    return this.#opening > 0 || this.#connect === 'made' || this.#partConnect === 'made' || this.#reading !== null || this.#writes.some((w) => w.answer === null && w.handle.settled) ||
      this.#calls.some((c) => !c.read && c.handle.settled) || this.#beside().some((x) => x.started())
  }

  /** What it does beside its own writes, reads and calls. */
  #beside(): readonly (Reads | Judges | Rooms | Pasts | StockClient)[] { return [this.reads, this.judges, this.rooms, this.pasts, this.stock].filter((x) => x !== null) }

  /** What the heal still waits for of that, or of its links; null with none. */
  #waits(): string | null {
    for (const x of this.#beside()) {
      const what = x.unsettled()
      if (what !== null) return what
    }
    return this.notReady()
  }

  /**
   * Every open resolved, every write ended, no read waits and client 0's whole link is ready:
   * none to wait for. M-finish reads the link's readiness after the heal: a link
   * lost late in a seed sends its SUB again, and its picture may still be on its way.
   */
  settled(): boolean {
    return this.#opening === 0 && this.#asked && this.#reading === null && this.#writes.every((w) => w.handle.settled) && this.#calls.every((c) => c.read) && this.#waits() === null
  }

  /** What is still open, for a seed that does not settle. */
  unsettled(): string | null {
    if (!this.#asked) return 'its opens not made'
    // Through the directory, an open that never resolves is `directory`'s (2) (spec/HEAL.md 5.1).
    if (this.#opening > 0) return `${this.#hosts.length === 0 ? 'monitor: directory: (2) ' : ''}${this.#opening} open not resolved`
    if (this.#reading !== null) return `a read of ${this.#reading.resource} row ${this.#reading.row} not answered`
    const w = this.#writes.find((x) => !x.handle.settled)
    if (w !== undefined) return `a write to ${w.resource} row ${this.#key(w.part)} not answered`
    const c = this.#calls.find((x) => !x.read)
    if (c !== undefined) return `a call of ${c.method} on ${CALLED}.${PARTS[c.part]} not ended (call-ends)`
    return this.#waits()
  }

  /**
   * The writes told `done`, those `keep` keeps in `full_acked`'s bytes: a name, a row key and a
   * version each. Gives how many were told `done`, and how many of those it handed.
   */
  acked(w: Writer, keep: Keep): { done: number, handed: number } {
    let done = 0
    let handed = 0
    for (const x of this.#writes) {
      if (x.answer === null) throw new Error(`a write to ${x.resource} row ${this.#key(x.part)} ended and its answer was never read`)
      if (!x.answer.done) continue
      done++
      if (x.value === undefined) continue
      const v = readVersionText(x.answer.version)
      if (!keep(x.resource, this.#key(x.part), v)) continue
      putText(w, x.resource)
      putSteps(w, [this.#key(x.part)])
      putPosition(w, v.epoch, v.seq)
      handed++
    }
    return { done, handed }
  }

  /** Client 0's whole link or client 1's partition link, when it is not ready after the heal: M-finish. */
  notReady(): string | null {
    if (this.#still !== null || this.#index > 1 || !this.#opened.has('orders')) return null
    const [link, what] = this.#index === 0 && !this.#wholeGone ? [this.#link, 'whole link on orders'] : [this.#part, `link on orders row ${PART_LINK}`]
    if (link === null) return `its ${what} was never made`
    try {
      void link.value
      return null
    } catch (e) {
      return `its ${what} is not ready after the heal: ${e instanceof Error ? e.message : String(e)}`
    }
  }

  tally(t: Tally): void {
    for (const x of this.#writes) {
      t.writes++
      if (x.answer?.done === true) t.done++
      else t.refused++
    }
  }
}

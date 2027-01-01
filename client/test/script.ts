// The scripted server (client DESIGN 5.3): test code that drives one Client as its driver would,
// and plays the servers it links to. It reads the client's frames with the client's own codec and writes
// HELLO and ANSWER with it. Product code never imports it (wall 1).
//
// Three members, a, b and c, peer ids 1, 2 and 3, hold two groups: group 0 holds slots 0 to
// 2,047 and is led by a; group 1 holds the rest and is led by b. By itself the script answers
// a hint with that layout, a write `done` at its slot's next version, and a call `done` with
// the method's name; a test turns any of these off and answers as it says, with `reply`.
//
// It plays the live link's servers too (client DESIGN 5.3). For each resource it keeps the rows,
// each slot's last sequence and the batches, one per write it answered `done` and one per
// `commit` a test makes. By itself it answers a `SUB` in state mode: an empty cursor by one
// `SNAP` part, its place every slot of the group (the partition's slot, for selector 2); a
// cursor by the batches past it, with no picture (from the batch at the cursor, with
// `overlap`); a one-time read by its picture and `END end`; a picture cut by `END backpressure`
// after its first part, while `cuts` says. Each batch committed after that goes to each live subscription as a `DELTA` of one
// run, after the write's `ANSWER` in the same flush. A test turns these off (`auto.subs`,
// `auto.deltas`) and writes its own `SNAP`, `DELTA` and `END` with `snap`, `delta` and `end`.
// It keeps each `CREDIT` the client sends (`credits`) and paces nothing by it.
//
// It plays the directories too (spec/HEAL.md 2.13): a link to an address in `directories` is
// answered with a directory's HELLO, and each `LOOKUP` with a `LISTING` of what `listed` names
// for the name, unless `auto.listings` is off; a test writes its own with `listing`.
import assert from 'node:assert/strict'
import { Client } from '../src/client.ts'
import { type Drained } from '../src/link.ts'
import { FeroError } from '../src/error.ts'
import { type Opened, open } from '../src/index.ts'
import type { OpenOptions } from '../src/types.ts'
import { type Resource } from '../src/opens.ts'
import { NOT_NOW_MS } from '../src/route.ts'
import { type Waits } from '../src/silence.ts'
import { Reader, Writer } from '../src/codec/num.ts'
import { ASK, CREDIT, END, HEAD, HELLO, LISTING, LOOKUP, MAGIC, PING, SUB, VERSION, beginFrame, beginMessage, endMessage, readFrame, sealFrame } from '../src/codec/frame.ts'
import { putText, readText } from '../src/codec/text.ts'
import { RENDEZVOUS } from '../src/find.ts'
import { crc32, crcUpdate } from '../src/codec/crc.ts'
import { type Hello, putHello, readHello, readPing } from '../src/codec/link.ts'
import { type Ask, type AskItem, encodeAskItem, readAsk } from '../src/codec/ask.ts'
import { BACKPRESSURE, DONE, END_CODE, RETRY } from '../src/codec/code.ts'
import { type Answer, type CheckAnswer, GROUPED, ROWS, type Shape, hasCurrent, hasRetry, hasWhere } from '../src/codec/answer.ts'
import { slotOfStep, slotOfText } from '../src/codec/slot.ts'
import { type Change, type Step } from '../src/codec/change.ts'
import { type LogRecord } from '../src/codec/record.ts'
import { type Parts, putPosition } from '../src/codec/version.ts'
import { type EntryAt, type SlotAt } from '../src/codec/cursor.ts'
import { type End as EndMsg, type Sub as SubMsg, LOG_READ, ONE_READ, PARTITION, STATE, WHOLE, putEnd, readEnd, readSub } from '../src/codec/flow.ts'
import { TICK_MS } from '../src/net.ts'
import { hex } from './bytes.ts'
import { type DeltaOut, type SnapOut, putAnswer, putDelta, putPing, putSnap, type DropAsk, readCredit, readDropAsk } from './server-half.ts'

export const PROJECT = 'shop'
export const MEMBERS = ['a', 'b', 'c'] as const

/** 16 bytes, each `n`. */
export const id16 = (n: number): Uint8Array => new Uint8Array(16).fill(n)

/** The layout the script answers a check with, its leaders given as member indexes. Its resource id is replaced by the name's own (Script.idOf). */
export const layout = (lead0 = 0, lead1 = 1): CheckAnswer => {
  const members = MEMBERS.map((address, i) => ({ peer: BigInt(i + 1), id: id16(i + 1), address }))
  return {
    resource: id16(0x5e), version: 1, incarnation: 1,
    layout: [{ first: 0, len: 2048, group: 0 }, { first: 2048, len: 2048, group: 1 }],
    groups: [{ number: 0, incarnation: 1, members, leader: lead0 }, { number: 1, incarnation: 1, members, leader: lead1 }],
    shape: ROWS,
  }
}

/** The group a slot is in, under `layout()`. */
export const groupOfSlot = (slot: number): number => (slot < 2048 ? 0 : 1)

/** The first key `k0`, `k1`, ... whose slot is in `group`, past `skip` such keys. */
export const keyIn = (group: number, skip = 0): string => {
  for (let i = 0, seen = 0; ; i++) {
    const k = `k${i}`
    if (groupOfSlot(slotOfText(k)) === group && seen++ === skip) return k
  }
}

/** Another key of `k`'s slot, so its row's asks share `k`'s numbers and no more. */
export const slotMate = (k: string): string => {
  for (let i = 0; ; i++) if (slotOfText(`x${i}`) === slotOfText(k)) return `x${i}`
}

/** A row the script's servers hold: its key's steps, two with its rows in groups. */
export interface HeldRow { key: Step[], version: Parts, value: unknown }

/** One batch a group committed: its entry's index, its writer time, in milliseconds since 1970, and its records with their slots. */
export interface Batch { group: number, index: number, time: number, recs: { slot: number, rec: LogRecord }[] }

/** One resource on the script's servers: its rows, each slot's last sequence, its batches. */
export class Book {
  readonly rows = new Map<string, HeldRow>()
  readonly seq = new Map<number, number>()
  readonly batches: Batch[] = []
}

/** A subscription the script's servers hold: its link, its `SUB` as read, and where it stands. */
export interface ServerSub { link: number, address: string, sub: SubMsg, book: Book, live: boolean, ended: boolean, lastTime: number | null }

/** The writer time of the script's batches: milliseconds since 1970, from its clock. */
export const EPOCH_MS = 1_700_000_000_000

const NONE = new Uint8Array(0)

/** A row's name in its book: its key's steps, as text. */
export const nameOf = (rows: readonly Step[]): string => rows.map(String).join('\n')

/** A room write as a leader logs it: a remove of each row it leaves out, then a set of each it gives. */
const roomOf = (book: Book, { rows: [room], value }: Change): Change[] => {
  const to = (value ?? {}) as Record<string, unknown>
  const had = [...book.rows.values()].filter((r) => r.key[0] === room && !((r.key[1] as string) in to))
  return [...had.map((r): Change => ({ type: 'remove', rows: [...r.key], path: [], at: null, value: undefined })),
    ...Object.entries(to).map(([k, v]): Change => ({ type: 'update', rows: [room as Step, k], path: [], at: null, value: v }))]
}

/** A row with `change` applied, as a server applies it: a whole row or one field, copied along the path. */
const applied = (row: unknown, path: readonly Step[], type: Change['type'], value: unknown): unknown => {
  if (path.length === 0) return type === 'remove' ? undefined : value
  const base = row !== null && typeof row === 'object' ? { ...(row as Record<string, unknown>) } : {}
  const [first, ...rest] = path
  const k = String(first)
  const next = applied(base[k], rest, type, value)
  if (next === undefined) delete base[k]
  else base[k] = next
  return base
}

/** One ASK the script was sent: the link, its server, and the ask as read. */
export interface Got { link: number, address: string, ask: Ask, answered: boolean }

/** One ask to remove a table (spec/DROP.md 2): the table's id, and the time the client still waits. */
export interface GotDrop extends DropAsk { link: number, address: string, answered: boolean }

/** One LOOKUP the script's directories were sent. */
export interface Lookup { link: number, address: string, number: number, name: string }

/** One server's end of one link. */
interface End { address: string, up: boolean, closed: boolean, hello: Hello | null, out: Writer, waiting: boolean }

/** An answer's fields a test gives; the rest default by its code. */
export type Reply = Partial<Omit<Answer, 'ask'>>

export interface ScriptOptions {
  /** The client's project; the server's HELLO names `PROJECT` unless `serverProject` says. */
  project?: string
  serverProject?: string
  /**
   * Whether the client holds its lease (client DESIGN 2.7): off unless asked, so a row that is
   * not about the lease sees only its own asks.
   */
  lease?: boolean
  /** The client's `session.ms`, given by a subclass of the step object, as no option names it (V5-61). */
  sessionMs?: number
  /** The times by which the client asks a silent link and leaves it (silence.ts): none unless given. */
  silence?: Waits
  /** The resources whose log holds its rows in groups, as their check's answer says (spec/GROUPED.md). */
  grouped?: readonly string[]
  /** Extra options for the client as plain JavaScript gives them, past its types (for a row on an option it ignores). */
  untyped?: Record<string, unknown>
}

/** The step object with a span of its own for `session.ms`, as the world's clients and the tests' have it. */
export const spanned = (sessionMs: number | undefined): typeof Client => class extends Client {
  protected override sessionMs(): number { return sessionMs ?? super.sessionMs() }
}

/** A position's bytes, as a batch's answer lists each item's version (SHAPES 3). */
export const positionBytes = (epoch: number, seq: number): Uint8Array => {
  const w = new Writer(16)
  putPosition(w, epoch, seq)
  return w.copy()
}
export class Script {
  readonly client: Client
  /** Whether the script answers each kind by itself. */
  readonly auto = { hello: true, hints: true, writes: true, calls: true, subs: true, deltas: true, listings: true }
  /** Addresses whose dial fails at once, and those whose dial never comes up. */
  readonly refuse = new Set<string>()
  readonly hold = new Set<string>()
  /** The servers that are frozen: a dial comes up, since the system takes it, and no word is read or sent. */
  readonly frozen = new Set<string>()
  /** The check's answer a hint gets, and the names whose check fails `wrong-cluster`. */
  check: CheckAnswer = layout()
  /** The check's answer the server at an address gives in place of `check`. */
  readonly checkAt = new Map<string, CheckAnswer>()
  /** How each resource's log holds its rows, as its check's answer says, where not as plain rows. */
  readonly shapes = new Map<string, Shape>()
  readonly wrongCluster = new Set<string>()
  /** The servers whose every check fails `wrong-cluster`, is told `retry`, or names another id. */
  readonly wrongAt = new Set<string>()
  readonly earlyAt = new Set<string>()
  readonly otherIdAt = new Set<string>()
  /** The addresses the script plays a directory at, and what each lists for a name: none unless named. */
  readonly directories = new Set<string>([RENDEZVOUS])
  readonly listed = new Map<string, string[]>()
  /** Every LOOKUP sent, in order. */
  readonly lookups: Lookup[] = []
  /** Every ASK sent, in order; every frame the client sealed; every drain; every link closed. */
  readonly got: Got[] = []
  /** Every ask to remove a table, in order. A test answers each. */
  readonly drops: GotDrop[] = []
  /** Every ask for the id of the table to remove, in order: answered as a check is. */
  readonly named: GotDrop[] = []
  readonly frames: { link: number, address: string, bytes: Uint8Array }[] = []
  readonly drains: Drained[] = []
  readonly closed: number[] = []
  /** The client's faults, as its fault sink took them. */
  readonly faults: unknown[] = []
  /** What app code's callbacks threw, as the client's printer took them. */
  readonly printed: unknown[] = []
  /** The lines the client said in its own words (`connect.wait`'s, `link-ends.6`'s). */
  readonly said: string[] = []
  /** Every `SUB` the client sent, in order, as the servers hold it. */
  readonly subs: ServerSub[] = []
  /** Every `END` the client sent, in order. */
  readonly ends: { link: number, address: string, end: EndMsg }[] = []
  /**
   * Every `CREDIT` the client sent, in order (spec/SURFACE.md 5.19 picks 1 and 6): its sub number
   * (0: its link's), its bytes, and how many `SUB`s its link had carried before it.
   */
  readonly credits: { link: number, address: string, sub: number, bytes: number, subs: number }[] = []
  /** Every `PING` the client sent, in order, each with its clock, answered with one while its server is not frozen. */
  readonly pings: { link: number, address: string, clock: number, at: number }[] = []
  /** The epoch of the versions the servers give, and of the entries of their logs. */
  epoch = 0
  /** The last entry of each group's log, which every resource shares. */
  readonly entry = [0, 0]
  /**
   * Whether a resume starts at the batch that holds a record at its cursor, as flow's may: it
   * sends whole batches from its ring, so the records at the cursor come again (2.8).
   */
  overlap = false
  /**
   * How many pictures to come are cut after their first part by `END backpressure`, as a
   * slow link is cut (`subscribe.31`; the client page's 2.10).
   */
  cuts = 0
  now = 0
  /** Whether a wake drains the client a microtask later, as `queueMicrotask` does live. */
  drive = true
  #woken = false
  #queued = false
  readonly #ends = new Map<number, End>()
  readonly #books = new Map<string, Book>()
  readonly #ids = new Map<string, number>()
  readonly #serverProject: string

  constructor(opts: ScriptOptions = {}) {
    this.#serverProject = opts.serverProject ?? PROJECT
    for (const name of opts.grouped ?? []) this.shapes.set(name, GROUPED)
    this.client = new (spanned(opts.sessionMs))({
      project: opts.project ?? PROJECT,
      wake: () => {
        this.#woken = true
        // As a live driver does: one drain at the turn's end (client DESIGN 2.1).
        if (this.drive && !this.#queued) {
          this.#queued = true
          queueMicrotask(() => {
            this.#queued = false
            this.pump()
          })
        }
      },
      fault: (_link, e) => { this.faults.push(e) },
      print: (_where, e) => { this.printed.push(e) },
      say: (line) => { this.said.push(line) },
      now: 0,
      lease: opts.lease === true,
      ...(opts.silence === undefined ? {} : { silence: opts.silence }),
      ...opts.untyped,
    })
  }

  /** Whether the client asked for a drain since the last. */
  get woken(): boolean { return this.#woken }

  /** The address of link `id`. */
  address(id: number): string { return (this.#ends.get(id) as End).address }

  /** The link the client dialed to `address`, the latest. */
  linkTo(address: string): number {
    let id = -1
    for (const [k, e] of this.#ends) if (e.address === address) id = k
    return id
  }

  /** Drains the client while it asks: dials come up, frames are read and answered, as `auto` says. */
  pump(max = 100): void {
    for (let i = 0; i < max && this.#woken; i++) {
      this.#woken = false
      this.turn()
    }
  }

  /** One drain, whether or not the client asked for it. */
  turn(): Drained {
    const d = this.client.drain()
    this.drains.push(d)
    for (const c of d.close) {
      this.closed.push(c.link)
      const end = this.#ends.get(c.link)
      if (end !== undefined) end.closed = true
    }
    for (const x of d.dial) {
      const end: End = { address: x.address, up: false, closed: false, hello: null, out: new Writer(64), waiting: false }
      this.#ends.set(x.link, end)
      if (this.refuse.has(x.address)) {
        end.closed = true
        this.client.down(x.link)
      }
      else if (!this.hold.has(x.address)) this.up(x.link)
    }
    for (const f of d.frames) this.#read(f.link, f.bytes)
    this.flush()
    return d
  }

  /** The server drops link `link`: the client is told it is down. */
  drop(link: number): void {
    const end = this.#ends.get(link)
    if (end !== undefined) end.closed = true
    this.client.down(link)
  }

  /** A held dial comes up. */
  up(link: number): void {
    const end = this.#ends.get(link)
    if (end === undefined) return
    end.up = true
    this.client.up(link)
  }

  /**
   * The client's time moves on by `ms`; then it is pumped. A tick that asks for a drain is one
   * `due()` named, or one a `CREDIT` waits for, which counts ticks and not time: a shell that
   * ticks the client only when it is due would miss any other.
   */
  tick(ms: number): void {
    this.now += ms
    const [woken, due] = [this.#woken, this.client.due()]
    this.client.tick(this.now)
    if (this.#woken && !woken && (due === null || due > this.now + TICK_MS)) throw new Error(`the tick at ${this.now} asked for a drain, and due() named ${due}`)
    this.pump()
  }

  /** Two ticks: the first finds the frees since the tick before, the second none, so the `CREDIT` that waits goes. */
  quiet(): void {
    this.tick(TICK_MS)
    this.tick(TICK_MS)
  }

  #read(link: number, bytes: Uint8Array): void {
    const end = this.#ends.get(link)
    if (end === undefined) throw new Error(`the script got a frame on link ${link}, which it never saw dialed`)
    this.frames.push({ link, address: end.address, bytes })
    for (const m of readFrame(bytes).messages) if (m.verb === PING) this.pings.push({ link, address: end.address, clock: readPing(m.flags, m.body).clock, at: this.now })
    if (this.frozen.has(end.address)) return
    if (this.directories.has(end.address)) return this.#directory(link, end, bytes)
    for (const m of readFrame(bytes).messages) {
      if (m.verb === HELLO) {
        if (end.hello !== null) throw new Error('the client sent a second HELLO')
        end.hello = readHello(m.body)
        if (this.auto.hello) this.hello(link)
        continue
      }
      if (m.verb === SUB || m.verb === END || m.verb === CREDIT) {
        if (end.hello === null) throw new Error('the client sent a live link\'s message before its HELLO')
        if (m.verb === SUB) this.#sub(link, end, readSub(m.flags, m.body))
        else if (m.verb === END) this.#unsub(link, end, readEnd(m.flags, m.body))
        else this.credits.push({ link, address: end.address, ...readCredit(m.body), subs: this.subs.filter((x) => x.link === link).length })
        continue
      }
      if (m.verb === PING) {
        if (end.hello === null) throw new Error('the client sent a PING before its HELLO')
        putPing(end.out, { clock: EPOCH_MS + this.now, draining: false, retiring: false })
        end.waiting = true
        continue
      }
      if (m.verb !== ASK) throw new Error(`the client sent verb ${m.verb}`)
      if (end.hello === null) throw new Error('the client sent an ASK before its HELLO')
      const drop = readDropAsk(m.body)
      if (drop !== null) {
        const got: GotDrop = { link, address: end.address, ...drop, answered: false }
        if (drop.ask.check === null) this.drops.push(got)
        else {
          this.named.push(got)
          this.#checked(got, drop.ask.check.name)
        }
        continue
      }
      const got: Got = { link, address: end.address, ask: readAsk(m.flags, m.body), answered: false }
      this.got.push(got)
      this.#auto(got)
    }
  }

  /** A frame on a directory link: the client's HELLO, of role 3, then its LOOKUPs. */
  #directory(link: number, end: End, bytes: Uint8Array): void {
    for (const m of readFrame(bytes).messages) {
      if (m.verb === HELLO) {
        if (end.hello !== null) throw new Error('the client sent a second HELLO')
        end.hello = readHello(m.body)
        assert.equal(end.hello.role, 'directory', 'a directory link\'s HELLO names role 3')
        if (this.auto.hello) this.hello(link, { project: '', role: 'directory', member: new Uint8Array(16) })
        continue
      }
      if (m.verb !== LOOKUP) throw new Error(`the client sent verb ${m.verb} on a directory link`)
      if (end.hello === null) throw new Error('the client sent a LOOKUP before its HELLO')
      const r = new Reader(m.body)
      const number = r.varint()
      assert.equal(r.u8(), 1, 'a client looks up a resource')
      const name = readText(r)
      assert.ok(r.done())
      this.lookups.push({ link, address: end.address, number, name })
      if (this.auto.listings) this.listing(link, number, this.listed.get(name) ?? [])
    }
  }

  /** Puts a directory's LISTING of `addresses` for lookup `number` on link `link`, for the next flush. */
  listing(link: number, number: number, addresses: readonly string[]): void {
    const end = this.#ends.get(link) as End
    const at = beginMessage(end.out, LISTING, 0)
    end.out.varint(number)
    end.out.u8(1)
    end.out.varint(addresses.length)
    for (const a of addresses) putText(end.out, a)
    endMessage(end.out, at)
    end.waiting = true
  }

  /** The servers answer `g`, a check of the table `name`, or of no table. */
  #checked(g: Got | GotDrop, name: string | null): void {
    if (!this.auto.hints) return
    if (name !== null && (this.wrongCluster.has(name) || this.wrongAt.has(g.address))) this.reply(g, { code: 124 })
    else this.reply(g, { code: this.earlyAt.has(g.address) ? RETRY : 0 })
  }

  #auto(g: Got): void {
    const a = g.ask
    if (a.kind === 'hint') this.#checked(g, a.check?.name ?? null)
    else if (a.kind === 'write' && this.auto.writes) {
      const item = a.item
      if (item === null) {
        this.reply(g, { code: 0, version: { epoch: 0, seq: this.nextSeq(slotOfAsk(a), a.resource) } })
        return
      }
      // A bare mark's done carries no version (SHAPES 7.5 field 4).
      if (item.kind === 'mark') {
        this.reply(g, { code: 0 })
        return
      }
      // A write done commits as one batch of one record, whose DELTA follows the ANSWER; a
      // batch's writes as one batch of a record each, answered with its list (spec/SURFACE.md
      // 5.8 pick 2): an entry an item, its version's bytes, no op's result.
      const book = this.bookOf(a.resource)
      const more = (a.more ?? []).map((x) => (x.kind === 'write' ? x.write.change : null)).filter((c) => c !== null)
      const batch = this.#record(book, [...(item.write.room === true ? roomOf(book, item.write.change) : [item.write.change]), ...more])
      const seqs = batch.recs.map((r) => (r as { rec: LogRecord }).rec.seq)
      const last = seqs.at(-1) as number
      this.reply(g, more.length === 0 ? { code: 0, version: { epoch: this.epoch, seq: last } }
        : { code: 0, version: { epoch: this.epoch, seq: last }, result: { value: seqs.map((seq) => [positionBytes(this.epoch, seq)]) } })
      this.#fanOut(book, batch)
    } else if (a.kind === 'call' && this.auto.calls) {
      this.reply(g, { code: 0, result: { value: `${a.call?.method}:ok` } })
    }
  }

  /**
   * The resource id the script gives the name `name`: each name its own, 0x5e for `orders`, so an
   * ask that carries another resource's id is seen.
   */
  idOf(name: string): Uint8Array {
    let n = this.#ids.get(name)
    if (n === undefined) {
      n = name === 'orders' ? 0x5e : 0x60 + this.#ids.size
      this.#ids.set(name, n)
    }
    return id16(n)
  }

  /** The table of `name` was removed and made again: another id (spec/DROP.md 3). */
  anew(name: string): void { this.#ids.set(name, 0x80 + this.#ids.size) }

  /** The next sequence in `slot` (3.1: a slot's own count), of the resource `id`, `orders` unless given. */
  nextSeq(slot: number, id: Uint8Array = this.idOf('orders')): number {
    const book = this.bookOf(id)
    const n = (book.seq.get(slot) ?? 0) + 1
    book.seq.set(slot, n)
    return n
  }

  // ---- The live link's servers (2.14 pick 4) ----

  /** The book of the resource whose id is `id`. */
  bookOf(id: Uint8Array): Book {
    const at = hex(id)
    let b = this.#books.get(at)
    if (b === undefined) {
      b = new Book()
      this.#books.set(at, b)
    }
    return b
  }

  /** The book of the resource named `name`. */
  book(name = 'orders'): Book { return this.bookOf(this.idOf(name)) }

  /**
   * A batch of `changes`, all of one group, committed on the resource `name`, as another
   * writer's would be: each change takes its slot's next sequence. Each live subscription gets
   * it as a `DELTA` at once, unless `auto.deltas` is off. Its writer time is the script's clock.
   */
  commit(changes: readonly Change[], name = 'orders'): Batch {
    const book = this.book(name)
    const batch = this.#record(book, changes)
    this.#fanOut(book, batch)
    this.flush()
    return batch
  }

  /** `commit` of whole rows: `{ key: value }`, a remove where the value is undefined. */
  put(rows: Readonly<Record<string, unknown>>, name = 'orders'): Batch {
    return this.commit(Object.entries(rows).map(([k, v]) => ({ type: v === undefined ? 'remove' : 'update', rows: [k], path: [], at: null, value: v })), name)
  }

  #next(group: number): number { return (this.entry[group] = (this.entry[group] as number) + 1) }

  #record(book: Book, changes: readonly Change[]): Batch {
    if (changes.length === 0) throw new Error('a batch of no change')
    const group = groupOfSlot(slotOfStep(changes[0]!.rows[0] as Step))
    const batch: Batch = { group, index: this.#next(group), time: EPOCH_MS + this.now, recs: [] }
    for (const change of changes) {
      const slot = slotOfStep(change.rows[0] as Step)
      if (groupOfSlot(slot) !== group) throw new Error('a batch of two groups')
      const seq = (book.seq.get(slot) ?? 0) + 1
      book.seq.set(slot, seq)
      const k = nameOf(change.rows)
      const row = applied(book.rows.get(k)?.value, change.path, change.type, change.value)
      if (row === undefined) book.rows.delete(k)
      else book.rows.set(k, { key: change.rows, version: { epoch: this.epoch, seq }, value: row })
      batch.recs.push({ slot, rec: { seq, more: NONE, body: { kind: 'change', numbers: { stream: 1n, number: seq, floor: 0 }, change }, tail: NONE } })
    }
    book.batches.push(batch)
    return batch
  }

  /** Each live subscription of `book` that the batch touches gets it. */
  #fanOut(book: Book, batch: Batch): void {
    if (!this.auto.deltas) return
    for (const ss of this.subs) if (ss.book === book && ss.live && !ss.ended) this.deltaOf(ss, [batch])
  }

  /** Whether a subscription's selection holds `slot` and `rows`: its group, its partition, or the row it names. */
  #holds(ss: ServerSub, slot: number, rows: readonly Step[]): boolean {
    if (ss.sub.selector === PARTITION || ss.sub.selector === ONE_READ) return (ss.sub.key ?? []).every((step, i) => step === rows[i])
    return groupOfSlot(slot) === ss.sub.group
  }

  /** A `SUB` came: kept, and answered unless `auto.subs` is off. */
  #sub(link: number, end: End, sub: SubMsg): void {
    const ss: ServerSub = { link, address: end.address, sub, book: this.bookOf(sub.resource), live: false, ended: false, lastTime: null }
    // A sub number used again drops the subscription it named (flow's rule).
    for (const o of this.subs) if (o.link === link && o.sub.sub === sub.sub) o.ended = true
    this.subs.push(ss)
    if (this.auto.subs) this.answer(ss)
  }

  /** The client's `END`: the subscription it names ends. */
  #unsub(link: number, end: End, e: EndMsg): void {
    this.ends.push({ link, address: end.address, end: e })
    for (const ss of this.subs) if (ss.link === link && ss.sub.sub === e.sub) ss.ended = true
  }

  /** Answers a `SUB` as flow does: a picture, or the batches past its cursor; a one-time read, its picture and `END end`. */
  answer(ss: ServerSub): void {
    if (ss.sub.selector === ONE_READ) {
      this.pictureOf(ss)
      this.end(ss.link, { sub: ss.sub.sub, code: END_CODE, where: null, earliest: null })
      ss.ended = true
      return
    }
    const { at: entry } = ss.sub
    if (ss.sub.cursor.length === 0 && entry === undefined) {
      if (this.cuts > 0) {
        this.cuts--
        this.cutOf(ss)
        return
      }
      this.pictureOf(ss)
    } else {
      const at = new Map(ss.sub.cursor.map((x) => [x.slot, x.at.seq]))
      const sends = (seq: number, slot: number): boolean => seq > (at.get(slot) ?? 0) || (this.overlap && seq === at.get(slot))
      const past = (b: Batch): boolean => (entry != null ? b.index > entry.index || (this.overlap && b.index === entry.index) : b.recs.some((r) => this.#holds(ss, r.slot, this.#rowsOf(r.rec)) && sends(r.rec.seq, r.slot)))
      const from = ss.book.batches.findIndex((b) => b.group === ss.sub.group && past(b))
      if (from >= 0) this.deltaOf(ss, ss.book.batches.slice(from).filter((b) => b.group === ss.sub.group))
      if (ss.sub.word) this.wordOf(ss)
    }
    ss.live = true
  }

  #rowsOf(rec: LogRecord): readonly Step[] {
    const b = rec.body
    return b.kind === 'change' ? b.change.rows : b.kind === 'outcome' ? b.rows : []
  }

  /** The place a subscription's picture names: its partition's slot, or each slot of its group that something was written to. */
  placeOf(ss: ServerSub): SlotAt[] {
    const at = (slot: number): SlotAt => ({ slot, at: { epoch: this.epoch, seq: ss.book.seq.get(slot) ?? 0 } })
    if (ss.sub.selector !== 1) return [at(slotOfStep(ss.sub.key?.[0] as Step))]
    const out: SlotAt[] = []
    for (let slot = 0; slot < 4096; slot++) if (groupOfSlot(slot) === ss.sub.group && ss.book.seq.has(slot)) out.push(at(slot))
    return out
  }

  /** The rows of a subscription's picture. */
  rowsFor(ss: ServerSub): HeldRow[] { return [...ss.book.rows.values()].filter((r) => this.#holds(ss, slotOfStep(r.key[0] as Step), r.key)) }

  /** Puts a subscription's picture, one part: its rows and its place. */
  pictureOf(ss: ServerSub): void {
    this.snap(ss.link, { sub: ss.sub.sub, first: true, last: true, place: this.placeOf(ss), rows: this.rowsFor(ss) })
  }

  /** Puts the word a subscription's `SUB` asked for: a `DELTA` of nothing. */
  wordOf(ss: ServerSub): void { this.delta(ss.link, { sub: ss.sub.sub, touched: [], runs: [] }) }

  /** Puts a subscription's picture's first part, its rows, then `END backpressure`: the picture is cut. */
  cutOf(ss: ServerSub): void {
    this.snap(ss.link, { sub: ss.sub.sub, first: true, last: false, place: null, rows: this.rowsFor(ss) })
    this.end(ss.link, { sub: ss.sub.sub, code: BACKPRESSURE, where: null, earliest: null })
    ss.ended = true
  }

  /** Puts `batches` on a subscription's link as `DELTA`s, a run each; a partition's, its records alone. */
  deltaOf(ss: ServerSub, batches: readonly Batch[]): void {
    for (const b of batches) {
      if (b.group !== ss.sub.group) continue
      const recs = b.recs.filter((r) => this.#holds(ss, r.slot, this.#rowsOf(r.rec)))
      if (recs.length === 0) continue
      // Slots touched: each slot's last sequence in the batch, the other partitions' records counted.
      const last = new Map<number, number>()
      for (const r of b.recs) if (recs.some((x) => x.slot === r.slot)) last.set(r.slot, Math.max(last.get(r.slot) ?? 0, r.rec.seq))
      const touched = [...last].sort((x, y) => x[0] - y[0]).map(([slot, seq]) => ({ slot, at: { epoch: this.epoch, seq } }))
      const step = ss.lastTime === null ? b.time : b.time - ss.lastTime
      ss.lastTime = b.time
      this.delta(ss.link, { sub: ss.sub.sub, touched, runs: [{ timeStep: step, index: b.index, records: recs.map((r) => r.rec) }] })
    }
  }

  /** The subscription `sub` names on a link, when its frames say entries: a whole resource's, live or a log read's. */
  #rooted(link: number, sub: number): ServerSub | undefined {
    return this.subs.findLast((x) => x.link === link && x.sub.sub === sub && (x.sub.selector === LOG_READ ? x.sub.log?.rows.length === 0 : x.sub.selector === WHOLE && x.sub.mode === STATE))
  }

  /** The place of group `g`'s last entry. */
  entryAt(g: number): EntryAt { return { epoch: this.epoch, index: this.entry[g] as number, count: 0 } }

  /** Puts a `SNAP` part on link `link`, for the next flush; a whole's last part that names no entry is at its log's end. */
  snap(link: number, m: SnapOut): void {
    const end = this.#ends.get(link) as End
    const ss = m.last && m.at === undefined ? this.#rooted(link, m.sub) : undefined
    putSnap(end.out, ss === undefined ? m : { ...m, at: this.entryAt(ss.sub.group) })
    end.waiting = true
  }

  /** Puts a `DELTA` on link `link`, for the next flush; a whole's run that names no entry is a new one of its log. */
  delta(link: number, m: DeltaOut): void {
    const end = this.#ends.get(link) as End
    const ss = m.whole === undefined ? this.#rooted(link, m.sub) : undefined
    putDelta(end.out, ss === undefined ? m : { ...m, whole: true, runs: m.runs.map((r) => ({ ...r, index: r.index ?? this.#next(ss.sub.group) })) })
    end.waiting = true
  }

  /** Puts an `END` on link `link`, for the next flush. */
  end(link: number, m: EndMsg): void {
    const end = this.#ends.get(link) as End
    putEnd(end.out, m)
    end.waiting = true
  }

  /** The live subscriptions the servers hold, not ended. */
  live(): ServerSub[] { return this.subs.filter((x) => !x.ended) }

  /** Each ask with no answer, on a link not lost. */
  out(): Got[] { return this.got.filter((g) => !g.answered && this.#ends.get(g.link)?.closed === false) }

  /** Puts the server's HELLO on link `link`. */
  hello(link: number, h: Partial<Hello> = {}): void {
    const end = this.#ends.get(link) as End
    putHello(end.out, { project: this.#serverProject, version: 1, lowest: 1, role: 'member', member: id16(9), disk: new Uint8Array(16), nonce: id16(7), hashes: [], folds: [], ...h })
    end.waiting = true
  }

  /**
   * Puts an ANSWER to `g` on its link, for the next flush. A field its code carries defaults
   * (0 ms, the member c, version 0.1, a reason), and the check's answer rides when the ask
   * carried the check and the code is not `wrong-cluster`, as the server page's E8 says.
   */
  reply(g: Got | GotDrop, r: Reply = {}): void {
    const code = r.code ?? 0
    const id = this.otherIdAt.has(g.address) ? id16(0x77) : g.ask.check === null ? null : this.idOf(g.ask.check.name)
    const check = g.ask.check !== null && code !== 124 ? { ...this.checkAt.get(g.address) ?? this.check, resource: id as Uint8Array, shape: this.shapes.get(g.ask.check.name) ?? this.check.shape } : null
    const ans: Answer = {
      ask: g.ask.ask, stage: 0, code, version: null, skipped: false,
      retryAfter: hasRetry(code) ? 0 : null, where: hasWhere(code) ? 'c' : null,
      current: hasCurrent(code) ? { epoch: 0, seq: 1 } : null, reason: code === DONE ? null : 'a reason',
      result: null, check, home: code === 124 ? 0 : null,
      ...r,
    }
    const end = this.#ends.get(g.link) as End
    putAnswer(end.out, ans)
    end.waiting = true
    g.answered = true
  }

  /** Puts any message's bytes on link `link`, whole. */
  bytes(link: number, b: Uint8Array): void {
    const end = this.#ends.get(link) as End
    end.out.raw(b)
    end.waiting = true
  }

  /** Each link's waiting messages go to the client in one frame. */
  flush(): void {
    for (const [link, end] of this.#ends) {
      if (!end.waiting || this.frozen.has(end.address)) continue
      end.waiting = false
      if (end.closed) {
        end.out.clear()
        continue
      }
      const fw = new Writer(64)
      beginFrame(fw)
      fw.raw(end.out.bytes())
      end.out.clear()
      sealFrame(fw)
      this.client.deliver(link, fw.copy())
    }
  }

  /** Sends one frame of `bytes` to the client on `link`, as it stands. */
  deliver(link: number, bytes: Uint8Array): void { this.client.deliver(link, bytes) }

  /** The ASKs of one kind. */
  kind(kind: Ask['kind']): Got[] { return this.got.filter((g) => g.ask.kind === kind) }

  /** The last ASK sent. */
  last(): Got {
    const g = this.got[this.got.length - 1]
    if (g === undefined) throw new Error('the client sent no ASK')
    return g
  }
}

/** The slot an ASK's write or bare mark names. */
export const slotOfAsk = (a: Ask): number => {
  const item = a.item
  if (item === null) throw new Error('an ask with no item')
  return item.kind === 'mark' ? item.slot : slotOfStep(item.write.change.rows[0] as string)
}

/**
 * Opens `name` on the script's client, and pumps it until the open's hints are answered. By
 * default a selection does not linger, so a test that ends its last link sees the `END` at once;
 * the linger's own tests give `linger.ms` (subs.test.ts, C6).
 */
export const opened = async (s: Script, name = 'orders', opts: OpenOptions = { hosts: ['a', 'b', 'c'], linger: { ms: 0 } }): Promise<Opened> => {
  const p = open(name, opts, s.client)
  s.pump()
  return p
}

/**
 * Group `group`'s leader hands a grant of `most` (spec/SURFACE.md 5.19 pick 7) with its answer to
 * one write, to `keyIn(group, 99)`'s field `grant`, which then ends; writes are answered by hand
 * from here on.
 */
export const granted = async (s: Script, f: Opened, group: number, most: number): Promise<void> => {
  s.auto.writes = false
  const h = f.set([keyIn(group, 99), 'grant'], most)
  await settle()
  s.reply(s.last(), { code: 0, version: { epoch: 0, seq: 1 }, grant: most })
  s.flush()
  await h
}

/** One sealed frame holding `messages`' bytes, as a server's link sends it. */
export const frameOf = (...messages: Uint8Array[]): Uint8Array => {
  const fw = new Writer(64)
  beginFrame(fw)
  for (const m of messages) fw.raw(m)
  sealFrame(fw)
  return fw.copy()
}

/** A frame around `body` as it stands, its head and checksum made right, its messages not walked. */
export const frameRaw = (body: Uint8Array): Uint8Array => {
  const b = new Uint8Array(HEAD + body.length)
  b.set(body, HEAD)
  b[0] = MAGIC
  b[1] = VERSION
  new DataView(b.buffer).setUint32(4, body.length, true)
  new DataView(b.buffer).setUint32(8, crcUpdate(crc32(b, 0, 8), b, HEAD, b.length), true)
  return b
}

/** An ANSWER message's whole bytes. */
export const answerBytes = (a: Answer): Uint8Array => {
  const w = new Writer(64)
  putAnswer(w, a)
  return w.copy()
}

/** Lets every handle's callbacks run: a few rounds of microtasks. */
export const settle = async (): Promise<void> => {
  for (let i = 0; i < 10; i++) await Promise.resolve()
}

/** Whether `p` has settled, without waiting past the microtasks. */
export const settled = async (p: PromiseLike<unknown>): Promise<boolean> => {
  let done = false
  Promise.resolve(p).then(() => { done = true }, () => { done = true })
  await settle()
  return done
}

/** What `p` rejects with: it must have ended by now. */
export const rejection = async (p: PromiseLike<unknown>): Promise<unknown> => {
  assert.ok(await settled(p), 'the handle has not ended')
  return Promise.resolve(p).then(() => { throw new Error('it resolved') }, (e: unknown) => e)
}

/** The FeroError `p` rejects with; another error is thrown on. */
export const fails = async (p: PromiseLike<unknown>): Promise<FeroError> => {
  const e = await rejection(p)
  if (e instanceof FeroError) return e
  throw e
}

/** Answers `g` and lets the client take it. */
export const answer = async (s: Script, g: Got, r: Reply = {}): Promise<void> => {
  s.reply(g, r)
  s.flush()
  await settle()
}

/** A script with an open resource, whose writes and calls it does not answer by itself. */
export const manual = async (name = 'orders'): Promise<{ s: Script, f: Opened, res: Resource }> => {
  const s = new Script()
  const f = await opened(s, name)
  s.auto.writes = false
  s.auto.calls = false
  return { s, f, res: s.client.resource(name, ['a']) }
}

/** The write of the last ASK sent. */
export const lastWrite = (s: Script): AskItem & { kind: 'write' } => {
  const item = s.last().ask.item
  assert.ok(item !== null && item.kind === 'write')
  return item
}

/** `fn` throws a FeroError of `code`, its hint matching `hint`. */
export const throwsCode = (fn: () => unknown, code: string, hint?: RegExp): void => {
  assert.throws(fn, (e: unknown) => e instanceof FeroError && e.code === code && (hint === undefined || hint.test(e.hint)))
}

/** A FeroError's code and outcome. */
export const codeOf = async (p: PromiseLike<unknown>): Promise<[string, string]> => {
  const e = await rejection(p)
  assert.ok(e instanceof FeroError, `not a FeroError: ${String(e)}`)
  return [e.code, e.outcome]
}

/** The asks sent from `from` on, as [number, copy, address]. */
export const sent = (s: Script, from = 0): Array<[unknown, number, string]> => s.got.slice(from).map((g) => [g.ask.numbers.number, g.ask.copy, g.address])

/**
 * Answers `g` `code`, `retry` or `no-leader`, with a retry after of 0, as the kernel does, and
 * lets the client's wait pass, so the next copy has gone (2.4, "The wait after not now").
 */
export const notNow = async (s: Script, g: Got, code: number): Promise<void> => {
  await answer(s, g, { code, retryAfter: 0 })
  s.tick(NOT_NOW_MS)
  await settle()
}

/**
 * No server has the table that `h` asks for: each of `servers` refuses it `wrong-cluster` in turn, a
 * not-now wait apart, and it has not ended before the last one (spec/DROP.md 3).
 */
export const nowhere = async (s: Script, h: PromiseLike<unknown>, servers: readonly string[] = MEMBERS): Promise<void> => {
  const asked: string[] = []
  for (const last = servers.length - 1; asked.length <= last;) {
    assert.equal(await settled(h), false)
    const out = s.out()
    asked.push(...new Set(out.map((g) => g.address)))
    for (const g of out) s.reply(g, { code: 124 })
    s.flush()
    await settle()
    if (asked.length <= last) s.tick(NOT_NOW_MS)
    await settle()
  }
  assert.deepEqual(asked.sort(), [...servers])
}

/** A value nested `n` deep. */
export const deep = (n: number): unknown => {
  let v: unknown = 1
  for (let i = 0; i < n; i++) v = { v }
  return v
}

/** The bytes of a write of `value` at row `k`, as encoded once at issue. */
export const itemBytes = (k: string, value: unknown): number =>
  encodeAskItem({ kind: 'write', write: { change: { type: 'update', rows: [k], path: [], at: null, value }, guard: { kind: 'none' }, marked: false } }).bytes.length

/** The lens as app code holds it, untyped. */
export type Any = any // eslint-disable-line @typescript-eslint/no-explicit-any

/** A fixed draw (mulberry32): each call gives a whole number from 0, below the `n` it is given. */
export const draws = (seed: number): ((n: number) => number) => {
  let x = seed
  return (n) => {
    x = (x + 0x6d2b79f5) | 0
    let t = Math.imul(x ^ (x >>> 15), 1 | x)
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
    return ((t ^ (t >>> 14)) >>> 0) % n
  }
}

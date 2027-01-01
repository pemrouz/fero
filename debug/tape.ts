// Who asked, from a server's recording (SHAPES 10.4, spec/SHELL.md 2.9): each write and call that
// came to it, over a client's link, from another server or from its own code; what the servers it
// passed them on to answered; and whose frames the entries of its log came in. Nothing is replayed: all of
// these are inputs, so they are on the tape as they came.
//
// A server start has a folder of tapes, one line of files a kernel thread, which only grow and of
// which the oldest go. Only the files about a line's time are read, each once, and read on as it
// grows.
import fs from 'node:fs'
import path from 'node:path'
import { readAnswer } from '../client/src/codec/answer.ts'
import { type Ask, readAsk } from '../client/src/codec/ask.ts'
import type { Step } from '../client/src/codec/change.ts'
import { ANSWER, ASK } from '../client/src/codec/frame.ts'
import { type Hello, readHello } from '../client/src/codec/link.ts'
import { Reader, Refused } from '../client/src/codec/num.ts'
import { slotOfStep } from '../client/src/codec/slot.ts'
import { readText } from '../client/src/codec/text.ts'
import { readValue } from '../client/src/codec/value.ts'
import { KIND } from '../server/calls.ts'
import { FILE_HEAD } from './disk.ts'
import { FEW, Piece, eventsSince, isTape } from './events.ts'
import { END, NOTES, WORD, entriesOf, readNotes, readRootEnd, readWord } from './entries.ts'
import { type Ending, type Question, questionsOf } from './questions.ts'
import { type Append, appendsOf, frameEvent, messagesOf } from './frames.ts'
import { type Found, GAVE, OPENS, callOf, fileOf, recordOf, runOf } from './front.ts'

/** What the line call that opens a table begins with, and not the one that closes it. */
const OPEN = 1
/** A table as its server opened it: the names of its methods, null for none. */
interface Open { readonly table: string, readonly methods: string | null }
/** The event kinds read here (SHAPES 11.10). */
const FRAME = 1, TICK = 3, HAND_IN = 8, LINK_UP = 9, CALLED = 24, IN_PART = 25, QUESTIONS = 28
/** How far from a line's time its asks are looked for, in ms: a write's `timeout` and what two servers' clocks may differ by are well inside it. */
const NEAR = 60_000
/** What two threads' clocks of one server may differ by, in ms: each is its thread's last tick. */
const TICKS = 1000

/**
 * What names a write or a call on every copy of it, and in the log: its stream, its number and its
 * slot (`stream-numbers.2`), in one table. A call on a whole resource has no slot and is in no log,
 * and its number is its call id.
 */
export interface Name { readonly table: string, readonly stream: bigint, readonly number: number | bigint, readonly slot: number | null }

/** Where an input is on the tapes: its server start and thread, the thread's file, its event there, and its own place in that. */
export type Order = readonly [start: string, thread: number, n: number, at: number, i: number]

/** How far `a` is before `b`, under 0, or after it, on the thread both came to; null where there is no such thread. */
export const apart = (a: Order, b: Order): number | null => (a[0] !== b[0] || a[1] !== b[1] ? null : a[2] - b[2] || a[3] - b[3] || a[4] - b[4])

/** One copy of a write or a call as it came to a server. */
export interface Arrival {
  /** By the server's clock, milliseconds since 1970, to its last tick. */
  readonly time: number
  /** The server start it came to, a folder in `runs/`. */
  readonly start: string
  readonly order: Order
  /** That server's address, or its folder where its settings are not there. */
  readonly server: string
  /** Who sent it: the server's own code, a client, or another server that passed it on, and then that one's disk id. */
  readonly from: 'own' | 'client' | 'server'
  readonly peer: string | null
  /** Which copy of the ask it is, from 0; the link it came on and its number there. */
  readonly copy: number
  readonly link: number
  readonly ask: number
  /** The method it calls; null for a write. */
  readonly method: string | null
  /** The ask as it came. */
  readonly said: Ask
}

/** An ask that came, and the table it is of. */
export interface Came { readonly table: string, readonly arrival: Arrival }

/** A write the app's check turned down: its row's key, and why. Its `id` is of no other. */
export interface Word { readonly id: string, readonly time: number, readonly key: readonly Step[], readonly code: number, readonly reason: string }

/** What a server was told of an ask it passed on, its code 0 for done. */
export interface Told { readonly time: number, readonly code: number, readonly reason: string | null }

/** How a call ended where its method ran: what it returned, its code 0, or why it refused; and whether a method on a row wrote anything, which a line of the log then has. */
export interface Ended { readonly time: number, readonly code: number, readonly value: unknown, readonly wrote: boolean }

/** What methods on a row wrote, which the log puts in the leader's own stream: lines of a table with this key, that remove the row or do not. */
export interface Wrote { readonly table: string, readonly key: readonly Step[], readonly removes: boolean }

/** The call whose method wrote a row, and where it ended. */
export interface Writer { readonly name: Name, readonly order: Order }

/** An entry, by its table's id, its group and its index, and the term it was made in. */
export interface EntryAt { readonly resource: string, readonly group: number, readonly index: number, readonly term: number }

/** How an entry came to a server: from the leader whose disk id is `peer`, in its own term `term`. */
export interface Copied { readonly time: number, readonly peer: string, readonly term: number }

/** How a try of a method on a row ended, with what it wrote; or a method on the root, which writes by asks of its own. */
type Last = Pick<Question, 'link' | 'ask' | 'writes'> & { readonly end: Ending }

/** What is looked for on a tape: an ask, the answer to one, the end of a method, a check's refusal, the stream a method on the root makes its asks in, or the entries a leader sent. */
type Input =
  | { readonly what: 'ask', readonly link: number, readonly own: boolean, readonly ask: Ask }
  | { readonly what: 'answer', readonly link: number, readonly ask: number, readonly code: number, readonly reason: string | null }
  | { readonly what: 'end', readonly end: Last }
  | { readonly what: 'word', readonly open: number, readonly slot: number, readonly word: Omit<Word, 'id' | 'time'> }
  | { readonly what: 'run', readonly stream: bigint, readonly link: number, readonly ask: number }
  | { readonly what: 'entries', readonly link: number, readonly append: Append }

/** The slots an ask writes in: one, or those of a batch's rows; none for a call on a whole resource. */
const slotsOf = (a: Ask): Set<number | null> => {
  if (a.item === null) return new Set([a.rows.length === 0 ? null : slotOfStep(a.rows[0] as Step)])
  return new Set([a.item, ...a.more ?? []].map((i) => (i.kind === 'mark' ? i.slot : slotOfStep(i.write.change.rows[0] ?? a.rows[0] as Step))))
}

/** An ask's number, by which it is named. */
const numberOf = (a: Ask): number | bigint => (slotsOf(a).has(null) ? a.callId : a.numbers.number)

/** What names an ask of `table`, once for each slot it is of. */
export const namesOf = (table: string, a: Ask): Name[] => [...slotsOf(a)].map((slot) => ({ table, stream: a.numbers.stream, number: numberOf(a), slot }))

/** The number an input is found by; two may share one, so what is found is looked at again. */
const keyOf = {
  ask: (stream: bigint, number: number | bigint, slot: number | null): number =>
    (Math.imul(Number(stream & 0xffffffffn), 0x9e3779b1) ^ Math.imul(Number(BigInt(number) & 0xffffffffn), 0x85ebca77) ^ (slot ?? 1 << 16)) >>> 0,
  call: (link: number, ask: number): number => (Math.imul(ask, 0x85ebca6b) ^ link) >>> 0,
  writes: (slot: number): number => Math.imul(slot + 1, 0x2545f491) >>> 0,
  answer: (ask: number): number => Math.imul(ask, 0xc2b2ae3d) >>> 0,
  word: (slot: number): number => Math.imul(slot + 1, 0x1b873593) >>> 0,
  run: (stream: bigint): number => Math.imul(Number(stream & 0xffffffffn), 0xcc9e2d51) >>> 0,
  entry: (group: number, index: number): number => (Math.imul(index, 0x27d4eb2f) ^ Math.imul(group, 0x165667b1)) >>> 0,
}
const keysOf = (x: Input): number[] => {
  if (x.what === 'answer') return [keyOf.answer(x.ask)]
  if (x.what === 'ask') {
    const named = namesOf('', x.ask).map((n) => keyOf.ask(n.stream, n.number, n.slot))
    return x.ask.kind === 'call' ? [...named, keyOf.call(x.link, x.ask.ask)] : named
  }
  if (x.what === 'end') return [keyOf.call(x.end.link, x.end.ask), ...new Set(x.end.writes.map((w) => keyOf.writes(slotOfStep(w.change.rows[0] as Step))))]
  if (x.what === 'word') return [keyOf.word(x.slot)]
  if (x.what === 'run') return [keyOf.run(x.stream)]
  return x.append.terms.map((_, k) => keyOf.entry(x.append.group, x.append.first + k))
}

/** What `read` makes of bytes as they came; nothing of those the server refused too, which made no line. */
const readable = <T>(read: () => T[]): T[] => {
  try {
    return read()
  } catch (e) {
    if (e instanceof Refused) return []
    throw e
  }
}

/** Set in the number of a link that is no socket's, but the server's own code's (server/DESIGN.md 2.9). */
const LOCAL = 2 ** 31

const inputsOf = (kind: number, body: Uint8Array): Input[] => {
  const asked = (link: number, own: boolean, flags: number, body: Uint8Array): Input[] => readable(() => {
    const ask = readAsk(flags, body)
    return ask.kind === 'hint' ? [] : [{ what: 'ask', link, own, ask }]
  })
  if (kind === FRAME || kind === IN_PART) {
    const { link, frame, pointed, part } = frameEvent(body, kind === IN_PART)
    const out = readable(() => appendsOf(frame, pointed).map((append): Input => ({ what: 'entries', link, append })))
    for (const m of readable(() => messagesOf(frame, pointed, part?.list))) {
      if (m.verb === ASK) out.push(...asked(link, false, m.flags, m.body))
      if (m.verb === ANSWER) out.push(...readable((): Input[] => [{ what: 'answer', link, ...readAnswer(m.flags, m.body) }]))
    }
    return out
  }
  if (kind === QUESTIONS) return readable(() => questionsOf(new Reader(body)).flatMap((q): Input[] => (q.end === null ? [] : [{ what: 'end', end: { ...q, end: q.end } }])))
  // The front has every hand-in whole, and each other thread its own part, without the notes.
  const front = kind === CALLED ? recordOf(body)?.call : undefined
  if (kind !== HAND_IN && front?.kind !== KIND.handIn) return []
  return [...entriesOf(front?.body ?? body)].flatMap(({ link, verb, flags, body: m }): Input[] => {
    if (verb === NOTES) return readNotes(m).flatMap((n) => (n.kind === 'stream' ? [{ what: 'run', stream: n.stream, link: n.link, ask: n.ask }] : []))
    if (front !== undefined) return []
    if (verb === ASK) return asked(LOCAL + link, true, flags, m)
    if (verb === END) {
      const e = readRootEnd(m)
      return [{ what: 'end', end: { link: e.link, ask: e.ask, writes: [], end: { code: e.code, value: e.value } } }]
    }
    const word = verb === WORD ? readWord(m) : null
    return word === null ? [] : [{ what: 'word', ...word }]
  })
}

/** An id, in hex: a list asks for one of each ask. */
const hexOf = (id: Uint8Array): string => Buffer.from(id.buffer, id.byteOffset, id.length).toString('hex')

/** A tick's wall time. */
const wallOf = (body: Uint8Array): number => new Reader(body, 8).u64OrBig()

/** How many events a file keeps as they were read: one may hold the asks of many lines that stand together. */
const KEPT = 256
/** How many notes are looked through one by one, and not by their keys. */
const FEW_NOTES = 1024

/**
 * One file of a tape: where the inputs looked for are in it, a few numbers each, so that one is
 * found at once and a file of 64 MiB costs little memory. Of its events the last few found are kept.
 */
class File {
  readonly path: string
  readonly #of: readonly [start: string, thread: number, n: number]
  #at = FILE_HEAD
  #count = 0
  #keys = new Uint32Array(1024)
  #ats = new Float64Array(1024)
  #times = new Float64Array(1024)
  /** The notes whose keys end in the same bits, in order: each one's next, and for those bits the first and the last. -1 is none. */
  #next = new Int32Array(1024)
  #first = new Int32Array(1024).fill(-1)
  #last = new Int32Array(1024).fill(-1)
  readonly #events = new Map<number, { readonly x: Input, readonly keys: readonly number[] }[]>()
  readonly #piece: Piece
  /** The time it has been read to. */
  time = 0
  /** Whether its clock never went back: then its notes are in the order of their times. */
  #forward = true
  /** Of a front's file, the tables opened in it or before, by the number each was given. */
  readonly opens = new Map<number, Open>()
  #opening: Open | null = null

  constructor(file: string, of: readonly [start: string, thread: number, n: number]) {
    this.path = file
    this.#of = of
    this.#piece = new Piece(file)
  }

  /** The time it began at, 0 if that is not there yet; null for a file that is gone or has no head yet. */
  from(): number | null {
    if (!isTape(this.path)) return null
    for (const { kind, body } of eventsSince(this.path, FILE_HEAD, FEW)) if (kind === TICK) return wallOf(body)
    return 0
  }

  /** Notes what came since the last look, and gives `linkUp` each link that came up, or was up as the file began. */
  more(linkUp: (link: number, hello: Hello) => void): void {
    for (const { kind, body, at, end } of eventsSince(this.path, this.#at)) {
      this.#at = end
      if (kind === TICK) {
        const time = wallOf(body)
        this.#forward &&= time >= this.time
        this.time = time
      } else if (kind === LINK_UP) {
        const r = new Reader(body)
        linkUp(r.u32(), readHello(r.take(r.left())))
      } else if ((kind === CALLED || kind === GAVE) && body[0] === OPENS) this.#opens(kind, new Reader(body, 1))
      else for (const x of inputsOf(kind, body)) for (const key of keysOf(x)) this.#note(key, at)
    }
  }

  /** An open, and then the number it was given. */
  #opens(kind: number, r: Reader): void {
    if (kind === GAVE && this.#opening !== null) this.opens.set(r.varint(), this.#opening)
    if (kind === CALLED) this.#opening = r.u8() === OPEN ? { table: readText(r), methods: (readValue(r) as { methods?: string }).methods ?? null } : null
  }

  #note(key: number, at: number): void {
    if (this.#count === this.#keys.length) {
      const wide = this.#count * 2
      const [keys, ats, times] = [new Uint32Array(wide), new Float64Array(wide), new Float64Array(wide)]
      keys.set(this.#keys), ats.set(this.#ats), times.set(this.#times);
      [this.#keys, this.#ats, this.#times] = [keys, ats, times];
      [this.#next, this.#first, this.#last] = [new Int32Array(wide), new Int32Array(wide).fill(-1), new Int32Array(wide).fill(-1)]
      for (let i = 0; i < this.#count; i++) this.#chain(i)
    }
    this.#keys[this.#count] = key
    this.#ats[this.#count] = at
    this.#times[this.#count] = this.time
    this.#chain(this.#count++)
  }

  #chain(i: number): void {
    const bits = (this.#keys[i] as number) & (this.#keys.length - 1), last = this.#last[bits] as number
    if (last < 0) this.#first[bits] = i
    else this.#next[last] = i
    this.#last[bits] = i
    this.#next[i] = -1
  }

  /** The first note at `time` or later, or with `past` the first later. */
  #since(time: number, past = false): number {
    let [lo, hi] = [0, this.#count]
    while (lo < hi) {
      const mid = (lo + hi) >> 1, t = this.#times[mid] as number
      if (t < time || past && t === time) lo = mid + 1
      else hi = mid
    }
    return lo
  }

  /** The inputs of the event at `at`, each with its keys. */
  #event(at: number): { readonly x: Input, readonly keys: readonly number[] }[] {
    const has = this.#events.get(at)
    if (has !== undefined) return has
    const event = this.#piece.event(at)
    const read = event === null ? [] : inputsOf(event.kind, event.body).map((x) => ({ x, keys: keysOf(x) }))
    if (this.#events.size >= KEPT) this.#events.clear()
    this.#events.set(at, read)
    return read
  }

  /** Each ask that came from `from` on, in the order they came. */
  * asks(from: number): Generator<{ x: Input & { what: 'ask' }, time: number, order: Order }> {
    const i = this.#forward ? this.#since(from) : this.#times.subarray(0, this.#count).findIndex((t) => t >= from)
    if (i < 0 || i === this.#count) return
    let time = this.#times[i] as number
    for (const { kind, body, at } of eventsSince(this.path, this.#ats[i])) {
      if (kind === TICK) time = wallOf(body)
      else for (const [n, x] of inputsOf(kind, body).entries()) if (x.what === 'ask') yield { x, time, order: [...this.#of, at, n] }
    }
  }

  /** Each input with the key `key` that came between those times, and when it did. */
  * find(key: number, from = 0, to = Infinity): Generator<{ x: Input, time: number, order: Order }> {
    // In a tick or a few there are less notes than there are of a busy row in all.
    const [lo, hi] = this.#forward ? [this.#since(from), this.#since(to, true)] : [0, this.#count], few = hi - lo < FEW_NOTES
    let done = -1
    for (let i = few ? lo : this.#first[key & (this.#keys.length - 1)] as number; few ? i < hi : i >= 0; i = few ? i + 1 : this.#next[i] as number) {
      const at = this.#ats[i] as number, time = this.#times[i] as number
      // All of an event with this key are given at once.
      if (this.#keys[i] !== key || at === done || time < from || time > to) continue
      done = at
      for (const [n, { x, keys }] of this.#event(at).entries()) if (keys.includes(key)) yield { x, time, order: [...this.#of, at, n] }
    }
  }
}

/** One file: the thread whose it is, its first event's number, when it began, and whether it was read since the last look. */
interface Part { readonly thread: number, readonly n: number, readonly file: File, from: number, read: boolean }

/** What one server start recorded. */
class Start {
  readonly name: string
  readonly #dir: string
  readonly #parts: Part[] = []
  readonly #links = new Map<number, Hello>()
  readonly #root: string
  #address: string | null = null

  constructor(root: string, dir: string) {
    this.#root = root
    this.#dir = dir
    this.name = path.basename(dir)
  }

  /** The server's address, as its settings have it, or its folder without them. They hold its keys too, which go nowhere. */
  get server(): string {
    if (this.#address !== null) return this.#address
    const file = path.join(this.#dir, 'node-0')
    const [, me, hosts] = fs.existsSync(file) ? / me=(\d+) hosts=(\S+) /.exec(fs.readFileSync(file, 'utf8')) ?? [] : []
    this.#address = hosts?.split(',')[Number(me)] ?? null
    return this.#address ?? this.#root
  }

  /** When it began to be recorded, as far as its files still say; Infinity with none. */
  get from(): number { return Math.min(...this.#parts.filter((p) => p.from > 0).map((p) => p.from), Infinity) }

  /** Looks for files made since. */
  more(): void {
    for (const name of fs.readdirSync(this.#dir)) {
      const [, thread, n] = /^tape-(\d+)-(\d+)$/.exec(name)?.map(Number) ?? []
      if (thread === undefined || n === undefined || this.#parts.some((p) => p.thread === thread && p.n === n)) continue
      this.#parts.push({ thread, n, file: new File(path.join(this.#dir, name), [this.name, thread, n]), from: 0, read: false })
    }
    for (const p of this.#parts) {
      p.read = false
      if (p.from === 0) p.from = p.file.from() ?? 0
    }
    this.#parts.sort((a, b) => a.thread - b.thread || a.n - b.n)
  }

  /** The files that say what came within `NEAR` of `time`, each read to its end. */
  #near(time: number): File[] {
    return this.#parts.filter((p, i) => {
      const next = this.#parts[i + 1]
      return p.from <= time + NEAR && (next === undefined || next.thread !== p.thread || next.from === 0 || next.from >= time - NEAR)
    }).map((p) => this.#read(p))
  }

  #read(p: Part): File {
    if (!p.read) p.file.more((link, hello) => { this.#links.set(link, hello) })
    p.read = true
    return p.file
  }

  /** The disk id of the server at the other end of a link that an input was on, null for a client: the file with the input says who it is. */
  #peer(link: number): string | null {
    const hello = this.#links.get(link)
    return hello?.role === 'member' ? hexOf(hello.disk) : null
  }

  #arrival(x: Input & { what: 'ask' }, time: number, order: Order): Arrival {
    const peer = x.own ? null : this.#peer(x.link)
    return { time, start: this.name, order, server: this.server, from: x.own ? 'own' : peer === null ? 'client' : 'server', peer, copy: x.ask.copy, link: x.link, ask: x.ask.ask, method: x.ask.call?.method ?? null, said: x.ask }
  }

  /** Each ask that came from `from` on. */
  asks(from: number, tableOf: (id: string) => string | null): Came[] {
    return this.#parts.filter((p, i) => {
      const next = this.#parts[i + 1]
      return next === undefined || next.thread !== p.thread || next.from === 0 || next.from >= from
    }).flatMap((p) => [...this.#read(p).asks(from)].flatMap(({ x, time, order }) => {
      const table = x.ask.check?.name ?? tableOf(hexOf(x.ask.resource))
      return table === null ? [] : [{ table, arrival: this.#arrival(x, time, order) }]
    }))
  }

  /** What the check of `table` said no to in `slot` from `time` until `until`, in order. */
  words(table: string, slot: number, time: number, until: number): Word[] {
    const opens = this.#opens(time), of = (x: Input & { what: 'word' }): string => opens.findLast((o) => o.has(x.open))?.get(x.open)?.table ?? table
    return this.#near(time).flatMap((f) => [...f.find(keyOf.word(slot), time, until)].flatMap(({ x, time, order }) => (x.what === 'word' && x.slot === slot && of(x) === table ? [{ id: order.join(), time, ...x.word }] : [])))
  }

  /** The call on the root that made its own asks in `stream`; null for none. */
  runOf(stream: bigint, time: number): Ask | null {
    for (const f of this.#near(time)) for (const { x } of f.find(keyOf.run(stream))) if (x.what === 'run' && x.stream === stream) return this.#call(x, time)
    return null
  }

  arrivals(name: Name, time: number, tableOf: (id: string) => string | null): Arrival[] {
    const out: Arrival[] = []
    for (const f of this.#near(time)) for (const { x, time, order } of f.find(keyOf.ask(name.stream, name.number, name.slot))) {
      if (x.what !== 'ask') continue
      const a = x.ask
      if (a.numbers.stream !== name.stream || BigInt(numberOf(a)) !== BigInt(name.number) || !slotsOf(a).has(name.slot) || (a.check?.name ?? tableOf(hexOf(a.resource))) !== name.table) continue
      out.push(this.#arrival(x, time, order))
    }
    return out
  }

  /** The last end of a call: one before it clashed, or a write of it was refused, and the method ran on. */
  ended({ link, ask }: { link: number, ask: number }, time: number): { time: number, end: Last, order: Order } | null {
    let last = null
    for (const f of this.#near(time)) for (const { x, time, order } of f.find(keyOf.call(link, ask))) if (x.what === 'end' && x.end.link === link && x.end.ask === ask) last = { time, end: x.end, order }
    return last
  }

  /** The calls whose methods wrote `w` at `time`, in the order of what they wrote, one for each write, by what names them in the log. */
  callsOf(w: Wrote, time: number, tableOf: (id: string) => string | null): Writer[] {
    const slot = slotOfStep(w.key[0] as Step), out: Writer[] = []
    // A line's time is its leader's own, to the tick.
    for (const f of this.#near(time)) for (const { x, order } of f.find(keyOf.writes(slot), time, time)) {
      if (x.what !== 'end') continue
      const wrote = x.end.writes.filter(({ change: c, room }) => (room === true ? c.rows[0] === w.key[0] : c.rows.length === w.key.length && c.rows.every((s, i) => s === w.key[i]) && (c.type === 'remove' && c.path.length === 0) === w.removes))
      const last = wrote.length === 0 ? null : this.ended(x.end, time)
      if (last === null || apart(last.order, order) !== 0) continue
      const call = this.#call(x.end, time)
      if (call === null || (call.check?.name ?? tableOf(hexOf(call.resource))) !== w.table) continue
      for (const _ of wrote) out.push({ name: { table: w.table, stream: call.numbers.stream, number: call.numbers.number, slot }, order })
    }
    return out
  }

  #call({ link, ask }: { link: number, ask: number }, time: number): Ask | null {
    for (const f of this.#near(time)) for (const { x } of f.find(keyOf.call(link, ask))) if (x.what === 'ask' && x.link === link && x.ask.ask === ask) return x.ask
    return null
  }

  /** The first answer since `from` of the server `peer` to ask `ask`: on a link to one that began again the numbers do too. */
  told(peer: string, ask: number, from: number): Told | null {
    for (const f of this.#near(from)) for (const { x, time } of f.find(keyOf.answer(ask), from)) {
      if (x.what === 'answer' && x.ask === ask && this.#peer(x.link) === peer) return { time, code: x.code, reason: x.reason }
    }
    return null
  }

  copied(e: EntryAt, time: number): Copied | null {
    for (const f of this.#near(time)) for (const { x, time } of f.find(keyOf.entry(e.group, e.index))) {
      if (x.what !== 'entries' || x.append.resource !== e.resource || x.append.group !== e.group || x.append.terms[e.index - x.append.first] !== e.term) continue
      const peer = this.#peer(x.link)
      if (peer !== null) return { time, peer, term: x.append.term }
    }
    return null
  }

  /** The call `a` is a copy of, or the one on the root in whose run it was made, its asks in `stream`; null where it is neither. */
  call(a: Arrival, stream: bigint): Found | null {
    const front = this.#parts.filter((p) => p.thread === 0 && p.from > 0 && isTape(p.file.path)), files = front.map((p) => p.file.path)
    const gone = front[0]?.n === 0 ? null : { lacks: 'start' } as const
    /** How many of the files began by `time`. */
    const by = (time: number): number => front.findLastIndex((p) => p.from <= time) + 1
    if (a.method !== null) return callOf(files.slice(Math.max(0, by(a.time - TICKS) - 1)), a, a.time + NEAR) ?? (by(a.time - TICKS) === 0 ? gone : null)
    if (a.from !== 'own') return null
    // The run began before its ask, and its call came up before that.
    for (let i = by(a.time + TICKS); i > 0; i--) {
      const name = runOf([files[i - 1] as string], stream), at = name === null ? -1 : fileOf(files.slice(0, i), name)
      if (name !== null) return at < 0 ? gone ?? { lacks: 'room' } : callOf(files.slice(at), name)
    }
    return gone
  }

  /** The tables open about `time`, by file: each says at its start which were. */
  #opens(time: number): ReadonlyMap<number, Open>[] { return this.#near(time).map((f) => f.opens) }

  /** The names of the methods `table` had about `time`; null for none. */
  methodsOf(table: string, time: number): string | null { return this.#opens(time).flatMap((o) => [...o.values()]).findLast((o) => o.table === table)?.methods ?? null }

  /** Whether it was recorded before `time` and on to that tick. */
  past(time: number): boolean { return this.#near(time).some((f) => f.time >= time) && this.#parts.some((p) => p.from <= time) }
}

/** One server's recording: all its starts. */
export class Recording {
  readonly #root: string
  readonly #runs: string
  readonly #starts = new Map<string, Start>()
  readonly #tableOf: (id: string) => string | null

  /** `tableOf` names a table by its id, as the root's folder knows it. */
  constructor(root: string, tableOf: (id: string) => string | null) {
    this.#root = root
    this.#runs = path.join(root, 'runs')
    this.#tableOf = tableOf
  }

  /** Looks for starts and files made since the last look. */
  more(): void {
    if (!fs.existsSync(this.#runs)) return
    for (const name of fs.readdirSync(this.#runs).sort()) {
      const start = this.#starts.get(name) ?? new Start(this.#root, path.join(this.#runs, name))
      this.#starts.set(name, start)
      start.more()
    }
  }

  /** Each copy that came of the write or the call `name`, about `time`. */
  arrivals(name: Name, time: number): Arrival[] { return [...this.#starts.values()].flatMap((s) => s.arrivals(name, time, this.#tableOf)) }

  /** When the oldest of it is from; Infinity for none. */
  get from(): number { return Math.min(...[...this.#starts.values()].map((s) => s.from), Infinity) }

  /** Each ask that came to this server from `from` on. */
  asks(from: number): Came[] { return [...this.#starts.values()].flatMap((s) => s.asks(from, this.#tableOf)) }

  /** What the check of `table` said no to where `a` came, in `slot`, in the first `within` ms. */
  words(a: Arrival, table: string, slot: number, within: number): Word[] { return this.#starts.get(a.start)?.words(table, slot, a.time, a.time + within) ?? [] }

  /** The names of the methods `table` had where `a` came; null for none. */
  methodsOf(a: Arrival, table: string): string | null { return this.#starts.get(a.start)?.methodsOf(table, a.time) ?? null }

  /** The call in whose run `a` was asked; null where the server's own code asked. */
  runOf(a: Arrival): Ask | null { return a.from === 'own' ? this.#starts.get(a.start)?.runOf(a.said.numbers.stream, a.time) ?? null : null }

  /** The server that ran at `time`; null where several of one folder did. */
  serverAt(time: number): string | null {
    const begun = [...this.#starts.values()].filter((s) => s.from <= time), up = begun.filter((s) => s.past(time))
    return up.length > 1 ? null : (up[0] ?? begun.at(-1))?.server ?? null
  }

  /** How the call `a` ended here; null where its method ran at another server. */
  ended(a: Arrival): Ended | null {
    const e = a.method === null ? undefined : this.#starts.get(a.start)?.ended(a, a.time)
    return e === undefined || e === null ? null : { time: e.time, ...e.end.end, wrote: e.end.writes.length > 0 }
  }

  /** The calls whose methods wrote `w` at `time`, in the order of what they wrote, one for each write; none where this server did not lead then. */
  callsOf(w: Wrote, time: number): Writer[] { return [...this.#starts.values()].flatMap((s) => s.callsOf(w, time, this.#tableOf)) }

  /** The call of a method that `a` is, or in whose run it was made, where that ran here. */
  call(a: Arrival, stream: bigint): Found | null { return this.#starts.get(a.start)?.call(a, stream) ?? null }

  /** What the server was told of the ask `a` is, which it passed on as `ask` to the one whose disk id is `peer`; null if nothing. */
  told(a: Arrival, peer: string, ask: number): Told | null { return this.#starts.get(a.start)?.told(peer, ask, a.time) ?? null }

  /** How the entry `e` first came from a leader, about `time`; null where the recording has no frame with it. */
  copied(e: EntryAt, time: number): Copied | null {
    for (const s of this.#starts.values()) {
      const c = s.copied(e, time)
      if (c !== null) return c
    }
    return null
  }

  /** Whether the server was recorded before `time` and on to that tick, its last one if it stopped then: what it has no frame of did not come. */
  past(time: number): boolean { return [...this.#starts.values()].some((s) => s.past(time)) }
}

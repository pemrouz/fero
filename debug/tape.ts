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
import { Reader, Refused, hexOf } from '../client/src/codec/num.ts'
import { slotOfStep } from '../client/src/codec/slot.ts'
import { readHead } from './disk.ts'
import { type Ending, type Question, questionsOf } from './questions.ts'
import { type Append, appendsOf, frameEvent, messagesOf } from './frames.ts'

const TAPE_HEAD = 36, TAPE_KIND = 3, TAPE_VERSION = 4
/** How much is read at once of a file that is walked, and of one of which one event is read. */
const PIECE = 1 << 20, ONE = 1 << 12
/** The event kinds read here (SHAPES 11.10). */
const FRAME = 1, TICK = 3, HAND_IN = 8, LINK_UP = 9, IN_PART = 25, QUESTIONS = 28
/** How far from a line's time its asks are looked for, in ms: a write's `timeout` and what two servers' clocks may differ by are well inside it. */
const NEAR = 60_000

/**
 * What names a write or a call on every copy of it, and in the log: its stream, its number and its
 * slot (`stream-numbers.2`), in one table. A call on a whole resource has no slot.
 */
export interface Name { readonly table: string, readonly stream: bigint, readonly number: number | bigint, readonly slot: number | null }

/** One copy of a write or a call as it came to a server. */
export interface Arrival {
  /** By the server's clock, milliseconds since 1970, to its last tick. */
  readonly time: number
  /** The server start it came to, a folder in `runs/`. */
  readonly start: string
  /** Who sent it: the server's own code, a client, or another server that passed it on, and then that one's disk id. */
  readonly from: 'own' | 'client' | 'server'
  readonly peer: string | null
  /** Which copy of the ask it is, from 0; the link it came on and its number there. */
  readonly copy: number
  readonly link: number
  readonly ask: number
  /** The method it calls; null for a write. */
  readonly method: string | null
}

/** What a server was told of an ask it passed on, its code 0 for done. */
export interface Told { readonly time: number, readonly code: number }

/** How a call of a method on a row ended at the row's leader: what it returned, its code 0, or why it refused. */
export interface Ended { readonly time: number, readonly code: number, readonly value: unknown }

/** What methods on a row wrote, which the log puts in the leader's own stream: lines of a table with this key, that remove the row or do not. */
export interface Wrote { readonly table: string, readonly key: readonly Step[], readonly removes: boolean }

/** An entry, by its table's id, its group and its index, and the term it was made in. */
export interface EntryAt { readonly resource: string, readonly group: number, readonly index: number, readonly term: number }

/** How an entry came to a server: from the leader whose disk id is `peer`, in its own term `term`. */
export interface Copied { readonly time: number, readonly peer: string, readonly term: number }

/** A question that ends its try. */
type Last = Question & { readonly end: Ending }

/** What is looked for on a tape: an ask, the answer to one, the end of a method on a row, or the entries a leader sent. */
type Input =
  | { readonly what: 'ask', readonly link: number, readonly own: boolean, readonly ask: Ask }
  | { readonly what: 'answer', readonly link: number, readonly ask: number, readonly code: number }
  | { readonly what: 'end', readonly end: Last }
  | { readonly what: 'entries', readonly link: number, readonly append: Append }

/** The slots an ask writes in: one, or those of a batch's rows; none for a call on a whole resource. */
const slotsOf = (a: Ask): Set<number | null> => {
  if (a.item === null) return new Set([a.rows.length === 0 ? null : slotOfStep(a.rows[0] as Step)])
  return new Set([a.item, ...a.more ?? []].map((i) => (i.kind === 'mark' ? i.slot : slotOfStep(i.write.change.rows[0] ?? a.rows[0] as Step))))
}

/** The number an input is found by; two may share one, so what is found is looked at again. */
const keyOf = {
  ask: (stream: bigint, number: number | bigint, slot: number | null): number =>
    (Math.imul(Number(stream & 0xffffffffn), 0x9e3779b1) ^ Math.imul(Number(BigInt(number) & 0xffffffffn), 0x85ebca77) ^ (slot ?? 1 << 16)) >>> 0,
  call: (link: number, ask: number): number => (Math.imul(ask, 0x85ebca6b) ^ link) >>> 0,
  writes: (slot: number): number => Math.imul(slot + 1, 0x2545f491) >>> 0,
  answer: (ask: number): number => Math.imul(ask, 0xc2b2ae3d) >>> 0,
  entry: (group: number, index: number): number => (Math.imul(index, 0x27d4eb2f) ^ Math.imul(group, 0x165667b1)) >>> 0,
}
const keysOf = (x: Input): number[] => {
  if (x.what === 'answer') return [keyOf.answer(x.ask)]
  if (x.what === 'ask') {
    const named = [...slotsOf(x.ask)].map((slot) => keyOf.ask(x.ask.numbers.stream, x.ask.numbers.number, slot))
    return x.ask.kind === 'call' ? [...named, keyOf.call(x.link, x.ask.ask)] : named
  }
  if (x.what === 'end') return [keyOf.call(x.end.link, x.end.ask), ...new Set(x.end.writes.map((w) => keyOf.writes(slotOfStep(w.change.rows[0] as Step))))]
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
  const out: Input[] = []
  if (kind === HAND_IN) {
    for (const r = new Reader(body); !r.done();) {
      const link = r.u32(), verb = r.u8(), flags = r.u8(), m = r.take(r.u32())
      if (verb === ASK) out.push(...asked(LOCAL + link, true, flags, m))
    }
  }
  return out
}

/** A tick's wall time. */
const wallOf = (body: Uint8Array): number => new Reader(body, 8).u64OrBig()

/**
 * One file of a tape: where the inputs looked for are in it, three numbers each, so that one is
 * found at once and a file of 64 MiB costs little memory. Nothing else of it is kept.
 */
class File {
  readonly #path: string
  #at = TAPE_HEAD
  #count = 0
  #keys = new Uint32Array(1024)
  #ats = new Float64Array(1024)
  #times = new Float64Array(1024)
  /** The time it has been read to. */
  time = 0

  constructor(file: string) { this.#path = file }

  /** Its first tick's time, 0 if it has none yet; null for a file that is gone or has no head yet. */
  from(): number | null {
    const b = new Uint8Array(TAPE_HEAD)
    const n = this.#open((fd) => fs.readSync(fd, b, 0, TAPE_HEAD, 0))
    if (n !== TAPE_HEAD) return null
    readHead(new Reader(b), TAPE_KIND, TAPE_VERSION, this.#path)
    let from = 0
    this.#walk(TAPE_HEAD, (kind, body) => {
      if (kind === TICK) from = wallOf(body)
      return from === 0
    }, ONE)
    return from
  }

  /** Notes what came since the last look, and gives `linkUp` each link that came up. */
  more(linkUp: (link: number, hello: Hello) => void): void {
    this.#at = this.#walk(this.#at, (kind, body, at) => {
      if (kind === TICK) this.time = wallOf(body)
      else if (kind === LINK_UP) {
        const r = new Reader(body)
        linkUp(r.u32(), readHello(r.take(r.left())))
      } else for (const x of inputsOf(kind, body)) for (const key of keysOf(x)) this.#note(key, at)
      return true
    })
  }

  #note(key: number, at: number): void {
    if (this.#count === this.#keys.length) {
      const wide = this.#count * 2
      const [keys, ats, times] = [new Uint32Array(wide), new Float64Array(wide), new Float64Array(wide)]
      keys.set(this.#keys), ats.set(this.#ats), times.set(this.#times);
      [this.#keys, this.#ats, this.#times] = [keys, ats, times]
    }
    this.#keys[this.#count] = key
    this.#ats[this.#count] = at
    this.#times[this.#count++] = this.time
  }

  /** Each input with the key `key`, when it came and where its event is; `only`, those that came at that time. */
  * find(key: number, only: number | null = null): Generator<{ x: Input, time: number, at: number }> {
    for (let i = this.#keys.indexOf(key); i >= 0 && i < this.#count; i = this.#keys.indexOf(key, i + 1)) {
      if (only !== null && this.#times[i] !== only) continue
      let found: Input[] = []
      this.#walk(this.#ats[i] as number, (kind, body) => {
        found = inputsOf(kind, body).filter((x) => keysOf(x).includes(key))
        return false
      }, ONE)
      for (const x of found) yield { x, time: this.#times[i] as number, at: this.#ats[i] as number }
      // The others of its event with this key were given with it.
      while (this.#ats[i + 1] === this.#ats[i]) i++
    }
  }

  #open<T>(use: (fd: number) => T): T | null {
    let fd: number
    try {
      fd = fs.openSync(this.#path, 'r')
    } catch (e) {
      // The oldest go as the newest are made.
      if ((e as NodeJS.ErrnoException).code === 'ENOENT') return null
      throw e
    }
    try {
      return use(fd)
    } finally {
      fs.closeSync(fd)
    }
  }

  /** Gives `take` each whole event from `at` on until it says no, and where it stopped. */
  #walk(at: number, take: (kind: number, body: Uint8Array, at: number) => boolean, piece = PIECE): number {
    this.#open((fd) => {
      for (let size = piece; ;) {
        const b = new Uint8Array(size)
        const n = fs.readSync(fd, b, 0, size, at)
        let from = 0
        for (;;) {
          // An event is its kind, its length and its body; one not whole yet is read at the next look.
          let [i, len, scale, x] = [from + 1, 0, 1, 0x80]
          while (i < n && x >= 0x80) {
            x = b[i++] as number
            len += (x & 0x7f) * scale
            scale *= 128
          }
          if (x >= 0x80 || i + len > n) break
          const on = take(b[from] as number, b.subarray(i, i + len), at + from)
          from = i + len
          if (!on) return
        }
        at += from
        if (n < size) return
        // A whole piece with no end of an event in it: the event is longer.
        if (from === 0) size *= 4
      }
    })
    return at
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

  constructor(dir: string) {
    this.#dir = dir
    this.name = path.basename(dir)
  }

  /** Looks for files made since. */
  more(): void {
    for (const name of fs.readdirSync(this.#dir)) {
      const [, thread, n] = /^tape-(\d+)-(\d+)$/.exec(name)?.map(Number) ?? []
      if (thread === undefined || n === undefined || this.#parts.some((p) => p.thread === thread && p.n === n)) continue
      this.#parts.push({ thread, n, file: new File(path.join(this.#dir, name)), from: 0, read: false })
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

  /** The disk id of the server at the other end of a link, null for a client: a link that came up before the files read so far is looked for in the older ones. */
  #peer(link: number): string | null {
    for (let i = this.#parts.length - 1; i >= 0 && !this.#links.has(link); i--) this.#read(this.#parts[i] as Part)
    const hello = this.#links.get(link)
    return hello?.role === 'member' ? hexOf(hello.disk) : null
  }

  arrivals(name: Name, time: number, tableOf: (id: string) => string | null): Arrival[] {
    const out: Arrival[] = []
    for (const f of this.#near(time)) for (const { x, time } of f.find(keyOf.ask(name.stream, name.number, name.slot))) {
      if (x.what !== 'ask') continue
      const a = x.ask
      if (a.numbers.stream !== name.stream || BigInt(a.numbers.number) !== BigInt(name.number) || !slotsOf(a).has(name.slot) || (a.check?.name ?? tableOf(hexOf(a.resource))) !== name.table) continue
      const peer = x.own ? null : this.#peer(x.link)
      out.push({ time, start: this.name, from: x.own ? 'own' : peer === null ? 'client' : 'server', peer, copy: a.copy, link: x.link, ask: a.ask, method: a.call?.method ?? null })
    }
    return out
  }

  /** The last end of a call: one before it clashed, or a write of it was refused, and the method ran on. */
  ended({ link, ask }: { link: number, ask: number }, time: number): { time: number, end: Last, file: File, at: number } | null {
    let last = null
    for (const file of this.#near(time)) for (const { x, time, at } of file.find(keyOf.call(link, ask))) if (x.what === 'end' && x.end.link === link && x.end.ask === ask) last = { time, end: x.end, file, at }
    return last
  }

  /** The calls whose methods wrote `w` at `time`, in the order of what they wrote, one for each write, by what names them in the log. */
  callsOf(w: Wrote, time: number, tableOf: (id: string) => string | null): Name[] {
    const slot = slotOfStep(w.key[0] as Step), out: Name[] = []
    // A line's time is its leader's own, to the tick.
    for (const f of this.#near(time)) for (const { x, at } of f.find(keyOf.writes(slot), time)) {
      if (x.what !== 'end') continue
      const wrote = x.end.writes.filter(({ change: c, room }) => (room === true ? c.rows[0] === w.key[0] : c.rows.length === w.key.length && c.rows.every((s, i) => s === w.key[i]) && (c.type === 'remove' && c.path.length === 0) === w.removes))
      const last = wrote.length === 0 ? null : this.ended(x.end, time)
      if (last?.file !== f || last.at !== at) continue
      const call = this.#call(x.end, time)
      if (call === null || (call.check?.name ?? tableOf(hexOf(call.resource))) !== w.table) continue
      for (const _ of wrote) out.push({ table: w.table, stream: call.numbers.stream, number: call.numbers.number, slot })
    }
    return out
  }

  #call({ link, ask }: Last, time: number): Ask | null {
    for (const f of this.#near(time)) for (const { x } of f.find(keyOf.call(link, ask))) if (x.what === 'ask' && x.link === link && x.ask.ask === ask) return x.ask
    return null
  }

  told(peer: string, ask: number, time: number): Told | null {
    for (const f of this.#near(time)) for (const { x, time } of f.find(keyOf.answer(ask))) {
      if (x.what === 'answer' && x.ask === ask && this.#peer(x.link) === peer) return { time, code: x.code }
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

  /** Whether it was recorded at `time` and after it. */
  past(time: number): boolean { return this.#near(time).some((f) => f.time > time) && this.#parts.some((p) => p.from <= time) }
}

/** One server's recording: all its starts. */
export class Recording {
  readonly #runs: string
  readonly #starts = new Map<string, Start>()
  readonly #tableOf: (id: string) => string | null

  /** `tableOf` names a table by its id, as the root's folder knows it. */
  constructor(root: string, tableOf: (id: string) => string | null) {
    this.#runs = path.join(root, 'runs')
    this.#tableOf = tableOf
  }

  /** Looks for starts and files made since the last look. */
  more(): void {
    if (!fs.existsSync(this.#runs)) return
    for (const name of fs.readdirSync(this.#runs).sort()) {
      const start = this.#starts.get(name) ?? new Start(path.join(this.#runs, name))
      this.#starts.set(name, start)
      start.more()
    }
  }

  /** Each copy that came of the write or the call `name`, about `time`. */
  arrivals(name: Name, time: number): Arrival[] { return [...this.#starts.values()].flatMap((s) => s.arrivals(name, time, this.#tableOf)) }

  /** How the call `a` ended here; null where its method ran at another server, or is not one on a row. */
  ended(a: Arrival): Ended | null {
    const e = a.method === null ? undefined : this.#starts.get(a.start)?.ended(a, a.time)
    return e === undefined || e === null ? null : { time: e.time, ...e.end.end }
  }

  /** The calls whose methods wrote `w` at `time`, in the order of what they wrote, one for each write; none where this server did not lead then. */
  callsOf(w: Wrote, time: number): Name[] { return [...this.#starts.values()].flatMap((s) => s.callsOf(w, time, this.#tableOf)) }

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

  /** Whether the server was recorded at `time` and after it: then what it has no frame of did not come. */
  past(time: number): boolean { return [...this.#starts.values()].some((s) => s.past(time)) }
}

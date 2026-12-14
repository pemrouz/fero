// The main thread (server/DESIGN.md 2.7; 2.10, as built at S5): one a server life. It waits for
// its wake and never polls (`main-wake.1`): woken, it takes until a take gives nothing, hands
// each item on in the order it came, and at the step's end hands its writes down in one
// crossing. The shell makes it with the founding the server runs and names it with useMain; in
// slice 1a the shell is a test world's runner, which steps each server life itself.
//
//   turn()    only from a wake: take into the room until a take gives 0, each item handed on
//   finish()  every server step's end: the life's client ticked and, when it asked, drained,
//             and one hand-in when the step left own asks; with main-wake.1 off, a poll after it
//
// Own asks (2.10, as built at S5a): a server's own writes go through one client step object a
// life (client/src/client.ts), on the line link, local link 0. The shell gives a maker for it,
// and the life makes it at its first own write; this file names only its type, so `data` is not
// loaded with it. Each ASK the client seals goes into the step's one hand-in as the local link
// and the whole message; each kind 9 item comes back to the client as a frame of its message.
//
// Items (server/items.ts) go: leadership to the table of who leads each group; notices to
// nothing while nothing listens (S6's backing tells `data`); a local reader's batches and end
// to that reader; an answer to an own ask to the life's client; an opened resource to the open
// that waits on its number. A local reader's
// callback is app code and runs in a fault boundary (`fault.1`): a throw is one line of the
// fault printer and the turn goes on.
import { line } from './line.ts'
import { ANSWERS, BATCH, ENDED, type Group, type Item, LEADERSHIP, NOTICES, OPENED, readItems } from './items.ts'
import { rule } from '../client/src/rule.ts'
import { mono } from '../client/src/world.ts'
import { CLIENT_ROOT, type Printer, printer } from '../client/src/fault.ts'
import { Writer } from '../client/src/codec/num.ts'
import { putValue } from '../client/src/codec/value.ts'
import { ENDED as END_ENDED, type End, putEnd, readSub } from '../client/src/codec/flow.ts'
import { ASK, MESSAGE_HEAD, SUB, beginFrame, putMessage, readFrame, sealFrame } from '../client/src/codec/frame.ts'
import type { Client, ClientOptions } from '../client/src/client.ts'

/** A take's room: 1 MiB. An item past it makes Node panic, the caller's fault (7.2). */
export const TAKE_ROOM = 1 << 20

/** fero's server files, as their URL's prefix, for the fault printer's place. */
export const SERVER_ROOT: string = new URL('./', import.meta.url).href

/** Call 8's options in slice 1a: the empty object, since Node reads no option yet (7.2). */
const NO_OPTIONS: Uint8Array = (() => {
  const w = new Writer(8)
  putValue(w, {})
  return w.copy()
})()

/** What the shell founds this server's groups with. In slice 1a the world's: three voters or one. */
export interface Founding { readonly voters: number }

/** The line's one local link: call 1 and call 3 serve local link 0 alone in slice 1. */
const LINE_LINK = 0

/**
 * Makes a server life's client for its own asks, on the line (`line: true`), with the project
 * the shell knows. The shell's; in slice 1a the world's runner, and none with its Rust clients.
 */
export type MakeClient = (o: Omit<ClientOptions, 'project'>) => Client

/** A local reader in this process (call 3): app code, called in a fault boundary. */
export interface LocalReader {
  /** One committed batch of `group`. Its bytes are a view of the take's room, good until the next take. */
  batch(group: Group, batch: Uint8Array): void
  /** Its subscription ended. */
  end(end: End): void
}

/** A resource this life opened (call 8). */
interface Res {
  readonly name: string
  readonly number: number
  /** Settles once kind 10 names its number. */
  readonly opened: Promise<void>
  readonly done: () => void
  ready: boolean
  /** Its id, from kind 10; null until then. */
  id: Uint8Array | null
  /** Handles given out and not destroyed. */
  handles: number
}

/** Where fresh sub numbers start: app code may give its own local readers any number below. */
export const FRESH_BASE = 2 ** 31

/** What a step's start ticks: a deriver's runner. */
export interface Ticker {
  /** Gives whether the tick moved something that may leave app code a reaction to run. */
  tick(now: number): boolean
  /** When it next needs a tick, or null. */
  due(): number | null
}

/** A group's key in the leadership table. */
const groupKey = (g: Group): string => `${Array.from(g.id, (b) => b.toString(16).padStart(2, '0')).join('')}:${g.group}`

const sameId = (a: Uint8Array, b: Uint8Array): boolean => a.length === b.length && a.every((x, k) => x === b[k])

export class Main {
  readonly founding: Founding
  readonly #print: Printer
  readonly #room = new Uint8Array(TAKE_ROOM)
  readonly #byName = new Map<string, Res>()
  readonly #byNumber = new Map<number, Res>()
  readonly #readers = new Map<number, { reader: LocalReader, resource: Uint8Array, group: number }>()
  readonly #leads = new Map<string, { leads: boolean, term: number }>()
  /** The step's own asks for its hand-in, each the local link and a whole ASK, and their count. */
  readonly #out = new Writer(0)
  #asks = 0
  /** The life's client for own asks, made at its first own write, and its maker. */
  readonly #maker: MakeClient | null
  #client: Client | null = null
  /** Whether the client asked for a drain. */
  #drain = false
  /** Own asks handed in and kind 9 items taken in this life, for the counted pins (5.4). */
  readonly counts = { handIns: 0, asks: 0, answers: 0 }
  /** Whether the step may have left app code a promise reaction to run. */
  #reacting = false
  /** The highest sub number made in this life, and the subs closed since the last whole turn (the deriver page's 6.4, R4a pick 3). */
  #lastSub = 0
  /** Each closed sub, with the count of take loops begun when it closed. */
  readonly #closed = new Map<number, number>()
  #loops = 0
  /** Who waits for the next turn whose takes gave bytes (R4a pick 4). */
  #takers: (() => void)[] = []
  /** What each step's `begin()` ticks with the step's time: each deriver's runner. */
  readonly #tickers = new Set<Ticker>()
  /** One line for the deriver's prints; the shell's, else the error stream. */
  readonly say: (line: string) => void

  constructor(o: { founding: Founding, print?: Printer, client?: MakeClient, say?: (line: string) => void }) {
    if (!Number.isInteger(o.founding.voters) || o.founding.voters < 1) throw new Error('fero: a founding of no voter')
    this.founding = o.founding
    this.#print = o.print ?? printer(undefined, [CLIENT_ROOT, SERVER_ROOT])
    this.#maker = o.client ?? null
    this.say = o.say ?? ((line) => { console.error(line) })
  }

  /** The fault printer app code's throws go to. */
  get print(): Printer { return this.#print }

  /**
   * The life's client for its own asks: made at the first call, on the line, or null when the
   * shell gave no maker. Made inside a step, so its session and span are this life's bytes.
   */
  client(): Client | null {
    if (this.#client !== null || this.#maker === null) return this.#client
    this.#client = this.#maker({
      line: true,
      wake: () => { this.#drain = true },
      // A frame the client cannot take on the line is Node's fault or the line's: it goes up.
      fault: (_link, e) => { throw e },
      now: mono(),
      print: this.#print,
    })
    return this.#client
  }

  /** The turn: only from a wake. */
  turn(): void { this.#takeAll() }

  /**
   * The step's end: the client's tick and, when it asked, its drain; one hand-in when the step
   * left own asks; the main thread then waits for its wake.
   */
  /**
   * A step's start, before its turn: each ticker ticked with the step's time. A tick that moved
   * something, a deriver's pause ended, may have left app code a reaction to run in the step.
   */
  begin(): void {
    const now = mono()
    for (const t of this.#tickers) if (t.tick(now)) this.#reacting = true
  }

  /** How many tickers tick at each step's start. */
  get ticking(): number { return this.#tickers.size }

  /** The earliest time a ticker wants a step, or null: a shell that steps a server only on a wake gives one then. */
  due(): number | null {
    let at: number | null = null
    for (const t of this.#tickers) {
      const d = t.due()
      if (d !== null && (at === null || d < at)) at = d
    }
    return at
  }

  finish(): void {
    const now = mono()
    const c = this.#client
    if (c !== null) {
      c.tick(now)
      if (this.#drain) {
        this.#drain = false
        const d = c.drain()
        if (d.dial.length > 0 || d.close.length > 0) throw new Error('fero: the line client dialed or closed a link')
        for (const f of d.frames) this.#hand(f.link, f.bytes)
      }
    }
    if (this.#out.n > 0) {
      const took = line().handIn(this.#out.b, this.#out.n)
      if (took !== this.#asks) throw new Error(`fero: Node took ${took} own asks of the ${this.#asks} handed in`)
      this.counts.handIns++
      this.counts.asks += this.#asks
      this.#out.n = 0
      this.#asks = 0
    }
    // Off, a poll after the hand-in: a take the kernel never woke it for (J13).
    if (rule('main-wake.1', () => false, true)) this.#takeAll()
    this.#reacting = false
  }

  /** Whether the step settled a promise, so app code may have a reaction to run before finish(). */
  started(): boolean { return this.#reacting }

  /** A step that settles, or may settle, a promise of app code's: the open's. */
  reacts(): void { this.#reacting = true }

  /** A frame the client sealed on the line: each ASK into the hand-in, as the local link and the whole message. */
  #hand(link: number, frame: Uint8Array): void {
    if (link !== LINE_LINK) throw new Error(`fero: the line client sealed a frame on link ${link}`)
    for (const m of readFrame(frame).messages) {
      if (m.verb !== ASK) throw new Error(`fero: the line client sent a message of verb ${m.verb}`)
      this.#out.u32(LINE_LINK)
      putMessage(this.#out, m)
      this.#asks++
    }
  }

  #takeAll(): void {
    const l = line()
    const loop = ++this.#loops
    let took = false
    for (let n = l.take(this.#room); n > 0; n = l.take(this.#room)) {
      took = true
      for (const it of readItems(this.#room, n)) this.#item(it)
    }
    // A sub closed before this loop began: whatever Node held for it has come by now (R4a pick 3).
    for (const [sub, at] of this.#closed) if (at < loop) this.#closed.delete(sub)
    if (!took || this.#takers.length === 0) return
    const t = this.#takers
    this.#takers = []
    for (const f of t) f()
    this.#reacting = true
  }

  #item(it: Item): void {
    switch (it.kind) {
      case LEADERSHIP:
        // A loss ends the group's runs (S7) and its own asks wait `unknown` (S5a).
        this.#leads.set(groupKey(it.group), { leads: it.gained, term: it.term })
        return
      case NOTICES:
        // Nothing listens before S6's backing: the notices are passed over by their length.
        return
      case ANSWERS: {
        // An answer to an own ask: to the life's client, as a frame of its one message.
        const c = this.#client
        if (c === null) throw new Error(`fero: an answer to own ask ${it.ask}, in a life that made no own ask`)
        if (it.link !== LINE_LINK) throw new Error(`fero: an answer on local link ${it.link}; slice 1 has local link 0 alone`)
        const f = new Writer(it.message.length + 16)
        beginFrame(f)
        f.raw(it.message)
        sealFrame(f)
        this.counts.answers++
        // It may settle a write's promise: app code may have a reaction to run.
        this.#reacting = true
        c.deliver(LINE_LINK, f.copy())
        return
      }
      case BATCH: {
        // A sub this life closed: a take made before its close may still name it (R4a pick 3).
        if (this.#closed.has(it.sub)) return
        const held = this.#readers.get(it.sub)
        if (held === undefined) throw new Error(`fero: a batch for sub ${it.sub}, which this main thread never made`)
        // A local reader serves one group: a batch of another is Node's fault (2.10, as built at S5).
        if (it.group.group !== held.group || !sameId(it.group.id, held.resource)) {
          throw new Error(`fero: a batch of group ${it.group.group} for sub ${it.sub}, a reader of group ${held.group} or of another resource`)
        }
        this.#guard('local reader', () => held.reader.batch(it.group, it.batch))
        // A reader may settle a promise app code awaits, as a deriver's loop does (R4b).
        this.#reacting = true
        return
      }
      case ENDED: {
        if (this.#closed.has(it.sub)) return
        const held = this.#readers.get(it.sub)
        if (held === undefined) throw new Error(`fero: an end for sub ${it.sub}, which this main thread never made`)
        this.#readers.delete(it.sub)
        this.#guard('local reader', () => held.reader.end(it.end))
        this.#reacting = true
        return
      }
      case OPENED: {
        const r = this.#byNumber.get(it.number)
        if (r === undefined) throw new Error(`fero: resource ${it.number} opened, which this main thread never opened`)
        if (r.ready) throw new Error(`fero: resource ${it.number} opened twice`)
        r.ready = true
        r.id = it.id.slice()
        this.#reacting = true
        r.done()
        return
      }
    }
  }

  /** Runs app code: a throw is one line of the fault printer, never into the turn (`fault.1`). */
  #guard(where: string, fn: () => void): void {
    // Off, the throw goes up through the turn (J9).
    if (rule('fault.1', () => true, false)) {
      try {
        fn()
      } catch (e) {
        this.#print(where, e)
      }
    } else {
      fn()
    }
  }

  /** Whether this life's copy of a group leads, and in which term, as kind 3 last said. */
  leads(group: Group): { leads: boolean, term: number } | undefined { return this.#leads.get(groupKey(group)) }

  /**
   * Opens `name` as a server's resource: call 8 the first time in this life, else the open
   * already made. Gives a promise that settles once kind 10 names its number.
   */
  open(name: string): Promise<void> {
    this.#reacting = true
    return (this.#byName.get(name) ?? this.#make(name)).opened
  }

  /** Opens a system resource with no handle, as the world's `#sessions` stands in until S5b. */
  system(name: string): void {
    if (!this.#byName.has(name)) this.#make(name)
  }

  #make(name: string): Res {
    const number = line().open(name, NO_OPTIONS)
    if (this.#byNumber.has(number)) throw new Error(`fero: Node gave ${name} the number of an open resource, ${number}`)
    let done: () => void = () => {}
    const opened = new Promise<void>((ok) => { done = ok })
    const r: Res = { name, number, opened, done, ready: false, handles: 0, id: null }
    this.#byName.set(name, r)
    this.#byNumber.set(number, r)
    return r
  }

  /** The number call 8 gave `name`, while it is open. */
  number(name: string): number | undefined { return this.#byName.get(name)?.number }

  /** `name`'s id, once kind 10 named it, while it is open. */
  idOf(name: string): Uint8Array | undefined { return this.#byName.get(name)?.id ?? undefined }

  /** Turns listening to `name` on or off (call 7), for the whole row. */
  listen(name: string, on: boolean): void {
    const r = this.#byName.get(name)
    if (r === undefined) throw new Error(`fero: a listen to ${name}, which is not open`)
    line().listen(r.number, on, null)
  }

  /** Settles at the end of the next turn whose takes gave bytes. */
  nextTake(): Promise<void> { return new Promise((ok) => { this.#takers.push(ok) }) }

  /** Ticks `t` at each step's `begin()`, until the function given back is called. */
  ticker(t: Ticker): () => void {
    this.#tickers.add(t)
    return () => { this.#tickers.delete(t) }
  }

  /** A sub number no subscription of this life holds: one above the highest made, from 2^31 up, so app code may number its own below. */
  fresh(): number { return Math.max(this.#lastSub, FRESH_BASE) + 1 }

  /** Closes local reader `sub` (call 3, an `END` of code `end`, as the client's own close); anything that still names it is dropped. */
  unsub(sub: number): void {
    if (!this.#readers.delete(sub)) return
    this.#closed.set(sub, this.#loops + 1)
    const w = new Writer(16)
    putEnd(w, { sub, code: END_ENDED, where: null, earliest: null })
    line().sub(w.copy())
  }

  /** A handle of `name` given out. */
  hold(name: string): void {
    const r = this.#byName.get(name)
    if (r === undefined) throw new Error(`fero: a handle of ${name}, which is not open`)
    r.handles++
  }

  /** A handle of `name` destroyed: whether it was the last. */
  release(name: string): boolean {
    const r = this.#byName.get(name)
    if (r === undefined || r.handles === 0) return false
    r.handles--
    return r.handles === 0
  }

  /** Closes `name` (call 8's close): its copies go. */
  close(name: string): void {
    const r = this.#byName.get(name)
    if (r === undefined) return
    this.#byName.delete(name)
    this.#byNumber.delete(r.number)
    line().close(r.number)
  }

  /**
   * A local reader (call 3): one SUB message, whole, on local link 0; the reader is kept by
   * its sub number until its end. Gives the sub number.
   */
  sub(message: Uint8Array, reader: LocalReader): number {
    if (message[0] !== SUB || message.length < MESSAGE_HEAD) throw new Error('fero: a local reader takes one SUB message')
    const s = readSub(message.subarray(MESSAGE_HEAD))
    if (this.#readers.has(s.sub)) throw new Error(`fero: sub ${s.sub} is already a reader's`)
    line().sub(message)
    this.#readers.set(s.sub, { reader, resource: s.resource, group: s.group })
    if (s.sub > this.#lastSub) this.#lastSub = s.sub
    return s.sub
  }
}

let current: Main | null = null

/**
 * Internal, not part of the API: names the process's one main thread, which a server's open
 * runs on; null takes it away. The shell calls it; in slice 1a, a test world's runner.
 */
export const useMain = (m: Main | null): void => { current = m }

/** The process's main thread, or null when no server runs here. */
export const currentMain = (): Main | null => current

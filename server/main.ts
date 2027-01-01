// The main thread (server/DESIGN.md 2.7; 2.10): one a server life. It waits for its wake and
// never polls (`main-wake.1`): woken, it takes until a take ends without kind 13 (SHAPES 10.3),
// hands each item on in the order it came, and at the step's end hands its writes down in one
// crossing. The shell makes it with the founding the server runs and names it with useMain:
// shell.ts in a live process, the runner in a test world.
//
//   turn()    only from a wake: take into the room until a take ends without kind 13, each item
//             handed on
//   finish()  every server step's end: the life's client ticked and, when it asked, drained,
//             and one hand-in when the step left own asks; with main-wake.1 off, a poll after it
//
// Own asks (2.10): a server's own writes go through one client step object a life
// (client/src/client.ts), on the line link, local link 0. The shell gives a maker for it, and
// the life makes it at its first own write; this file names only its type, so `data` is not
// loaded with it. Each ASK the client seals goes into the step's one hand-in as the local link
// and the whole message; each kind 9 item comes back to the client as a frame of its message.
//
// Calls (2.9): a call up, kind 2, runs its method's handler, from the table its resource's open
// gave. A call on a row or a partition is a step (handler/step.ts), bound to the term its group's
// copy leads in: it asks its questions by call 10, in the turn and its microtasks (handler/steps.ts),
// and a loss of the group, or a later term, lets it go. A call on the root is a run (handler/run.ts):
// its own asks go through the life's client on a stream of its own, its id drawn from the life's
// bytes, and at finish() its end goes down, a call 1 entry before the own asks. A close of the
// resource ends both.
//
// Items (server/items.ts) go: leadership to the table of who leads each group; notices and
// read-again items to their resource's backing, which tells `data` each take as one commit
// while `data` listens and passes them over otherwise; a local reader's batches and end to that
// reader; an answer to an own ask to the life's client; an opened resource to the open that
// waits on its number. A local reader's callback is app code and runs in a fault boundary
// (`fault.1`): a throw is one line of the fault printer and the turn goes on, and so is a
// sink's or a view's throw in a take's commit.
//
// The backing (2.8): the shell gives a maker of backed sources, one `data` Runtime a life
// (server/backing.ts, the one file that loads `data`); a resource's source is made at the first
// read of a handle's `data`. This file names only its types.
import { type Line, type Waiting, type Why, line } from './line.ts'
import { AGAIN, ANSWERS, BATCH, CALL, CHECK, DROPPED, ENDED, FRESH, type Group, type Item, LEADERSHIP, MORE, NOTICES, OPENED, type SlotRun, WAITS, readItems } from './items.ts'
import type { Backed, Data, MakeData, ToldItem } from './backing.ts'
import { type Check, Looks, wordOn } from './check.ts'
import { type Method, type Methods, fits, namesOf } from './handler/methods.ts'
import { type Own, Run } from './handler/run.ts'
import { Step } from './handler/step.ts'
import { Steps } from './handler/steps.ts'
import { Room } from './rows.ts'
import { Copy } from './handler/reads.ts'
import { type Given, Noted, Notes } from './handler/given.ts'
import { rule } from '../client/src/rule.ts'
import { mono, now as wall } from '../client/src/world.ts'
import { CLIENT_ROOT, type Printer, printer } from '../client/src/fault.ts'
import { type FeroError, refused } from '../client/src/error.ts'
import { Timers, soonest } from '../client/src/net.ts'
import { Unread } from '../client/src/unread.ts'
import { Writer, hexOf, sameBytes } from '../client/src/codec/num.ts'
import { putValue } from '../client/src/codec/value.ts'
import { BAD_PATH, END_CODE, NO_SUCH_METHOD } from '../client/src/codec/code.ts'
import { type Rows, depthOf, otherRows } from '../client/src/shape.ts'
import { type End, putEnd, readSub } from '../client/src/codec/flow.ts'
import { ASK, MESSAGE_HEAD, SUB, beginFrame, putMessage, readFrame, sealFrame } from '../client/src/codec/frame.ts'
import type { Client, ClientOptions } from '../client/src/client.ts'
import { KEYS } from '../client/src/opening.ts'
import type { Resource } from '../client/src/opens.ts'
import type { Ask } from '../client/src/codec/ask.ts'
import { slotOfStep } from '../client/src/codec/slot.ts'

/** A take's room: 1 MiB. An item past it makes Node panic, the caller's fault (7.2). */
export const TAKE_ROOM = 1 << 20

/** fero's server files, as their URL's prefix, for the fault printer's place. */
export const SERVER_ROOT: string = new URL('./', import.meta.url).href

/** What an open says of its resource, checked: what rows it holds, its methods (2.9) and its check (spec/RULES.md). */
export interface Asks { readonly rows: Rows, readonly methods: Methods | null, readonly check: Check | null }
const PLAIN: Asks = { rows: true, methods: null, check: null }

/**
 * What an open gives call 8, as a value's bytes: its `rows` when not plain (`resource-shape.1`),
 * the names of `methods`, for the plain writes Node refuses (spec/METHODS.md pick 15), and `check:
 * true` for writes that wait for one (spec/RULES.md). Node reads no other (2.10, check 8).
 */
export const openingOf = ({ rows, methods, check }: Asks): Uint8Array => {
  const names = namesOf(methods)
  const w = new Writer(8)
  putValue(w, { ...(rows === true ? {} : { rows }), ...(names === '' ? {} : { methods: names }), ...(check === null ? {} : { check: true }) })
  return w.copy()
}

/**
 * What the shell founds this server's groups with: in a world its voters, three or one; on a
 * live server (spec/SHELL.md 2.8) also its hosts, each a voter.
 */
export interface Founding {
  readonly voters: number
  /** The cluster's addresses, in order; none in a world. */
  readonly hosts?: readonly string[]
}

/** The line's one local link: call 1 and call 3 serve local link 0 alone in slice 1. */
const LINE_LINK = 0

/** Call 1's verb for a run's end (2.9, "In Node", item 5), for a check's word and for the notes (SHAPES 10.2); an own ask's is ASK. */
const RUN_END = 0
const WORD = 254
const NOTES = 255

/**
 * Makes a server life's client for its own asks, on the line (`line: true`), with the project
 * the shell knows. The shell's or the world's runner, which gives none with its Rust clients.
 */
export type MakeClient = (o: Omit<ClientOptions, 'project'>) => Client

/** A local reader in this process (call 3): app code, called in a fault boundary. */
export interface LocalReader {
  /** One committed batch of `group`. Its bytes are a view of the take's room, good until the next take. */
  batch(group: Group, batch: Uint8Array): void
  /** Its subscription ended. */
  end(end: End): void
}

/** A handle's hold of its resource: of that one table, also once it is removed and its name is opened again. */
export interface Held {
  readonly name: string
  /** Whether `fero.drop()` removed its table (spec/DROP.md 3), so it is closed here. */
  readonly dropped: boolean
}

/** This process's own removal of a table: where that is open, whether the removal knows that table yet, and its `end`, for its caller. `over` is told as kind 17 closes the table here, of what `rest` gave. */
interface Removal { at: Res, named: boolean, readonly end: Promise<void>, readonly over: (rest: Promise<void> | null) => void }

/** A resource this life opened (call 8). */
interface Res extends Held {
  /** Call 8's number for it: another once the table its open waited for was removed. */
  number: number
  dropped: boolean
  /** This process's own removals of its table under way: an open of the name waits for them. */
  readonly drops: Set<Removal>
  /** Settles once kind 10 names its number; rejects when the life ends first. */
  readonly opened: Promise<void>
  readonly done: () => void
  readonly fail: (e: Error) => void
  ready: boolean
  /** Handles given out and not closed. */
  handles: number
  /** What each of them asked to be told by, should its table be removed. */
  readonly removals: Set<() => void>
  /** Its id and layout, as kind 10 gave them; the id null until then. */
  id: Uint8Array | null
  layout: readonly SlotRun[]
  /** What the open that made call 8 gave. */
  readonly asks: Asks
  /** Whether `Main.system` opened it, with no handle and so no backing. */
  readonly system: boolean
  /** Its backed source, made at the first read of a handle's `data` (2.8). */
  backed: Backed | null
  /** What a handler's reads are answered from, made at the first (2.9). */
  copy: Copy | null
  /** What it waits for, once kind 15 said that it waits and until this server leads its home group. */
  holder: Holder | null
  /** Once its table is broken: what each open of it fails with. */
  broken: FeroError | null
}

/** An open that waits, as health lists it (2.10): since when, the file its line names, and the line the server's log says. */
export interface Holder {
  readonly name: string
  readonly state: 'waits for a holder' | 'waits for room' | 'broken'
  readonly since: number
  readonly file: string
  readonly line: string
}

/**
 * What the server's log and health say of `name`'s open, which waits for `why` since `since`
 * (2.10; spec/DISK.md 2.3, 2.10; spec/HEAL.md 2.3, "Wired"): the one place the line's words are
 * made. With no `why`, no server is known to hold the table, and `file` is the store's.
 */
export const waitLine = (name: string, since: number, why: Waiting | null, file: string): Holder => {
  const state = 'waits for a holder'
  if (why === null) {
    return { name, state, since, file, line:
      `${name} is waiting for its data. This project's store says ${name} was made before, and no server has answered for it yet. ` +
      `If the servers that hold it will come back, start them and ${name} opens. ` +
      `Only if no copy of its data is left anywhere: stop every server, delete ${file}, and start again: ${name} is then made new and empty.` }
  }
  if (why.state === 'held') {
    return { name, state, since, file: why.file, line:
      `${name} is waiting for the server at ${why.address}, which holds its data. ${name} opens here once that server stops. ` +
      `If that server is gone for good (its computer's machine id is ${why.machine}), delete ${why.file}: ${name} then opens here.` }
  }
  const [folder, words, on] = [why.folder, `${why.code}: ${why.words}`, 'This server\'s other tables go on.']
  return why.state === 'full'
    ? { name, state: 'waits for room', since, file: folder, line:
        `${name} is waiting for room on this server's disk: ${words}. It opens once its files fit in ${folder}. ${on}` }
    : { name, state: 'broken', since, file: folder, line: `${name} is broken and stays closed on this server: ${words}. ` +
        `Its files are in ${folder}. ${on} ${name} is read again when the server starts again.` }
}

/** How long, in ms, a home copy hears of no leader before its open is said to wait (HEAL 2.3, "Wired"). */
const UNLED_MS = 10_000

/** Where `nextSub` starts: app code may give its own local readers any number below. */
export const SUB_BASE = 2 ** 31

/** What a step's start ticks: a deriver's runner. */
export interface Ticker {
  /** Gives whether the tick moved something that may leave app code a reaction to run. */
  tick(now: number): boolean
  /** When it next needs a tick, or null. */
  due(): number | null
}

/** A group's key in the leadership table. */
const groupKey = (g: Group): string => `${hexOf(g.id)}:${g.group}`

/** A run's key: its call's link and ask number. */
const runKey = (link: number, ask: number): string => `${link}:${ask}`

export class Main {
  readonly founding: Founding
  readonly #print: Printer
  /** The take room: the line's own on a live server (its addon's view, filled in place), else this life's. */
  readonly #room: Uint8Array
  readonly #byName = new Map<string, Res>()
  /** The resources this life closed, by name: a kind 2 gathered before a close can come after it. */
  readonly #closedNames = new Set<string>()
  /** What each name's first open in this life gave: kept past a close, as `#closedNames` keeps names (2.10, check 8). */
  readonly #first = new Map<string, { readonly rows: Rows, readonly options: Uint8Array }>()
  readonly #closedIds: Uint8Array[] = []
  readonly #byNumber = new Map<number, Res>()
  /** The last number call 8 gave: one up to it that is open no more was closed here. */
  #opens = 0
  readonly #readers = new Map<number, { reader: LocalReader, resource: Uint8Array, group: number }>()
  readonly #leads = new Map<string, { leads: boolean, term: number }>()
  /** The step's own asks for its hand-in, each the local link and a whole ASK, and their count. */
  readonly #out = new Writer(0)
  #asks = 0
  /** The step's words on the looks its takes brought, in the hand-in too, and the looks not whole yet. */
  #words = 0
  readonly #looks = new Looks()
  /** What the calls were given in the step (handler/given.ts). */
  readonly #notes = new Notes()
  /** The life's client for own asks, made at its first own write, and its maker. */
  readonly #maker: MakeClient | null
  #client: Client | null = null
  /** Whether the server this life ran on has stopped. */
  #ended = false
  /** Whether the client asked for a drain. */
  #drain = false
  /** The shell's maker of backed sources, or null (2.8). */
  readonly #dataMaker: MakeData | null
  /** One resource's kind 7 and kind 8 items not yet told, in take order; the first `copied` of them copied, their call 2 having ended. */
  #pending: { res: Res, items: ToldItem[], copied: number } | null = null
  /** The runs, by their call's link and ask, in the order they started. */
  readonly #runs = new Map<string, Run>()
  /** The calls that act alone, each partition's in a line. */
  readonly #steps: Steps
  /**
   * Own asks handed in and kind 9 items taken for them in this life, for the counted pins
   * (5.4); also the calls run and the runs' ends handed in.
   */
  readonly counts = { handIns: 0, asks: 0, answers: 0, calls: 0, ends: 0 }
  /** Takes told to `data` in this life (2.8). */
  told = 0
  /** Whether the step may have left app code a promise reaction to run. */
  #reacting = false
  /** The highest sub number made in this life. One up to it that no reader holds has ended or was closed. */
  #lastSub = 0
  /** Each fresh point open, by number: its resource's name and its promise's settle; the last number. */
  readonly #points = new Map<number, { name: string, settle: (reached: boolean) => void }>()
  #pointsMade = 0
  /** The points a close settled: one kind 12 for each may still come, from a take gathered before the close. */
  readonly #pointsClosed = new Set<number>()
  /** Who waits for the next turn whose takes gave bytes. */
  #takers: (() => void)[] = []
  /** The copies with a read that waits, told of a group in this turn (2.9). */
  readonly #copies = new Set<Copy>()
  /** The deadlines of what waits here, on the steps' time. */
  readonly #timers = new Timers()
  /** What each step's `begin()` ticks with the step's time: each deriver's runner. */
  readonly #tickers = new Set<Ticker>()
  /** One line for the deriver's prints; the shell's, else the error stream. */
  readonly say: (line: string) => void
  /** The failures of app code's writes and calls here, its handlers' among them, that wait to be read (`error-shape.2`). */
  readonly unread: Unread
  /** The store's file for a name: the shell's, by its settings; a world has none. */
  readonly #store: (name: string) => string
  /** Why a table's open waits, as the live server's `io` knows it; none in a world. */
  readonly #why: ((name: string) => Why | null) | null

  /** The live shell's ask for a step when the life's client wants a drain, or a run made something, outside one; none in a world. */
  readonly #poke: (() => void) | null
  /** What the live shell does once app code has nothing open here, and when it is done; none in a world. */
  readonly #closed: (() => Promise<void>) | null
  /** Whether a step runs, from its begin() to its finish()'s end: a run that ends then goes in that finish(). */
  #stepping = false
  /** A run's ask for a step, outside one (spec/SHELL.md 2.8): its end waits for none inside one. */
  readonly #runPoke = (): void => { if (!this.#stepping) this.#poke?.() }

  constructor(o: { founding: Founding, print?: Printer, client?: MakeClient, data?: MakeData, say?: (line: string) => void, store?: (name: string) => string, why?: (name: string) => Why | null, room?: Uint8Array | null, poke?: () => void, closed?: () => Promise<void> }) {
    if (!Number.isInteger(o.founding.voters) || o.founding.voters < 1) throw new Error('fero: a founding of no voter')
    if (o.founding.hosts !== undefined && o.founding.hosts.length !== o.founding.voters) throw new Error('fero: a founding whose voters are not its hosts')
    this.founding = o.founding
    this.#room = o.room ?? new Uint8Array(TAKE_ROOM)
    this.#poke = o.poke ?? null
    this.#closed = o.closed ?? null
    this.#print = o.print ?? printer(undefined, [CLIENT_ROOT, SERVER_ROOT])
    this.#maker = o.client ?? null
    this.#dataMaker = o.data ?? null
    this.say = o.say ?? ((line) => { console.error(line) })
    this.unread = new Unread(mono, this.say, [CLIENT_ROOT, SERVER_ROOT])
    this.#store = o.store ?? ((name) => `the store's file for ${name}`)
    this.#why = o.why ?? null
    this.#steps = new Steps(() => this.#line(), () => { this.#poke?.() })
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
      // The life's session holds a lease in `#sessions`, as a client's does (2.12).
      lease: true,
      // A drain asked outside a step, by app code a live server runs at any time, asks the
      // shell for a step (spec/SHELL.md 2.8); one asked in a step is that step's finish()'s.
      wake: () => { this.#drain = true; this.#runPoke() },
      // A frame the client cannot take on the line is Node's fault or the line's: it goes up.
      fault: (_link, e) => { throw e },
      clock: mono,
      print: this.#print,
    })
    return this.#client
  }

  /** Whether this life has ended: its handles take no more writes, and give no `data`. */
  get ended(): boolean { return this.#ended }

  /**
   * The line, while this life's server runs. The line is the process's, and the next server's
   * after the stop: a handle kept from this life must not reach it (spec/SHELL.md 2.12).
   */
  #line(): Line {
    if (this.#ended) throw new Error('fero: no server runs')
    return line()
  }

  /**
   * The life's end (shell.ts): no step runs any more, so what waits on one ends
   * `closed`, as at a client's `close()`: its own asks in flight, and its opens not opened yet. Its
   * calls are let go.
   */
  end(): void {
    for (const r of this.#byNumber.values()) r.copy?.close()
    for (const run of this.#runs.values()) run.close()
    this.#runs.clear()
    this.#steps.lose(() => true)
    this.#client?.end('the server\'s stop')
    // Its last hand-in, the end of the life's session with it (client DESIGN 2.7). A line a fault stopped takes none.
    try { this.finish() } catch { /* the fault was told */ }
    this.#ended = true
    for (const r of this.#byNumber.values()) if (!r.ready) r.fail(refused('closed', r.name, { detail: 'the server\'s stop while it was opening' }))
  }

  /** The turn: only from a wake. */
  turn(): void { this.#takeAll() }

  /**
   * A step's start, before its turn: each ticker ticked with the step's time. A tick that moved
   * something, a deriver's pause ended, may have left app code a reaction to run in the step.
   */
  begin(): void {
    this.#stepping = true
    const now = mono()
    this.unread.tick(now)
    if ((this.#timers.next() ?? Infinity) <= now) {
      this.#timers.tick(now)
      this.#reacting = true
    }
    for (const t of this.#tickers) if (t.tick(now)) this.#reacting = true
    if (this.#steps.tick()) this.#reacting = true
  }

  /** How many tickers tick at each step's start (for the tests). */
  get ticking(): number { return this.#tickers.size }

  /**
   * The earliest time a ticker, the life's client, a wait, a failure no one has read or a call that
   * acts alone wants a step, or null: a shell that steps a server only on a wake gives one then. The client's is its lease's
   * next renew.
   */
  due(): number | null {
    return soonest(this.tickersDue(), this.#client?.due() ?? null, this.unread.due(), this.#timers.next(), this.#steps.waits ? mono() : null)
  }

  /** The earliest time a ticker wants a step, or null: `due()` without the client's lease. */
  tickersDue(): number | null {
    return soonest(...[...this.#tickers].map((t) => t.due()))
  }

  /**
   * The step's end: the client's tick and, when it asked, its drain; one hand-in when the step
   * left own asks, ends or notes; the main thread then waits for its wake.
   */
  finish(): void {
    // The runs' ends first, in the order the runs started; the own asks after.
    let ends = 0
    for (const [k, run] of this.#runs) {
      const end = run.handIn()
      if (end !== null) {
        this.#entry(RUN_END, end)
        ends++
      }
      if (run.done) this.#runs.delete(k)
    }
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
    const { w: notes } = this.#notes
    let gave = this.#asks + this.#words + ends
    if (notes.n > 0) {
      this.#entry(NOTES, notes.bytes())
      notes.clear()
      gave++
    }
    if (gave > 0) {
      const took = this.#line().handIn(this.#out.b, this.#out.n)
      if (took !== gave) throw new Error(`fero: Node took ${took} entries of the ${gave} handed in`)
      this.#notes.trips++
      this.counts.handIns++
      this.counts.asks += this.#asks
      this.counts.ends += ends
      this.#out.n = 0
      this.#asks = this.#words = 0
    }
    // Off, a poll after the hand-in: a take the kernel never woke it for (J13).
    if (rule('main-wake.1', () => false, true)) this.#takeAll()
    this.#reacting = false
    this.#stepping = false
    if (this.#drain) this.#poke?.()
  }

  /** Whether the step settled a promise, so app code may have a reaction to run before finish(). */
  started(): boolean { return this.#reacting }

  /** A step that settles, or may settle, a promise of app code's: the open's. */
  reacts(): void { this.#reacting = true }

  /** An entry of the step's hand-in that is no message of a link. */
  #entry(verb: number, body: Uint8Array): void {
    this.#out.u32(LINE_LINK)
    this.#out.u8(verb)
    this.#out.u8(0)
    this.#out.u32(body.length)
    this.#out.raw(body)
  }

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
    if (this.#ended) return
    const l = this.#line()
    let took = false
    // A take without kind 13 left nothing behind: no take after it (SHAPES 10.3, 10.7).
    for (let more = true; more;) {
      const n = l.take(this.#room)
      this.#notes.trips++
      if (n === 0) break
      took = true
      more = false
      for (const it of readItems(this.#room, n)) {
        if (it.kind === MORE) more = true
        else this.#item(it)
        // App code in the item stopped the server: nothing is left to take, or to tell.
        if (this.#ended) return
      }
      // Items not yet told are copied: the next call 2 fills the room again (pick 8).
      const p = this.#pending
      if (p !== null) for (; p.copied < p.items.length; p.copied++) {
        const i = p.items[p.copied]!
        p.items[p.copied] = { kind: i.kind, group: i.group, body: i.body.slice() }
      }
    }
    this.#tell()
    if (this.#copies.size > 0) {
      const copies = [...this.#copies]
      this.#copies.clear()
      for (const c of copies) c.taken()
      this.#reacting = true
    }
    if (!took || this.#takers.length === 0) return
    const t = this.#takers
    this.#takers = []
    for (const f of t) f()
    this.#reacting = true
  }

  #item(it: Item): void {
    // A resource's take is told at the first item that is not its notices (pick 8).
    if (it.kind !== NOTICES && it.kind !== AGAIN) this.#tell()
    // A sink of that take may have stopped the server: no handler starts after it.
    if (this.#ended) return
    switch (it.kind) {
      case LEADERSHIP: {
        // Own asks wait for their `unknown`.
        this.#leads.set(groupKey(it.group), { leads: it.gained, term: it.term })
        const r = this.#withId(it.group.id)
        if (r !== undefined && it.gained && it.group.group === 0) r.holder = null
        // A leader this main thread sees change: own asks waiting out the line wait go now
        // (spec/SHELL.md 2.8).
        this.#client?.resend()
        // A loss, or a gain in a later term, lets the group's steps go (2.9 step 7).
        this.#steps.lose(({ at }) => at.number === r?.number && at.group === it.group.group && (!it.gained || it.term > at.term))
        return
      }
      case CALL:
        this.#call(it.link, it.ask)
        return
      case NOTICES:
      case AGAIN:
        this.#notices(it.group, { kind: it.kind, group: it.group.group, body: it.kind === NOTICES ? it.notices : it.rows })
        return
      case ANSWERS: {
        // An answer to an own ask: to the life's client, as a frame of its one message.
        const c = this.#client
        if (c === null) throw new Error(`fero: an answer to own ask ${it.ask}, in a life that made no own ask`)
        if (it.link !== LINE_LINK) throw new Error(`fero: an answer on local link ${it.link}; there is local link 0 alone`)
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
        const held = this.#readerOf(it.sub, 'a batch')
        if (held === undefined) return
        // A local reader serves one group: a batch of another is Node's fault (2.10).
        if (it.group.group !== held.group || !sameBytes(it.group.id, held.resource)) {
          throw new Error(`fero: a batch of group ${it.group.group} for sub ${it.sub}, a reader of group ${held.group} or of another resource`)
        }
        this.#guard('local reader', () => held.reader.batch(it.group, it.batch))
        // A reader may settle a promise app code awaits, as a deriver's loop does.
        this.#reacting = true
        return
      }
      case ENDED: {
        const held = this.#readerOf(it.sub, 'an end')
        if (held === undefined) return
        this.#readers.delete(it.sub)
        this.#guard('local reader', () => held.reader.end(it.end))
        this.#reacting = true
        return
      }
      case FRESH: {
        // A point of a resource this life closed was settled at the close (2.13); any other
        // point not open was never asked, or has ended before.
        const p = this.#points.get(it.point)
        if (p === undefined) {
          if (this.#pointsClosed.delete(it.point)) return
          throw new Error(`fero: fresh point ${it.point} ended, which ${it.point > this.#pointsMade ? 'this main thread never asked' : 'had ended before'}`)
        }
        this.#points.delete(it.point)
        this.#reacting = true
        p.settle(it.reached)
        return
      }
      case WAITS: {
        // One this life closed says nothing.
        const r = this.#byNumber.get(it.number)
        if (r !== undefined) this.#waits(r, it.since)
        return
      }
      case DROPPED: {
        // One this life closed goes by that close.
        const r = this.#byNumber.get(it.number)
        if (r !== undefined) this.#dropped(r)
        return
      }
      case CHECK: {
        const whole = this.#looks.whole(it), r = this.#byNumber.get(it.number)
        // One of a resource this life closed is let go: Node has dropped what waited for it.
        if (whole === null || r === undefined) return
        if (r.asks.check === null) throw new Error(`fero: writes to check of ${r.name}, which has no check`)
        this.#entry(WORD, wordOn(it, whole, r.asks.check, r.name, this.#print))
        this.#words++
        return
      }
      case OPENED: {
        const r = this.#byNumber.get(it.number)
        if (r === undefined) {
          if (it.number > this.#opens) throw new Error(`fero: resource ${it.number} opened, which this main thread never opened`)
          // Its table was removed as it opened here, and this open went on under a new number (kind 17).
          this.#closedIds.push(it.id.slice())
          return
        }
        if (r.ready) throw new Error(`fero: resource ${it.number} opened twice`)
        r.ready = true
        r.id = it.id.slice()
        r.layout = it.layout
        this.#reacting = true
        // Another server opened it first, with other rows. Node serves none of it here, so it
        // closes, and this open is as one never made: the next may say the log's word.
        // Off, it goes on with its own word.
        if (rule('resource-shape.1', () => it.holds !== r.asks.rows, false)) {
          this.#first.delete(r.name)
          r.fail(otherRows(r.name, r.asks.rows, it.holds))
          // One that is removed from here is removed whatever rows it holds.
          if (r.drops.size === 0) void this.close(r.name)
          return
        }
        r.done()
        return
      }
    }
  }

  /**
   * Kind 17: `fero.drop()` removed the table of `r`, so it closes here as at its last handle's
   * close(), and its name is free: the next open may give other rows and methods. An open that
   * waits still goes on to the new table of the name, and so does a removal asked here that has not
   * named its table: this one was gone before it.
   */
  #dropped(r: Res): void {
    this.#reacting = true
    const { name, number } = r
    const mine = [...r.drops].filter((d) => d.named)
    for (const d of mine) r.drops.delete(d)
    let rest: Promise<void> | null = null
    if (!r.ready && r.broken === null && r.handles > 0) {
      this.#byNumber.delete(number)
      this.#closedNames.add(name)
      this.#line().close(number, true)
      r.number = this.#opens = this.#line().open(name, openingOf(r.asks))
      this.#byNumber.set(r.number, r)
      r.holder = null
    } else {
      r.dropped = true
      this.#first.delete(name)
      this.#client?.removed(name)
      this.#shut(r, true)
      if (r.drops.size > 0) {
        const next = this.#make(name)
        for (const d of r.drops) {
          d.at = next
          next.drops.add(d)
        }
      }
      rest = this.rest()
      if (mine.length === 0) this.say(`${name} was removed by fero.drop(), and is closed here.${rest === null ? '' : ' This server has nothing else open, so it stops.'}`)
    }
    for (const d of mine) d.over(rest)
    if (!r.dropped) return
    for (const removed of r.removals) removed()
    r.removals.clear()
  }

  /** The runs of `name`'s root calls end, with nothing more handed down: Node has answered them, or never will. */
  #endRuns(name: string): void {
    for (const [k, run] of this.#runs) {
      if (run.place.name !== name) continue
      run.close()
      this.#runs.delete(k)
    }
  }

  /**
   * Kind 15: `r` waits, since `since`. Its line is said and health lists it, once until the line
   * changes or this server leads it or reads along with the one that does. A broken table's open fails, as each later one does.
   * Node answered its root calls `unknown`, so their runs end; and what a run asked of it ends too:
   * else it would wait here for the table, and be written when this server holds it again.
   */
  #waits(r: Res, since: number): void {
    this.#endRuns(r.name)
    this.#client?.runsOver(r.name)
    const why = this.#why?.(r.name) ?? null
    // A holder that is gone by now, so the table is about to be held: no line, unless it waits on.
    if (why === null && this.#why !== null && wall() - since < UNLED_MS) return
    if (why?.state === 'followed') {
      r.holder = null
      return
    }
    const said = waitLine(r.name, since, why, this.#store(r.name))
    if (r.holder?.line === said.line) return
    r.holder = said
    this.say(said.line)
    if (why?.state !== 'broken') return
    r.broken = refused(why.code, r.name, { detail: why.words, hint: `Look at ${why.folder}, then start the server again.` })
    this.#reacting = true
    r.fail(r.broken)
    void this.rest()
  }

  /**
   * A kind 7 or kind 8 item: held for its resource's backing until the take is told. One of a
   * resource with no backing (never read, or not opened yet, or closed) is passed over unread.
   */
  #notices(group: Group, told: ToldItem): void {
    const res = this.#withId(group.id)
    const p = this.#pending
    if (p !== null && p.res !== res) this.#tell()
    if (res?.copy?.told(group.group) === true) this.#copies.add(res.copy)
    if (res === undefined || res.backed === null) return
    if (this.#pending === null) this.#pending = { res, items: [], copied: 0 }
    this.#pending.items.push(told)
  }

  /**
   * Tells the resource's take held: `begin`'s bytes the room, or, once copied, the items joined.
   * A throw goes up through the turn; a sink's throw in a commit that completed is one line of
   * the fault printer.
   */
  #tell(): void {
    const p = this.#pending
    if (p === null) return
    this.#pending = null
    const b = p.res.backed
    if (b === null) return
    let bytes: Uint8Array = this.#room
    let items: readonly ToldItem[] = p.items
    if (p.copied > 0) {
      const w = new Writer(p.items.reduce((n, i) => n + i.body.length, 0))
      for (const i of p.items) w.raw(i.body)
      bytes = w.copy()
      let at = 0
      items = p.items.map((i) => {
        const body = bytes.subarray(at, at + i.body.length)
        at += i.body.length
        return { kind: i.kind, group: i.group, body }
      })
    }
    const said = b.tell(bytes, items)
    if (said === 'none') return
    this.told++
    // Its sinks may have settled a promise app code awaits.
    this.#reacting = true
    if (said !== 'told') {
      const e = said.threw
      this.#guard('data', () => { throw e })
    }
  }

  /**
   * A call up: its method's handler runs, in the turn. Its resource is the one its check names, or
   * its id. With a row step it is a step, in the group of that step's slot by the resource's layout;
   * a root call is a run. A method the table does not hold ends it at once, `no-such-method`.
   */
  #call(link: number, ask: Ask): void {
    const call = ask.call
    if (call === null) throw new Error(`fero: call ${ask.ask} on link ${link} carries no method`)
    const r = ask.check !== null
      ? this.#byName.get(ask.check.name)
      : this.#withId(ask.resource)
    // A call gathered in the take before a close of its resource comes after the close: its run
    // has no resource, and none starts (2.9, "In Node", item 10).
    const gone = ask.check !== null
      ? this.#closedNames.has(ask.check.name) && (r === undefined || !r.ready)
      : r === undefined && this.#closedIds.some((x) => sameBytes(x, ask.resource))
    if (gone) return
    if (r === undefined || !r.ready || r.id === null) throw new Error(`fero: a call ${ask.ask} on link ${link} to a resource this life has not opened`)
    // Open for its removal alone, with no methods: the call ends as the table closes.
    if (r.handles === 0 && r.drops.size > 0) return
    const { id, name, number, layout, asks: { methods, check, rows } } = r
    const depth = depthOf(rows)
    const groupOf = (slot: number): number => {
      const run = layout.find((x) => slot >= x.first && slot < x.first + x.len)
      if (run === undefined) throw new Error(`fero: slot ${slot} is in no run of ${r.name}'s layout`)
      return run.group
    }
    const given = new Noted(this.#notes, link, ask.ask)
    const method = methods?.[call.method]
    this.counts.calls++
    this.#reacting = true
    const refusal: [number, string] | null = method === undefined ? [NO_SUCH_METHOD, namesOf(methods)]
      // Its path is checked before its handler runs (`call-path.1`). Off, it runs on any path.
      : rule('call-path.1', () => !fits(method, ask.rows.length, ask.path.length, depth), false) ? [BAD_PATH, method.at] : null
    const path = [...ask.rows, ...ask.path]
    const [on] = ask.rows
    // Off, it is an ordinary handler, whose writes land one by one.
    if (on !== undefined && rule('method-steps.1', () => true, false)) {
      const group = groupOf(slotOfStep(on))
      const lead = this.#leads.get(groupKey({ id, group }))
      if (lead === undefined || !lead.leads) throw new Error(`fero: a call ${ask.ask} on link ${link} to group ${group} of ${name}, which this copy does not lead`)
      const step = new Step({ link, ask: ask.ask, name, depth, number, group, term: lead.term, check, given, print: this.#print }, method?.run, call.arg, path, this.#steps.moved)
      if (refusal !== null) step.deny(...refusal)
      this.#steps.add(step)
      return
    }
    const k = runKey(link, ask.ask)
    if (this.#runs.has(k)) throw new Error(`fero: a call ${ask.ask} on link ${link} came up twice`)
    const run = new Run({ link, ask: ask.ask, name, depth, own: () => this.#own(name, given), copy: () => this.#copy(r, groupOf), given, print: this.#print, unread: this.unread, poke: this.#runPoke })
    this.#runs.set(k, run)
    if (refusal !== null) run.deny(...refusal)
    else run.start((method as Method).run, call.arg, path)
  }

  /** What a handler's reads of `r` are answered from (2.9); null once it closed. */
  #copy(r: Res, groupOf: (slot: number) => number): Copy | null {
    if (this.#ended || this.#byNumber.get(r.number) !== r) return null
    return r.copy ??= new Copy({
      name: r.name,
      depth: depthOf(r.asks.rows),
      room: new Room(r.name, depthOf(r.asks.rows), (q, buf) => this.#line().read(r.number, q, buf)),
      seen: () => this.#client?.reads.seen(r.name) ?? null,
      groupOf,
      point: () => this.point(r.name),
      after: (ms, fire) => this.#timers.add(mono() + ms, fire),
    })
  }

  /** `name` as this life's client knows it: on the line, its rows kept as its open said. */
  onLine(c: Client, name: string): Resource { return c.resource(name, ['line'], [], KEYS, this.first(name)?.rows ?? null) }

  /**
   * Where a run's own asks go (2.9): the life's client, `name` as it knows it, on the line, with
   * no holder, and a maker of run streams; null when the shell gave no client.
   */
  #own(name: string, given: Given): Own | null {
    const c = this.client()
    if (c === null) return null
    return { client: c, resource: this.onLine(c, name), stream: () => c.stream(given.stream(), false) }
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

  /** Whether this life's copy of a group leads, and in which term, as kind 3 last said (for the tests). */
  leads(group: Group): { leads: boolean, term: number } | undefined { return this.#leads.get(groupKey(group)) }

  /**
   * Opens `name` as a server's resource: call 8 while it is not open, else the open already made, whatever `asks` says (open.ts checks it first). Gives a
   * promise that settles once kind 10 names its number.
   */
  open(name: string, asks = PLAIN): Promise<void> {
    this.#reacting = true
    return (this.#byName.get(name) ?? this.#make(name, false, asks)).opened
  }

  /**
   * `fero.drop(name)` in this server's own process (spec/DROP.md 3): the life's client asks, and it
   * settles once the table has closed here too. One not open here is opened for it, whatever rows it
   * holds, and closed with it, or at a removal that is refused.
   */
  drop(name: string, timeout: number): Promise<void> {
    const c = this.client()
    if (c === null) return Promise.reject(new Error('fero: this server life has no client for its own asks: its shell gave none'))
    const broken = this.broken(name)
    if (broken !== null) return Promise.reject(broken)
    this.#reacting = true
    const r = this.#byName.get(name) ?? this.#make(name)
    let over: Removal['over'], no: (why: unknown) => void
    const end = new Promise<void>((ok, fail) => { over = (rest) => { ok(rest ?? undefined) }; no = fail })
    const d: Removal = { at: r, named: false, end, over: over! }
    r.drops.add(d)
    c.drop(name, ['line'], [], timeout, () => { d.named = true }).catch((why: unknown) => {
      // It went meanwhile, whatever the ask was told.
      if (!d.at.drops.delete(d)) return
      no(why)
      if (d.at.handles === 0 && d.at.drops.size === 0) void this.close(name)
    })
    return end
  }

  /** The end of a removal of `name` that is under way in this process, or null. */
  dropping(name: string): Promise<void> | null {
    for (const d of this.#byName.get(name)?.drops ?? []) return d.end
    return null
  }

  /** Opens a system resource with no handle and no check: the shell and the world each open `#sessions` this way at a life's start. */
  system(name: string): void {
    if (!this.#byName.has(name)) this.#make(name, true)
  }

  #make(name: string, system = false, asks = PLAIN): Res {
    const options = openingOf(asks)
    const number = this.#opens = this.#line().open(name, options)
    if (this.#byNumber.has(number)) throw new Error(`fero: Node gave ${name} the number of an open resource, ${number}`)
    let done: () => void = () => {}
    let fail: (e: Error) => void = () => {}
    const opened = new Promise<void>((ok, no) => { done = ok; fail = no })
    // A system resource's open has no one waiting on it.
    opened.catch(() => {})
    const r: Res = { name, number, opened, done, fail, ready: false, handles: 0, removals: new Set(), id: null, layout: [], asks, system, backed: null, copy: null, holder: null, broken: null, dropped: false, drops: new Set() }
    if (!this.#first.has(name)) this.#first.set(name, { rows: asks.rows, options })
    this.#byName.set(name, r)
    this.#byNumber.set(number, r)
    return r
  }

  /** What `name`'s first open in this life gave, closed since or not: what rows it said, and call 8's options; undefined before that open. */
  first(name: string): { readonly rows: Rows, readonly options: Uint8Array } | undefined { return this.#first.get(name) }

  /** Whether `name` is open. */
  isOpen(name: string): boolean { return this.#byName.has(name) }

  /** Each open kind 15 named, while it is open: health lists it until its home group names a leader. */
  holders(): Holder[] { return [...this.#byNumber.values()].flatMap((r) => r.holder ?? []) }

  /** What an open of `name` fails with, its table broken in this life; else null. */
  broken(name: string): FeroError | null { return this.#byName.get(name)?.broken ?? null }

  /** Whether app code has no resource open: one whose open failed is none. */
  get idle(): boolean {
    for (const r of this.#byName.values()) if (!r.system && (r.ready || r.broken === null)) return false
    return true
  }

  /** The number call 8 gave `name`, while it is open. */
  number(name: string): number | undefined { return this.#byName.get(name)?.number }

  /** `name`'s id, once kind 10 named it, while it is open. */
  idOf(name: string): Uint8Array | undefined { return this.#byName.get(name)?.id ?? undefined }

  /** The name of the open resource whose id is `id`, or undefined (call 4's rows name ids; spec/SHELL.md 2.12). */
  nameOf(id: Uint8Array): string | undefined { return this.#withId(id)?.name }

  /** The open resource whose id is `id`: a look through all of them, since a life opens few. */
  #withId(id: Uint8Array): Res | undefined {
    for (const r of this.#byNumber.values()) if (r.id !== null && sameBytes(r.id, id)) return r
    return undefined
  }

  /**
   * `name`'s rows as `data` reads them (2.8): its backed source, made at the first call by the
   * shell's maker, one a name in this life.
   */
  data(name: string): Data {
    const r = this.#byName.get(name)
    if (r === undefined || !r.ready) throw new Error(`fero: the data of ${name}, which this life has not opened`)
    if (r.system) throw new Error(`fero: ${name} is a system resource, with no data`)
    if (r.backed === null) {
      const make = this.#dataMaker
      if (make === null) throw new Error('fero: no `data` in this process: the shell gave its main thread no maker of backed sources')
      const number = r.number
      r.backed = make(name, {
        read: (q, buf) => this.#line().read(number, q, buf),
        listen: (on, fields) => { this.#line().listen(number, on, fields) },
      }, depthOf(r.asks.rows))
    }
    return r.backed.data
  }

  /** Settles at the end of the next turn whose takes gave bytes. */
  nextTake(): Promise<void> { return new Promise((ok) => { this.#takers.push(ok) }) }

  /** Ticks `t` at each step's `begin()`, until the function given back is called. */
  ticker(t: Ticker): () => void {
    this.#tickers.add(t)
    return () => { this.#tickers.delete(t) }
  }

  /** A sub number no subscription of this life holds: one above the highest made, from 2^31 up, so app code may number its own below. */
  nextSub(): number { return Math.max(this.#lastSub, SUB_BASE) + 1 }

  /** Local reader `sub`, or none when this life closed it: its group's thread may have gathered `what` before it heard (2.7). */
  #readerOf(sub: number, what: string): { reader: LocalReader, resource: Uint8Array, group: number } | undefined {
    const held = this.#readers.get(sub)
    if (held === undefined && sub > this.#lastSub) throw new Error(`fero: ${what} for sub ${sub}, which this main thread never made`)
    return held
  }

  /** Closes local reader `sub` (call 3, an `END` of code `end`, as the client's own close); anything that still names it is dropped. */
  unsub(sub: number): void {
    // A stopped server has closed all it held.
    if (!this.#readers.delete(sub) || this.#ended) return
    const w = new Writer(16)
    putEnd(w, { sub, code: END_CODE, where: null, earliest: null })
    this.#line().sub(w.copy())
  }

  /** A handle of `name` given out: what it holds, for its `release`. `removed` is called once `fero.drop()` removed its table. */
  hold(name: string, removed?: () => void): Held {
    const r = this.#byName.get(name)
    if (r === undefined) throw new Error(`fero: a handle of ${name}, which is not open`)
    r.handles++
    if (removed !== undefined) r.removals.add(removed)
    return r
  }

  /**
   * A handle that held `h` closed, and hears of no removal: whether it was the last, of a resource
   * open still. One with a removal under way closes at the removal's end.
   */
  release(h: Held, removed?: () => void): boolean {
    const r = h as Res
    if (removed !== undefined) r.removals.delete(removed)
    if (r.handles === 0 || this.#byName.get(r.name) !== r) return false
    r.handles--
    return r.handles === 0 && r.drops.size === 0
  }

  /**
   * Closes `name` (call 8's close): its copies go, and with `dropped` its files. Gives what `rest` gives.
   */
  close(name: string, dropped = false): Promise<void> | null {
    const r = this.#byName.get(name)
    // A stopped server has closed all it held.
    if (r === undefined || this.#ended) return null
    this.#shut(r, dropped)
    return this.rest()
  }

  #shut(r: Res, dropped: boolean): void {
    const { name } = r
    this.#byName.delete(name)
    this.#byNumber.delete(r.number)
    this.#closedNames.add(name)
    if (r.id !== null) this.#closedIds.push(r.id)
    // Its source is disposed while the resource is open, so its last call 7 comes first.
    if (this.#pending?.res === r) this.#pending = null
    try {
      r.backed?.close()
    } finally {
      // Whether or not that threw, the resource closes (2.8), and its calls end.
      r.copy?.close()
      this.#endRuns(name)
      this.#steps.lose(({ at }) => at.number === r.number)
      this.#line().close(r.number, dropped)
      // Its fresh points end with no item: each settles not reached (2.13).
      for (const [n, p] of this.#points) {
        if (p.name !== name) continue
        this.#points.delete(n)
        this.#pointsClosed.add(n)
        p.settle(false)
      }
    }
  }

  /** Tells the live shell when app code has nothing open here: gives what settles once it has done what follows, else null. */
  rest(): Promise<void> | null { return this.#closed !== null && this.idle ? this.#closed() : null }

  /**
   * A fresh point of `name` (call 9; server/DESIGN.md 2.13): true once this server's copy of
   * every group of the resource has applied the read index Raft gave for it, false when the
   * point ended first or the resource closed.
   */
  point(name: string): Promise<boolean> {
    const r = this.#byName.get(name)
    // Before kind 10 the resource is not open: under several threads the hub still holds it.
    if (r === undefined || !r.ready) throw new Error(`fero: a fresh point of ${name}, which this life has not opened`)
    const point = this.#line().fresh(r.number)
    if (point !== this.#pointsMade + 1) throw new Error(`fero: fresh point ${point} after ${this.#pointsMade}`)
    this.#pointsMade = point
    return new Promise<boolean>((settle) => { this.#points.set(point, { name, settle }) })
  }

  /**
   * A local reader (call 3): one SUB message, whole, on local link 0; the reader is kept by
   * its sub number until its end. Gives the sub number.
   */
  sub(message: Uint8Array, reader: LocalReader): number {
    if (message[0] !== SUB || message.length < MESSAGE_HEAD) throw new Error('fero: a local reader takes one SUB message')
    const s = readSub(message[1] as number, message.subarray(MESSAGE_HEAD))
    if (this.#readers.has(s.sub)) throw new Error(`fero: sub ${s.sub} is already a reader's`)
    this.#line().sub(message)
    this.#readers.set(s.sub, { reader, resource: s.resource, group: s.group })
    if (s.sub > this.#lastSub) this.#lastSub = s.sub
    return s.sub
  }
}

let current: Main | null = null

/**
 * Internal, not part of the API: names the process's one main thread, which a server's open
 * runs on; null takes it away. The shell calls it, and a test world's runner.
 */
export const useMain = (m: Main | null): void => { current = m }

/** The process's main thread, or null when no server runs here. */
export const currentMain = (): Main | null => current

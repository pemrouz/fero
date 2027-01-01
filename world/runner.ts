// One seed of the full-stack world (server/DESIGN.md 2.1, 2.10): the WASM build of the simulator,
// stepped one outside step at a time from here. Each server life runs the product's main thread
// (server/main.ts) with its app code (server-app.ts): its opens at its start, its turn at each
// wake, and every take read again strictly by the world's own reader for the `turn` and `open`
// monitors. The clients are the product client, each on its step object with its app, or the Rust
// driver's scripted clients.

import { mkdirSync, writeFileSync } from 'node:fs'
import path from 'node:path'
import type { Client } from '../client/src/client.ts'
import { LOG_READ } from '../client/src/codec/flow.ts'
import { Reader, Writer } from '../client/src/codec/num.ts'
import { readText } from '../client/src/codec/text.ts'
import { FeroError } from '../client/src/error.ts'
import { switchAllOn, switchOff } from '../client/src/rule.ts'
import { install, seeded, uninstall } from '../client/src/world.ts'
import type { Data, MakeData } from '../server/backing.ts'
import { installLine, uninstallLine } from '../server/line.ts'
import { type MakeClient, Main, useMain } from '../server/main.ts'
import { Draw, type Tally, keepOf } from './app.ts'
import { type Feed, type Tables, CallReplay, worldTables } from './calls.ts'
import { type Draws, clientOf } from '../debug/host.ts'
import { type Reach, Derivation, DeriveRed, livesOf } from './derive.ts'
import type { Endpoint } from './endpoint.ts'
import { History } from './history.ts'
import { AGAIN, ANSWERS, BATCH, CALL, CHECK, DROPPED, ENDED, FRESH, LEADERSHIP, MORE, NOTICES, OPENED, WAITS, hex, readItems, waitedBehind } from './items.ts'
import { readSaid } from '../debug/questions.ts'
import { SAID } from '../server/handler/ask.ts'
import { type Asked, questions } from '../server/test/asks.ts'
import { entries } from '../server/test/entries.ts'
import { type LapseCounts, type LapseTold, type LeaseCounts, LapseRed, checkLapse, checkLease, leasesOf } from './lapse.ts'
import { KIND, lineOver } from './line.ts'
import { Fold, LogFault, readLog } from './log.ts'
import { logExact } from './readers.ts'
import { type JudgeCounts, judgedHold, judgedOn } from './judge.ts'
import { pastExact } from './past.ts'
import { PUT, STOCK_COUNTS, Stock, StockServer } from './drop.ts'
import { HALL_METHODS, type Mirror, roomLate, roomsHold } from './rooms.ts'
import { READS, loopLast } from './reads.ts'
import { type Checked, checksHold, worldCheck } from './checked.ts'
import { type Final, MonitorRed, behindOf, checkSeed, flowOf } from './monitor.ts'
import type { Options } from './options.ts'
import type { Outputs } from './outputs.ts'
import { otherRows, porcupine } from './porcupine.ts'
import { METHODS, PEEK, ServerApp } from './server-app.ts'
import { type SeedTrace, Recorder } from './tape.ts'
import {
  type ConfigName, type Cut, type WasmModule, CLIENT_TICK, CONFIG, DELIVER, END, EXTRA, HAND_FORMS, PROJECT, STOCK, START, START_MS, Sim,
  TURN, callsMethods, churns, directs, inRooms, rests, runsMethods, shares, votersOf,
} from './wasm.ts'
import { type ClientReach, clientReach } from './watch.ts'

/**
 * Pick 16's order of a take's items: each kind's rank, never falling within one take; a fresh
 * point's end after the answers; a kind 8 item in its group's notices' place.
 */
const RANK: Readonly<Record<number, number>> = { [LEADERSHIP]: 0, [NOTICES]: 1, [AGAIN]: 1, [ANSWERS]: 2, [FRESH]: 3, [BATCH]: 4, [ENDED]: 4, [OPENED]: 5, [WAITS]: 5, [DROPPED]: 5, [CALL]: 6, [CHECK]: 6, [MORE]: 7 }
/** The heal's calm ticks with the TypeScript clients: the resend span's top and 300 more. */
const HEAL_TICKS = 4300
/** A resting seed's calm ticks at least: a world client's `session.ms`, 1,500, and 300. */
const REST_TICKS = 1_800
/**
 * The heal's calm ticks where a client calls a method (2.9): a call may wait out its 10 s deadline,
 * so a call's deadline and 300 more.
 */
const METHODS_HEAL_TICKS = 10_300
/** A resource's name by the id the world's store holds for it, among those a configuration opens and `#sessions`, or null. */
const nameOf = (sim: Sim, config: ConfigName): ((id: Uint8Array) => string | null) => {
  const ids = [...CONFIG[config].resources, '#sessions'].map((name) => ({ name, id: sim.id(name) }))
  // Each other table of a seed of `drop` is one of `STOCK`, gone or not.
  return (id) => ids.find((x) => x.id?.every((b, k) => b === id[k]) === true)?.name ?? (config === 'drop' ? STOCK : null)
}
/** The id the world's store holds for `name`, all zeros, which no copy holds, before one is created. */
const idOf = (sim: Sim, name: string): Uint8Array => sim.id(name) ?? new Uint8Array(16)
/** A fault's text, whatever was thrown. */
const textOf = (e: unknown): string => (e instanceof Error ? `${e.name}: ${e.message}` : String(e))
/** One macrotask: the microtasks queued before it run first. */
const macrotask = (): Promise<void> => new Promise((ok) => { setImmediate(ok) })
/** A server's process: its life, its seeded bytes, its readers' due tick, and the life's main thread and app. */
interface Server {
  at: number, life: number, fill: ((into: Uint8Array) => void) | null, due: number | null
  main: Main | null, app: ServerApp | null
  /** What the life's line calls showed: each name's number by call 8, the numbers kind 10 named. */
  numbers: Map<string, number>, opened: Set<number>
  /** On `drop`, the life's part in the table that goes, and the last id it opened with. */
  stock: StockServer | null, stockId: string
  /** The tick of the life's last turn. */
  lastTurn: number
  /** The deriver's done marks the life sent and holds no answer to. */
  marksOut: number
}
/**
 * The server step running now, as the `turn` monitor reads its line calls, with the
 * resources, by id as hex, whose kind 7 or kind 8 items its takes held.
 */
interface Step { at: number, kind: number, takes: number, lastTake: number, more: boolean, handIns: number, noticed: Set<string>, runs: number, lastRun: string | null, asked: Asked[] }
/** A seed's counts, for the drain measure. */
export interface Counts {
  steps: number, lines: number, waits: number, scripted: number, tally: Tally
  /** The main threads': turns, takes, hand-ins, and lines their fault printers wrote; own writes told `done`. */
  turns: number, takes: number, handIns: number, faults: number, ownDone: number
  /** Turns that only fell due, a ticker's (the deriver's and the fresh points'): they take nothing. */
  dueTurns: number
  /** The root calls' ends handed in, the steps' questions by what was said to each (`SAID`), the calls ended, and the root calls' writes told `done`. */
  runEntries: number, said: number[], calls: number, runDone: number, runReads: number
  /** CL7's: calls with a copy on the client's frames, the still ones and their copies. */
  trips: number, still: number, stillCopies: number
  /** The milliseconds the client's monitors took: their reads in the loop and their checks at the end. */
  monitors: number
  /** The milliseconds Porcupine took, the seed's writes written out and checked. */
  porcupine: number
  /** The takes' strict read: items read, their bytes, and the items of each kind (an index is a kind). */
  items: number, takeBytes: number, kinds: number[]
  /** Fresh points asked, reached and not reached (server/DESIGN.md 2.13), and read states dropped as another life's, from the world's counts 7 to 10. */
  fresh: number[]
  /** Lease rows removed, sessions ended in a group, and writes told `lapsed` (server/DESIGN.md 2.12). */
  lapse: LapseCounts
  lease: LeaseCounts
  /** The steps client 0's stop passed over on `lapse`. */
  stopped: number
  /** On `text-key`: the `outputs` monitor's captures and states compared across servers, and the takes told to `data`. */
  outputs: { captures: number, compared: number, told: number }
  /** On `reads` and `shared-root`: what the clients' fresh reads, waits and links did (reads.ts). */
  reads: typeof READS
  /** On `shared-root`: the fresh reads made inside a handler, `peek`, and answered. */
  peeked: number
  /** On `checked`: what `check-holds` and `check-saw` held (checked.ts). */
  checked: Checked
  /** On `judge` and `grouped`: what `log-end` and `ttl` held, by verb, guard and code (judge.ts), and on `grouped` what its rooms' monitors did (rooms.ts). */
  judged: JudgeCounts
  /** On `drop`, what came of the table that goes (drop.ts). */
  stock: Record<keyof typeof STOCK_COUNTS, number>
  /** The answers that carried each refusal code, by the code's number, and the hand-offs a Node stepped, by form. */
  refused: number[], hands: number[]
}
/** A red seed: the tick it reached and the first red check's text. */
export class Red extends Error {
  readonly tick: string
  /** The seed's trace as it stood: null with tapes off, or why it could not be read. */
  trace: SeedTrace | string | null = null
  constructor(tick: string, text: string) {
    super(text)
    this.tick = tick
  }
}
/** The runner: one instance of the module, one loop a seed. */
export class Runner {
  readonly sim: Sim
  readonly #o: Options
  #config: ConfigName = 'base'
  #servers: Server[] = []
  #endpoints: Endpoint[] = []
  #endpointClass: typeof Endpoint | null = null
  /** A server life's client maker, with the TypeScript clients; and every server app of the seed. */
  #makeClient: MakeClient | null = null
  /** How long a server life's own ask waits between tries on a shared root. */
  #lineWait = 0
  /** With the TypeScript clients, what makes each life's maker of `data` sources, and the `outputs` monitor, on `text-key`. */
  #lifeData: (() => MakeData) | null = null
  #outputMonitor: Outputs | null = null
  #outputs: Outputs | null = null
  /** `listen.ts`'s view maker, loaded with the TypeScript clients; server 0's `data` of the life's `orders` for a late listener; and the marks of its two views. */
  #listen: ((data: Data, which: 1 | 2) => number) | null = null
  #pinData: Data | null = null
  /** The line calls server 0 had made before the late first view, after it and after the second (null until each). */
  pins: { before: number, first: number | null, second: number | null } | null = null
  /** The largest kind 7 item a take of the last seed held, in bytes. */
  largest7 = 0
  #apps: ServerApp[] = []
  /** The world clients' `session.ms`, for M-lease, set with the clients. */
  #sessionMs = 0
  /** The process the runner runs now: its bytes are the world's `fill`. */
  #current: { fill: (into: Uint8Array) => void } | null = null
  /** The server whose step this is: the line's calls go to it. */
  #server: number | null = null
  #now = START_MS
  #tick = 0
  #inStep = false
  #healing = false
  /** Whether this seed rests (`rests`): its heal goes on for `REST_TICKS` calm ticks at least. */
  #rests = false
  /** The server step running now, for the `turn` monitor. */
  #step: Step | null = null
  /** The seed's history, which the TypeScript clients' apps write. */
  #history = new History()
  /** What the heal waited on at its last calm tick: a subscription still behind the log. */
  #lag: string | null = null
  /** The seed's deriver record, in a configuration with a deriver and the TypeScript clients. */
  #derivation: Derivation | null = null
  /** The client's reach counts on the last seed's frames, or null with the Rust clients. */
  clientReach: ClientReach | null = null
  /** Lives that crashed with a done mark out, this seed; the last green seed's reach counts. */
  #crashedMarks = 0
  reach: Reach | null = null
  /** CL5's count: the most bytes any link's queue in `flow` held on the last seed. */
  peak = 0
  /** The pictures that waited for their link's room in `flow` on the last seed (client DESIGN 2.10, "A picture across steps"). */
  waited = 0
  /** The most bytes a picture's row held on the last seed's clients' frames, as `flow` counts them against its part cap. */
  rowMost = 0
  readonly counts: Counts = { steps: 0, lines: 0, waits: 0, scripted: 0, tally: { writes: 0, done: 0, refused: 0 }, turns: 0, dueTurns: 0, takes: 0, handIns: 0, faults: 0, ownDone: 0, runEntries: 0, said: [0, 0, 0, 0, 0, 0], calls: 0, runDone: 0, runReads: 0, trips: 0, still: 0, stillCopies: 0, monitors: 0, porcupine: 0, items: 0, takeBytes: 0, kinds: new Array<number>(17).fill(0), fresh: [0, 0, 0, 0], lapse: { removed: 0, ended: 0, told: 0 }, lease: { lapsed: 0, stopped: 0, renewed: 0, answered: 0, conflicts: 0 }, stopped: 0, outputs: { captures: 0, compared: 0, told: 0 }, reads: { ...READS }, peeked: 0, checked: { changes: 0, writes: 0, calls: 0 }, judged: {}, stock: { ...STOCK_COUNTS }, refused: new Array<number>(256).fill(0), hands: new Array<number>(HAND_FORMS + 1).fill(0) }
  /** Whether the Rust half's rule is switched off now. */
  #planted = false
  /** The recorder's side: each seed's tapes and journals, and their checks (tape.ts). */
  readonly tapes: Recorder
  /** On `drop`, the seed's record of the table that goes (drop.ts); null elsewhere. */
  #stock: Stock | null = null
  /** What a server life's part in it found wrong first. */
  #red: string | null = null
  /** The `call-replay` monitor: each method call of a `methods` seed replayed alone (calls.ts). */
  readonly calls = new CallReplay()

  constructor(module: WasmModule, o: Options) {
    this.sim = new Sim(module)
    this.#o = o
    this.tapes = new Recorder(o.every)
    this.#dials()
    install({
      now: () => this.#now,
      fill: (into) => {
        if (this.#current === null) throw new Error('world: seeded bytes drawn outside any process\'s step')
        this.#current.fill(into)
      },
      binds: (name) => this.#binds(name),
    })
    installLine(lineOver((kind, input, buf) => {
      if (this.#server === null) throw new Error('world: a line call outside a server\'s step')
      this.counts.lines++
      this.#before(kind, input)
      const n = this.sim.line(this.#server, kind, input)
      if (n < 0) throw new Error(`world: a line call to server ${this.#server}, which is down`)
      this.tapes.call(this.#server, kind, input)
      if (buf !== null) {
        const out = this.sim.output()
        if (out.length !== n || n > buf.length) throw new Error(`world: a line call gave ${n} and filled ${out.length} of ${buf.length}`)
        buf.set(out)
        if (kind === KIND.take) this.#took(out)
        if (kind === KIND.step) for (const { said } of readSaid(out, (this.#step as Step).asked)) this.counts.said[SAID[said]]!++
      }
      if (kind === KIND.open && input[0] === 1) this.#servers[this.#server]?.numbers.set(readText(new Reader(input, 1)), n)
      return n
    }))
  }

  /** The `turn` and `world` monitors, on a line call before it goes in. */
  #before(kind: number, input: Uint8Array): void {
    const st = this.#step
    if (st === null) throw new Error('world: a line call outside a server\'s step')
    const red = (text: string): never => { throw new Red(`tick ${this.#tick}`, `monitor: ${text}`) }
    const asRead = <T>(call: string, read: () => T): T => {
      try {
        return read()
      } catch (e) {
        return red(`turn: server ${st.at}'s ${call} does not read: ${textOf(e)}`)
      }
    }
    if (kind === KIND.take) {
      if (st.kind !== TURN) red(`turn: server ${st.at} took with no wake, in its ${st.kind === START ? 'start' : 'step'}`)
      // A take without kind 13 left nothing behind: no take after it (SHAPES 10.3, 10.7).
      if (st.takes > 0 && !st.more) red(`turn: server ${st.at} took again after a take that ${st.lastTake === 0 ? 'gave nothing' : 'left nothing behind (no kind 13)'}`)
    } else if (kind === KIND.handIn) {
      st.handIns++
      this.counts.handIns++
      if (st.handIns > 1) red(`turn: server ${st.at} handed in twice in one step`)
      const { ends, words } = asRead('call 1', () => entries(input))
      // Only where a client calls a method does a server run one, and only `checked` has a check.
      if (words.length > 0 && this.#config !== 'checked') red(`turn: server ${st.at} handed in a check's word on ${this.#config}, where no resource has a check`)
      if (ends.length > 0 && !callsMethods(this.#config)) red(`turn: server ${st.at} handed in a call's end on ${this.#config}, where no call is made`)
      this.counts.runEntries += ends.length
    } else if (kind === KIND.step) {
      const r = new Reader(input)
      r.varint()
      const group = r.u16()
      r.varint()
      st.asked = asRead('call 10', () => questions(input.subarray(r.at)))
      if (!callsMethods(this.#config)) red(`turn: server ${st.at} asked group ${group} of a call's step on ${this.#config}, where no call is made`)
    } else if (kind === KIND.open && input[0] === 1) {
      const name = readText(new Reader(input, 1))
      if (!this.#binds(name)) red(`world: server ${st.at} opened ${name}, a name the world does not bind`)
    } else if (kind === KIND.sub && this.#config === 'text-key' && !this.#o.readers) {
      // No life of `text-key` makes a local reader, so a call 3
      // is a `connect()` on `data` that subscribed.
      red(`outputs: server ${st.at} made a call 3 on text-key, where no life makes a local reader`)
    }
  }

  /** A take's bytes, read again strictly by the world's own reader: the `turn` and `open` monitors. */
  #took(out: Uint8Array): void {
    const st = this.#step as Step
    const s = this.#servers[st.at] as Server
    const n = out.length
    st.takes++
    st.lastTake = n
    st.more = false
    this.counts.takes++
    try {
      let rank = 0
      for (const it of readItems(out, n)) {
        this.counts.items++
        this.counts.kinds[it.kind] = (this.counts.kinds[it.kind] ?? 0) + 1
        const r = RANK[it.kind] ?? 0
        if (r < rank) throw new Error(`a kind ${it.kind} item after one of a later kind: not pick 16's order`)
        rank = r
        if (it.kind === MORE) st.more = true
        if (it.kind === OPENED && it.number !== undefined) s.opened.add(it.number)
        if (it.kind === OPENED && it.number === s.numbers.get(STOCK)) s.stockId = it.id as string
        if (it.kind === DROPPED && this.#stock === null) throw new Error(`a table dropped on ${this.#config}, where nobody drops one`)
        // A listened notice or a kind 8 item only where an app reads `data`, on `text-key` (2.8) and in rooms:
        // elsewhere nothing listens, so notices hold flags, row and version alone (5.4).
        if (((it.kind === NOTICES && it.listened === true) || it.kind === AGAIN) && this.#config !== 'text-key' && !inRooms(this.#config) && !(this.#config === 'still' && this.#o.still.listen !== 'none')) {
          throw new Error(`a ${it.kind === AGAIN ? 'kind 8 item' : 'listened notice'} on ${this.#config}, where nothing listens`)
        }
        if ((it.kind === NOTICES || it.kind === AGAIN) && it.group !== undefined) {
          st.noticed.add(it.group.id)
          // A run of one resource's notice items, as the main thread tells them: one commit (2.8).
          if (st.lastRun !== it.group.id) st.runs++
          st.lastRun = it.group.id
        } else {
          st.lastRun = null
        }
        if (it.kind === NOTICES) this.largest7 = Math.max(this.largest7, it.size ?? 0)
        if (it.kind === CHECK && this.#config !== 'checked') throw new Error(`writes to check on ${this.#config}, where no resource has a check`)
        // Kind 2 only where a life holds methods, each a call to a method the life's table holds: a client's, on
        // a row or the root, or a server's own, on local link 0 with bit 31.
        if (it.kind === CALL) {
          const methods = s.app?.methods ?? null
          if (methods === null) throw new Error(`a call of ${it.method} on ${this.#config}, where no life holds methods`)
          if (!methods.has(it.method as string)) throw new Error(`a call of ${it.method}, which the life's table does not hold`)
        }
        // There no writer of a server's code asks of a partition while a call of its own
        // runs there, so a run's own stream (`stream-numbers.15`, J4) leaves no own ask to wait.
        if (runsMethods(this.#config) && waitedBehind(it)) {
          throw new Error(`own ask ${it.number} answered retry: it waited behind a call of its own writer`)
        }
      }
      this.counts.takeBytes += n
    } catch (e) {
      throw new Red(`tick ${this.#tick}`, `monitor: turn: server ${st.at}: ${textOf(e)}`)
    }
  }

  /** Whether the world binds a name. */
  #binds(name: string): boolean {
    return name === '#sessions' || CONFIG[this.#config].resources.includes(name) || (name === EXTRA && directs(this.#config)) || (name === STOCK && this.#config === 'drop')
  }

  /** Takes the world and the line away, so a test may make another runner in its process. */
  close(): void {
    uninstallLine()
    uninstall()
    switchAllOn()
  }

  /** The instance's dials: the kernel threads, readers, the ring cap, the heal's calm ticks, the plant. */
  #dials(): void {
    this.sim.threads(this.#o.threads)
    this.sim.readers(this.#o.readers)
    if (this.#o.readers) this.sim.ringCap(1)
    if (this.#o.clients === 'typescript') this.sim.healTicks(callsMethods(this.#config) ? METHODS_HEAL_TICKS : HEAL_TICKS)
    this.sim.ruleOff(this.#planted && this.#o.off !== null ? this.#o.off.id : null)
    this.sim.every(this.#o.every)
  }

  /** Switches the plant on or off, in each half RULE_OFF names. */
  plant(on: boolean): void {
    const off = this.#o.off
    if (off === null) return
    this.#planted = on && off.rust
    this.sim.ruleOff(this.#planted ? off.id : null)
    if (on && off.ts) switchOff(off.id)
    else switchAllOn()
  }

  /**
   * Loads the TypeScript clients' endpoint, which imports `data`, only when they run; and with
   * them the maker of a server life's client for its own asks, which the Rust clients' runs do
   * without.
   */
  async load(): Promise<void> {
    if (this.#o.clients !== 'typescript') return
    const endpoint = await import('./endpoint.ts')
    this.#endpointClass = endpoint.Endpoint
    // A server life's client renews its lease as the world's clients do.
    // Where another server may hold a table for good, its own asks of it wait between tries as the
    // shell has them wait; elsewhere they go again at once, for more orders.
    const lineWait = (await import('../server/shell.ts')).LINE_WAIT_MS
    this.#lineWait = lineWait
    this.#makeClient = (o) => new endpoint.WorldClient({ ...o, project: PROJECT, ...(shares(this.#config) ? { lineWait } : {}) })
    this.#sessionMs = endpoint.SESSION_MS
    // The backing, which loads `data`, only with the TypeScript clients.
    this.#lifeData = (await import('../server/backing.ts')).lifeData
    this.#outputMonitor = new (await import('./outputs.ts')).Outputs()
    this.#listen = (await import('./listen.ts')).listen
  }

  /** One seed: its line, or a Red. */
  async seed(config: ConfigName, seed: number): Promise<string> {
    this.#config = config
    this.#tick = 0
    this.#healing = false
    this.#rests = rests(config, BigInt(seed))
    this.#history = new History()
    this.#lag = null
    this.reach = null
    this.clientReach = null
    this.#derivation = this.#o.clients === 'typescript' && CONFIG[config].derivers.length > 0 ? new Derivation(() => this.#now, CONFIG[config].rows === true) : null
    this.largest7 = 0
    this.#outputs = config === 'text-key' ? this.#outputMonitor : null
    this.#outputs?.begin()
    this.#pinData = null
    this.pins = null
    try {
      const line = await this.#seed(config, BigInt(seed))
      if (this.#o.keep !== null) this.#withHistory(this.tapes.trace)
      return line
    } catch (e) {
      const trap = this.sim.panicText()
      let text = trap !== '' ? trap : e instanceof Red ? e.message : textOf(e)
      if (this.#healing) {
        for (const p of this.#endpoints) {
          const open = p.app.unsettled() ?? (p.client.finding() ? 'a lookup due or out' : null)
          if (open === null) continue
          text += `${text.endsWith(': ') ? '' : '; '}client ${p.at}: ${open}`
          break
        }
        if (this.#lag !== null && this.#endpoints.every((p) => p.app.unsettled() === null)) text += `${text.endsWith(': ') ? '' : '; '}${this.#lag}`
      }
      const tick = e instanceof Red ? e.tick : `${this.#inStep ? 'after tick' : 'tick'} ${this.#tick}`
      const red = new Red(tick, text)
      try {
        red.trace = this.tapes.redTrace(this.sim, trap !== '')
      } catch (t) {
        red.trace = textOf(t)
      }
      this.#withHistory(red.trace)
      // A trap leaves the instance spent; a red from here leaves the seed half run.
      this.sim.fresh()
      this.#dials()
      throw red
    } finally {
      this.#current = null
      this.#server = null
      this.#step = null
      useMain(null)
      this.#endpoints = []
      if (this.#o.history !== null) {
        mkdirSync(this.#o.history, { recursive: true })
        writeFileSync(path.join(this.#o.history, `${config}-${seed}.jsonl`), this.#history.text())
      }
    }
  }

  /** A kept trace holds the seed's history beside its tapes (spec/RECORDER.md 2.10). */
  #withHistory(trace: SeedTrace | string | null): void {
    if (trace !== null && typeof trace !== 'string' && this.#o.clients === 'typescript') trace.history = this.#history.text()
  }

  async #seed(config: ConfigName, seed: bigint): Promise<string> {
    const cfg = CONFIG[config]
    this.sim.begin(config, seed)
    this.tapes.begin(this.sim, cfg.servers)
    this.#now = this.sim.now()
    this.#servers = Array.from({ length: cfg.servers }, (_, at): Server => ({ at, life: 0, fill: null, due: null, main: null, app: null, numbers: new Map(), opened: new Set(), stock: null, stockId: '', lastTurn: -1, marksOut: 0 }))
    this.#crashedMarks = 0
    if (this.#o.clients === 'typescript') this.sim.healTicks(callsMethods(config) ? METHODS_HEAL_TICKS : HEAL_TICKS)
    this.#apps = []
    this.#red = null
    this.#stock = config === 'drop' && this.#o.clients === 'typescript' ? new Stock((seed & 1n) === 1n) : null
    const E = this.#endpointClass
    this.#endpoints = []
    if (this.#o.clients === 'typescript') {
      if (E === null) throw new Error('world: the endpoints are not loaded')
      for (let c = 0; c < cfg.clients; c++) this.#endpoints.push(new E(this.sim, config, c, seed, this.#now, (p) => { this.#current = p }, this.#history, this.#o.still, this.#stock))
      // On `churn` and `short`, row `p3` taken away while client 0's hold of it is away (client DESIGN 5.4).
      if (churns(config)) E.takeAway(this.#endpoints)
    }
    await this.#run()
    // A machine killed for good keeps no app: the heal waits on none of it, and the end checks none (spec/HEAL.md 5.1).
    for (const s of this.#servers) if (this.sim.gone(s.at)) s.app = null
    this.sim.heal()
    this.#healing = true
    await this.#run()
    while (!this.#settled()) {
      this.sim.heal()
      await this.#run()
    }
    // `directory`'s (3), read at the calm, before the end's other checks (spec/HEAL.md 5.1).
    const table = this.sim.directory()
    if (table !== null) throw new Red(`tick ${this.#tick}`, table)
    // Every answer read before the acked writes go to `finish`.
    await macrotask()
    // Every server life's opens resolved, and its unbound open refused.
    for (const s of this.#servers) {
      const app = s.app
      if (app === null) continue
      this.#checkServer(s)
      const waiting = app.waiting()
      if (waiting !== null) throw new Red(`tick ${this.#tick}`, `monitor: open: server ${s.at} life ${s.life}: ${waiting} by the end`)
      const points = app.pointsWaiting()
      if (points !== null) throw new Red(`tick ${this.#tick}`, `monitor: fresh: server ${s.at} life ${s.life}: ${points} by the end`)
    }
    if (config === 'still') this.#stillEnd()
    const w = new Writer(256)
    let handed = 0
    let seen = 0
    const done0 = this.counts.tally.done
    const keep = keepOf(this.#history)
    this.rowMost = 0
    for (const p of this.#endpoints) {
      this.#check(p)
      this.rowMost = Math.max(this.rowMost, p.watch.rowMost)
      if (p.idle()) throw new Red(`tick ${this.#tick}`, `monitor: world: client ${p.at} had ${p.delivers} deliveries and took no event`)
      if (p.pending()) throw new Red(`tick ${this.#tick}`, `monitor: world: client ${p.at} has an event the world filed and no step took`)
      const a = p.app.acked(w, keep)
      handed += a.handed
      seen += a.done
      p.app.tally(this.counts.tally)
      // CL2 (client DESIGN 5.5): each attempt, a write's or a call's, encoded once over all its
      // copies; the lease's register and renews too, which no app made (client DESIGN 5.1).
      const attempts = this.#history.writes.filter((x) => x.process === p.at && x.stream !== null).length + this.#history.calls.filter((x) => x.process === p.at && x.stream !== null).length + (p.app.judges?.asks.length ?? 0) + (p.app.rooms?.calls.length ?? 0) + (this.#stock?.made(`client ${p.at}`) ?? 0) + p.client.leaseWrites
      if (p.client.tally.encodes !== attempts) throw new Red(`tick ${this.#tick}`, `monitor: CL2: client ${p.at} encoded ${p.client.tally.encodes} times for ${attempts} attempts`)
      // CL3's lane calls and commit objects a run, and CL6, from the client's own counts.
      const f = p.client.folds
      if (f.lanes !== f.runs) throw new Red(`tick ${this.#tick}`, `monitor: CL3: client ${p.at} made ${f.lanes} lane() calls for ${f.runs} runs`)
      if (f.made !== f.delivered) throw new Red(`tick ${this.#tick}`, `monitor: CL3: client ${p.at} made ${f.made} commit objects for ${f.delivered} runs handed to links`)
      if (f.heldTrips !== 0) throw new Red(`tick ${this.#tick}`, `monitor: CL6: client ${p.at} made ${f.heldTrips} trips for a get of a row it held`)
      this.counts.calls += p.app.callsEnded()
      this.counts.peeked += p.app.peeked
      this.counts.scripted += p.scripted?.sent ?? 0
    }
    // Every write told `done` is read for `finish`, which takes those `keepOf` keeps (all but on `churn`, where each may be on a row removed later).
    const done = this.counts.tally.done - done0
    if (seen !== done) throw new Red(`tick ${this.#tick}`, `monitor: world: ${done} writes told done and ${seen} read for finish`)
    // Where no client sent a remove, `keepOf` keeps every write, so each told `done` is handed.
    const removes = this.#history.writes.some((x) => x.value === undefined && x.stream !== null)
    if (!removes && handed !== done) throw new Red(`tick ${this.#tick}`, `monitor: world: ${done} writes told done and ${handed} handed to finish`)
    // And every server life's own write told `done`, the lives a crash ended too.
    for (const a of this.#apps) {
      this.counts.ownDone += a.acked(w, keep)
      this.counts.runDone += a.runDone()
      this.counts.runReads += a.runReads
    }
    this.sim.acked(w.copy())
    const events = this.sim.finish()
    const tapeRed = this.tapes.end(this.sim)
    if (tapeRed !== null) throw new Red('at its end', tapeRed)
    if (this.#o.clients === 'typescript') {
      const t0 = performance.now()
      try {
        this.#monitors(config)
      } finally {
        this.counts.monitors += this.#history.spent + performance.now() - t0
      }
      // Porcupine over the seed's writes, each row a register with versions.
      const t1 = performance.now()
      const bad = porcupine(this.#history.writes, otherRows(this.#folds(config), this.#history.writes))
      this.counts.porcupine += performance.now() - t1
      if (bad !== null) throw new Red('at its end', `monitor: porcupine: ${bad}`)
    }
    // Each method call replayed alone, last of the monitors (spec/RECORDER.md 2.8).
    const trace = this.tapes.trace
    if (runsMethods(config) && this.#makeClient !== null && trace !== null) {
      const red = await this.calls.seed(this.callFeed(worldTables), trace)
      if (red !== null) throw new Red('at its end', `monitor: call-replay: ${red}`)
    }
    const c = (k: number): number => this.sim.count(k)
    for (let k = 0; k < 4; k++) this.counts.fresh[k] = (this.counts.fresh[k] ?? 0) + c(7 + k)
    // The seed's refusals by code and its hand-offs by form.
    for (let k = 1; k < 256; k++) this.counts.refused[k] = (this.counts.refused[k] ?? 0) + this.sim.refused(k)
    for (let k = 1; k <= HAND_FORMS; k++) this.counts.hands[k] = (this.counts.hands[k] ?? 0) + this.sim.hand(k)
    // CL5 (client DESIGN 5.5; 2.21): no link's queue in `flow` held more than its cap, on any life
    // of any server; the count is `flow`'s own, given out through the module.
    this.peak = c(11)
    this.waited = c(12)
    const cap = this.sim.flowDial(config, 2)
    if (this.peak > cap) throw new Red('at its end', `monitor: CL5: a link's queue in flow held ${this.peak} bytes, past its cap of ${cap}`)
    // `voters` (2), the seed's last check (spec/HEAL.md 5.1).
    const voters = this.sim.voters()
    if (voters !== null) throw new Red('at its end', voters)
    return `${config} ${seed} ${events} ${this.sim.hash()} heal ${c(0)} crashes ${c(1)} cuts ${c(2)} lost ${c(3)} gains ${c(4)}`
  }

  /**
   * What the replay of a seed's calls needs (calls.ts): the life's client maker, and the world's
   * bytes drawn from the fill a call's client is made with. A test gives its own tables.
   */
  callFeed(tables: Tables): Feed {
    const make = this.#makeClient
    if (make === null) throw new Error('world: the call replay needs the TypeScript clients')
    const draws: Draws = (fill, f) => {
      const was = this.#current
      this.#current = { fill }
      try {
        return f()
      } finally {
        this.#current = was
      }
    }
    return { sim: this.sim, client: clientOf(draws, make), tables, check: this.#config === 'checked' ? worldCheck : null }
  }

  /**
   * The client's monitors at the seed's end (client DESIGN 5.1): each group's committed log, read
   * after `finish`, the plain fold over it, and every monitor over the history and the frames. A
   * red names the tick of the line it read, or the seed's last.
   */
  #monitors(config: ConfigName): void {
    const folds = this.#folds(config)
    const notReady: { process: number, what: string }[] = []
    const finals: Final[] = []
    for (const p of this.#endpoints) {
      const what = p.app.notReady()
      if (what !== null) notReady.push({ process: p.at, what })
      else finals.push(...p.app.finals())
    }
    try {
      const trips = checkSeed({ folds, history: this.#history, watches: this.#endpoints.map((p) => p.watch), nameOf: nameOf(this.sim, config), notReady, finals })
      // `after-lapse` and `lapse-writer`, over `#sessions`' logs and every other group's.
      const sessions = [0, 1].map((g) => readLog('#sessions', idOf(this.sim, '#sessions'), g, this.sim.log('#sessions', g)))
      const stop = this.#endpoints[0]?.stop ?? null
      if ((config === 'lapse' || this.#rests) && stop === null) throw new Red(`tick ${this.#tick}`, 'monitor: lapse-writer: client 0 never stopped')
      const lapse = checkLapse(sessions, [...folds.values()].flatMap((f) => f.logs), this.#history, stop?.session ?? null)
      this.counts.lapse.removed += lapse.removed
      this.counts.lapse.ended += lapse.ended
      this.counts.lapse.told += lapse.told
      // M-lease, over the same logs and each world client's lease writes.
      const lease = checkLease(sessions, this.#endpoints.map((p) => p.watch), this.#history, stop?.session ?? null, this.#sessionMs, this.#toldLapsed())
      for (const k of Object.keys(lease) as (keyof LeaseCounts)[]) this.counts.lease[k] += lease[k]
      for (const p of this.#endpoints) this.counts.stopped += p.stopped
      this.counts.trips += trips.calls
      this.counts.still += trips.still
      this.counts.stillCopies += trips.copies
      this.clientReach = clientReach(this.#endpoints.map((p) => p.watch))
      // Each server's last capture of each resource holds its fold's rows.
      if (this.#outputs !== null) {
        const red = this.#outputs.end(folds, this.#servers.map((s) => s.life))
        if (red !== null) throw new Red(`tick ${this.#tick}`, red)
      }
      // `log-exact` (spec/LOG.md, "The world"): each reader's entries against the plain fold.
      if (config === 'log') {
        const orders = folds.get('orders') as Fold
        // Each cut's first kept batch: how many the cut took.
        const kept = (c: Cut): number => orders.logs.find((l) => l.group === c.group)?.indexes.filter((i) => i <= c.index).length ?? 0
        const cuts = this.#endpoints.flatMap((p) => p.readers?.cuts ?? []).map((c) => ({ ...c, kept: kept(c) }))
        for (const p of this.#endpoints) {
          const rs = p.readers
          if (rs === null) continue
          rs.last()
          logExact(rs.reads, orders, cuts, this.#history.writes.filter((w) => w.resource === 'orders' && w.process === p.at), (r) => rs.paused(r))
        }
      }
      // `check-holds` and `check-saw` (checked.ts), over every resource's log.
      if (config === 'checked') {
        const c = checksHold({ folds, history: this.#history })
        for (const k of Object.keys(c) as (keyof Checked)[]) this.counts.checked[k] += c[k]
      }
      // `log-end`, `ttl` and `tied` (judge.ts), over both clients' judged writes.
      const on = judgedOn(config)
      if (on !== null) judgedHold(folds.get(on.resource) as Fold, this.#endpoints.flatMap((p) => p.app.judges?.asks ?? []), this.counts.judged, leasesOf(sessions))
      // `alone`, `room-live` and `room-read` (rooms.ts), over the links of every life, a dead one's ended.
      if (inRooms(config)) {
        roomsHold(folds, this.#endpoints.flatMap((p) => p.app.rooms ?? []), this.#mirrors(), this.counts.judged)
      }
      // `no-done-after` and `drop-keeps` (drop.ts).
      const wrong = this.#stock?.check() ?? null
      if (wrong !== null) throw new Red(`tick ${this.#tick}`, wrong)
      this.#stock?.tally(this.counts.stock)
      // `past-exact` (past.ts), over each client's pasts.
      for (const p of this.#endpoints) if (p.app.pasts !== null) pastExact(folds, p.app.pasts.asked, p.watch.subs.filter((s) => s.selector === LOG_READ).length, this.counts.judged)
      // `loop-last` (spec/READS.md, "The world"): each link left open, against the plain fold.
      for (const { reads } of this.#endpoints.map((p) => p.app)) {
        if (reads === null) continue
        const red = loopLast(reads.pairs.values(), folds.get('totals') as Fold)
        if (red !== null) throw new Red(`tick ${this.#tick}`, `monitor: ${red}`)
        reads.counts['last turns'] += reads.pairs.size
        for (const k of Object.keys(READS) as (keyof typeof READS)[]) this.counts.reads[k] += reads.counts[k]
      }
      // The D-monitors; the reach counts.
      const d = this.#derivation
      if (d !== null) {
        const totals = folds.get('totals') as Fold
        d.check(folds.get('orders') as Fold, totals, this.#running())
        const sum = (k: 'lives' | 'jumps'): number => this.#apps.reduce((n, a) => n + a.runners.reduce((m, r) => m + livesOf(r)[k], 0), 0)
        this.reach = { a: this.sim.count(5), d: Math.max(sum('lives') - 1, 0), f: this.#crashedMarks, g: sum('jumps'), i: d.stops === 0 ? this.sim.count(6) : 0, ...d.reach(totals) }
      }
    } catch (e) {
      if (e instanceof MonitorRed) throw new Red(`tick ${e.tick ?? this.#tick}`, e.message)
      if (e instanceof LogFault) throw new Red(`tick ${this.#tick}`, `monitor: log: ${e.message}`)
      if (e instanceof DeriveRed || e instanceof LapseRed) throw new Red(`tick ${this.#tick}`, e.message)
      throw e
    }
  }

  /**
   * Whether the heal is done: the world settled, as the Rust driver reads it. With the TypeScript
   * clients, also every write the apps made ended and no ask open in a Node: a copy those
   * clients sent carries a deadline of a second or two, so a copy that lost the race to an
   * answer may still wait in a relay when its write has ended.
   */
  #settled(): boolean {
    if (!this.sim.settled()) return false
    if (this.#o.clients === 'rust') return true
    if (this.#rests && this.sim.count(0) < REST_TICKS) return false
    // On `lapse` and a resting seed, not while client 0 is stopped: what the world filed for it waits for its stop's end.
    if (this.#endpoints.some((p) => p.stop !== null && this.#tick < p.stop.to)) return false
    // On `pace`, nor while a client's pause lasts: what the world filed for it waits for the pause's end.
    if (this.#endpoints.some((p) => p.pause !== null && this.#tick < p.pause.to)) return false
    // Nor while its stop is owed: a lease ask out past the world's calm holds the stop back.
    if (this.#endpoints.some((p) => p.stopOwed)) return false
    // `run-writes`: once the world has settled and no Node holds an ask open, a handler's write of
    // a live life not yet ended never will: a run hands each down at its step's end. On a shared root
    // one told to try again waits first (`lineWait`), and is no Node's meanwhile; nor is one that just
    // went, until the server's next turn, which takes no longer.
    if (this.sim.openAsks() === 0) {
      for (const s of this.#servers) {
        const row = s.app?.runWaiting() ?? null
        if (row === null) continue
        const client = shares(this.#config) ? s.main?.client() ?? null : null
        if (client?.open.some((a) => a.state !== 'out' || a.at - client.span > this.#now - this.#lineWait) === true) continue
        throw new Red(`tick ${this.#tick}`, `monitor: run-writes: server ${s.at} life ${s.life}: a handler's write to ${row} never ended, and the world has settled`)
      }
    }
    // Nor while a client has a lookup due or out: its next step dials or reads (spec/HEAL.md 5.1).
    if (this.#endpoints.some((p) => p.client.finding())) return false
    if (!(this.#endpoints.every((p) => p.app.settled()) && this.#servers.every((s) => (s.app?.settled() ?? true) && (s.stock?.unsettled() ?? null) === null) && this.sim.openAsks() === 0)) return false
    // On `log`, nor while a reader still open and not paused is below its first SNAP's place (`log-exact`).
    if (this.#endpoints.some((p) => p.readers !== null)) {
      const fold = this.#folds(this.#config).get('orders') as Fold
      if (this.#endpoints.some((p) => p.readers?.behind(fold) === true)) return false
    }
    this.#lag = null
    this.#lag = this.#owesWrite() ? 'monitor: world: no write was told done' : this.#history.timed(() => this.#lagging())
    if (this.#lag === null && this.#derivation !== null) this.#lag = this.#history.timed(() => this.#derivedBehind())
    return this.#lag === null
  }

  /** Whether none of the clients' writes was told `done` yet: every seed but `solo`'s has one, in its heal where the opens resolve no sooner, so its apps write on there and it has not healed. */
  #owesWrite(): boolean { return this.#config !== 'solo' && !this.#endpoints.some((p) => p.app.hasDone()) }

  /** Whether a deriver of a server's life runs: made, and not stopped for good by `expired`. */
  #running(): boolean {
    return this.#servers.some((s) => {
      const r = s.app?.deriving()?.runner
      return r !== undefined && livesOf(r).expired === 0
    })
  }

  /** What the deriver has still to do, in words, or null once each slot's cursor is at its last change record. */
  #derivedBehind(): string | null {
    const d = this.#derivation as Derivation
    const folds = this.#folds(this.#config)
    const runners = this.#servers.flatMap((s) => { const x = s.app?.deriving() ?? null; return x === null ? [] : [x] })
    try {
      return d.behind(folds.get('orders') as Fold, folds.get('totals') as Fold, runners, this.#running())
    } catch (e) {
      if (e instanceof LogFault) throw new Red(`tick ${this.#tick}`, `monitor: log: ${e.message}`)
      throw e
    }
  }

  /**
   * Each resource's plain fold over its groups' logs as the first machine not killed for good holds them now (client DESIGN
   * 5.1); a log that does not read is red. Read only once the world has settled, when every server
   * is up, has opened every resource and holds each group at one index.
   */
  #folds(config: ConfigName): Map<string, Fold> {
    const folds = new Map<string, Fold>()
    try {
      for (const name of CONFIG[config].resources) {
        const id = idOf(this.sim, name)
        folds.set(name, new Fold([0, 1].map((g) => readLog(name, id, g, this.sim.log(name, g)))))
      }
    } catch (e) {
      if (e instanceof LogFault) throw new Red(`tick ${this.#tick}`, `monitor: log: ${e.message}`)
      throw e
    }
    return folds
  }

  /**
   * The first client subscription still open that lacks records of its group's log, or link whose
   * place is behind the log's end, in words, or null (2.16, as built): the heal waits for the
   * frames on their way, and for a link between subscriptions to subscribe again, so that after it
   * each link holds the log's end. M-flow's checks run here too, as far as the records go.
   */
  #lagging(): string | null {
    const v = { folds: this.#folds(this.#config), nameOf: nameOf(this.sim, this.#config) }
    for (const p of this.#endpoints) {
      let lag: string | null
      try {
        lag = flowOf(v, p.watch)
      } catch (e) {
        if (e instanceof MonitorRed) throw new Red(`tick ${e.tick ?? this.#tick}`, e.message)
        throw e
      }
      if (lag !== null) return `client ${p.at}: ${lag}`
      const late = p.app.reads === null ? null : loopLast(p.app.reads.pairs.values(), v.folds.get('totals') as Fold)
      if (late !== null) return late
      if (p.app.notReady() !== null) continue
      for (const f of p.app.finals()) {
        const fold = v.folds.get(f.resource)
        const behind = fold === undefined ? null : behindOf(fold, f)
        if (behind !== null) return `client ${p.at}: ${behind}`
      }
    }
    return inRooms(this.#config) ? roomLate([...this.#endpoints.flatMap((p) => p.app.rooms?.mirrors ?? []), ...this.#mirrors()], v.folds) : null
  }

  /** The judged writes and the rooms' calls told `lapsed`, which the history does not hold. */
  #toldLapsed(): LapseTold[] {
    return this.#endpoints.flatMap((p) => [...(p.app.judges?.asks ?? []), ...(p.app.rooms?.calls ?? [])]).flatMap((x) =>
      x.answer !== null && 'code' in x.answer && x.answer.code === 'lapsed' ? { stream: x.stream, at: x.answered as number, what: 'part' in x ? `judged write to ${x.part}` : `call of ${x.method}` } : [])
  }

  /** In rooms, the link of each server life on the whole of `rooms`, a dead one's ended. */
  #mirrors(): Mirror[] {
    for (const a of this.#apps) if (a.mirror !== null) a.mirror.open = this.#servers.some((s) => s.app === a)
    return this.#apps.flatMap((a) => a.mirror ?? [])
  }

  /** Steps to `End`. */
  async #run(): Promise<void> {
    for (;;) {
      this.#inStep = true
      const s = this.sim.step()
      this.#inStep = false
      if (s.kind === END) return
      this.counts.steps++
      this.#now = this.sim.now()
      this.#tick = this.#now - START_MS
      this.#history.at = this.#tick
      if (s.kind === START || s.kind === TURN) {
        await this.#serverStep(s.kind, s.at)
      } else if (s.kind === DELIVER || s.kind === CLIENT_TICK) {
        if (this.#o.clients === 'rust') {
          this.sim.standIn()
          continue
        }
        const p = this.#endpoints[s.at - CONFIG[this.#config].servers]
        if (p === undefined) throw new Error(`world: a step of endpoint ${s.at}, no client's`)
        this.#current = p
        p.app.writeInHeal = this.#healing && (this.#owesWrite() || (this.#config !== 'solo' && p.stopOwed))
        p.step(s.kind, s.at, this.#now, this.#tick, this.#healing)
        this.#check(p)
        if (p.started()) {
          this.counts.waits++
          await macrotask()
          this.#check(p)
        }
        p.finish()
        this.#current = null
      } else {
        throw new Error(`world: an outside step of kind ${s.kind}`)
      }
      if (this.#stock !== null) {
        // Each life but a server's first followed a crash.
        const crashes = this.sim.count(1)
        this.#stock.stepped(crashes, crashes - this.#servers.reduce((n, x) => n + Math.max(x.life - 1, 0), 0), this.#servers.map((x) => x.stock?.open === true))
      }
      this.#derived()
    }
  }

  /** D-lost and D-stop after each outside step. */
  #derived(): void {
    const d = this.#derivation
    if (d === null) return
    try {
      d.step((name, g, from) => this.sim.committed(name, g, from), (at) => this.#servers[at]?.app?.deriving()?.runner ?? null)
    } catch (e) {
      if (e instanceof DeriveRed) throw new Red(`tick ${this.#tick}`, e.message)
      throw e
    }
  }

  /** A server life's client, seen by the world: each bare mark as it goes, and until it is answered. */
  #spied(c: Client, s: Server, d: Derivation): Client {
    const mark = c.mark.bind(c)
    c.mark = (at, stream, slot, number) => {
      const h = mark(at, stream, slot, number)
      if (h instanceof FeroError) return h
      d.sent(s.at, stream.id, number, `${s.life}/${stream.life}`)
      const life = s.life
      s.marksOut++
      const off = (): void => { if (s.life === life) s.marksOut-- }
      h.then(off, off)
      return h
    }
    return c
  }

  /** The world cuts a resource's log, and the deriver record takes its floors. */
  #cut(name: string): void {
    this.#derivation?.cut(this.sim.cut(name))
  }

  /** A client's fault, or its app's, is red. */
  #check(p: Endpoint): void {
    const fault = p.fault ?? p.app.fault
    if (fault !== null) throw new Red(`tick ${this.#tick}`, fault)
  }

  /**
   * A server's step: a life's start, or a turn, then the macrotask when a promise settled, then
   * the main thread's finish, with the `turn` monitor reading every line call it makes.
   */
  async #serverStep(kind: number, at: number): Promise<void> {
    const s = this.#servers[at]
    if (s === undefined) throw new Error(`world: a step of endpoint ${at}, no server's`)
    if (kind === TURN) {
      if (s.lastTurn === this.#tick) throw new Red(`tick ${this.#tick}`, `monitor: turn: server ${at} had two turns in tick ${this.#tick}`)
      s.lastTurn = this.#tick
      this.counts.turns++
    }
    this.#server = at
    this.#step = { at, kind, takes: 0, lastTake: -1, more: false, handIns: 0, noticed: new Set(), runs: 0, lastRun: null, asked: [] }
    this.#current = { fill: (into) => { if (s.fill === null) throw new Error(`world: server ${at} draws before its life`); s.fill(into) } }
    try {
      if (kind === START) this.#start(s)
      const m = s.main as Main
      useMain(m)
      // A turn that only fell due ticks the main thread and takes nothing.
      const woke = kind === TURN && this.sim.woke(at)
      if (kind === TURN && !woke) this.counts.dueTurns++
      m.begin()
      const told = m.told
      if (woke) this.#turn(s, m)
      // A start always waits: its opens' refusals are reactions too.
      if (kind === START || m.started()) {
        this.counts.waits++
        await macrotask()
      }
      s.stock?.look(this.#now, this.#healing)
      this.#checkServer(s)
      this.counts.outputs.told += m.told - told
      // Pick 8: the items of a run of one resource's notices are told as one commit, so a step
      // tells no more commits than its runs (a lean or passed-over run tells none).
      const st0 = this.#step as Step
      if (this.#outputs !== null && m.told - told > st0.runs) {
        throw new Red(`tick ${this.#tick}`, `monitor: outputs: server ${at} told ${m.told - told} commits in a step whose takes held ${st0.runs} runs of notice items: a take told in parts (2.8)`)
      }
      if (this.#outputs !== null) this.#captured(s)
      if (this.#o.still.listen === 'late' && this.#config === 'still' && at === 0) this.#late(s)
      m.finish()
      const st = this.#step as Step
      if (woke) {
        if (st.more) throw new Red(`tick ${this.#tick}`, `monitor: turn: server ${at}'s turn ended with a take that left items behind (kind 13)`)
      } else if (kind === TURN && st.takes !== 0) {
        throw new Red(`tick ${this.#tick}`, `monitor: turn: server ${at} took in a turn that only fell due`)
      }
      const due = m.due()
      this.sim.due(at, due === null ? null : Math.max(due - START_MS, this.#tick + 1))
    } finally {
      useMain(null)
      this.#server = null
      this.#step = null
      this.#current = null
    }
  }

  /** A new life: its seed, its main thread, its app's opens, and its readers' due tick. */
  #start(s: Server): void {
    const cfg = CONFIG[this.#config]
    s.life = this.sim.life(s.at)
    this.tapes.start(this.sim, s.at, s.life)
    s.fill = seeded(this.sim.lifeSeed(s.at))
    s.numbers = new Map()
    s.opened = new Set()
    s.lastTurn = -1
    // Count f: the life before ended by a crash with a done mark out.
    if (s.marksOut > 0) this.#crashedMarks++
    s.marksOut = 0
    const d = this.#derivation
    // On a shared root the opens of a table another server holds wait, and say so: that is what it is for.
    const say = d !== null ? { say: (line: string) => { d.said(s.at, line, s.app?.deriving()?.runner ?? null) } } : shares(this.#config) ? { say: () => {} } : {}
    const make = this.#makeClient
    const client = make === null ? {} : { client: d === null ? make : (o: Parameters<MakeClient>[0]) => this.#spied(make(o), s, d) }
    const data = this.#lifeData === null ? {} : { data: this.#lifeData() }
    const main = new Main({ founding: { voters: votersOf(this.#config) }, print: () => { this.counts.faults++ }, ...say, ...client, ...data })
    s.main = main
    const deriving = d === null ? null : { d, derives: cfg.derivers.includes(s.at), pause: cfg.pause ?? null, cut: (name: string) => { this.#cut(name) }, ...(cfg.after === undefined ? {} : { after: cfg.after }) }
    const extra = this.sim.extra(s.at)
    // The Rust stand-in's clients call no method, so its `totals` has none: with some, their writes are `methods-only`.
    const scripts = this.#o.clients === 'typescript'
    const methods = !scripts || !callsMethods(this.#config) ? [] : inRooms(this.#config) ? Object.keys(HALL_METHODS) : shares(this.#config) ? [...METHODS, PEEK] : this.#stock !== null ? [...METHODS, PUT] : METHODS
    s.app = new ServerApp(s.at, main, cfg.resources, cfg.servers === 1, scripts, s.life, methods, deriving, cfg.points === true, this.#config === 'short', extra === null ? null : START_MS + extra, () => this.sim.wakeOwed(s.at), scripts && this.#config === 'checked')
    this.#apps.push(s.app)
    if (shares(this.#config) || directs(this.#config)) s.app.answered = (name) => this.sim.answered(s.at, [...cfg.resources, EXTRA].indexOf(name))
    const outputs = this.#outputs
    if (outputs !== null) s.app.opened = (name, h) => { outputs.open(s.at, s.life, name, h.data) }
    // On `still`, `--listen early` builds a listening view when the life opens `orders`; `late`, server 0's, keeps the handle's `data` for `#late`.
    if (this.#config === 'still' && this.#listen !== null) {
      const listen = this.#listen
      if (this.#o.still.listen === 'early') s.app.opened = (_name, h) => { listen(h.data, 1) }
      else if (this.#o.still.listen === 'late' && s.at === 0) s.app.opened = (_name, h) => { this.#pinData = h.data }
    }
    useMain(main)
    s.app.start()
    s.stock?.lost()
    s.stock = this.#stock === null ? null : new StockServer(`server ${s.at} life ${s.life}`, main, new Draw(this.sim.lifeSeed(s.at) ^ 0xd209n), this.#stock, this.#now, () => s.stockId, (text) => { this.#red ??= text })
    s.stock?.start()
    if (this.#o.readers) {
      s.due = this.#tick + 20
      this.sim.readerDue(s.at, s.due)
    }
  }

  /** A turn: the readers when due, then the main thread's turn; a throw from it is red. */
  #turn(s: Server, m: Main): void {
    if (s.due !== null && s.due <= this.#tick) {
      s.due = null
      this.sim.readerDue(s.at, null)
      s.app?.readers(idOf(this.sim, CONFIG[this.#config].resources[0] as string))
    }
    try {
      m.turn()
    } catch (e) {
      if (e instanceof Red) throw e
      throw new Red(`tick ${this.#tick}`, `monitor: turn: server ${s.at}'s turn threw: ${textOf(e)}`)
    }
  }

  /**
   * The `outputs` monitor's captures at the step's end, inside it, of each resource
   * the life opened in the step and each whose kind 7 or kind 8 items its takes held.
   */
  #captured(s: Server): void {
    const outputs = this.#outputs as Outputs
    const ids = (this.#step as Step).noticed
    const told = new Set(CONFIG[this.#config].resources.filter((name) => ids.has(hex(idOf(this.sim, name)))))
    const before = { ...outputs.counts }
    let red: string | null
    try {
      red = outputs.step(s.at, s.life, told)
    } catch (e) {
      red = `monitor: outputs: server ${s.at} life ${s.life}: a capture threw: ${textOf(e)}`
    }
    this.counts.outputs.captures += outputs.counts.captures - before.captures
    this.counts.outputs.compared += outputs.counts.compared - before.compared
    if (red !== null) throw new Red(`tick ${this.#tick}`, red)
  }

  /**
   * `--listen late` (the recorder's page 5.4): server 0's first step after every set of the seed
   * has its answer builds the first view over `orders`' `data`, a listener's first picture; its
   * next step builds the second, a full pass. The marks are the line calls the server had made
   * before, between and after, for `pins.ts`.
   */
  #late(s: Server): void {
    const data = this.#pinData, listen = this.#listen, p = this.#endpoints[0]
    if (data === null || listen === null || p === undefined || s.life !== 1) return
    const calls = (): number => this.tapes.calls(0).reduce((n, l) => n + l.length, 0)
    if (this.pins === null) {
      if (!p.app.allDone(this.#o.still.sets)) return
      this.pins = { before: calls(), first: null, second: null }
      listen(data, 1)
      this.pins.first = calls()
    } else if (this.pins.second === null) {
      listen(data, 2)
      this.pins.second = calls()
    }
  }

  /** `still`'s end checks: every set made, and a late listener that ran twice. */
  #stillEnd(): void {
    const made = this.#endpoints[0]?.app.made() ?? 0
    const want = this.#o.still.sets
    if (this.#o.clients === 'typescript' && made !== want) throw new Red(`tick ${this.#tick}`, `monitor: still: made ${made} of ${want} sets`)
    if (this.#o.still.listen === 'late' && this.pins?.second == null) throw new Red(`tick ${this.#tick}`, 'monitor: still: the late listener did not make both its views')
  }

  /**
   * The `open` monitor: each open resolved only after kind 10 named its number, and an app's fault
   * is red. The app's fault is read after: an open resolved too soon (open.2 off) makes its fresh
   * point throw, and the open monitor names the cause.
   */
  #checkServer(s: Server): void {
    const app = s.app
    if (app === null) return
    for (const name of app.resolved()) {
      const n = s.numbers.get(name)
      if (n === undefined) throw new Red(`tick ${this.#tick}`, `monitor: open: server ${s.at}: ${name} resolved with no call 8 for it: not a server's open`)
      if (!s.opened.has(n)) throw new Red(`tick ${this.#tick}`, `monitor: open: server ${s.at}: ${name} resolved before the world read kind 10 for resource ${n}`)
    }
    if (app.fault !== null) throw new Red(`tick ${this.#tick}`, app.fault)
    if (this.#red !== null) throw new Red(`tick ${this.#tick}`, this.#red)
    const fault = this.#derivation?.fault ?? null
    if (fault !== null) throw new Red(`tick ${this.#tick}`, fault)
  }
}

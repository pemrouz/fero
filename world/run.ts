// The full-stack world's runner (server/DESIGN.md 2.1, as built at S4b, and 2.10, as built at
// S5): the WASM build of the simulator, stepped one outside step at a time from here. Each
// server life runs the product's main thread (server/main.ts) with its app code
// (server-app.ts): its opens at its start, its turn at each wake, and every take read again
// strictly by the world's own reader for the `turn` and `open` monitors. The clients are the
// product client, each on its step object with its app, or with `--clients rust` the Rust
// driver's scripted clients, whose seed lines must equal `sim-run full`'s.
//
//   node world/run.ts [--config base[,solo]] [--seeds a..b] [--shard i/n] [--clients typescript|rust] [--readers]
//                     [--threads one|group|shared2|shared3|shared4] [--every <n|off>] [--again] [--keep <dir>] [--digests]
//                     [--history <dir>] [--reach]
//       each seed's line, then `ok world: <config> seeds <a>..<b>, <n> green, <clients> clients`;
//       a red seed stops its configuration: `FAIL world <config> seed <s> tick <t>: <text>`.
//       `--threads` is how a server's groups sit on its kernel threads (spec/SHELL.md 2.15, as
//       built at HT3): `group`, the default, a Node a group and the front; `one`, one Node.
//       Every seed's tapes and journals are read after `finish` by `tape-read` and `tape-calls`
//       (tape.ts; spec/RECORDER.md 5.1, as built at R4), and a red seed's trace is written to
//       `--keep`'s folder or else target/world/. `--every` is the tapes' digest spacing, 1 unless
//       given; `off` records nothing and reads no trace. `--again` is TEST-02's check (again.ts):
//       each seed run twice with another between, and a second process whose lines and trace
//       digests must be the same; it ends `..., again`. `--keep` writes every seed's trace, and
//       `--digests` prints `trace <config> <seed> <digest>` after each seed's line.
//       With the TypeScript clients, the client's monitors run at each seed's end (client DESIGN
//       2.16): over the seed's history, each client's frames and each group's committed log.
//       `--history <dir>` writes each seed's history there, `<config>-<seed>.jsonl`.
//       Since C9a, Porcupine checks the seed's writes after them (porcupine.ts; client DESIGN
//       2.18 pick 5), its time on the drain line beside the monitors'.
//       Each prints `client reach <config>: a <n>, ...`, the client's reach counts (its 5.5; C9a's
//       pick 4) summed over its seeds; with `--reach`, a count of (a) to (d) at 0 fails `churn`.
//       And CL1 to CL3's counts (the client's 5.5; C9a): one frame a link a turn, each attempt
//       encoded once, and one SUB a group, as checks of the seed; since C9c (its 2.21 picks 2
//       and 3) CL3's lane() calls and commit objects a run and CL6's trips for a held row too,
//       from the client's own counts. And CL5 (C9c's pick 9): no link's queue in `flow` past its
//       cap, from `flow`'s own count; each prints `queue <config>: peak <n> bytes, ...`, and since
//       V5-63 question 3 the pictures that waited for their link's room (the client's 2.10, "A
//       picture across steps", pick 9): a `churn` run of 200 seeds or more with none fails.
//       A configuration with a deriver prints `reach <config>: a <n>, ...`, the deriver page's 5.3
//       counts summed over its seeds (R4c's pick 8); with `--reach`, a count its row needs at 0
//       fails the run, `FAIL reach <config>: ...`.
//       On `methods` with the TypeScript clients and tapes, the last monitor, `call-replay`,
//       replays each method call of the seed alone (calls.ts; spec/RECORDER.md 2.8, as built at R9).
//       Since S6 (server/DESIGN.md 2.8, as built at S6, picks 18 to 20), with the TypeScript
//       clients each life's main thread has a maker of `data` sources (server/backing.ts), and on
//       `text-key` each life reads its resources through `data`: the `outputs` monitor
//       (outputs.ts) captures its views inside the server's step and checks them; a call 3 there is
//       red, and on every other configuration a listened notice or a kind 8 item. It prints
//       `outputs text-key: captures <n>, ...`; with `--reach`, states compared or kind 8 items at 0
//       fail it, `FAIL outputs text-key: ...`.
//       Since HT3 (its pick 13) each configuration prints two lines more on the error stream,
//       summed over its seeds: `refused <config>: <name> <n>, ...`, the answers that carried each
//       refusal code to a client or a server's own ask, and `handoffs <config>: 1 <n>, ..., 12 <n>`,
//       each form of a hand-off between a server's kernel threads as a Node stepped it.
//   RULE_OFF=<id>[:rust|:ts] node world/run.ts --plant <config> [--seeds a..b] [...]
//       each seed with every rule on, then with the rule off, to the first red; a planted seed
//       that stays green runs again planted, and its two lines must be equal (`same-bytes`).
//       Ends `ok plant <id>: red on <config> seed <s>, <text>`, or `FAIL plant <id>: no seed of <n> red`.
//
// On its error stream it prints the drain measure: a configuration's time a seed (the loop
// alone, the module built and loaded), its p99 and its largest seed, and a seed's outside steps, line calls, macrotasks
// waited, writes, and the main threads' turns, takes and hand-ins, with S5a's kind 9 items and
// own writes told done, and the share of the time a seed the client's monitors took (inside
// it), and on `methods` CL7's counts (C8: calls on the client's frames, the still ones and
// their copies; a run with no still call fails as empty, held by the run alone, with no unit
// row); and beside it RC3's line, `tape <config>: ...`, a seed's line calls, call events, tape
// events and bytes, and journal rows and bytes; and on `methods` R9's, `call-replay methods: ...`,
// a seed's calls replayed, their hand-ins and own asks, and the time. Exit 0 green, 1 red, 2 a
// command it cannot run.
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import path from 'node:path'
import { install, seeded, uninstall } from '../client/src/world.ts'
import { offHits, switchAllOn, switchOff } from '../client/src/rule.ts'
import { RETRY, codeName } from '../client/src/error.ts'
import { Writer } from '../client/src/codec/num.ts'
import { Reader } from '../client/src/codec/num.ts'
import { readText } from '../client/src/codec/text.ts'
import { installLine, uninstallLine } from '../server/line.ts'
import { Main, type MakeClient, useMain } from '../server/main.ts'
import { KIND, lineOver } from './line.ts'
import { AGAIN, ANSWERS, BATCH, CALL, ENDED, FRESH, LEADERSHIP, MORE, NOTICES, OPENED, hex, readEntries, readItems } from './items.ts'
import { ServerApp } from './server-app.ts'
import type { Outputs } from './outputs.ts'
import type { Data, MakeData } from '../server/backing.ts'
import { Recorder, type SeedTrace, keepTrace, tapeLine, writeTrace } from './tape.ts'
import { CallReplay, type Draws, type Feed, type Tables, callsLine, worldTables } from './calls.ts'
import { Again, type First, Second, againOrder, partedText, third } from './again.ts'
import { type Still, type Tally, keepOf } from './app.ts'
import type { Endpoint } from './endpoint.ts'
import { History } from './history.ts'
import { otherRows, porcupine } from './porcupine.ts'
import { type ClientReach, clientReach } from './watch.ts'
import { Fold, LogFault, readLog } from './log.ts'
import { type Final, MonitorRed, behindOf, checkSeed, flowOf } from './monitor.ts'
import { LapseRed, type LapseCounts, type LeaseCounts, checkLapse, checkLease } from './lapse.ts'
import { DeriveRed, Derivation, GROUPS, type Reach, livesOf } from './derive.ts'
import { FeroError } from '../client/src/error.ts'
import type { Client } from '../client/src/client.ts'
import { CLIENT_TICK, CONFIG, CONFIGS, type ConfigName, DELIVER, END, PROJECT, ROOT, SEEDED, START, START_MS, Sim, TURN, DEFAULT_THREADS, HAND_FORMS, THREADS, type Threads, type WasmModule, loadModule, modulePath, resourceId } from './wasm.ts'

export { resourceId }

/**
 * Pick 16's order of a take's items: each kind's rank, never falling within one take; a fresh
 * point's end after the answers (S5c); a kind 8 item in its group's notices' place (S6).
 */
const RANK: Readonly<Record<number, number>> = { [LEADERSHIP]: 0, [NOTICES]: 1, [AGAIN]: 1, [ANSWERS]: 2, [FRESH]: 3, [BATCH]: 4, [ENDED]: 4, [OPENED]: 5, [CALL]: 6, [MORE]: 7 }
/** The heal's calm ticks with the TypeScript clients: the resend span's top and S4a's 300. */
const HEAL_TICKS = 4300
/** One seed in this many rests (server/DESIGN.md 2.5, "Seeds that rest"): its heal goes on until each lease the chaos left has ended. */
const REST_EVERY = 4
/** A resting seed's calm ticks at least: a world client's `session.ms`, 1,500, and 300. */
const REST_TICKS = 1_800
/**
 * The heal's calm ticks on `methods` (2.9, as built at S7, S7a): a call may wait out its 10 s
 * deadline, so a call's deadline and S4a's 300.
 */
const METHODS_HEAL_TICKS = 10_300
/** The plants' seeds unless `--seeds` says. */
const PLANT_SEEDS = 20

/** A command the runner cannot run. */
class Usage extends Error {}

export interface Options {
  configs: ConfigName[]
  from: number
  to: number
  shard: { i: number, n: number } | null
  clients: 'typescript' | 'rust'
  readers: boolean
  /** HT3's: how a server's groups sit on its kernel threads. */
  threads: Threads
  plant: ConfigName | null
  /** Where each seed's history goes, or null. */
  history: string | null
  /** RULE_OFF, read: the id and which halves it switches off. */
  off: { id: string, rust: boolean, ts: boolean } | null
  /** R4's: the tapes' digest spacing (null: they record nothing), `--again`, `--keep`'s folder, `--digests`. */
  every: number | null, again: boolean, keep: string | null, digests: boolean
  /** R4c's `--reach`: a count of 5.3 at 0 fails the run. */
  reach: boolean
  /** R6's: what `still` writes, and which servers' lives listen through `data` (the recorder's page 5.4). */
  still: Still & { listen: 'none' | 'early' | 'late' }
}

/** RULE_OFF=<id>[:rust|:ts], read; the id must be the ledger's. */
export const readOff = (value: string | undefined, ids: ReadonlySet<string>): Options['off'] => {
  if (value === undefined || value === '') return null
  const half = value.endsWith(':rust') ? 'rust' : value.endsWith(':ts') ? 'ts' : 'both'
  const id = half === 'both' ? value : value.slice(0, value.lastIndexOf(':'))
  if (!ids.has(id)) throw new Usage(`RULE_OFF names ${id}, which spec/ledger.json does not hold`)
  return { id, rust: half !== 'ts', ts: half !== 'rust' }
}

/** The ledger's rule ids. */
export const ledgerIds = (): Set<string> => {
  const rules = JSON.parse(readFileSync(path.join(ROOT, 'spec', 'ledger.json'), 'utf8')) as { id: string }[]
  return new Set(rules.map((r) => r.id))
}

/** The command's options, read; a Usage when they do not read. */
export const readArgs = (argv: readonly string[], env: Readonly<Record<string, string | undefined>>): Options => {
  const o: Options = { configs: [...SEEDED], from: 1, to: 20, shard: null, clients: 'typescript', readers: false, threads: DEFAULT_THREADS, plant: null, history: null, off: null, every: 1, again: false, keep: null, digests: false, reach: false, still: { sets: 10_000, rows: 100, bytes: 100, listen: 'none' } }
  let seeds = false
  const config = (s: string | undefined): ConfigName => {
    if (!(CONFIGS as readonly string[]).includes(s ?? '')) throw new Usage(`no configuration ${s ?? ''}; there are ${CONFIGS.join(', ')}`)
    return s as ConfigName
  }
  for (let k = 0; k < argv.length; k++) {
    const a = argv[k], v = argv[k + 1]
    switch (a) {
      case '--config':
        o.configs = (v ?? '').split(',').map(config)
        k++
        break
      case '--seeds': {
        const m = /^(\d+)\.\.(\d+)$/.exec(v ?? '')
        if (m === null || Number(m[1]) > Number(m[2]) || !Number.isSafeInteger(Number(m[2]))) throw new Usage('--seeds is a..b, a at most b')
        o.from = Number(m[1])
        o.to = Number(m[2])
        seeds = true
        k++
        break
      }
      case '--shard': {
        const m = /^(\d+)\/(\d+)$/.exec(v ?? '')
        if (m === null || Number(m[1]) >= Number(m[2])) throw new Usage('--shard is i/n, i below n')
        o.shard = { i: Number(m[1]), n: Number(m[2]) }
        k++
        break
      }
      case '--clients':
        if (v !== 'typescript' && v !== 'rust') throw new Usage('--clients is typescript or rust')
        o.clients = v
        k++
        break
      case '--threads':
        if (!(THREADS as readonly string[]).includes(v ?? '')) throw new Usage(`--threads is ${THREADS.join(' or ')}`)
        o.threads = v as Threads
        k++
        break
      case '--readers':
        o.readers = true
        break
      case '--reach':
        o.reach = true
        break
      case '--plant':
        o.plant = config(v)
        k++
        break
      case '--every':
        if (v === 'off') o.every = null
        else if (/^[1-9]\d{0,8}$/.test(v ?? '')) o.every = Number(v)
        else throw new Usage('--every is a number above 0, or off')
        k++
        break
      case '--keep':
        if (v === undefined || v === '') throw new Usage('--keep names a folder')
        o.keep = path.resolve(v)
        k++
        break
      case '--again':
      case '--digests':
        o[a === '--again' ? 'again' : 'digests'] = true
        break
      case '--sets':
      case '--rows':
      case '--bytes': {
        const n = /^[1-9]\d{0,8}$/.test(v ?? '') ? Number(v) : 0
        if (n === 0) throw new Usage(`${a} is a number above 0`)
        o.still = { ...o.still, [a.slice(2)]: n }
        k++
        break
      }
      case '--listen':
        if (v !== 'none' && v !== 'early' && v !== 'late') throw new Usage('--listen is none, early or late')
        o.still = { ...o.still, listen: v }
        k++
        break
      case '--history':
        if (v === undefined || v === '') throw new Usage('--history names a folder')
        o.history = v
        k++
        break
      default:
        throw new Usage(`no option ${a ?? ''}`)
    }
  }
  o.off = readOff(env['RULE_OFF'], ledgerIds())
  if (o.off !== null && o.plant === null) throw new Usage('RULE_OFF goes with --plant: a plant never runs as a green gate 16')
  if (o.plant !== null && o.off === null) throw new Usage('--plant needs RULE_OFF=<id>[:rust|:ts]')
  if (o.again && o.plant !== null) throw new Usage('--again goes not with --plant: a plant\'s same-bytes is the seed then the seed again')
  if (o.every === null && (o.again || o.keep !== null || o.digests)) throw new Usage('--again, --keep and --digests read the tapes, which --every off leaves empty')
  if (o.history !== null && o.clients === 'rust') throw new Usage('--history goes with the TypeScript clients: the Rust stand-in makes no history')
  if (o.plant !== null) {
    o.configs = [o.plant]
    if (!seeds) { o.from = 1; o.to = PLANT_SEEDS }
  }
  return o
}

/** A resource's name by its id, among those a configuration opens and `#sessions`, or null. */
const nameOf = (config: ConfigName): ((id: Uint8Array) => string | null) => {
  const ids = [...CONFIG[config].resources, '#sessions'].map((name) => ({ name, id: resourceId(PROJECT, name) }))
  return (id) => ids.find((x) => x.id.every((b, k) => b === id[k]))?.name ?? null
}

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
  /** Each write a run of the life handed in by call 1 and no kind 9 has answered: link, ask and number (S7a). */
  hands: Set<string>
  /** The tick of the life's last turn. */
  lastTurn: number
  /** The life's `#groups` joins sent and not yet answered (count f of R4c's pick 8). */
  joinsOut: number
}

/**
 * The server step running now, as the `turn` monitor reads its line calls; since S6 the
 * resources, by id as hex, whose kind 7 or kind 8 items its takes held.
 */
interface Step { at: number, kind: number, takes: number, firstTake: number, lastTake: number, more: boolean, handIns: number, noticed: Set<string>, runs: number, lastRun: string | null }

/** A seed's counts, for the drain measure. */
interface Counts {
  steps: number, lines: number, waits: number, scripted: number, tally: Tally
  /** The main threads': turns, takes, hand-ins, and lines their fault printers wrote; own writes told `done` (S5a). */
  turns: number, takes: number, handIns: number, faults: number, ownDone: number
  /** Turns that only fell due, a ticker's (R4b's pick 5, and S5c's points): they take nothing. */
  dueTurns: number
  /** Since S7a: the runs' entries handed in, the kind 9 items for their writes, the calls ended, and the runs' writes told `done`. */
  runEntries: number, runAnswers: number, calls: number, runDone: number
  /** Since C8, CL7's: calls with a copy on the client's frames, the still ones and their copies. */
  trips: number, still: number, stillCopies: number
  /** The milliseconds the client's monitors took: their reads in the loop and their checks at the end. */
  monitors: number
  /** Since C9a: the milliseconds Porcupine took, the seed's writes written out and checked. */
  porcupine: number
  /** The takes' strict read: items read, their bytes, and the items of each kind (an index is a kind). */
  items: number, takeBytes: number, kinds: number[]
  /** Since S5c: fresh points asked, reached and not reached (server/DESIGN.md 2.13), and read states dropped as another life's, from the world's counts 7 to 10. */
  fresh: number[]
  /** Since S5b: lease rows removed, sessions ended in a group, and writes told `lapsed` (server/DESIGN.md 2.12, pick 13). */
  lapse: LapseCounts
  lease: LeaseCounts
  /** Since S5b: the steps client 0's stop passed over on `lapse`. */
  stopped: number
  /** Since S6, on `text-key`: the `outputs` monitor's captures and states compared across servers, and the takes told to `data`. */
  outputs: { captures: number, compared: number, told: number }
  /** HT3's (its pick 13): the answers that carried each refusal code, by the code's number, and the hand-offs a Node stepped, by form. */
  refused: number[], hands: number[]
}

/** A red seed: the tick it reached and the first red check's text. */
export class Red extends Error {
  readonly tick: string
  /** The seed's trace as it stood (R4): null with tapes off, or why it could not be read. */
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
  /** S6's: with the TypeScript clients, what makes each life's maker of `data` sources, and the `outputs` monitor, on `text-key`. */
  #lifeData: (() => MakeData) | null = null
  #outputMonitor: Outputs | null = null
  #outputs: Outputs | null = null
  /** R6's: `listen.ts`'s view maker, loaded with the TypeScript clients; server 0's `data` of the life's `orders` for a late listener; and the marks of its two views. */
  #listen: ((data: Data, which: 1 | 2) => number) | null = null
  #pinData: Data | null = null
  /** The line calls server 0 had made before the late first view, after it and after the second (null until each). */
  pins: { before: number, first: number | null, second: number | null } | null = null
  /** The largest kind 7 item a take of the last seed held, in bytes (S6's pick 20). */
  largest7 = 0
  #apps: ServerApp[] = []
  /** The world clients' `session.ms`, for M-lease (C9b), set with the clients. */
  #sessionMs = 0
  /** The process the runner runs now: its bytes are the world's `fill`. */
  #current: { fill: (into: Uint8Array) => void } | null = null
  /** The server whose step this is: the line's calls go to it. */
  #server: number | null = null
  #now = START_MS
  #tick = 0
  #inStep = false
  #healing = false
  /** Whether this seed rests: its heal goes on for `REST_TICKS` calm ticks at least. */
  #rests = false
  /** The server step running now, for the `turn` monitor. */
  #step: Step | null = null
  /** The seed's history, which the TypeScript clients' apps write. */
  #history = new History()
  /** What the heal waited on at its last calm tick: a subscription still behind the log. */
  #lag: string | null = null
  /** The seed's deriver record, in a configuration with a deriver and the TypeScript clients (R4b). */
  #derivation: Derivation | null = null
  /** The client's reach counts on the last seed's frames (C9a's pick 4), or null with the Rust clients. */
  clientReach: ClientReach | null = null
  /** R4c's: lives that crashed with a join out, this seed; the last green seed's reach counts. */
  #crashedJoins = 0
  reach: Reach | null = null
  /** CL5's count (C9c's pick 9): the most bytes any link's queue in `flow` held on the last seed. */
  peak = 0
  /** The pictures that waited for their link's room in `flow` on the last seed (client DESIGN 2.10, "A picture across steps", pick 9). */
  waited = 0
  /** The most bytes a picture's row held on the last seed's clients' frames, as `flow` counts them against its part cap (C9c's pick 9). */
  rowMost = 0
  readonly counts: Counts = { steps: 0, lines: 0, waits: 0, scripted: 0, tally: { writes: 0, done: 0, refused: 0 }, turns: 0, dueTurns: 0, takes: 0, handIns: 0, faults: 0, ownDone: 0, runEntries: 0, runAnswers: 0, calls: 0, runDone: 0, trips: 0, still: 0, stillCopies: 0, monitors: 0, porcupine: 0, items: 0, takeBytes: 0, kinds: new Array<number>(16).fill(0), fresh: [0, 0, 0, 0], lapse: { removed: 0, ended: 0, told: 0 }, lease: { lapsed: 0, stopped: 0, renewed: 0, answered: 0, conflicts: 0 }, stopped: 0, outputs: { captures: 0, compared: 0, told: 0 }, refused: new Array<number>(256).fill(0), hands: new Array<number>(HAND_FORMS + 1).fill(0) }
  /** Whether the Rust half's rule is switched off now. */
  #planted = false
  /** The recorder's side: each seed's tapes and journals, and their checks (tape.ts). */
  readonly tapes: Recorder
  /** R9's `call-replay` monitor: each method call of a `methods` seed replayed alone (calls.ts). */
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
    if (kind === KIND.take) {
      if (st.kind !== TURN) red(`turn: server ${st.at} took with no wake, in its ${st.kind === START ? 'start' : 'step'}`)
      // A take without kind 13 left nothing behind: no take after it (SHAPES 10.3, 10.7; since H4c).
      if (st.takes > 0 && !st.more) red(`turn: server ${st.at} took again after a take that ${st.lastTake === 0 ? 'gave nothing' : 'left nothing behind (no kind 13)'}`)
    } else if (kind === KIND.handIn) {
      st.handIns++
      this.counts.handIns++
      if (st.handIns > 1) red(`turn: server ${st.at} handed in twice in one step`)
      // Each write a run hands in waits for its kind 9 (S7a); only `methods` runs a call.
      const s = this.#servers[st.at] as Server
      let hands: ReturnType<typeof readEntries>['hands']
      try {
        hands = readEntries(input).hands
      } catch (e) {
        return red(`turn: server ${st.at}'s call 1 does not read: ${textOf(e)}`)
      }
      if (hands.length > 0 && this.#config !== 'methods') red(`turn: server ${st.at} handed in a run's hand-in on ${this.#config}, where no call is made`)
      for (const h of hands) {
        this.counts.runEntries++
        for (const n of h.numbers) {
          const k = `${h.link}:${h.ask}:${n}`
          if (s.hands.has(k)) red(`turn: server ${st.at} handed in write ${n} of the run of call ${h.ask} on link ${h.link} twice`)
          s.hands.add(k)
        }
      }
    } else if (kind === KIND.open && input[0] === 1) {
      const name = readText(new Reader(input, 1))
      if (!this.#binds(name)) red(`world: server ${st.at} opened ${name}, a name the world does not bind`)
    } else if (kind === KIND.sub && this.#config === 'text-key' && !this.#o.readers) {
      // S6's pick 19 (d), `hold.1`'s half: no life of `text-key` makes a local reader, so a call 3
      // is a `connect()` on `data` that subscribed.
      red(`outputs: server ${st.at} made a call 3 on text-key, where no life makes a local reader`)
    }
  }

  /** A take's bytes, read again strictly by the world's own reader: the `turn` and `open` monitors. */
  #took(out: Uint8Array): void {
    const st = this.#step as Step
    const s = this.#servers[st.at] as Server
    const n = out.length
    if (st.takes === 0) st.firstTake = n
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
        // A listened notice or a kind 8 item only where an app reads `data`, on `text-key` (2.8,
        // as built at S6, pick 19): elsewhere nothing listens, so notices hold flags, row and
        // version alone (5.4).
        if (((it.kind === NOTICES && it.listened === true) || it.kind === AGAIN) && this.#config !== 'text-key' && !(this.#config === 'still' && this.#o.still.listen !== 'none')) {
          throw new Error(`a ${it.kind === AGAIN ? 'kind 8 item' : 'listened notice'} on ${this.#config}, where nothing listens`)
        }
        if ((it.kind === NOTICES || it.kind === AGAIN) && it.group !== undefined) {
          st.noticed.add(it.group.id)
          // A run of one resource's notice items, as the main thread tells them: one commit (2.8, pick 8).
          if (st.lastRun !== it.group.id) st.runs++
          st.lastRun = it.group.id
        } else {
          st.lastRun = null
        }
        if (it.kind === NOTICES) this.largest7 = Math.max(this.largest7, it.size ?? 0)
        // Kind 2 only on `methods`, each a call to a method the life's table holds (S7a): a
        // client's, on a row or the root, or a server's own, on local link 0 with bit 31 (S7b).
        if (it.kind === CALL) {
          const methods = s.app?.methods ?? null
          if (methods === null) throw new Error(`a call of ${it.method} on ${this.#config}, where no life holds methods`)
          if (!methods.has(it.method as string)) throw new Error(`a call of ${it.method}, which the life's table does not hold`)
        }
        // On `methods` no own ask is answered `retry` (S7b): no writer of a server's code asks of
        // a partition while a call of its own runs there, so a `retry` is an ask that waited
        // behind its own writer's call, which a run's own stream prevents (`stream-numbers.15`, J4).
        if (it.kind === ANSWERS && it.run === 0 && this.#config === 'methods' && it.code === RETRY) {
          throw new Error(`own ask ${it.number} answered retry: it waited behind a call of its own writer`)
        }
        // Kind 9 with a number: a write a run of the life handed in (S7a); 0, an own ask's, is
        // node-asks' to hold.
        if (it.kind === ANSWERS && (it.run ?? 0) > 0) {
          const k = `${it.link}:${it.number}:${it.run}`
          if (!s.hands.delete(k)) throw new Error(`an answer to write ${it.run} of the run of call ${it.number} on link ${it.link}, which no hand-in of the life holds`)
          this.counts.runAnswers++
        }
      }
      this.counts.takeBytes += n
    } catch (e) {
      throw new Red(`tick ${this.#tick}`, `monitor: turn: server ${st.at}: ${textOf(e)}`)
    }
  }

  /** Whether the world binds a name. */
  #binds(name: string): boolean {
    return name === '#sessions' || CONFIG[this.#config].resources.includes(name) || (name === GROUPS && this.#derivation !== null)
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
    if (this.#o.clients === 'typescript') this.sim.healTicks(this.#config === 'methods' ? METHODS_HEAL_TICKS : HEAL_TICKS)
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
   * them the maker of a server life's client for its own asks (S5a), which the Rust clients' runs
   * do without.
   */
  async load(): Promise<void> {
    if (this.#o.clients !== 'typescript') return
    const endpoint = await import('./endpoint.ts')
    this.#endpointClass = endpoint.Endpoint
    // A server life's client renews its lease as the world's clients do (S5b's pick 11).
    this.#makeClient = (o) => new endpoint.WorldClient({ ...o, project: PROJECT })
    this.#sessionMs = endpoint.SESSION_MS
    // S6's pick 2: the backing, which loads `data`, only with the TypeScript clients.
    this.#lifeData = (await import('../server/backing.ts')).lifeData
    this.#outputMonitor = new (await import('./outputs.ts')).Outputs()
    this.#listen = (await import('./listen.ts')).listen
  }

  /** One seed: its line, or a Red. */
  async seed(config: ConfigName, seed: number): Promise<string> {
    this.#config = config
    this.#tick = 0
    this.#healing = false
    this.#rests = seed % REST_EVERY === 0 && config !== 'still' && config !== 'solo'
    this.#history = new History()
    this.#lag = null
    this.reach = null
    this.clientReach = null
    this.#derivation = this.#o.clients === 'typescript' && CONFIG[config].derivers.length > 0 ? new Derivation(() => this.#now) : null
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
      // A panic's text, but the place it was raised: the first line, `panicked at <file>:<line>:<col>:`.
      const trap = this.sim.panicText().replace(/^panicked at [^\n]*:\n/, '')
      let text = trap !== '' ? trap : e instanceof Red ? e.message : textOf(e)
      if (this.#healing) {
        for (const p of this.#endpoints) {
          const open = p.app.unsettled()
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

  /** A kept trace holds the seed's history beside its tapes (spec/RECORDER.md 2.10, as built at R7). */
  #withHistory(trace: SeedTrace | string | null): void {
    if (trace !== null && typeof trace !== 'string' && this.#o.clients === 'typescript') trace.history = this.#history.text()
  }

  async #seed(config: ConfigName, seed: bigint): Promise<string> {
    const cfg = CONFIG[config]
    this.sim.begin(config, seed)
    this.tapes.begin(this.sim, cfg.servers)
    this.#now = this.sim.now()
    this.#servers = Array.from({ length: cfg.servers }, (_, at): Server => ({ at, life: 0, fill: null, due: null, main: null, app: null, numbers: new Map(), opened: new Set(), hands: new Set(), lastTurn: -1, joinsOut: 0 }))
    this.#crashedJoins = 0
    if (this.#o.clients === 'typescript') this.sim.healTicks(config === 'methods' ? METHODS_HEAL_TICKS : HEAL_TICKS)
    this.#apps = []
    const E = this.#endpointClass
    this.#endpoints = []
    if (this.#o.clients === 'typescript') {
      if (E === null) throw new Error('world: the endpoints are not loaded')
      for (let c = 0; c < cfg.clients; c++) this.#endpoints.push(new E(this.sim, config, c, seed, this.#now, (p) => { this.#current = p }, this.#history, this.#o.still))
      // On `churn`, row `p3` taken away while client 0's hold of it is away (client DESIGN 2.21).
      if (config === 'churn') E.takeAway(this.#endpoints)
    }
    await this.#run()
    this.sim.heal()
    this.#healing = true
    await this.#run()
    while (!this.#settled()) {
      this.sim.heal()
      await this.#run()
    }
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
      // CL2 (client DESIGN 5.5; C9a): each attempt, a write's or a call's, encoded once over all its copies;
      // since C7 the lease's register and renews too, which no app made (client DESIGN 2.19 pick 10).
      const attempts = this.#history.writes.filter((x) => x.process === p.at && x.stream !== null).length + this.#history.calls.filter((x) => x.process === p.at && x.stream !== null).length + p.client.leaseWrites
      if (p.client.tally.encodes !== attempts) throw new Red(`tick ${this.#tick}`, `monitor: CL2: client ${p.at} encoded ${p.client.tally.encodes} times for ${attempts} attempts`)
      // CL3's lane calls and commit objects a run, and CL6, from the client's own counts (C9c's picks 2 and 3).
      const f = p.client.folds
      if (f.lanes !== f.runs) throw new Red(`tick ${this.#tick}`, `monitor: CL3: client ${p.at} made ${f.lanes} lane() calls for ${f.runs} runs`)
      if (f.made !== f.delivered) throw new Red(`tick ${this.#tick}`, `monitor: CL3: client ${p.at} made ${f.made} commit objects for ${f.delivered} runs handed to links`)
      if (f.heldTrips !== 0) throw new Red(`tick ${this.#tick}`, `monitor: CL6: client ${p.at} made ${f.heldTrips} trips for a get of a row it held`)
      this.counts.calls += p.app.callsEnded()
      this.counts.scripted += p.scripted?.sent ?? 0
    }
    // Every write told `done` is read for `finish`, which takes those `keepOf` keeps (all but on `churn`), and `base` has some, and so has each made from it.
    const done = this.counts.tally.done - done0
    if (seen !== done) throw new Red(`tick ${this.#tick}`, `monitor: world: ${done} writes told done and ${seen} read for finish`)
    // Where no client sent a remove, `keepOf` keeps every write, so each told `done` is handed (C9a's review).
    const removes = this.#history.writes.some((x) => x.value === undefined && x.stream !== null)
    if (!removes && handed !== done) throw new Red(`tick ${this.#tick}`, `monitor: world: ${done} writes told done and ${handed} handed to finish`)
    if (config !== 'solo' && this.#o.clients === 'typescript' && handed === 0) throw new Red(`tick ${this.#tick}`, 'monitor: world: no acked write was handed to finish')
    // And every server life's own write told `done`, the lives a crash ended too (S5a).
    for (const a of this.#apps) {
      this.counts.ownDone += a.acked(w, keep)
      this.counts.runDone += a.runDone()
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
      // C9a's pick 5: Porcupine over the seed's writes, each row a register with versions.
      const t1 = performance.now()
      const bad = porcupine(this.#history.writes, otherRows(this.#folds(config), this.#history.writes))
      this.counts.porcupine += performance.now() - t1
      if (bad !== null) throw new Red('at its end', `monitor: porcupine: ${bad}`)
    }
    // R9: each method call replayed alone, last of the monitors (spec/RECORDER.md 2.8).
    const trace = this.tapes.trace
    if (config === 'methods' && this.#makeClient !== null && trace !== null) {
      const red = await this.calls.seed(this.callFeed(worldTables), trace)
      if (red !== null) throw new Red('at its end', `monitor: call-replay: ${red}`)
    }
    const c = (k: number): number => this.sim.count(k)
    for (let k = 0; k < 4; k++) this.counts.fresh[k] = (this.counts.fresh[k] ?? 0) + c(7 + k)
    // HT3's pick 13: the seed's refusals by code and its hand-offs by form.
    for (let k = 1; k < 256; k++) this.counts.refused[k] = (this.counts.refused[k] ?? 0) + this.sim.refused(k)
    for (let k = 1; k <= HAND_FORMS; k++) this.counts.hands[k] = (this.counts.hands[k] ?? 0) + this.sim.hand(k)
    // CL5 (client DESIGN 5.5; 2.21, C9c's pick 9): no link's queue in `flow` held more than its
    // cap, on any life of any server; the count is `flow`'s own, given out through the module.
    this.peak = c(11)
    this.waited = c(12)
    const cap = this.sim.flowDial(config, 2)
    if (this.peak > cap) throw new Red('at its end', `monitor: CL5: a link's queue in flow held ${this.peak} bytes, past its cap of ${cap}`)
    return `${config} ${seed} ${events} ${this.sim.hash()} heal ${c(0)} crashes ${c(1)} cuts ${c(2)} lost ${c(3)} gains ${c(4)}`
  }

  /**
   * What R9's replay of a seed's calls needs (calls.ts): the life's client maker, and the world's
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
    return { sim: this.sim, makeClient: make, draws, tables }
  }

  /**
   * The client's monitors at the seed's end (client DESIGN 2.16): each group's committed log,
   * read after `finish`, the plain fold over it, and every monitor over the history and the
   * frames. A red names the tick of the line it read, or the seed's last.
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
      const trips = checkSeed({ folds, history: this.#history, watches: this.#endpoints.map((p) => p.watch), nameOf: nameOf(config), notReady, finals })
      // S5b's pick 13: `after-lapse` and `lapse-writer`, over `#sessions`' logs and every other group's.
      const sessions = [0, 1].map((g) => readLog('#sessions', resourceId(PROJECT, '#sessions'), g, this.sim.log('#sessions', g)))
      const stop = this.#endpoints[0]?.stop ?? null
      if (config === 'lapse' && stop === null) throw new Red(`tick ${this.#tick}`, 'monitor: lapse-writer: client 0 never stopped')
      const lapse = checkLapse(sessions, [...folds.values()].flatMap((f) => f.logs), this.#history, stop?.session ?? null)
      this.counts.lapse.removed += lapse.removed
      this.counts.lapse.ended += lapse.ended
      this.counts.lapse.told += lapse.told
      // C9b's pick 3: M-lease, over the same logs and each world client's lease writes.
      const lease = checkLease(sessions, this.#endpoints.map((p) => p.watch), stop?.session ?? null, this.#sessionMs)
      for (const k of Object.keys(lease) as (keyof LeaseCounts)[]) this.counts.lease[k] += lease[k]
      for (const p of this.#endpoints) this.counts.stopped += p.stopped
      this.counts.trips += trips.calls
      this.counts.still += trips.still
      this.counts.stillCopies += trips.copies
      this.clientReach = clientReach(this.#endpoints.map((p) => p.watch))
      // S6's pick 19 (c): each server's last capture of each resource holds its fold's rows.
      if (this.#outputs !== null) {
        const red = this.#outputs.end(folds, this.#servers.map((s) => s.life))
        if (red !== null) throw new Red(`tick ${this.#tick}`, red)
      }
      // R4b's pick 7: the D-monitors; R4c's pick 8, the reach counts.
      const d = this.#derivation
      if (d !== null) {
        const totals = folds.get('totals') as Fold
        d.check(folds.get('orders') as Fold, totals, this.#groupsLogs(), this.#running())
        const sum = (k: 'lives' | 'jumps'): number => this.#apps.reduce((n, a) => n + a.runners.reduce((m, r) => m + livesOf(r)[k], 0), 0)
        this.reach = { a: this.sim.count(5), d: Math.max(sum('lives') - 1, 0), f: this.#crashedJoins, g: sum('jumps'), i: d.stops === 0 ? this.sim.count(6) : 0, ...d.reach(totals) }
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
    // On `lapse`, not while client 0 is stopped: what the world filed for it waits for its stop's end.
    if (this.#endpoints.some((p) => p.stop !== null && this.#tick < p.stop.to)) return false
    // Nor while its stop is owed: a lease ask out past the world's calm holds the stop back (the
    // 1,000-seed reading, C9b: `lapse` seed 903, a register with no answer for 2 s).
    if (this.#endpoints.some((p) => p.stopOwed)) return false
    // `run-writes` (S7a): once the world has settled and no Node holds an ask open, a handler's
    // write of a live life not yet ended never will: a run hands each down at its step's end.
    if (this.sim.openAsks() === 0) {
      for (const s of this.#servers) {
        const row = s.app?.runWaiting() ?? null
        if (row !== null) throw new Red(`tick ${this.#tick}`, `monitor: run-writes: server ${s.at} life ${s.life}: a handler's write to ${row} never ended, and the world has settled`)
      }
    }
    if (!(this.#endpoints.every((p) => p.app.settled()) && this.#servers.every((s) => s.app?.settled() ?? true) && this.sim.openAsks() === 0)) return false
    this.#lag = null
    this.#lag = this.#history.timed(() => this.#lagging())
    if (this.#lag === null && this.#derivation !== null) this.#lag = this.#history.timed(() => this.#derivedBehind())
    return this.#lag === null
  }

  /** Whether a deriver of a server's life runs: made, and not stopped for good by `expired` (R4c's pick 6). */
  #running(): boolean {
    return this.#servers.some((s) => {
      const r = s.app?.deriving()?.runner
      return r !== undefined && livesOf(r).expired === 0
    })
  }

  /** `#groups`' two logs as server 0 holds them. */
  #groupsLogs(): Uint8Array[] {
    return [0, 1].map((g) => this.sim.log(GROUPS, g))
  }

  /** R4b's pick 6: what the deriver has still to do, in words, or null once each slot's restart point holds its last change record. */
  #derivedBehind(): string | null {
    const d = this.#derivation as Derivation
    const folds = this.#folds(this.#config)
    const runners = this.#servers.flatMap((s) => { const x = s.app?.deriving() ?? null; return x === null ? [] : [x] })
    try {
      return d.behind(folds.get('orders') as Fold, folds.get('totals') as Fold, this.#groupsLogs(), runners, this.#running())
    } catch (e) {
      if (e instanceof LogFault) throw new Red(`tick ${this.#tick}`, `monitor: log: ${e.message}`)
      throw e
    }
  }

  /**
   * Each resource's plain fold over its groups' logs as server 0 holds them now (client DESIGN
   * 2.16 pick 3); a log that does not read is red. Read only once the world has settled, when
   * every server is up, has opened every resource and holds each group at one index.
   */
  #folds(config: ConfigName): Map<string, Fold> {
    const folds = new Map<string, Fold>()
    try {
      for (const name of CONFIG[config].resources) {
        const id = resourceId(PROJECT, name)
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
    const v = { folds: this.#folds(this.#config), nameOf: nameOf(this.#config) }
    for (const p of this.#endpoints) {
      let lag: string | null
      try {
        lag = flowOf(v, p.watch)
      } catch (e) {
        if (e instanceof MonitorRed) throw new Red(`tick ${e.tick ?? this.#tick}`, e.message)
        throw e
      }
      if (lag !== null) return `client ${p.at}: ${lag}`
      if (p.app.notReady() !== null) continue
      for (const f of p.app.finals()) {
        const fold = v.folds.get(f.resource)
        const behind = fold === undefined ? null : behindOf(fold, f)
        if (behind !== null) return `client ${p.at}: ${behind}`
      }
    }
    return null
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
        p.app.writeInHeal = this.#healing && this.#config !== 'solo' && (!this.#endpoints.some((q) => q.app.hasDone()) || p.stopOwed)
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
      this.#derived()
    }
  }

  /** R4c's picks 5 and 6: D-lost and D-stop after each outside step. */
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

  /**
   * A server life's client, seen by the world (R4c's pick 7 and count f): each bare mark as it
   * goes, and each `#groups` join until it is answered.
   */
  #spied(c: Client, s: Server, d: Derivation): Client {
    const mark = c.mark.bind(c)
    c.mark = (at, stream, slot, number) => {
      const h = mark(at, stream, slot, number)
      if (!(h instanceof FeroError)) d.sent(s.at, stream.id, slot, number, `${s.life}/${stream.life}`)
      return h
    }
    const write = c.write.bind(c)
    // Every argument goes on: the lease's writes pass a `told` the spy must not drop (S5b2).
    c.write = (at, steps, type, value, opts, given, told) => {
      const h = write(at, steps, type, value, opts, given, told)
      // A join is a `j:` row (R4c's review, point 1): not the home row or the claim.
      const join = typeof steps[1] === 'string' && steps[1].startsWith('j:')
      if ((at as { name?: unknown }).name === GROUPS && join && typeof (h as { then?: unknown } | null)?.then === 'function') {
        s.joinsOut++
        const off = (): void => { s.joinsOut-- }
        ;(h as PromiseLike<unknown>).then(off, off)
      }
      return h
    }
    return c
  }

  /** R4c's pick 4: the world cuts a resource's log, and the deriver record takes its floors. */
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
    this.#step = { at, kind, takes: 0, firstTake: -1, lastTake: -1, more: false, handIns: 0, noticed: new Set(), runs: 0, lastRun: null }
    this.#current = { fill: (into) => { if (s.fill === null) throw new Error(`world: server ${at} draws before its life`); s.fill(into) } }
    try {
      if (kind === START) this.#start(s)
      const m = s.main as Main
      useMain(m)
      // R4b's pick 5: a turn that only fell due ticks the main thread and takes nothing.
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
      this.#checkServer(s)
      this.counts.outputs.told += m.told - told
      // Pick 8: the items of a run of one resource's notices are told as one commit, so a step
      // tells no more commits than its runs (a lean or passed-over run tells none).
      const st0 = this.#step as Step
      if (this.#outputs !== null && m.told - told > st0.runs) {
        throw new Red(`tick ${this.#tick}`, `monitor: outputs: server ${at} told ${m.told - told} commits in a step whose takes held ${st0.runs} runs of notice items: a take told in parts (2.8, pick 8)`)
      }
      if (this.#outputs !== null) this.#captured(s)
      if (this.#o.still.listen === 'late' && this.#config === 'still' && at === 0) this.#late(s)
      m.finish()
      const st = this.#step as Step
      if (woke) {
        if (st.firstTake === 0) throw new Red(`tick ${this.#tick}`, `monitor: turn: server ${at} woke to nothing: its turn's first take gave nothing`)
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
    s.hands = new Set()
    s.lastTurn = -1
    // Count f: the life before ended by a crash with a join out.
    if (s.joinsOut > 0) this.#crashedJoins++
    s.joinsOut = 0
    const d = this.#derivation
    const say = d === null ? {} : { say: (line: string) => { d.said(s.at, line) } }
    const make = this.#makeClient
    const client = make === null ? {} : { client: d === null ? make : (o: Parameters<MakeClient>[0]) => this.#spied(make(o), s, d) }
    const data = this.#lifeData === null ? {} : { data: this.#lifeData() }
    const main = new Main({ founding: { voters: cfg.servers }, print: () => { this.counts.faults++ }, ...say, ...client, ...data })
    s.main = main
    const deriving = d === null ? null : { d, derives: cfg.derivers.includes(s.at), pause: cfg.pause ?? null, cut: (name: string) => { this.#cut(name) }, ...(cfg.after === undefined ? {} : { after: cfg.after }) }
    s.app = new ServerApp(s.at, main, cfg.resources, cfg.servers === 1, this.#o.clients === 'typescript', s.life, this.#config === 'methods', deriving, cfg.points === true)
    this.#apps.push(s.app)
    const outputs = this.#outputs
    if (outputs !== null) s.app.opened = (name, h) => { outputs.open(s.at, s.life, name, h.data) }
    // R6's: on `still`, `--listen early` builds a listening view when the life opens `orders`; `late`, server 0's, keeps the handle's `data` for `#late`.
    if (this.#config === 'still' && this.#listen !== null) {
      const listen = this.#listen
      if (this.#o.still.listen === 'early') s.app.opened = (_name, h) => { listen(h.data, 1) }
      else if (this.#o.still.listen === 'late' && s.at === 0) s.app.opened = (_name, h) => { this.#pinData = h.data }
    }
    useMain(main)
    s.app.start()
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
      s.app?.readers(resourceId(PROJECT, CONFIG[this.#config].resources[0] as string))
    }
    try {
      m.turn()
    } catch (e) {
      if (e instanceof Red) throw e
      throw new Red(`tick ${this.#tick}`, `monitor: turn: server ${s.at}'s turn threw: ${textOf(e)}`)
    }
  }

  /**
   * S6's pick 19: the `outputs` monitor's captures at the step's end, inside it, of each resource
   * the life opened in the step and each whose kind 7 or kind 8 items its takes held.
   */
  #captured(s: Server): void {
    const outputs = this.#outputs as Outputs
    const ids = (this.#step as Step).noticed
    const told = new Set(CONFIG[this.#config].resources.filter((name) => ids.has(hex(resourceId(PROJECT, name)))))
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
   * `--listen late` (the recorder's page 5.4, as built at R6): server 0's first step after every set
   * of the seed has its answer builds the first view over `orders`' `data`, a listener's first
   * picture; its next step builds the second, a full pass. The marks are the line calls the server
   * had made before, between and after, for `pins.ts`.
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

  /** The `open` monitor: an app's fault is red, and each open resolved only after kind 10 named its number. */
  #checkServer(s: Server): void {
    const app = s.app
    if (app === null) return
    if (app.fault !== null) throw new Red(`tick ${this.#tick}`, app.fault)
    for (const name of app.resolved()) {
      const n = s.numbers.get(name)
      if (n === undefined) throw new Red(`tick ${this.#tick}`, `monitor: open: server ${s.at}: ${name} resolved with no call 8 for it: not a server's open`)
      if (!s.opened.has(n)) throw new Red(`tick ${this.#tick}`, `monitor: open: server ${s.at}: ${name} resolved before the world read kind 10 for resource ${n}`)
    }
    const fault = this.#derivation?.fault ?? null
    if (fault !== null) throw new Red(`tick ${this.#tick}`, fault)
  }
}

/** The seeds a run takes: the range, or its shard. */
const seedsOf = (o: Options): number[] => {
  const all: number[] = []
  for (let s = o.from; s <= o.to; s++) if (o.shard === null || (s - o.from) % o.shard.n === o.shard.i) all.push(s)
  return all
}

/** The `q` quantile of `xs`, the nearest rank: p99 of 200 is the 198th. */
const quantile = (xs: readonly number[], q: number): number => {
  if (xs.length === 0) return 0
  const sorted = [...xs].sort((a, b) => a - b)
  return sorted[Math.min(sorted.length - 1, Math.ceil(q * sorted.length) - 1)] as number
}

/** The drain measure of one configuration's run, on the error stream. */
const measure = (config: ConfigName, times: readonly number[], ms: number, c: Counts, before: Counts): void => {
  const n = times.length
  const per = (k: number): string => (n === 0 ? '0' : (k / n).toFixed(1))
  const t = c.tally
  process.stderr.write(
    `drain ${config}: ${n} seeds in ${ms.toFixed(0)} ms, ${per(ms)} ms a seed, p99 ${quantile(times, 0.99).toFixed(1)} ms, ` +
    `largest ${(n === 0 ? 0 : Math.max(...times)).toFixed(1)} ms (provisional); a seed: ` +
    `outside steps ${per(c.steps - before.steps)}, line calls ${per(c.lines - before.lines)}, macrotasks ${per(c.waits - before.waits)}, ` +
    `writes ${per(t.writes - before.tally.writes)} (done ${per(t.done - before.tally.done)}, refused ${per(t.refused - before.tally.refused)}), ` +
    `scripted frames ${per(c.scripted - before.scripted)}, take items ${per(c.items - before.items)} (${per(c.takeBytes - before.takeBytes)} bytes), ` +
    `turns ${per(c.turns - before.turns)}, takes ${per(c.takes - before.takes)}, hand-ins ${per(c.handIns - before.handIns)}, ` +
    `kind 9 items ${per((c.kinds[ANSWERS] ?? 0) - (before.kinds[ANSWERS] ?? 0))}, own writes done ${per(c.ownDone - before.ownDone)}, fault lines ${per(c.faults - before.faults)}, ` +
    (config === 'methods'
      ? `kind 2 items ${per((c.kinds[CALL] ?? 0) - (before.kinds[CALL] ?? 0))}, run entries ${per(c.runEntries - before.runEntries)}, run kind 9 items ${per(c.runAnswers - before.runAnswers)}, ` +
        `calls ended ${per(c.calls - before.calls)}, run writes done ${per(c.runDone - before.runDone)}, ` +
        `CL7: calls on the frames ${per(c.trips - before.trips)}, still ${per(c.still - before.still)}, their copies ${per(c.stillCopies - before.stillCopies)}, `
      : '') +
    `the client's monitors ${per(c.monitors - before.monitors)} ms, porcupine ${per(c.porcupine - before.porcupine)} ms\n`)
}

/** HT3's two lines (its pick 13): the refusals by code, those no answer carried left out, and the hand-offs by form, every form named. */
const threadLines = (config: ConfigName, c: Counts, before: Counts): string => {
  const refused = c.refused.map((n, k) => ({ k, n: n - (before.refused[k] ?? 0) })).filter((x) => x.n > 0)
  const hands = c.hands.map((n, k) => ({ k, n: n - (before.hands[k] ?? 0) })).slice(1)
  return `refused ${config}: ${refused.length === 0 ? 'none' : refused.map((x) => `${codeName(x.k) ?? x.k} ${x.n}`).join(', ')}\n` +
    `handoffs ${config}: ${hands.map((x) => `${x.k} ${x.n}`).join(', ')}\n`
}

/** R4c's pick 8: the rows 5.3 names, each with its own count beside (a) to (e). */
const REACH_ROWS: Readonly<Partial<Record<ConfigName, keyof Reach | null>>> = { crash: 'f', two: null, behind: 'i', cut: 'g', 'cut-one': 'h' }

/**
 * The client's reach counts of a run (its page's 5.5; C9a's pick 4), on the error stream; with
 * `--reach`, on `churn`, a count at 0 fails it, but (e), which waits on a link that holds back.
 * Gives whether it holds.
 */
const clientReached = (config: ConfigName, sum: ClientReach, judge: boolean): boolean => {
  process.stderr.write(`client reach ${config}: ${(Object.keys(sum) as (keyof ClientReach)[]).map((k) => `${k} ${sum[k]}`).join(', ')}\n`)
  if (!judge || config !== 'churn') return true
  const zero = (['a', 'b', 'c', 'd'] as const).filter((k) => sum[k] === 0)
  if (zero.length === 0) return true
  console.log(`FAIL client reach ${config}: ${zero.map((k) => `(${k})`).join(', ')} at 0`)
  return false
}

/** 5.3's counts of a run, on the error stream; with `--reach`, a count of its row at 0 fails it. Gives whether it holds. */
const reached = (config: ConfigName, sum: Reach, judge: boolean): boolean => {
  process.stderr.write(`reach ${config}: ${(Object.keys(sum) as (keyof Reach)[]).map((k) => `${k} ${sum[k]}`).join(', ')}\n`)
  if (!judge || !(config in REACH_ROWS)) return true
  const own = REACH_ROWS[config] ?? null
  const zero = (['a', 'b', 'c', 'd', 'e', ...(own === null ? [] : [own])] as (keyof Reach)[]).filter((k) => sum[k] === 0)
  if (zero.length === 0) return true
  console.log(`FAIL reach ${config}: ${zero.map((k) => `(${k})`).join(', ')} at 0`)
  return false
}

const snapshot = (c: Counts): Counts => ({ ...c, tally: { ...c.tally }, kinds: [...c.kinds], fresh: [...c.fresh], lapse: { ...c.lapse }, lease: { ...c.lease }, outputs: { ...c.outputs }, refused: [...c.refused], hands: [...c.hands] })

/** The command: gate 16's run, or a plant's. Gives the exit code. */
export const main = async (argv: readonly string[], env: Readonly<Record<string, string | undefined>>): Promise<number> => {
  let o: Options
  try {
    o = readArgs(argv, env)
  } catch (e) {
    if (!(e instanceof Usage)) throw e
    process.stderr.write(`world/run.ts: ${e.message}\n`)
    return 2
  }
  const wasm = modulePath()
  const r = new Runner(loadModule(wasm), o)
  await r.load()
  const seeds = seedsOf(o)
  const range = `${o.from}..${o.to}`
  if (o.plant !== null && o.off !== null) {
    const config = o.plant
    for (const seed of seeds) {
      r.plant(false)
      try {
        await r.seed(config, seed)
      } catch (e) {
        if (!(e instanceof Red)) throw e
        console.log(`FAIL plant ${o.off.id}: ${config} seed ${seed} is red with every rule on, ${e.tick}: ${e.message}`)
        process.stderr.write(keepTrace(o.keep, config, seed, e.message, e.trace))
        return 1
      }
      r.plant(true)
      try {
        const once = await r.seed(config, seed)
        // The same seed planted again must give the same line (`same-bytes`, TEST-02's check 1).
        const twice = await r.seed(config, seed)
        if (twice !== once) throw new Red('at its end', `monitor: same-bytes: the seed gave two lines: ${once} / ${twice}`)
      } catch (e) {
        if (!(e instanceof Red)) throw e
        r.plant(false)
        if (o.off.ts) process.stderr.write(`plant ${o.off.id}: its TypeScript marker was reached ${offHits()} times\n`)
        process.stderr.write(keepTrace(o.keep, config, seed, e.message, e.trace))
        console.log(`ok plant ${o.off.id}: red on ${config} seed ${seed}, ${e.message}`)
        return 0
      }
    }
    r.plant(false)
    if (o.off.ts) process.stderr.write(`plant ${o.off.id}: its TypeScript marker was reached ${offHits()} times\n`)
    console.log(`FAIL plant ${o.off.id}: no seed of ${seeds.length} red`)
    return 1
  }
  let code = 0
  // TEST-02's check 1: a second process, started at once (again.ts).
  const second = o.again ? new Second(argv, env, wasm) : null
  const firsts = new Map<string, First>()
  const oks: string[] = []
  for (const config of o.configs) {
    const before = snapshot(r.counts)
    const tapes = { ...r.tapes.counts }
    const calls = { ...r.calls.counts }
    const started = performance.now()
    const times: number[] = []
    const again = o.again ? new Again(config) : null
    let red = false, green = 0
    const sum: Reach | null = CONFIG[config].derivers.length > 0 && o.clients === 'typescript' ? { a: 0, b: 0, c: 0, d: 0, e: 0, f: 0, g: 0, h: 0, i: 0 } : null
    const clientSum: ClientReach | null = o.clients === 'typescript' ? { a: 0, b: 0, c: 0, d: 0, e: 0 } : null
    const peaks: number[] = []
    let rowMost = 0, largest7 = 0, waited = 0
    for (const run of o.again ? againOrder(seeds) : seeds.map((seed) => ({ seed, again: false, filler: false }))) {
      const seed = run.seed
      try {
        const t0 = performance.now()
        const line = await r.seed(config, seed)
        times.push(performance.now() - t0)
        // TEST-02's check 2: a seed run again, with another between, gives the same bytes.
        const same = again?.ran(run, line, r.tapes.trace) ?? null
        if (same !== null) throw new Red('at its end', same)
        if (run.again || run.filler) continue
        green++
        const got = r.reach
        if (sum !== null && got !== null) for (const k of Object.keys(sum) as (keyof Reach)[]) sum[k] += got[k]
        const cr = r.clientReach
        if (clientSum !== null && cr !== null) for (const k of Object.keys(clientSum) as (keyof ClientReach)[]) clientSum[k] += cr[k]
        peaks.push(r.peak)
        waited += r.waited
        rowMost = Math.max(rowMost, r.rowMost)
        largest7 = Math.max(largest7, r.largest7)
        console.log(line)
        if (o.digests) console.log(`trace ${config} ${seed} ${r.tapes.digest}`)
        firsts.set(`${config} ${seed}`, { line, digest: r.tapes.digest })
        if (o.keep !== null) writeTrace(o.keep, config, seed, line, r.tapes.trace)
      } catch (e) {
        if (!(e instanceof Red)) throw e
        const fail = `FAIL world ${config} seed ${seed} ${e.tick}: ${e.message}`
        console.log(fail)
        process.stderr.write(keepTrace(o.keep, config, seed, fail, e.trace))
        red = true
        code = 1
        break
      }
    }
    measure(config, times, performance.now() - started, r.counts, before)
    // CL5's count beside its cap (C9c's pick 9): the most any link's queue held, its seeds' most and median.
    process.stderr.write(`queue ${config}: peak ${Math.max(0, ...peaks)} bytes, median ${quantile(peaks, 0.5)}, cap ${r.sim.flowDial(config, 2)}; a picture's row up to ${rowMost} bytes, part cap ${r.sim.flowDial(config, 1)}; pictures that waited for room ${waited}\n`)
    // A picture across steps (client DESIGN 2.10, pick 9): `churn`'s cap holds a whole's second picture back, so its run counts one that waited.
    if (config === 'churn' && !red && green >= 200 && waited === 0) {
      console.log(`FAIL world churn: no picture waited for its link's room in ${green} seeds`)
      red = true
      code = 1
    }
    // CL7 cannot pass by reading nothing (C8's pick 4): a `methods` run counts a still call.
    if (config === 'methods' && o.clients === 'typescript' && !red && green > 0 && r.counts.still === before.still) {
      console.log(`FAIL world methods: CL7 counts no still call in ${green} seeds`)
      red = true
      code = 1
    }
    if (sum !== null && !red && !reached(config, sum, o.reach)) {
      red = true
      code = 1
    }
    if (clientSum !== null && !red && !clientReached(config, clientSum, o.reach)) {
      red = true
      code = 1
    }
    process.stderr.write(threadLines(config, r.counts, before))
    process.stderr.write(o.every === null ? `tape ${config}: off, tape-read and tape-calls do not run\n` : tapeLine(config, r.tapes.counts, tapes))
    if (config === 'methods' && o.every !== null && o.clients === 'typescript') process.stderr.write(callsLine(config, r.calls.counts, calls))
    if (o.clients === 'typescript') {
      const l = (k: keyof LapseCounts): number => r.counts.lapse[k] - before.lapse[k]
      process.stderr.write(`lapse ${config}: removed ${l('removed')}, ended ${l('ended')}, told lapsed ${l('told')}\n`)
      const m = (k: keyof LeaseCounts): number => r.counts.lease[k] - before.lease[k]
      process.stderr.write(`lease ${config}: lapsed ${m('lapsed')}, stopped ${m('stopped')}, renewed late ${m('renewed')}, answered late ${m('answered')}, renews told conflict ${m('conflicts')}\n`)
      // C9b's pick 5: the client's reach (f), a renew told `conflict`, fails `lapse` at 0 with `--reach`.
      if (config === 'lapse' && o.reach && !red && green > 0 && m('conflicts') === 0) {
        console.log(`FAIL lease ${config}: no renew told conflict in ${green} seeds`)
        red = true
        code = 1
      }
      // S5b's pick 13: with `--reach`, `lapse` fails when it removed no lease or ended no session.
      if (config === 'lapse' && o.reach && !red && green > 0 && (l('removed') === 0 || l('ended') === 0)) {
        console.log(`FAIL lapse ${config}: ${l('removed') === 0 ? 'no lease removed' : 'no session ended'} in ${green} seeds`)
        red = true
        code = 1
      }
    }
    // S6's pick 20: `outputs`' reach line; with `--reach`, states compared or kind 8 items at 0 fail it.
    if (config === 'text-key' && o.clients === 'typescript') {
      const u = (k: keyof Counts['outputs']): number => r.counts.outputs[k] - before.outputs[k]
      const again8 = (r.counts.kinds[AGAIN] ?? 0) - (before.kinds[AGAIN] ?? 0)
      process.stderr.write(`outputs ${config}: captures ${u('captures')}, states compared across servers ${u('compared')}, takes told ${u('told')}, kind 8 items ${again8}, the largest kind 7 item ${largest7} bytes\n`)
      if (o.reach && !red && green > 0 && (u('compared') === 0 || again8 === 0)) {
        console.log(`FAIL outputs ${config}: ${u('compared') === 0 ? 'no state compared across servers' : 'no kind 8 item'} in ${green} seeds`)
        red = true
        code = 1
      }
    }
    if (CONFIG[config].points === true && o.clients === 'typescript') {
      const f = (k: number): number => (r.counts.fresh[k] ?? 0) - (before.fresh[k] ?? 0)
      process.stderr.write(`fresh ${config}: asked ${f(0)}, reached ${f(1)}, not ${f(2)}, another life's ${f(3)}\n`)
      // The page's "reached on each" as a check (S5c's review): with `--reach`, a run that reached no point fails.
      if (o.reach && !red && green > 0 && f(1) === 0) {
        console.log(`FAIL fresh ${config}: no point reached in ${green} seeds`)
        red = true
        code = 1
      }
    }
    const ok = `ok world: ${config} seeds ${range}, ${green} green, ${o.clients} clients${o.readers ? ', readers' : ''}${o.again ? ', again' : ''}`
    // With `--again` the ok lines wait for the second process.
    if (!red && second === null) console.log(ok)
    else if (!red) oks.push(ok)
  }
  if (second !== null && code !== 0) second.kill()
  const parted = second !== null && code === 0 ? await second.parted(firsts) : null
  if (parted !== null) {
    // The seed again here, its trace kept, and a third process on it alone.
    const config = parted.config as ConfigName
    let here: SeedTrace | string | null = null
    try {
      await r.seed(config, parted.seed)
      here = r.tapes.trace
    } catch (e) {
      if (!(e instanceof Red)) throw e
      here = e.trace
    }
    const there = third(argv, env, wasm, config, parted.seed)
    const fail = `FAIL world ${config} seed ${parted.seed} at its end: ${partedText(parted, typeof here === 'string' ? null : here, there.trace)}`
    console.log(fail)
    process.stderr.write(keepTrace(o.keep, config, parted.seed, fail, here))
    process.stderr.write(`trace of the third process: ${there.at}\n`)
    return 1
  }
  for (const ok of oks) console.log(ok)
  return code
}

if (process.argv[1] !== undefined && path.resolve(process.argv[1]) === path.resolve(ROOT, 'world', 'run.ts')) {
  process.exitCode = await main(process.argv.slice(2), process.env)
}

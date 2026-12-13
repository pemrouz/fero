// The full-stack world's runner (server/DESIGN.md 2.1, as built at S4b): the WASM build of the
// simulator, stepped one outside step at a time from here. Each server's main thread is a
// stand-in until S5 (its opens at a life's start; at a turn, takes into 1 MiB until one gives
// 0, each read strictly); the clients are the product client, each on its step object with its
// app, or with `--clients rust` the Rust driver's scripted clients, whose seed lines must equal
// `sim-run full`'s.
//
//   node world/run.ts [--config base[,solo]] [--seeds a..b] [--shard i/n] [--clients typescript|rust] [--readers]
//       each seed's line, then `ok world: <config> seeds <a>..<b>, <n> green, <clients> clients`;
//       a red seed stops its configuration: `FAIL world <config> seed <s> tick <t>: <text>`.
//   RULE_OFF=<id>[:rust|:ts] node world/run.ts --plant <config> [--seeds a..b] [...]
//       each seed with every rule on, then with the rule off, to the first red: ends
//       `ok plant <id>: red on <config> seed <s>, <text>`, or `FAIL plant <id>: no seed of <n> red`.
//
// On its error stream it prints the drain measure: a configuration's time a seed (the loop
// alone, the module built and loaded), and a seed's outside steps, line calls, macrotasks
// waited and writes. Exit 0 green, 1 red, 2 a command it cannot run.
import { readFileSync } from 'node:fs'
import path from 'node:path'
import { install, seeded, uninstall } from '../client/src/world.ts'
import { offHits, switchAllOn, switchOff } from '../client/src/rule.ts'
import { Writer } from '../client/src/codec/num.ts'
import { putSub, LOG, WHOLE } from '../client/src/codec/flow.ts'
import { slotOfText } from '../client/src/codec/slot.ts'
import { installLine, line, uninstallLine } from '../server/line.ts'
import { lineOver } from './line.ts'
import { readItems } from './items.ts'
import type { Tally } from './app.ts'
import type { Endpoint } from './endpoint.ts'
import { CLIENT_TICK, CONFIG, CONFIGS, type ConfigName, DELIVER, END, PARTS, PROJECT, ROOT, START, START_MS, Sim, TURN, type WasmModule, loadModule } from './wasm.ts'

/** A take's room: 1 MiB, as the Rust driver's. */
const TAKE_ROOM = 1 << 20
/** An open's options: an empty object, as a value (SHAPES 4). */
const NO_OPTIONS = Uint8Array.of(8, 0)
/** The heal's calm ticks with the TypeScript clients: the resend span's top and S4a's 300. */
const HEAL_TICKS = 4300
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
  plant: ConfigName | null
  /** RULE_OFF, read: the id and which halves it switches off. */
  off: { id: string, rust: boolean, ts: boolean } | null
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
  const o: Options = { configs: [...CONFIGS], from: 1, to: 20, shard: null, clients: 'typescript', readers: false, plant: null, off: null }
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
      case '--readers':
        o.readers = true
        break
      case '--plant':
        o.plant = config(v)
        k++
        break
      default:
        throw new Usage(`no option ${a ?? ''}`)
    }
  }
  o.off = readOff(env['RULE_OFF'], ledgerIds())
  if (o.off !== null && o.plant === null) throw new Usage('RULE_OFF goes with --plant: a plant never runs as a green gate 16')
  if (o.plant !== null && o.off === null) throw new Usage('--plant needs RULE_OFF=<id>[:rust|:ts]')
  if (o.plant !== null) {
    o.configs = [o.plant]
    if (!seeds) { o.from = 1; o.to = PLANT_SEEDS }
  }
  return o
}

/** A resource's id (the kernel's `resource_id`): FNV-1a 64 of project, 0, name, then 0 and 1. */
export const resourceId = (project: string, name: string): Uint8Array => {
  const text = new TextEncoder().encode(project + '\0' + name + '\0')
  const id = new Uint8Array(16)
  for (let half = 0; half < 2; half++) {
    text[text.length - 1] = half
    let h = 0xcbf29ce484222325n
    for (const b of text) h = ((h ^ BigInt(b)) * 0x100000001b3n) & 0xffffffffffffffffn
    for (let k = 0; k < 8; k++) id[half * 8 + k] = Number((h >> BigInt(8 * k)) & 0xffn)
  }
  return id
}

/** A fault's text, whatever was thrown. */
const textOf = (e: unknown): string => (e instanceof Error ? `${e.name}: ${e.message}` : String(e))

/** One macrotask: the microtasks queued before it run first. */
const macrotask = (): Promise<void> => new Promise((ok) => { setImmediate(ok) })

/** A server's process: its life, its seeded bytes, and its readers' due tick. */
interface Server { at: number, life: number, fill: ((into: Uint8Array) => void) | null, due: number | null }

/** A seed's counts, for the drain measure. */
interface Counts {
  steps: number, lines: number, waits: number, scripted: number, tally: Tally
  /** The takes' strict read: items read, their bytes, and the items of each kind (an index is a kind). */
  items: number, takeBytes: number, kinds: number[]
}

/** A red seed: the tick it reached and the first red check's text. */
export class Red extends Error {
  readonly tick: string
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
  /** The process the runner runs now: its bytes are the world's `fill`. */
  #current: { fill: (into: Uint8Array) => void } | null = null
  /** The server whose step this is: the line's calls go to it. */
  #server: number | null = null
  #now = START_MS
  #tick = 0
  #inStep = false
  #healing = false
  readonly #buf = new Uint8Array(TAKE_ROOM)
  readonly counts: Counts = { steps: 0, lines: 0, waits: 0, scripted: 0, tally: { writes: 0, done: 0, refused: 0 }, items: 0, takeBytes: 0, kinds: new Array<number>(16).fill(0) }
  /** Whether the Rust half's rule is switched off now. */
  #planted = false

  constructor(module: WasmModule, o: Options) {
    this.sim = new Sim(module)
    this.#o = o
    this.#dials()
    install({
      now: () => this.#now,
      fill: (into) => {
        if (this.#current === null) throw new Error('world: seeded bytes drawn outside any process\'s step')
        this.#current.fill(into)
      },
      binds: (name) => name === '#sessions' || CONFIG[this.#config].resources.includes(name),
    })
    installLine(lineOver((kind, input, buf) => {
      if (this.#server === null) throw new Error('world: a line call outside a server\'s step')
      this.counts.lines++
      const n = this.sim.line(this.#server, kind, input)
      if (n < 0) throw new Error(`world: a line call to server ${this.#server}, which is down`)
      if (buf !== null) {
        const out = this.sim.output()
        if (out.length !== n || n > buf.length) throw new Error(`world: a line call gave ${n} and filled ${out.length} of ${buf.length}`)
        buf.set(out)
      }
      return n
    }))
  }

  /** Takes the world and the line away, so a test may make another runner in its process. */
  close(): void {
    uninstallLine()
    uninstall()
    switchAllOn()
  }

  /** The instance's dials: readers, the ring cap, the heal's calm ticks, the plant. */
  #dials(): void {
    this.sim.readers(this.#o.readers)
    if (this.#o.readers) this.sim.ringCap(1)
    if (this.#o.clients === 'typescript') this.sim.healTicks(HEAL_TICKS)
    this.sim.ruleOff(this.#planted && this.#o.off !== null ? this.#o.off.id : null)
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

  /** Loads the TypeScript clients' endpoint, which imports `data`, only when they run. */
  async load(): Promise<void> {
    if (this.#o.clients === 'typescript') this.#endpointClass = (await import('./endpoint.ts')).Endpoint
  }

  /** One seed: its line, or a Red. */
  async seed(config: ConfigName, seed: number): Promise<string> {
    this.#config = config
    this.#tick = 0
    this.#healing = false
    try {
      return await this.#seed(config, BigInt(seed))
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
      }
      const tick = e instanceof Red ? e.tick : `${this.#inStep ? 'after tick' : 'tick'} ${this.#tick}`
      // A trap leaves the instance spent; a red from here leaves the seed half run.
      this.sim.fresh()
      this.#dials()
      throw new Red(tick, text)
    } finally {
      this.#current = null
      this.#server = null
      this.#endpoints = []
    }
  }

  async #seed(config: ConfigName, seed: bigint): Promise<string> {
    const cfg = CONFIG[config]
    this.sim.begin(config, seed)
    this.#now = this.sim.now()
    this.#servers = Array.from({ length: cfg.servers }, (_, at) => ({ at, life: 0, fill: null, due: null }))
    const E = this.#endpointClass
    this.#endpoints = []
    if (this.#o.clients === 'typescript') {
      if (E === null) throw new Error('world: the endpoints are not loaded')
      for (let c = 0; c < cfg.clients; c++) this.#endpoints.push(new E(this.sim, config, c, seed, this.#now, (p) => { this.#current = p }))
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
    const w = new Writer(256)
    let handed = 0
    const done0 = this.counts.tally.done
    for (const p of this.#endpoints) {
      this.#check(p)
      if (p.idle()) throw new Red(`tick ${this.#tick}`, `monitor: world: client ${p.at} had ${p.delivers} deliveries and took no event`)
      if (p.pending()) throw new Red(`tick ${this.#tick}`, `monitor: world: client ${p.at} has an event the world filed and no step took`)
      handed += p.app.acked(w)
      p.app.tally(this.counts.tally)
      this.counts.scripted += p.scripted?.sent ?? 0
    }
    // Every write told `done` goes to `finish`, and `base` has some.
    const done = this.counts.tally.done - done0
    if (handed !== done) throw new Red(`tick ${this.#tick}`, `monitor: world: ${done} writes told done and ${handed} handed to finish`)
    if (config === 'base' && this.#o.clients === 'typescript' && handed === 0) throw new Red(`tick ${this.#tick}`, 'monitor: world: no acked write was handed to finish')
    this.sim.acked(w.copy())
    const events = this.sim.finish()
    const c = (k: number): number => this.sim.count(k)
    return `${config} ${seed} ${events} ${this.sim.hash()} heal ${c(0)} crashes ${c(1)} cuts ${c(2)} lost ${c(3)} gains ${c(4)}`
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
    return this.#endpoints.every((p) => p.app.settled()) && this.sim.openAsks() === 0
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
      if (s.kind === START || s.kind === TURN) {
        this.#serverStep(s.kind, s.at)
      } else if (s.kind === DELIVER || s.kind === CLIENT_TICK) {
        if (this.#o.clients === 'rust') {
          this.sim.standIn()
          continue
        }
        const p = this.#endpoints[s.at - CONFIG[this.#config].servers]
        if (p === undefined) throw new Error(`world: a step of endpoint ${s.at}, no client's`)
        this.#current = p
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
    }
  }

  /** A client's fault, or its app's, is red. */
  #check(p: Endpoint): void {
    const fault = p.fault ?? p.app.fault
    if (fault !== null) throw new Red(`tick ${this.#tick}`, fault)
  }

  /** A server's step: a life's start, or a turn. */
  #serverStep(kind: number, at: number): void {
    const s = this.#servers[at]
    if (s === undefined) throw new Error(`world: a step of endpoint ${at}, no server's`)
    this.#server = at
    this.#current = { fill: (into) => { if (s.fill === null) throw new Error(`world: server ${at} draws before its life`); s.fill(into) } }
    try {
      if (kind === START) this.#start(s)
      else this.#turn(s)
    } finally {
      this.#server = null
      this.#current = null
    }
  }

  /** A new life: its seed, the opens, and its readers' due tick. */
  #start(s: Server): void {
    s.life = this.sim.life(s.at)
    s.fill = seeded(this.sim.lifeSeed(s.at))
    for (const name of CONFIG[this.#config].resources) line().open(name, NO_OPTIONS)
    if (this.#o.clients === 'typescript') line().open('#sessions', NO_OPTIONS)
    if (this.#o.readers) {
      s.due = this.#tick + 20
      this.sim.readerDue(s.at, s.due)
    }
  }

  /** A turn: the readers when due, then takes into 1 MiB until one gives 0, each read strictly. */
  #turn(s: Server): void {
    if (s.due !== null && s.due <= this.#tick) {
      s.due = null
      this.sim.readerDue(s.at, null)
      this.#readers()
    }
    for (;;) {
      const n = line().take(this.#buf)
      try {
        for (const it of readItems(this.#buf, n)) {
          this.counts.items++
          this.counts.kinds[it.kind] = (this.counts.kinds[it.kind] ?? 0) + 1
        }
        this.counts.takeBytes += n
      } catch (e) {
        throw new Red(`tick ${this.#tick}`, `monitor: turn: server ${s.at}: ${textOf(e)}`)
      }
      if (n === 0) return
    }
  }

  /** A local reader on each group of the first resource, from 0 on its first partition's slot, in log mode. */
  #readers(): void {
    const id = resourceId(PROJECT, CONFIG[this.#config].resources[0] as string)
    for (let group = 0; group < 2; group++) {
      const slot = PARTS.map((p) => slotOfText(p)).find((x) => (x >= 2048 ? 1 : 0) === group)
      if (slot === undefined) continue
      const w = new Writer(64)
      putSub(w, { sub: group + 1, resource: id, selector: WHOLE, mode: LOG, group, cursor: [{ slot, at: { epoch: 0, seq: 0 } }], key: null })
      line().sub(w.copy())
    }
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
    `drain ${config}: ${n} seeds in ${ms.toFixed(0)} ms, ${per(ms)} ms a seed, p99 ${quantile(times, 0.99).toFixed(1)} ms (provisional); a seed: ` +
    `outside steps ${per(c.steps - before.steps)}, line calls ${per(c.lines - before.lines)}, macrotasks ${per(c.waits - before.waits)}, ` +
    `writes ${per(t.writes - before.tally.writes)} (done ${per(t.done - before.tally.done)}, refused ${per(t.refused - before.tally.refused)}), ` +
    `scripted frames ${per(c.scripted - before.scripted)}, take items ${per(c.items - before.items)} (${per(c.takeBytes - before.takeBytes)} bytes)\n`)
}

const snapshot = (c: Counts): Counts => ({ ...c, tally: { ...c.tally }, kinds: [...c.kinds] })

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
  const r = new Runner(loadModule(), o)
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
        return 1
      }
      r.plant(true)
      try {
        await r.seed(config, seed)
      } catch (e) {
        if (!(e instanceof Red)) throw e
        r.plant(false)
        if (o.off.ts) process.stderr.write(`plant ${o.off.id}: its TypeScript marker was reached ${offHits()} times\n`)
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
  for (const config of o.configs) {
    const before = snapshot(r.counts)
    const started = performance.now()
    const times: number[] = []
    let red = false
    for (const seed of seeds) {
      try {
        const t0 = performance.now()
        const line = await r.seed(config, seed)
        times.push(performance.now() - t0)
        console.log(line)
      } catch (e) {
        if (!(e instanceof Red)) throw e
        console.log(`FAIL world ${config} seed ${seed} ${e.tick}: ${e.message}`)
        red = true
        code = 1
        break
      }
    }
    measure(config, times, performance.now() - started, r.counts, before)
    if (!red) console.log(`ok world: ${config} seeds ${range}, ${times.length} green, ${o.clients} clients${o.readers ? ', readers' : ''}`)
  }
  return code
}

if (process.argv[1] !== undefined && path.resolve(process.argv[1]) === path.resolve(ROOT, 'world', 'run.ts')) {
  process.exitCode = await main(process.argv.slice(2), process.env)
}

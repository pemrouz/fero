// The WASM build of the simulator, as the full-stack world's runner drives it (server/DESIGN.md 2.1):
// the module, built by cargo as crates/wasm/full-compare.sh builds it unless FERO_WASM
// names one, and its exports as typed calls. The ABI is plain numbers and two buffers in the
// module's memory, one written here (`full_in`) and one read (`full_out_ptr`, `full_out_len`); a
// 64-bit number crosses as two 32-bit halves, low half first. The exports and their bytes are
// listed in crates/wasm/src/full.rs.
import { spawnSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

/** The repo's root. */
export const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')

/** The configurations. `lapse`, `text-key`, `reads`, `checked`, `judge`, `grouped`, `past` and `derive-rows` have no world of their own: each runs `base`'s, `reads` `disk`'s, and the last five `methods`' (`rustIndex`). */
export const CONFIGS = ['base', 'solo', 'derive', 'crash', 'two', 'methods', 'behind', 'cut', 'cut-one', 'churn', 'still', 'disk', 'lapse', 'text-key', 'grow', 'heal', 'wipe', 'short', 'quiet', 'directory', 'dirhost', 'pace', 'log', 'reads', 'checked', 'judge', 'grouped', 'past', 'derive-rows', 'shared-root', 'root-gone', 'far'] as const
export type ConfigName = typeof CONFIGS[number]

/** The module's worlds, by their index: crates/sim's `FullConfig::ALL` (test/dash.test.ts holds the two equal). */
export const MODULE_WORLDS: readonly ConfigName[] = ['base', 'solo', 'derive', 'crash', 'two', 'methods', 'behind', 'cut', 'cut-one', 'churn', 'still', 'disk', 'grow', 'heal', 'wipe', 'short', 'quiet', 'directory', 'dirhost', 'pace', 'log', 'shared-root', 'root-gone', 'far']

/** One seed in this many rests (server/DESIGN.md 2.5). */
const REST_EVERY = 4n

/**
 * Whether a seed rests: its heal goes on until the leases of sessions that died in the chaos have
 * ended, and client 0 stops once, as on `lapse`. Not on `solo`, whose one server makes no write of
 * its own and so holds no lease, nor on `still`, which has no chaos.
 */
export const rests = (config: ConfigName, seed: bigint): boolean => seed % REST_EVERY === 0n && config !== 'solo' && config !== 'still'

/**
 * What a deriver's server life does to fall behind (the deriver's page 5.1): stop its deriver,
 * write rows past `flow`'s ring and start it again, with the world's cut of the source's log
 * between.
 */
export type Pause = 'behind' | 'cut' | 'cut-one'

/**
 * What each configuration is (the world's `FullConfig`; server/DESIGN.md 2.1, 5.1). `methods`
 * (2.9) is `base`'s world with no scripted frames, where the TypeScript clients call the methods
 * each server life gives `totals`. `rows`: its derivers are given the source's rows. `ring` is its `flow` ring's cap in bytes, where its `world` has another.
 */
export const CONFIG: Record<ConfigName, { servers: number, clients: number, resources: readonly string[], scripted: boolean, derivers: readonly number[], pause?: Pause, after?: number, world?: ConfigName, points?: boolean, names?: number, rows?: boolean, ring?: number }> = {
  // `points` (server/DESIGN.md 2.13): each life asks fresh points.
  base: { servers: 3, clients: 2, resources: ['orders', 'totals'], scripted: true, derivers: [], points: true },
  solo: { servers: 1, clients: 1, resources: ['orders'], scripted: false, derivers: [] },
  // The deriver's page 5.1 and 6.4: `base` with a deriver on server 0, that with crashes three
  // times as likely, and that with a second deriver on server 1.
  derive: { servers: 3, clients: 2, resources: ['orders', 'totals'], scripted: true, derivers: [0] },
  crash: { servers: 3, clients: 2, resources: ['orders', 'totals'], scripted: true, derivers: [0], points: true },
  two: { servers: 3, clients: 2, resources: ['orders', 'totals'], scripted: true, derivers: [0, 1] },
  methods: { servers: 3, clients: 2, resources: ['orders', 'totals'], scripted: false, derivers: [] },
  // spec/RULES.md 6: `methods`' world, whose two resources each server life opens with a check (checked.ts).
  checked: { servers: 3, clients: 2, resources: ['orders', 'totals'], scripted: false, derivers: [], world: 'methods' },
  // spec/SURFACE.md 5.1: `methods`' world with no calls, whose clients also make judged writes (judge.ts).
  judge: { servers: 3, clients: 2, resources: ['orders', 'totals'], scripted: false, derivers: [], world: 'methods' },
  // spec/GROUPED.md 4: `judge`'s world, whose judged writes go to `rooms`, with methods on `halls`, both with rows in groups (rooms.ts).
  grouped: { servers: 3, clients: 2, resources: ['orders', 'rooms', 'halls'], scripted: false, derivers: [], world: 'methods' },
  // spec/PAST.md 3: `grouped`'s world, whose clients also ask pasts of it (past.ts).
  past: { servers: 3, clients: 2, resources: ['orders', 'rooms', 'halls'], scripted: false, derivers: [], world: 'methods', ring: 1 << 10 },
  // `derive` with server 0's pause (and a small ring, the Rust half's, which
  // the module gives: `Sim.flowDial`); `cut` with server 1's deriver too.
  behind: { servers: 3, clients: 2, resources: ['orders', 'totals'], scripted: true, derivers: [0], pause: 'behind', after: 16 },
  cut: { servers: 3, clients: 2, resources: ['orders', 'totals'], scripted: true, derivers: [0, 1], pause: 'cut', points: true },
  // `cut-one` and `behind` pause after 16 records, not 4.
  'cut-one': { servers: 3, clients: 2, resources: ['orders', 'totals'], scripted: true, derivers: [0], pause: 'cut-one', after: 16 },
  // The deriver's page 2.10: `judge`'s writes of every kind to `orders`, whose derivers are given
  // its rows, one of them stopping as on `behind`, and a ring that every start reads below.
  'derive-rows': { servers: 3, clients: 2, resources: ['orders', 'totals'], scripted: false, derivers: [0, 1], pause: 'behind', after: 16, world: 'methods', rows: true, ring: 1 << 10 },
  // The recorder's (RECORDER 5.4): three servers, one client, `orders` alone, no chaos; its
  // app makes the sets (`Still`, app.ts) and the runner leaves it out of the default list.
  still: { servers: 3, clients: 1, resources: ['orders'], scripted: false, derivers: [] },
  // The client's (its page's 5.1): `base`'s world, whose apps also remove rows and write
  // a row again before its last write's answer; the Rust half's own, with
  // `flow`'s part cap, frame budget and ring of its own (`Sim.flowDial`).
  churn: { servers: 3, clients: 2, resources: ['orders', 'totals'], scripted: true, derivers: [] },
  // `base`'s world (spec/SHELL.md 5.1), the Rust half's own, whose flushes take
  // E-01's times, drawn, and whose crashes are three times as likely.
  disk: { servers: 3, clients: 2, resources: ['orders', 'totals'], scripted: true, derivers: [], points: true },
  // The leases' (server/DESIGN.md 2.12): `base`'s world, the Rust half's own, in which client
  // 0 stops once, a write of its open, until its lease has lapsed (endpoint.ts, `STOP_MS`).
  lapse: { servers: 3, clients: 2, resources: ['orders', 'totals'], scripted: true, derivers: [], world: 'base' },
  // The backing's (server/DESIGN.md 2.8): `base`'s world, whose server lives, with the TypeScript
  // clients, build views over each resource's `data` (outputs.ts).
  'text-key': { servers: 3, clients: 2, resources: ['orders', 'totals'], scripted: true, derivers: [], world: 'base' },
  // spec/READS.md, "The world": `disk`'s world, for its crashes, whose apps also read fresh rows,
  // wait for one, and link and unlink rows of `totals` (reads.ts).
  reads: { servers: 3, clients: 2, resources: ['orders', 'totals'], scripted: true, derivers: [], world: 'disk' },
  // spec/HEAL.md 5.1: `base`'s world with no scripted frames, on machines that change. `servers` counts
  // machines; `names`, when fewer, the members they run under: `FullConfig::names()` in
  // crates/sim/src/full_machines.rs, which test/dash.test.ts holds it to.
  grow: { servers: 3, clients: 2, resources: ['orders', 'totals'], scripted: false, derivers: [] },
  heal: { servers: 4, clients: 2, resources: ['orders', 'totals'], scripted: false, derivers: [] },
  wipe: { servers: 4, clients: 2, resources: ['orders', 'totals'], scripted: false, derivers: [], names: 3 },
  // spec/HEAL.md 5.1: `churn`'s world with no scripted frames, whose machines' disks run short and
  // free again (crates/sim/src/full_disk.rs); its apps churn as `churn`'s do (`churns`).
  short: { servers: 3, clients: 2, resources: ['orders', 'totals'], scripted: false, derivers: [] },
  // spec/HEAL.md 5.1: `base`'s world, whose Nodes ping every 2 ms and so run quiet copies.
  quiet: { servers: 3, clients: 2, resources: ['orders', 'totals'], scripted: true, derivers: [], points: true },
  // spec/HEAL.md 5.1: `base`'s world with the world's directory host; on `dirhost` its machine is
  // killed for good. Each server life also opens `extra` and closes it (`directs`).
  directory: { servers: 3, clients: 2, resources: ['orders', 'totals'], scripted: true, derivers: [], points: true },
  dirhost: { servers: 3, clients: 2, resources: ['orders', 'totals'], scripted: true, derivers: [], points: true },
  // spec/SURFACE.md 5.1: `base`'s world whose client links hold back what their clients have not
  // read, with `flow`'s dials made small, a storm that cuts every client's links at one tick, and
  // clients that stop reading once (endpoint.ts, `Pause`; crates/sim/src/full_credit.rs).
  pace: { servers: 3, clients: 2, resources: ['orders', 'totals'], scripted: true, derivers: [], points: true },
  // spec/LOG.md, "The world": `base`'s world with `flow`'s ring at 1 KB, whose apps write as
  // `churn`'s do and open `changes()` readers (readers.ts); the world cuts `orders`' log once.
  log: { servers: 3, clients: 2, resources: ['orders', 'totals'], scripted: true, derivers: [], points: true },
  // spec/DISK.md 5.1: `base`'s world with no scripted frames, three servers of one computer on one
  // root, each table held by one of them at a time (`shares`), whose apps read as `reads`' do, and
  // read fresh inside a handler, `peek` (server-app.ts); on `root-gone`, which the Rust
  // driver alone runs, `data/` or one table's folder is deleted under them.
  'shared-root': { servers: 3, clients: 2, resources: ['orders', 'totals'], scripted: false, derivers: [], points: true },
  'root-gone': { servers: 3, clients: 2, resources: ['orders', 'totals'], scripted: false, derivers: [] },
  // spec/DISK.md 5.2: `base`'s world with no scripted frames, whose servers save their rows and
  // give them to a server far behind.
  far: { servers: 3, clients: 2, resources: ['orders', 'totals'], scripted: false, derivers: [], points: true },
}

/** Whether a configuration's servers share one root, so one of them holds each group and the others follow it. */
export const shares = (config: ConfigName): boolean => config === 'shared-root' || config === 'root-gone'

/** Whether a server's trace lacks what a restore read: another server's log on a root they share, or saved rows on `far`. */
export const partial = (config: ConfigName): boolean => shares(config) || config === 'far'

/** Whether a configuration runs the soft directory: a server life opens `EXTRA` too, and closes it at the tick the world drew. */
export const directs = (config: ConfigName): boolean => config === 'directory' || config === 'dirhost'

/** The resource each server life of a directory world opens beside its configuration's, which no client asks. */
export const EXTRA = 'extra'

/** Whether a configuration's apps churn: remove rows, write a row again before its last write is answered, and set one field. */
export const churns = (config: ConfigName): boolean => config === 'churn' || config === 'short'

/** Whether a configuration's apps write as `churn`'s do: on `log` too, with no link games of its own. */
export const writesChurn = (config: ConfigName): boolean => churns(config) || config === 'log'

/** Whether a configuration's clients also read rows fresh, wait for one, and link and unlink rows (reads.ts). */
export const readsFresh = (config: ConfigName): boolean => config === 'reads' || config === 'shared-root'

/** Whether a configuration runs `methods`' world and calls its methods: its calls are replayed one by one, and its still calls counted (CL7). */
export const runsMethods = (config: ConfigName): boolean => config === 'methods' || config === 'checked'

/** Whether a configuration has rooms, `rooms` and `halls`, and does what `grouped` does in them. */
export const inRooms = (config: ConfigName): boolean => config === 'grouped' || config === 'past'

/** Whether a configuration's clients call methods: of `totals`, or in rooms of `halls`. */
export const callsMethods = (config: ConfigName): boolean => runsMethods(config) || config === 'shared-root' || inRooms(config)

/** How many names a configuration's machines run under. */
export const namesOf = (config: ConfigName): number => CONFIG[config].names ?? CONFIG[config].servers

/** How many voters each group has: its machines' names, or the one server that holds it on a root they share. */
export const votersOf = (config: ConfigName): number => shares(config) ? 1 : namesOf(config)

/** The configurations later steps make green (spec/HEAL.md 5.1, spec/DISK.md 5.1): out of a bare run and the sweep until then. */
export const OWED: readonly ConfigName[] = ['heal', 'wipe', 'dirhost', 'root-gone']

/**
 * The configurations a bare run and the sweep take: all but `still`, whose seed is 10,000 sets
 * (RECORDER 5.4), `grow`, `short`, `quiet`, `directory`, `pace`, `log`, `reads`, `checked`, `judge`,
 * `grouped`, `past`, `derive-rows`, `shared-root` and `far`, until their 1,000 seeds are kept (spec/HEAL.md 5.1,
 * spec/SURFACE.md 5.1, spec/LOG.md, spec/READS.md, spec/RULES.md 6, spec/DISK.md 5.1, 5.2), and those `OWED`.
 */
export const SEEDED: readonly ConfigName[] = CONFIGS.filter((c) => !['still', 'grow', 'short', 'quiet', 'directory', 'pace', 'log', 'reads', 'checked', 'judge', 'grouped', 'past', 'derive-rows', 'shared-root', 'far'].includes(c) && !OWED.includes(c))

/** The Rust half's index of a configuration's world: its own, or that of the world it is made from. */
export const rustIndex = (config: ConfigName): number => MODULE_WORLDS.indexOf(CONFIG[config].world ?? config)

/** One group's cut of a log: its number, its cut index, each slot's last sequence up to it. */
export interface Cut { readonly group: number, readonly index: number, readonly at: ReadonlyMap<number, number> }

/**
 * How a server's groups sit on its kernel threads (spec/SHELL.md 2.15), by the module's number:
 * `one`, every group on one Node; `group`, a Node a group and the front; `shared2` to `shared4`,
 * that many Nodes the groups share and the front (spec/SHELL.md 2.15).
 */
export const THREADS = ['one', 'group', 'shared2', 'shared3', 'shared4'] as const
export type Threads = typeof THREADS[number]
/** The setting a run takes when none is given, the module's own. */
export const DEFAULT_THREADS: Threads = 'group'
/** The trap table's rows a server, one a kernel thread (crates/sim's `TRAP_THREADS`). */
export const TRAP_THREADS = 16
/** The forms of a hand-off between kernel threads (SHAPES 10.4, kind 23): 1 to this. */
export const HAND_FORMS = 28

/** The addresses machines run under, by name (crates/sim's `ADDRESSES`). */
export const ADDRESSES = ['s0', 's1', 's2', 's3'] as const

/** The partitions a resource's rows are on, by name: the Rust driver's six. */
export const PARTS = ['p0', 'p1', 'p2', 'p3', 'p4', 'p5'] as const

/** The project every Node serves. */
export const PROJECT = 'shop'

/** World time at tick 0, in milliseconds since 1970 (server/DESIGN.md 2.2). */
export const START_MS = 1_700_000_000_000

/** An outside step's kinds (`full_step`). */
export const END = 0, START = 1, TURN = 2, DELIVER = 3, CLIENT_TICK = 4

/** A compiled module. */
export interface WasmModule { readonly compiled: unique symbol }

/**
 * The WebAssembly calls used here. Node has them, but the libraries this tree's type check loads
 * (es2023 and Node's types) do not name them.
 */
interface Wasm {
  Module: new (bytes: Uint8Array) => WasmModule
  Instance: new (module: WasmModule) => { exports: unknown }
}
const WA = (globalThis as unknown as { WebAssembly: Wasm }).WebAssembly

/** The exports, as the module gives them. */
interface Exports {
  memory: { readonly buffer: ArrayBuffer }
  full_in(len: number): number
  full_out_ptr(): number
  full_out_len(): number
  full_begin(config: number, lo: number, hi: number): void
  full_step(): number
  full_stand_in(): void
  full_life(server: number): number
  full_life_seed_lo(server: number): number
  full_life_seed_hi(server: number): number
  full_now_lo(): number
  full_now_hi(): number
  full_line(server: number, kind: number, len: number): number
  full_next(client: number): number
  full_dial(client: number, link: number, len: number): void
  full_send(client: number, link: number, len: number): void
  full_close(client: number, link: number): void
  full_heal(): void
  full_settled(): number
  full_open_asks(): number
  full_finish(): number
  full_voters(): number
  full_directory(): number
  full_gone(server: number): number
  full_answered(server: number, resource: number): number
  full_extra(server: number): number
  full_wake_owed(server: number): number
  full_hash_lo(): number
  full_hash_hi(): number
  full_count(which: number): number
  full_tape(server: number, life: number, thread: number): number
  full_ids(server: number, life: number): number
  full_id(len: number): number
  full_tapes(): number
  rule_off(len: number): void
  full_readers(on: number): void
  full_ring_cap(cap: number): void
  full_flow_dial(config: number, which: number): number
  full_heal_ticks(n: number): void
  full_reader_due(server: number, tick: number): void
  full_due(server: number, tick: number): void
  full_woke(server: number): number
  full_acked(len: number): void
  full_journal(server: number): number
  full_trace(server: number, lives: number, every: number, threads: number, len: number): number
  full_threads(threads: number): void
  full_life_threads(server: number, life: number): number
  full_refused(code: number): number
  full_hand(form: number): number
  full_every(n: number): void
  full_log(len: number, group: number): number
  full_replay(config: number, lo: number, hi: number, server: number, every: number, ringCap: number, threads: number, first: number, lives: number, len: number): number
  full_replay_at(): number
  full_replay_sent(config: number, lo: number, hi: number, server: number, every: number, ringCap: number, threads: number, life: number, thread: number, len: number): number
  full_replay_views(config: number, lo: number, hi: number, server: number, every: number, ringCap: number, threads: number, life: number, len: number): number
  full_rot(config: number, server: number): void
  full_cut(len: number): number
  full_committed(len: number, group: number, from: number): number
  panic_ptr(): number
  panic_len(): number
}

/**
 * The module's path: FERO_WASM when set, else the release build under CARGO_TARGET_DIR (or the
 * repo's target/), made or brought up to date by cargo first.
 */
export const modulePath = (): string => {
  const given = process.env['FERO_WASM']
  if (given !== undefined && given !== '') return given
  const target = process.env['CARGO_TARGET_DIR'] ?? path.join(ROOT, 'target')
  const args = ['build', '-q', '--release', '--manifest-path', path.join(ROOT, 'Cargo.toml'), '--target-dir', target, '-p', 'wasm', '--target', 'wasm32-unknown-unknown']
  const r = spawnSync('cargo', args, { stdio: ['ignore', 'inherit', 'inherit'] })
  if (r.status !== 0) throw new Error('world: the WASM build failed (cargo build -p wasm --target wasm32-unknown-unknown)')
  return path.join(target, 'wasm32-unknown-unknown', 'release', 'fero_sim.wasm')
}

/** The module, compiled once a process. */
export const loadModule = (file: string = modulePath()): WasmModule => new WA.Module(readFileSync(file))

const lo = (s: bigint): number => Number(s & 0xffffffffn)
const hi = (s: bigint): number => Number((s >> 32n) & 0xffffffffn)
const u64 = (l: number, h: number): bigint => (BigInt(h >>> 0) << 32n) | BigInt(l >>> 0)

/**
 * What a seed's Node was made with, as the instance's dials stood at its start (spec/RECORDER.md
 * 2.7): a trace's `run.txt`, so a replay can make each life's Node again. `rot` is the fault seed's
 * dial, and the replay does not need it: the journal holds the bad batch.
 */
export interface RunInfo {
  config: ConfigName, seed: bigint, every: number | null, ringCap: number | null, ruleOff: string | null, rot: number | null
  /** How the seed's servers' groups sat on their kernel threads. */
  threads: Threads
}

/** Where a replay was when it trapped: the life, its kernel thread, the input, the event and its kind. */
export interface ReplayAt { life: number, thread: number, input: number, event: number, kind: number }

/**
 * One instance of the module, its exports as typed calls. A trap leaves it spent: the caller makes
 * a new one (`fresh`). It remembers each dial it sets, for a trace's `run.txt`.
 */
export class Sim {
  readonly module: WasmModule
  x: Exports
  #run: RunInfo = Sim.#defaults()
  /** The ring cap the runner dialled (readers' 1), or none: it outranks the config's own. */
  #ring: number | null = null

  constructor(module: WasmModule) {
    this.module = module
    this.x = Sim.#instance(module)
  }

  static #defaults(): RunInfo { return { config: 'base', seed: 0n, every: 1, ringCap: null, ruleOff: null, rot: null, threads: DEFAULT_THREADS } }

  static #instance(module: WasmModule): Exports {
    return new WA.Instance(module).exports as unknown as Exports
  }

  /** A new instance, after a trap: its dials are the module's own again. */
  fresh(): void {
    this.x = Sim.#instance(this.module)
    this.#run = Sim.#defaults()
    this.#ring = null
  }

  /** The seed begun last, with the dials as they stood then. */
  run(): RunInfo { return { ...this.#run } }

  /** Puts `bytes` in the input buffer; gives their length. */
  input(bytes: Uint8Array): number {
    // `full_in` may grow the memory, which detaches a view made before it.
    const at = this.x.full_in(bytes.length)
    new Uint8Array(this.x.memory.buffer, at, bytes.length).set(bytes)
    return bytes.length
  }

  /** The output buffer's bytes, as a view valid until the next call. */
  output(): Uint8Array { return new Uint8Array(this.x.memory.buffer, this.x.full_out_ptr(), this.x.full_out_len()) }

  /** The text of the panic that trapped the module, without its first line, which says where it was raised; '' when none did. */
  panicText(): string {
    return new TextDecoder().decode(new Uint8Array(this.x.memory.buffer, this.x.panic_ptr(), this.x.panic_len())).replace(/^panicked at [^\n]*:\n/, '')
  }

  begin(config: ConfigName, seed: bigint): void {
    const own = CONFIG[config].ring ?? this.flowDial(config, 0)
    this.x.full_ring_cap(this.#ring ?? own)
    this.x.full_begin(rustIndex(config), lo(seed), hi(seed))
    this.#run.config = config
    this.#run.seed = seed
    // The cap each Node of the seed is made with: the dial's, else the configuration's own, as the
    // module gives it (8 KB on `behind` and `cut-one`, 1 KB on `cut` and `churn`), else flow's, which is
    // none here. A trace's run.txt then holds it; a replay makes each Node with its configuration's
    // dials and a ring cap run.txt names.
    this.#run.ringCap = this.#ring ?? (own === this.flowDial('base', 0) ? null : own)
  }
  /** The next outside step: its kind and its endpoint. */
  step(): { kind: number, at: number } {
    const s = this.x.full_step()
    return { kind: s & 0xff, at: s >>> 8 }
  }
  standIn(): void { this.x.full_stand_in() }
  life(server: number): number { return this.x.full_life(server) }
  lifeSeed(server: number): bigint { return u64(this.x.full_life_seed_lo(server), this.x.full_life_seed_hi(server)) }
  /** World time, in milliseconds since 1970: below 2^53, so a number holds it exactly. */
  now(): number { return Number(u64(this.x.full_now_lo(), this.x.full_now_hi())) }
  /** One line call, its tape kind and body; -1 when the server is down. */
  line(server: number, kind: number, body: Uint8Array): number { return this.x.full_line(server, kind, this.input(body)) }
  /** The client's next event (a kind byte, its link as a u32, then a frame), copied; null for none. */
  next(client: number): Uint8Array | null {
    const n = this.x.full_next(client)
    return n === 0 ? null : this.output().slice()
  }
  dial(client: number, link: number, address: string): void { this.x.full_dial(client, link, this.input(new TextEncoder().encode(address))) }
  send(client: number, link: number, frame: Uint8Array): void { this.x.full_send(client, link, this.input(frame)) }
  close(client: number, link: number): void { this.x.full_close(client, link) }
  heal(): void { this.x.full_heal() }
  settled(): boolean { return this.x.full_settled() === 1 }
  /** The asks Node has taken and not yet answered. */
  openAsks(): number { return this.x.full_open_asks() >>> 0 }
  finish(): number { return this.x.full_finish() >>> 0 }
  /** `voters` (2), a seed's last check (spec/HEAL.md 5.1): its red text, or null. */
  voters(): string | null { return this.x.full_voters() === 0 ? null : new TextDecoder().decode(this.output()) }
  /** `directory`'s (3), read at the calm: null when green, else its red. */
  directory(): string | null { return this.x.full_directory() === 0 ? null : new TextDecoder().decode(this.output()) }
  /** Whether a machine is killed for good. */
  gone(server: number): boolean { return this.x.full_gone(server) === 1 }
  /** Whether a server's open of the resource at place `k` of its configuration's list is answered, on a root it shares (spec/DISK.md 5.1), or of `EXTRA`, past its end, in a directory world (spec/HEAL.md 5.1); elsewhere each is. */
  answered(server: number, k: number): boolean { return this.x.full_answered(server, k) === 1 }
  /** In a directory world, the tick at which this life of a server closes `extra`; null elsewhere. */
  extra(server: number): number | null { return this.x.full_extra(server) >>> 0 || null }
  /** Whether a wake of a server's main thread is owed. */
  wakeOwed(server: number): boolean { return this.x.full_wake_owed(server) === 1 }
  hash(): string { return (this.x.full_hash_hi() >>> 0).toString(16).padStart(8, '0') + (this.x.full_hash_lo() >>> 0).toString(16).padStart(8, '0') }
  /** 0 the heal's calm ticks, 1 crashes, 2 cuts, 3 messages lost, 4 leader gains; the rest as crates/wasm/src/full.rs lists them, 13 the steps the seed's Nodes took. */
  count(which: number): number { return this.x.full_count(which) >>> 0 }
  /** One of `flow`'s dials as the Rust half's configuration sets it, in bytes: 0 the ring cap, 1 the part cap, 2 the link queue cap, which follows `threads` (the setting of the seeds to come), 3 the frame budget. */
  flowDial(config: ConfigName, which: 0 | 1 | 2 | 3): number { return this.x.full_flow_dial(rustIndex(config), which) >>> 0 }
  ruleOff(id: string | null): void {
    this.x.rule_off(id === null ? 0 : this.input(new TextEncoder().encode(id)))
    this.#run.ruleOff = id
  }
  readers(on: boolean): void { this.x.full_readers(on ? 1 : 0) }
  ringCap(cap: number): void {
    this.x.full_ring_cap(cap)
    this.#ring = cap
    this.#run.ringCap = cap
  }
  healTicks(n: number): void { this.x.full_heal_ticks(n) }
  /** A life's readers: the tick they fall due, or null once made. */
  readerDue(server: number, tick: number | null): void { this.x.full_reader_due(server, tick === null ? 0xffffffff : tick) }
  /** The tick a server's main thread asks to step at, or none (the deriver's page 5.1). */
  due(server: number, tick: number | null): void { this.x.full_due(server, tick === null ? 0xffffffff : tick) }
  /** Whether Node woke the server's main thread for the turn just given, or it only fell due. */
  woke(server: number): boolean { return this.x.full_woke(server) === 1 }
  acked(bytes: Uint8Array): void { this.x.full_acked(this.input(bytes)) }
  // The tapes' (spec/RECORDER.md 5.1).
  /** The trap table's address: `TRAP_THREADS` rows a server, each four u64, read after a trap with no call. */
  tapes(): number { return this.x.full_tapes() >>> 0 }
  /** How a server's groups sit on its kernel threads (spec/SHELL.md 2.15), in the seeds begun after. */
  threads(t: Threads): void {
    this.x.full_threads(THREADS.indexOf(t))
    this.#run.threads = t
  }
  /** How many kernel threads a server's life made. */
  lifeThreads(server: number, life: number): number { return this.x.full_life_threads(server, life) >>> 0 }
  /** The answers a client link or a kind 9 item carried with refusal code `code` in the last seed. */
  refused(code: number): number { return this.x.full_refused(code) >>> 0 }
  /** The hand-offs of form `form` a Node stepped in the last seed. */
  hand(form: number): number { return this.x.full_hand(form) >>> 0 }
  /** The tape of a life's kernel thread since its last read, copied. */
  tape(server: number, life: number, thread: number): Uint8Array {
    const n = this.x.full_tape(server, life, thread)
    return n === 0 ? new Uint8Array(0) : this.output().slice()
  }
  /** The id files a server's life made its front with, as text (SHAPES 6.1's `ids` field). */
  ids(server: number, life: number): string {
    this.x.full_ids(server, life)
    return new TextDecoder().decode(this.output())
  }
  /**
   * The id the world's store holds for `name`, which every copy of it opens with (spec/HEAL.md
   * 2.3); null before one is created.
   */
  id(name: string): Uint8Array | null {
    const n = this.x.full_id(this.input(new TextEncoder().encode(name))) >>> 0
    return n === 0 ? null : this.output().slice()
  }
  /** A server's stand-in journal whole (SHAPES 6.3, 6.6), copied. */
  journal(server: number): Uint8Array {
    this.x.full_journal(server)
    return this.output().slice()
  }
  /**
   * `tape-read` on one server's trace of a run under `threads`, in `layout`'s form (`lives`
   * lives): its digest, rows and pointers, or the red text.
   */
  trace(server: number, lives: number, every: number, threads: Threads, bytes: Uint8Array): { digest: bigint, rows: number, pointers: number } | string {
    const n = this.x.full_trace(server, lives, every, THREADS.indexOf(threads), this.input(bytes))
    const out = this.output()
    if (n !== 0) return new TextDecoder().decode(out)
    const v = new DataView(out.buffer, out.byteOffset, 24)
    return { digest: v.getBigUint64(0, true), rows: Number(v.getBigUint64(8, true)), pointers: Number(v.getBigUint64(16, true)) }
  }
  /** The tapes' digest spacing for the seeds begun after; null for tapes that record nothing. */
  every(n: number | null): void {
    this.x.full_every(n ?? 0)
    this.#run.every = n
  }
  /**
   * One group's committed log at a seed's end, copied: server 0's batches from index 1 to its
   * copy's applied index, one after another (client DESIGN 5.1). Read after `finish`.
   */
  // The replay's (spec/RECORDER.md 2.7).
  /**
   * Replays one server's tapes, the first of life `first`, in `full_trace`'s layout: the inputs
   * replayed, or the text of the first difference. A fault in Node traps: read `replayAt` then.
   */
  replay(run: RunInfo, server: number, first: number, lives: number, bytes: Uint8Array): number | string {
    const n = this.x.full_replay(rustIndex(run.config), lo(run.seed), hi(run.seed), server, run.every ?? 1, run.ringCap ?? 0, THREADS.indexOf(run.threads), first, lives, this.input(bytes))
    const out = this.output()
    if (n !== 0) return new TextDecoder().decode(out)
    return Number(new DataView(out.buffer, out.byteOffset, 8).getBigUint64(0, true))
  }
  /**
   * The viewer's (spec/RECORDER.md 2.10): the tape of one kernel thread of a life replayed, `bytes` that
   * tape alone then the server's journal in `full_trace`'s layout, and its sent view, copied: for
   * each input the frames Node handed out and the batches it proposed; or the text of the first
   * difference. A fault in Node traps: read `replayAt` then.
   */
  replaySent(run: RunInfo, server: number, life: number, thread: number, bytes: Uint8Array): Uint8Array | string {
    const n = this.x.full_replay_sent(rustIndex(run.config), lo(run.seed), hi(run.seed), server, run.every ?? 1, run.ringCap ?? 0, THREADS.indexOf(run.threads), life, thread, this.input(bytes))
    const out = this.output()
    return n !== 0 ? new TextDecoder().decode(out) : out.slice()
  }
  /**
   * One life replayed (spec/SHELL.md 2.15), each of its `count` kernel threads once, `bytes`
   * their tapes then the server's journal in `full_trace`'s layout: each thread's sent view, in
   * thread order, and the life's line view (spec/RECORDER.md 2.8), copied; or the text of the first
   * difference. The line view of several threads is the line's hub run again over the front's
   * records, each part the thread's own replay's. A fault in Node traps: read `replayAt` then.
   */
  replayViews(run: RunInfo, server: number, life: number, count: number, bytes: Uint8Array): { sent: Uint8Array[], lines: Uint8Array } | string {
    const n = this.x.full_replay_views(rustIndex(run.config), lo(run.seed), hi(run.seed), server, run.every ?? 1, run.ringCap ?? 0, THREADS.indexOf(run.threads), life, this.input(bytes))
    if (n !== 0) return new TextDecoder().decode(this.output())
    const out = this.output().slice()
    const v = new DataView(out.buffer)
    const sent: Uint8Array[] = []
    let at = 0
    for (let k = 0; k < count; k++) {
      const len = v.getUint32(at, true)
      sent.push(out.subarray(at + 4, at + 4 + len))
      at += 4 + len
    }
    return { sent, lines: out.subarray(at) }
  }
  /** The address of a replay's four words: read after a trap with no call (`replayAt`). */
  replayCell(): number { return this.x.full_replay_at() >>> 0 }
  /** Where the replay was when it trapped, from the cell's address taken before. */
  replayAt(cell: number): ReplayAt {
    const v = new BigUint64Array(this.x.memory.buffer, cell, 4)
    return { life: lo(v[0] as bigint), thread: hi(v[0] as bigint), input: Number(v[1]), event: Number(v[2]), kind: Number(v[3]) }
  }
  /** The fault seed's dial in the world of `config`: one batch gone bad on `server`'s disk a seed, or none. */
  rot(config: ConfigName, server: number | null): void {
    this.x.full_rot(rustIndex(config), server ?? 0xffffffff)
    this.#run.rot = server
  }

  log(name: string, group: number): Uint8Array {
    const n = this.x.full_log(this.input(new TextEncoder().encode(name)), group) >>> 0
    const out = this.output()
    if (out.length !== n) throw new Error(`world: full_log gave ${n} and filled ${out.length}`)
    return out.slice()
  }

  /** The world cuts each group's log of resource `name` as a reader below the ring sees it. */
  cut(name: string): Cut[] {
    const n = this.x.full_cut(this.input(new TextEncoder().encode(name))) >>> 0
    const out = this.output()
    if (out.length !== n) throw new Error(`world: full_cut gave ${n} and filled ${out.length}`)
    const dv = new DataView(out.buffer, out.byteOffset, out.byteLength)
    const cuts: Cut[] = []
    for (let at = 0; at < n;) {
      const group = dv.getUint16(at, true)
      const index = Number(dv.getBigUint64(at + 2, true))
      const count = dv.getUint32(at + 10, true)
      at += 14
      const slots = new Map<number, number>()
      for (let k = 0; k < count; k++, at += 10) slots.set(dv.getUint16(at, true), Number(dv.getBigUint64(at + 2, true)))
      cuts.push({ group, index, at: slots })
    }
    return cuts
  }

  /**
   * One group's committed batches from index `from`, as the copy with the highest commit index on
   * its disk holds them, copied, with that commit index.
   */
  committed(name: string, group: number, from: number): { commit: number, batches: Uint8Array } {
    const n = this.x.full_committed(this.input(new TextEncoder().encode(name)), group, from) >>> 0
    const out = this.output()
    if (out.length !== n || n < 8) throw new Error(`world: full_committed gave ${n} and filled ${out.length}`)
    const commit = Number(new DataView(out.buffer, out.byteOffset, 8).getBigUint64(0, true))
    return { commit, batches: out.slice(8) }
  }
}

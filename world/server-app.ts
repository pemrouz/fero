// The app code a world server runs, one a life (server/DESIGN.md 2.10): at its start, each
// resource of its configuration by the product's open, `fero(name, { server: true })`, with
// `listen: false` on a world of one server (TEST-01's world); once, a name the world does not
// bind, which must be refused `unbound`; and with the TypeScript clients `#sessions` by the main
// thread's own open. With the readers' dial, at their due turn, a local
// reader of each group of the first resource, from 0 on that group's first partition's slot, in
// log mode; each throws at its first batch, so the turn's fault boundary is met on seeds (J9).
//
// 2.10's "The seeded scenario", on `base` with the TypeScript clients: once its open
// of `totals` resolves, the life writes its own row `["srv<n>"]` twice, `life × 100 + 1` then `+
// 2`, on that handle; then it opens `totals` again, and when that handle comes writes
// `["srv<n>x"]` on it and closes it at once, in the same step. The two must end `done`, the
// third `closed`, outcome `refused` (J7); a write that ends otherwise is red at once, and one
// not ended is red at the end. The `done` ones go to `finish`.
//
// On `checked` each life opens both resources with the world's check too (checked.ts).
//
// 2.9's "The `methods` configuration": on `methods` and `shared-root` each life opens `totals` with twelve methods. Four
// are called on a row, each a step that acts alone there (spec/STEPS.md): `stamp(v)` sets it to v and
// returns its path; `twice(v)` sets it to v, awaits that, sets it to v + 1 and returns its path;
// `boom(v)` sets a row that is not there to v, hears `conflict` where it is there, sets it to v and
// throws, which keeps nothing; `add(v)` reads the row, sets it to 2,000 and (what it read + v) mod
// 1,000, reads it again, and returns its path, both values, the time and an id. With v 1,000 or more
// it first reads the row `READS` times, more than fit between two steps of the main thread, so that
// others write there meanwhile and it runs again; each of its reads must give what the first did. No
// other write of a step is told anything but done.
//
// Eight are called on the root, p the partition v mod 6 names and q the first of the six not in p's
// group: `spread(v)` writes v to q with no await and returns `{ at, ended }`, `at` p's path and
// `ended` made true once that write ends; `fan(v)` writes v to q so, then returns `await
// data[p].stamp(v)`; `chain(v)` returns `await data.relay(v)`, and `relay(v)` `await
// data[p].stamp(v)`. And two that read (spec/METHODS.md, "The tests"): `look(v)` sets p, then q, to
// v, awaiting each and then a `get()` of the row it wrote; then waits up to 100 ms for p to hold
// another value; and returns p's path, whether it did, the time and an id. `bump(v)` adds v to each
// of the two, by `set(fn)`, then touches it with a ttl of a day, which no seed reaches, in the same
// way, and returns p's path; what it writes is 2,000 or more, which no ask of the world's holds. And
// `race(v)` calls `data[p].add(v + 1000)` and `data.pound(v)`, which sets p to v three times, one
// after another, as a writer of its own; it awaits both and returns what the first gave.
//
// `run-writes` watches each write a root call's handler makes: it ends `done` or `unknown` while the
// life lives, unless it was refused at issue, and the heal waits for those of the live lives; the
// `done` ones go to `finish`. `run-reads`: each such `get()` gives the row at or past the version its
// write was told. `step-writes`: a step's ends done with no version, or is let go with its step.
//
// On `grouped` (spec/GROUPED.md 4) each life opens `rooms` and `halls` with their rows in groups,
// `halls` with methods, and holds a link on the whole of `rooms` (rooms.ts).
//
// The deriver's (server/derive/DESIGN.md 5.1), in a configuration with a deriver and
// the TypeScript clients: each life, once its opens of `orders` resolve, writes its own rows there,
// `r<n>.<life>` set to the life, `x<n>.<life>` set to 1, then `r<n>.<life>` removed, each to end
// `done`; a deriving server's life calls `derive(orders, totals, fn)` once both opens resolve.
//
// Its pick 3, in `behind`, `cut` and `cut-one`: each life of server 0, once its `fn`
// has run 4 records, stops its deriver and writes 64 rows of `orders` one at a time, `b<n>.<life>.<k>`
// set to `k`, each to end `done` (or, `lapsed`, at a lapse of the life's session); then in the
// two cut rows has the world cut `orders`' log, and calls `derive()` again at once.
//
// The fresh points (server/DESIGN.md 2.13), in `base`, `crash` and `cut` with the TypeScript clients: a
// life asks a fresh point of each resource once its open resolves, and again a gap after the last
// one ended, until three are reached or eight asked. Each must end while the life lives.
//
// In a directory world (spec/HEAL.md 5.1), each life also opens `extra`, which no client asks,
// and closes its handle at the tick the world drew, so its Node withdraws it there.
//
// On `shared-root` (spec/DISK.md 2.5) each life gives `totals` one root method more, `peek(v)`, which
// gives p's row and version read with `get({ fresh: true })`, or null; the client holds what it gives
// to `fresh-read`.
//
// The runner may give `opened` (2.8): called with each first open's handle once it
// resolves, so on `text-key` the life builds its views over the handle's `data` (outputs.ts). A
// throw there is the life's fault.
import { fero, type ServerOpened } from '../server/open.ts'
import { type Main } from '../server/main.ts'
import type { Ctx } from '../client/src/types.ts'
import { FeroError } from '../client/src/error.ts'
import { type Ack, type Handle } from '../client/src/handle.ts'
import { Writer } from '../client/src/codec/num.ts'
import { putSub, LOG, WHOLE } from '../client/src/codec/flow.ts'
import { slotOfText } from '../client/src/codec/slot.ts'
import { putText } from '../client/src/codec/text.ts'
import { putSteps } from '../client/src/codec/change.ts'
import { putPosition, readVersionText } from '../client/src/codec/version.ts'
import { atOrPast } from '../client/src/positions.ts'
import { EXTRA, PARTS } from './wasm.ts'
import { GROUPED } from './log.ts'
import { HALLS, HALL_METHODS, Mirror, ROOMS, given } from './rooms.ts'
import { derive } from '../server/derive/index.ts'
import type { Keep } from './app.ts'
import { byCheck, worldCheck } from './checked.ts'
import { type Given } from '../server/derive/derive.ts'
import { type Around } from '../server/derive/rows.ts'
import type { Runner } from '../server/types.ts'
import { type Derivation, NAME, SOURCE, TARGET } from './derive.ts'
import { type Pause } from './wasm.ts'
import { mono } from '../client/src/world.ts'

/** A life's fresh points of each resource: reached ones it wants, the most it asks, and the gap after one ends. */
export const POINTS = 3
const POINTS_ASKED = 8
const POINT_GAP_MS = 25

/** The records `fn` runs in a life before its pause, and the rows the pause writes. */
export const PAUSE_AFTER = 4
export const PAUSE_ROWS = 64

/** What a life's deriver does in the world: whether it derives, its pause, and the world's cut it asks for. */
export interface Deriving {
  readonly d: Derivation
  readonly derives: boolean
  readonly pause: Pause | null
  readonly cut: (name: string) => void
  /** The records `fn` runs in a life before its pause, if not `PAUSE_AFTER`. */
  readonly after?: number
}

/** The resource a server life writes its own rows to: no client reads it whole. */
export const OWN = 'totals'

/** One own write of the scenario: its resource and row, what it must end as, and what it came to. */
interface OwnWrite {
  readonly resource: string
  readonly row: string
  /** A remove, or a write a remove follows: `finish` has no row to read for it. */
  readonly remove: boolean
  readonly kind: 'write' | 'remove'
  readonly want: 'done' | 'closed'
  answer: { done: true, version: string } | { done: false, code: string, outcome: string } | null
}

/** A name no configuration binds: its open must be refused `unbound` (world.1, J10). */
export const UNBOUND = 'nowhere'

/** The methods each life gives `totals` on `methods`, and on `shared-root`. */
export const METHODS = ['stamp', 'twice', 'boom', 'add', 'spread', 'chain', 'relay', 'fan', 'look', 'bump', 'race', 'pound'] as const
/** Those called on a row, each a step; the others are called on the root. */
export const ON_ROW: ReadonlySet<string> = new Set(['stamp', 'twice', 'boom', 'add'])
/** The method each life gives `totals` on `shared-root` beside those: a handler's fresh read of a row (spec/DISK.md 2.5). */
export const PEEK = 'peek'

/** How long `look` waits for another value. */
const LOOK_MS = 100

/** What a table's `write` is given in place of a value for `touch({ ttl: DAY_MS })`. */
const TOUCH = Symbol('touch')
const DAY_MS = 86_400_000

/** A lens as a handler writes, reads and calls through it. */
export interface At {
  set(v: unknown, o?: { readonly if: { readonly absent: true } }): Handle<Ack>
  touch(o: { readonly ttl: number }): Handle<Ack>
  get(o: Waits & { version: true }): PromiseLike<{ readonly value: unknown, readonly version: string | undefined }>
  get(): PromiseLike<unknown>
  relay(v: unknown): PromiseLike<unknown>
  pound(v: unknown): PromiseLike<unknown>
  stamp(v: unknown): PromiseLike<unknown>
  add(v: unknown): PromiseLike<unknown>
}

/** An `add`'s reads where it is long: a step has 64 rounds between two steps of the main thread (server/handler/steps.ts). */
const READS = 130

/** What a read waits for, and how long. */
export interface Waits { readonly fresh?: true, readonly when?: (v: unknown) => boolean, readonly timeout?: number }

/** The writes a `set(fn)` sends before it gives up `conflict` (API 3.7). */
const SETFN_TRIES = 8

/** Sends one write of a table's: a value, or `TOUCH`. */
export const sendWrite = (at: At, v: unknown): Handle<Ack> => (v === TOUCH ? at.touch({ ttl: DAY_MS }) : at.set(v))

/** A row's group, by the world's layout: split at slot 2,048. */
const groupOfRow = (row: string): number => (slotOfText(row) >= 2048 ? 1 : 0)

/** The first of the six partitions not in `row`'s group. */
const otherOf = (row: string): string => PARTS.find((p) => groupOfRow(p) !== groupOfRow(row)) as string

/** The row a lens's path names: its text's second step. */
const rowOfLens = (at: unknown): string => String(at).split('.')[1] as string

/** A row a method wrote and the version it was told: its caller's next read of it is at or past that. */
export type Wrote = readonly [row: string, version: string]
const wroteAt = (at: At, ack: Ack): Wrote => [rowOfLens(at), ack.version as string]

/** Watches one write a handler makes: a root call's, or a step's. */
type Writes = (at: At, v: unknown) => Handle<Ack>

/**
 * The handlers of `totals` on `methods`: each write a root call's makes through `write`, a step's
 * through `inStep`, and each read of a row one was told `ack` of through `read`. A life's table
 * watches them for `run-writes`, `step-writes` and `run-reads`; the replay of a call (world/calls.ts)
 * makes a table of its own for each call it replays, so a handler runs alone.
 */
export const methodTable = (write: Writes, inStep: Writes, read: (at: At, ack: Ack, o?: Waits) => Promise<void>): Record<(typeof METHODS)[number] | typeof PEEK, (v: number, ctx: Ctx) => unknown> => {
  /** The two rows a root call's `v` names: its own, and one of the other group. */
  const both = (v: number, ctx: Ctx): [At, At] => {
    const p = PARTS[v % PARTS.length] as string, data = ctx.data as Record<string, At>
    return [data[p] as At, data[otherOf(p)] as At]
  }
  return {
    stamp: (v, ctx) => {
      inStep(ctx.at as unknown as At, v)
      return String(ctx.at)
    },
    twice: async (v, ctx) => {
      await inStep(ctx.at as unknown as At, v)
      inStep(ctx.at as unknown as At, v + 1)
      return String(ctx.at)
    },
    boom: async (v, ctx) => {
      const at = ctx.at as unknown as At
      await at.set(v, { if: { absent: true } }).then(() => {}, (e: unknown) => { if ((e as FeroError).code !== 'conflict') throw e })
      inStep(at, v)
      throw new Error('boom')
    },
    add: async (v, ctx) => {
      const at = ctx.at as unknown as At
      const was = await at.get() ?? 0
      for (let k = 0; v >= 1000 && k < READS; k++) if (await at.get() !== was && was !== 0) throw new Error('its row changed as it ran')
      inStep(at, 2000 + ((was as number) + v) % 1000)
      return { at: String(at), was, now: await at.get(), time: ctx.now(), id: ctx.id() }
    },
    spread: (v, ctx) => {
      const [at, far] = both(v, ctx)
      const w = write(far, v)
      const out = { at: String(at), ended: false }
      const mark = (): void => { out.ended = true }
      w.then(mark, mark)
      return out
    },
    chain: async (v, ctx) => await (ctx.data as unknown as At).relay(v),
    relay: async (v, ctx) => await both(v, ctx)[0].stamp(v),
    fan: async (v, ctx) => {
      const [at, far] = both(v, ctx)
      write(far, v)
      return await at.stamp(v)
    },
    look: async (v, ctx) => {
      const [at, far] = both(v, ctx)
      const told = await write(at, v)
      await read(at, told)
      const there = await write(far, v)
      await read(far, there)
      const moved = await read(at, told, { when: (is) => is !== v, timeout: LOOK_MS }).then(() => true, () => false)
      return { at: String(at), moved, now: ctx.now(), id: ctx.id(), wrote: [wroteAt(at, told), wroteAt(far, there)] }
    },
    bump: async (v, ctx) => {
      const rows = both(v, ctx)
      const add = (is: unknown): number => 2000 + ((typeof is === 'number' ? is : 0) + v) % 1000
      const wrote = []
      for (const row of rows) {
        await write(row, add)
        const told = await write(row, TOUCH)
        await read(row, told)
        wrote.push(wroteAt(row, told))
      }
      return { at: String(rows[0]), wrote }
    },
    race: async (v, ctx) => {
      const h = both(v, ctx)[0].add(v + 1000)
      await (ctx.data as unknown as At).pound(v)
      return await h
    },
    pound: async (v, ctx) => { for (let k = 0; k < 3; k++) await write(both(v, ctx)[0], v) },
    peek: async (v, ctx) => await both(v, ctx)[0].get({ fresh: true, version: true }) ?? null,
  }
}

/** One write a root call's handler made: its row, whether it was refused at issue, and what it came to. */
interface RunWrite {
  readonly row: string
  readonly atIssue: boolean
  answer: { done: true, version: string } | { done: false, code: string } | null
}

export class ServerApp {
  readonly at: number
  readonly #main: Main
  readonly #resources: readonly string[]
  readonly #solo: boolean
  readonly #sessions: boolean
  /** The opens made, by name: whether each resolved. */
  readonly #opens = new Map<string, boolean>()
  /** Names resolved since the runner last read them, for the `open` monitor. */
  #fresh: string[] = []
  /** Whether the unbound open was refused as it must be. */
  #unbound: 'waiting' | 'refused' = 'waiting'
  /** The first fault: an open refused, or resolved where it must not be. */
  fault: string | null = null
  /** Batches the life's readers took, and the throws they made. */
  batches = 0
  throws = 0
  /** The life's number, and whether it runs its own writes. */
  readonly #life: number
  readonly #own: boolean
  readonly #writes: OwnWrite[] = []
  /** The life's method table's names, where clients call methods; null elsewhere. */
  readonly methods: ReadonlySet<string> | null
  readonly #runWrites: RunWrite[] = []
  /** The reads `run-reads` held. */
  runReads = 0
  /** The seed's deriver record, in a configuration with a deriver; whether this server derives; its runner. */
  readonly #derivation: Derivation | null
  readonly #derives: boolean
  readonly #handles = new Map<string, ServerOpened>()
  #runner: Runner | null = null
  /** Every runner of the life, the one a pause stopped too. */
  readonly runners: Runner[] = []
  /** The life's pause, or null; whether it has begun; the world's cut. */
  readonly #pause: Pause | null
  readonly #after: number
  #paused = false
  readonly #cut: ((name: string) => void) | null
  /** Whether the life asks fresh points; how many it asked and how many were reached, of each resource; how many are open or waiting their gap. */
  readonly #points: boolean
  /** On `short`, whose disks run short: an own write may end `disk-full` (spec/HEAL.md 5.1). */
  readonly #short: boolean
  /** In a directory world, the time at which the life closes its handle of `extra`; null elsewhere; and whether a wake of its main thread is owed. */
  readonly #extra: number | null
  readonly #owed: () => boolean
  /** Whether its resources have the world's check (checked.ts). */
  readonly #checks: boolean
  readonly #asked = new Map<string, number>()
  readonly #reached = new Map<string, number>()
  #pointsOpen = 0
  /** The fresh points this life saw end, reached and not. */
  pointsReached = 0
  pointsNot = 0
  /** On `grouped`, the life's link on the whole of `rooms`. */
  mirror: Mirror | null = null
  /** What the runner does with each first open's handle once it resolves, or null. */
  opened: ((name: string, h: ServerOpened) => void) | null = null
  /**
   * Whether this server's open of a resource is answered: on a shared root another may hold it, and where this one cannot follow, an open or an own write of it
   * waits here meanwhile (spec/DISK.md 2.10); in a directory world each that could say what `extra` holds may have closed it, and an open of it waits (spec/HEAL.md 5.1).
   */
  answered: (name: string) => boolean = () => true

  constructor(at: number, main: Main, resources: readonly string[], solo: boolean, sessions: boolean, life = 1, methods: readonly string[] = [], deriving: Deriving | null = null, points = false, short = false, extra: number | null = null, owed: () => boolean = () => false, checks = false) {
    this.at = at
    this.#main = main
    this.#resources = resources
    this.#solo = solo
    this.#sessions = sessions
    this.#life = life
    this.#own = sessions && !solo && resources.includes(OWN)
    this.#derivation = sessions ? deriving?.d ?? null : null
    this.#derives = this.#derivation !== null && deriving?.derives === true
    this.#pause = this.#derives && at === 0 ? deriving?.pause ?? null : null
    this.#cut = deriving?.cut ?? null
    this.#after = deriving?.after ?? PAUSE_AFTER
    this.methods = methods.length === 0 ? null : new Set(methods)
    this.#points = points && sessions
    this.#short = short
    this.#extra = extra
    this.#owed = owed
    this.#checks = checks
  }

  /**
   * A fresh point of `name`; when it ends, the next one gap later, by a ticker,
   * until three are reached or eight asked. A point asked at the open often finds no leader known
   * yet and ends at once; the later ones fall while a copy back from a crash still catches up.
   */
  #point(name: string): void {
    const n = (this.#asked.get(name) ?? 0) + 1
    this.#asked.set(name, n)
    this.#pointsOpen++
    let p: Promise<boolean>
    try {
      p = this.#main.point(name)
    } catch (e) {
      this.#pointsOpen--
      this.fault ??= `monitor: fresh: server ${this.at} life ${this.#life}: a fresh point of ${name} threw: ${e instanceof Error ? e.message : String(e)}`
      return
    }
    void p.then((reached) => {
      if (reached) this.pointsReached++
      else this.pointsNot++
      const got = (this.#reached.get(name) ?? 0) + (reached ? 1 : 0)
      this.#reached.set(name, got)
      if (got >= POINTS || n >= POINTS_ASKED) {
        this.#pointsOpen--
        return
      }
      // The point stays counted open until the next is asked, so the heal waits for the chain.
      const at = mono() + POINT_GAP_MS
      const off = this.#main.ticker({
        tick: (now) => {
          if (now < at) return false
          off()
          this.#pointsOpen--
          this.#point(name)
          return true
        },
        due: () => at,
      })
    })
  }

  /** A fresh point of the life not ended, or null. */
  pointsWaiting(): string | null {
    return this.#pointsOpen > 0 ? `${this.#pointsOpen} fresh point${this.#pointsOpen === 1 ? '' : 's'} never ended` : null
  }

  /** `totals`' methods, each called on the root or on a row (`call-path.1`), each write watched. */
  #table(): Record<string, unknown> {
    const all = methodTable((at, v) => this.#runWrite(at, v), (at, v) => this.#stepWrite(at, v), (at, ack, o) => this.#runRead(at, ack, o))
    return Object.fromEntries(Object.entries(all).filter(([k]) => this.methods?.has(k)).map(([k, run]) => [k, ON_ROW.has(k) ? { at: 'row', run } : run]))
  }

  /** One write of a step, watched by `step-writes`: nothing refuses the world's, and none is told a version. */
  #stepWrite(at: At, v: unknown): Handle<Ack> {
    const handle = sendWrite(at, v)
    const where = `monitor: step-writes: server ${this.at} life ${this.#life}: a step's write to ${String(at)}`
    handle.then((ack) => { if (ack.version !== undefined) this.fault ??= `${where} told done at ${ack.version}` },
      (e: unknown) => { this.fault ??= `${where} ended ${e instanceof FeroError ? e.code : String(e)}` })
    return handle
  }

  /** One write of a root call's handler, watched by `run-writes`: done or `unknown`, unless refused at issue; a `set(fn)` whose every try was beaten, `conflict`. */
  #runWrite(at: At, v: unknown): Handle<Ack> {
    let tries = 0
    const fn = typeof v === 'function' ? v as (now: unknown) => unknown : null
    const handle = sendWrite(at, fn === null ? v : (now: unknown) => { tries++; return fn(now) })
    const w: RunWrite = { row: String(at), atIssue: handle.settled, answer: null }
    this.#runWrites.push(w)
    const where = `monitor: run-writes: server ${this.at} life ${this.#life}: a handler's write to ${w.row}`
    handle.then((ack) => {
      if (ack.version === undefined) {
        this.fault ??= `${where} told done with no version`
        return
      }
      w.answer = { done: true, version: ack.version }
    }, (e: unknown) => {
      const code = e instanceof FeroError ? e.code : String(e)
      w.answer = { done: false, code }
      // A `set(fn)` that read, or waited to, as its run ended made no write; its eighth `conflict` gives up (SETFN_TRIES).
      const gaveUp = fn !== null && (code === 'aborted' || (code === 'conflict' && tries === SETFN_TRIES))
      const checked = this.#checks && e instanceof FeroError && byCheck(e)
      if (!w.atIssue && code !== 'unknown' && !gaveUp && !checked) this.fault ??= `${where} ended ${code}, not done or unknown`
    })
    return handle
  }

  /** A handler's read of a row its write was told done for (`run-reads`; `positions.2`): never behind that. */
  async #runRead(at: At, ack: Ack, o: Waits = {}): Promise<void> {
    const { version } = await at.get({ version: true, ...o })
    this.runReads++
    if (version === undefined || !atOrPast(readVersionText(version), readVersionText(ack.version as string))) {
      this.fault ??= `monitor: run-reads: server ${this.at} life ${this.#life}: a handler read ${String(at)} at ${version ?? 'no row'}, behind its own write at ${ack.version}`
    }
  }

  /** The life's start: the opens. */
  start(): void {
    for (const name of this.#resources) this.#open(name)
    if (this.#extra !== null) this.#open(EXTRA)
    fero(UNBOUND, { server: true }).then(
      () => { this.fault ??= `monitor: world: server ${this.at}: ${UNBOUND}, which the world does not bind, opened` },
      (e: unknown) => {
        if (e instanceof FeroError && e.code === 'unbound') this.#unbound = 'refused'
        else this.fault ??= `monitor: world: server ${this.at}: ${UNBOUND} refused with ${e instanceof FeroError ? e.code : String(e)}, not unbound`
      })
    if (this.#sessions) this.#main.system('#sessions')
  }

  #open(name: string): void {
    this.#opens.set(name, false)
    const opts = {
      ...(this.#solo ? { server: true, listen: false } : { server: true }),
      ...(name === OWN && this.methods !== null ? { methods: this.#table() } : {}),
      ...(this.#checks ? { check: worldCheck } : {}),
      // The Rust stand-in's rows have keys of two steps.
      ...(!this.#sessions || GROUPED.includes(name) ? { rows: 'grouped' as const } : {}),
      ...(name === HALLS ? { methods: HALL_METHODS } : {}),
    }
    fero(name, opts).then((h) => {
      if ((h as ServerOpened).name !== name) this.fault ??= `monitor: open: server ${this.at}: ${name} resolved with a handle of ${(h as ServerOpened).name}`
      this.#opens.set(name, true)
      this.#fresh.push(name)
      this.#handles.set(name, h as ServerOpened)
      try {
        this.opened?.(name, h as ServerOpened)
      } catch (e) {
        this.fault ??= `monitor: outputs: server ${this.at} life ${this.#life}: its views over ${name}'s data threw: ${e instanceof Error ? e.message : String(e)}`
      }
      if (name === EXTRA && this.#extra !== null) this.#closeAt(h as ServerOpened, this.#extra)
      else if (this.#points) this.#point(name)
      if (name === OWN && this.#own) this.#write(h as ServerOpened)
      if (name === ROOMS) this.#mirror(h as ServerOpened)
      if (name === SOURCE && this.#derivation !== null) this.#source(h as ServerOpened)
      if (this.#derives && this.#runner === null && this.#handles.has(SOURCE) && this.#handles.has(TARGET)) this.#derive()
    }, (e: unknown) => {
      this.fault ??= `monitor: open: server ${this.at}: ${name} refused: ${e instanceof Error ? e.message : String(e)}`
    })
  }

  #mirror(h: ServerOpened): void {
    const m = this.mirror = new Mirror(`server ${this.at} life ${this.#life}`, ROOMS, null, null)
    h.data.connect((rows, c) => {
      const red = m.take(given(rows, 2), c as never)
      if (red !== null) this.fault ??= `monitor: room-live: ${red}`
    })
  }

  /**
   * Closes `h`, the life's one handle of its name, after the takes of the first turn that
   * gives bytes and leaves no wake owed once the world's time reaches `at` (spec/HEAL.md 5.1):
   * a close between a wake and its turn's takes may leave that turn nothing to take, which
   * the `turn` monitor calls red.
   */
  #closeAt(h: ServerOpened, at: number): void {
    const close = (): void => { void this.#main.nextTake().then(() => { if (this.#owed()) close(); else void h.close() }) }
    if (mono() >= at) return close()
    const off = this.#main.ticker({
      tick: (now) => {
        if (now < at) return false
        off()
        close()
        return true
      },
      due: () => at,
    })
  }

  /** The life's own writes: two on the handle the open gave, then one on a second handle closed at once. */
  #write(h: ServerOpened): void {
    const row = `srv${this.at}`, v = this.#life * 100
    this.#track(row, 'done', h.set([row], v + 1))
    this.#track(row, 'done', h.set([row], v + 2))
    fero(OWN, { server: true }).then((b) => {
      const x = b as ServerOpened
      this.#track(`${row}x`, 'closed', x.set([`${row}x`], v + 3))
      void x.close()
    }, (e: unknown) => {
      this.fault ??= `monitor: open: server ${this.at}: its second open of ${OWN} refused: ${e instanceof Error ? e.message : String(e)}`
    })
  }

  /** The life's own rows of the source, a set, a row that gives nothing, a remove. */
  #source(h: ServerOpened): void {
    const r = `r${this.at}.${this.#life}`, x = `x${this.at}.${this.#life}`
    this.#track(r, 'done', h.set([r], this.#life), SOURCE, 'write', true)
    this.#track(x, 'done', h.set([x], 1), SOURCE)
    this.#track(r, 'done', h.remove([r]), SOURCE, 'remove', true)
  }

  /** The deriver, on the life's handles of the source and the target. */
  #derive(): void {
    const d = this.#derivation as Derivation
    const target = this.#handles.get(TARGET) as ServerOpened
    const inner = d.fn(this.at, this.#main, target)
    let ran = 0
    // The life's pause, once fn has run its records.
    const fn = this.#pause === null ? inner : async (e: Given, rows?: Around): Promise<void> => {
      await inner(e, rows)
      if (++ran !== this.#after || this.#paused) return
      this.#paused = true
      this.#stopAndWrite()
    }
    try {
      this.#runner = derive(this.#handles.get(SOURCE), target, fn, { name: NAME, rows: d.rows })
      this.runners.push(this.#runner)
    } catch (e) {
      // The deriver's fault, which the runner reads after the open monitor: an open resolved too
      // soon (open.2 off) also makes derive() throw, and the open monitor names the cause.
      d.fault ??= `monitor: world: server ${this.at}: derive() threw ${e instanceof FeroError ? e.code : String(e)}`
    }
  }

  /**
   * The deriver stopped, then the pause's rows written one at a time, each after the
   * last's answer; then the world's cut in the two cut rows, and the deriver again.
   */
  #stopAndWrite(): void {
    void this.#runner?.stop()
    const h = this.#handles.get(SOURCE) as ServerOpened
    let k = 0
    const next = (): void => {
      if (k === PAUSE_ROWS) {
        if (this.#pause !== 'behind') this.#cut?.(SOURCE)
        this.#derive()
        return
      }
      k++
      const row = `b${this.at}.${this.#life}.${k}`
      const handle = h.set([row], k)
      this.#track(row, 'done', handle, SOURCE)
      // A refusal is the open monitor's red, by #track; `lapsed`, a life's lapse, is not, and its
      // row never lands, so the pause goes on (`behind` seed 8 waited for ever without it).
      handle.then(next, (e: unknown) => { if (e instanceof FeroError && e.code === 'lapsed') next() })
    }
    next()
  }

  /** The life's deriver, with its main thread, or null. */
  deriving(): { runner: Runner, main: Main } | null {
    return this.#runner === null ? null : { runner: this.#runner, main: this.#main }
  }

  /** Watches one own write: it must end as `want` says (the `open` monitor, J7's catch). */
  #track(row: string, want: OwnWrite['want'], handle: Handle<Ack>, resource = OWN, kind: OwnWrite['kind'] = 'write', remove = false): void {
    const w: OwnWrite = { resource, row, remove, kind, want, answer: null }
    this.#writes.push(w)
    const where = `monitor: open: server ${this.at} life ${this.#life}: its own ${kind} to ${resource === OWN ? '' : `${resource} `}${row}`
    handle.then((ack) => {
      if (ack.version === undefined) {
        this.fault ??= `${where} told done with no version`
        return
      }
      w.answer = { done: true, version: ack.version }
      if (want !== 'done') this.fault ??= `${where} ended done, not ${want}: a write in flight at close() went on`
    }, (e: unknown) => {
      const code = e instanceof FeroError ? e.code : String(e)
      const outcome = e instanceof FeroError ? e.outcome : '?'
      w.answer = { done: false, code, outcome }
      // A life's lapse is a client's (server DESIGN 2.12): its writes go on to their own answers,
      // and a write its group judged after the session's end is told `lapsed`.
      if (code === 'lapsed' && outcome === 'refused') return
      // On `short`, `disk-full`: `unknown` when an earlier copy may have been taken (spec/HEAL.md 5.1).
      if (this.#short && code === 'disk-full' && (outcome === 'refused' || outcome === 'unknown')) return
      if (want !== 'closed' || code !== 'closed' || outcome !== 'refused') this.fault ??= `${where} ended ${code}, outcome ${outcome}, not ${want === 'done' ? 'done' : 'closed, refused'}`
    })
  }

  /** Whether every own write and every handler's write made has ended: the heal waits for them. */
  settled(): boolean { return this.#writes.every((w) => w.answer !== null || !this.answered(w.resource)) && this.#runWrites.every((w) => w.answer !== null) && this.#pointsOpen === 0 }

  /** The first handler's write not ended, by its row, or null. */
  runWaiting(): string | null { return this.#runWrites.find((x) => x.answer === null)?.row ?? null }

  /** The handlers' writes told `done`, for the drain line. */
  runDone(): number { return this.#runWrites.filter((w) => w.answer?.done === true).length }

  /**
   * The own writes told `done`, in `full_acked`'s bytes: a name, a row key and a version each,
   * those `keep` keeps (the app's `keepOf`). Gives how many were told `done`.
   */
  acked(out: Writer, keep: Keep): number {
    let n = 0
    for (const w of this.#writes) {
      if (w.answer === null || !w.answer.done || w.remove) continue
      const v = readVersionText(w.answer.version)
      n++
      if (!keep(w.resource, w.row, v)) continue
      putText(out, w.resource)
      putSteps(out, [w.row])
      putPosition(out, v.epoch, v.seq)
    }
    // A handler's write told `done` goes to `finish` too; its row is the lens's path.
    for (const w of this.#runWrites) {
      if (w.answer === null || !w.answer.done) continue
      const [name, ...row] = w.row.split('.')
      const v = readVersionText(w.answer.version)
      if (!keep(name as string, row.join('.'), v)) continue
      putText(out, name as string)
      putSteps(out, row)
      putPosition(out, v.epoch, v.seq)
    }
    return n
  }

  /** The names resolved since the last read. */
  resolved(): string[] {
    const r = this.#fresh
    this.#fresh = []
    return r
  }

  /** What still waits: an open not resolved that is answered here, the unbound open not refused, or an own write not ended. */
  waiting(): string | null {
    for (const [name, done] of this.#opens) if (!done && this.answered(name)) return `the open of ${name} never resolved`
    if (this.#unbound === 'waiting') return `the open of ${UNBOUND} was never refused`
    const w = this.#writes.find((x) => x.answer === null && this.answered(x.resource))
    if (w !== undefined) return `its own write to ${w.row} never ended`
    const made = (name: string): number => this.#writes.filter((x) => x.resource === name).length
    if (this.#own && this.#opens.get(OWN) === true && this.answered(OWN) && made(OWN) < 3) return `its own writes made ${made(OWN)} of 3`
    if (this.#derivation !== null && this.#opens.get(SOURCE) === true && made(SOURCE) < 3) return `its own writes to ${SOURCE} made ${made(SOURCE)} of 3`
    const r = this.runWaiting()
    if (r !== null) return `a handler's write to ${r} never ended (run-writes)`
    return null
  }

  /** A local reader on each group of `resource`, from 0 on its first partition's slot, in log mode (call 3). */
  readers(resource: Uint8Array): void {
    for (let group = 0; group < 2; group++) {
      const slot = PARTS.map((p) => slotOfText(p)).find((x) => (x >= 2048 ? 1 : 0) === group)
      if (slot === undefined) continue
      const w = new Writer(64)
      putSub(w, { sub: group + 1, resource, selector: WHOLE, mode: LOG, group, cursor: [{ slot, at: { epoch: 0, seq: 0 } }], key: null })
      let first = true
      this.#main.sub(w.copy(), {
        batch: () => {
          this.batches++
          if (!first) return
          first = false
          this.throws++
          throw new Error(`server ${this.at}'s reader of group ${group} throws at its first batch`)
        },
        end: () => {},
      })
    }
  }
}

// A client endpoint of the full-stack world (server/DESIGN.md 2.1, "A client endpoint"): one
// product client, its step object (client/src/client.ts), with its app and, on `base`'s client 1,
// the scripted frames. The world's events map one for one: an up is `client.up(link)`, a down
// `client.down(link)`, a frame `client.deliver(link, bytes)`. A delivery step takes the events; a
// client tick takes them first (a down filed outside phase 4), then the client's tick, then the
// app's. After the step the drain goes out in its order: the dials, the frames, the closes. A frame
// the client cannot read is a fault, and the seed is red. Each frame on the client's own links,
// sent or handed, and each link's loss, also go to the client's watch (`watch.ts`; client DESIGN
// 5.1), a frame handed before the client reads it.
import { Client } from '../client/src/client.ts'
import { DONE } from '../client/src/codec/code.ts'
import { SESSIONS } from '../client/src/opens.ts'
import { leaseKey } from '../client/src/lease.ts'
import { useClient } from '../client/src/index.ts'
import { seeded } from '../client/src/world.ts'
import { App, Draw, PART_LINK, type Still, TakeAway } from './app.ts'
import { type History } from './history.ts'
import { Watch, awayOf, callKey } from './watch.ts'
import { SCRIPTED_LINK, Scripted } from './scripted.ts'
import { ADDRESSES, CLIENT_TICK, CONFIG, DELIVER, type ConfigName, PROJECT, type Sim, callsMethods, directs, inRooms, namesOf, readsFresh, rests, votersOf, writesChurn } from './wasm.ts'
import { Readers } from './readers.ts'
import { JUDGED, Judges, judgedOn } from './judge.ts'
import { Pasts } from './past.ts'
import { type Stock, StockClient } from './drop.ts'
import { Rooms } from './rooms.ts'
import { Reads } from './reads.ts'

/**
 * The world clients' `session.ms`: a renew every 500 ms of world time (client DESIGN 5.1), and,
 * each server life's client's too (server DESIGN 2.12).
 */
export const SESSION_MS = 1_500

/**
 * The world's client. A seed runs about 2 s of world time, under the default's renew span of 3.3 s, so a
 * shorter `session.ms` has each client renew its lease a few times a seed (client DESIGN 5.1). No
 * option names it (V5-61, 2.19 pick 13): the span comes from this subclass.
 */
export class WorldClient extends Client {
  protected override sessionMs(): number { return SESSION_MS }
}

/**
 * The stop of the `lapse` configuration (server DESIGN 2.12) and of a resting seed (`rests`; its
 * 2.5, "Seeds that rest"): client 0 takes no tick and no delivery for `session.ms`, the world's
 * election timeout of 10 ms and 200 ms more, so its lease lapses while it is stopped. It stops at
 * the first of its steps at or past a tick drawn in [20, 300), within the world's 400 ticks of
 * chaos, at which a write of its app is open and no ask of its lease is: a register or renew in
 * flight would commit in the stop and move the lease's end past it. A client 0 whose opens resolve
 * only in the heal has made no write by then, so it writes on in the heal until its stop begins.
 * And only on a session one of whose lease writes was told
 * `done`: a register refused (`short`'s low `#sessions` refuses one `disk-full`; spec/HEAL.md 5.1)
 * or told `unknown` may have made no lease, which no lapse could then remove. The client renews or
 * takes a new session soon after, so the stop begins on one.
 */
export const STOP_MS = SESSION_MS + 10 + 200

/** `linger.ms`' default (spec/CONFIG.md). */
const LINGER_MS = 1_000

/** Where the stop's tick is drawn: [STOP_FROM, STOP_FROM + STOP_SPAN). */
const STOP_FROM = 20
const STOP_SPAN = 280

/** Client 0's stop: when it began and ends, and the session it held. */
export interface Stop { readonly from: number, readonly to: number, readonly session: bigint }

/**
 * `pace`'s pause (spec/SURFACE.md 5.1; client DESIGN 7.2 item 1): each client reads nothing once,
 * for [PAUSE_LEAST, PAUSE_LEAST + PAUSE_MORE) ticks from a tick drawn in [PAUSE_FROM, PAUSE_FROM +
 * PAUSE_SPAN), the spans the Rust driver's reader stops for (crates/sim/src/full_credit.rs). It
 * takes no event and no tick, as in a stop, so what the world filed for it waits in its links'
 * sockets and at the servers. It is far shorter than a session, so no lease lapses for it.
 */
const PAUSE_FROM = 20
const PAUSE_SPAN = 300
const PAUSE_LEAST = 30
const PAUSE_MORE = 120

/** A client's pause on `pace`: the ticks from and to which it reads nothing. */
export interface Pause { readonly from: number, readonly to: number }

/** sim's `mix`: splitmix64's output step. */
export const mix = (x: bigint): bigint => {
  const M = (1n << 64n) - 1n
  let z = x & M
  z = ((z ^ (z >> 30n)) * 0xbf58476d1ce4e5b9n) & M
  z = ((z ^ (z >> 27n)) * 0x94d049bb133111ebn) & M
  return z ^ (z >> 31n)
}

/** The seed an endpoint's life `life` has: `mix(mix(seed ^ endpoint << 40) ^ life)`, as sim's. */
export const lifeSeedOf = (seed: bigint, endpoint: number, life: number): bigint =>
  mix(mix(seed ^ (BigInt(endpoint) << 40n)) ^ BigInt(life))

/** A fault's text, whatever was thrown. */
export const textOf = (e: unknown): string => (e instanceof Error ? `${e.name}: ${e.message}` : String(e))

export class Endpoint {
  /** The endpoint's number in the world. */
  readonly at: number
  /** Its seeded bytes: its life 1's seed, which no server life has. */
  readonly fill: (into: Uint8Array) => void
  readonly client: Client
  readonly app: App
  /** On `log`, the client's `changes()` readers (readers.ts); null elsewhere. */
  readonly readers: Readers | null
  readonly scripted: Scripted | null
  /** The frames of the client's own links, for M-flow. */
  readonly watch: Watch
  readonly #history: History
  readonly #sim: Sim
  #woken = false
  /** The first fault: a frame the client could not read, or a throw from app code. */
  fault: string | null = null
  /** The events taken, for the runner's counts. */
  events = 0
  /** The delivery steps this endpoint had. */
  delivers = 0
  /** On `lapse` and a resting seed, client 0's: the tick its stop may start at, and the stop once it started. */
  readonly #stopAt: number | null
  stop: Stop | null = null
  /** The steps the stop passed over. */
  stopped = 0
  /** Whether a stop is drawn for this client and has not begun: it writes on in the heal until it begins. */
  get stopOwed(): boolean { return this.#stopAt !== null && this.stop === null }
  /** On `pace`, its pause; null elsewhere. */
  readonly pause: Pause | null

  /** Made while the runner has this endpoint current: the client draws its session at once. */
  constructor(sim: Sim, config: ConfigName, index: number, seed: bigint, now: number, setCurrent: (e: Endpoint | null) => void, history: History, still: Still | null = null, stock: Stock | null = null) {
    const cfg = CONFIG[config]
    this.at = cfg.servers + index
    this.#sim = sim
    this.#history = history
    this.watch = new Watch(this.at, () => history.at, (name) => sim.id(name))
    this.watch.members = votersOf(config)
    this.watch.partCap = sim.flowDial(config, 1)
    const own = lifeSeedOf(seed, this.at, 1)
    this.fill = seeded(own)
    const draw = new Draw(mix(own))
    setCurrent(this)
    try {
      this.client = new WorldClient({
        project: PROJECT,
        wake: () => { this.#woken = true },
        fault: (link, e) => { this.fault ??= `monitor: frames: client ${this.at} link ${link}: ${textOf(e)}` },
        now,
        print: (where, e) => { this.fault ??= `client ${this.at}: app code threw (${where}): ${textOf(e)}` },
        // Its app reads every handle, so no failure is left to say.
        say: (line) => { this.fault ??= `client ${this.at}: ${line}` },
      })
    } finally {
      setCurrent(null)
    }
    // In a directory world the apps name no servers: they find them (spec/HEAL.md 5.1).
    const servers = directs(config) ? [] : ADDRESSES.slice(0, namesOf(config))
    // The reads draw from a stream of their own, so the writes keep the draws they had.
    // On `methods`, `checked` and `shared-root`, the calls draw from a third stream, so the writes and reads keep theirs.
    const calls = callsMethods(config) ? new Draw(mix(mix(mix(own)))) : null
    // On `churn` and `short`, its removes and second writes draw from a fourth, so `base`'s keep theirs.
    const churn = writesChurn(config) ? new Draw(mix(mix(mix(mix(own))))) : null
    this.app = new App(index, this.at, servers, cfg.resources, draw, new Draw(mix(mix(own))), this.client, history, calls, churn, config === 'still' ? still : null)
    this.app.onEnd = (resource, part) => { this.watch.appEnded(resource, part) }
    this.app.games = config !== 'log'
    if (config === 'shared-root') this.app.methods = this.app.methods.flatMap((m) => [m, 'peek'])
    // On `churn`, `reads` and `shared-root`, its linger draws from an eighth, 0 or the default, so every other draw keeps its own (client DESIGN 5.5).
    const reads = readsFresh(config)
    const eighth = mix(mix(mix(mix(mix(mix(mix(mix(own))))))))
    const lingers = !((config === 'churn' || reads) && new Draw(eighth).chance(500))
    if (!lingers) this.app.keys = { linger: { ms: 0 } }
    // On those two, its reads draw from a ninth.
    if (reads) this.app.reads = new Reads(this.app, this.at, history, new Draw(mix(eighth)), lingers ? LINGER_MS : 0)
    // On `checked`, its removes draw from a tenth, so `methods`' other draws stay.
    if (config === 'checked') this.app.removes = new Draw(mix(mix(eighth)))
    // On `judge` and in rooms, its judged writes draw from an eleventh, what else it does in rooms from a twelfth, and its pasts from a thirteenth.
    const on = judgedOn(config), eleventh = mix(mix(mix(eighth)))
    // Client 0 alone writes to the last partition, so a row it tied there last is there when its session ends.
    if (on !== null) this.app.judges = new Judges(this.app, this.client, this.at, new Draw(eleventh), on, index === 0 ? JUDGED : JUDGED.slice(0, -1))
    if (inRooms(config)) {
      const judges = this.app.judges as Judges, rooms = new Rooms(this.app, this.client, this.at, new Draw(mix(eleventh)), judges)
      this.app.rooms = rooms
      if (config === 'past') this.app.pasts = new Pasts(this.app, this.at, new Draw(mix(mix(eleventh))), judges, rooms)
    }
    // On `drop`, what it does to `STOCK` draws from a fourteenth.
    if (stock !== null) this.app.stock = new StockClient(this.app, this.client, this.at, new Draw(mix(mix(mix(eleventh)))), stock, servers)
    // On `log`, its readers draw from a seventh stream, so every other draw stays `base`'s.
    this.readers = config === 'log' ? new Readers(index, () => this.app.handleOf('orders'), new Draw(mix(mix(mix(mix(mix(mix(mix(own))))))))) : null
    this.watch.finds = directs(config)
    if (config === 'dirhost' && index === 1) {
      this.app.opensWhen = () => {
        for (let s = 0; s < cfg.servers; s++) if (sim.gone(s)) return true
        return false
      }
    }
    // Client 0's stop draws from a fifth stream, so the other draws stay `base`'s.
    this.#stopAt = (config === 'lapse' || rests(config, seed)) && index === 0 ? STOP_FROM + new Draw(mix(mix(mix(mix(mix(own)))))).below(STOP_SPAN) : null
    // On `pace`, its pause draws from a sixth, so the stop keeps its draw.
    const pause = config === 'pace' ? new Draw(mix(mix(mix(mix(mix(mix(own))))))) : null
    const from = pause === null ? 0 : PAUSE_FROM + pause.below(PAUSE_SPAN)
    this.pause = pause === null ? null : { from, to: from + PAUSE_LEAST + pause.below(PAUSE_MORE) }
    this.scripted = cfg.scripted && index === 1 ? new Scripted(sim, this.at, cfg.servers, draw, (config === 'base' || config === 'quiet') && sim.run().threads !== 'one') : null
  }

  /**
   * On `churn`, the seed's `TakeAway` (the client page's 5.4), given to each app: client 0's hold
   * of row `p3` is away while its store holds the row and its frames show the last `SUB` covering
   * it sent away.
   */
  static takeAway(endpoints: readonly Endpoint[]): void {
    const e0 = endpoints[0]
    if (e0 === undefined) return
    const t = new TakeAway(() => awayOf(e0.watch, PART_LINK) && e0.client.reads.held('orders').includes(PART_LINK))
    for (const e of endpoints) {
      e.app.takeAway = t
      t.apps.push(e.app)
    }
  }

  /**
   * One outside step: a delivery, or a tick. `at` is the endpoint the world named; a step that
   * reaches another endpoint throws. A delivery may take no event (a frame that came out of
   * order waits in the world for the one before it), so the check is the seed's: see `idle`.
   */
  step(kind: number, at: number, now: number, tick: number, healing: boolean): void {
    if (at !== this.at) throw new Error(`world: a step of endpoint ${at} went to endpoint ${this.at}`)
    if (this.#stops(tick)) {
      this.stopped++
      return
    }
    if (this.pause !== null && tick >= this.pause.from && tick < this.pause.to) return
    useClient(this.client)
    try {
      if (kind === DELIVER) this.delivers++
      this.#events()
      if (kind !== CLIENT_TICK) return
      this.client.tick(now)
      this.app.tick(healing)
      if (!healing) this.app.pasts?.tick(now)
      this.app.stock?.tick(tick, healing)
      this.readers?.tick(tick, now, healing)
      // Client 0's readers draw the tick the world cuts `orders`' log at, once.
      if (this.readers?.cutOwed === true && tick >= this.readers.cutAt) {
        this.readers.cutOwed = false
        this.readers.cuts.push(...this.#sim.cut('orders').map((c) => ({ ...c, tick })))
      }
      this.scripted?.tick(tick, healing)
    } finally {
      useClient(null)
    }
  }

  /**
   * Whether this step falls in the stop: no event is taken and no tick, so what the world filed for
   * the client waits in it until the stop ends.
   */
  #stops(tick: number): boolean {
    if (this.stop === null) {
      if (this.#stopAt === null || tick < this.#stopAt) return false
      // A register or renew in flight would commit while it is stopped and move its lease's end
      // past the stop's, so the stop waits for its answer.
      const open = this.client.open.some((a) => a.kind === 'write' && a.resource !== SESSIONS)
      if (!open || this.client.open.some((a) => a.resource === SESSIONS) || !this.#leased()) return false
      this.stop = { from: tick, to: tick + STOP_MS, session: this.client.session.id }
    }
    return tick < this.stop.to
  }

  /** Whether a lease write of the client's session was told `done`: then its lease stood. */
  #leased(): boolean {
    const session = this.client.session.id
    for (const t of this.watch.leases.values()) if (t.stream === session && t.taken?.code === DONE) return true
    return false
  }

  /** The events the world filed for this client, each to the client or the scripted links. */
  #events(): void {
    for (;;) {
      const e = this.#sim.next(this.at)
      if (e === null) return
      this.events++
      const kind = e[0] as number
      const link = ((e[1] as number) | ((e[2] as number) << 8) | ((e[3] as number) << 16) | ((e[4] as number) << 24)) >>> 0
      const frame = e.subarray(5)
      if (link >= SCRIPTED_LINK) {
        if (this.scripted === null) throw new Error(`world: client ${this.at} has an event on link ${link}, which it never dialed`)
        this.scripted.event(kind, link, frame)
      } else if (kind === 1) this.client.up(link)
      else if (kind === 2) {
        this.watch.down(link)
        this.client.down(link)
      } else if (kind === 3) {
        this.#history.timed(() => this.watch.handed(link, frame))
        this.fault ??= this.watch.found
        this.client.deliver(link, frame)
      } else throw new Error(`world: an event of kind ${kind}`)
    }
  }

  /** Whether deliveries came and no event was ever taken: the step drains the wrong client. */
  idle(): boolean { return this.delivers > 0 && this.events === 0 }

  /** Whether the world still holds an event for this client: at a seed's end it must not. */
  pending(): boolean { return this.#sim.next(this.at) !== null }

  /** Whether the step may have left app code a reaction to run. */
  started(): boolean { return this.app.started() || (this.readers?.started() ?? false) }

  /** The step's end: the drain, when the client asked for one. */
  finish(): void {
    if (!this.#woken) return
    this.#woken = false
    // Each lease write's first step among the open attempts is when it was made; a
    // write made wakes the client, since its copy is to go.
    for (const a of this.client.open) {
      // Its own lease row only: a write of another row is no renew.
      if (a.resource === SESSIONS && a.kind === 'write' && a.key.length === 1 && a.key[0] === leaseKey(a.name.stream)) this.watch.leaseMade(a.name.stream, a.number)
    }
    // Where each path call's copy is to go, as the client's routes name it now; the
    // drain puts the copies and changes no route.
    const targets = new Map<string, string>()
    for (const a of this.client.open) {
      if (a.kind !== 'call' || a.slot === null) continue
      const routes = this.client.resource(a.resource, []).routes
      if (routes !== null) targets.set(callKey(a.name.stream, a.name.call), routes.target(routes.groupOf(a.slot)))
    }
    this.watch.targets = targets
    const d = this.client.drain()
    for (const x of d.dial) {
      this.watch.addresses.set(x.link, x.address)
      this.#sim.dial(this.at, x.link, x.address)
    }
    // CL1 (client DESIGN 5.5): one frame a link a turn.
    const links = new Set<number>()
    for (const x of d.frames) {
      if (links.has(x.link)) this.fault ??= `monitor: CL1: client ${this.at} link ${x.link}: two frames in one turn`
      links.add(x.link)
    }
    for (const x of d.frames) {
      this.#history.timed(() => this.watch.sent(x.link, x.bytes))
      this.#sim.send(this.at, x.link, x.bytes)
    }
    for (const x of d.close) {
      this.watch.down(x.link)
      this.#sim.close(this.at, x.link)
    }
  }
}

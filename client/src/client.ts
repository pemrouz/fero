// The step object (client DESIGN 2.1; 2.12 picks 2, 5, 8, 9, 16 and 18): the client with no
// I/O. It reads no clock, sets no timer and opens no socket. Its inputs are `up(link)` and
// `down(link)` from whoever holds the sockets, `deliver(link, bytes)`, and `tick(now)`, the
// world's monotonic milliseconds; its time is its last tick's. Its one output is `drain()`:
// the links to dial, each link's frame for the turn, and the links to close. A write or a call
// asks for a drain once through `wake`, which the driver gives (`queueMicrotask` live, the
// step's end in the world, the scripted server in tests). Every copy is put on its link inside
// `drain()`, and only on a link that is up, so one frame a link a turn is made in one place
// (`write-surface.13`, link.ts) and no copy waits on a link for its attempt to end before it.
//
// It holds the links, one per address (`links.1`); the resources, each with its routes; the
// hints of the open (2.2); and the attempts not ended, in the order made. An attempt is
// checked and encoded at issue (write.ts, call.ts), then sent as copies, each with a fresh
// head; its answer is read by 2.4's table, the rows of it that are a stream's in session.ts
// and the routing's in route.ts. A process has one client and one session, shared by every
// resource it opens (API 7; pick 3).
import { rule } from './rule.ts'
import { randomBytes } from './world.ts'
import { type Printer, printer } from './fault.ts'
import { type AskHead, type AskNumbers, type Op } from './codec/ask.ts'
import { type Answer, type CheckAnswer, readAnswer } from './codec/answer.ts'
import { type Change, type Step } from './codec/change.ts'
import { Refused } from './codec/num.ts'
import { ANSWER, DELTA, END as END_VERB, HELLO, PING, SNAP, VERSION, type Message } from './codec/frame.ts'
import { readHello, readPing } from './codec/link.ts'
import { SLOTS, slotOfStep } from './codec/slot.ts'
import { type Parts, versionText } from './codec/version.ts'
import { Link } from './link.ts'
import { Routes, notNow } from './route.ts'
import { type Attempt, Stream, gapAgain, isLatest, leftOut, neverLogged, sessionId } from './session.ts'
import { Ack, Handle, ended } from './handle.ts'
import { depthOf, keyAtIssue } from './key.ts'
import { stepBytes } from './size.ts'
import { type Tally, bodyOf, carriesOp, encodeMark, encodeWrite, guardOf, hookOf, type Issued, optsOf } from './write.ts'
import { acksOf, batchAtIssue, encodeItems } from './batch.ts'
import { mergeAtIssue, opAtIssue, ttlOnMerge } from './op.ts'
import { roomAtIssue } from './room.ts'
import { CALL_MS, callOpts, callTarget, encodeCall, pastDeadline, unknownIsFinal } from './call.ts'
import { isLens } from './lens.ts'
import { type Net, Selections } from './select.ts'
import { type Rt, runtime } from './data.ts'
import { type FoldTally } from './fold.ts'
import { atOrPast } from './positions.ts'
import { callbackOf } from './connect.ts'
import { Lease, type LeaseWrite, SESSION_MS, leaseKey } from './lease.ts'
import { getArgs } from './get.ts'
import { runSetFn, setFnOpts } from './setfn.ts'
import { DONE, END, EMPTY, GAP, MOVED, NO_LEADER, RETRY, STALE_ATTEMPT, UNKNOWN, WRONG_CLUSTER, FeroError, NEVER_LEFT, codeName, fromWire, refused, streamHex } from './error.ts'

/** A write never sent within this long fails `timeout`, outcome `refused` (2.4; E15). */
export const WRITE_MS = 10_000
/**
 * A hint whose link is lost, and an attempt or a hint whose link's dial failed, go to the next
 * guess after this long (picks 5 and 8; a dial), so a server that refuses every dial meets one
 * dial a wait, never a storm of them with the clock still.
 */
export const AGAIN_MS = 200
/**
 * After `gap`, the writes go again this long after: at the client's next tick, never in the
 * turn the answer came (pick 8), so a server that answers `gap` at once meets one copy a tick.
 */
export const GAP_MS = 1
/**
 * Off the line, a copy refused `retry` or `no-leader` whose retry after is 0, the kernel's, or
 * a write's told `unknown` goes again this long after, or at once when the client learns a new
 * leader of its group: the line's wait (client DESIGN 2.4, "The wait after not now" and "The
 * wait after `unknown`"; spec/SHELL.md 2.8, H8 pick 13).
 */
export const NOT_NOW_MS = 50
/**
 * The most app writes a client holds unanswered, and their most bytes, 2^26 (64 MiB): past
 * either a write is refused `backpressure` where it is issued (`write-surface.12`; spec/SURFACE.md
 * 5.10 pick 8). Its `retryAfter` is `NOT_NOW_MS`, the client's own wait after a not-now refusal.
 */
export const QUEUE_MOST = 512
export const QUEUE_BYTES = 2 ** 26
/** The system resource whose hint rides beside a client's first open (2.2 step 4). */
export const SESSIONS = '#sessions'

const ZERO16 = new Uint8Array(16)

/** What happens to an open as its hints are answered. */
export type OpenEvent = { kind: 'reached' } | { kind: 'learned' } | { kind: 'failed', error: Error }

/** Told when an attempt ends, after its handle: the lease's way to hear its own writes (2.19). */
type Told = (ok: boolean, value: unknown) => void

/** One resource this client has opened: its seeds, its check's answer and its routes. */
export interface Resource {
  readonly name: string
  readonly seeds: readonly string[]
  /** The resource id (SHAPES 7.5 field 3), from its check's answer. */
  id: Uint8Array
  /** Its home group's incarnation, from its check's answer: 0 until then. */
  incarnation: number
  routes: Routes | null
  /** Its hint was answered. */
  learned: boolean
  /** Its open was told `learned` or `failed`. */
  told: boolean
  /** Its handles not destroyed: the resource ends at its last (`open.6`). */
  handles: number
  destroyed: boolean
  /**
   * Its method table's names, empty while none is known: a client's plain write and bare mark
   * are refused `methods-only` while it is not (spec/SURFACE.md 5.10 pick 9). The open's answer
   * fills it once A9 draws the table's bytes (`methods.6`).
   */
  methods: readonly string[]
  readonly listeners: ((e: OpenEvent) => void)[]
}

/** One handle of a resource, as each open gives one: its destroy() closes it alone (`open.6`). */
export interface Holder { readonly res: Resource, closed: boolean }

/** The key an attempt's FeroError names: a batch's names none (spec/SURFACE.md 7.3 item 15). */
const keyOf = (a: Attempt): readonly string[] | undefined => (a.items === undefined ? a.key : undefined)

/** The resource an issue names, and the handle that issued it, if one did. */
const whose = (at: Resource | Holder): { res: Resource, holder: Holder | null } =>
  'res' in at ? { res: at.res, holder: at } : { res: at, holder: null }

/**
 * One open's hint (2.2 step 3): an ASK of kind 5 with the resource check, to a seed. Its states
 * are an attempt's: made, waiting on a link that is dialing, out, to go again at `at`, done.
 */
interface Hint {
  readonly res: Resource
  turn: number
  copies: number
  state: 'new' | 'wait' | 'out' | 'again' | 'done'
  at: number
  wait: number | null
  /** Where a `moved` answer sent it, until that link is lost; else its seeds, by turn. */
  to: string | null
  /**
   * A link's own hint, for a `SUB` that waits on that link for its resource's check (2.14
   * pick 6): it goes on that link alone, its answer refuses no open, and it ends with the link.
   */
  fixed: Link | null
}

/** A write's `done` that waits for a selection here to reach its version (`subscribe.25`). */
interface Parked { readonly a: Attempt, readonly at: Parts, readonly ack: Ack | Ack[] }

/** A `set(fn)`'s next read, waiting for a selection here to pass a conflict's `current` (`write-surface.9`). */
interface Later {
  readonly res: string
  readonly holder: Holder | null
  readonly slot: number
  readonly key: string
  readonly at: Parts
  readonly go: () => void
  readonly stop: (e: unknown) => void
}

/** What a drain gives the driver: links to dial, frames to send, links to close. */
export interface Drained {
  dial: { link: number, address: string }[]
  frames: { link: number, bytes: Uint8Array }[]
  close: { link: number }[]
}

/** What makes a client. */
export interface ClientOptions {
  /** The client's project: its HELLO names it, and the server's must too. */
  project: string
  /** Asks the driver for one drain. Called once until the drain. */
  wake: () => void
  /** Where a link's fault goes: the fault printer unless given. */
  fault?: (link: number, e: unknown) => void
  /** The client's time at the start, in the world's monotonic milliseconds. */
  now?: number
  /** Where a throw from app code's callback goes: the fault printer unless given (2.14 pick 18). */
  print?: Printer
  /**
   * The line (the server page's 2.10, as built at S5a): a server life's client for its own asks.
   * It has one link, local link 0, up from its start, with no HELLO either way; every address
   * routes to it, since Node routes every own ask; it never closes; and a copy goes again with
   * no wait, since Node answers each own ask and its answer comes in a turn.
   */
  line?: boolean
  /**
   * Whether the session holds a lease in `#sessions` (2.19 pick 13): on unless false. On the
   * line, off unless true: a server life's client asks for one (the server page's 2.12, S5b's
   * pick 11); a client of its own for a call's replay does not.
   */
  lease?: boolean
  /**
   * On the line, how long a copy refused `retry` or `no-leader` waits before it goes again, in
   * ms; 0 unless given, so it goes again at once (spec/SHELL.md 2.8, "As built at H8", pick 13:
   * the live shell's is 50). `resend()` ends every such wait at once.
   */
  lineWait?: number
}

/** The line link's address: it names no server. */
export const LINE = 'line'

/** A link's fault: a message the client cannot take. Its link closes (pick 15). */
class LinkFault extends Error {
  constructor(what: string) {
    super(`fero: ${what}`)
    this.name = 'LinkFault'
  }
}

/**
 * Internal, not part of the API: the client, the step object. App code reaches it only through
 * `open`; the world's runner, the socket driver and tests drive it.
 */
export class Client {
  readonly project: string
  /**
   * The process's session: its stream (2.4). A lapse gives it a new one (2.19 pick 5); an
   * attempt keeps the stream it was made on.
   */
  session: Stream
  /** Frames sealed and items encoded, for the counted pins (pick 18). */
  readonly tally: Tally = { encodes: 0, frames: 0 }
  /** `lane()` calls and commit objects made, for the counted pins (2.14 pick 20). */
  readonly folds: FoldTally = { lanes: 0, runs: 0, commits: 0, delivered: 0, made: 0, heldTrips: 0, versions: 0 }
  /** The client's one `data` Runtime (2.14 pick 3). */
  readonly rt: Rt = runtime()
  /** Its selections, over every resource it reads (select.ts). */
  readonly reads = new Selections()
  /** A write's resend span, drawn once per client from the world's bytes, 1,000 to 2,000 ms (pick 8). */
  readonly span: number
  readonly #wake: () => void
  readonly #fault: (link: number, e: unknown) => void
  #woken = false
  #now: number
  #nextLink = 0
  readonly #links = new Map<number, Link>()
  readonly #byAddress = new Map<string, Link>()
  readonly #resources = new Map<string, Resource>()
  #hints: Hint[] = []
  #open: Attempt[] = []
  /** The ids its streams hold, the session's among them: one stream an id (`#own`). */
  readonly #ids = new Set<bigint>()
  /** Its own streams: an attempt rides only one of them, whose ids `#ids` keeps apart. */
  readonly #mine = new WeakSet<Stream>()
  #dial: Drained['dial'] = []
  #close: Drained['close'] = []
  /** The writes' answers that wait for a selection (`subscribe.25`). */
  #parked: Parked[] = []
  /** `set(fn)`s whose next read waits for a selection here (`write-surface.9`). */
  #later: Later[] = []
  /** `set(fn)`s not ended: each holds the process, as a write does. */
  #setFns = 0
  /**
   * The app's writes not yet answered, and their encoded bytes (`write-surface.12`): each such
   * attempt holds its bytes in `queued` until its end.
   */
  #queued = 0
  #queueBytes = 0
  /** What the selections are given (select.ts). */
  readonly #net: Net
  /** The line link, for a server life's own asks; null on a socket. */
  readonly #line: Link | null
  /** On the line, a copy refused `retry` or `no-leader` waits this long (pick 13). */
  readonly #lineWait: number
  /** The copies waiting out a not-now wait: the line wait on the line, else `NOT_NOW_MS` (2.4). */
  readonly #notNowWaits = new Set<Attempt>()
  /** The session's lease (2.7, 2.19); null on the line, which has none until S5b (pick 8). */
  readonly #lease: Lease | null
  /** The lease's writes issued, its register and renews: attempts no app made, for the world's CL2. */
  #leaseWrites = 0
  /** The session whose register went last: a register names a session never registered before (C7's review). */
  #leaseSession: bigint | null = null
  /** Past sessions, each let go once no attempt of it is open (2.19 pick 5). */
  #past: Stream[] = []

  constructor(opts: ClientOptions) {
    this.project = opts.project
    this.#wake = opts.wake
    const print = printer()
    this.#fault = opts.fault ?? ((link, e) => print(`link ${link}`, e))
    this.#now = opts.now ?? 0
    this.session = this.#own(new Stream(sessionId(), false))
    const b = randomBytes(2)
    this.span = 1000 + (((b[0] as number) | ((b[1] as number) << 8)) % 1001)
    const clock = (): number => this.#now
    const session = (): bigint => this.session.id
    this.#net = {
      get now() { return clock() },
      get session() { return session() },
      rt: this.rt,
      tally: this.folds,
      linkTo: (address) => this.#linkTo(address),
      isUp: (address) => this.#byAddress.get(address)?.state === 'up',
      hint: (res, link) => { this.#linkHint(res, link) },
      poke: () => { this.#poke() },
      fault: (link, e) => { this.#fault(link, e) },
      print: opts.print ?? print,
      moved: (res) => { this.#settle(res) },
    }
    this.#line = null
    this.#lineWait = opts.lineWait ?? 0
    if (!(this.#lineWait >= 0)) throw new RangeError('fero: a line wait of no length')
    const lease = opts.line === true ? opts.lease === true : opts.lease !== false
    this.#lease = lease ? new Lease(this.sessionMs()) : null
    if (opts.line === true) {
      const link = new Link(this.#nextLink++, LINE, this.project, false)
      link.state = 'up'
      this.#links.set(link.id, link)
      this.#byAddress.set(LINE, link)
      this.#line = link
    }
  }

  /**
   * `session.ms`: a lease lapses this long after its last renew's writer time, and the client
   * renews every third of it (2.19 pick 4). 10,000 ms (API 9), the span a server ends a lease at.
   * No option names it (V5-61; 2.19 pick 13): the world's clients and the tests' take a shorter
   * span from a subclass that overrides this, as a seed that runs 2 s of world time needs.
   */
  protected sessionMs(): number { return SESSION_MS }

  /** The client's time: its last tick's. */
  get now(): number { return this.#now }

  /** How many subscription numbers its links keep, so a late frame is known (for the tests). */
  get numbered(): number {
    let n = 0
    for (const link of this.#links.values()) n += link.subs.size
    return n
  }

  /** The attempts not ended, in the order made. */
  get open(): readonly Attempt[] { return this.#open.filter((a) => a.state !== 'done') }

  // ---- The open (2.2) ----

  /**
   * Opens `name` on `seeds`, or gives it if it is open already. At the client's first open,
   * `#sessions`' hint goes beside its own, to the same seed (2.2 step 4).
   */
  resource(name: string, seeds: readonly string[]): Resource {
    const had = this.#resources.get(name)
    if (had !== undefined && !had.destroyed) return had
    const res = this.#register(name, seeds)
    if (!this.#resources.has(SESSIONS)) {
      this.#register(SESSIONS, seeds)
      // The lease's register, beside `#sessions`' hint (2.19 pick 3).
      if (this.#lease !== null) this.#leaseRegister()
    }
    this.#poke()
    return res
  }

  /** `fn` is told as the open's hints are answered: at once, if its open has resolved. */
  listen(res: Resource, fn: (e: OpenEvent) => void): void {
    res.listeners.push(fn)
    if (res.told && res.learned) fn({ kind: 'learned' })
  }

  #register(name: string, seeds: readonly string[]): Resource {
    const res: Resource = { name, seeds: seeds.slice(), id: ZERO16, incarnation: 0, routes: null, learned: false, told: false, handles: 0, destroyed: false, methods: [], listeners: [] }
    this.#resources.set(name, res)
    this.#hints.push({ res, turn: 0, copies: 0, state: 'new', at: this.#now, wait: null, to: null, fixed: null })
    return res
  }

  /** A hint with `res`'s check on `link` alone, unless one is out there (2.14 pick 6). */
  #linkHint(res: Resource, link: Link): void {
    if (this.#hints.some((h) => h.fixed === link && h.res === res && h.state !== 'done')) return
    this.#hints.push({ res, turn: 0, copies: 0, state: 'new', at: this.#now, wait: null, to: null, fixed: link })
    this.#poke()
  }

  #emit(res: Resource, e: OpenEvent): void {
    if (res.told) return
    if (e.kind !== 'reached') res.told = true
    for (const fn of res.listeners) fn(e)
  }

  /** Tells each open whose hint and `#sessions`' are both answered (`open.2`'s half). */
  #tellLearned(): void {
    const sessions = this.#resources.get(SESSIONS)
    if (sessions === undefined || !sessions.learned) return
    for (const res of this.#resources.values()) if (res.learned && res.name !== SESSIONS) this.#emit(res, { kind: 'learned' })
  }

  /** Takes a check's answer: the resource id, its incarnation, the layout and the leaders. */
  #learn(res: Resource, check: CheckAnswer): void {
    res.id = check.resource
    res.incarnation = check.incarnation
    if (res.routes === null) {
      res.routes = new Routes(check)
      // An attempt made before its resource's routes waits for them, new: the lease's register,
      // made beside `#sessions`' hint (2.19 pick 3), is the one so far. It goes at the next drain.
      if (this.#open.some((a) => a.resource === res.name && a.state === 'new')) this.#poke()
    } else {
      const was = this.#leaders(res)
      res.routes.learn(check)
      this.#newLeader(res, was)
    }
  }

  /** The leader of `a`'s group as `res`'s routes hold it now, or null. */
  #heldLeader(res: Resource | undefined, a: Attempt): string | null {
    const routes = res?.routes
    return routes === undefined || routes === null || a.slot === null ? null : routes.leader(routes.groupOf(a.slot))
  }

  /** Off the line, while a copy waits out `NOT_NOW_MS`: each group's leader as `res`'s routes hold it. */
  #leaders(res: Resource): Map<number, string | null> | null {
    const routes = res.routes
    if (this.#line !== null || routes === null || this.#notNowWaits.size === 0) return null
    return new Map(routes.groups().map((g) => [g, routes.leader(g)]))
  }

  /**
   * Off the line, each copy of `res` that waits out `NOT_NOW_MS` goes at once when its routes
   * now know a leader of its group other than the one they held in `was` (2.4, "The wait after
   * not now"): the client's sign of a leader change, as a kind 3 item is the line's.
   */
  #newLeader(res: Resource, was: Map<number, string | null> | null): void {
    const routes = res.routes
    if (was === null || routes === null) return
    let any = false
    for (const a of this.#notNowWaits) {
      if (a.state !== 'again') {
        this.#notNowWaits.delete(a)
        continue
      }
      if (a.resource !== res.name || a.slot === null) continue
      const group = routes.groupOf(a.slot)
      const leader = routes.leader(group)
      if (leader === null || leader === was.get(group)) continue
      this.#notNowWaits.delete(a)
      a.at = this.#now
      any = true
    }
    if (any) this.#poke()
  }

  // ---- Issue (2.3, 2.6) ----

  /**
   * A write at issue: its options, its key and its checks, one encode, then its number and its
   * attempt (2.3). Gives its handle; a FeroError when a check at issue refuses it, so a verb's
   * handle rejects and an assignment throws (pick 21 of section 0); or, for a deriver's `from`,
   * what the deriver's hook gives (pick 14). `given` is a caller-supplied stream and its number
   * (pick 19); a session's number is taken here, and so is one for a stream given with no number
   * (a server's run stream: the server page's 2.9, as built at S7b). `assign`: an assignment made
   * it, so no one reads its handle.
   */
  write(at: Resource | Holder, steps: readonly unknown[], type: 'update' | 'remove', value: unknown, opts: unknown,
    given?: { stream: Stream, number?: bigint }, told?: Told, assign = false): unknown {
    const { res, holder } = whose(at)
    const name = res.name
    if (res.destroyed || holder?.closed === true) return refused('destroyed', name, { detail: 'a write on a destroyed handle' })
    const plain = this.#methodsOnly(res, false)
    if (plain !== null) return plain
    if (type === 'update' && typeof value === 'function' && !isLens(value)) {
      // An app's set(fn) (spec/SURFACE.md 5.10 picks 3 to 7). A caller's stream, the lease's
      // write and the line take none: a handler's reads are A9's.
      if (given !== undefined || told !== undefined || this.#line !== null) {
        return refused('bad-arg', name, { detail: 'set(fn)', hint: 'Set a value: set(fn) is not built yet.' })
      }
      return this.#setFn(res, holder, steps, value as (now: unknown) => unknown, opts, assign)
    }
    // A field write's ttl or while is field-ttl (`field-records.2`; spec/SURFACE.md 5.8 pick 10).
    const o = optsOf(name, opts, steps.length > depthOf(name))
    if (o instanceof FeroError) return o
    const ttl = o.ttl
    if (ttl !== undefined && type === 'remove') return refused('bad-arg', name, { detail: 'a ttl on a remove', hint: 'Leave ttl out of a remove: a ttl is a row\'s, given with its set.' })
    const guard = guardOf(name, o.cond)
    if (guard instanceof FeroError) return guard
    const hook = hookOf(o.from)
    if (o.from !== undefined && hook === null) {
      return refused('bad-arg', name, { detail: 'a from that is not a running deriver\'s', hint: 'Leave from out: only a running deriver\'s write carries it.' })
    }
    // An op as the set's whole value: its kind and bounds, its operand the change's value (op.ts).
    const made = type === 'update' ? opAtIssue(name, value) : null
    if (made instanceof FeroError) return made
    const set = made === null ? value : made.operand
    const key = keyAtIssue(name, steps, { type, value: set })
    if (key instanceof FeroError) return key
    // A merge on a row's lens only (spec/SURFACE.md 5.9, what changed, item 1).
    const merged = mergeAtIssue(name, made, key.path.length > 0, false)
    if (merged !== null) return merged
    // A merge makes field records, so its ttl is a field's (spec/SURFACE.md 5.13 picks 9 and 12).
    const tied = ttlOnMerge(name, made, ttl, key.text)
    if (tied !== null) return tied
    const stream = given?.stream ?? this.session
    const change: Change = { type, rows: key.rows, path: key.path, at: null, value: type === 'remove' ? undefined : set }
    const op = made?.op
    // Only a deriver's e carries a hook, so the write it takes is marked, encoded once here (2.15 pick 3).
    const marked = hook !== null || stream.mark
    const body = encodeWrite(name, key, change, guard, marked, this.tally, op, ttl)
    if (body instanceof FeroError) return body
    if (hook !== null) return hook({ resource: name, rows: key.rows, path: key.path, text: key.text, change, guard, ...(op === undefined ? {} : { op }), ...(ttl === undefined ? {} : { ttl }), body })
    // An app's write counts in the queue; a marked one, the lease's and the line's do not.
    const counted = !marked && this.#counts(res)
    const full = counted ? this.#full(name, key.text, body.bytes.length) : null
    if (full !== null) return full
    const slot = slotOfStep(key.rows[0] as Step)
    const again = (): typeof body => {
      const b = encodeWrite(name, key, change, guard, marked, this.tally, op, ttl)
      return b instanceof FeroError ? body : b
    }
    return this.#issue(res, holder, 'write', stream, slot, given?.number, marked, body, again, [], [], key.text, told, undefined, counted)
  }

  /**
   * A touch at issue (`judged-writes.5`; spec/SURFACE.md 5.13 picks 7 and 12): `touch({ ttl, if })`
   * on a row's lens, or `f.touch([k], opts)`. It sets the row's end anew from its `ttl` and keeps
   * its value: an update of the whole row whose value is `undefined`, with op kind 6 and the ttl,
   * which the leader logs as a set of the row's value at the log end. Checked as a write is, then
   * its number and its attempt, answered as a set is. A FeroError when a check refuses it: a field
   * (`bad-path`: a touch is a row's verb), no `ttl` (`bad-arg`: no record holds the ttl a row was
   * given, only its end; 7.3 item 26), `lease` (A9's), and any option a write does not take.
   */
  touch(at: Resource | Holder, steps: readonly unknown[], opts: unknown): unknown {
    const { res, holder } = whose(at)
    const name = res.name
    if (res.destroyed || holder?.closed === true) return refused('destroyed', name, { detail: 'a touch on a destroyed handle' })
    const plain = this.#methodsOnly(res, false)
    if (plain !== null) return plain
    if (steps.length > depthOf(name)) {
      return refused('bad-path', name, { key: steps.map(String), detail: 'touch() on a field', hint: 'Touch the row: a ttl is a row\'s, so a field has no touch.' })
    }
    if (opts !== undefined && opts !== null && typeof opts === 'object' && Object.hasOwn(opts, 'lease')) {
      return refused('bad-arg', name, { detail: 'a touch with a lease', hint: 'Leave lease out: a lease is not built yet.' })
    }
    const o = optsOf(name, opts)
    if (o instanceof FeroError) return o
    if (o.from !== undefined) return refused('bad-arg', name, { detail: 'a from on a touch', hint: 'Leave from out: a touch carries no mark.' })
    const ttl = o.ttl
    if (ttl === undefined) {
      return refused('bad-arg', name, { detail: 'touch() with no ttl', hint: 'Give the row\'s new ttl: touch({ ttl: \'30s\' }).' })
    }
    const guard = guardOf(name, o.cond)
    if (guard instanceof FeroError) return guard
    const key = keyAtIssue(name, steps, { type: 'update', value: undefined })
    if (key instanceof FeroError) return key
    const change: Change = { type: 'update', rows: key.rows, path: [], at: null, value: undefined }
    const op: Op = { kind: 'touch' }
    const body = encodeWrite(name, key, change, guard, false, this.tally, op, ttl)
    if (body instanceof FeroError) return body
    const counted = this.#counts(res)
    const full = counted ? this.#full(name, key.text, body.bytes.length) : null
    if (full !== null) return full
    const slot = slotOfStep(key.rows[0] as Step)
    const again = (): typeof body => {
      const b = encodeWrite(name, key, change, guard, false, this.tally, op, ttl)
      return b instanceof FeroError ? body : b
    }
    return this.#issue(res, holder, 'write', this.session, slot, undefined, false, body, again, [], [], key.text, undefined, undefined, counted)
  }

  /** Whether a write to `res` counts in the queue (`write-surface.12`): an app's, on a client, not fero's own. */
  #counts(res: Resource): boolean { return this.#line === null && res.name !== SESSIONS }

  /**
   * `backpressure` for a write of `bytes` while 512 writes wait, or when it would take their
   * bytes past 64 MiB (`write-surface.12`; spec/SURFACE.md 5.10 pick 8); else null. Nothing is
   * sent and no number taken.
   */
  #full(name: string, key: readonly string[] | undefined, bytes: number): FeroError | null {
    // Off, there is no limit.
    if (!rule('write-surface.12', () => this.#queued >= QUEUE_MOST || this.#queueBytes + bytes > QUEUE_BYTES, false)) return null
    const detail = this.#queued >= QUEUE_MOST ? `${QUEUE_MOST} writes wait for their answers` : 'the writes that wait for their answers would pass 64 MiB'
    return refused('backpressure', name, { ...(key === undefined ? {} : { key }), retryAfter: NOT_NOW_MS, detail })
  }

  /**
   * `methods-only` for a client's plain write (`write-surface.14`), or bare mark (`mark`,
   * `write-surface.15`), to a resource whose method table is known and not empty: its hint lists
   * the methods (spec/SURFACE.md 5.10 pick 9). Never on the line: a server's own write is its
   * handler's. Null when it goes.
   */
  #methodsOnly(res: Resource, mark: boolean): FeroError | null {
    if (this.#line !== null || res.methods.length === 0) return null
    // Off, the write goes.
    const on = mark ? rule('write-surface.15', () => true, false) : rule('write-surface.14', () => true, false)
    if (!on) return null
    return refused('methods-only', res.name, {
      detail: mark ? 'a bare mark on a resource written through its methods' : 'a write on a resource written through its methods',
      hint: `Call one of its methods: ${res.methods.join(', ')}.`,
    })
  }

  /**
   * `set(fn)` at issue (spec/SURFACE.md 5.10 picks 3 to 7; setfn.ts): its options and its key
   * checked here, a FeroError when they refuse it; else its handle, and its first read. Each try
   * reads as `get({ version: true })` does, calls `fn` and writes through `write`, guarded by
   * what it read, so a write of it is checked and counted as a set's. An assignment's has no
   * reader, so what ends it refused goes to the fault printer instead (`fault.1`).
   */
  #setFn(res: Resource, holder: Holder | null, steps: readonly unknown[], fn: (now: unknown) => unknown, opts: unknown,
    assign: boolean): Handle<unknown> | FeroError {
    const name = res.name
    const bad = setFnOpts(name, opts, steps.length > depthOf(name))
    if (bad !== null) return bad
    const key = keyAtIssue(name, steps, { type: 'update', value: undefined })
    if (key instanceof FeroError) return key
    // A lens's steps are text; a number step names no row a client reads (7.2 item 4).
    if (![...key.rows, ...key.path].every((s) => typeof s === 'string')) return refused('invalid-key', name, { key: key.text, detail: 'a number step in set(fn)' })
    // A full queue refuses it here, before its first read, with nothing sent and `fn` not called
    // (`write-surface.12`; spec/SURFACE.md 5.10 pick 8): its first write's bytes are not known
    // yet, so they count as none. Each of its writes is checked again as it is issued.
    const full = this.#counts(res) ? this.#full(name, key.text, 0) : null
    if (full !== null) return full
    const rows = key.rows as string[]
    const path = key.path as string[]
    const row = rows[0] as string
    const slot = slotOfStep(row)
    const at = holder ?? res
    const handle = new Handle<unknown>(name)
    this.#setFns++
    runSetFn(name, key.text, path.length > 0, fn, {
      read: () => {
        if (res.destroyed || holder?.closed === true) return Promise.reject(refused('destroyed', name, { key: key.text, detail: 'set(fn) on a destroyed handle' }))
        return this.reads.get(this.#net, res, rows, path, true)
      },
      wait: (current, go, stop) => {
        const held = this.reads.heldAt(name, slot, row)
        if (held === null || (held.at !== null && atOrPast(held.at, current))) return false
        this.#later.push({ res: name, holder, slot, key: row, at: current, go, stop })
        return true
      },
      write: (value, cond, told) => {
        const w = this.write(at, [...rows, ...path], 'update', value, { if: cond }, undefined, told)
        return w instanceof FeroError ? w : null
      },
      over: () => { this.#setFns-- },
      print: (where, e) => { this.#net.print(where, e) },
    }, handle, assign)
    return handle
  }

  /**
   * A write the deriver's hook took (pick 14), issued later on a deriver's stream with its number
   * (2.15 pick 3). Its checks were made at the hook, where `fn` wrote, and its bytes, marked, were
   * encoded there once: they go as they are, so a write that waited behind a join sends what `fn`
   * handed in then, not what its value holds now (`write-surface.2`).
   */
  writeGiven(at: Resource | Holder, w: Issued, given: { stream: Stream, number: bigint }): Handle<Ack> | FeroError {
    const { res, holder } = whose(at)
    const name = res.name
    if (w.resource !== name) throw new RangeError(`fero: a write to ${w.resource} issued on ${name}`)
    if (!given.stream.mark) throw new RangeError('fero: a write the hook took goes on a deriver\'s stream, bit 63 set')
    const body = w.body
    if (body.kind !== 'item' || !body.marked) throw new RangeError('fero: a write the hook took, encoded marked')
    if (res.destroyed || holder?.closed === true) return refused('destroyed', name, { detail: 'a write on a destroyed handle' })
    const key = { rows: w.rows, path: w.path, text: w.text }
    const marked = true
    const again = (): Attempt['body'] => {
      const b = encodeWrite(name, key, w.change, w.guard, marked, this.tally, w.op, w.ttl)
      return b instanceof FeroError ? body : b
    }
    const slot = slotOfStep(w.rows[0] as Step)
    return this.#issue(res, holder, 'write', given.stream, slot, given.number, marked, body, again, [], [], key.text) as Handle<Ack>
  }

  /**
   * A batch at issue (spec/SURFACE.md 5.8 picks 1 and 9; batch.ts): its checks, then, for two
   * items or more, one attempt of one number whose body holds every item, answered `Ack[]` in
   * the items' order. A list of no item answers `[]` and sends nothing; a list of one goes as
   * that one write, answered `[ack]`. A FeroError when a check at issue refuses it. `given` is a
   * stream a caller gives with no number (a server's run stream), as a write's.
   */
  batch(at: Resource | Holder, writes: unknown, opts: unknown, given?: { stream: Stream }): Handle<Ack[]> | FeroError {
    const { res, holder } = whose(at)
    const name = res.name
    if (res.destroyed || holder?.closed === true) return refused('destroyed', name, { detail: 'a batch on a destroyed handle' })
    const plain = this.#methodsOnly(res, false)
    if (plain !== null) return plain
    const stream = given?.stream ?? this.session
    // A batch takes no mark (`srchi-marks.15`), and a deriver's stream marks every write it carries.
    if (stream.mark) throw new RangeError('fero: a batch goes on a stream with no mark')
    const b = batchAtIssue(name, writes, opts)
    if (b instanceof FeroError) return b
    const first = b.items[0]
    if (first === undefined) return ended<Ack[]>(name, true, [])
    const slot = slotOfStep(first.key.rows[0] as Step)
    const keys = b.items.map((i) => i.key.text)
    if (b.body === null) {
      // One item: the one write it is, its Ack the batch's one.
      const body = encodeWrite(name, first.key, first.change, first.guard, false, this.tally, first.op, first.ttl)
      if (body instanceof FeroError) return body
      const full = this.#counts(res) ? this.#full(name, undefined, body.bytes.length) : null
      if (full !== null) return full
      const again = (): typeof body => {
        const e = encodeWrite(name, first.key, first.change, first.guard, false, this.tally, first.op, first.ttl)
        return e instanceof FeroError ? body : e
      }
      return this.#issue(res, holder, 'write', stream, slot, undefined, false, body, again, [], [], first.key.text, undefined, keys, this.#counts(res)) as Handle<Ack[]>
    }
    this.tally.encodes++
    const body = b.body
    const full = this.#counts(res) ? this.#full(name, undefined, body.bytes.length) : null
    if (full !== null) return full
    const items = b.items
    const again = (): typeof body => {
      try {
        this.tally.encodes++
        return encodeItems(items)
      } catch (e) {
        if (e instanceof Refused) return body
        throw e
      }
    }
    return this.#issue(res, holder, 'write', stream, slot, undefined, false, body, again, [], [], first.key.text, undefined, keys, this.#counts(res)) as Handle<Ack[]>
  }

  /**
   * A room write at issue (spec/SURFACE.md 5.9; room.ts): `room.set(rows, opts)`, `type`
   * update, or `room.remove(opts)`, remove, on the room `steps`, its one step. Its checks and
   * one encode, then its number and its attempt, answered one `Ack` of key `[room]`. A FeroError
   * when a check at issue refuses it. `given` is a stream a caller gives (a server's run stream),
   * with no number, as a write's.
   */
  room(at: Resource | Holder, steps: readonly unknown[], type: 'update' | 'remove', rows: unknown, opts: unknown, given?: { stream: Stream }): Handle<Ack> | FeroError {
    const { res, holder } = whose(at)
    const name = res.name
    if (res.destroyed || holder?.closed === true) return refused('destroyed', name, { detail: 'a write on a destroyed handle' })
    const stream = given?.stream ?? this.session
    // A room write takes no mark (`srchi-marks.15`), and a deriver's stream marks every write it carries.
    if (stream.mark) throw new RangeError('fero: a room write goes on a stream with no mark')
    const r = roomAtIssue(name, steps, type, rows, opts, this.tally)
    if (r instanceof FeroError) return r
    const body = r.body
    const again = (): typeof body => {
      const b = roomAtIssue(name, steps, type, rows, undefined, this.tally)
      return b instanceof FeroError ? body : b.body
    }
    const slot = slotOfStep(r.key.rows[0] as Step)
    return this.#issue(res, holder, 'write', stream, slot, undefined, false, body, again, [], [], r.key.text) as Handle<Ack>
  }

  /** A deriver's bare mark (SHAPES 7.5 field 14) of its output slot `slot`, on its stream. */
  mark(at: Resource | Holder, stream: Stream, slot: number, number: bigint): Handle<Ack> | FeroError {
    const { res, holder } = whose(at)
    if (res.destroyed || holder?.closed === true) return refused('destroyed', res.name, { detail: 'a mark on a destroyed handle' })
    const plain = this.#methodsOnly(res, true)
    if (plain !== null) return plain
    if (!stream.mark) throw new RangeError('fero: a bare mark goes on a deriver\'s stream, bit 63 set')
    if (!(Number.isInteger(slot) && slot >= 0 && slot < SLOTS)) throw new RangeError(`fero: an output slot below 4,096, not ${slot}`)
    const body = encodeMark(res.name, slot, this.tally)
    if (body instanceof FeroError) return body
    const again = (): typeof body => {
      const b = encodeMark(res.name, slot, this.tally)
      return b instanceof FeroError ? body : b
    }
    return this.#issue(res, holder, 'mark', stream, slot, number, true, body, again, [], [], []) as Handle<Ack>
  }

  /**
   * A method call at issue (2.6): its options, its path, its one encode, then its number in the
   * session's stream, or none on the root. Gives its handle, or a FeroError when a check at issue
   * refuses it. `opts` is the call's second argument: no option is built yet, so any is refused
   * (`callOpts`). `stream` is the session's but for a server's run stream (the server page's 2.9,
   * as built at S7b).
   */
  call(at: Resource | Holder, steps: readonly unknown[], method: string, arg: unknown, opts: unknown, stream: Stream = this.session): Handle<unknown> | FeroError {
    const { res, holder } = whose(at)
    const name = res.name
    if (res.destroyed || holder?.closed === true) return refused('destroyed', name, { detail: 'a call on a destroyed handle' })
    let rows: Step[] = []
    let path: Step[] = []
    let text: string[] = []
    if (steps.length > 0) {
      const key = keyAtIssue(name, steps, { type: 'remove', value: undefined })
      if (key instanceof FeroError) return key
      rows = key.rows
      path = key.path
      text = key.text
    }
    // Its options: none is built yet, so any is refused here, and nothing is sent (2.11).
    const badOpts = callOpts(name, text, opts)
    if (badOpts !== null) return badOpts
    // A step the codec cannot put (one with no UTF-8 form) is refused here, never thrown.
    let pathBytes: number
    try {
      pathBytes = stepBytes(rows, path)
    } catch (e) {
      if (!(e instanceof Refused)) throw e
      return refused('unencodable', name, { key: text, detail: e.message })
    }
    const body = encodeCall(name, text, pathBytes, method, arg, this.tally)
    if (body instanceof FeroError) return body
    const again = (): typeof body => {
      const b = encodeCall(name, text, pathBytes, method, arg, this.tally)
      return b instanceof FeroError ? body : b
    }
    const slot = rows.length === 0 ? null : slotOfStep(rows[0] as Step)
    return this.#issue(res, holder, 'call', stream, slot, undefined, false, body, again, rows, path, text) as Handle<unknown>
  }

  #issue(res: Resource, holder: Holder | null, kind: Attempt['kind'], stream: Stream, slot: number | null, given: bigint | undefined, marked: boolean,
    body: Attempt['body'], again: Attempt['again'], rows: Step[], path: Step[], key: readonly string[], told?: Told, items?: readonly (readonly string[])[],
    counted = false): Handle<unknown> {
    // Another client's stream keeps its ids apart from that client's alone, and its new life
    // would end none of this client's attempts: refused here, before any state changes.
    if (!this.#mine.has(stream)) throw new RangeError('fero: a stream this client did not make; take one from its stream()')
    // A call id is a JavaScript number, so a life's ids end below 2^53: refused here, never in a drain.
    if (stream.calls >= 2 ** 53 - 1) throw new RangeError('fero: a stream\'s call ids end below 2^53 in one life; a caller\'s stream takes a new life')
    let number = 0n
    if (slot !== null) {
      if (given === undefined) number = stream.take(res.name, slot)
      else {
        stream.give(res.name, slot, given)
        number = given
      }
    }
    const handle = new Handle<unknown>(res.name)
    const call = ++stream.calls
    const a: Attempt = {
      kind, stream, slot, number, call, life: stream.life, marked, body, again, rows, path, key,
      ...(items === undefined ? {} : { items }),
      name: { stream: stream.id, call },
      resource: res.name, holder, made: this.#now, queued: counted ? body.bytes.length : -1, copies: 0, state: 'new', at: this.#now, wait: null, left: false, clear: false, unsure: false, last: null, turn: 0,
      end: (ok, value) => {
        handle.end(ok, value)
        told?.(ok, value)
      },
    }
    this.#open.push(a)
    // An app's write waits in the queue until its answer (`write-surface.12`).
    if (counted) {
      this.#queued++
      this.#queueBytes += body.bytes.length
    }
    this.#poke()
    return handle
  }

  /**
   * `connect()` on the root or at `steps` (2.9; 2.14 picks 13 and 14): its handle. Its arguments
   * and its key are checked at issue, and a refusal throws there (2.11).
   */
  connect(at: Resource | Holder, steps: readonly unknown[], args: readonly unknown[]): unknown {
    const { res, holder } = whose(at)
    const name = res.name
    if (res.destroyed || holder?.closed === true) throw refused('destroyed', name, { detail: 'connect() on a destroyed handle' })
    const fn = callbackOf(name, args)
    if (fn instanceof FeroError) throw fn
    const key = this.#readKey(name, steps)
    if (key instanceof FeroError) throw key
    return this.reads.connect(this.#net, res, key.rows, key.path, fn)
  }

  /** `get()` on the root or at `steps` (2.14 pick 15): a promise of the value. */
  get(at: Resource | Holder, steps: readonly unknown[], args: readonly unknown[]): Promise<unknown> {
    const { res, holder } = whose(at)
    const name = res.name
    if (res.destroyed || holder?.closed === true) return Promise.reject(refused('destroyed', name, { detail: 'get() on a destroyed handle' }))
    const opts = getArgs(name, args, steps.length === 0)
    if (opts instanceof FeroError) return Promise.reject(opts)
    const key = this.#readKey(name, steps)
    if (key instanceof FeroError) return Promise.reject(key)
    return this.reads.get(this.#net, res, key.rows, key.path, opts.version)
  }

  /** A read's key: none on the root; else a row and a path, checked as a write's key is. */
  #readKey(name: string, steps: readonly unknown[]): { rows: string[], path: string[] } | FeroError {
    if (steps.length === 0) return { rows: [], path: [] }
    const key = keyAtIssue(name, steps, { type: 'remove', value: undefined })
    if (key instanceof FeroError) return key
    // A lens's steps are text; a number step names no row a client reads (7.2 item 4).
    if (![...key.rows, ...key.path].every((s) => typeof s === 'string')) {
      return refused('invalid-key', name, { key: key.text, detail: 'a number step in a read' })
    }
    return { rows: key.rows as string[], path: key.path as string[] }
  }

  /**
   * A caller-supplied stream (pick 19): its caller names its id and gives its numbers. With
   * `given` false the client numbers it as a session's (a server's run stream: the server page's
   * 2.9, as built at S7b).
   */
  stream(id: bigint, given = true): Stream { return this.#own(new Stream(id, given)) }

  /**
   * Takes `s` as one of this client's streams: at its new life, its old life's open attempts end.
   * One id is held by one stream at a time, so no two attempts of the client share an attempt's
   * text, the stream and the call id (SHAPES 2; V5-49 item 2).
   */
  #own(s: Stream): Stream {
    if (this.#ids.has(s.id)) throw new RangeError(`fero: stream ${streamHex(s.id)} is held by another stream of this client`)
    this.#ids.add(s.id)
    this.#mine.add(s)
    s.onId = (next) => {
      if (next === s.id) return
      if (this.#ids.has(next)) throw new RangeError(`fero: stream ${streamHex(next)} is held by a stream of this client; a new life takes a new id`)
      this.#ids.delete(s.id)
      this.#ids.add(next)
    }
    s.onLife = () => this.#oldLives()
    return s
  }

  /**
   * Ends each open attempt of a stream's old life `unknown` (2.7), outcome `unknown` once a copy
   * left and `refused` before. Its number is the old life's, forgotten, so it is no hole.
   */
  #oldLives(): void {
    for (const a of this.#open) {
      if (a.state === 'done' || a.life === a.stream.life) continue
      this.#end(a, false, new FeroError({ code: 'unknown', outcome: a.left ? 'unknown' : 'refused', resource: a.resource, key: keyOf(a), attempt: a.name, detail: 'its stream began a new life' }), false)
    }
  }

  // ---- The lease (2.7, 2.19) ----

  /**
   * The lease starts again: its register, of a session never registered before, so a session
   * this client registered once is never written alive again after it may have lapsed (C7's
   * review): a destroy and a new first open, or a register that got no `done`, take a new one.
   */
  #leaseRegister(): void {
    if (this.#leaseSession === this.session.id) this.#newSession()
    this.#leaseSession = this.session.id
    this.#leaseWrite((this.#lease as Lease).start())
  }

  /**
   * A new session, which every later attempt takes. The old stream stays, with its id, numbers
   * and holes, while an attempt of it is open, and is let go after (2.19 pick 5). Gives the old.
   */
  #newSession(): Stream {
    const old = this.session
    this.session = this.#own(new Stream(sessionId(), false))
    this.#past.push(old)
    return old
  }

  /**
   * Writes the lease row of the session now in `#sessions`: the register, a plain write, or a
   * renew, guarded by the version of the last `done` (2.19 picks 2 to 4). One is out at a time,
   * and it ends before the lease writes again: a lapse comes at its own end, and a destroy ends
   * it (C7's review).
   */
  #leaseWrite(w: LeaseWrite): void {
    const lease = this.#lease as Lease
    const sessions = this.#resources.get(SESSIONS)
    if (sessions === undefined) {
      lease.failed(this.#now)
      return
    }
    const told: Told = (ok, value) => {
      if (ok) {
        lease.done((value as Ack).version, this.#now)
        return
      }
      // A renew of the session now answered `conflict`: its lapse has committed (pick 5). Any
      // other end goes on a span later (C7's review).
      if (w.count > 0 && value instanceof FeroError && value.code === 'conflict') this.#lapse()
      else lease.failed(this.#now)
    }
    const opts = w.version === null ? undefined : { if: { version: w.version } }
    const h = this.write(sessions, [leaseKey(this.session.id)], 'update', w.count, opts, undefined, told)
    if (h instanceof FeroError) lease.failed(this.#now)
    else this.#leaseWrites++
  }

  /** How many stream ids the client holds apart, past sessions not yet let go among them (2.19 pick 5). */
  get streamIds(): number { return this.#ids.size }

  /** The lease's writes issued so far (2.19 pick 10): each an attempt, encoded once as any. */
  get leaseWrites(): number { return this.#leaseWrites }

  /**
   * The session lapsed (2.19 pick 5): a new session at once, which every later attempt takes,
   * and its register. The old stream keeps its id and numbers while an attempt of it is open:
   * each goes on to its group's own answer, `done` or `lapsed` (V5-54).
   */
  #lapse(): void {
    const old = this.#newSession()
    // Off, each open attempt of the old session ends `unknown`, as before V5-54.
    if (!rule('client-sessions.5', () => true, false)) {
      for (const a of this.#open) {
        if (a.state === 'done' || a.stream !== old) continue
        this.#end(a, false, new FeroError({ code: 'unknown', outcome: a.left ? 'unknown' : 'refused', resource: a.resource, key: keyOf(a), attempt: a.name, detail: 'its session lapsed' }), false)
      }
    }
    this.#leaseRegister()
  }

  // ---- Handles and destroy (`open.6`'s half) ----

  /** A new handle of `res`, as an open gives one. */
  hold(res: Resource): Holder {
    res.handles++
    return { res, closed: false }
  }

  /**
   * Answers the writes and calls in flight of handle `h` `destroyed` (pick 6): outcome `unknown`
   * once a copy left, `refused` before; each number is a hole. At the resource's last handle,
   * every attempt of the resource still in flight, any handle's or none's.
   */
  answerDestroyed(h: Holder): void {
    if (h.closed) return
    const last = h.res.handles <= 1
    for (const a of this.#open) {
      if (a.state === 'done' || !(a.holder === h || (last && a.resource === h.res.name))) continue
      const error = new FeroError({ code: 'destroyed', outcome: a.left ? 'unknown' : 'refused', resource: a.resource, key: keyOf(a), attempt: a.name, detail: 'destroy() while it was in flight' })
      this.#end(a, false, error, true)
    }
    // A set(fn) waiting to read again: none of its writes is out, so it ends refused.
    const stopped = this.#later.filter((w) => w.holder === h || (last && w.res === h.res.name))
    this.#later = this.#later.filter((w) => !stopped.includes(w))
    for (const w of stopped) w.stop(refused('destroyed', w.res, { key: [w.key], detail: 'destroy() while set(fn) waited to read again' }))
  }

  /**
   * Closes handle `h` alone: a later write on it is refused `destroyed` at issue. The resource
   * ends at its last handle (`open.6`). Gives whether `h` was open.
   */
  release(h: Holder): boolean {
    if (h.closed) return false
    h.closed = true
    h.res.handles--
    if (h.res.handles <= 0) this.destroy(h.res)
    return true
  }

  /**
   * Ends a resource: a later write on it is refused `destroyed` at issue. A link is shared
   * (`links.1`), so the links close only when the last resource ends; then `#sessions` is
   * forgotten too, and the next open starts again as the first did (2.2 step 4). Gives whether
   * it was open.
   */
  destroy(res: Resource): boolean {
    if (res.destroyed) return false
    this.reads.destroyed(this.#net, res)
    res.destroyed = true
    this.#resources.delete(res.name)
    this.#hints = this.#hints.filter((h) => h.res !== res)
    this.#emit(res, { kind: 'failed', error: refused('destroyed', res.name, { detail: 'destroy() before the open resolved' }) })
    if ([...this.#resources.keys()].every((n) => n === SESSIONS)) {
      this.#resources.delete(SESSIONS)
      // The lease stops with `#sessions` (2.19 pick 9); the next first open starts it again, for
      // a new session. A lease write still out ends `destroyed`, as an app's does at its
      // resource's last handle, since its links go now (C7's review).
      this.#lease?.stop()
      for (const a of this.#open) {
        if (a.state === 'done' || a.resource !== SESSIONS) continue
        this.#end(a, false, new FeroError({ code: 'destroyed', outcome: a.left ? 'unknown' : 'refused', resource: a.resource, key: keyOf(a), attempt: a.name, detail: 'destroy() while it was in flight' }), true)
      }
      this.#hints = []
      for (const link of this.#links.values()) {
        // The line never closes: it is no socket.
        if (link === this.#line) continue
        link.state = 'closed'
        link.forget()
        this.#close.push({ link: link.id })
      }
      this.#links.clear()
      this.#byAddress.clear()
      if (this.#line !== null) {
        this.#links.set(this.#line.id, this.#line)
        this.#byAddress.set(LINE, this.#line)
      }
      this.#poke()
    }
    return true
  }

  // ---- The driver's inputs ----

  /** A link the driver dialed is up: what waits on it, and its HELLO, go at the next drain. */
  up(id: number): void {
    const link = this.#links.get(id)
    if (link === undefined || link.state !== 'dialing') return
    link.state = 'up'
    for (const x of [...this.#hints, ...this.#open]) {
      if (x.state !== 'wait' || x.wait !== id) continue
      x.state = 'again'
      x.at = this.#now
      x.wait = null
    }
    this.#poke()
  }

  /** A link is down: each ask on it is lost, and goes again by 2.4's last row. */
  down(id: number): void {
    const link = this.#links.get(id)
    if (link === undefined) return
    this.#lose(link)
  }

  /** A frame from the server on link `id`. */
  deliver(id: number, bytes: Uint8Array): void {
    const link = this.#links.get(id)
    if (link === undefined || link.state === 'closed') return
    try {
      for (const m of link.read(bytes)) this.#message(link, m)
    } catch (e) {
      this.#fault(link.id, e)
      this.#close.push({ link: link.id })
      this.#lose(link)
      this.#poke()
    }
  }

  /**
   * Whether app code waits on this client: an open neither resolved nor refused, a write or a
   * call not ended, a write's `done` held for a selection, a `get()` with no answer, or a
   * `connect()` link not ended. The lease's own writes in `#sessions` are no wait. A live shell
   * holds its process while it is true (spec/SHELL.md 2.12, "A client started before its
   * servers" and "An open `connect()` holds its process until it ends"). It changes nothing.
   */
  waits(): boolean {
    for (const res of this.#resources.values()) if (res.name !== SESSIONS && !res.told && !res.destroyed) return true
    for (const a of this.#open) if (a.state !== 'done' && a.resource !== SESSIONS) return true
    return this.#parked.length > 0 || this.#setFns > 0 || this.reads.waiting() || this.reads.watching()
  }

  /**
   * When the client next needs a tick, or null: its lease's next renew. A shell that ticks the
   * client only on a wake ticks it then too (the server page's 2.12, S5b's pick 11).
   */
  due(): number | null {
    let at = this.#lease?.due ?? null
    // The earliest copy waiting out a not-now wait (pick 13; 2.4).
    for (const a of this.#notNowWaits) {
      if (a.state !== 'again') this.#notNowWaits.delete(a)
      else if (at === null || a.at < at) at = a.at
    }
    return at
  }

  /**
   * On the line, every copy waiting out its line wait goes at once: the main thread saw a
   * leader change (a take's kind 3 item), so the wait's reason may have passed (pick 13).
   */
  resend(): void {
    let any = false
    for (const a of this.#notNowWaits) {
      if (a.state !== 'again') continue
      a.at = this.#now
      any = true
    }
    this.#notNowWaits.clear()
    if (any) this.#poke()
  }

  /** The client's time moves to `now`: deadlines pass, and what is due asks for a drain. */
  tick(now: number): void {
    if (now > this.#now) this.#now = now
    const due = this.#lease?.tick(this.#now) ?? null
    // A renew; or, where no register of the session got its `done`, a new session's register.
    if (due !== null) {
      if (due.version === null) this.#leaseRegister()
      else this.#leaseWrite(due)
    }
    for (const a of this.#open) {
      if (a.state === 'done') continue
      if (a.kind === 'call') {
        if (this.#now - a.made >= CALL_MS) this.#end(a, false, pastDeadline(a), true)
      } else if (!a.left && this.#now - a.made >= WRITE_MS) {
        this.#end(a, false, refused('timeout', a.resource, { key: keyOf(a), attempt: a.name, hint: NEVER_LEFT, detail: 'never sent within 10 s' }), true)
      }
    }
    if (this.#due()) this.#poke()
  }

  /** Whether a hint, an attempt or a subscription is due to go. */
  #due(): boolean {
    return this.#hints.some((h) => this.#hintDue(h)) || this.#open.some((a) => this.#attemptDue(a)) || this.reads.due(this.#now)
  }

  /** A hint is due when new, when its wait has passed, or when its copy out had no answer in the resend span. */
  #hintDue(h: Hint): boolean { return h.state === 'new' || ((h.state === 'again' || h.state === 'out') && h.at <= this.#now) }

  #attemptDue(a: Attempt): boolean {
    switch (a.state) {
      case 'new': return true
      case 'again': return a.at <= this.#now
      // A write's copy out with no answer goes again after the resend span, once it left.
      case 'out': return a.kind !== 'call' && a.left && a.at <= this.#now
      default: return false
    }
  }

  /** Asks the driver for a drain, once until it comes. */
  #poke(): void {
    if (this.#woken) return
    this.#woken = true
    this.#wake()
  }

  /**
   * The turn's output: what is due is put on its link, the subscriptions' `END`s and `SUB`s
   * first, then the hints and then the attempts in the order made; then each link that is up
   * seals its messages into its frame.
   */
  drain(): Drained {
    this.#woken = false
    this.reads.send(this.#net)
    for (const h of this.#hints) if (this.#hintDue(h)) this.#sendHint(h)
    for (const a of this.#open) if (this.#attemptDue(a)) this.#send(a)
    this.#hints = this.#hints.filter((h) => h.state !== 'done')
    this.#open = this.#open.filter((a) => a.state !== 'done')
    // A past session with no attempt open is let go (2.19 pick 5).
    if (this.#past.length > 0) {
      this.#past = this.#past.filter((st) => {
        if (this.#open.some((a) => a.stream === st)) return true
        this.#ids.delete(st.id)
        return false
      })
    }
    const out: Drained = { dial: this.#dial, frames: [], close: this.#close }
    this.#dial = []
    this.#close = []
    for (const link of this.#links.values()) {
      if (link.state !== 'up' || !link.waiting()) continue
      for (const bytes of link.seal()) {
        out.frames.push({ link: link.id, bytes })
        this.tally.frames++
      }
    }
    return out
  }

  // ---- Sending ----

  /** The link to `address`: the one there is, or a new one the driver is asked to dial; the line, on the line. */
  #linkTo(address: string): Link {
    if (this.#line !== null) return this.#line
    let link = this.#byAddress.get(address)
    if (link === undefined) {
      link = new Link(this.#nextLink++, address, this.project)
      this.#links.set(link.id, link)
      this.#byAddress.set(address, link)
      this.#dial.push({ link: link.id, address })
    }
    return link
  }

  /** Any server: a link that is up, else the resource's seeds, by `turn` (pick 16). */
  #anyUp(res: Resource, turn: number): string {
    for (const link of this.#links.values()) if (link.state === 'up') return link.address
    return res.seeds[turn % res.seeds.length] as string
  }

  #sendHint(h: Hint): void {
    const res = h.res
    if (h.fixed !== null && h.fixed.state === 'closed') {
      h.state = 'done'
      return
    }
    const link = h.fixed ?? this.#linkTo(h.to ?? res.seeds[h.turn % res.seeds.length] as string)
    if (link.state !== 'up') {
      h.state = 'wait'
      h.wait = link.id
      return
    }
    const head: Omit<AskHead, 'ask'> = {
      kind: 'hint', resource: ZERO16, check: { name: res.name, version: VERSION, incarnation: 0 },
      numbers: { stream: this.session.id, number: 0, floor: 0, before: 0 },
      copy: h.copies++, callId: 0, timeLeft: this.span, stage: 0, rows: [], path: [],
    }
    link.ask(head, null, { attempt: null, copy: head.copy, left: false, hint: h })
    link.checked.add(res.name)
    h.state = 'out'
    // With no answer in the resend span, field 9's, it goes again.
    h.at = this.#now + this.span
  }

  /**
   * Puts one copy of `a` on the link its routing names, with a fresh head; or, while that link
   * dials, leaves `a` waiting on it, with no copy put.
   */
  #send(a: Attempt): void {
    const res = this.#resources.get(a.resource)
    if (res === undefined || res.routes === null) return
    const routes = res.routes
    const group = a.slot === null ? null : routes.groupOf(a.slot)
    const any = (): string => this.#anyUp(res, a.turn)
    const address = a.kind === 'call'
      ? callTarget(group !== null, () => routes.target(group as number), any)
      : routes.target(group as number)
    const link = this.#linkTo(address)
    if (link.state !== 'up') {
      a.state = 'wait'
      a.wait = link.id
      return
    }
    // A copy before this one may have been taken unless its answer said it was not.
    if (a.copies > 0 && !a.clear) a.unsure = true
    a.clear = false
    const copy = a.copies++
    const head: Omit<AskHead, 'ask'> = {
      kind: a.kind === 'call' ? 'call' : 'write',
      resource: res.id,
      check: link.checked.has(res.name) ? null : { name: res.name, version: VERSION, incarnation: res.incarnation },
      numbers: this.#numbers(a),
      copy,
      // The call id, taken at issue: the same on every copy (SHAPES 7.5 field 19).
      callId: a.call,
      timeLeft: a.kind === 'call' ? Math.max(0, Math.floor(a.made + CALL_MS - this.#now)) : this.span,
      stage: 0,
      rows: a.rows.slice(),
      path: a.path.slice(),
    }
    link.ask(head, bodyOf(a.body, a.again), { attempt: a, copy, left: false, hint: null })
    link.checked.add(res.name)
    a.state = 'out'
    a.at = this.#now + this.span
  }

  /** A copy's stream and numbers (fields 5, 6, 7 and 10), worked out again for each copy. */
  #numbers(a: Attempt): AskNumbers {
    const s = a.stream
    if (a.slot === null) return { stream: s.id, number: 0, floor: 0, before: 0 }
    const floor = s.floor(a.resource, a.slot, a.number)
    const before = s.before(a.resource, a.slot, a.number)
    if (s.mark) return { mark: true, stream: s.id, number: a.number, floor, before }
    return { stream: s.id, number: Number(a.number), floor: Number(floor), before: Number(before) }
  }

  // ---- Reading ----

  #message(link: Link, m: Message): void {
    switch (m.verb) {
      case HELLO: {
        if (link === this.#line) throw new LinkFault('a HELLO on the line')
        if (link.peer !== null) throw new LinkFault('a second HELLO')
        const h = readHello(m.body)
        if (h.project !== this.project) throw new LinkFault(`a HELLO of the project ${h.project}`)
        if (h.role !== 'member') throw new LinkFault('a HELLO of a client')
        link.peer = h
        for (const s of link.asks.values()) if (s.hint !== null) this.#emit((s.hint as Hint).res, { kind: 'reached' })
        return
      }
      case ANSWER:
        if (link.peer === null && link !== this.#line) throw new LinkFault('an ANSWER before the server\'s HELLO')
        this.#answer(link, readAnswer(m.flags, m.body))
        return
      case SNAP: case DELTA: case END_VERB:
        if (link.peer === null) throw new LinkFault('a message of the live link before the server\'s HELLO')
        this.reads.message(this.#net, link, m)
        return
      case PING:
        if (link.peer === null) throw new LinkFault('a PING before the server\'s HELLO')
        readPing(m.flags, m.body)
        return
      default:
        throw new LinkFault(`a message of verb ${m.verb}, which this client does not read`)
    }
  }

  /** One answer, by 2.4's table. Only the latest copy's counts (`client-sessions.1`). */
  #answer(link: Link, ans: Answer): void {
    const sent = link.asks.get(ans.ask)
    if (sent === undefined) throw new LinkFault(`an answer to ask ${ans.ask}, not out on this link`)
    // An answer an ask cannot get closes the link (pick 9).
    if (ans.code === END || ans.code === STALE_ATTEMPT || ans.code === EMPTY) throw new LinkFault(`an answer of code ${ans.code} to an ask`)
    // A group with no member could take no ask: a layout that names one is a fault, never learned.
    const empty = ans.check?.groups.find((g) => g.members.length === 0)
    if (empty !== undefined) throw new LinkFault(`a check's answer whose group ${empty.number} has no member`)
    if (sent.attempt === null) {
      if (ans.code === DONE && ans.check === null) throw new LinkFault('a hint\'s done with no check')
      // Of fero's own codes (block 140) a hint takes no-leader, retry and moved: any other is a
      // fault, so none ends an open (pick 20).
      if (ans.code >= NO_LEADER && ans.code !== NO_LEADER && ans.code !== RETRY && ans.code !== MOVED) {
        throw new LinkFault(`a hint answered ${codeName(ans.code) ?? ans.code}`)
      }
      link.asks.delete(ans.ask)
      this.#hintAnswer(link, sent.hint as Hint, ans)
      return
    }
    const a = sent.attempt
    // A version rides a done answer to a write, but for a skipped one and a bare mark's (SHAPES 7.5 field 4).
    if (ans.code === DONE && a.kind === 'write' && ans.version === null && !ans.skipped) throw new LinkFault('a write\'s done with no version')
    if (ans.code === DONE && a.kind === 'mark' && ans.version !== null) throw new LinkFault('a bare mark\'s done with a version')
    // A batch's done carries its list, one version an item, or a repeat's nothing (spec/SURFACE.md 5.8 pick 2).
    const many = ans.code === DONE && a.items !== undefined && a.items.length > 1 ? a.items : null
    const acks = many === null ? null : acksOf(many, ans.result, (key, v, result) => new Ack(key, v, false, a.name, result))
    if (many !== null && acks === null) throw new LinkFault('a batch\'s done whose list is not one version an item')
    link.asks.delete(ans.ask)
    const res = this.#resources.get(a.resource)
    // The leader this copy's group had before the answer's check is learned: a copy refused not
    // now with a check that names another goes at once (2.4), as the copies already waiting do.
    const held = this.#heldLeader(res, a)
    if (ans.check !== null && res !== undefined) {
      this.#learn(res, ans.check)
      link.known.add(res.name)
    }
    // A position seen: a write's version, a refusal's current version (2.14 pick 11).
    const seen = ans.code === DONE ? ans.version : ans.current
    if (seen !== null && res !== undefined && a.slot !== null) this.reads.positions(this.#net, res).see(a.slot, seen)
    if (a.state === 'done' || !isLatest(sent.copy, a)) return
    a.last = ans.code
    const group = a.slot === null || res === undefined || res.routes === null ? null : res.routes.groupOf(a.slot)
    switch (ans.code) {
      case DONE:
        if (a.kind === 'call') this.#end(a, true, ans.result?.value, false)
        else {
          const version = ans.version === null ? undefined : versionText(ans.version.epoch, ans.version.seq)
          // An op's answer carries the number it made (field 10): `ack.value` (spec/SURFACE.md 5.6 pick 12).
          // A batch's carries a list, an entry an item: its Acks, read above; one of one item is its write's.
          const one = new Ack(a.key, version, ans.skipped, a.name, carriesOp(a.body) ? ans.result : null)
          const ack = acks ?? (a.items === undefined ? one : [one])
          const at = ans.version
          // Under a selection here, it waits until the selection has its version (`subscribe.25`).
          // Off, it resolves at its answer.
          if (at !== null && rule('subscribe.25', () => this.#waits(a, at), false)) {
            this.#end(a, true, ack, false, true)
            this.#parked.push({ a, at, ack })
          } else {
            this.#end(a, true, ack, false)
          }
        }
        return
      case GAP: {
        // Again at once; a write with every lower open write of its stream, in order (`stream-numbers.6`).
        a.clear = true
        const more = a.kind === 'call' ? [] : gapAgain(a, this.#open)
        for (const b of [a, ...more]) this.#again(b, GAP_MS)
        return
      }
      case RETRY: case NO_LEADER:
        if (notNow(res?.routes ?? null, group, ans.code, NO_LEADER, link.address)) {
          a.clear = true
          const now = group === null || res?.routes == null ? null : res.routes.leader(group)
          const learned = ans.check !== null && this.#line === null && now !== null && now !== held
          this.#again(a, ans.retryAfter ?? 0, !learned)
          return
        }
        break
      case MOVED:
        if (group !== null && ans.where !== null && res !== undefined) {
          const was = this.#leaders(res)
          res.routes?.moved(group, ans.where)
          this.#newLeader(res, was)
        }
        a.clear = true
        // The line has no other server to go to: there it waits, as `retry` does (pick 13).
        this.#again(a, ans.retryAfter ?? 0, this.#line !== null)
        return
      case UNKNOWN:
        // A write goes again as one refused `retry` does (2.4, "The wait after `unknown`").
        if (a.kind !== 'call') {
          this.#again(a, 0, true)
          return
        }
        if (unknownIsFinal()) {
          this.#end(a, false, this.#refusal(a, ans, 'unknown'), true)
          return
        }
        this.#again(a, 0)
        return
      case WRONG_CLUSTER:
        // A failed check: the ask went no further, so its number is a hole on any copy (pick 9);
        // but a copy before it may have been taken (pick 17).
        this.#end(a, false, this.#refusal(a, ans, a.unsure ? 'unknown' : 'refused'), true)
        return
    }
    // Another refusal: block 90's codes may have committed; so may an earlier copy, when a refusal
    // that adds no record (70 to 89, not now) answers a later one (pick 17). `bad-shape` is logged
    // on a resend since V5-50, so it is final on any copy, as `conflict` is.
    const outcome = (ans.code >= 90 && ans.code < 100) || (a.unsure && neverLogged(ans.code)) ? 'unknown' : 'refused'
    this.#end(a, false, this.#refusal(a, ans, outcome), leftOut(sent.copy, a, ans.code))
  }

  /** The FeroError of an answer's refusal (`error-shape.1`). */
  #refusal(a: Attempt, ans: Answer, outcome: 'refused' | 'unknown'): Error {
    return fromWire(ans.code, {
      outcome, resource: a.resource, key: keyOf(a), attempt: a.name,
      ...(ans.retryAfter === null ? {} : { retryAfter: ans.retryAfter }),
      ...(ans.current === null ? {} : { current: versionText(ans.current.epoch, ans.current.seq) }),
      ...(ans.reason === null ? {} : { reason: ans.reason }),
    })
  }

  #hintAnswer(link: Link, h: Hint, ans: Answer): void {
    if (h.state === 'done') return
    const res = h.res
    if (ans.code === DONE && ans.check !== null) {
      h.state = 'done'
      this.#learn(res, ans.check)
      link.known.add(res.name)
      res.learned = true
      this.#tellLearned()
      // A SUB that waited for this check may go.
      if (this.reads.due(this.#now)) this.#poke()
      return
    }
    if (h.fixed !== null) {
      // A link's own hint: again on that link, or, refused, each subscription waiting on it stops.
      if (ans.code === RETRY || ans.code === NO_LEADER || ans.code === MOVED || (ans.code >= 70 && ans.code < 90)) {
        h.state = 'again'
        h.at = this.#now + Math.max(ans.retryAfter ?? 0, AGAIN_MS)
        return
      }
      h.state = 'done'
      this.reads.refusedCheck(this.#net, res, link, ans.code)
      return
    }
    if (ans.code === RETRY || ans.code === NO_LEADER || ans.code === MOVED || (ans.code >= 70 && ans.code < 90)) {
      // A moved names who answers the check: the hint goes there next.
      if (ans.code === MOVED && ans.where !== null) h.to = ans.where
      h.state = 'again'
      h.at = this.#now + (ans.retryAfter ?? 0)
      if (h.at <= this.#now) this.#poke()
      return
    }
    h.state = 'done'
    const error = fromWire(ans.code, { outcome: 'refused', resource: res.name, detail: 'the open\'s check' })
    // A failed open is forgotten, so a later open of the name starts again. #sessions' failure
    // fails every open that waits on it.
    for (const r of [...this.#resources.values()]) {
      if (r !== res && !(res.name === SESSIONS && !r.told)) continue
      this.#resources.delete(r.name)
      this.#hints = this.#hints.filter((x) => x.res !== r)
      if (r.name !== SESSIONS) this.#emit(r, { kind: 'failed', error })
    }
  }

  /**
   * `a` goes again after `ms`; on the line at once, in the turn that took its answer, but a copy
   * refused `retry`, `no-leader` or `moved`, or a write's told `unknown` (`notNow`), which waits
   * the line wait (pick 13). Off the line such a copy told a retry after of 0, or `unknown`, waits
   * `NOT_NOW_MS`, or less at a new leader (2.4).
   */
  #again(a: Attempt, ms: number, notNow = false): void {
    if (a.state === 'done') return
    this.#notNowWaits.delete(a)
    if (this.#line !== null) {
      ms = notNow ? this.#lineWait : 0
      if (ms > 0) this.#notNowWaits.add(a)
    } else if (notNow && ms === 0) {
      ms = NOT_NOW_MS
      this.#notNowWaits.add(a)
    }
    a.state = 'again'
    a.at = this.#now + ms
    if (ms === 0) this.#poke()
  }

  /**
   * Ends `a`: its handle, and its number in its stream, a hole when it will never be in the log.
   * `parked`: its handle is told later, by `#settle` (`subscribe.25`).
   */
  #end(a: Attempt, ok: boolean, value: unknown, hole: boolean, parked = false): void {
    if (a.state === 'done') return
    a.state = 'done'
    if (a.queued >= 0) {
      this.#queued--
      this.#queueBytes -= a.queued
      a.queued = -1
    }
    // An old life's number is forgotten with its life: it settles nothing in the new one.
    if (a.slot !== null && a.life === a.stream.life) a.stream.settle(a.resource, a.slot, a.number, hole)
    if (!parked) a.end(ok, value)
  }

  /**
   * Whether a write's `done` at `v` waits: a selection here holds its row and has not reached
   * `v` (2.14 pick 16), or holds it with its picture still to come, which may be behind `v`.
   */
  #waits(a: Attempt, v: Parts): boolean {
    if (a.slot === null) return false
    // A write's key rides in its body; its text names the row.
    const held = this.reads.heldAt(a.resource, a.slot, a.key[0] ?? null)
    return held !== null && (held.at === null || !atOrPast(held.at, v))
  }

  /**
   * A selection of `res` moved or ended: each write's answer that waited on it and need not now
   * resolves, and each `set(fn)` that waited on it to read again reads (`write-surface.9`).
   */
  #settle(res: string): void {
    if (this.#parked.length > 0) {
      const go: Parked[] = []
      this.#parked = this.#parked.filter((p) => {
        if (p.a.resource !== res || this.#waits(p.a, p.at)) return true
        go.push(p)
        return false
      })
      for (const p of go) p.a.end(true, p.ack)
    }
    // Each set(fn) whose selection has passed its conflict's current, or holds the row no more, reads again.
    if (this.#later.length > 0) {
      const go: Later[] = []
      this.#later = this.#later.filter((w) => {
        if (w.res !== res) return true
        const held = this.reads.heldAt(res, w.slot, w.key)
        if (held !== null && (held.at === null || !atOrPast(held.at, w.at))) return true
        go.push(w)
        return false
      })
      for (const w of go) w.go()
    }
  }

  /**
   * A link is lost (2.4's last row; pick 8). A hint goes to the next seed after 200 ms. What
   * waited on the link while it dialed goes again as it was, to the group's next guess, after
   * 200 ms too, no copy of it having been put. A write's copy out goes again at once to the group's next guess; a
   * call's is final, `unknown`, and its number a hole (`stream-numbers.14`).
   */
  #lose(link: Link): void {
    link.state = 'closed'
    link.forget()
    this.#links.delete(link.id)
    if (this.#byAddress.get(link.address) === link) this.#byAddress.delete(link.address)
    for (const h of this.#hints) {
      if (h.fixed === link) {
        h.state = 'done'
        continue
      }
      if (h.state !== 'wait' || h.wait !== link.id) continue
      h.state = 'again'
      h.wait = null
      h.to = null
      h.turn++
      h.at = this.#now + AGAIN_MS
    }
    for (const a of this.#open) {
      if (a.state !== 'wait' || a.wait !== link.id) continue
      a.wait = null
      const routes = this.#resources.get(a.resource)?.routes ?? null
      if (a.slot !== null && routes !== null) routes.next(routes.groupOf(a.slot), link.address)
      if (a.slot === null) a.turn++
      this.#again(a, AGAIN_MS)
    }
    for (const sent of link.asks.values()) {
      if (sent.attempt === null) {
        const h = sent.hint as Hint
        if (h.state !== 'out') continue
        h.state = 'again'
        h.to = null
        h.turn++
        h.at = this.#now + AGAIN_MS
        continue
      }
      const a = sent.attempt
      if (a.state === 'done' || sent.copy !== a.copies - 1) continue
      const res = this.#resources.get(a.resource)
      const routes = res?.routes ?? null
      if (a.slot !== null && routes !== null) routes.next(routes.groupOf(a.slot), link.address)
      if (a.slot === null) a.turn++
      if (a.kind !== 'call') this.#again(a, 0)
      else if (unknownIsFinal()) {
        this.#end(a, false, new FeroError({ code: 'unknown', outcome: 'unknown', resource: a.resource, key: keyOf(a), attempt: a.name, detail: 'its link was lost after a copy left' }), true)
      } else this.#again(a, 0)
    }
    link.asks.clear()
    this.reads.lost(this.#net, link)
    if (this.#due()) this.#poke()
  }
}

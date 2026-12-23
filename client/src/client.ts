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
// resource it opens (API 7).
import { rule } from './rule.ts'
import { randomBytes } from './world.ts'
import { type Printer, printer } from './fault.ts'
import { type AskBody } from './codec/ask.ts'
import { EMPTY, END_CODE, STALE_ATTEMPT } from './codec/code.ts'
import { type Answer, readAnswer } from './codec/answer.ts'
import { type Change, type Step } from './codec/change.ts'
import { Refused } from './codec/num.ts'
import { ANSWER, DELTA, END, HELLO, PING, SNAP, type Message } from './codec/frame.ts'
import { readHello, readPing } from './codec/link.ts'
import { SLOTS, slotOfStep } from './codec/slot.ts'
import { type Drained, type Link, LinkFault, Links } from './link.ts'
import { Behind } from './behind.ts'
import { type Ask, Attempts, type Told } from './attempts.ts'
import { type Holder, type OpenEvent, Opens, type Resource, SESSIONS } from './opens.ts'
import { type Attempt, Stream, Streams } from './session.ts'
import { Ack, Handle, ended } from './handle.ts'
import { depthOf, keyAtIssue } from './key.ts'
import { stepBytes } from './size.ts'
import { type Tally, encodeMark, encodeWrite, guardOf, hookOf, type Issued, type Item, optsOf } from './write.ts'
import { batchAtIssue } from './batch.ts'
import { changeAtIssue } from './op.ts'
import { roomAtIssue } from './room.ts'
import { callOpts, encodeCall } from './call.ts'
import { isLens } from './lens.ts'
import { type Net, Selections } from './select.ts'
import { type Rt, runtime } from './data.ts'
import { type FoldTally } from './fold.ts'
import { callbackOf } from './connect.ts'
import { Lease, type LeaseWrite, SESSION_MS, leaseKey } from './lease.ts'
import { getArgs } from './get.ts'
import { runSetFn, setFnOpts } from './setfn.ts'
import { FeroError, refused } from './error.ts'

/** The resource an issue names, and the handle that issued it, if one did. */
const whose = (at: Resource | Holder): { res: Resource, holder: Holder | null } =>
  'res' in at ? { res: at.res, holder: at } : { res: at, holder: null }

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
   * The line (the server page's 2.10): a server life's client for its own asks. Its one link is
   * the line's, local link 0; and a copy goes again with no wait, since Node answers each own ask
   * and its answer comes in a turn.
   */
  line?: boolean
  /**
   * Whether the session holds a lease in `#sessions` (2.19 pick 13): on unless false. On the
   * line, off unless true: a server life's client asks for one (the server page's 2.12); a client
   * of its own for a call's replay does not.
   */
  lease?: boolean
  /**
   * On the line, how long a copy refused `retry` or `no-leader` waits before it goes again, in
   * ms; 0 unless given, so it goes again at once (spec/SHELL.md 2.8: the live shell's is 50).
   * `resend()` ends every such wait at once.
   */
  lineWait?: number
}

/**
 * Internal, not part of the API: the client, the step object. App code reaches it only through
 * `open`; the world's runner, the socket driver and tests drive it.
 */
export class Client {
  readonly project: string
  /** Frames sealed and items encoded, for the counted pins. */
  readonly tally: Tally = { encodes: 0, frames: 0 }
  /** `lane()` calls and commit objects made, for the counted pins (2.14 pick 20). */
  readonly folds: FoldTally = { lanes: 0, runs: 0, commits: 0, delivered: 0, made: 0, heldTrips: 0, versions: 0 }
  /** The client's one `data` Runtime (2.14 pick 3). */
  readonly rt: Rt = runtime()
  /** Its selections, over every resource it reads (select.ts). */
  readonly reads = new Selections()
  /** A write's resend span, drawn once per client from the world's bytes, 1,000 to 2,000 ms. */
  readonly span: number
  readonly #wake: () => void
  readonly #fault: (link: number, e: unknown) => void
  #woken = false
  #now: number
  readonly #links: Links
  /** At a stream's new life its old life's open attempts end `unknown` (2.4): their numbers went with it. */
  readonly #streams = new Streams(() => { this.#attempts.drop((a) => a.life !== a.stream.life, 'unknown', 'its stream began a new life') })
  readonly #opens: Opens
  readonly #attempts: Attempts
  /** The writes' answers and `set(fn)`s that wait for a selection here. */
  readonly #behind = new Behind(this.reads)
  /** `set(fn)`s not ended: each holds the process, as a write does. */
  #setFns = 0
  /** What its parts are given (select.ts). */
  readonly #net: Net
  /** The session's lease (2.7, 2.19); null on the line unless its maker asked for one. */
  readonly #lease: Lease | null
  /** The lease's writes issued, its register and renews: attempts no app made, for the world's CL2. */
  #leaseWrites = 0
  /** The session whose register went last: a register names a session never registered before. */
  #leaseSession: bigint | null = null

  constructor(opts: ClientOptions) {
    this.project = opts.project
    this.#wake = opts.wake
    const print = printer()
    this.#fault = opts.fault ?? ((link, e) => print(`link ${link}`, e))
    this.#now = opts.now ?? 0
    this.#links = new Links(opts.project, opts.line === true)
    const b = randomBytes(2)
    this.span = 1000 + (((b[0] as number) | ((b[1] as number) << 8)) % 1001)
    const clock = (): number => this.#now
    const session = (): bigint => this.session.id
    const net: Net = {
      get now() { return clock() },
      get session() { return session() },
      span: this.span,
      rt: this.rt,
      tally: this.folds,
      linkTo: (address) => this.#links.to(address),
      isUp: (address) => this.#links.isUp(address),
      hint: (res, link) => { this.#opens.check(res, link) },
      poke: () => { this.#poke() },
      fault: (link, e) => { this.#fault(link, e) },
      print: opts.print ?? print,
      moved: (res) => { this.#behind.moved(res) },
    }
    this.#net = net
    const lineWait = opts.lineWait ?? 0
    if (!(lineWait >= 0)) throw new RangeError('fero: a line wait of no length')
    this.#opens = new Opens(net, this.#links, this.reads, (res, fresh) => { this.#attempts.learned(res, fresh) })
    this.#attempts = new Attempts(net, this.#links, this.#opens, this.reads, this.#behind, lineWait)
    const lease = opts.line === true ? opts.lease === true : opts.lease !== false
    this.#lease = lease ? new Lease(this.sessionMs()) : null
  }

  /**
   * `session.ms`: a lease lapses this long after its last renew's writer time, and the client
   * renews every third of it (2.19 pick 4). 10,000 ms (API 9), the span a server ends a lease at.
   * No option names it (V5-61; 2.19 pick 13): the world's clients and the tests' take a shorter
   * span from a subclass that overrides this, as a seed that runs 2 s of world time needs.
   */
  protected sessionMs(): number { return SESSION_MS }

  /** The process's session: its stream (2.4). An attempt keeps the stream it was made on. */
  get session(): Stream { return this.#streams.session }

  /** The client's time: its last tick's. */
  get now(): number { return this.#now }

  /** How many subscription numbers its links keep, so a late frame is known (for the tests). */
  get numbered(): number {
    let n = 0
    for (const link of this.#links.all()) n += link.subs.size
    return n
  }

  /** The attempts not ended, in the order made. */
  get open(): readonly Attempt[] { return this.#attempts.open }

  // ---- The open (2.2) ----

  /**
   * Opens `name` on `seeds`, or gives it if it is open already. At the client's first open,
   * `#sessions`' hint goes beside its own, to the same seed (2.2 step 4).
   */
  resource(name: string, seeds: readonly string[]): Resource {
    const had = this.#opens.get(name)
    if (had !== undefined) return had
    const res = this.#opens.add(name, seeds)
    if (this.#opens.get(SESSIONS) === undefined) {
      this.#opens.add(SESSIONS, seeds)
      // The lease's register, beside `#sessions`' hint (2.7).
      if (this.#lease !== null) this.#leaseRegister()
    }
    this.#poke()
    return res
  }

  /** `fn` is told as the open's hints are answered: at once, if its open has resolved. */
  listen(res: Resource, fn: (e: OpenEvent) => void): void { this.#opens.listen(res, fn) }

  // ---- Issue (2.3, 2.6) ----

  /**
   * A write at issue: its options, its key and its checks, one encode, then its number and its
   * attempt (2.3). Gives its handle; a FeroError when a check at issue refuses it, so a verb's
   * handle rejects and an assignment throws (pick 21 of section 0); or, for a deriver's `from`,
   * what the deriver's hook gives. `given` is a caller-supplied stream and its number; a session's
   * number is taken here, and so is one for a stream given with no number (a server's run stream:
   * the server page's 2.9). `assign`: an assignment made it, so no one reads its handle.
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
      if (given !== undefined || told !== undefined || this.#links.line !== null) {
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
    const w = changeAtIssue(name, steps, type, value, ttl)
    if (w instanceof FeroError) return w
    const { key } = w
    const item: Item = { ...w, guard, ttl }
    const stream = given?.stream ?? this.session
    // Only a deriver's e carries a hook, so the write it takes is marked, encoded once here (2.15 pick 3).
    const marked = hook !== null || stream.mark
    const encode = (): AskBody | FeroError => encodeWrite(name, item, marked, this.tally)
    const body = encode()
    if (body instanceof FeroError) return body
    if (hook !== null) return hook({ ...item, resource: name, body })
    // An app's write counts in the queue; a marked one, the lease's and the line's do not.
    const counted = !marked && this.#counts(res)
    const full = counted ? this.#attempts.queue.full(name, key.text, body.bytes.length) : null
    if (full !== null) return full
    const slot = slotOfStep(key.rows[0] as Step)
    return this.#issue({ res, holder, kind: 'write', stream, slot, given: given?.number, marked, body, encode, key: key.text, told, counted })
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
    const item: Item = { key, change, guard, op: { kind: 'touch' }, ttl }
    const encode = (): AskBody | FeroError => encodeWrite(name, item, false, this.tally)
    const body = encode()
    if (body instanceof FeroError) return body
    const counted = this.#counts(res)
    const full = counted ? this.#attempts.queue.full(name, key.text, body.bytes.length) : null
    if (full !== null) return full
    const slot = slotOfStep(key.rows[0] as Step)
    return this.#issue({ res, holder, kind: 'write', stream: this.session, slot, marked: false, body, encode, key: key.text, counted })
  }

  /** Whether a write to `res` counts in the queue (`write-surface.12`): an app's, on a client, not fero's own. */
  #counts(res: Resource): boolean { return this.#links.line === null && res.name !== SESSIONS }

  /**
   * `methods-only` for a client's plain write (`write-surface.14`), or bare mark (`mark`,
   * `write-surface.15`), to a resource whose method table is known and not empty: its hint lists
   * the methods (spec/SURFACE.md 5.10 pick 9). Never on the line: a server's own write is its
   * handler's. Null when it goes.
   */
  #methodsOnly(res: Resource, mark: boolean): FeroError | null {
    if (this.#links.line !== null || res.methods.length === 0) return null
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
    const full = this.#counts(res) ? this.#attempts.queue.full(name, key.text, 0) : null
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
      wait: (current, go, stop) => this.#behind.add({ res: name, slot, row, at: current, go, fn: { holder, stop } }),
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
    const { key } = w
    const encode = (): AskBody | FeroError => encodeWrite(name, w, true, this.tally)
    const slot = slotOfStep(key.rows[0] as Step)
    return this.#issue({ res, holder, kind: 'write', stream: given.stream, slot, given: given.number, marked: true, body, encode, key: key.text }) as Handle<Ack>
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
    const encode = (): AskBody | FeroError => {
      // One item: the one write it is, its Ack the batch's one.
      if (b.body === null) return encodeWrite(name, first, false, this.tally)
      this.tally.encodes++
      const again = batchAtIssue(name, writes, undefined)
      return again instanceof FeroError ? again : again.body as AskBody
    }
    if (b.body !== null) this.tally.encodes++
    const body = b.body ?? encode()
    if (body instanceof FeroError) return body
    const counted = this.#counts(res)
    const full = counted ? this.#attempts.queue.full(name, undefined, body.bytes.length) : null
    if (full !== null) return full
    return this.#issue({ res, holder, kind: 'write', stream, slot, marked: false, body, encode, key: first.key.text, items: b.items.map((i) => i.key.text), counted }) as Handle<Ack[]>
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
    const plain = this.#methodsOnly(res, false)
    if (plain !== null) return plain
    const stream = given?.stream ?? this.session
    // A room write takes no mark (`srchi-marks.15`), and a deriver's stream marks every write it carries.
    if (stream.mark) throw new RangeError('fero: a room write goes on a stream with no mark')
    const r = roomAtIssue(name, steps, type, rows, opts, this.tally)
    if (r instanceof FeroError) return r
    const encode = (): AskBody | FeroError => {
      const again = roomAtIssue(name, steps, type, rows, undefined, this.tally)
      return again instanceof FeroError ? again : again.body
    }
    const counted = this.#counts(res)
    const full = counted ? this.#attempts.queue.full(name, r.key.text, r.body.bytes.length) : null
    if (full !== null) return full
    const slot = slotOfStep(r.key.rows[0] as Step)
    return this.#issue({ res, holder, kind: 'write', stream, slot, marked: false, body: r.body, encode, key: r.key.text, counted }) as Handle<Ack>
  }

  /** A deriver's bare mark (SHAPES 7.5 field 14) of its output slot `slot`, on its stream. */
  mark(at: Resource | Holder, stream: Stream, slot: number, number: bigint): Handle<Ack> | FeroError {
    const { res, holder } = whose(at)
    if (res.destroyed || holder?.closed === true) return refused('destroyed', res.name, { detail: 'a mark on a destroyed handle' })
    const plain = this.#methodsOnly(res, true)
    if (plain !== null) return plain
    if (!stream.mark) throw new RangeError('fero: a bare mark goes on a deriver\'s stream, bit 63 set')
    if (!(Number.isInteger(slot) && slot >= 0 && slot < SLOTS)) throw new RangeError(`fero: an output slot below 4,096, not ${slot}`)
    const encode = (): AskBody | FeroError => encodeMark(res.name, slot, this.tally)
    const body = encode()
    if (body instanceof FeroError) return body
    return this.#issue({ res, holder, kind: 'mark', stream, slot, given: number, marked: true, body, encode, key: [] }) as Handle<Ack>
  }

  /**
   * A method call at issue (2.6): its options, its path, its one encode, then its number in the
   * session's stream, or none on the root. Gives its handle, or a FeroError when a check at issue
   * refuses it. `opts` is the call's second argument: no option is built yet, so any is refused
   * (`callOpts`). `stream` is the session's but for a server's run stream (the server page's 2.9).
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
    const encode = (): AskBody | FeroError => encodeCall(name, text, pathBytes, method, arg, this.tally)
    const body = encode()
    if (body instanceof FeroError) return body
    const slot = rows.length === 0 ? null : slotOfStep(rows[0] as Step)
    return this.#issue({ res, holder, kind: 'call', stream, slot, marked: false, body, encode, rows, path, key: text }) as Handle<unknown>
  }

  /** A checked ask goes: its number, its attempt, its handle. */
  #issue(ask: Ask): Handle<unknown> {
    // Another client's stream keeps its ids apart from that client's alone, and its new life
    // would end none of this client's attempts: refused here, before any state changes.
    if (!this.#streams.has(ask.stream)) throw new RangeError('fero: a stream this client did not make; take one from its stream()')
    return this.#attempts.add(ask)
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
   * 2.9).
   */
  stream(id: bigint, given = true): Stream { return this.#streams.add(new Stream(id, given)) }

  // ---- The lease (2.7, 2.19) ----

  /**
   * The lease starts again: its register, of a session never registered before, so a session
   * this client registered once is never written alive again after it may have lapsed: a destroy
   * and a new first open, or a register that got no `done`, take a new one.
   */
  #leaseRegister(): void {
    if (this.#leaseSession === this.session.id) this.#streams.renew()
    this.#leaseSession = this.session.id
    this.#leaseWrite((this.#lease as Lease).start())
  }

  /**
   * Writes the lease row of the session now in `#sessions`: the register, a plain write, or a
   * renew, guarded by the version of the last `done` (2.19 picks 2 to 4). One is out at a time,
   * and it ends before the lease writes again: a lapse comes at its own end, and a destroy ends
   * it.
   */
  #leaseWrite(w: LeaseWrite): void {
    const lease = this.#lease as Lease
    const sessions = this.#opens.get(SESSIONS)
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
      // other end goes on a span later.
      if (w.count > 0 && value instanceof FeroError && value.code === 'conflict') this.#lapse()
      else lease.failed(this.#now)
    }
    const opts = w.version === null ? undefined : { if: { version: w.version } }
    const h = this.write(sessions, [leaseKey(this.session.id)], 'update', w.count, opts, undefined, told)
    if (h instanceof FeroError) lease.failed(this.#now)
    else this.#leaseWrites++
  }

  /** How many stream ids the client holds apart, past sessions not yet let go among them (2.19 pick 5). */
  get streamIds(): number { return this.#streams.size }

  /** The lease's writes issued so far (2.19 pick 10): each an attempt, encoded once as any. */
  get leaseWrites(): number { return this.#leaseWrites }

  /**
   * The session lapsed (2.19 pick 5): a new session at once, which every later attempt takes,
   * and its register. The old stream keeps its id and numbers while an attempt of it is open:
   * each goes on to its group's own answer, `done` or `lapsed` (V5-54).
   */
  #lapse(): void {
    const old = this.#streams.renew()
    // Off, each open attempt of the old session ends `unknown`, as before V5-54.
    if (!rule('client-sessions.5', () => true, false)) this.#attempts.drop((a) => a.stream === old, 'unknown', 'its session lapsed')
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
    this.#attempts.drop((a) => a.holder === h || (last && a.resource === h.res.name), 'destroyed', 'destroy() while it was in flight')
    this.#behind.stop(h, last)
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
    if (this.#opens.end(res)) {
      // The lease stops with `#sessions` (2.7); the next first open starts it again, for a new
      // session. A lease write still out ends `destroyed`, as an app's does at its resource's last
      // handle, since its links go now.
      this.#lease?.stop()
      this.#attempts.drop((a) => a.resource === SESSIONS, 'destroyed', 'destroy() while it was in flight')
      this.#links.closeAll()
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
    this.#opens.up(link)
    this.#attempts.up(link)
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
      this.#links.close(link)
      this.#lose(link)
      this.#poke()
    }
  }

  /**
   * Whether app code waits on this client: an open neither resolved nor refused, a write or a
   * call not ended, a write's `done` held for a selection, a `get()` with no answer, or a
   * `connect()` link not ended. The lease's own writes in `#sessions` are no wait. A live shell
   * holds its process while it is true (spec/SHELL.md 2.12). It changes nothing.
   */
  waits(): boolean {
    if (this.#opens.waiting() || this.#attempts.waiting()) return true
    return this.#behind.any || this.#setFns > 0 || this.reads.waiting() || this.reads.watching()
  }

  /**
   * When the client next needs a tick, or null: its lease's next renew. A shell that ticks the
   * client only on a wake ticks it then too (the server page's 2.12).
   */
  due(): number | null {
    const renew = this.#lease?.due ?? null
    const wait = this.#attempts.nextWait()
    return renew === null || wait === null ? renew ?? wait : Math.min(renew, wait)
  }

  /**
   * On the line, every copy waiting out its line wait goes at once: the main thread saw a
   * leader change (a take's kind 3 item), so the wait's reason may have passed.
   */
  resend(): void { this.#attempts.resend() }

  /** The client's time moves to `now`: deadlines pass, and what is due asks for a drain. */
  tick(now: number): void {
    if (now > this.#now) this.#now = now
    const due = this.#lease?.tick(this.#now) ?? null
    // A renew; or, where no register of the session got its `done`, a new session's register.
    if (due !== null) {
      if (due.version === null) this.#leaseRegister()
      else this.#leaseWrite(due)
    }
    this.#attempts.tick()
    if (this.#due()) this.#poke()
  }

  /** Whether a hint, an attempt or a subscription is due to go. */
  #due(): boolean {
    return this.#opens.due() || this.#attempts.due() || this.reads.due(this.#now)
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
    this.#opens.send()
    this.#attempts.send()
    this.#streams.letGo((s) => this.#attempts.rides(s))
    const out = this.#links.drain()
    this.tally.frames += out.frames.length
    return out
  }

  // ---- Reading ----

  #message(link: Link, m: Message): void {
    switch (m.verb) {
      case HELLO: {
        if (link === this.#links.line) throw new LinkFault('a HELLO on the line')
        if (link.peer !== null) throw new LinkFault('a second HELLO')
        const h = readHello(m.body)
        if (h.project !== this.project) throw new LinkFault(`a HELLO of the project ${h.project}`)
        if (h.role !== 'member') throw new LinkFault('a HELLO of a client')
        link.peer = h
        this.#opens.reached(link)
        return
      }
      case ANSWER:
        if (link.peer === null && link !== this.#links.line) throw new LinkFault('an ANSWER before the server\'s HELLO')
        this.#answer(link, readAnswer(m.flags, m.body))
        return
      case SNAP: case DELTA: case END:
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
    if (ans.code === END_CODE || ans.code === STALE_ATTEMPT || ans.code === EMPTY) throw new LinkFault(`an answer of code ${ans.code} to an ask`)
    // A group with no member could take no ask: a layout that names one is a fault, never learned.
    const empty = ans.check?.groups.find((g) => g.members.length === 0)
    if (empty !== undefined) throw new LinkFault(`a check's answer whose group ${empty.number} has no member`)
    if (sent.attempt === null) this.#opens.answer(link, sent.hint, ans)
    else this.#attempts.answer(link, sent.attempt, sent.copy, ans)
  }

  /** A link is lost: its hints, its copies and its subscriptions go elsewhere. */
  #lose(link: Link): void {
    this.#links.drop(link)
    this.#opens.lost(link)
    this.#attempts.lost(link)
    link.asks.clear()
    this.reads.lost(this.#net, link)
    if (this.#due()) this.#poke()
  }
}
